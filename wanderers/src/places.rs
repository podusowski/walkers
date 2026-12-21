//! The journal's places and the trips the photos tell of, as map data which every basemap's style
//! draws over the map.

use uuid::Uuid;
use walkers::{
    Feature, FeatureLayer, Filter, Float, IconShape, Layout, MemorySource, Paint, Position, Source,
    SourceData, Style, StyleLayer, StyledSources, json,
};

use crate::journal::Place;
use crate::trips::Trip;

/// Name of the source, and of its only layer.
const PLACES: &str = "places";

/// Names of the icons, kept apart from those of the basemaps' styles.
const PLACE: &str = "journal_place";
const TRIP: &str = "journal_trip";
const HIGHLIGHTED_TRIP: &str = "journal_highlighted_trip";
const PENDING: &str = "journal_pending";
const HIGHLIGHTED: &str = "journal_highlighted";

/// The places, the trips not in the journal yet, and the new place being added, as features.
/// Clones share them.
#[derive(Clone)]
pub struct Places {
    source: MemorySource,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            source: MemorySource::new(Vec::new()),
        }
    }
}

impl Places {
    /// Draw `places` and `trips` from now on, and the new place being added at `pending`. The
    /// `highlighted` ones stand out.
    /// Returns whether that is not what was drawn already.
    pub fn show(
        &self,
        places: &[Place],
        trips: &[Trip],
        pending: Option<Position>,
        highlighted: &[Marker],
    ) -> bool {
        let trips = trips.iter().enumerate().map(|(index, trip)| {
            let mut feature = Feature::new(trip.position).with_property("trip", index);
            if let Some(name) = &trip.name {
                feature = feature.with_property("name", name.as_str());
            }
            if highlighted.contains(&Marker::Trip(index)) {
                feature = feature.with_property("highlighted", true);
            }
            feature
        });
        let features = places
            .iter()
            .map(|place| {
                let feature = Feature::new(place.position)
                    .with_property("id", place.id.to_string())
                    .with_property("name", place.name.as_str());
                if highlighted.contains(&Marker::Place(place.id)) {
                    feature.with_property("highlighted", true)
                } else {
                    feature
                }
            })
            .chain(trips)
            .chain(pending.map(|position| Feature::new(position).with_property("pending", true)))
            .collect();
        let layers = vec![FeatureLayer::new(PLACES, features)];

        // Set only when it changed, as new data has the basemaps index it again.
        if matches!(&*self.source.data(), SourceData::Features(drawn) if *drawn == layers) {
            return false;
        }
        self.source.set(layers);
        true
    }

    /// `style`, with the places drawn over everything it draws. Its own sources are yet to be
    /// added.
    pub fn over(&self, mut style: Style, egui_ctx: &egui::Context) -> StyledSources {
        style.layers.extend(layers());
        style.icons.extend(icons());
        StyledSources::new(style, egui_ctx.to_owned()).with_source(PLACES, self.source.clone())
    }
}

/// What is drawn on the map, and can be clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Marker {
    /// A place of the journal, by its id.
    Place(Uuid),

    /// A trip the photos tell of, by its place among them.
    Trip(usize),
}

/// The topmost marker which `basemap` draws at `position`, with the map at `zoom`. The place being
/// added has none.
pub fn at(basemap: &mut StyledSources, position: Position, zoom: f64) -> Option<Marker> {
    basemap
        .features_at(position, zoom)
        .into_iter()
        .filter(|found| found.source == PLACES)
        .find_map(|found| {
            let properties = &found.feature.properties;
            if let Some(index) = properties.get("trip") {
                return Some(Marker::Trip(index.as_u64()? as usize));
            }
            let id = Uuid::parse_str(properties.get("id")?.as_str()?).ok()?;
            Some(Marker::Place(id))
        })
}

/// Last in the style, so that they are placed before the basemap's labels.
fn layers() -> Vec<StyleLayer> {
    vec![
        // trips not in the journal yet, a ring on each, first so that places are placed before them
        StyleLayer::Symbol {
            source: Some(PLACES.into()),
            source_layer: PLACES.into(),
            minzoom: None,
            filter: Some(Filter(json!([
                "all",
                ["has", "trip"],
                ["!has", "highlighted"]
            ]))),
            layout: Layout {
                icon_image: Some(json!(TRIP)),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(13))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 0.6])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some("#707070".into()),
                text_halo_color: Some("#ffffff".into()),
                text_halo_width: Some(Float(json!(1.5))),
                ..Default::default()
            }),
        },
        // places, a dot on each, named under it
        StyleLayer::Symbol {
            source: Some(PLACES.into()),
            source_layer: PLACES.into(),
            minzoom: None,
            filter: Some(Filter(json!([
                "all",
                ["!has", "trip"],
                ["!has", "pending"],
                ["!has", "highlighted"]
            ]))),
            layout: Layout {
                icon_image: Some(json!(PLACE)),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(13))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 0.6])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some("#202020".into()),
                text_halo_color: Some("#ffffff".into()),
                text_halo_width: Some(Float(json!(1.5))),
                ..Default::default()
            }),
        },
        // the highlighted trip, after the places so that it is placed before them
        StyleLayer::Symbol {
            source: Some(PLACES.into()),
            source_layer: PLACES.into(),
            minzoom: None,
            filter: Some(Filter(json!([
                "all",
                ["has", "trip"],
                ["has", "highlighted"]
            ]))),
            layout: Layout {
                icon_image: Some(json!(HIGHLIGHTED_TRIP)),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(15))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 0.7])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some("#707070".into()),
                text_halo_color: Some("#ffffff".into()),
                text_halo_width: Some(Float(json!(1.5))),
                ..Default::default()
            }),
        },
        // the highlighted places, after the others so that their names are placed first
        StyleLayer::Symbol {
            source: Some(PLACES.into()),
            source_layer: PLACES.into(),
            minzoom: None,
            filter: Some(Filter(json!([
                "all",
                ["!has", "trip"],
                ["has", "highlighted"]
            ]))),
            layout: Layout {
                icon_image: Some(json!(HIGHLIGHTED)),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(15))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 0.7])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some("#202020".into()),
                text_halo_color: Some("#ffffff".into()),
                text_halo_width: Some(Float(json!(1.5))),
                ..Default::default()
            }),
        },
        // the place being added, last so that nothing hides it
        StyleLayer::Symbol {
            source: Some(PLACES.into()),
            source_layer: PLACES.into(),
            minzoom: None,
            filter: Some(Filter(json!(["has", "pending"]))),
            layout: Layout {
                icon_image: Some(json!(PENDING)),
                ..Default::default()
            },
            paint: None,
        },
    ]
}

fn icons() -> [(String, Vec<IconShape>); 5] {
    [
        (PLACE.to_owned(), dot(5.0, "#d7263d")),
        (TRIP.to_owned(), ring(5.0, "#d7263d")),
        (HIGHLIGHTED_TRIP.to_owned(), ring(8.0, "#d7263d")),
        (HIGHLIGHTED.to_owned(), dot(8.0, "#d7263d")),
        (PENDING.to_owned(), dot(7.0, "#e06c00")),
    ]
}

/// A dot of `color`, `radius` points from where it stands, outlined in white.
fn dot(radius: f32, color: &str) -> Vec<IconShape> {
    let circle = circle(radius);
    vec![
        // Twice as wide as the outline, as the dot covers half of it.
        IconShape::line(circle.clone(), "#ffffff", 3.0),
        IconShape::fill(circle, color),
    ]
}

/// A white dot, `radius` points from where it stands, outlined in `color`.
fn ring(radius: f32, color: &str) -> Vec<IconShape> {
    let circle = circle(radius);
    vec![
        IconShape::fill(circle.clone(), "#ffffff"),
        IconShape::line(circle, color, 2.0),
    ]
}

/// Points around a circle, `radius` points from where it stands.
fn circle(radius: f32) -> Vec<[f32; 2]> {
    (0..=24)
        .map(|step| {
            let angle = step as f32 / 24.0 * std::f32::consts::TAU;
            [radius * angle.cos(), radius * angle.sin()]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use walkers::{Value, lon_lat};

    use super::*;

    /// The features drawn, as their properties.
    fn shown(places: &Places) -> Vec<Vec<(String, Value)>> {
        let SourceData::Features(layers) = &*places.source.data() else {
            panic!("no features");
        };
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].name, PLACES);

        layers[0]
            .features
            .iter()
            .map(|feature| {
                let mut properties: Vec<_> = feature.properties.clone().into_iter().collect();
                properties.sort_by(|a, b| a.0.cmp(&b.0));
                properties
            })
            .collect()
    }

    #[test]
    fn a_place_is_shown_with_its_id_and_name() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");

        places.show(std::slice::from_ref(&rynek), &[], None, &[]);

        assert_eq!(
            shown(&places),
            [[
                ("id".to_owned(), Value::from(rynek.id.to_string())),
                ("name".to_owned(), Value::from("Rynek")),
            ]]
        );
    }

    #[test]
    fn the_place_being_added_is_shown_after_the_others() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");

        places.show(&[rynek], &[], Some(lon_lat(17.0, 51.0)), &[]);

        let shown = shown(&places);
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[1], [("pending".to_owned(), Value::from(true))]);
    }

    #[test]
    fn a_highlighted_place_is_marked_so() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");
        let sniezka = Place::new(lon_lat(15.7400, 50.7360), "Śnieżka");

        places.show(
            &[rynek.clone(), sniezka],
            &[],
            None,
            &[Marker::Place(rynek.id)],
        );

        let shown = shown(&places);
        assert!(shown[0].contains(&("highlighted".to_owned(), Value::from(true))));
        assert!(!shown[1].iter().any(|(key, _)| key == "highlighted"));
    }

    #[test]
    fn a_highlighted_place_is_found_too() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");
        places.show(
            std::slice::from_ref(&rynek),
            &[],
            None,
            &[Marker::Place(rynek.id)],
        );

        assert_eq!(
            at(&mut drawn(&places), rynek.position, 16.0),
            Some(Marker::Place(rynek.id))
        );
    }

    /// Places drawn over nothing.
    fn drawn(places: &Places) -> StyledSources {
        places.over(Style::default(), &egui::Context::default())
    }

    #[test]
    fn a_place_is_found_where_it_is_drawn() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");
        places.show(std::slice::from_ref(&rynek), &[], None, &[]);

        assert_eq!(
            at(&mut drawn(&places), rynek.position, 16.0),
            Some(Marker::Place(rynek.id))
        );
        assert_eq!(at(&mut drawn(&places), lon_lat(17.0, 51.0), 16.0), None);
    }

    /// It is not in the journal yet, so there is nothing to open.
    #[test]
    fn the_place_being_added_is_not_found() {
        let places = Places::default();
        places.show(&[], &[], Some(lon_lat(17.0321, 51.1101)), &[]);

        assert_eq!(
            at(&mut drawn(&places), lon_lat(17.0321, 51.1101), 16.0),
            None
        );
    }

    fn tatry() -> Trip {
        Trip {
            photos: vec!["2025/Tatry/1.jpg".to_owned()],
            position: lon_lat(20.07, 49.20),
            first: "2025-07-12T10:00:00".parse().unwrap(),
            last: "2025-07-15T18:00:00".parse().unwrap(),
            name: Some("Tatry".to_owned()),
        }
    }

    #[test]
    fn a_trip_is_shown_with_its_name_after_the_places() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");

        places.show(&[rynek], &[tatry()], None, &[]);

        let shown = shown(&places);
        assert_eq!(shown.len(), 2);
        assert_eq!(
            shown[1],
            [
                ("name".to_owned(), Value::from("Tatry")),
                ("trip".to_owned(), Value::from(0)),
            ]
        );
    }

    #[test]
    fn a_trip_is_found_by_its_place_among_the_trips() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");
        places.show(&[rynek], &[tatry()], None, &[]);

        assert_eq!(
            at(&mut drawn(&places), tatry().position, 16.0),
            Some(Marker::Trip(0))
        );
    }

    #[test]
    fn a_highlighted_trip_is_marked_so() {
        let places = Places::default();

        places.show(&[], &[tatry(), tatry()], None, &[Marker::Trip(1)]);

        let shown = shown(&places);
        assert!(!shown[0].iter().any(|(key, _)| key == "highlighted"));
        assert!(shown[1].contains(&("highlighted".to_owned(), Value::from(true))));
    }

    #[test]
    fn only_what_differs_from_what_is_drawn_is_a_change() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");

        assert!(places.show(std::slice::from_ref(&rynek), &[], None, &[]));
        assert!(!places.show(std::slice::from_ref(&rynek), &[], None, &[]));
        assert!(places.show(
            std::slice::from_ref(&rynek),
            &[],
            None,
            &[Marker::Place(rynek.id)]
        ));
    }
}
