//! The window with a journey, as a postcard, where its name, days, places and photos change.

use egui::containers::menu::MenuButton;
use egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Mesh,
    Modal, Order, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit,
    TextStyle, Ui, UiBuilder, Vec2, Window, pos2, vec2,
};
use egui_extras::DatePickerButton;
use jiff::civil::{Date, DateTime};
use uuid::Uuid;
use walkers::Position;

use crate::browser::{self, Browser};
use crate::guesses::Guess;
use crate::journal::{Journal, Journey, Place};
use crate::thumbnails::{self, LARGE, ROUNDING, Thumbnails, cover};

/// Side of a photo in the row over the bottom right, in points.
const PHOTO: f32 = 44.;

/// Size of the journey's name, in points.
const NAME: f32 = 32.;

/// Size of a place's name, in points.
const PLACE_NAME: f32 = 18.;

/// How a day of the journey is written, such as "Sunday, 13 July 2025".
const DAY: &str = "%A, %-d %B %Y";

/// How the day a place was visited on is written, such as "Sunday, 13 July".
const PLACE_DAY: &str = "%A, %-d %B";

/// Room for each stop of the route, in points.
const STOP: f32 = 24.;

/// Largest the window starts, in points.
const MOST: egui::Vec2 = vec2(960., 720.);

/// Room left around the window, within the map, when it opens.
const MARGIN: f32 = 40.;

/// Smallest the window gets, in points.
const MIN: egui::Vec2 = vec2(480., 360.);

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// What is yet to take the keyboard.
#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Journey,
    Place,
}

/// What is asked about before it is removed.
#[derive(Clone, Copy, PartialEq)]
enum Removing {
    Journey,

    /// The place shown.
    Place,
}

/// A journey open in its window: a new one, one of the journal's, or one guessed from the photos.
pub struct Postcard {
    /// A copy, which replaces the journal's once saved.
    pub journey: Journey,

    pub kind: Kind,

    /// Index of the place shown, among the journey's.
    place: usize,

    /// Index of the place's photo shown big.
    shown: usize,

    /// Open while choosing the photos of the place shown.
    browser: Option<Browser>,

    focus: Option<Focus>,

    /// A name has the keyboard, so it is still being typed.
    typing: bool,

    removing: Option<Removing>,
}

impl Postcard {
    /// A journey of today, with one place at `position`. Its name is typed first.
    pub fn new(position: Position) -> Self {
        let mut journey = Journey::new("");
        journey.first = Some(today());
        journey.last = Some(today());
        let mut place = Place::new(position);
        place.date = Some(today());
        journey.places.push(place);
        Self {
            kind: Kind::New,
            focus: Some(Focus::Journey),
            ..Self::of(&journey)
        }
    }

    /// The guess, as a new journey. It goes in the journal once it is changed, or added as it is.
    pub fn guessed(guess: &Guess) -> Self {
        let journey = guess.journey();
        Self {
            kind: Kind::Guessed(Box::new(Guessed {
                journey: journey.clone(),
                span: guess.span(),
                adding: false,
            })),
            ..Self::of(&journey)
        }
    }

    pub fn of(journey: &Journey) -> Self {
        Self {
            journey: journey.clone(),
            kind: Kind::InJournal,
            place: 0,
            shown: 0,
            browser: None,
            focus: None,
            typing: false,
            removing: None,
        }
    }

    /// The place shown, unless the journey has none.
    pub fn place(&self) -> Option<&Place> {
        self.journey.places.get(self.place)
    }

    /// The photos of the place shown.
    fn photos(&self) -> &[String] {
        self.place().map_or(&[], |place| &place.photos)
    }

    /// Show the place with `id`, if it is one of the journey's.
    pub fn show_place(&mut self, id: Uuid) {
        if let Some(index) = self.journey.places.iter().position(|place| place.id == id) {
            self.place = index;
            self.shown = 0;
        }
    }

    /// Show the photo at `index` big, among those of all the places, in their order.
    pub fn show_photo(&mut self, mut index: usize) {
        for (place, found) in self.journey.places.iter().enumerate() {
            if index < found.photos.len() {
                self.place = place;
                self.shown = index;
                return;
            }
            index -= found.photos.len();
        }
    }

    /// Add a place at `position` to the journey, visited on the day of the place shown, and show
    /// it. Its name is typed first.
    pub fn add_place(&mut self, position: Position) {
        let mut place = Place::new(position);
        place.date = self
            .place()
            .and_then(|place| place.date)
            .or(self.journey.first)
            .or(Some(today()));
        self.journey.places.push(place);
        self.place = self.journey.places.len() - 1;
        self.shown = 0;
        self.focus = Some(Focus::Place);
    }

    /// The photo after the one shown, or else the first of the next place, as the place's index
    /// and the photo's.
    fn next(&self) -> Option<(usize, usize)> {
        if self.shown + 1 < self.photos().len() {
            return Some((self.place, self.shown + 1));
        }
        (self.place + 1 < self.journey.places.len()).then_some((self.place + 1, 0))
    }

    /// The photo before the one shown, or else the last of the place before.
    fn previous(&self) -> Option<(usize, usize)> {
        if self.shown > 0 {
            return Some((self.place, self.shown - 1));
        }
        let place = self.place.checked_sub(1)?;
        let last = self.journey.places[place].photos.len().saturating_sub(1);
        Some((place, last))
    }

    fn go(&mut self, (place, shown): (usize, usize)) {
        self.place = place;
        self.shown = shown;
    }

    /// A name is being typed, so the journey is not worth saving yet.
    pub fn typing(&self) -> bool {
        self.typing
    }

    /// Enough is known of a journey not in the journal yet for it to go in. A guessed one is worth
    /// it once it is changed, or added as it is.
    pub fn worth_adding(&self) -> bool {
        match &self.kind {
            Kind::InJournal => false,
            Kind::New => {
                !self.journey.name.trim().is_empty() || self.journey.photos().next().is_some()
            }
            Kind::Guessed(guessed) => guessed.adding || self.journey != guessed.journey,
        }
    }

    /// A guessed journey is to go in the journal as it is.
    pub fn add(&mut self) {
        if let Kind::Guessed(guessed) = &mut self.kind {
            guessed.adding = true;
        }
    }

    /// When the guess it comes from was, if it is not in the journal yet.
    pub fn guessed_span(&self) -> Option<[DateTime; 2]> {
        match &self.kind {
            Kind::Guessed(guessed) => Some(guessed.span),
            _ => None,
        }
    }
}

/// Where the open journey stands with the journal.
pub enum Kind {
    /// In the journal.
    InJournal,

    /// Not in the journal yet.
    New,

    /// Not in the journal yet, as it comes from a journey guessed from the photos.
    Guessed(Box<Guessed>),
}

/// A journey guessed from the photos, as it was guessed.
pub struct Guessed {
    journey: Journey,

    /// When its first and its last photo were taken.
    span: [DateTime; 2],

    /// It is to go in the journal as it is.
    adding: bool,
}

pub enum Outcome {
    StillOpen,
    Close,
    Remove,

    /// The guessed journey was no journey.
    NotAJourney,

    /// Another place is to be put on the map, for the journey.
    AddPlace,
}

/// The window with the journey, as a postcard: a photo of the place shown fills it, with the rest
/// over it. Its name, days, places and photos change in place. It starts over most of the `map`.
pub fn show(
    ctx: &egui::Context,
    map: Rect,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Outcome {
    let mut outcome = Outcome::StillOpen;
    let size = (map.size() - egui::Vec2::splat(2. * MARGIN)).min(MOST);

    let window = Window::new("Journey")
        .id(Id::unique("journey"))
        .title_bar(false)
        .collapsible(false)
        // The photo reaches the edges.
        .frame(Frame::window(&ctx.global_style()).inner_margin(0))
        .default_size(size)
        .min_size(MIN)
        // Over the windows on the map, such as the credits.
        .order(Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(map.center())
        .show(ctx, |ui| outcome = front(ui, postcard, journal, thumbnails));

    let center = window.map_or(map.center(), |window| window.response.rect.center());

    // Escape closes the photo browser first, while it is open.
    let escaped = postcard.browser.is_none() && ctx.input(|input| input.key_pressed(Key::Escape));
    choose_photos(ctx, postcard, journal, thumbnails, center);

    if let Some(removing) = postcard.removing {
        let answer = ask_to_remove(ctx, &question(postcard, removing), center);
        if answer.is_some() {
            postcard.removing = None;
        }
        return match (answer, removing) {
            (Some(true), Removing::Journey) => Outcome::Remove,
            (Some(true), Removing::Place) => {
                postcard.journey.places.remove(postcard.place);
                postcard.go((postcard.place.saturating_sub(1), 0));
                Outcome::StillOpen
            }
            _ => Outcome::StillOpen,
        };
    }

    match outcome {
        Outcome::StillOpen if escaped => Outcome::Close,
        outcome => outcome,
    }
}

/// What to ask before `removing`.
fn question(postcard: &Postcard, removing: Removing) -> String {
    let journey = &postcard.journey;
    match removing {
        Removing::Journey if journey.name.trim().is_empty() => {
            "Remove this journey from the journal?".to_owned()
        }
        Removing::Journey => format!("Remove {} from the journal?", journey.name),
        Removing::Place => match postcard.place() {
            Some(place) if !place.name.trim().is_empty() => {
                format!("Remove {} from the journey?", place.name)
            }
            _ => "Remove this place from the journey?".to_owned(),
        },
    }
}

/// The photo shown filling the window. Over it: the journey's name and days, and its places, at the
/// bottom left, the photos of the place shown at the bottom right, and buttons to close and for
/// more at the top right. A guessed journey also has buttons to add it or say it was no journey at
/// the top left.
fn front(
    ui: &mut Ui,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Outcome {
    let all = ui.available_rect_before_wrap();
    ui.allocate_rect(all, Sense::hover());

    if !postcard.typing {
        flip(ui, postcard);
    }
    photo(ui, postcard, journal, thumbnails, all);

    // So that what is over the photo reads on any photo.
    let shadow = Color32::from_black_alpha(120);
    shade(
        ui,
        all.with_max_y(all.top() + 70.),
        shadow,
        Color32::TRANSPARENT,
    );
    let shadow = Color32::from_black_alpha(200);
    shade(
        ui,
        all.with_min_y(all.bottom() - 260.),
        Color32::TRANSPARENT,
        shadow,
    );

    let closed = round(ui, all.right_top() + vec2(-26., 26.), 16., "✕").clicked();
    more(ui, postcard, journal, all.right_top() + vec2(-66., 26.));
    let not_a_journey = from_photos(ui, postcard, all.left_top() + vec2(20., 10.));
    arrows(ui, postcard, all);
    let add_place = about(ui, postcard, all);
    row(ui, postcard, journal, thumbnails, all);

    if not_a_journey {
        Outcome::NotAJourney
    } else if add_place {
        Outcome::AddPlace
    } else if closed {
        Outcome::Close
    } else {
        Outcome::StillOpen
    }
}

/// For a guessed journey: where it comes from, and buttons to add it as it is or to say it was no
/// journey, starting at `left_top`. Returns whether it was no journey.
fn from_photos(ui: &mut Ui, postcard: &mut Postcard, left_top: Pos2) -> bool {
    if !matches!(postcard.kind, Kind::Guessed(_)) {
        return false;
    }

    let mut not_a_journey = false;
    let rect = Rect::from_min_size(left_top, vec2(400., 32.));
    let layout = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        dark_buttons(ui);
        ui.label(RichText::new("From your photos").color(Color32::from_white_alpha(210)));
        ui.add_space(4.);
        if ui.button("Add to journal").clicked() {
            postcard.add();
        }
        not_a_journey = ui.button("Not a journey").clicked();
    });
    not_a_journey
}

/// Buttons in `ui` which let the photo under them show through.
fn dark_buttons(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    visuals.override_text_color = Some(Color32::WHITE);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_black_alpha(110);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_black_alpha(170);
}

/// The arrow keys flip through the photos, from one place to the next.
fn flip(ui: &Ui, postcard: &mut Postcard) {
    if ui.input(|input| input.key_pressed(Key::ArrowRight))
        && let Some(next) = postcard.next()
    {
        postcard.go(next);
    }
    if ui.input(|input| input.key_pressed(Key::ArrowLeft))
        && let Some(previous) = postcard.previous()
    {
        postcard.go(previous);
    }
}

/// The photo shown, filling `rect`, or a button to choose some when the place has none.
fn photo(
    ui: &mut Ui,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
    rect: Rect,
) {
    let corner_radius = ui.visuals().window_corner_radius;
    let count = postcard.photos().len();
    if count == 0 {
        ui.painter()
            .rect_filled(rect, corner_radius, Color32::from_rgb(0x24, 0x2e, 0x40));
        let button = Rect::from_center_size(rect.center() - vec2(0., 50.), vec2(170., 40.));
        let choose = Button::new(RichText::new("＋ Add photos…").size(17.));
        if ui.put(button, choose).clicked() {
            choose_from(postcard, journal);
        }
        return;
    }

    postcard.shown = postcard.shown.min(count - 1);
    let path = journal.photo(&postcard.photos()[postcard.shown]);
    if let Some(error) = cover(ui, thumbnails, &path, LARGE, rect, corner_radius) {
        ui.painter().text(
            rect.center() + vec2(0., 40.),
            Align2::CENTER_TOP,
            error,
            TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    }
}

/// `rect` filled with a gradient from `top` to `bottom`.
fn shade(ui: &Ui, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

/// A round button over the photo, which lets the photo show through.
fn round(ui: &mut Ui, center: Pos2, radius: f32, text: &str) -> Response {
    let rect = Rect::from_center_size(center, Vec2::splat(2. * radius));
    let response = ui.interact(rect, ui.scope_id().with(text), Sense::click());
    let alpha = if response.hovered() { 170 } else { 110 };
    ui.painter()
        .circle_filled(center, radius, Color32::from_black_alpha(alpha));
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(1.1 * radius),
        Color32::WHITE,
    );
    response
}

/// A menu of what else can be done with the journey and the place shown, behind a round button at
/// `center`.
fn more(ui: &mut Ui, postcard: &mut Postcard, journal: &Journal, center: Pos2) {
    let rect = Rect::from_center_size(center, Vec2::splat(32.));
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        dark_buttons(ui);
        let visuals = ui.visuals_mut();
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            widget.corner_radius = CornerRadius::same(16);
        }

        let button = Button::new(RichText::new("⋯").size(16.)).min_size(rect.size());
        MenuButton::from_button(button).ui(ui, |ui| {
            ui.visuals_mut().override_text_color = None;
            if ui.button("Choose photos…").clicked() {
                choose_from(postcard, journal);
            }
            if !postcard.photos().is_empty()
                && ui.button("Take this photo out of the place").clicked()
            {
                let shown = postcard.shown;
                if let Some(place) = postcard.journey.places.get_mut(postcard.place) {
                    place.photos.remove(shown);
                }
            }
            let more_places = postcard.journey.places.len() > 1;
            let in_journal = matches!(postcard.kind, Kind::InJournal);
            if more_places || in_journal {
                ui.separator();
            }
            if more_places && ui.button("Remove this place…").clicked() {
                postcard.removing = Some(Removing::Place);
            }
            if in_journal && ui.button("Remove the journey…").clicked() {
                postcard.removing = Some(Removing::Journey);
            }
        });
    });
}

/// Buttons over the sides of `rect` to show the photo before or after, while it is pointed at.
fn arrows(ui: &mut Ui, postcard: &mut Postcard, rect: Rect) {
    if !ui.rect_contains_pointer(rect) {
        return;
    }

    let middle = rect.left_center().y - 40.;
    if let Some(previous) = postcard.previous()
        && round(ui, pos2(rect.left() + 32., middle), 20., "‹").clicked()
    {
        postcard.go(previous);
    }
    if let Some(next) = postcard.next()
        && round(ui, pos2(rect.right() - 32., middle), 20., "›").clicked()
    {
        postcard.go(next);
    }
}

/// Over the bottom left of `rect`, from the bottom up: the journey's days, its name, and, if it
/// has more than one place, the name and day of the place shown, and the places as stops on a
/// route. Then a button to add a place. The name which is new takes the keyboard. Returns whether
/// to add a place.
fn about(ui: &mut Ui, postcard: &mut Postcard, rect: Rect) -> bool {
    let left = Rect::from_min_max(
        pos2(rect.left() + 24., rect.bottom() - 220.),
        pos2(rect.center().x + 60., rect.bottom() - 16.),
    );
    let mut add_place = false;
    let layout = Layout::bottom_up(Align::Min);
    ui.scope_builder(UiBuilder::new().max_rect(left).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        let focus = postcard.focus.take();

        let days = days(ui, &mut postcard.journey);
        outline(ui, &days);

        let name = ui.add(
            TextEdit::singleline(&mut postcard.journey.name)
                .hint_text(RichText::new("Name the journey").size(NAME))
                .font(FontId::proportional(NAME))
                .text_color(Color32::WHITE)
                .frame(Frame::NONE)
                .desired_width(ui.available_width()),
        );
        if focus == Some(Focus::Journey) {
            name.request_focus();
        }
        outline(ui, &name);
        let mut typing = name.has_focus();

        if postcard.journey.places.len() > 1 {
            let place = place(ui, postcard, focus == Some(Focus::Place));
            typing |= place.has_focus();

            ui.add_space(4.);
            let (stop, add) = route(ui, &postcard.journey, postcard.place);
            if let Some(stop) = stop {
                postcard.go((stop, 0));
            }
            add_place = add;
        } else {
            ui.add_space(4.);
            ui.scope(|ui| {
                dark_buttons(ui);
                add_place = ui.button("＋ Add a place").clicked();
            });
        }
        postcard.typing = typing;
    });
    add_place
}

/// The journey's days, written out, which open calendars. A journey of one day has a button to
/// make it longer.
fn days(ui: &mut Ui, journey: &mut Journey) -> Response {
    ui.scope(|ui| {
        ui.visuals_mut().button_frame = false;
        ui.visuals_mut().override_text_color = Some(Color32::from_white_alpha(210));
        ui.horizontal(|ui| {
            let Some(first) = &mut journey.first else {
                if ui.button("Add the days of the journey").clicked() {
                    journey.first = Some(today());
                    journey.last = journey.first;
                }
                return;
            };
            ui.add(
                DatePickerButton::new(first)
                    .id_salt("first day")
                    .format(DAY)
                    .show_icon(false),
            );
            let first = *first;

            match &mut journey.last {
                Some(last) if *last != first => {
                    ui.label("–");
                    ui.add(
                        DatePickerButton::new(last)
                            .id_salt("last day")
                            .format(DAY)
                            .show_icon(false),
                    );
                }
                _ => {
                    let longer = ui
                        .small_button("＋ days")
                        .on_hover_text("It took more days");
                    if longer.clicked() {
                        journey.last = Some(first.tomorrow().unwrap_or(first));
                    }
                }
            }

            // A journey ends no sooner than it starts.
            if journey.last.is_some_and(|last| last < first) {
                journey.last = Some(first);
            }
        })
        .response
    })
    .inner
}

/// The name of the place shown, which takes the keyboard if `focus`, and the day it was visited
/// on. Returns the name's response.
fn place(ui: &mut Ui, postcard: &mut Postcard, focus: bool) -> Response {
    let journey = postcard.journey.name.clone();
    let Some(place) = postcard.journey.places.get_mut(postcard.place) else {
        return ui.label("");
    };

    ui.horizontal(|ui| {
        let hint = if journey.trim().is_empty() {
            "Name the place"
        } else {
            &journey
        };
        let name = ui.add(
            TextEdit::singleline(&mut place.name)
                .hint_text(RichText::new(hint).size(PLACE_NAME))
                .font(FontId::proportional(PLACE_NAME))
                .text_color(Color32::WHITE)
                .frame(Frame::NONE)
                .desired_width(220.),
        );
        if focus {
            name.request_focus();
        }
        outline(ui, &name);

        ui.scope(|ui| {
            ui.visuals_mut().button_frame = false;
            ui.visuals_mut().override_text_color = Some(Color32::from_white_alpha(170));
            let day = match &mut place.date {
                Some(date) => ui.add(
                    DatePickerButton::new(date)
                        .id_salt("place day")
                        .format(PLACE_DAY)
                        .show_icon(false),
                ),
                None => {
                    let add = ui.button("Add the day");
                    if add.clicked() {
                        place.date = Some(today());
                    }
                    add
                }
            };
            outline(ui, &day);
        });
        name
    })
    .inner
}

/// The journey's places as stops on a line, the place `shown` standing out, and a button to add
/// one more. Pointing at a stop tells its name. Returns the stop clicked, by its index, and whether
/// to add a place.
fn route(ui: &mut Ui, journey: &Journey, shown: usize) -> (Option<usize>, bool) {
    let mut clicked = None;
    let mut add = false;
    ui.horizontal(|ui| {
        let size = vec2(STOP * journey.places.len() as f32, 20.);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let center =
            |index: usize| pos2(rect.left() + STOP * (index as f32 + 0.5), rect.center().y);

        let line = Stroke::new(2., Color32::from_white_alpha(120));
        ui.painter()
            .line_segment([center(0), center(journey.places.len() - 1)], line);

        for (index, place) in journey.places.iter().enumerate() {
            let stop = Rect::from_center_size(center(index), Vec2::splat(STOP));
            let response = ui
                .interact(stop, ui.scope_id().with(("stop", place.id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(journey.name_of(place));
            if response.clicked() {
                clicked = Some(index);
            }

            let painter = ui.painter();
            if index == shown {
                painter.circle(center(index), 7., Color32::WHITE, Stroke::NONE);
            } else {
                let alpha = if response.hovered() { 230 } else { 150 };
                let fill = Color32::from_black_alpha(160);
                let ring = Stroke::new(2., Color32::from_white_alpha(alpha));
                painter.circle(center(index), 5., fill, ring);
            }
        }

        ui.add_space(6.);
        dark_buttons(ui);
        add = ui.button("＋ Place").clicked();
    });
    (clicked, add)
}

/// A faint frame around what changes in place, while it is pointed at or typed in.
fn outline(ui: &Ui, response: &Response) {
    let alpha = if response.has_focus() {
        110
    } else if response.hovered() {
        60
    } else {
        return;
    };
    ui.painter().rect_stroke(
        response.rect.expand2(vec2(6., 2.)),
        4.,
        Stroke::new(1., Color32::from_white_alpha(alpha)),
        StrokeKind::Outside,
    );
}

/// The photos of the place shown, in a row over the bottom right of `rect`, as many as fit around
/// the one shown. Clicking one shows it.
fn row(
    ui: &mut Ui,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
    rect: Rect,
) {
    let count = postcard.photos().len();
    if count < 2 {
        return;
    }

    let step = PHOTO + 6.;
    // The left half is for the names.
    let fit = (((rect.width() / 2. - 70.) / step) as usize).clamp(1, count);
    let first = postcard.shown.saturating_sub(fit / 2).min(count - fit);
    let width = fit as f32 * step;
    let right = Rect::from_min_size(
        pos2(rect.right() - 20. - width, rect.bottom() - 20. - PHOTO),
        vec2(width, PHOTO),
    );

    let mut taken_out = None;
    let layout = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = step - PHOTO;
        for index in first..first + fit {
            let path = journal.photo(&postcard.photos()[index]);
            let response = tile(ui, thumbnails, &path, index == postcard.shown);
            if response.clicked() {
                postcard.shown = index;
            }
            response.context_menu(|ui| {
                if ui.button("Take out of the place").clicked() {
                    taken_out = Some(index);
                }
            });
        }
    });

    if let (Some(index), Some(place)) = (taken_out, postcard.journey.places.get_mut(postcard.place))
    {
        place.photos.remove(index);
    }
}

/// A photo in the row, cut to a square. Dimmed unless it is shown or pointed at.
fn tile(ui: &mut Ui, thumbnails: &Thumbnails, path: &std::path::Path, shown: bool) -> Response {
    let response = thumbnails::tile(ui, thumbnails, path, PHOTO);
    let rect = response.rect;

    if shown {
        ui.painter().rect_stroke(
            rect.expand(2.),
            8.,
            Stroke::new(2., ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    } else if !response.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(ROUNDING),
            Color32::from_black_alpha(100),
        );
    }
    response
}

/// Opens the window to choose the photos of the place shown in.
fn choose_from(postcard: &mut Postcard, journal: &Journal) {
    postcard.browser = Some(Browser::new(journal, postcard.photos().to_vec()));
}

/// Asks `question` in the middle of the journey's window at `center`, with everything else out of
/// reach. Returns the answer, once there is one. Escape or a click beside it is a no.
fn ask_to_remove(ctx: &egui::Context, question: &str, center: Pos2) -> Option<bool> {
    let mut answer = None;

    let area = Modal::default_area(Id::unique("remove"))
        .anchor(Align2::CENTER_CENTER, center - ctx.content_rect().center());
    let modal = Modal::new(Id::unique("remove")).area(area).show(ctx, |ui| {
        ui.set_max_width(320.);
        ui.heading(question);
        ui.label("Its photos stay where they are.");
        ui.add_space(8.);

        ui.horizontal(|ui| {
            if ui.button("Remove").clicked() {
                answer = Some(true);
            }
            if ui.button("Keep it").clicked() {
                answer = Some(false);
            }
        });
    });

    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    answer
}

/// The window to choose the photos of the place shown in, while it is open, starting in the middle
/// of the journey's window at `center`.
fn choose_photos(
    ctx: &egui::Context,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
    center: Pos2,
) {
    let Some(browser) = &mut postcard.browser else {
        return;
    };

    match browser.show(ctx, journal, thumbnails, center) {
        browser::Outcome::StillBrowsing => {}
        browser::Outcome::Done(chosen) => {
            if let Some(place) = postcard.journey.places.get_mut(postcard.place) {
                place.photos = chosen;
            }
            postcard.browser = None;
        }
        browser::Outcome::Cancel => postcard.browser = None,
    }
}

#[cfg(test)]
mod tests {
    use walkers::lon_lat;

    use super::*;

    /// A journey of three places, with two, no and one photo.
    fn lanzarote() -> Postcard {
        let mut journey = Journey::new("Lanzarote");
        for photos in [&["a.jpg", "b.jpg"][..], &[], &["c.jpg"]] {
            let mut place = Place::new(lon_lat(-13.7, 29.0));
            place.photos = photos.iter().map(|photo| photo.to_string()).collect();
            journey.places.push(place);
        }
        Postcard::of(&journey)
    }

    #[test]
    fn photos_flip_from_one_place_to_the_next() {
        let mut postcard = lanzarote();

        let mut seen = vec![(postcard.place, postcard.shown)];
        while let Some(next) = postcard.next() {
            postcard.go(next);
            seen.push(next);
        }

        assert_eq!(seen, [(0, 0), (0, 1), (1, 0), (2, 0)]);
    }

    #[test]
    fn photos_flip_back_to_the_last_of_the_place_before() {
        let mut postcard = lanzarote();
        postcard.go((2, 0));

        let mut seen = Vec::new();
        while let Some(previous) = postcard.previous() {
            postcard.go(previous);
            seen.push(previous);
        }

        assert_eq!(seen, [(1, 0), (0, 1), (0, 0)]);
    }

    #[test]
    fn a_photo_among_those_of_all_the_places_is_shown_in_its_place() {
        let mut postcard = lanzarote();

        postcard.show_photo(2);

        assert_eq!((postcard.place, postcard.shown), (2, 0));
    }

    #[test]
    fn an_added_place_is_shown_on_the_day_of_the_place_shown_before() {
        let mut postcard = lanzarote();
        let day = jiff::civil::date(2026, 11, 4);
        postcard.journey.places[1].date = Some(day);
        postcard.go((1, 0));

        postcard.add_place(lon_lat(-13.5, 29.1));

        assert_eq!(postcard.journey.places.len(), 4);
        assert_eq!(postcard.place, 3);
        assert_eq!(postcard.place().unwrap().date, Some(day));
        assert!(postcard.focus == Some(Focus::Place));
    }

    #[test]
    fn a_new_journey_is_worth_adding_once_it_has_a_name() {
        let mut postcard = Postcard::new(lon_lat(17.0, 51.0));
        assert!(!postcard.worth_adding());

        postcard.journey.name = "Rynek".to_owned();
        assert!(postcard.worth_adding());
    }
}
