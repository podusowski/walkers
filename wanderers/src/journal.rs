//! Reading and writing the journal file.
//!
//! The journal is a GeoJSON `FeatureCollection` of `Point` features. Its `properties` have no
//! schema, so the format can gain fields without migrations, and anything we do not understand
//! survives a load-save round trip untouched. Each feature's `id` is the place's UUID. Home, once
//! set, is a `home` member of the collection, as `[longitude, latitude]`. Times which are not
//! trips are a `not_trips` member, as pairs of the first and the last moment, such as
//! `["2025-07-12T10:00:00", "2025-07-15T13:05:00"]`.
//!
//! The journal can live at the top of a folder of photos, which its places then refer to by their
//! paths within it.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use geojson::{Feature, FeatureCollection, GeoJson, Geometry, JsonObject, feature::Id};
use jiff::civil::{Date, DateTime};
use uuid::Uuid;
use walkers::{Position, lon_lat};

const NAME: &str = "name";
const DATE: &str = "date";
const PHOTOS: &str = "photos";
const HOME: &str = "home";
const NOT_TRIPS: &str = "not_trips";

/// Name of the journal in a folder.
const FILE_NAME: &str = "wanderers.geojson";

/// A single place in the journal.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Stays the same across saves. No two places in a journal have the same one.
    pub id: Uuid,
    pub position: Position,
    pub name: String,

    /// Of the visit. Saved as `YYYY-MM-DD`.
    pub date: Option<Date>,

    /// Paths within the journal's folder, with `/` between folders.
    pub photos: Vec<String>,

    /// Properties we do not understand, kept so that saving does not destroy them.
    unknown_properties: JsonObject,
}

impl Place {
    pub fn new(position: Position, name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            position,
            name: name.into(),
            date: None,
            photos: Vec::new(),
            unknown_properties: JsonObject::new(),
        }
    }

    /// Features which are not points - lines, polygons - are not places, and are skipped.
    fn from_feature(feature: Feature) -> Option<Self> {
        let id = match &feature.id {
            Some(Id::String(id)) => Uuid::parse_str(id).ok(),
            _ => None,
        };

        let coordinates = match feature.geometry.map(|geometry| geometry.value) {
            Some(geojson::GeometryValue::Point { coordinates }) => coordinates,
            _ => return None,
        };

        // GeoJSON is longitude first, which is also what `walkers` expects.
        let (longitude, latitude) = match coordinates.as_slice() {
            [longitude, latitude, ..] => (*longitude, *latitude),
            _ => return None,
        };

        let mut properties = feature.properties.unwrap_or_default();

        let name = properties
            .remove(NAME)
            .and_then(|name| match name {
                serde_json::Value::String(name) => Some(name),
                // A number is still a reasonable label, whereas `null` is not.
                other => (!other.is_null()).then(|| other.to_string()),
            })
            .unwrap_or_default();

        // One which cannot be read stays among the unknown properties, so that it is saved back.
        let date = match properties.get(DATE) {
            Some(serde_json::Value::String(date)) => date.parse().ok(),
            _ => None,
        };
        if date.is_some() {
            properties.remove(DATE);
        }

        let photos = match properties.get(PHOTOS) {
            Some(serde_json::Value::Array(photos)) => photos
                .iter()
                .map(|photo| photo.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>(),
            _ => None,
        };
        if photos.is_some() {
            properties.remove(PHOTOS);
        }

        Some(Self {
            // Places from before ids, and ids given by other tools, get a new one.
            id: id.unwrap_or_else(Uuid::new_v4),
            position: lon_lat(longitude, latitude),
            name,
            date,
            photos: photos.unwrap_or_default(),
            unknown_properties: properties,
        })
    }

    fn to_feature(&self) -> Feature {
        let mut properties = self.unknown_properties.clone();
        properties.insert(NAME.to_owned(), self.name.to_owned().into());
        if let Some(date) = self.date {
            properties.insert(DATE.to_owned(), date.to_string().into());
        }
        if !self.photos.is_empty() {
            properties.insert(PHOTOS.to_owned(), self.photos.clone().into());
        }

        Feature {
            id: Some(Id::String(self.id.to_string())),
            geometry: Some(Geometry::new_point([self.position.x(), self.position.y()])),
            properties: Some(properties),
            ..Default::default()
        }
    }
}

/// All the places, and where they came from.
pub struct Journal {
    pub path: PathBuf,
    pub places: Vec<Place>,

    /// Where the traveller lives, so that trips are what is away from it.
    pub home: Option<Position>,

    /// From when to when photos were taken which are not a trip, in the time of the camera.
    pub not_trips: Vec<[DateTime; 2]>,
}

impl Journal {
    /// A file which is not there yet is an empty journal, not an error.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, Error> {
        let path = path.into();

        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::Io(error)),
        };

        let (places, members) = parse(&contents)?;
        Ok(Self {
            places,
            home: home(&members),
            not_trips: not_trips(&members),
            path,
        })
    }

    /// The folder the journal is in, which its photos are in too.
    pub fn folder(&self) -> &Path {
        self.path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    }

    /// Where the photo at `path` within the journal's folder is.
    pub fn photo(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.folder().to_owned(), |path, part| path.join(part))
    }

    /// Write the journal, so that it either fully lands, or is not touched at all.
    pub fn save(&self) -> Result<(), Error> {
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory)?;
        }

        let contents = serialize(&self.places, self.home, &self.not_trips);

        // Renaming over the old file is atomic, so a crash mid-save leaves the previous
        // journal intact instead of a half-written one.
        let temporary = self.path.with_extension("geojson.saving");
        let mut file = File::create(&temporary)?;
        file.write_all(contents.as_bytes())?;

        // Both syncs matter: the first one so that the bytes are on the disk before anything
        // points at them, the second one so that the rename itself survives a power loss.
        file.sync_all()?;
        fs::rename(&temporary, &self.path)?;
        if let Some(directory) = self.path.parent() {
            File::open(directory)?.sync_all()?;
        }

        Ok(())
    }
}

/// The places in `contents`, and the members of its collection besides the features.
fn parse(contents: &str) -> Result<(Vec<Place>, JsonObject), Error> {
    // An empty file is an empty journal, which is friendlier than a parse error for something
    // that a crashed editor or a `touch` can easily leave behind.
    if contents.trim().is_empty() {
        return Ok(Default::default());
    }

    let (features, members) = match contents.parse::<GeoJson>()? {
        GeoJson::FeatureCollection(collection) => (
            collection.features,
            collection.foreign_members.unwrap_or_default(),
        ),
        GeoJson::Feature(feature) => (vec![feature], JsonObject::new()),
        GeoJson::Geometry(geometry) => (
            vec![Feature {
                geometry: Some(geometry),
                ..Default::default()
            }],
            JsonObject::new(),
        ),
    };

    let places: Vec<Place> = features
        .into_iter()
        .filter_map(Place::from_feature)
        .collect();

    let mut ids = HashSet::new();
    if let Some(place) = places.iter().find(|place| !ids.insert(place.id)) {
        return Err(Error::RepeatedId(place.id));
    }

    Ok((places, members))
}

/// The `home` member of a journal, if it has one which can be read.
fn home(members: &JsonObject) -> Option<Position> {
    match members.get(HOME)?.as_array()?.as_slice() {
        [longitude, latitude] => Some(lon_lat(longitude.as_f64()?, latitude.as_f64()?)),
        _ => None,
    }
}

/// The `not_trips` member of a journal. Spans which cannot be read are left out.
fn not_trips(members: &JsonObject) -> Vec<[DateTime; 2]> {
    let Some(spans) = members.get(NOT_TRIPS).and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    spans
        .iter()
        .filter_map(|span| match span.as_array()?.as_slice() {
            [first, last] => Some([first.as_str()?.parse().ok()?, last.as_str()?.parse().ok()?]),
            _ => None,
        })
        .collect()
}

fn serialize(places: &[Place], home: Option<Position>, not_trips: &[[DateTime; 2]]) -> String {
    let mut members = JsonObject::new();
    if let Some(home) = home {
        members.insert(HOME.to_owned(), vec![home.x(), home.y()].into());
    }
    if !not_trips.is_empty() {
        let spans = not_trips
            .iter()
            .map(|span| span.map(|moment| moment.to_string()).to_vec())
            .collect::<Vec<_>>();
        members.insert(NOT_TRIPS.to_owned(), spans.into());
    }

    let collection = FeatureCollection {
        bbox: None,
        features: places.iter().map(Place::to_feature).collect(),
        foreign_members: (!members.is_empty()).then_some(members),
    };

    // Pretty printed, because a journal is something one might want to read, diff or edit by
    // hand.
    format!("{:#}\n", GeoJson::FeatureCollection(collection))
}

/// The journal in `path`, if it is a folder, and `path` itself otherwise.
pub fn in_folder(path: PathBuf) -> PathBuf {
    if path.is_dir() {
        path.join(FILE_NAME)
    } else {
        path
    }
}

/// Where the journal lives, unless told otherwise.
pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".local").join("share")))?;
    Some(base.join("wanderers").join("journal.geojson"))
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read or write the journal: {0}")]
    Io(#[from] io::Error),

    #[error("the journal is not valid GeoJSON: {0}")]
    Malformed(#[from] geojson::Error),

    #[error("more than one place in the journal has the id {0}")]
    RepeatedId(Uuid),
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "type": "FeatureCollection",
        "features": [
            {
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [17.0321, 51.1101] },
                "properties": { "name": "Rynek" }
            },
            {
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [-58.4438, -34.6083] },
                "properties": { "name": "Buenos Aires" }
            }
        ]
    }"#;

    #[test]
    fn places_are_read_from_a_feature_collection() {
        let places = parse(SAMPLE).unwrap().0;

        assert_eq!(places.len(), 2);
        assert_eq!(places[0].name, "Rynek");
        assert_eq!(places[0].position, lon_lat(17.0321, 51.1101));
        assert_eq!(places[1].name, "Buenos Aires");
    }

    #[test]
    fn a_missing_file_is_an_empty_journal() {
        let journal = Journal::load("there/is/no/such/journal.geojson").unwrap();
        assert!(journal.places.is_empty());
    }

    #[test]
    fn an_empty_file_is_an_empty_journal() {
        assert!(parse("").unwrap().0.is_empty());
        assert!(parse("   \n ").unwrap().0.is_empty());
    }

    #[test]
    fn places_survive_a_round_trip() {
        let places = parse(SAMPLE).unwrap().0;
        assert_eq!(parse(&serialize(&places, None, &[])).unwrap().0, places);
    }

    #[test]
    fn saving_creates_a_journal_which_can_be_read_back() {
        let path = std::env::temp_dir()
            .join(format!("wanderers-{}", std::process::id()))
            .join("journal.geojson");

        let journal = Journal {
            path: path.to_owned(),
            places: vec![Place::new(lon_lat(17.0321, 51.1101), "Rynek")],
            home: Some(lon_lat(17.03, 51.11)),
            not_trips: vec![[
                jiff::civil::date(2025, 7, 12).at(10, 0, 0, 0),
                jiff::civil::date(2025, 7, 15).at(13, 5, 0, 0),
            ]],
        };
        journal.save().unwrap();

        let loaded = Journal::load(&path).unwrap();
        assert_eq!(loaded.places, journal.places);
        assert_eq!(loaded.home, journal.home);
        assert_eq!(loaded.not_trips, journal.not_trips);

        // Saving again has to overwrite the journal, not append to it.
        journal.save().unwrap();
        assert_eq!(Journal::load(&path).unwrap().places.len(), 1);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    /// The whole point of picking a schema-less format: a file written by a version of the app
    /// which knows more than this one must not come out of it damaged.
    #[test]
    fn properties_of_a_newer_version_are_not_dropped() {
        let from_the_future = r#"{
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [17.0321, 51.1101] },
                "properties": {
                    "name": "Rynek",
                    "status": "visited",
                    "photos": ["rynek.jpg"],
                    "rating": 5
                }
            }]
        }"#;

        let saved = serialize(&parse(from_the_future).unwrap().0, None, &[]);
        let json: serde_json::Value = serde_json::from_str(&saved).unwrap();
        let properties = &json["features"][0]["properties"];

        assert_eq!(properties["status"], "visited");
        assert_eq!(properties["photos"][0], "rynek.jpg");
        assert_eq!(properties["rating"], 5);
        assert_eq!(properties["name"], "Rynek");
    }

    #[test]
    fn places_can_have_no_name() {
        let places = parse(
            r#"{
                "type": "FeatureCollection",
                "features": [{
                    "type": "Feature",
                    "geometry": { "type": "Point", "coordinates": [17.0321, 51.1101] },
                    "properties": {}
                }]
            }"#,
        )
        .unwrap()
        .0;

        assert_eq!(places.len(), 1);
        assert_eq!(places[0].name, "");
    }

    /// Journals made elsewhere are unlikely to consist of points only.
    #[test]
    fn features_which_are_not_points_are_skipped() {
        let places = parse(
            r#"{
                "type": "FeatureCollection",
                "features": [
                    {
                        "type": "Feature",
                        "geometry": {
                            "type": "LineString",
                            "coordinates": [[17.0, 51.0], [17.1, 51.1]]
                        },
                        "properties": { "name": "a walk" }
                    },
                    {
                        "type": "Feature",
                        "geometry": { "type": "Point", "coordinates": [17.0321, 51.1101] },
                        "properties": { "name": "Rynek" }
                    }
                ]
            }"#,
        )
        .unwrap()
        .0;

        assert_eq!(places.len(), 1);
        assert_eq!(places[0].name, "Rynek");
    }

    const ID: &str = "67e55044-10b1-426f-9247-bb680e5fe0c8";

    /// The place's feature, as it is saved.
    fn saved(place: &Place) -> serde_json::Value {
        let saved = serialize(std::slice::from_ref(place), None, &[]);
        let json: serde_json::Value = serde_json::from_str(&saved).unwrap();
        json["features"][0].clone()
    }

    fn with_id(id: &str) -> String {
        format!(
            r#"{{
                "type": "Feature",
                "id": {id},
                "geometry": {{ "type": "Point", "coordinates": [17.0321, 51.1101] }},
                "properties": {{ "name": "Rynek" }}
            }}"#
        )
    }

    #[test]
    fn a_place_is_saved_with_its_id() {
        let place = Place::new(lon_lat(17.0321, 51.1101), "Rynek");
        assert_eq!(saved(&place)["id"], place.id.to_string());
    }

    #[test]
    fn the_id_of_a_place_is_read_back() {
        let places = parse(&with_id(&format!(r#""{ID}""#))).unwrap().0;
        assert_eq!(places[0].id.to_string(), ID);
    }

    #[test]
    fn places_without_an_id_get_different_ones() {
        let places = parse(SAMPLE).unwrap().0;
        assert_ne!(places[0].id, places[1].id);
    }

    /// Journals made elsewhere can have ids of their own.
    #[test]
    fn an_id_which_is_not_a_uuid_is_replaced() {
        for id in [r#""rynek""#, "7"] {
            let place = &parse(&with_id(id)).unwrap().0[0];
            assert_eq!(saved(place)["id"], place.id.to_string());
        }
    }

    /// Such as when a place was copied by hand.
    #[test]
    fn a_repeated_id_is_reported() {
        let feature = with_id(&format!(r#""{ID}""#));
        let journal =
            format!(r#"{{ "type": "FeatureCollection", "features": [{feature}, {feature}] }}"#);

        assert!(matches!(parse(&journal), Err(Error::RepeatedId(id)) if id.to_string() == ID));
    }

    /// The only place of a journal, with `properties`.
    fn with_properties(properties: &str) -> Place {
        let journal = format!(
            r#"{{
                "type": "Feature",
                "geometry": {{ "type": "Point", "coordinates": [17.0321, 51.1101] }},
                "properties": {properties}
            }}"#
        );
        parse(&journal).unwrap().0.remove(0)
    }

    #[test]
    fn the_date_of_a_visit_is_read_and_saved() {
        let place = with_properties(r#"{ "name": "Rynek", "date": "2026-05-01" }"#);

        assert_eq!(place.date, Some(jiff::civil::date(2026, 5, 1)));
        assert_eq!(saved(&place)["properties"]["date"], "2026-05-01");
    }

    #[test]
    fn places_can_have_no_date() {
        let place = with_properties(r#"{ "name": "Rynek" }"#);

        assert_eq!(place.date, None);
        assert!(saved(&place)["properties"].get("date").is_none());
    }

    /// Such as one written by hand in another format, which is not ours to throw away.
    #[test]
    fn a_date_which_cannot_be_read_is_kept_as_it_is() {
        let place = with_properties(r#"{ "name": "Rynek", "date": "1st of May" }"#);

        assert_eq!(place.date, None);
        assert_eq!(saved(&place)["properties"]["date"], "1st of May");
    }

    #[test]
    fn photos_are_read_and_saved() {
        let place = with_properties(
            r#"{ "name": "Rynek", "photos": ["2024/Wrocław/IMG_1234.jpg", "IMG_1240.jpg"] }"#,
        );

        assert_eq!(place.photos, ["2024/Wrocław/IMG_1234.jpg", "IMG_1240.jpg"]);
        assert_eq!(
            saved(&place)["properties"]["photos"],
            serde_json::json!(["2024/Wrocław/IMG_1234.jpg", "IMG_1240.jpg"])
        );
    }

    #[test]
    fn places_can_have_no_photos() {
        let place = with_properties(r#"{ "name": "Rynek" }"#);

        assert!(place.photos.is_empty());
        assert!(saved(&place)["properties"].get("photos").is_none());
    }

    /// Such as one written by hand, which is not ours to throw away.
    #[test]
    fn photos_which_cannot_be_read_are_kept_as_they_are() {
        let place = with_properties(r#"{ "name": "Rynek", "photos": "IMG_1234.jpg" }"#);

        assert!(place.photos.is_empty());
        assert_eq!(saved(&place)["properties"]["photos"], "IMG_1234.jpg");
    }

    #[test]
    fn a_journal_in_a_folder_is_called_after_the_app() {
        let folder = std::env::temp_dir();
        assert_eq!(in_folder(folder.clone()), folder.join("wanderers.geojson"));
    }

    #[test]
    fn a_journal_given_as_a_file_is_that_file() {
        let file = std::env::temp_dir().join("trip.geojson");
        assert_eq!(in_folder(file.clone()), file);
    }

    #[test]
    fn photos_are_found_next_to_the_journal() {
        let journal = Journal {
            path: PathBuf::from("/nas/photos/wanderers.geojson"),
            places: Vec::new(),
            home: None,
            not_trips: Vec::new(),
        };

        assert_eq!(
            journal.photo("2024/IMG_1234.jpg"),
            PathBuf::from("/nas/photos/2024/IMG_1234.jpg")
        );
    }

    #[test]
    fn home_is_read_from_the_collection() {
        let journal = r#"{ "type": "FeatureCollection", "features": [], "home": [17.03, 51.11] }"#;

        assert_eq!(
            home(&parse(journal).unwrap().1),
            Some(lon_lat(17.03, 51.11))
        );
        assert_eq!(home(&parse(SAMPLE).unwrap().1), None);
    }

    #[test]
    fn a_journal_without_home_or_times_which_are_not_trips_is_saved_without_them() {
        let json: serde_json::Value = serde_json::from_str(&serialize(&[], None, &[])).unwrap();

        assert!(json.get("home").is_none());
        assert!(json.get("not_trips").is_none());
    }

    /// Such as one edited by hand.
    #[test]
    fn a_time_which_is_not_a_trip_and_cannot_be_read_is_left_out() {
        let journal = serde_json::json!({
            "not_trips": [
                ["2025-07-12T10:00:00", "2025-07-15T13:05:00"],
                ["last summer", "2025-07-15T13:05:00"],
                ["2025-07-12T10:00:00"]
            ]
        });

        assert_eq!(not_trips(journal.as_object().unwrap()).len(), 1);
    }

    #[test]
    fn garbage_is_reported_as_such() {
        assert!(matches!(parse("not json at all"), Err(Error::Malformed(_))));
    }
}
