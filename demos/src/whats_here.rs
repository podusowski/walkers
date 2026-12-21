use eframe::{App, CreationContext, Frame};
use egui::{Align2, CollapsingHeader, Grid, PointerButton, ScrollArea, Ui, Window};
use walkers::{
    Color, FeatureLayer, Float, FoundFeature, HttpOptions, HttpSource, Map, MapMemory,
    MemorySource, Paint, Palette, StyleLayer, StyledSources, Waymark, json, lon_lat,
    sources::OpenFreeMap,
};

pub struct WhatsHereMap {
    map: StyledSources,
    map_memory: MapMemory,

    /// The features drawn highlighted. The map draws from a clone of it.
    highlighted: MemorySource,

    /// What the style draws where the map was last clicked.
    found: Vec<FoundFeature>,
}

// ANCHOR: new
impl WhatsHereMap {
    pub fn new(cc: &CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let tiles = HttpSource::new(OpenFreeMap, HttpOptions::default(), ctx.clone());
        let highlighted = MemorySource::new(Vec::new());

        // Under the basemap's labels, so that they stay readable.
        let mut style = Waymark::new(Palette::light()).build();
        let labels = style
            .layers
            .iter()
            .position(|layer| matches!(layer, StyleLayer::Symbol { .. }))
            .unwrap_or(style.layers.len());
        style.layers.splice(labels..labels, highlight_layers());

        let mut map_memory = MapMemory::default();
        let _ = map_memory.set_zoom(16.0);

        Self {
            map: StyledSources::new(style, ctx.clone())
                .with_tiled_source("openmaptiles", tiles)
                .with_source("highlighted", highlighted.clone()),
            map_memory,
            highlighted,
            found: Vec::new(),
        }
    }
}

/// Areas filled and outlined, and lines drawn over, in see-through orange.
fn highlight_layers() -> Vec<StyleLayer> {
    vec![
        StyleLayer::Fill {
            source: Some("highlighted".into()),
            source_layer: "".into(),
            filter: None,
            paint: Paint {
                fill_color: Some(Color::from("#ff6d00")),
                fill_opacity: Some(Float(json!(0.3))),
                ..Default::default()
            },
        },
        StyleLayer::Line {
            source: Some("highlighted".into()),
            source_layer: "".into(),
            filter: None,
            paint: Paint {
                line_color: Some(Color::from("#ff6d00")),
                line_opacity: Some(Float(json!(0.6))),
                line_width: Some(Float(json!(3.0))),
                ..Default::default()
            },
        },
    ]
}
// ANCHOR_END: new

// ANCHOR: ui
impl App for WhatsHereMap {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut Frame) {
        let attributions = self.map.attributions();
        let wroclaw = lon_lat(17.03664, 51.10916);

        let clicked_at = Map::new(None, &mut self.map_memory, wroclaw)
            .with_layer(&mut self.map, 1.0)
            .zoom_with_ctrl(false)
            .show(ui, |ui, response, projector, _| {
                for attribution in attributions {
                    ui.hyperlink_to(attribution.text, attribution.url);
                }

                // `changed` tells a click apart from the end of a drag.
                if response.changed() || !response.clicked_by(PointerButton::Primary) {
                    return None;
                }
                let at = response.interact_pointer_pos()?;
                Some(projector.unproject(at.to_vec2()))
            })
            .inner;

        if let Some(position) = clicked_at {
            self.found = self.map.features_at(position, self.map_memory.zoom());
            highlight(ui, &self.highlighted, &self.found);
        }

        if !self.found.is_empty() {
            show_found(ui, &self.found);
        }
    }
}
// ANCHOR_END: ui

// ANCHOR: highlight
/// Highlight every feature found, or none when nothing is.
fn highlight(ui: &Ui, source: &MemorySource, found: &[FoundFeature]) {
    let features = found.iter().map(|found| found.feature.clone()).collect();
    source.set(vec![FeatureLayer::new("", features)]);

    // `set` does not ask for the map to be drawn again.
    ui.ctx().request_repaint();
}
// ANCHOR_END: highlight

/// Width of the window listing what was found.
const WIDTH: f32 = 300.0;

/// Each feature, topmost first, with its properties.
fn show_found(ui: &Ui, found: &[FoundFeature]) {
    Window::new("What's here")
        .anchor(Align2::RIGHT_TOP, [-10.0, 10.0])
        .resizable(false)
        .min_width(WIDTH)
        .max_width(WIDTH)
        .show(ui.ctx(), |ui| {
            ScrollArea::vertical()
                .max_height(400.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (index, found) in found.iter().enumerate() {
                        let properties = &found.feature.properties;
                        let title = match properties.get("name").or(properties.get("class")) {
                            Some(name) => format!("{}: {}", found.source_layer, text(name)),
                            None => found.source_layer.clone(),
                        };

                        CollapsingHeader::new(title)
                            .id_salt(index)
                            .default_open(index == 0)
                            .show(ui, |ui| {
                                let mut properties: Vec<_> = properties.iter().collect();
                                properties.sort_by_key(|(key, _)| *key);

                                Grid::new(index)
                                    .striped(true)
                                    .min_col_width(WIDTH / 3.0)
                                    .show(ui, |ui| {
                                        for (key, value) in properties {
                                            ui.label(key);
                                            ui.label(text(value));
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                });
        });
}

/// A property as it reads, without the quotes of a JSON string.
fn text(value: &walkers::Value) -> String {
    match value.as_str() {
        Some(text) => text.to_owned(),
        None => value.to_string(),
    }
}
