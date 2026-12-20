//! The journal's places, as map data which every basemap's style draws over the map.

use uuid::Uuid;
use walkers::{
    Feature, FeatureLayer, Filter, Float, IconShape, Layout, MemorySource, Paint, Position, Style,
    StyleLayer, StyledSources, json,
};

use crate::journal::Place;

/// Name of the source, and of its only layer.
const PLACES: &str = "places";

/// Names of the icons, kept apart from those of the basemaps' styles.
const PLACE: &str = "journal_place";
const PENDING: &str = "journal_pending";

/// The places, and the one being named, as features. Clones share them.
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
    /// Draw `places` from now on, and the one being named at `pending`.
    pub fn show(&self, places: &[Place], pending: Option<Position>) {
        let features = places
            .iter()
            .map(|place| {
                Feature::new(place.position)
                    .with_property("id", place.id.to_string())
                    .with_property("name", place.name.as_str())
            })
            .chain(pending.map(|position| Feature::new(position).with_property("pending", true)))
            .collect();

        self.source.set(vec![FeatureLayer::new(PLACES, features)]);
    }

    /// Id of the topmost place which `basemap` draws at `position`, with the map at `zoom`. The
    /// place being named has none.
    pub fn at(&self, basemap: &mut StyledSources, position: Position, zoom: f64) -> Option<Uuid> {
        basemap
            .features_at(position, zoom)
            .into_iter()
            .filter(|found| found.source == PLACES)
            .find_map(|found| Uuid::parse_str(found.feature.properties.get("id")?.as_str()?).ok())
    }

    /// `style`, with the places drawn over everything it draws. Its own sources are yet to be
    /// added.
    pub fn over(&self, mut style: Style, egui_ctx: &egui::Context) -> StyledSources {
        style.layers.extend(layers());
        style.icons.extend(icons());
        StyledSources::new(style, egui_ctx.to_owned()).with_source(PLACES, self.source.clone())
    }
}

/// Last in the style, so that they are placed before the basemap's labels.
fn layers() -> Vec<StyleLayer> {
    vec![
        // places, a dot on each, named under it
        StyleLayer::Symbol {
            source: Some(PLACES.into()),
            source_layer: PLACES.into(),
            minzoom: None,
            filter: Some(Filter(json!(["!has", "pending"]))),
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
        // the place being named, last so that nothing hides it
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

fn icons() -> [(String, Vec<IconShape>); 2] {
    [
        (PLACE.to_owned(), dot(5.0, "#d7263d")),
        (PENDING.to_owned(), dot(7.0, "#e06c00")),
    ]
}

/// A dot of `color`, `radius` points from where it stands, outlined in white.
fn dot(radius: f32, color: &str) -> Vec<IconShape> {
    let circle = |radius: f32| -> Vec<[f32; 2]> {
        (0..=24)
            .map(|step| {
                let angle = step as f32 / 24.0 * std::f32::consts::TAU;
                [radius * angle.cos(), radius * angle.sin()]
            })
            .collect()
    };

    vec![
        // Twice as wide as the outline, as the dot covers half of it.
        IconShape::line(circle(radius), "#ffffff", 3.0),
        IconShape::fill(circle(radius), color),
    ]
}

#[cfg(test)]
mod tests {
    use walkers::{Source as _, SourceData, Value, lon_lat};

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

        places.show(std::slice::from_ref(&rynek), None);

        assert_eq!(
            shown(&places),
            [[
                ("id".to_owned(), Value::from(rynek.id.to_string())),
                ("name".to_owned(), Value::from("Rynek")),
            ]]
        );
    }

    #[test]
    fn the_place_being_named_is_shown_after_the_others() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");

        places.show(&[rynek], Some(lon_lat(17.0, 51.0)));

        let shown = shown(&places);
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[1], [("pending".to_owned(), Value::from(true))]);
    }

    #[test]
    fn showing_again_replaces_what_was_shown() {
        let places = Places::default();
        places.show(&[Place::new(lon_lat(17.0321, 51.1101), "Rynek")], None);

        places.show(&[], None);

        assert!(shown(&places).is_empty());
    }

    /// Places drawn over nothing.
    fn drawn(places: &Places) -> StyledSources {
        places.over(Style::default(), &egui::Context::default())
    }

    #[test]
    fn a_place_is_found_where_it_is_drawn() {
        let places = Places::default();
        let rynek = Place::new(lon_lat(17.0321, 51.1101), "Rynek");
        places.show(std::slice::from_ref(&rynek), None);

        assert_eq!(
            places.at(&mut drawn(&places), rynek.position, 16.0),
            Some(rynek.id)
        );
        assert_eq!(
            places.at(&mut drawn(&places), lon_lat(17.0, 51.0), 16.0),
            None
        );
    }

    /// Clicking it again moves it, rather than picking it.
    #[test]
    fn the_place_being_named_is_not_found() {
        let places = Places::default();
        places.show(&[], Some(lon_lat(17.0321, 51.1101)));

        assert_eq!(
            places.at(&mut drawn(&places), lon_lat(17.0321, 51.1101), 16.0),
            None
        );
    }

    /// Every basemap draws the places from the same features.
    #[test]
    fn clones_show_the_same_places() {
        let places = Places::default();
        let clone = places.clone();

        places.show(&[Place::new(lon_lat(17.0321, 51.1101), "Rynek")], None);

        assert_eq!(shown(&clone).len(), 1);
    }
}
