use eframe::{App, CreationContext, Frame};
use egui::Ui;
use walkers::{
    Color, Dasharray, Feature, FeatureLayer, Float, HttpOptions, HttpSource, IconShape, Layout,
    Map, MapMemory, MemorySource, Paint, Palette, Position, StyleLayer, StyledSources, Waymark,
    geo_types::{LineString, Polygon},
    json, lon_lat,
    sources::OpenFreeMap,
};

pub struct FeaturesMap {
    map: StyledSources,
    map_memory: MapMemory,

    /// Kept for moving the drone, while `map` draws from a clone of it.
    drone: MemorySource,

    /// When the drone last reported where it is, in seconds since the app started.
    reported: f64,
}

// ANCHOR: features
/// A walk from Wrocław's market square, over the island of Wyspa Piasek, to the cathedral. The
/// streets and the island's shore are from OpenStreetMap.
fn walk() -> Vec<FeatureLayer> {
    vec![
        FeatureLayer::new(
            "areas",
            vec![Feature::new(Polygon::new(
                LineString::from(vec![
                    (17.04009, 51.11552),
                    (17.03960, 51.11546),
                    (17.03907, 51.11534),
                    (17.03826, 51.11532),
                    (17.03820, 51.11519),
                    (17.03865, 51.11472),
                    (17.03860, 51.11471),
                    (17.03900, 51.11428),
                    (17.03936, 51.11393),
                    (17.03958, 51.11376),
                    (17.04018, 51.11358),
                    (17.04073, 51.11349),
                    (17.04116, 51.11353),
                    (17.04174, 51.11380),
                    (17.04205, 51.11398),
                    (17.04220, 51.11417),
                    (17.04214, 51.11442),
                    (17.04172, 51.11498),
                    (17.04130, 51.11539),
                    (17.04119, 51.11545),
                    (17.04095, 51.11554),
                    (17.04082, 51.11552),
                    (17.04081, 51.11555),
                    (17.04062, 51.11557),
                    (17.04009, 51.11552),
                ]),
                vec![],
            ))],
        ),
        FeatureLayer::new(
            "routes",
            vec![Feature::new(LineString::from(vec![
                (17.03351, 51.11050),
                (17.03477, 51.11344),
                (17.03505, 51.11377),
                (17.03529, 51.11379),
                (17.03558, 51.11390),
                (17.03560, 51.11439),
                (17.03574, 51.11459),
                (17.03634, 51.11448),
                (17.03929, 51.11320),
                (17.03960, 51.11328),
                (17.04082, 51.11492),
                (17.04107, 51.11491),
                (17.04158, 51.11475),
                (17.04340, 51.11459),
                (17.04436, 51.11435),
                (17.04546, 51.11419),
                (17.04590, 51.11425),
                (17.04624, 51.11439),
            ]))],
        ),
        FeatureLayer::new(
            "places",
            vec![
                Feature::new(lon_lat(17.03351, 51.11050)).with_property("name", "Start"),
                Feature::new(lon_lat(17.04624, 51.11439)).with_property("name", "Finish"),
            ],
        ),
    ]
}

/// The drone, circling over the walk.
fn drone_at(time: f64) -> Vec<FeatureLayer> {
    let angle = time * 0.05;
    let position = lon_lat(17.04 + 0.006 * angle.cos(), 51.113 + 0.004 * angle.sin());
    vec![FeatureLayer::new(
        "drones",
        vec![Feature::new(position).with_property("name", "Drone")],
    )]
}
// ANCHOR_END: features

// ANCHOR: style
/// Layers drawing the walk, from a source called `walk`, under the basemap's labels, with arrows
/// along the route the way it goes.
fn walk_layers() -> Vec<StyleLayer> {
    vec![
        StyleLayer::Fill {
            source: Some("walk".into()),
            source_layer: "areas".into(),
            filter: None,
            paint: Paint {
                fill_color: Some(Color::from("#2a9d8f")),
                fill_opacity: Some(Float(json!(0.4))),
                ..Default::default()
            },
        },
        StyleLayer::Line {
            source: Some("walk".into()),
            source_layer: "areas".into(),
            filter: None,
            paint: Paint {
                line_color: Some(Color::from("#2a9d8f")),
                line_width: Some(Float(json!(2.0))),
                line_dasharray: Some(Dasharray(json!([3, 2]))),
                ..Default::default()
            },
        },
        StyleLayer::Line {
            source: Some("walk".into()),
            source_layer: "routes".into(),
            filter: None,
            paint: Paint {
                line_color: Some(Color::from("#e9c46a")),
                line_width: Some(Float(json!(4.0))),
                ..Default::default()
            },
        },
        StyleLayer::Symbol {
            source: Some("walk".into()),
            source_layer: "routes".into(),
            minzoom: None,
            filter: None,
            layout: Layout {
                icon_image: Some(json!("onwards")),
                symbol_spacing: Some(Float(json!(60.0))),
                ..Default::default()
            },
            paint: None,
        },
    ]
}

/// Labels of the walk and the drone, over the basemap's, so that they win where they overlap.
fn label_layers() -> Vec<StyleLayer> {
    let label = |source: &str, source_layer: &str, icon: Option<&str>| StyleLayer::Symbol {
        source: Some(source.into()),
        source_layer: source_layer.into(),
        minzoom: None,
        filter: None,
        layout: Layout {
            icon_image: icon.map(|icon| json!(icon)),
            text_field: Some(json!(["get", "name"])),
            text_anchor: Some(json!("top")),
            text_offset: Some(json!([0.0, 0.8])),
            ..Default::default()
        },
        paint: Some(Paint {
            text_color: Some(Color::from("#ffffff")),
            text_halo_color: Some(Color::from("#000000")),
            text_halo_width: Some(Float(json!(1.5))),
            ..Default::default()
        }),
    };
    vec![
        label("walk", "places", None),
        label("drone", "drones", Some("drone")),
    ]
}
// ANCHOR_END: style

// ANCHOR: new
impl FeaturesMap {
    pub fn new(cc: &CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let mut style = Waymark::new(Palette::dark()).build();

        let basemap_labels = style
            .layers
            .iter()
            .position(|layer| matches!(layer, StyleLayer::Symbol { .. }))
            .unwrap_or(style.layers.len());
        style
            .layers
            .splice(basemap_labels..basemap_labels, walk_layers());
        style.layers.extend(label_layers());
        let diamond = vec![
            [0.0, -7.0],
            [7.0, 0.0],
            [0.0, 7.0],
            [-7.0, 0.0],
            [0.0, -7.0],
        ];
        style.icons.insert(
            "onwards".into(),
            vec![IconShape::line(
                vec![[-2.5, -4.0], [2.5, 0.0], [-2.5, 4.0]],
                "#1d3557",
                2.0,
            )],
        );
        style.icons.insert(
            "drone".into(),
            vec![
                IconShape::fill(diamond.clone(), "#e76f51"),
                IconShape::line(diamond, "#ffffff", 1.5),
            ],
        );

        let tiles = HttpSource::new(OpenFreeMap, HttpOptions::default(), ctx.clone());
        let drone = MemorySource::new(drone_at(0.0));
        let map = StyledSources::new(style, ctx.clone())
            .with_tiled_source("openmaptiles", tiles)
            .with_source("walk", MemorySource::new(walk()))
            .with_source("drone", drone.clone());

        let mut map_memory = MapMemory::default();
        let _ = map_memory.set_zoom(15.0);

        Self {
            map,
            map_memory,
            drone,
            reported: 0.0,
        }
    }
}
// ANCHOR_END: new

// ANCHOR: ui
impl App for FeaturesMap {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut Frame) {
        // Once a second, as a real drone would report where it is.
        let second = ui.input(|input| input.time).floor();
        if second > self.reported {
            self.reported = second;
            self.drone.set(drone_at(second));
        }
        ui.ctx().request_repaint_after_secs(1.0);

        let attributions = self.map.attributions();
        let old_town: Position = lon_lat(17.0395, 51.1128);

        Map::new(None, &mut self.map_memory, old_town)
            .with_layer(&mut self.map, 1.0)
            .zoom_with_ctrl(false)
            .show(ui, |ui, _, _, _| {
                for attribution in attributions {
                    ui.hyperlink_to(attribution.text, attribution.url);
                }
            });
    }
}
// ANCHOR_END: ui
