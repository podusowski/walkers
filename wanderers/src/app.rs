use std::path::PathBuf;

use egui::{
    Align2, Button, DragPanButtons, Id, Image, Key, Order, Panel, PointerButton, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Window, vec2,
};
use egui_extras::DatePickerButton;
use jiff::civil::Date;
use uuid::Uuid;
use walkers::{Map, MapMemory, Position, lon_lat, sources};

use crate::{
    basemaps::{Basemaps, basemaps},
    browser::{self, Browser},
    journal::{self, Journal, Place},
    panel::{self, Picked},
    places::{self, Places},
    thumbnails::{TILE, Thumbnails, tile},
};

/// Where the map is centered when the app starts, until the journal has a say in it.
fn home() -> Position {
    lon_lat(17.032094, 51.110090)
}

/// How wide the journal's panel starts.
const PANEL_WIDTH: f32 = 340.;

/// How far the map zooms in, at least, to show a place picked in the journal.
const PLACE_ZOOM: f64 = 14.;

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// A place being edited: a new one clicked on the map, or one of the journal's clicked to change
/// it.
struct Editing {
    /// A copy, which replaces the journal's once saved.
    place: Place,

    /// Not in the journal yet.
    new: bool,

    /// Open while choosing the photos.
    browser: Option<Browser>,
    asked_for_focus: bool,
}

impl Editing {
    /// Visited today, unless told otherwise.
    fn new(position: Position) -> Self {
        let mut place = Place::new(position, "");
        place.date = Some(today());
        Self {
            place,
            new: true,
            browser: None,
            asked_for_focus: false,
        }
    }

    fn of(place: &Place) -> Self {
        Self {
            place: place.clone(),
            new: false,
            browser: None,
            asked_for_focus: false,
        }
    }
}

enum Outcome {
    StillOpen,
    Save,
    Remove,
    Cancel,
}

pub struct Wanderers {
    basemaps: Basemaps,

    /// The window to choose the basemap in is open.
    choosing_basemap: bool,

    map_memory: MapMemory,
    journal: Result<Journal, journal::Error>,
    editing: Option<Editing>,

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

    /// Picked in the journal: the map moves to it.
    fn select(&mut self, id: Uuid) {
        self.selected = Some(id);
        let Some(place) = self.journal_places().iter().find(|place| place.id == id) else {
            return;
        };

        self.map_memory.center_at(place.position);
        let _ = self
            .map_memory
            .set_zoom(self.map_memory.zoom().max(PLACE_ZOOM));
    }

    /// A click on one of the journal's places opens it. A click anywhere else starts a new
    /// place there, or moves the new one being added.
    fn clicked(&mut self, position: Position) {
        let zoom = self.map_memory.zoom();
        let id = self
            .basemaps
            .selected_mut()
            .and_then(|basemap| places::at(basemap, position, zoom));
        let opened = id.and_then(|id| {
            let place = self.journal_places().iter().find(|place| place.id == id)?;
            Some(Editing::of(place))
        });

        self.selected = id;
        self.scroll_to_selected = id.is_some();

        match (opened, &mut self.editing) {
            (Some(opened), _) => self.editing = Some(opened),
            (None, Some(editing)) if editing.new => editing.place.position = position,
            (None, _) => self.editing = Some(Editing::new(position)),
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

    fn save(&mut self, editing: Editing) {
        let saved = editing.place;
        self.change(
            |places| match places.iter_mut().find(|place| place.id == saved.id) {
                Some(place) => *place = saved,
                None => places.push(saved),
            },
        );
    }

    fn remove(&mut self, editing: Editing) {
        let removed = editing.place.id;
        self.change(|places| places.retain(|place| place.id != removed));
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
                    &self.thumbnails,
                ),
                Err(_) => Picked::default(),
            })
            .inner;
        self.scroll_to_selected = false;

        // The map is drawn after the journal, so these show in this frame already.
        if let Some(id) = picked.clicked {
            self.select(id);
        }
        if picked.clicked.is_some() || picked.hovered != self.hovered {
            self.hovered = picked.hovered;
            self.show_places();
        }

        // What the journal leaves, for the map and the windows over it.
        let map_rect = ui.available_rect_before_wrap();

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

        let mut changed = false;

        if let Some(position) = clicked_at {
            self.clicked(position);
            changed = true;
        }

        if let Some(mut editing) = self.editing.take() {
            // A journal which could not be read cannot be changed anyway.
            let outcome = match &self.journal {
                Ok(journal) => {
                    choose_photos(ui, &mut editing, journal, &self.thumbnails);
                    edit_place(ui, map_rect, &mut editing, journal, &self.thumbnails)
                }
                Err(_) => Outcome::Cancel,
            };

            match outcome {
                Outcome::StillOpen => self.editing = Some(editing),
                Outcome::Save => {
                    self.selected = Some(editing.place.id);
                    self.scroll_to_selected = true;
                    self.save(editing);
                    changed = true;
                }
                Outcome::Remove => {
                    self.remove(editing);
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

/// The window with the date of the visit, the name and the photos of a place: a new one, or one
/// of the journal's, which can also be removed.
fn edit_place(
    ui: &Ui,
    map: Rect,
    editing: &mut Editing,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Outcome {
    let mut outcome = Outcome::StillOpen;
    let title = if editing.new { "New place" } else { "Place" };

    // Where it was before, until moved.
    let bottom = map.center_bottom() - vec2(0., 10.);

    Window::new(title)
        .id(Id::unique("place"))
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .default_pos(bottom)
        .show(ui.ctx(), |ui| {
            match &mut editing.place.date {
                Some(date) => {
                    ui.add(DatePickerButton::new(date));
                }
                None => {
                    if ui.button("Add the date of the visit").clicked() {
                        editing.place.date = Some(today());
                    }
                }
            }

            let name = ui.text_edit_singleline(&mut editing.place.name);

            if !editing.asked_for_focus {
                editing.asked_for_focus = true;
                name.request_focus();
            }

            if name.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                outcome = Outcome::Save;
            }

            ui.weak(format!(
                "{:.04} {:.04}",
                editing.place.position.x(),
                editing.place.position.y()
            ));

            photos(ui, editing, journal, thumbnails);

            ui.horizontal(|ui| {
                let save = if editing.new { "Add" } else { "Save" };
                if ui.button(save).clicked() {
                    outcome = Outcome::Save;
                }

                if !editing.new && ui.button("Remove").clicked() {
                    outcome = Outcome::Remove;
                }

                if ui.button("Cancel").clicked() || ui.input(|input| input.key_pressed(Key::Escape))
                {
                    outcome = Outcome::Cancel;
                }
            });
        });

    outcome
}

/// How wide the row of a place's photos gets, before it scrolls.
const PHOTOS_WIDTH: f32 = 400.;

/// The place's photos in a row, which scrolls once it is wide, and a way to choose them.
fn photos(ui: &mut Ui, editing: &mut Editing, journal: &Journal, thumbnails: &Thumbnails) {
    let mut removed = None;

    if !editing.place.photos.is_empty() {
        ScrollArea::horizontal()
            .max_width(PHOTOS_WIDTH)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, photo) in editing.place.photos.iter().enumerate() {
                        tile(ui, thumbnails, &journal.photo(photo), TILE, false).context_menu(
                            |ui| {
                                if ui.button("Remove from the place").clicked() {
                                    removed = Some(index);
                                }
                            },
                        );
                    }
                });
            });
    }

    if let Some(index) = removed {
        editing.place.photos.remove(index);
    }

    let choose = ui.add_enabled(editing.browser.is_none(), Button::new("Choose photos…"));
    if choose.clicked() {
        editing.browser = Some(Browser::new(journal, editing.place.photos.clone()));
    }
}

/// The window to choose the place's photos in, while it is open.
fn choose_photos(ui: &Ui, editing: &mut Editing, journal: &Journal, thumbnails: &Thumbnails) {
    let Some(browser) = &mut editing.browser else {
        return;
    };

    match browser.show(ui.ctx(), journal, thumbnails) {
        browser::Outcome::StillBrowsing => {}
        browser::Outcome::Done(chosen) => {
            editing.place.photos = chosen;
            editing.browser = None;
        }
        browser::Outcome::Cancel => editing.browser = None,
    }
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
