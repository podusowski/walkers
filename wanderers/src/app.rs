use std::path::PathBuf;

use egui::{
    Align2, Button, Color32, DragPanButtons, Image, Key, Order, Painter, Panel, PointerButton,
    Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Window, vec2,
};
use uuid::Uuid;
use walkers::{Map, MapMemory, Position, lon_lat, sources};

use crate::{
    basemaps::{Basemaps, basemaps},
    editor::{self, Editing, Outcome},
    journal::{self, Journal, Place},
    panel::{self, Picked},
    places::{self, Places},
    thumbnails::Thumbnails,
};

/// Where the map is centered when the app starts, until the journal has a say in it.
fn home() -> Position {
    lon_lat(17.032094, 51.110090)
}

/// How wide the journal's panel starts.
const PANEL_WIDTH: f32 = 340.;

/// How far the map zooms in, at least, to show a place picked in the journal.
const PLACE_ZOOM: f64 = 14.;

/// Of the pin showing where a new place goes.
const PIN: Color32 = Color32::from_rgb(0xe0, 0x6c, 0x00);

pub struct Wanderers {
    basemaps: Basemaps,

    /// The window to choose the basemap in is open.
    choosing_basemap: bool,

    map_memory: MapMemory,
    journal: Result<Journal, journal::Error>,
    editing: Option<Editing>,

    /// A pin in the middle of the map shows where a new place goes.
    adding: bool,

    /// The place picked in the journal or on the map.
    selected: Option<Uuid>,

    /// The place under the pointer in the journal.
    hovered: Option<Uuid>,

    /// The journal is yet to scroll to the selected place, picked on the map.
    scroll_to_selected: bool,

    /// The journal's places and the new one, as every basemap draws them.
    places: Places,

    thumbnails: Thumbnails,

    /// Something which went wrong after the journal was read, such as a failed save.
    problem: Option<String>,
}

impl Wanderers {
    pub fn new(egui_ctx: egui::Context, journal: PathBuf) -> Self {
        let places = Places::default();
        let wanderers = Self {
            basemaps: basemaps(egui_ctx.clone(), places.clone()),
            choosing_basemap: false,
            map_memory: MapMemory::default(),
            journal: Journal::load(journal),
            editing: None,
            adding: false,
            selected: None,
            hovered: None,
            scroll_to_selected: false,
            places,
            thumbnails: Thumbnails::new(egui_ctx),
            problem: None,
        };
        wanderers.show_places();
        wanderers
    }

    fn journal_places(&self) -> &[Place] {
        self.journal
            .as_ref()
            .map_or(&[][..], |journal| &journal.places)
    }

    /// Hand the places over to be drawn, after any change to them, to the new one, or to which
    /// stand out.
    fn show_places(&self) {
        let pending = self
            .editing
            .as_ref()
            .filter(|editing| editing.new)
            .map(|editing| editing.place.position);
        let highlighted: Vec<Uuid> = [self.selected, self.hovered]
            .into_iter()
            .flatten()
            .collect();
        self.places
            .show(self.journal_places(), pending, &highlighted);
    }

    /// Picked in the journal: it opens, and the map moves to it.
    fn picked(&mut self, id: Uuid) {
        self.open(id);
        let Some(place) = self.journal_places().iter().find(|place| place.id == id) else {
            return;
        };

        self.map_memory.center_at(place.position);
        let _ = self
            .map_memory
            .set_zoom(self.map_memory.zoom().max(PLACE_ZOOM));
    }

    /// The place with `id` is selected and edited, unless it is already. A place edited before
    /// keeps its changes. Adding a place stops.
    fn open(&mut self, id: Uuid) {
        self.adding = false;
        self.selected = Some(id);
        if self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.place.id == id)
        {
            return;
        }

        self.close();
        if let Some(place) = self.journal_places().iter().find(|place| place.id == id) {
            self.editing = Some(Editing::of(place));
        }
    }

    /// Stop editing, keeping the changes. A new place not worth adding is dropped.
    fn close(&mut self) {
        self.keep();
        self.editing = None;
    }

    /// Write the place being edited to the journal, if it changed. A new place goes in once it is
    /// worth adding, and is not new from then on. Returns whether the journal changed.
    fn keep(&mut self) -> bool {
        let Some(editing) = &self.editing else {
            return false;
        };
        if self.journal.is_err() {
            return false;
        }

        let changed = if editing.new {
            editing.worth_adding()
        } else {
            self.journal_places()
                .iter()
                .any(|place| place.id == editing.place.id && *place != editing.place)
        };
        if !changed {
            return false;
        }

        let kept = editing.place.clone();
        if let Some(editing) = self.editing.as_mut().filter(|editing| editing.new) {
            editing.new = false;
            self.selected = Some(kept.id);
            self.scroll_to_selected = true;
        }
        self.change(
            |places| match places.iter_mut().find(|place| place.id == kept.id) {
                Some(place) => *place = kept,
                None => places.push(kept),
            },
        );
        true
    }

    /// A click on one of the journal's places opens it. A click anywhere else does nothing.
    fn clicked(&mut self, position: Position) {
        let zoom = self.map_memory.zoom();
        let id = self
            .basemaps
            .selected_mut()
            .and_then(|basemap| places::at(basemap, position, zoom));

        if let Some(id) = id {
            self.open(id);
            self.scroll_to_selected = true;
        }
    }

    /// Show the pin, for the map to be moved under it. The open place is closed.
    fn start_adding(&mut self) {
        self.close();
        self.selected = None;
        self.adding = true;
    }

    /// A new place where the pin is.
    fn add_at(&mut self, position: Position) {
        self.close();
        self.adding = false;
        self.selected = None;
        self.editing = Some(Editing::new(position));
    }

    /// What became of the place being edited.
    fn edited(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::StillOpen => {}
            Outcome::Close => self.close(),
            Outcome::Remove => {
                let Some(editing) = self.editing.take() else {
                    return;
                };
                self.selected = None;
                if !editing.new {
                    let removed = editing.place.id;
                    self.change(|places| places.retain(|place| place.id != removed));
                }
            }
        }
    }

    /// Every change is written out right away, so that there is no unsaved journal to lose.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Place>)) {
        let Ok(journal) = &mut self.journal else {
            return;
        };

        change(&mut journal.places);
        self.problem = journal.save().err().map(|error| error.to_string());
    }
}

impl eframe::App for Wanderers {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let picked = Panel::left("journal")
            .default_size(PANEL_WIDTH)
            .show(ui, |ui| match &self.journal {
                Ok(journal) => panel::show(
                    ui,
                    journal,
                    self.selected,
                    self.scroll_to_selected,
                    self.adding,
                    &self.thumbnails,
                ),
                Err(_) => Picked::default(),
            })
            .inner;
        self.scroll_to_selected = false;

        // The map is drawn after the journal, so these show in this frame already.
        if let Some(id) = picked.clicked {
            self.picked(id);
        }
        if picked.add {
            self.start_adding();
        }
        if picked.clicked.is_some() || picked.add || picked.hovered != self.hovered {
            self.hovered = picked.hovered;
            self.show_places();
        }

        // What the journal leaves, for the map and the windows over it.
        let map_rect = ui.available_rect_before_wrap();

        let mut map = Map::new(None, &mut self.map_memory, home()).zoom_with_ctrl(false);

        if let Some(basemap) = self.basemaps.selected_mut() {
            map = map.with_layer(basemap, 1.0);
        }

        let adding = self.adding;
        let (clicked_at, center) = map
            .show(ui, |ui, response, projector, _| {
                let middle = response.rect.center();
                if adding {
                    pin(ui.painter(), middle);
                }
                let center = projector.unproject(middle.to_vec2());

                // `changed` tells a click apart from the end of a drag across the map.
                if response.changed() || !response.clicked_by(PointerButton::Primary) {
                    return (None, center);
                }

                let clicked_at = response
                    .interact_pointer_pos()
                    .map(|clicked_at| projector.unproject(clicked_at.to_vec2()));
                (clicked_at, center)
            })
            .inner;

        if self.adding {
            match add_here(ui, map_rect) {
                Some(true) => {
                    self.add_at(center);
                    self.show_places();
                    ui.ctx().request_repaint();
                }
                Some(false) => self.adding = false,
                None => {}
            }
        }

        // The map was already drawn this frame, so the change shows in the next one.
        if let Some(position) = clicked_at {
            self.clicked(position);
            self.show_places();
            ui.ctx().request_repaint();
        }

        if let (Some(editing), Ok(journal)) = (&mut self.editing, &self.journal) {
            let outcome = editor::show(ui.ctx(), map_rect, editing, journal, &self.thumbnails);
            editor::choose_photos(ui.ctx(), editing, journal, &self.thumbnails);

            // Changes are kept as they are made, but a name only once it is typed.
            let typing = editing.typing();
            let closed = !matches!(outcome, Outcome::StillOpen);
            self.edited(outcome);
            let kept = !closed && !typing && self.keep();

            if closed || kept {
                self.show_places();
                ui.ctx().request_repaint();
            }
        }

        if self.choosing_basemap {
            self.choosing_basemap =
                choose_basemap(ui, map_rect, &mut self.basemaps, &self.map_memory);
        }
        controls(
            ui,
            map_rect,
            &mut self.map_memory,
            &mut self.choosing_basemap,
        );
        acknowledge(ui, map_rect, self.basemaps.attributions());

        match (&self.journal, &self.problem) {
            (Err(error), _) => complain(ui, map_rect, &error.to_string()),
            (_, Some(problem)) => complain(ui, map_rect, problem),
            _ => {}
        }
    }
}

/// A pin with its tip at `tip`.
fn pin(painter: &Painter, tip: Pos2) {
    let head = tip - vec2(0., 24.);
    painter.line_segment([head, tip], Stroke::new(4., Color32::WHITE));
    painter.line_segment([head, tip], Stroke::new(2., PIN));
    painter.circle(head, 9., PIN, Stroke::new(2., Color32::WHITE));
    painter.circle_filled(tip, 2., Color32::WHITE);
}

/// What to do with the pin, near the bottom of the `map`. Returns whether to add a place there,
/// once that is decided. Escape is a no.
fn add_here(ui: &Ui, map: Rect) -> Option<bool> {
    let mut answer = None;

    Window::new("Add here")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .pivot(Align2::CENTER_BOTTOM)
        // Above the buttons in the corner, which a narrow map would put under it.
        .fixed_pos(map.center_bottom() - vec2(0., 64.))
        .show(ui.ctx(), |ui| {
            ui.label("Move the map to put the pin on the place");
            ui.add_space(4.);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Add here").strong()).clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });

    if ui.input(|input| input.key_pressed(Key::Escape)) {
        answer = Some(false);
    }
    answer
}

/// Size of a basemap's preview in the picker.
const PREVIEW: egui::Vec2 = vec2(200., 120.);

/// How many previews the picker has in a row.
const COLUMNS: usize = 3;

/// How tall the picker's previews get, before they scroll. Part of a third row shows, to hint
/// that there are more.
const PREVIEWS_HEIGHT: f32 = 380.;

/// The window to swap the map the places are drawn on, picking from previews of each, showing the
/// same place as the map. Returns whether it stays open.
fn choose_basemap(ui: &Ui, map: Rect, basemaps: &mut Basemaps, map_memory: &MapMemory) -> bool {
    let mut open = true;
    let mut chosen = None;

    Window::new("Map style")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(map.center())
        // Above the place's window, however much that one gets clicked.
        .order(Order::Foreground)
        .show(ui.ctx(), |ui| {
            ScrollArea::vertical()
                .max_height(PREVIEWS_HEIGHT)
                .show(ui, |ui| {
                    let indices: Vec<usize> = (0..basemaps.len()).collect();
                    for row in indices.chunks(COLUMNS) {
                        ui.horizontal(|ui| {
                            for &index in row {
                                ui.vertical(|ui| {
                                    ui.set_width(PREVIEW.x);
                                    if preview(ui, basemaps, index, map_memory) {
                                        chosen = Some(index);
                                    }
                                });
                            }
                        });

                        // Sets a preview apart from the name of the one below it.
                        ui.add_space(6.);
                    }
                });
        });

    if let Some(index) = chosen {
        basemaps.select(index);
    }

    open
}

/// The basemap's name, and the same place as the map drawn on it. Returns whether it was clicked.
fn preview(ui: &mut Ui, basemaps: &mut Basemaps, index: usize, map_memory: &MapMemory) -> bool {
    ui.add(egui::Label::new(basemaps.name(index)).truncate());

    // Built only once scrolled into view, so that the others do not start loading tiles nobody
    // looks at.
    let (rect, _) = ui.allocate_exact_size(PREVIEW, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return false;
    }

    let selected = index == basemaps.selected();
    let Some(basemap) = basemaps.get_mut(index) else {
        return false;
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

    let clicked = ui.put(rect, preview).clicked();

    if selected {
        ui.painter().rect_stroke(
            rect,
            0.,
            Stroke::new(2., ui.visuals().selection.stroke.color),
            StrokeKind::Outside,
        );
    }

    clicked
}

/// Buttons to choose the basemap, to zoom in and out, and to go back home.
fn controls(ui: &Ui, map: Rect, map_memory: &mut MapMemory, choosing_basemap: &mut bool) {
    Window::new("Map controls")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(map.left_bottom() + vec2(10., -10.))
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                let basemaps =
                    Button::new(RichText::new("🗺").heading()).selected(*choosing_basemap);
                if ui.add(basemaps).clicked() {
                    *choosing_basemap = !*choosing_basemap;
                }

                if ui.button(RichText::new("➕").heading()).clicked() {
                    let _ = map_memory.zoom_in();
                }

                if ui.button(RichText::new("➖").heading()).clicked() {
                    let _ = map_memory.zoom_out();
                }

                // Only once the map is dragged away.
                if map_memory.detached().is_some() {
                    let home = ui
                        .button(RichText::new("⌂").heading())
                        .on_hover_text("Go back home");
                    if home.clicked() {
                        map_memory.follow_my_position();
                    }
                }
            });
        });
}

/// A journal we failed to read is complained about, and not quietly treated as an empty one,
/// which would risk overwriting it with nothing.
fn complain(ui: &Ui, map: Rect, problem: &str) {
    Window::new("Journal")
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(map.center())
        .show(ui.ctx(), |ui| {
            ui.label(problem);
        });
}

/// OpenStreetMap requires the map to be credited, wherever it is shown.
fn acknowledge(ui: &Ui, map: Rect, attributions: Vec<sources::Attribution>) {
    Window::new("Acknowledge")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .pivot(Align2::LEFT_TOP)
        .fixed_pos(map.left_top() + vec2(10., 10.))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The app, with a journal of `places` which saves to a file of its own.
    struct Fixture {
        wanderers: Wanderers,
        path: PathBuf,
    }

    impl Fixture {
        fn new(name: &str, places: &[&Place]) -> Self {
            let path = std::env::temp_dir().join(format!(
                "wanderers-app-{}-{name}.geojson",
                std::process::id()
            ));
            let mut wanderers = Wanderers::new(egui::Context::default(), path.clone());
            wanderers.journal = Ok(Journal {
                path: path.clone(),
                places: places.iter().map(|&place| place.clone()).collect(),
            });
            Self { wanderers, path }
        }

        /// As read back from the file.
        fn saved(&self) -> Vec<String> {
            Journal::load(&self.path)
                .unwrap()
                .places
                .into_iter()
                .map(|place| place.name)
                .collect()
        }

        fn rename(&mut self, name: &str) {
            self.wanderers.editing.as_mut().unwrap().place.name = name.to_owned();
        }

        fn edited_name(&self) -> Option<&str> {
            Some(&self.wanderers.editing.as_ref()?.place.name)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    fn rynek() -> Place {
        Place::new(lon_lat(17.0321, 51.1101), "Rynek")
    }

    fn sniezka() -> Place {
        Place::new(lon_lat(15.7400, 50.7360), "Śnieżka")
    }

    #[test]
    fn opening_another_place_saves_the_changes_to_the_open_one() {
        let (rynek, sniezka) = (rynek(), sniezka());
        let mut fixture = Fixture::new("switch", &[&rynek, &sniezka]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.open(sniezka.id);

        assert_eq!(fixture.saved(), ["Rynek Główny", "Śnieżka"]);
        assert_eq!(fixture.edited_name(), Some("Śnieżka"));
        assert_eq!(fixture.wanderers.selected, Some(sniezka.id));
    }

    #[test]
    fn opening_a_place_without_changes_to_the_open_one_saves_nothing() {
        let (rynek, sniezka) = (rynek(), sniezka());
        let mut fixture = Fixture::new("unchanged", &[&rynek, &sniezka]);

        fixture.wanderers.open(rynek.id);
        fixture.wanderers.open(sniezka.id);

        assert!(!fixture.path.exists());
    }

    #[test]
    fn opening_the_open_place_again_keeps_its_changes() {
        let rynek = rynek();
        let mut fixture = Fixture::new("again", &[&rynek]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.open(rynek.id);

        assert_eq!(fixture.edited_name(), Some("Rynek Główny"));
        assert!(!fixture.path.exists());
    }

    #[test]
    fn a_new_place_without_a_name_or_photos_is_dropped_when_another_opens() {
        let rynek = rynek();
        let mut fixture = Fixture::new("new", &[&rynek]);
        fixture.wanderers.editing = Some(Editing::new(lon_lat(17.0, 51.0)));

        fixture.wanderers.open(rynek.id);

        assert!(!fixture.path.exists());
        assert_eq!(fixture.edited_name(), Some("Rynek"));
    }

    #[test]
    fn a_new_place_with_a_name_is_added_when_another_opens() {
        let rynek = rynek();
        let mut fixture = Fixture::new("named", &[&rynek]);
        fixture.wanderers.editing = Some(Editing::new(lon_lat(17.0, 51.0)));
        fixture.rename("Somewhere");

        fixture.wanderers.open(rynek.id);

        assert_eq!(fixture.saved(), ["Rynek", "Somewhere"]);
    }

    #[test]
    fn a_new_place_is_kept_once_it_has_a_name_and_is_no_longer_new() {
        let mut fixture = Fixture::new("kept", &[]);
        fixture.wanderers.editing = Some(Editing::new(lon_lat(17.0, 51.0)));

        assert!(!fixture.wanderers.keep());
        fixture.rename("Somewhere");
        assert!(fixture.wanderers.keep());

        assert_eq!(fixture.saved(), ["Somewhere"]);
        let editing = fixture.wanderers.editing.as_ref().unwrap();
        assert!(!editing.new);
        assert_eq!(fixture.wanderers.selected, Some(editing.place.id));
    }

    #[test]
    fn keeping_an_unchanged_place_writes_nothing() {
        let rynek = rynek();
        let mut fixture = Fixture::new("unchanged-kept", &[&rynek]);
        fixture.wanderers.open(rynek.id);

        assert!(!fixture.wanderers.keep());
        assert!(!fixture.path.exists());
    }

    #[test]
    fn closing_keeps_the_changes_and_the_place_selected() {
        let rynek = rynek();
        let mut fixture = Fixture::new("close", &[&rynek]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.edited(Outcome::Close);

        assert_eq!(fixture.saved(), ["Rynek Główny"]);
        assert!(fixture.wanderers.editing.is_none());
        assert_eq!(fixture.wanderers.selected, Some(rynek.id));
    }

    #[test]
    fn removing_takes_the_place_out_and_selects_nothing() {
        let (rynek, sniezka) = (rynek(), sniezka());
        let mut fixture = Fixture::new("remove", &[&rynek, &sniezka]);

        fixture.wanderers.open(rynek.id);
        fixture.wanderers.edited(Outcome::Remove);

        assert_eq!(fixture.saved(), ["Śnieżka"]);
        assert_eq!(fixture.wanderers.selected, None);
    }

    #[test]
    fn starting_to_add_closes_the_open_place_and_keeps_its_changes() {
        let rynek = rynek();
        let mut fixture = Fixture::new("start-adding", &[&rynek]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.start_adding();

        assert!(fixture.wanderers.adding);
        assert_eq!(fixture.saved(), ["Rynek Główny"]);
        assert!(fixture.wanderers.editing.is_none());
        assert_eq!(fixture.wanderers.selected, None);
    }

    #[test]
    fn adding_opens_a_new_place_where_the_pin_is() {
        let mut fixture = Fixture::new("add-at", &[]);
        let position = lon_lat(17.0, 51.0);

        fixture.wanderers.start_adding();
        fixture.wanderers.add_at(position);

        assert!(!fixture.wanderers.adding);
        let editing = fixture.wanderers.editing.as_ref().unwrap();
        assert!(editing.new);
        assert_eq!(editing.place.position, position);
        assert!(!fixture.path.exists());
    }

    #[test]
    fn opening_a_place_stops_adding() {
        let rynek = rynek();
        let mut fixture = Fixture::new("stop-adding", &[&rynek]);

        fixture.wanderers.start_adding();
        fixture.wanderers.open(rynek.id);

        assert!(!fixture.wanderers.adding);
        assert_eq!(fixture.edited_name(), Some("Rynek"));
    }
}
