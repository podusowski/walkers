use eframe::{App, CreationContext, Frame};
use egui::Ui;
use walkers::{
    Color, HttpOptions, HttpSource, IconFill, Layout, Map, MapMemory, Palette, Style, StyleLayer,
    StyledSources, Waymark, json, lon_lat, sources::OpenFreeMap,
};
use walkers_extras::GeoJsonSource;

pub struct GeoJsonMap {
    basemap: StyledSources,
    gyms: StyledSources,
    map_memory: MapMemory,
}

// ANCHOR: source
/// Street gyms in Wrocław, from OpenStreetMap, built into the app.
fn street_gyms() -> GeoJsonSource {
    let geojson = include_str!("../assets/wroclaw-street-gyms.geojson")
        .parse()
        .expect("the bundled GeoJSON is valid");
    GeoJsonSource::new(geojson)
}
// ANCHOR_END: source

// ANCHOR: style
/// Every gym as a dumbbell in an orange circle.
fn gym_style() -> Style {
    Style {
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
                    fill: circle(8.0),
                    fill_color: Color::from("#f4a261"),
                },
                IconFill {
                    fill: vec![[-4.0, -1.0], [4.0, -1.0], [4.0, 1.0], [-4.0, 1.0]],
                    fill_color: Color::from("#264653"),
                },
                IconFill {
                    fill: vec![[-6.0, -4.0], [-3.5, -4.0], [-3.5, 4.0], [-6.0, 4.0]],
                    fill_color: Color::from("#264653"),
                },
                IconFill {
                    fill: vec![[3.5, -4.0], [6.0, -4.0], [6.0, 4.0], [3.5, 4.0]],
                    fill_color: Color::from("#264653"),
                },
            ],
        )]
        .into(),
    }
}

/// Corners of a circle of that `radius`, around where the icon stands.
fn circle(radius: f32) -> Vec<[f32; 2]> {
    (0..16)
        .map(|corner| {
            let angle = corner as f32 * std::f32::consts::TAU / 16.0;
            [radius * angle.cos(), radius * angle.sin()]
        })
        .collect()
}
// ANCHOR_END: style

// ANCHOR: new
impl GeoJsonMap {
    pub fn new(cc: &CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let tiles = HttpSource::new(OpenFreeMap, HttpOptions::default(), ctx.clone());
        let mut map_memory = MapMemory::default();
        let _ = map_memory.set_zoom(13.0);

        Self {
            basemap: StyledSources::new(Waymark::new(Palette::dark()).build(), ctx.clone())
                .with_tiled_source("openmaptiles", tiles),
            gyms: StyledSources::new(gym_style(), ctx.clone()).with_source("gyms", street_gyms()),
            map_memory,
        }
    }
}
// ANCHOR_END: new

// ANCHOR: ui
impl App for GeoJsonMap {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut Frame) {
        let attributions = self.basemap.attributions();
        let wroclaw = lon_lat(17.03664, 51.10916);

        Map::new(None, &mut self.map_memory, wroclaw)
            .with_layer(&mut self.basemap, 1.0)
            .with_layer(&mut self.gyms, 1.0)
            .show(ui, |ui, _, _, _| {
                for attribution in attributions {
                    ui.hyperlink_to(attribution.text, attribution.url);
                }
            });
    }
}
// ANCHOR_END: ui
