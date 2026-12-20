use eframe::{App, CreationContext, Frame};
use egui::{Align2, CollapsingHeader, Color32, Grid, PointerButton, ScrollArea, Ui, Window};
use walkers::{
    FoundFeature, HttpOptions, HttpSource, Map, MapMemory, Palette, Position, StyledSources,
    Waymark, lon_lat, sources::OpenFreeMap,
};

pub struct WhatsHereMap {
    map: StyledSources,
    map_memory: MapMemory,

    /// Where the map was last clicked, and what the style draws there.
    clicked: Option<(Position, Vec<FoundFeature>)>,
}

impl WhatsHereMap {
    pub fn new(cc: &CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let style = Waymark::new(Palette::light()).build();
        let tiles = HttpSource::new(OpenFreeMap, HttpOptions::default(), ctx.clone());
        let mut map_memory = MapMemory::default();
        let _ = map_memory.set_zoom(16.0);

        Self {
            map: StyledSources::new(style, ctx.clone()).with_tiled_source("openmaptiles", tiles),
            map_memory,
            clicked: None,
        }
    }
}

// ANCHOR: ui
impl App for WhatsHereMap {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut Frame) {
        let attributions = self.map.attributions();
        let wroclaw = lon_lat(17.03664, 51.10916);

        let clicked_at = Map::new(None, &mut self.map_memory, wroclaw)
            .with_layer(&mut self.map, 1.0)
            .show(ui, |ui, response, projector, _| {
                for attribution in attributions {
                    ui.hyperlink_to(attribution.text, attribution.url);
                }

                if let Some((position, _)) = &self.clicked {
                    let at = projector.project(*position).to_pos2();
                    ui.painter().circle_filled(at, 5.0, Color32::RED);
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
            let found = self.map.features_at(position, self.map_memory.zoom());
            self.clicked = Some((position, found));
        }

        if let Some((_, found)) = &self.clicked {
            show_found(ui, found);
        }
    }
}
// ANCHOR_END: ui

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
            if found.is_empty() {
                ui.label("Nothing the style draws.");
            }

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
