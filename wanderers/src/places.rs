//! The journal's places and the trips the photos tell of, as map data which every basemap's style
//! draws over the map.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Color32, Visuals};
use uuid::Uuid;
use walkers::{
    Color, Feature, FeatureLayer, Filter, Float, IconShape, Layout, MemorySource, Paint, Palette,
    Position, Source, SourceData, Style, StyleLayer, StyledSources, json,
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
    tone: Tone,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            source: MemorySource::new(Vec::new()),
            tone: Tone::Dark,
        }
    }
}

/// How light a basemap is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Light,
    Dark,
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

    /// These places, to be drawn over a basemap of `tone`.
    pub fn on(&self, tone: Tone) -> Self {
        Self {
            tone,
            ..self.clone()
        }
    }

    /// `style`, with the places drawn over everything it draws. Its own sources are yet to be
    /// added.
    pub fn over(&self, mut style: Style, egui_ctx: &egui::Context) -> StyledSources {
        let ink = Ink::new(self.tone, &egui_ctx.global_style().visuals);
        style.layers.extend(layers(&ink));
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

/// Colors of the names, as the journal panel shows the same places and trips.
struct Ink {
    /// A place's name: on a dark basemap, in the panel's strong text.
    place: Color,
    /// A trip's name, at half the opacity of a place's, as in the panel.
    trip: Color,
    /// Around a name, in the basemap's own background.
    halo: Color,
}

impl Ink {
    fn new(tone: Tone, visuals: &Visuals) -> Self {
        let (place, halo) = match tone {
            Tone::Light => (Color32::from_gray(0x1a), Palette::light().background),
            Tone::Dark => (visuals.strong_text_color(), Palette::dark().background),
        };
        Self {
            place: color_of(place),
            trip: color_of(place.gamma_multiply(0.5)),
            halo,
        }
    }
}

/// `color` as a style color.
fn color_of(color: Color32) -> Color {
    Color::from(color.to_hex().as_str())
}

/// Last in the style, so that they are placed before the basemap's labels. Names are apart from
/// the pins, and placed after all of them, so that a pin stays when its name does not fit.
fn layers(ink: &Ink) -> Vec<StyleLayer> {
    vec![
        // names of the trips not in the journal yet, beside the heads of their pins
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
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(13))),
                text_anchor: Some(json!("left")),
                text_offset: Some(json!([0.85, -1.15])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(ink.trip.clone()),
                text_halo_color: Some(ink.halo.clone()),
                text_halo_width: Some(Float(json!(1.6))),
                ..Default::default()
            }),
        },
        // names of the places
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
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(13))),
                text_anchor: Some(json!("left")),
                text_offset: Some(json!([0.85, -1.15])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(ink.place.clone()),
                text_halo_color: Some(ink.halo.clone()),
                text_halo_width: Some(Float(json!(1.6))),
                ..Default::default()
            }),
        },
        // the name of the highlighted trip, placed before the other names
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
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(15))),
                text_anchor: Some(json!("left")),
                text_offset: Some(json!([0.85, -1.35])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(ink.trip.clone()),
                text_halo_color: Some(ink.halo.clone()),
                text_halo_width: Some(Float(json!(1.6))),
                ..Default::default()
            }),
        },
        // the names of the highlighted places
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
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(15))),
                text_anchor: Some(json!("left")),
                text_offset: Some(json!([0.85, -1.35])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(ink.place.clone()),
                text_halo_color: Some(ink.halo.clone()),
                text_halo_width: Some(Float(json!(1.6))),
                ..Default::default()
            }),
        },
        // a pin on each trip not in the journal yet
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
                ..Default::default()
            },
            paint: None,
        },
        // a pin on each place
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
                ..Default::default()
            },
            paint: None,
        },
        // the highlighted trip's pin, placed before the other pins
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
                ..Default::default()
            },
            paint: None,
        },
        // the highlighted places' pins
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
                ..Default::default()
            },
            paint: None,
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

/// Radius of a pin's head, in points, for the pin of a place.
const HEAD: f32 = 6.5;

/// How far above its tip the middle of a pin's head is, in points, for the pin of a place.
const HEIGHT: f32 = 15.0;

/// How much bigger the pin of what is highlighted is.
const BIGGER: f32 = 1.35;

fn icons() -> [(String, Vec<IconShape>); 5] {
    [
        (PLACE.to_owned(), pin(1.0, "#d7263d")),
        (TRIP.to_owned(), hollow_pin(1.0, "#d7263d")),
        (HIGHLIGHTED_TRIP.to_owned(), hollow_pin(BIGGER, "#d7263d")),
        (HIGHLIGHTED.to_owned(), pin(BIGGER, "#d7263d")),
        (PENDING.to_owned(), pin(1.0, "#e06c00")),
    ]
}

/// A pin of `color`, `scale` times the size of a place's, standing on its tip. It is outlined in
/// white, has a white dot in its head, and casts a shadow.
fn pin(scale: f32, color: &str) -> Vec<IconShape> {
    let head = [0.0, -HEIGHT * scale];
    vec![
        shadow(scale),
        // Twice as wide as the outline, as the pin covers half of it.
        IconShape::line(teardrop(scale), "#ffffff", 2.4),
        IconShape::fill(teardrop(scale), color),
        IconShape::fill(ellipse(head, 2.4 * scale, 2.4 * scale), "#ffffff"),
    ]
}

/// A white pin, `scale` times the size of a place's, standing on its tip. It is outlined in
/// `color`, has a dot of it in its head, and casts a shadow.
fn hollow_pin(scale: f32, color: &str) -> Vec<IconShape> {
    let head = [0.0, -HEIGHT * scale];
    vec![
        shadow(scale),
        IconShape::fill(teardrop(scale), "#ffffff"),
        IconShape::line(teardrop(scale), color, 1.6),
        IconShape::fill(ellipse(head, 2.4 * scale, 2.4 * scale), color),
    ]
}

/// The shadow a pin `scale` times the size of a place's casts around its tip.
fn shadow(scale: f32) -> IconShape {
    IconShape::fill(ellipse([0.0, 0.0], 4.5 * scale, 1.6 * scale), "#00000060")
}

/// The outline of a pin `scale` times the size of a place's: its tip where it stands, and its
/// round head above.
fn teardrop(scale: f32) -> Vec<[f32; 2]> {
    let (radius, height) = (HEAD * scale, HEIGHT * scale);

    // Where the sides, straight from the tip, touch the head.
    let turn = (radius / height).acos();
    let (from, to) = (FRAC_PI_2 + turn, FRAC_PI_2 - turn + TAU);

    let mut points = vec![[0.0, 0.0]];
    points.extend((0..=32).map(|step| {
        let angle = from + (to - from) * step as f32 / 32.0;
        [radius * angle.cos(), -height + radius * angle.sin()]
    }));
    points.push([0.0, 0.0]);
    points
}

/// Points around an ellipse with its middle at `center`, `width` and `height` points from it.
fn ellipse(center: [f32; 2], width: f32, height: f32) -> Vec<[f32; 2]> {
    (0..=32)
        .map(|step| {
            let angle = step as f32 / 32.0 * TAU;
            [
                center[0] + width * angle.cos(),
                center[1] + height * angle.sin(),
            ]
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

    #[test]
    fn names_are_dark_on_a_light_basemap_and_light_on_a_dark_one() {
        let visuals = Visuals::dark();
        let light = Ink::new(Tone::Light, &visuals);
        let dark = Ink::new(Tone::Dark, &visuals);

        assert_eq!(light.place.0, json!("#1a1a1aff"));
        assert_eq!(light.halo.0, Palette::light().background.0);
        assert_eq!(dark.place.0, json!("#ffffffff"));
        assert_eq!(dark.halo.0, Palette::dark().background.0);
    }

    #[test]
    fn a_trip_is_named_at_half_the_opacity_of_a_place_as_in_the_panel() {
        let ink = Ink::new(Tone::Dark, &Visuals::dark());

        assert_eq!(ink.trip.0, json!("#ffffff80"));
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
