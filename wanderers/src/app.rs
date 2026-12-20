use std::path::PathBuf;

use egui::{
    Align2, DragPanButtons, Image, Key, PointerButton, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Window, vec2,
};
use walkers::{Map, MapMemory, Position, lon_lat, sources};

use crate::{
    basemaps::{Basemaps, basemaps},
    journal::{self, Journal, Place},
    places::Places,
};

/// Where the map is centered when the app starts, until the journal has a say in it.
fn home() -> Position {
    lon_lat(17.032094, 51.110090)
}

/// A place clicked on the map, waiting to be named and added to the journal.
struct NewPlace {
    position: Position,
    name: String,
    asked_for_focus: bool,
}

enum Outcome {
    StillTyping,
    Add,
    Cancel,
}

pub struct Wanderers {
    basemaps: Basemaps,
    map_memory: MapMemory,
    journal: Result<Journal, journal::Error>,
    new_place: Option<NewPlace>,

    /// The journal's places and the new one, as every basemap draws them.
    places: Places,

    /// Something which went wrong after the journal was read, such as a failed save.
    problem: Option<String>,
}

impl Wanderers {
    pub fn new(egui_ctx: egui::Context, journal: PathBuf) -> Self {
        let places = Places::default();
        let wanderers = Self {
            basemaps: basemaps(egui_ctx, places.clone()),
            map_memory: MapMemory::default(),
            journal: Journal::load(journal),
            new_place: None,
            places,
            problem: None,
        };
        wanderers.show_places();
        wanderers
    }

    /// Hand the places over to be drawn, after any change to them or to the new one.
    fn show_places(&self) {
        let places = self
            .journal
            .as_ref()
            .map_or(&[][..], |journal| &journal.places);
        let pending = self.new_place.as_ref().map(|new_place| new_place.position);
        self.places.show(places, pending);
    }

    /// Every addition is written out right away, so that there is no unsaved journal to lose.
    fn add(&mut self, new_place: NewPlace) {
        let Ok(journal) = &mut self.journal else {
            return;
        };

        journal
            .places
            .push(Place::new(new_place.position, new_place.name));

        self.problem = journal.save().err().map(|error| error.to_string());
    }
}

impl eframe::App for Wanderers {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let mut map = Map::new(None, &mut self.map_memory, home()).zoom_with_ctrl(false);

        if let Some(basemap) = self.basemaps.selected_mut() {
            map = map.with_layer(basemap, 1.0);
        }

        let clicked_at = map
            .show(ui, |_, response, projector, _| {
                // `changed` tells a click apart from the end of a drag across the map.
                if response.changed() || !response.clicked_by(PointerButton::Primary) {
                    return None;
                }

                response
                    .interact_pointer_pos()
                    .map(|clicked_at| projector.unproject(clicked_at.to_vec2()))
            })
            .inner;

        let mut changed = clicked_at.is_some();

        // Clicking again moves the place being named, rather than starting over.
        if let Some(position) = clicked_at {
            match &mut self.new_place {
                Some(new_place) => new_place.position = position,
                None => {
                    self.new_place = Some(NewPlace {
                        position,
                        name: String::new(),
                        asked_for_focus: false,
                    })
                }
            }
        }

        if let Some(mut new_place) = self.new_place.take() {
            match ask_for_name(ui, &mut new_place) {
                Outcome::StillTyping => self.new_place = Some(new_place),
                Outcome::Add => {
                    self.add(new_place);
                    changed = true;
                }
                Outcome::Cancel => changed = true,
            }
        }

        // The map was already drawn this frame, so the change shows in the next one.
        if changed {
            self.show_places();
            ui.ctx().request_repaint();
        }

        basemap(ui, &mut self.basemaps, &self.map_memory);
        zoom(ui, &mut self.map_memory);
        go_home(ui, &mut self.map_memory);
        acknowledge(ui, self.basemaps.attributions());

        match (&self.journal, &self.problem) {
            (Err(error), _) => complain(ui, &error.to_string()),
            (_, Some(problem)) => complain(ui, problem),
            _ => {}
        }
    }
}

/// Asks for the name of a place just clicked on the map.
fn ask_for_name(ui: &Ui, new_place: &mut NewPlace) -> Outcome {
    let mut outcome = Outcome::StillTyping;

    Window::new("New place")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(Align2::CENTER_BOTTOM, [0., -10.])
        .show(ui.ctx(), |ui| {
            ui.label(format!(
                "{:.04} {:.04}",
                new_place.position.x(),
                new_place.position.y()
            ));

            let name = ui.text_edit_singleline(&mut new_place.name);

            if !new_place.asked_for_focus {
                new_place.asked_for_focus = true;
                name.request_focus();
            }

            if name.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                outcome = Outcome::Add;
            }

            ui.horizontal(|ui| {
                if ui.button("Add").clicked() {
                    outcome = Outcome::Add;
                }

                if ui.button("Cancel").clicked() || ui.input(|input| input.key_pressed(Key::Escape))
                {
                    outcome = Outcome::Cancel;
                }
            });
        });

    outcome
}

/// Size of a basemap's preview in the picker.
const PREVIEW: egui::Vec2 = vec2(200., 120.);

/// Lets one swap the map the places are drawn on, picking from previews of each, showing the same
/// place as the map.
fn basemap(ui: &Ui, basemaps: &mut Basemaps, map_memory: &MapMemory) {
    let mut chosen = None;

    Window::new("Basemap")
        .resizable(false)
        .default_width(PREVIEW.x)
        .anchor(Align2::RIGHT_TOP, [-10., 10.])
        .show(ui.ctx(), |ui| {
            ScrollArea::vertical()
                .min_scrolled_height(ui.ctx().content_rect().height() - 100.)
                .show(ui, |ui| {
                    for index in 0..basemaps.len() {
                        ui.label(basemaps.name(index));

                        // Built only once scrolled into view, so that the others do not start
                        // loading tiles nobody looks at.
                        let (rect, _) = ui.allocate_exact_size(PREVIEW, Sense::hover());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }

                        let selected = index == basemaps.selected();
                        let Some(basemap) = basemaps.get_mut(index) else {
                            continue;
                        };

                        // A copy, so that the preview follows the map, but cannot move it.
                        let mut memory = map_memory.clone();
                        let preview = Map::new(None, &mut memory, home())
                            .with_layer(basemap, 1.0)
                            .zoom_gesture(false)
                            .panning(false)
                            .double_click_to_zoom(false)
                            .double_click_to_zoom_out(false)
                            .drag_pan_buttons(DragPanButtons::empty());

                        if ui.put(rect, preview).clicked() {
                            chosen = Some(index);
                        }

                        if selected {
                            ui.painter().rect_stroke(
                                rect,
                                0.,
                                Stroke::new(2., ui.visuals().selection.stroke.color),
                                StrokeKind::Outside,
                            );
                        }
                    }
                });
        });

    if let Some(index) = chosen {
        basemaps.select(index);
    }
}

/// Buttons to zoom in and out, for when there is no scroll wheel around.
fn zoom(ui: &Ui, map_memory: &mut MapMemory) {
    Window::new("Zoom")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(Align2::LEFT_BOTTOM, [10., -10.])
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                if ui.button(RichText::new("➕").heading()).clicked() {
                    let _ = map_memory.zoom_in();
                }

                if ui.button(RichText::new("➖").heading()).clicked() {
                    let _ = map_memory.zoom_out();
                }
            });
        });
}

/// Once the map is dragged away, offer a way back.
fn go_home(ui: &Ui, map_memory: &mut MapMemory) {
    if map_memory.detached().is_some() {
        Window::new("Go home")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::RIGHT_BOTTOM, [-10., -10.])
            .show(ui.ctx(), |ui| {
                if ui.button(RichText::new("go back home").heading()).clicked() {
                    map_memory.follow_my_position();
                }
            });
    }
}

/// A journal we failed to read is complained about, and not quietly treated as an empty one,
/// which would risk overwriting it with nothing.
fn complain(ui: &Ui, problem: &str) {
    Window::new("Journal")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0., 0.])
        .show(ui.ctx(), |ui| {
            ui.label(problem);
        });
}

/// OpenStreetMap requires the map to be credited, wherever it is shown.
fn acknowledge(ui: &Ui, attributions: Vec<sources::Attribution>) {
    Window::new("Acknowledge")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(Align2::LEFT_TOP, [10., 10.])
        .show(ui.ctx(), |ui| {
            for attribution in attributions {
                ui.horizontal(|ui| {
                    if let Some(logo) = attribution.logo_light {
                        ui.add(Image::new(logo).max_height(30.).max_width(80.));
                    }
                    ui.hyperlink_to(attribution.text, attribution.url);
                });
            }
        });
}
