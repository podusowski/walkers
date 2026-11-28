use std::{str::FromStr, sync::Arc};

use kml::{Kml, types::Geometry as KmlGeometry};
use log::warn;
use walkers::{Feature, FeatureLayer, Source, SourceData, Value, geo_types::Geometry};

/// Placemarks and geometries of a KML document, in a single layer, which style layers draw from
/// when they leave their `source-layer` empty. A placemark's `name` and `description` are its
/// properties.
pub struct KmlSource {
    data: Arc<SourceData>,
}

impl FromStr for KmlSource {
    type Err = kml::Error;

    fn from_str(kml: &str) -> Result<Self, Self::Err> {
        let mut features = Vec::new();
        collect(kml.parse()?, &mut features);

        Ok(Self {
            data: Arc::new(SourceData::Features(vec![FeatureLayer::new("", features)])),
        })
    }
}

impl Source for KmlSource {
    fn data(&self) -> Arc<SourceData> {
        self.data.clone()
    }
}

/// Features of `kml` and of the elements within it, in the order they come.
fn collect(kml: Kml, features: &mut Vec<Feature>) {
    let elements = match kml {
        Kml::KmlDocument(document) => document.elements,
        Kml::Document { elements, .. } => elements,
        Kml::Folder(folder) => folder.elements,
        Kml::Placemark(placemark) => {
            if let Some(mut feature) = placemark.geometry.and_then(feature) {
                for (name, value) in [
                    ("name", placemark.name),
                    ("description", placemark.description),
                ] {
                    if let Some(value) = value {
                        feature.properties.insert(name.into(), Value::from(value));
                    }
                }
                features.push(feature);
            }
            return;
        }
        Kml::Point(point) => return features.extend(feature(KmlGeometry::Point(point))),
        Kml::LineString(line) => return features.extend(feature(KmlGeometry::LineString(line))),
        Kml::LinearRing(ring) => return features.extend(feature(KmlGeometry::LinearRing(ring))),
        Kml::Polygon(polygon) => return features.extend(feature(KmlGeometry::Polygon(polygon))),
        Kml::MultiGeometry(multi) => {
            return features.extend(feature(KmlGeometry::MultiGeometry(multi)));
        }
        _ => return,
    };

    for element in elements {
        collect(element, features);
    }
}

/// A feature of that geometry, without properties, unless Walkers cannot draw it.
fn feature(geometry: KmlGeometry) -> Option<Feature> {
    Geometry::<f64>::try_from(geometry)
        .inspect_err(|err| warn!("Skipping a KML geometry: {err}"))
        .ok()
        .map(Feature::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features(kml: &str) -> Vec<Feature> {
        let source: KmlSource = kml.parse().unwrap();
        match &*source.data() {
            SourceData::Features(layers) => {
                assert_eq!(layers.len(), 1);
                layers[0].features.clone()
            }
            _ => panic!("expected features"),
        }
    }

    #[test]
    fn placemarks_in_folders_are_named() {
        let features = features(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <kml xmlns="http://www.opengis.net/kml/2.2">
              <Document>
                <Folder>
                  <Placemark>
                    <name>Rynek</name>
                    <Point><coordinates>17.032,51.110</coordinates></Point>
                  </Placemark>
                  <Placemark>
                    <name>Walk</name>
                    <description>Over the island</description>
                    <LineString><coordinates>17.032,51.110 17.046,51.114</coordinates></LineString>
                  </Placemark>
                </Folder>
              </Document>
            </kml>"#,
        );

        assert_eq!(features.len(), 2);
        assert!(matches!(features[0].geometry, Geometry::Point(_)));
        assert_eq!(features[0].properties["name"], Value::from("Rynek"));
        assert!(matches!(features[1].geometry, Geometry::LineString(_)));
        assert_eq!(
            features[1].properties["description"],
            Value::from("Over the island")
        );
    }

    #[test]
    fn placemarks_without_geometry_are_left_out() {
        let features = features(
            r#"<kml xmlns="http://www.opengis.net/kml/2.2">
              <Placemark><name>Nowhere</name></Placemark>
            </kml>"#,
        );

        assert!(features.is_empty());
    }

    #[test]
    fn invalid_kml_is_an_error() {
        assert!("<kml></Document>".parse::<KmlSource>().is_err());
    }
}
