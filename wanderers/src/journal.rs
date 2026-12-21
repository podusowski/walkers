//! Reading and writing the journal file.
//!
//! The journal is a GeoJSON `FeatureCollection` of `Point` features. Its `properties` have no
//! schema, so the format can gain fields without migrations, and anything we do not understand
//! survives a load-save round trip untouched. Each feature's `id` is the place's UUID. Home, once
//! set, is a `home` member of the collection, as `[longitude, latitude]`. Times which are not
//! journeys are a `not_trips` member, as pairs of the first and the last moment, such as
//! `["2025-07-12T10:00:00", "2025-07-15T13:05:00"]`. Journeys are a `journeys` member, as objects
//! with their own `id`, and a place on one has the journey's `id` as its `journey` property.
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
// Named before there were journeys, and kept so, so that older journals still read.
const NOT_JOURNEYS: &str = "not_trips";
const JOURNEYS: &str = "journeys";
const JOURNEY: &str = "journey";
const JOURNEY_ID: &str = "id";
const FIRST: &str = "first";
const LAST: &str = "last";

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

    /// The journey the place was visited on, by its id.
    pub journey: Option<Uuid>,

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
            journey: None,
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

        Some(Self {
            // Places from before ids, and ids given by other tools, get a new one.
            id: id.unwrap_or_else(Uuid::new_v4),
            position: lon_lat(longitude, latitude),
            name: take_name(&mut properties),
            date: take(&mut properties, DATE),
            photos: take_photos(&mut properties),
            journey: take(&mut properties, JOURNEY),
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
        if let Some(journey) = self.journey {
            properties.insert(JOURNEY.to_owned(), journey.to_string().into());
        }

        Feature {
            id: Some(Id::String(self.id.to_string())),
            geometry: Some(Geometry::new_point([self.position.x(), self.position.y()])),
            properties: Some(properties),
            ..Default::default()
        }
    }
}

/// A journey away from home, such as a week on an island, on which places were visited.
#[derive(Debug, Clone, PartialEq)]
pub struct Journey {
    /// Stays the same across saves. No two journeys in a journal have the same one.
    pub id: Uuid,
    pub name: String,

    /// The first and the last day of the journey. Saved as `YYYY-MM-DD`.
    pub first: Option<Date>,
    pub last: Option<Date>,

    /// Photos of the journey which are in none of its places, such as those which do not tell
    /// where they were taken. Paths within the journal's folder, with `/` between folders.
    pub photos: Vec<String>,

    /// Members we do not understand, kept so that saving does not destroy them.
    unknown_members: JsonObject,
}

impl Journey {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            first: None,
            last: None,
            photos: Vec::new(),
            unknown_members: JsonObject::new(),
        }
    }

    fn from_object(mut members: JsonObject) -> Self {
        Self {
            // Journeys written by hand, and ids given by other tools, get a new one.
            id: take(&mut members, JOURNEY_ID).unwrap_or_else(Uuid::new_v4),
            name: take_name(&mut members),
            first: take(&mut members, FIRST),
            last: take(&mut members, LAST),
            photos: take_photos(&mut members),
            unknown_members: members,
        }
    }

    fn to_object(&self) -> JsonObject {
        let mut members = self.unknown_members.clone();
        members.insert(JOURNEY_ID.to_owned(), self.id.to_string().into());
        members.insert(NAME.to_owned(), self.name.to_owned().into());
        if let Some(first) = self.first {
            members.insert(FIRST.to_owned(), first.to_string().into());
        }
        if let Some(last) = self.last {
            members.insert(LAST.to_owned(), last.to_string().into());
        }
        if !self.photos.is_empty() {
            members.insert(PHOTOS.to_owned(), self.photos.clone().into());
        }
        members
    }
}

/// The name in `object`, taken out of it. A name which is not text is written out as text.
fn take_name(object: &mut JsonObject) -> String {
    object
        .remove(NAME)
        .and_then(|name| match name {
            serde_json::Value::String(name) => Some(name),
            // A number is still a reasonable label, whereas `null` is not.
            other => (!other.is_null()).then(|| other.to_string()),
        })
        .unwrap_or_default()
}

/// The text at `key` in `object`, read as a `T`, and taken out of it. One which cannot be read
/// stays in it, so that it is saved back.
fn take<T: std::str::FromStr>(object: &mut JsonObject, key: &str) -> Option<T> {
    let value = object.get(key)?.as_str()?.parse().ok()?;
    object.remove(key);
    Some(value)
}

/// The photos in `object`, taken out of it. Ones which cannot be read stay in it, so that they are
/// saved back.
fn take_photos(object: &mut JsonObject) -> Vec<String> {
    let photos = match object.get(PHOTOS) {
        Some(serde_json::Value::Array(photos)) => photos
            .iter()
            .map(|photo| photo.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>(),
        _ => None,
    };
    if photos.is_some() {
        object.remove(PHOTOS);
    }
    photos.unwrap_or_default()
}

/// All the places and journeys, and where they came from.
#[derive(Default)]
pub struct Journal {
    pub path: PathBuf,
    pub places: Vec<Place>,
    pub journeys: Vec<Journey>,

    /// Where the traveller lives, so that journeys are what is away from it.
    pub home: Option<Position>,

    /// From when to when photos were taken which are not a journey, in the time of the camera.
    pub not_journeys: Vec<[DateTime; 2]>,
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
            journeys: journeys(&members)?,
            home: home(&members),
            not_journeys: not_journeys(&members),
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

        let contents = self.serialize();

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

    fn serialize(&self) -> String {
        let mut members = JsonObject::new();
        if let Some(home) = self.home {
            members.insert(HOME.to_owned(), vec![home.x(), home.y()].into());
        }
        if !self.not_journeys.is_empty() {
            let spans = self
                .not_journeys
                .iter()
                .map(|span| span.map(|moment| moment.to_string()).to_vec())
                .collect::<Vec<_>>();
            members.insert(NOT_JOURNEYS.to_owned(), spans.into());
        }
        if !self.journeys.is_empty() {
            let journeys = self
                .journeys
                .iter()
                .map(|journey| serde_json::Value::Object(journey.to_object()))
                .collect::<Vec<_>>();
            members.insert(JOURNEYS.to_owned(), journeys.into());
        }

        let collection = FeatureCollection {
            bbox: None,
            features: self.places.iter().map(Place::to_feature).collect(),
            foreign_members: (!members.is_empty()).then_some(members),
        };

        // Pretty printed, because a journal is something one might want to read, diff or edit by
        // hand.
        format!("{:#}\n", GeoJson::FeatureCollection(collection))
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

/// The `not_journeys` member of a journal. Spans which cannot be read are left out.
fn not_journeys(members: &JsonObject) -> Vec<[DateTime; 2]> {
    let Some(spans) = members
        .get(NOT_JOURNEYS)
        .and_then(serde_json::Value::as_array)
    else {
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

/// The `journeys` member of a journal. Entries which are not objects are left out.
fn journeys(members: &JsonObject) -> Result<Vec<Journey>, Error> {
    let Some(entries) = members.get(JOURNEYS).and_then(serde_json::Value::as_array) else {
        return Ok(Vec::new());
    };
    let journeys: Vec<Journey> = entries
        .iter()
        .filter_map(|entry| Some(Journey::from_object(entry.as_object()?.clone())))
        .collect();

    let mut ids = HashSet::new();
    if let Some(journey) = journeys.iter().find(|journey| !ids.insert(journey.id)) {
        return Err(Error::RepeatedJourneyId(journey.id));
    }
    Ok(journeys)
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

    #[error("more than one journey in the journal has the id {0}")]
    RepeatedJourneyId(Uuid),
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

    /// A journal of `places`, and nothing else.
    fn of(places: Vec<Place>) -> Journal {
        Journal {
            places,
            ..Default::default()
        }
    }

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
        assert_eq!(parse(&of(places.clone()).serialize()).unwrap().0, places);
    }

    #[test]
    fn saving_creates_a_journal_which_can_be_read_back() {
        let path = std::env::temp_dir()
            .join(format!("wanderers-{}", std::process::id()))
            .join("journal.geojson");

        let (journey, timanfaya) = lanzarote();
        let journal = Journal {
            path: path.to_owned(),
            places: vec![Place::new(lon_lat(17.0321, 51.1101), "Rynek"), timanfaya],
            journeys: vec![journey],
            home: Some(lon_lat(17.03, 51.11)),
            not_journeys: vec![[
                jiff::civil::date(2025, 7, 12).at(10, 0, 0, 0),
                jiff::civil::date(2025, 7, 15).at(13, 5, 0, 0),
            ]],
        };
        journal.save().unwrap();

        let loaded = Journal::load(&path).unwrap();
        assert_eq!(loaded.places, journal.places);
        assert_eq!(loaded.journeys, journal.journeys);
        assert_eq!(loaded.home, journal.home);
        assert_eq!(loaded.not_journeys, journal.not_journeys);

        // Saving again has to overwrite the journal, not append to it.
        journal.save().unwrap();
        assert_eq!(Journal::load(&path).unwrap().places.len(), 2);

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

        let saved = of(parse(from_the_future).unwrap().0).serialize();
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
        let saved = of(vec![place.clone()]).serialize();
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
            ..Default::default()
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
    fn a_journal_without_home_or_times_which_are_not_journeys_is_saved_without_them() {
        let json: serde_json::Value = serde_json::from_str(&of(Vec::new()).serialize()).unwrap();

        assert!(json.get("home").is_none());
        assert!(json.get("not_trips").is_none());
    }

    /// Such as one edited by hand.
    #[test]
    fn a_time_which_is_not_a_journey_and_cannot_be_read_is_left_out() {
        let journal = serde_json::json!({
            "not_trips": [
                ["2025-07-12T10:00:00", "2025-07-15T13:05:00"],
                ["last summer", "2025-07-15T13:05:00"],
                ["2025-07-12T10:00:00"]
            ]
        });

        assert_eq!(not_journeys(journal.as_object().unwrap()).len(), 1);
    }

    /// A week on Lanzarote, and a place visited on it.
    fn lanzarote() -> (Journey, Place) {
        let journey = Journey {
            id: Uuid::new_v4(),
            name: "Lanzarote".to_owned(),
            first: Some(jiff::civil::date(2026, 11, 2)),
            last: Some(jiff::civil::date(2026, 11, 9)),
            photos: vec!["2026/Lanzarote/IMG_0398.jpg".to_owned()],
            unknown_members: JsonObject::new(),
        };

        let mut place = Place::new(lon_lat(-13.75, 29.01), "Timanfaya");
        place.date = Some(jiff::civil::date(2026, 11, 4));
        place.journey = Some(journey.id);
        (journey, place)
    }

    /// The journal, as it is saved.
    fn json(journal: &Journal) -> serde_json::Value {
        serde_json::from_str(&journal.serialize()).unwrap()
    }

    /// The journeys of a journal with only a `journeys` member, holding `journeys`.
    fn with_journeys(journeys: serde_json::Value) -> Result<Vec<Journey>, Error> {
        let journal = serde_json::json!({ "journeys": journeys });
        self::journeys(journal.as_object().unwrap())
    }

    #[test]
    fn a_journey_is_saved_beside_the_places_which_name_it() {
        let (journey, place) = lanzarote();
        let mut journal = of(vec![place]);
        journal.journeys = vec![journey.clone()];

        let json = json(&journal);

        assert_eq!(
            json["journeys"],
            serde_json::json!([{
                "id": journey.id.to_string(),
                "name": "Lanzarote",
                "first": "2026-11-02",
                "last": "2026-11-09",
                "photos": ["2026/Lanzarote/IMG_0398.jpg"]
            }])
        );
        assert_eq!(
            json["features"][0]["properties"]["journey"],
            journey.id.to_string()
        );
    }

    #[test]
    fn journeys_survive_a_round_trip() {
        let (journey, place) = lanzarote();
        let mut journal = of(vec![place]);
        journal.journeys = vec![journey];

        let saved = journal.serialize();
        let (places, members) = parse(&saved).unwrap();

        assert_eq!(places, journal.places);
        assert_eq!(journeys(&members).unwrap(), journal.journeys);
    }

    #[test]
    fn a_journal_without_journeys_is_saved_without_them() {
        assert!(json(&of(Vec::new())).get("journeys").is_none());
    }

    #[test]
    fn places_can_have_no_journey() {
        let place = with_properties(r#"{ "name": "Rynek" }"#);

        assert_eq!(place.journey, None);
        assert!(saved(&place)["properties"].get("journey").is_none());
    }

    /// Such as one written by hand, which is not ours to throw away.
    #[test]
    fn a_journey_of_a_place_which_cannot_be_read_is_kept_as_it_is() {
        let place = with_properties(r#"{ "name": "Rynek", "journey": "Lanzarote" }"#);

        assert_eq!(place.journey, None);
        assert_eq!(saved(&place)["properties"]["journey"], "Lanzarote");
    }

    /// The whole point of picking a schema-less format, as for places.
    #[test]
    fn members_of_a_journey_from_a_newer_version_are_not_dropped() {
        let journeys = with_journeys(serde_json::json!([{
            "id": ID,
            "name": "Lanzarote",
            "first": "2026-11-02",
            "cover": "2026/Lanzarote/IMG_0412.jpg"
        }]))
        .unwrap();
        let mut journal = of(Vec::new());
        journal.journeys = journeys;

        let json = json(&journal);

        assert_eq!(json["journeys"][0]["cover"], "2026/Lanzarote/IMG_0412.jpg");
        assert_eq!(json["journeys"][0]["first"], "2026-11-02");
    }

    /// Such as one written by hand.
    #[test]
    fn a_journey_without_an_id_gets_one() {
        let journeys = with_journeys(serde_json::json!([
            { "name": "Lanzarote" },
            { "id": 7, "name": "Tenerife" }
        ]))
        .unwrap();

        assert_ne!(journeys[0].id, journeys[1].id);
        let mut journal = of(Vec::new());
        journal.journeys = journeys.clone();
        assert_eq!(
            json(&journal)["journeys"][1]["id"],
            journeys[1].id.to_string()
        );
    }

    #[test]
    fn a_journey_is_read_with_its_days_and_photos() {
        let journeys = with_journeys(serde_json::json!([{
            "id": ID,
            "name": "Lanzarote",
            "first": "2026-11-02",
            "last": "2026-11-09",
            "photos": ["2026/Lanzarote/IMG_0398.jpg"]
        }]))
        .unwrap();

        assert_eq!(journeys[0].id.to_string(), ID);
        assert_eq!(journeys[0].name, "Lanzarote");
        assert_eq!(journeys[0].first, Some(jiff::civil::date(2026, 11, 2)));
        assert_eq!(journeys[0].last, Some(jiff::civil::date(2026, 11, 9)));
        assert_eq!(journeys[0].photos, ["2026/Lanzarote/IMG_0398.jpg"]);
    }

    #[test]
    fn a_repeated_journey_id_is_reported() {
        let journey = serde_json::json!({ "id": ID, "name": "Lanzarote" });

        assert!(matches!(
            with_journeys(serde_json::json!([journey, journey])),
            Err(Error::RepeatedJourneyId(id)) if id.to_string() == ID
        ));
    }

    #[test]
    fn garbage_is_reported_as_such() {
        assert!(matches!(parse("not json at all"), Err(Error::Malformed(_))));
    }
}
