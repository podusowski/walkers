use std::sync::Arc;

use geojson::{GeoJson, JsonObject};
use log::warn;
use walkers::{Feature, FeatureLayer, Source, SourceData, geo_types::Geometry};

/// Features of a GeoJSON document, in a single layer, which style layers draw from when they leave
/// their `source-layer` empty.
pub struct GeoJsonSource {
    data: Arc<SourceData>,
}

impl GeoJsonSource {
    pub fn new(geojson: GeoJson) -> Self {
        let features = match geojson {
            GeoJson::Geometry(geometry) => feature(Some(geometry), None).into_iter().collect(),
            GeoJson::Feature(one) => feature(one.geometry, one.properties).into_iter().collect(),
            GeoJson::FeatureCollection(collection) => collection
                .features
                .into_iter()
                .filter_map(|one| feature(one.geometry, one.properties))
                .collect(),
        };

        Self {
            data: Arc::new(SourceData::Features(vec![FeatureLayer::new("", features)])),
        }
    }
}

impl Source for GeoJsonSource {
    fn data(&self) -> Arc<SourceData> {
        self.data.clone()
    }
}

/// A feature with that geometry and properties, unless it has no geometry Walkers can draw.
fn feature(geometry: Option<geojson::Geometry>, properties: Option<JsonObject>) -> Option<Feature> {
    let geometry = Geometry::<f64>::try_from(geometry?)
        .inspect_err(|err| warn!("Skipping a GeoJSON feature: {err}"))
        .ok()?;

    Some(Feature {
        geometry,
        properties: properties.unwrap_or_default().into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use walkers::Value;

    fn features(geojson: &str) -> Vec<Feature> {
        let source = GeoJsonSource::new(geojson.parse().unwrap());
        match &*source.data() {
            SourceData::Features(layers) => {
                assert_eq!(layers.len(), 1);
                layers[0].features.clone()
            }
            _ => panic!("expected features"),
        }
    }

    #[test]
    fn features_of_a_collection_keep_their_properties() {
        let features = features(
            r#"{
                "type": "FeatureCollection",
                "features": [
                    {
                        "type": "Feature",
                        "geometry": { "type": "LineString", "coordinates": [[17.0, 51.1], [17.1, 51.2]] },
                        "properties": { "colour": "red" }
                    },
                    {
                        "type": "Feature",
                        "geometry": { "type": "Point", "coordinates": [17.0, 51.1] },
                        "properties": null
                    }
                ]
            }"#,
        );

        assert_eq!(features.len(), 2);
        assert!(matches!(features[0].geometry, Geometry::LineString(_)));
        assert_eq!(features[0].properties["colour"], Value::from("red"));
        assert!(features[1].properties.is_empty());
    }

    #[test]
    fn features_without_geometry_are_left_out() {
        let features = features(
            r#"{
                "type": "FeatureCollection",
                "features": [{ "type": "Feature", "geometry": null, "properties": {} }]
            }"#,
        );

        assert!(features.is_empty());
    }

    #[test]
    fn a_bare_geometry_is_a_feature_without_properties() {
        let features = features(r#"{ "type": "Point", "coordinates": [17.0, 51.1] }"#);

        assert_eq!(features.len(), 1);
        assert!(features[0].properties.is_empty());
    }
}
