use std::path::PathBuf;

use egui::{
    Align2, Button, DragPanButtons, Id, Image, Key, PointerButton, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, Window, vec2,
};
use egui_extras::DatePickerButton;
use jiff::civil::Date;
use uuid::Uuid;
use walkers::{Map, MapMemory, Position, lon_lat, sources};

use crate::{
    basemaps::{Basemaps, basemaps},
    browser::{self, Browser},
    journal::{self, Journal, Place},
    places::Places,
    thumbnails::{Thumbnails, tile},
};

/// Where the map is centered when the app starts, until the journal has a say in it.
fn home() -> Position {
    lon_lat(17.032094, 51.110090)
}

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// A place being named: a new one clicked on the map, or one of the journal's clicked to change
/// it.
struct Naming {
    /// Of the journal's place. `None` for a new one.
    id: Option<Uuid>,
    position: Position,
    name: String,
    date: Option<Date>,

    /// Paths within the journal's folder, as the place refers to them.
    photos: Vec<String>,

    /// Open while choosing the photos.
    browser: Option<Browser>,
    asked_for_focus: bool,
}

impl Naming {
    /// Visited today, unless told otherwise.
    fn new(position: Position) -> Self {
        Self {
            id: None,
            position,
            name: String::new(),
            date: Some(today()),
            photos: Vec::new(),
            browser: None,
            asked_for_focus: false,
        }
    }

    fn of(place: &Place) -> Self {
        Self {
            id: Some(place.id),
            position: place.position,
            name: place.name.to_owned(),
            date: place.date,
            photos: place.photos.clone(),
            browser: None,
            asked_for_focus: false,
        }
    }
}

enum Outcome {
    StillTyping,
    Save,
    Remove,
    Cancel,
}

pub struct Wanderers {
    basemaps: Basemaps,
    map_memory: MapMemory,
    journal: Result<Journal, journal::Error>,
    naming: Option<Naming>,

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
            map_memory: MapMemory::default(),
            journal: Journal::load(journal),
            naming: None,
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

    /// Hand the places over to be drawn, after any change to them or to the new one.
    fn show_places(&self) {
        let pending = self
            .naming
            .as_ref()
            .filter(|naming| naming.id.is_none())
            .map(|naming| naming.position);
        self.places.show(self.journal_places(), pending);
    }

    /// A click on one of the journal's places opens it. A click anywhere else starts a new
    /// place there, or moves the new one being named.
    fn clicked(&mut self, position: Position) {
        let zoom = self.map_memory.zoom();
        let id = self
            .basemaps
            .selected_mut()
            .and_then(|basemap| self.places.at(basemap, position, zoom));
        let opened = id.and_then(|id| {
            let place = self.journal_places().iter().find(|place| place.id == id)?;
            Some(Naming::of(place))
        });

        match (opened, &mut self.naming) {
            (Some(opened), _) => self.naming = Some(opened),
            (None, Some(naming)) if naming.id.is_none() => naming.position = position,
            (None, _) => self.naming = Some(Naming::new(position)),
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

    fn save(&mut self, naming: Naming) {
        match naming.id {
            None => self.change(|places| {
                let mut place = Place::new(naming.position, naming.name);
                place.date = naming.date;
                place.photos = naming.photos;
                places.push(place);
            }),
            Some(id) => self.change(|places| {
                if let Some(place) = places.iter_mut().find(|place| place.id == id) {
                    place.name = naming.name;
                    place.date = naming.date;
                    place.photos = naming.photos;
                }
            }),
        }
    }

    fn remove(&mut self, naming: Naming) {
        if let Some(id) = naming.id {
            self.change(|places| places.retain(|place| place.id != id));
        }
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

        let mut changed = false;

        if let Some(position) = clicked_at {
            self.clicked(position);
            changed = true;
        }

        if let Some(mut naming) = self.naming.take() {
            // A journal which could not be read cannot be changed anyway.
            let outcome = match &self.journal {
                Ok(journal) => {
                    choose_photos(ui, &mut naming, journal, &self.thumbnails);
                    ask_for_name(ui, &mut naming, journal, &self.thumbnails)
                }
                Err(_) => Outcome::Cancel,
            };

            match outcome {
                Outcome::StillTyping => self.naming = Some(naming),
                Outcome::Save => {
                    self.save(naming);
                    changed = true;
                }
                Outcome::Remove => {
                    self.remove(naming);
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

/// Asks for the date of the visit and the name of a place: a new one, or one of the journal's,
/// which can also be removed.
fn ask_for_name(
    ui: &Ui,
    naming: &mut Naming,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Outcome {
    let mut outcome = Outcome::StillTyping;
    let title = if naming.id.is_some() {
        "Place"
    } else {
        "New place"
    };

    // Where it was before, until moved.
    let bottom = ui.ctx().content_rect().center_bottom() - vec2(0., 10.);

    Window::new(title)
        .id(Id::unique("place"))
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .default_pos(bottom)
        .show(ui.ctx(), |ui| {
            match &mut naming.date {
                Some(date) => {
                    ui.add(DatePickerButton::new(date));
                }
                None => {
                    if ui.button("Add the date of the visit").clicked() {
                        naming.date = Some(today());
                    }
                }
            }

            let name = ui.text_edit_singleline(&mut naming.name);

            if !naming.asked_for_focus {
                naming.asked_for_focus = true;
                name.request_focus();
            }

            if name.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                outcome = Outcome::Save;
            }

            ui.weak(format!(
                "{:.04} {:.04}",
                naming.position.x(),
                naming.position.y()
            ));

            photos(ui, naming, journal, thumbnails);

            ui.horizontal(|ui| {
                let save = if naming.id.is_some() { "Save" } else { "Add" };
                if ui.button(save).clicked() {
                    outcome = Outcome::Save;
                }

                if naming.id.is_some() && ui.button("Remove").clicked() {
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
fn photos(ui: &mut Ui, naming: &mut Naming, journal: &Journal, thumbnails: &Thumbnails) {
    let mut removed = None;

    if !naming.photos.is_empty() {
        ScrollArea::horizontal()
            .max_width(PHOTOS_WIDTH)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, photo) in naming.photos.iter().enumerate() {
                        tile(ui, thumbnails, &journal.photo(photo), false).context_menu(|ui| {
                            if ui.button("Remove from the place").clicked() {
                                removed = Some(index);
                            }
                        });
                    }
                });
            });
    }

    if let Some(index) = removed {
        naming.photos.remove(index);
    }

    let choose = ui.add_enabled(naming.browser.is_none(), Button::new("Choose photos…"));
    if choose.clicked() {
        naming.browser = Some(Browser::new(journal, naming.photos.clone()));
    }
}

/// The window to choose the place's photos in, while it is open.
fn choose_photos(ui: &Ui, naming: &mut Naming, journal: &Journal, thumbnails: &Thumbnails) {
    let Some(browser) = &mut naming.browser else {
        return;
    };

    match browser.show(ui.ctx(), journal, thumbnails) {
        browser::Outcome::StillBrowsing => {}
        browser::Outcome::Done(chosen) => {
            naming.photos = chosen;
            naming.browser = None;
        }
        browser::Outcome::Cancel => naming.browser = None,
    }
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
