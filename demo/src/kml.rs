use std::f32::consts::TAU;

use walkers::{Color, Float, IconFill, Layout, Paint, Style, StyleLayer, StyledSources, json};
use walkers_extras::KmlSource;

/// `style` drawn from the KML document `kml`.
fn kml_layer(kml: &str, style: Style, ctx: &egui::Context) -> StyledSources {
    let source: KmlSource = kml.parse().expect("bundled KML files are valid");
    StyledSources::new(style, ctx.clone()).with_source("kml", source)
}

/// Kampinos National Park, from OpenStreetMap.
pub fn kampinos_national_park(ctx: &egui::Context) -> StyledSources {
    let style = Style {
        layers: vec![StyleLayer::Fill {
            source: None,
            source_layer: "".into(),
            filter: None,
            paint: Paint {
                fill_color: Some(Color(json!("#2e8b57"))),
                fill_opacity: Some(Float(json!(0.4))),
                ..Default::default()
            },
        }],
        ..Default::default()
    };

    kml_layer(
        include_str!("../assets/kampinos-national-park.kml"),
        style,
        ctx,
    )
}

/// Planned high-speed railways in Poland, from OpenStreetMap.
pub fn high_speed_rail_poland(ctx: &egui::Context) -> StyledSources {
    let style = Style {
        layers: vec![StyleLayer::Line {
            source: None,
            source_layer: "".into(),
            filter: None,
            paint: Paint {
                line_color: Some(Color(json!("#8000c0"))),
                line_width: Some(Float(json!(3.0))),
                ..Default::default()
            },
        }],
        ..Default::default()
    };

    kml_layer(
        include_str!("../assets/high-speed-rail-poland.kml"),
        style,
        ctx,
    )
}

/// Outdoor gyms Umeå
/// https://data.europa.eu/data/datasets/utegym-umea-opendata-umea-se
pub fn outgym_umea_layer(ctx: &egui::Context) -> StyledSources {
    let style = Style {
        layers: vec![StyleLayer::Symbol {
            source: None,
            source_layer: "".into(),
            minzoom: None,
            filter: None,
            layout: Layout {
                icon_image: Some(json!("gym")),
                ..Default::default()
            },
            paint: None,
        }],
        icons: [(
            "gym".to_string(),
            vec![
                IconFill {
                    fill: dot(6.0),
                    fill_color: Color(json!("#000000")),
                },
                IconFill {
                    fill: dot(5.0),
                    fill_color: Color(json!("#00ff00")),
                },
            ],
        )]
        .into(),
    };

    kml_layer(include_str!("../assets/utegym-umea.kml"), style, ctx)
}

/// Corners of a circle of that `radius`, around where the icon stands.
fn dot(radius: f32) -> Vec<[f32; 2]> {
    const CORNERS: u32 = 16;
    (0..CORNERS)
        .map(|i| {
            let angle = i as f32 * TAU / CORNERS as f32;
            [radius * angle.cos(), radius * angle.sin()]
        })
        .collect()
}
