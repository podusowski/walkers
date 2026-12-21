use std::path::PathBuf;

use egui::{
    Align, Align2, Area, Color32, CursorIcon, DragPanButtons, FontId, Frame, Id, Image, Key,
    Layout, Margin, Order, Painter, Panel, PointerButton, Pos2, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Theme, Ui, Vec2, Window, pos2, vec2,
};
use jiff::civil::DateTime;
use uuid::Uuid;
use walkers::{Map, MapMemory, Position, lon_lat, sources};

use crate::{
    basemaps::{Basemaps, Tone, basemaps},
    guesses::{self, Guess},
    journal::{self, Journal, Journey},
    overlay::{self, Marker, Overlay},
    panel::{self, Picked},
    postcard::{self, Kind, Outcome, Postcard},
    scan::Scan,
    thumbnails::Thumbnails,
};

/// Where the map starts while no home is set.
fn start() -> Position {
    lon_lat(17.032094, 51.110090)
}

/// How wide the panel starts.
const PANEL_WIDTH: f32 = 340.;

/// How far the map zooms in, at least, to show what is picked in the panel.
const PLACE_ZOOM: f64 = 14.;

/// Color of the pin showing where a new journey, a place, or home goes.
const PIN: Color32 = Color32::from_rgb(0xe0, 0x6c, 0x00);

/// What the pin in the middle of the map is for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pin {
    /// A new journey, starting with a place there.
    Journey,

    /// Another place of the open journey.
    Place,

    /// The place the open journey shows, put elsewhere.
    Move,

    Home,
}

/// What is picked in the panel or on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Selected {
    Journey(Uuid),

    /// A journey guessed from the photos, by when its first and its last photo were taken.
    Guess([DateTime; 2]),
}

pub struct Wanderers {
    basemaps: Basemaps,

    /// The window to choose the basemap in is open.
    choosing_basemap: bool,

    map_memory: MapMemory,
    journal: Result<Journal, journal::Error>,

    /// The open journey. Hidden while a pin is put down for another of its places.
    postcard: Option<Postcard>,

    /// A pin in the middle of the map shows where a new journey, a place, or home goes.
    pin: Option<Pin>,

    selected: Option<Selected>,

    /// The journey under the pointer in the panel.
    hovered: Option<Uuid>,

    /// The panel is yet to scroll to what is selected, as it was picked on the map.
    scroll_to_selected: bool,

    /// The places of the journal's journeys, of the new one, and of the guesses, as every basemap
    /// draws them over itself.
    overlay: Overlay,

    thumbnails: Thumbnails,

    /// When and where the photos in the journal's folder were taken.
    scan: Option<Scan>,

    /// The journeys guessed from the photos, away from home.
    guesses: Vec<Guess>,

    /// How many photos the journeys were guessed from, unless they are to be guessed again.
    guessed_from: Option<usize>,

    /// When the journeys were last guessed, in seconds of egui's clock.
    guessed_at: f64,

    /// Something which went wrong after the journal was read, such as a failed save.
    problem: Option<String>,
}

impl Wanderers {
    pub fn new(egui_ctx: egui::Context, journal: PathBuf) -> Self {
        let overlay = Overlay::default();
        let journal = Journal::load(journal);
        let scan = journal
            .as_ref()
            .ok()
            .map(|journal| Scan::start(journal.folder().to_owned(), egui_ctx.clone()));
        Self {
            basemaps: basemaps(egui_ctx.clone(), overlay.clone()),
            choosing_basemap: false,
            map_memory: MapMemory::default(),
            journal,
            postcard: None,
            pin: None,
            selected: None,
            hovered: None,
            scroll_to_selected: false,
            overlay,
            thumbnails: Thumbnails::new(egui_ctx),
            scan,
            guesses: Vec::new(),
            guessed_from: None,
            guessed_at: 0.,
            problem: None,
        }
    }

    /// Where the map starts, and where it goes back to.
    fn home(&self) -> Position {
        self.journal
            .as_ref()
            .ok()
            .and_then(|journal| journal.home)
            .unwrap_or_else(start)
    }

    fn journeys(&self) -> &[Journey] {
        self.journal
            .as_ref()
            .map_or(&[][..], |journal| &journal.journeys)
    }

    /// The selected journey, if a journey of the journal is selected.
    fn selected_journey(&self) -> Option<Uuid> {
        match self.selected? {
            Selected::Journey(id) => Some(id),
            Selected::Guess(_) => None,
        }
    }

    /// The selected guess, by its place among the guesses, if a guess is selected.
    fn selected_guess(&self) -> Option<usize> {
        match self.selected? {
            Selected::Journey(_) => None,
            Selected::Guess(span) => self.guesses.iter().position(|guess| guess.span() == span),
        }
    }

    /// Hand the places of the journeys, as the open one is being changed, those of a new one, the
    /// guesses and what is highlighted over to be drawn. Returns whether that changed what is
    /// drawn.
    fn update_overlay(&self) -> bool {
        let open = self
            .postcard
            .as_ref()
            .filter(|postcard| matches!(postcard.kind, Kind::InJournal))
            .map(|postcard| &postcard.journey);
        let journeys: Vec<&Journey> = self
            .journeys()
            .iter()
            .map(|journey| match open {
                Some(open) if open.id == journey.id => open,
                _ => journey,
            })
            .collect();
        // A guessed journey is drawn as its guess.
        let pending = self
            .postcard
            .as_ref()
            .filter(|postcard| matches!(postcard.kind, Kind::New))
            .map(|postcard| &postcard.journey);
        let highlighted: Vec<Marker> = [
            self.selected_journey().map(Marker::Journey),
            self.selected_guess().map(Marker::Guess),
            self.hovered.map(Marker::Journey),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.overlay
            .set(&journeys, pending, &self.guesses, &highlighted)
    }

    /// Picked in the panel: it is selected, and the map moves to it. Picked again, or by one of
    /// its photos, it opens, showing that photo.
    fn picked(&mut self, marker: Marker, photo: Option<usize>) {
        let (selected, position) = match marker {
            Marker::Journey(id) => {
                let Some(journey) = self.journeys().iter().find(|journey| journey.id == id) else {
                    return;
                };
                let position = journey.places.first().map(|place| place.position);
                (Selected::Journey(id), position)
            }
            Marker::Place(_) => return,
            Marker::Guess(index) => {
                let Some(guess) = self.guesses.get(index) else {
                    return;
                };
                (Selected::Guess(guess.span()), Some(guess.position))
            }
        };

        if photo.is_some() || self.selected == Some(selected) {
            self.open_marker(marker);
            if let (Some(photo), Some(postcard)) = (photo, &mut self.postcard) {
                postcard.show_photo(photo);
            }
        } else {
            self.close();
            self.pin = None;
            self.selected = Some(selected);
        }

        if let Some(position) = position {
            self.go_to(position);
        }
    }

    /// The map moves to `position`, close enough to see what is around it.
    fn go_to(&mut self, position: Position) {
        self.map_memory.center_at(position);
        let _ = self
            .map_memory
            .set_zoom(self.map_memory.zoom().max(PLACE_ZOOM));
    }

    /// The journey, the journey at the place, or the guess opens.
    fn open_marker(&mut self, marker: Marker) {
        match marker {
            Marker::Journey(id) => self.open(id),
            Marker::Place(id) => self.open_at(id),
            Marker::Guess(index) => self.open_guess(index),
        }
    }

    /// The journey with `id` is selected and opens, unless it is open already. The journey open
    /// before keeps its changes. The pin goes away.
    fn open(&mut self, id: Uuid) {
        self.pin = None;
        self.selected = Some(Selected::Journey(id));
        if self
            .postcard
            .as_ref()
            .is_some_and(|postcard| postcard.journey.id == id)
        {
            return;
        }

        self.close();
        if let Some(journey) = self.journeys().iter().find(|journey| journey.id == id) {
            self.postcard = Some(Postcard::of(journey));
        }
    }

    /// The journey of the place with `id` opens, showing that place.
    fn open_at(&mut self, place: Uuid) {
        let open = self.postcard.as_ref().map(|postcard| &postcard.journey);
        let journey = open
            .filter(|journey| journey.places.iter().any(|found| found.id == place))
            .map(|journey| journey.id)
            .or_else(|| {
                let journal = self.journal.as_ref().ok()?;
                Some(journal.journey_of(place)?.id)
            });
        let Some(journey) = journey else {
            return;
        };

        self.open(journey);
        if let Some(postcard) = &mut self.postcard {
            postcard.show_place(place);
        }
    }

    /// Write out the journal, which just changed, and guess the journeys from it again.
    fn save(&mut self) {
        if let Ok(journal) = &self.journal {
            // Written out right away, so that there is no unsaved journal to lose.
            self.problem = journal.save().err().map(|error| error.to_string());
        }
        self.guessed_from = None;
    }

    /// Stop showing the journey, keeping the changes. A new journey not worth adding is dropped.
    fn close(&mut self) {
        self.keep();
        self.postcard = None;
    }

    /// Write the open journey to the journal, if it changed. A new journey goes in once it is
    /// worth adding, and is not new from then on. Returns whether the journal changed.
    fn keep(&mut self) -> bool {
        let (Some(postcard), Ok(journal)) = (&mut self.postcard, &mut self.journal) else {
            return false;
        };

        if !matches!(postcard.kind, Kind::InJournal) {
            if !postcard.worth_adding() {
                return false;
            }
            postcard.kind = Kind::InJournal;
            self.selected = Some(Selected::Journey(postcard.journey.id));
            self.scroll_to_selected = true;
            journal.journeys.push(postcard.journey.clone());
        } else {
            let Some(journey) = journal
                .journeys
                .iter_mut()
                .find(|journey| journey.id == postcard.journey.id)
            else {
                return false;
            };
            if *journey == postcard.journey {
                return false;
            }
            *journey = postcard.journey.clone();
        }

        self.save();
        true
    }

    /// A click on the map at `position`.
    fn clicked(&mut self, position: Position) {
        let zoom = self.map_memory.zoom();
        let marker = self
            .basemaps
            .selected_mut()
            .and_then(|basemap| overlay::at(basemap, position, zoom));
        self.clicked_on(marker);
    }

    /// A click on a place of one of the journal's journeys opens the journey at it, and one on a
    /// guess opens the guess. A click beside them closes what is open, and selects nothing.
    /// While the pin is out, a click beside them does nothing.
    fn clicked_on(&mut self, marker: Option<Marker>) {
        match marker {
            Some(marker) => {
                self.open_marker(marker);
                self.scroll_to_selected = true;
            }
            // Ignored while the pin is out, which may be for another place of the open journey.
            None if self.pin.is_some() => {}
            None => {
                self.close();
                self.selected = None;
            }
        }
    }

    /// Show the pin, for the map to be moved under it. For a new journey or home, the open journey
    /// is closed. For another place of the open journey, or to move the place it shows, it is
    /// hidden meanwhile, and the map moves to that place. The pin for home starts on the home set
    /// before.
    fn start_pinning(&mut self, pin: Pin) {
        match pin {
            Pin::Journey | Pin::Home => {
                self.close();
                self.selected = None;
            }
            Pin::Place | Pin::Move => {
                let shown = self.postcard.as_ref().and_then(Postcard::place);
                if let Some(position) = shown.map(|place| place.position) {
                    self.map_memory.center_at(position);
                }
            }
        }
        self.pin = Some(pin);
        if pin == Pin::Home {
            self.map_memory.center_at(self.home());
        }
    }

    /// The pin is put down at `position`: a new journey opens with a place there, the open journey
    /// gets a place there, the place it shows moves there, or home moves there.
    fn pinned(&mut self, position: Position) {
        match self.pin.take() {
            Some(Pin::Journey) => self.postcard = Some(Postcard::new(position)),
            Some(Pin::Place) => {
                if let Some(postcard) = &mut self.postcard {
                    postcard.add_place(position);
                }
            }
            Some(Pin::Move) => {
                if let Some(postcard) = &mut self.postcard {
                    postcard.move_place(position);
                }
            }
            Some(Pin::Home) => {
                let Ok(journal) = &mut self.journal else {
                    return;
                };
                journal.home = Some(position);
                self.save();
            }
            None => {}
        }
    }

    /// The guess, by its place among them, is selected and opens as a journey which is not in the
    /// journal until it is changed or added, unless it is open already. The pin goes away.
    fn open_guess(&mut self, index: usize) {
        let Some(guess) = self.guesses.get(index) else {
            return;
        };
        let span = guess.span();
        self.pin = None;
        self.selected = Some(Selected::Guess(span));
        if self.opened_guess() == Some(span) {
            return;
        }

        let postcard = Postcard::guessed(guess);
        self.close();
        self.postcard = Some(postcard);
    }

    /// The guess, by its place among them, goes into the journal as a journey, which is selected.
    /// The map moves to it.
    fn add_guess(&mut self, index: usize) {
        if index >= self.guesses.len() {
            return;
        }
        self.close();
        let Ok(journal) = &mut self.journal else {
            return;
        };

        // Taken out now, not when the journeys are guessed again, which may be a second later.
        let journey = self.guesses.remove(index).journey();
        self.selected = Some(Selected::Journey(journey.id));
        self.scroll_to_selected = true;
        let position = journey.places.first().map(|place| place.position);
        journal.journeys.push(journey);
        self.save();
        if let Some(position) = position {
            self.go_to(position);
        }
    }

    /// The guess which took `span` was no journey. The journal keeps its time, so that it is not
    /// guessed again. It closes, if it is open.
    fn not_a_journey(&mut self, span: [DateTime; 2]) {
        let Ok(journal) = &mut self.journal else {
            return;
        };

        journal.not_journeys.push(span);
        self.save();
        self.guesses.retain(|guess| guess.span() != span);
        if self.opened_guess() == Some(span) {
            self.postcard = None;
        }
        if self.selected == Some(Selected::Guess(span)) {
            self.selected = None;
        }
    }

    /// The time which was no journey, by its place among the journal's, is forgotten, so that
    /// journeys are guessed from its photos again.
    fn bring_back(&mut self, index: usize) {
        let Ok(journal) = &mut self.journal else {
            return;
        };
        if index < journal.not_journeys.len() {
            journal.not_journeys.remove(index);
            self.save();
        }
    }

    /// When the guess open as a journey was, if one is.
    fn opened_guess(&self) -> Option<[DateTime; 2]> {
        self.postcard.as_ref()?.guessed_span()
    }

    /// Guess the journeys again if more photos were read or the journal changed. While photos are
    /// still being read, at most once a second, as there may be many of them. `now` is in seconds
    /// of egui's clock.
    fn guess_again(&mut self, now: f64) {
        let (Some(scan), Ok(journal)) = (&self.scan, &self.journal) else {
            return;
        };

        let progress = scan.progress();
        let more = self.guessed_from != Some(progress.shots.len());
        if more && (progress.done || now - self.guessed_at >= 1.) {
            let guesses = guesses::guess(&progress.shots, journal);
            self.guessed_from = Some(progress.shots.len());
            self.guessed_at = now;
            self.guesses = guesses;
        }
    }

    /// What became of the open journey. Changes are kept as they are made, but a name only once
    /// it is typed.
    fn edited(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::StillOpen => {
                if !self.postcard.as_ref().is_some_and(Postcard::typing) {
                    self.keep();
                }
            }
            Outcome::Close => self.close(),
            Outcome::Remove => {
                let Some(postcard) = self.postcard.take() else {
                    return;
                };
                self.selected = None;
                if matches!(postcard.kind, Kind::InJournal)
                    && let Ok(journal) = &mut self.journal
                {
                    journal
                        .journeys
                        .retain(|journey| journey.id != postcard.journey.id);
                    self.save();
                }
            }
            Outcome::NotAJourney => {
                if let Some(span) = self.opened_guess() {
                    self.not_a_journey(span);
                }
            }
            Outcome::AddPlace => self.start_pinning(Pin::Place),
            Outcome::MovePlace => self.start_pinning(Pin::Move),
        }
    }
}

impl eframe::App for Wanderers {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.guess_again(ui.input(|input| input.time));
        let photos = self.scan.as_ref().map(|scan| panel::FromPhotos {
            counts: scan.counts(),
            guesses: &self.guesses,
            selected: self.selected_guess(),
        });
        let picked = Panel::left("journal")
            .default_size(PANEL_WIDTH)
            .show(ui, |ui| match &self.journal {
                Ok(journal) => panel::show(
                    ui,
                    journal,
                    self.selected_journey(),
                    self.scroll_to_selected,
                    self.pin.is_some(),
                    photos,
                    &self.thumbnails,
                ),
                Err(_) => Picked::default(),
            })
            .inner;
        self.scroll_to_selected = false;

        // The map is drawn after the panel, so these show in this frame already.
        if let Some(marker) = picked.clicked {
            self.picked(marker, picked.photo);
        }
        if picked.add {
            self.start_pinning(Pin::Journey);
        }
        if picked.set_home {
            self.start_pinning(Pin::Home);
        }
        if let Some(index) = picked.add_guess {
            self.add_guess(index);
        }
        if let Some(guess) = picked
            .not_a_journey
            .and_then(|index| self.guesses.get(index))
        {
            self.not_a_journey(guess.span());
        }
        if let Some(index) = picked.bring_back {
            self.bring_back(index);
        }
        self.hovered = picked.hovered;

        // What the panel leaves, for the map and the windows over it.
        let map_rect = ui.available_rect_before_wrap();

        let home = self.home();
        let mut map = Map::new(None, &mut self.map_memory, home).zoom_with_ctrl(false);

        if let Some(basemap) = self.basemaps.selected_mut() {
            map = map.with_layer(basemap, 1.0);
        }

        let pinning = self.pin.is_some();
        let (clicked_at, center) = map
            .show(ui, |ui, response, projector, _| {
                let middle = response.rect.center();
                if pinning {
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

        if let Some(pin) = self.pin {
            match put_pin(ui, map_rect, pin) {
                Some(true) => self.pinned(center),
                Some(false) => self.pin = None,
                None => {}
            }
        }

        if let Some(position) = clicked_at {
            self.clicked(position);
        }

        if let (Some(postcard), Ok(journal), None) = (&mut self.postcard, &self.journal, self.pin) {
            let outcome = postcard::show(ui.ctx(), map_rect, postcard, journal, &self.thumbnails);
            self.edited(outcome);
        }

        // The map was drawn already, so a change to what it draws shows in the next frame.
        if self.update_overlay() {
            ui.ctx().request_repaint();
        }

        if self.choosing_basemap {
            self.choosing_basemap =
                choose_basemap(ui, map_rect, &mut self.basemaps, &self.map_memory, home);
        }
        let tone = self.basemaps.tone();
        let credits = acknowledge(ui, map_rect, tone, self.basemaps.attributions());
        controls(
            ui,
            map_rect,
            tone,
            credits - 8.,
            &mut self.map_memory,
            &mut self.choosing_basemap,
        );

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

/// What to do with the `pin`, near the bottom of the `map`. Returns whether to put it down there,
/// once that is decided. Escape is a no.
fn put_pin(ui: &Ui, map: Rect, pin: Pin) -> Option<bool> {
    let mut answer = None;
    let (text, put) = match pin {
        Pin::Journey => ("Move the map to put the pin where it started", "Add here"),
        Pin::Place => ("Move the map to put the pin on the next place", "Add here"),
        Pin::Move => (
            "Move the map to put the pin where the place is",
            "Move here",
        ),
        Pin::Home => ("Move the map to put the pin on your home", "Set home here"),
    };

    Window::new("Put the pin")
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .pivot(Align2::CENTER_BOTTOM)
        // Clear of the credits in the corner, which a narrow map would put under it.
        .fixed_pos(map.center_bottom() - vec2(0., 64.))
        .show(ui.ctx(), |ui| {
            ui.label(text);
            ui.add_space(4.);
            ui.horizontal(|ui| {
                if ui.button(RichText::new(put).strong()).clicked() {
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
/// same place as the map, which goes back to `home`. Returns whether it stays open.
fn choose_basemap(
    ui: &Ui,
    map: Rect,
    basemaps: &mut Basemaps,
    map_memory: &MapMemory,
    home: Position,
) -> bool {
    let mut open = true;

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
                                    if preview(ui, basemaps, index, map_memory, home) {
                                        basemaps.select(index);
                                    }
                                });
                            }
                        });

                        // Sets a preview apart from the name of the one below it.
                        ui.add_space(6.);
                    }
                });
        });

    open
}

/// The basemap's name, and the same place as the map drawn on it. Returns whether it was clicked.
fn preview(
    ui: &mut Ui,
    basemaps: &mut Basemaps,
    index: usize,
    map_memory: &MapMemory,
    home: Position,
) -> bool {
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
    let preview = Map::new(None, &mut memory, home)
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

/// Side of a button on the map, in points.
const BUTTON: f32 = 36.;

/// Room left between what is on the map and its edges, in points.
const EDGE: f32 = 10.;

/// The buttons on the map, in a column over its bottom right corner, ending at `bottom`, light or
/// dark as the map's `tone`. From the top: one to go back home, once the map is dragged away, a
/// pair to zoom in and out, and one to choose the map's style.
fn controls(
    ui: &Ui,
    map: Rect,
    tone: Tone,
    bottom: f32,
    map_memory: &mut MapMemory,
    choosing_basemap: &mut bool,
) {
    Area::new(Id::unique("map controls"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(map.right() - EDGE, bottom))
        .show(ui.ctx(), |ui| {
            in_tone(ui, tone);
            ui.spacing_mut().item_spacing.y = 8.;
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                // It shows over the others, so they stay where they are.
                if map_memory.detached().is_some()
                    && floating(ui, |ui| map_button(ui, "⌂", false, true))
                        .on_hover_text("Go back home")
                        .clicked()
                {
                    map_memory.follow_my_position();
                }

                floating(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    {
                        let closer = map_memory.clone().zoom_in().is_ok();
                        if map_button(ui, "+", false, closer)
                            .on_hover_text("Zoom in")
                            .clicked()
                        {
                            let _ = map_memory.zoom_in();
                        }
                        let (line, _) = ui.allocate_exact_size(vec2(BUTTON, 1.), Sense::hover());
                        ui.painter().hline(
                            line.x_range().shrink(8.),
                            line.center().y,
                            ui.visuals().widgets.noninteractive.bg_stroke,
                        );
                        let farther = map_memory.clone().zoom_out().is_ok();
                        if map_button(ui, "−", false, farther)
                            .on_hover_text("Zoom out")
                            .clicked()
                        {
                            let _ = map_memory.zoom_out();
                        }
                    }
                });

                if floating(ui, |ui| map_button(ui, "🗺", *choosing_basemap, true))
                    .on_hover_text("Map style")
                    .clicked()
                {
                    *choosing_basemap = !*choosing_basemap;
                }
            });
        });
}

/// What `add` puts in `ui`, on a rounded card which floats over the map. Returns what `add` does.
fn floating<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let visuals = ui.visuals();
    Frame::new()
        .fill(visuals.window_fill.gamma_multiply(0.94))
        .stroke(visuals.window_stroke)
        .corner_radius(BUTTON / 2.)
        .shadow(visuals.popup_shadow)
        .show(ui, add)
        .inner
}

/// A round button on the map, with `glyph` on it. It stands out while `selected`, and does
/// nothing unless `enabled`.
fn map_button(ui: &mut Ui, glyph: &str, selected: bool, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(BUTTON), sense);
    let visuals = ui.visuals();
    let inner = rect.shrink(3.);
    if selected {
        ui.painter().circle_filled(
            inner.center(),
            inner.width() / 2.,
            visuals.selection.bg_fill,
        );
    } else if enabled && response.hovered() {
        ui.painter().circle_filled(
            inner.center(),
            inner.width() / 2.,
            visuals.widgets.hovered.weak_bg_fill,
        );
    }

    let color = if !enabled {
        visuals.weak_text_color().gamma_multiply(0.5)
    } else if selected || response.hovered() {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(19.),
        color,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// What is over the map looks light on a light map, and dark on a dark one.
fn in_tone(ui: &mut Ui, tone: Tone) {
    let theme = match tone {
        Tone::Light => Theme::Light,
        Tone::Dark => Theme::Dark,
    };
    ui.set_visuals(ui.ctx().style_of(theme).visuals.clone());
}

/// OpenStreetMap requires the map to be credited, wherever it is shown. In one line of small print
/// over the map's bottom right corner, light or dark as the map's `tone`. Returns where that line
/// starts.
fn acknowledge(ui: &Ui, map: Rect, tone: Tone, attributions: Vec<sources::Attribution>) -> f32 {
    Area::new(Id::unique("acknowledge"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(map.right_bottom() - vec2(EDGE, 6.))
        .show(ui.ctx(), |ui| {
            in_tone(ui, tone);
            let visuals = ui.visuals();
            Frame::new()
                .fill(visuals.window_fill.gamma_multiply(0.8))
                .corner_radius(6.)
                .inner_margin(Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    let quiet = ui.visuals().weak_text_color();
                    ui.visuals_mut().hyperlink_color = quiet;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        for (index, attribution) in attributions.into_iter().enumerate() {
                            if index > 0 {
                                ui.label(RichText::new("·").small().color(quiet));
                            }
                            let logo = match tone {
                                Tone::Light => attribution.logo_dark,
                                Tone::Dark => attribution.logo_light,
                            };
                            if let Some(logo) = logo {
                                ui.add(Image::new(logo).max_height(14.).max_width(60.));
                            }
                            ui.hyperlink_to(
                                RichText::new(attribution.text).small(),
                                attribution.url,
                            );
                        }
                    });
                });
        })
        .response
        .rect
        .top()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Place;

    /// The app, with a journal of `journeys` which saves to a file of its own.
    struct Fixture {
        wanderers: Wanderers,
        path: PathBuf,
    }

    impl Fixture {
        fn new(name: &str, journeys: &[&Journey]) -> Self {
            let path = std::env::temp_dir().join(format!(
                "wanderers-app-{}-{name}.geojson",
                std::process::id()
            ));
            let mut wanderers = Wanderers::new(egui::Context::default(), path.clone());
            wanderers.journal = Ok(Journal {
                path: path.clone(),
                journeys: journeys.iter().map(|&journey| journey.clone()).collect(),
                ..Default::default()
            });
            Self { wanderers, path }
        }

        /// Names of the journeys, as read back from the file.
        fn saved(&self) -> Vec<String> {
            Journal::load(&self.path)
                .unwrap()
                .journeys
                .into_iter()
                .map(|journey| journey.name)
                .collect()
        }

        fn rename(&mut self, name: &str) {
            self.wanderers.postcard.as_mut().unwrap().journey.name = name.to_owned();
        }

        fn edited_name(&self) -> Option<&str> {
            Some(&self.wanderers.postcard.as_ref()?.journey.name)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// A journey called `name`, with one place at `position`.
    fn journey(name: &str, position: Position) -> Journey {
        let mut journey = Journey::new(name);
        journey.places.push(Place::new(position));
        journey
    }

    fn rynek() -> Journey {
        journey("Rynek", lon_lat(17.0321, 51.1101))
    }

    fn sniezka() -> Journey {
        journey("Śnieżka", lon_lat(15.7400, 50.7360))
    }

    #[test]
    fn opening_another_journey_saves_the_changes_to_the_open_one() {
        let (rynek, sniezka) = (rynek(), sniezka());
        let mut fixture = Fixture::new("switch", &[&rynek, &sniezka]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.open(sniezka.id);

        assert_eq!(fixture.saved(), ["Rynek Główny", "Śnieżka"]);
        assert_eq!(fixture.edited_name(), Some("Śnieżka"));
        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Journey(sniezka.id))
        );
    }

    #[test]
    fn opening_a_journey_without_changes_to_the_open_one_saves_nothing() {
        let (rynek, sniezka) = (rynek(), sniezka());
        let mut fixture = Fixture::new("unchanged", &[&rynek, &sniezka]);

        fixture.wanderers.open(rynek.id);
        fixture.wanderers.open(sniezka.id);

        assert!(!fixture.path.exists());
    }

    #[test]
    fn opening_the_open_journey_again_keeps_its_changes() {
        let rynek = rynek();
        let mut fixture = Fixture::new("again", &[&rynek]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.open(rynek.id);

        assert_eq!(fixture.edited_name(), Some("Rynek Główny"));
        assert!(!fixture.path.exists());
    }

    #[test]
    fn a_new_journey_without_a_name_or_photos_is_dropped_when_another_opens() {
        let rynek = rynek();
        let mut fixture = Fixture::new("new", &[&rynek]);
        fixture.wanderers.postcard = Some(Postcard::new(lon_lat(17.0, 51.0)));

        fixture.wanderers.open(rynek.id);

        assert!(!fixture.path.exists());
        assert_eq!(fixture.edited_name(), Some("Rynek"));
    }

    #[test]
    fn a_new_journey_is_kept_once_it_has_a_name_and_is_no_longer_new() {
        let mut fixture = Fixture::new("kept", &[]);
        fixture.wanderers.postcard = Some(Postcard::new(lon_lat(17.0, 51.0)));

        assert!(!fixture.wanderers.keep());
        fixture.rename("Somewhere");
        assert!(fixture.wanderers.keep());

        assert_eq!(fixture.saved(), ["Somewhere"]);
        let postcard = fixture.wanderers.postcard.as_ref().unwrap();
        assert!(matches!(postcard.kind, Kind::InJournal));
        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Journey(postcard.journey.id))
        );
    }

    #[test]
    fn closing_keeps_the_changes_and_the_journey_selected() {
        let rynek = rynek();
        let mut fixture = Fixture::new("close", &[&rynek]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.edited(Outcome::Close);

        assert_eq!(fixture.saved(), ["Rynek Główny"]);
        assert!(fixture.wanderers.postcard.is_none());
        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Journey(rynek.id))
        );
    }

    #[test]
    fn removing_takes_the_journey_out_and_selects_nothing() {
        let (rynek, sniezka) = (rynek(), sniezka());
        let mut fixture = Fixture::new("remove", &[&rynek, &sniezka]);

        fixture.wanderers.open(rynek.id);
        fixture.wanderers.edited(Outcome::Remove);

        assert_eq!(fixture.saved(), ["Śnieżka"]);
        assert_eq!(fixture.wanderers.selected, None);
    }

    #[test]
    fn starting_to_add_closes_the_open_journey_and_keeps_its_changes() {
        let rynek = rynek();
        let mut fixture = Fixture::new("start-adding", &[&rynek]);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.start_pinning(Pin::Journey);

        assert_eq!(fixture.wanderers.pin, Some(Pin::Journey));
        assert_eq!(fixture.saved(), ["Rynek Główny"]);
        assert!(fixture.wanderers.postcard.is_none());
        assert_eq!(fixture.wanderers.selected, None);
    }

    #[test]
    fn adding_opens_a_new_journey_with_a_place_where_the_pin_is() {
        let mut fixture = Fixture::new("add-at", &[]);
        let position = lon_lat(17.0, 51.0);

        fixture.wanderers.start_pinning(Pin::Journey);
        fixture.wanderers.pinned(position);

        assert_eq!(fixture.wanderers.pin, None);
        let postcard = fixture.wanderers.postcard.as_ref().unwrap();
        assert!(matches!(postcard.kind, Kind::New));
        let [place] = postcard.journey.places.as_slice() else {
            panic!("one place expected");
        };
        assert_eq!(place.position, position);
        assert!(!fixture.path.exists());
    }

    #[test]
    fn opening_a_journey_takes_the_pin_away() {
        let rynek = rynek();
        let mut fixture = Fixture::new("stop-adding", &[&rynek]);

        fixture.wanderers.start_pinning(Pin::Journey);
        fixture.wanderers.open(rynek.id);

        assert_eq!(fixture.wanderers.pin, None);
        assert_eq!(fixture.edited_name(), Some("Rynek"));
    }

    #[test]
    fn home_is_set_where_the_pin_is_and_saved() {
        let mut fixture = Fixture::new("home", &[]);
        let home = lon_lat(17.03, 51.11);

        fixture.wanderers.start_pinning(Pin::Home);
        fixture.wanderers.pinned(home);

        assert_eq!(fixture.wanderers.pin, None);
        assert!(fixture.wanderers.postcard.is_none());
        assert_eq!(Journal::load(&fixture.path).unwrap().home, Some(home));
        assert_eq!(fixture.wanderers.home(), home);
    }

    fn guess() -> Guess {
        Guess {
            photos: vec!["2025/Tatry/1.jpg".to_owned(), "2025/Tatry/2.jpg".to_owned()],
            position: lon_lat(20.07, 49.20),
            first: "2025-07-12T10:00:00".parse().unwrap(),
            last: "2025-07-15T18:00:00".parse().unwrap(),
            name: Some("Tatry".to_owned()),
        }
    }

    #[test]
    fn adding_a_guess_saves_it_as_a_journey_with_a_place_and_selects_the_journey() {
        let rynek = rynek();
        let mut fixture = Fixture::new("add-guess", &[&rynek]);
        fixture.wanderers.guesses = vec![guess()];

        fixture.wanderers.add_guess(0);

        assert_eq!(fixture.saved(), ["Rynek", "Tatry"]);
        let saved = Journal::load(&fixture.path).unwrap();
        let journey = saved.journeys.last().unwrap();
        let [place] = journey.places.as_slice() else {
            panic!("one place expected");
        };
        assert_eq!(journey.name_of(place), "Tatry");
        assert_eq!(place.date, Some(jiff::civil::date(2025, 7, 12)));
        assert_eq!(place.photos, guess().photos);
        assert_eq!(place.position, guess().position);
        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Journey(journey.id))
        );
        assert!(fixture.wanderers.postcard.is_none());
        assert!(fixture.wanderers.guesses.is_empty());
    }

    #[test]
    fn a_guess_which_is_no_journey_is_saved_and_not_guessed_again() {
        let mut fixture = Fixture::new("not-a-guess", &[]);
        fixture.wanderers.guesses = vec![guess()];

        fixture.wanderers.not_a_journey(guess().span());

        let saved = Journal::load(&fixture.path).unwrap();
        assert_eq!(saved.not_journeys, vec![guess().span()]);
        assert!(saved.journeys.is_empty());
        assert!(fixture.wanderers.guesses.is_empty());
    }

    #[test]
    fn a_guess_which_was_no_journey_can_be_brought_back() {
        let mut fixture = Fixture::new("bring-back", &[]);
        fixture.wanderers.guesses = vec![guess()];
        fixture.wanderers.not_a_journey(guess().span());
        fixture.wanderers.guessed_from = Some(16);

        fixture.wanderers.bring_back(0);

        assert!(
            Journal::load(&fixture.path)
                .unwrap()
                .not_journeys
                .is_empty()
        );
        assert_eq!(fixture.wanderers.guessed_from, None);
    }

    #[test]
    fn an_open_guess_is_saved_only_once_it_is_changed() {
        let mut fixture = Fixture::new("open-guess", &[]);
        fixture.wanderers.guesses = vec![guess()];

        fixture.wanderers.open_guess(0);
        fixture.wanderers.edited(Outcome::StillOpen);
        assert!(!fixture.path.exists());
        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Guess(guess().span()))
        );

        fixture.rename("Morskie Oko");
        fixture.wanderers.edited(Outcome::StillOpen);
        assert_eq!(fixture.saved(), ["Morskie Oko"]);
        assert!(fixture.wanderers.opened_guess().is_none());
    }

    #[test]
    fn an_open_guess_added_as_it_is_is_saved_with_its_place() {
        let mut fixture = Fixture::new("add-open-guess", &[]);
        fixture.wanderers.guesses = vec![guess()];

        fixture.wanderers.open_guess(0);
        fixture.wanderers.postcard.as_mut().unwrap().add();
        fixture.wanderers.edited(Outcome::StillOpen);

        assert_eq!(fixture.saved(), ["Tatry"]);
        let saved = Journal::load(&fixture.path).unwrap();
        assert_eq!(saved.journeys[0].places.len(), 1);
        assert!(matches!(
            fixture.wanderers.postcard.as_ref().unwrap().kind,
            Kind::InJournal
        ));
    }

    #[test]
    fn an_open_guess_which_is_not_changed_is_dropped_when_it_closes() {
        let mut fixture = Fixture::new("close-guess", &[]);
        fixture.wanderers.guesses = vec![guess()];

        fixture.wanderers.open_guess(0);
        fixture.wanderers.edited(Outcome::Close);

        assert!(!fixture.path.exists());
        assert!(fixture.wanderers.postcard.is_none());
        assert_eq!(fixture.wanderers.guesses, [guess()]);
    }

    #[test]
    fn an_open_guess_which_is_no_journey_closes_and_is_saved_so() {
        let mut fixture = Fixture::new("open-not-a-guess", &[]);
        fixture.wanderers.guesses = vec![guess()];

        fixture.wanderers.open_guess(0);
        fixture.wanderers.edited(Outcome::NotAJourney);

        let saved = Journal::load(&fixture.path).unwrap();
        assert_eq!(saved.not_journeys, vec![guess().span()]);
        assert!(saved.journeys.is_empty());
        assert!(fixture.wanderers.postcard.is_none());
        assert!(fixture.wanderers.guesses.is_empty());
    }

    #[test]
    fn picking_a_journey_selects_it_and_closes_the_open_one() {
        let (rynek, sniezka) = (rynek(), sniezka());
        let mut fixture = Fixture::new("pick", &[&rynek, &sniezka]);
        fixture.wanderers.open(rynek.id);

        fixture.wanderers.picked(Marker::Journey(sniezka.id), None);

        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Journey(sniezka.id))
        );
        assert!(fixture.wanderers.postcard.is_none());
    }

    #[test]
    fn picking_the_selected_journey_again_opens_it() {
        let rynek = rynek();
        let mut fixture = Fixture::new("pick-again", &[&rynek]);

        fixture.wanderers.picked(Marker::Journey(rynek.id), None);
        fixture.wanderers.picked(Marker::Journey(rynek.id), None);

        assert_eq!(fixture.edited_name(), Some("Rynek"));
    }

    #[test]
    fn picking_a_photo_of_a_journey_opens_it() {
        let rynek = rynek();
        let mut fixture = Fixture::new("pick-photo", &[&rynek]);

        fixture.wanderers.picked(Marker::Journey(rynek.id), Some(0));

        assert_eq!(fixture.edited_name(), Some("Rynek"));
        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Journey(rynek.id))
        );
    }

    #[test]
    fn picking_a_guess_selects_it_and_picking_it_again_opens_it() {
        let mut fixture = Fixture::new("pick-guess", &[]);
        fixture.wanderers.guesses = vec![guess()];

        fixture.wanderers.picked(Marker::Guess(0), None);
        assert_eq!(fixture.wanderers.selected_guess(), Some(0));
        assert!(fixture.wanderers.postcard.is_none());

        fixture.wanderers.picked(Marker::Guess(0), None);
        assert_eq!(fixture.wanderers.opened_guess(), Some(guess().span()));
        assert_eq!(fixture.wanderers.selected_guess(), Some(0));
    }

    #[test]
    fn a_click_beside_the_markers_closes_the_open_journey_and_selects_nothing() {
        let rynek = rynek();
        let mut fixture = Fixture::new("click-beside", &[&rynek]);
        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");

        fixture.wanderers.clicked_on(None);

        assert_eq!(fixture.wanderers.selected, None);
        assert!(fixture.wanderers.postcard.is_none());
        assert_eq!(fixture.saved(), ["Rynek Główny"]);
    }

    /// Lanzarote, with a place in Teguise and one at Playa Blanca.
    fn lanzarote() -> Journey {
        let mut journey = journey("Lanzarote", lon_lat(-13.5636, 29.0606));
        journey.places.push(Place::new(lon_lat(-13.8295, 28.8628)));
        journey
    }

    #[test]
    fn a_click_on_a_place_opens_its_journey_at_it() {
        let (rynek, lanzarote) = (rynek(), lanzarote());
        let playa_blanca = lanzarote.places[1].id;
        let mut fixture = Fixture::new("click-place", &[&rynek, &lanzarote]);

        fixture
            .wanderers
            .clicked_on(Some(Marker::Place(playa_blanca)));

        let postcard = fixture.wanderers.postcard.as_ref().unwrap();
        assert_eq!(postcard.journey.id, lanzarote.id);
        assert_eq!(postcard.place().map(|place| place.id), Some(playa_blanca));
        assert_eq!(
            fixture.wanderers.selected,
            Some(Selected::Journey(lanzarote.id))
        );
    }

    #[test]
    fn a_place_is_added_to_the_open_journey_where_the_pin_is() {
        let rynek = rynek();
        let mut fixture = Fixture::new("add-place", &[&rynek]);
        let ostrow = lon_lat(17.0466, 51.1142);

        fixture.wanderers.open(rynek.id);
        fixture.wanderers.edited(Outcome::AddPlace);
        assert_eq!(fixture.wanderers.pin, Some(Pin::Place));
        assert!(fixture.wanderers.postcard.is_some());

        fixture.wanderers.pinned(ostrow);
        fixture.wanderers.edited(Outcome::StillOpen);

        assert_eq!(fixture.wanderers.pin, None);
        let postcard = fixture.wanderers.postcard.as_ref().unwrap();
        assert_eq!(postcard.place().map(|place| place.position), Some(ostrow));
        let saved = Journal::load(&fixture.path).unwrap();
        let positions: Vec<_> = saved.journeys[0]
            .places
            .iter()
            .map(|place| place.position)
            .collect();
        assert_eq!(positions, [rynek.places[0].position, ostrow]);
    }

    #[test]
    fn the_place_shown_moves_where_the_pin_is() {
        let rynek = rynek();
        let mut fixture = Fixture::new("move-place", &[&rynek]);
        let wawel = lon_lat(19.9354, 50.0541);

        fixture.wanderers.open(rynek.id);
        fixture.wanderers.edited(Outcome::MovePlace);
        assert_eq!(fixture.wanderers.pin, Some(Pin::Move));
        assert_eq!(
            fixture.wanderers.map_memory.detached(),
            Some(rynek.places[0].position)
        );

        fixture.wanderers.pinned(wawel);
        fixture.wanderers.edited(Outcome::StillOpen);

        assert_eq!(fixture.wanderers.pin, None);
        let saved = Journal::load(&fixture.path).unwrap();
        let [place] = saved.journeys[0].places.as_slice() else {
            panic!("one place expected");
        };
        assert_eq!(place.position, wawel);
        assert_eq!(place.id, rynek.places[0].id);
    }

    #[test]
    fn a_click_beside_the_markers_while_the_pin_is_out_keeps_the_open_journey() {
        let rynek = rynek();
        let mut fixture = Fixture::new("click-pinning", &[&rynek]);
        fixture.wanderers.open(rynek.id);
        fixture.wanderers.edited(Outcome::AddPlace);

        fixture.wanderers.clicked_on(None);

        assert_eq!(fixture.wanderers.pin, Some(Pin::Place));
        assert_eq!(fixture.edited_name(), Some("Rynek"));
    }

    #[test]
    fn a_change_to_the_journal_has_the_journeys_guessed_again() {
        let rynek = rynek();
        let mut fixture = Fixture::new("guess-again", &[&rynek]);
        fixture.wanderers.guessed_from = Some(16);

        fixture.wanderers.open(rynek.id);
        fixture.rename("Rynek Główny");
        fixture.wanderers.edited(Outcome::StillOpen);

        assert_eq!(fixture.wanderers.guessed_from, None);
    }
}
