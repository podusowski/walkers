//! The window with a journey, as a postcard, where its name, days, places and photos change.

use egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout,
    Margin, Mesh, Order, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, TextEdit, TextStyle, TextWrapMode, Ui, UiBuilder, Vec2, Window, pos2, vec2,
};
use egui_extras::DatePickerButton;
use jiff::civil::{Date, DateTime};
use uuid::Uuid;
use walkers::Position;

use crate::ask::{Question, ask};
use crate::browser::{self, Browser};
use crate::guesses::Guess;
use crate::journal::{Journal, Journey, Place};
use crate::thumbnails::{self, LARGE, ROUNDING, Thumbnails, cover};

/// Side of a photo in the strip along the bottom, in points.
const PHOTO: f32 = 48.;

/// Room between the photos in the strip, in points.
const GAP: f32 = 6.;

/// How far the frame of the photo shown reaches past it, in points.
const FRAMED: f32 = 2.;

/// Narrowest the name of a place over its photos gets, in points.
const HEADER_WIDTH: f32 = 110.;

/// Widest the name of a place over its photos gets, in points.
const NAME_WIDTH: f32 = 220.;

/// Size of the journey's name, in points.
const NAME: f32 = 32.;

/// Size of a place's name, in points.
const PLACE_NAME: f32 = 15.;

/// How a day of the journey is written, such as "Sunday, 13 July 2025".
const DAY: &str = "%A, %-d %B %Y";

/// How the day a place was visited on is written, such as "Sun 13 Jul".
const PLACE_DAY: &str = "%a %-d %b";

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

    /// The place, by its index among the journey's.
    Place(usize),

    /// The photo, by the index of its place and its own index there.
    Photo(usize, usize),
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

    /// Put the place shown at `position`.
    pub fn move_place(&mut self, position: Position) {
        if let Some(place) = self.journey.places.get_mut(self.place) {
            place.position = position;
        }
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

    /// Take the photo at index `photo` out of the place at index `place`. The photo shown stays
    /// shown.
    fn take_out(&mut self, place: usize, photo: usize) {
        let Some(found) = self.journey.places.get_mut(place) else {
            return;
        };
        if photo >= found.photos.len() {
            return;
        }
        found.photos.remove(photo);
        if place == self.place && photo < self.shown {
            self.shown -= 1;
        }
    }

    /// Take the place at `index` out of the journey. The place shown stays shown, or else the one
    /// before it.
    fn remove_place(&mut self, index: usize) {
        if index >= self.journey.places.len() {
            return;
        }
        self.journey.places.remove(index);
        if index < self.place {
            self.place -= 1;
        } else if index == self.place {
            self.go((index.saturating_sub(1), 0));
        }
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

    /// The place shown is to be put elsewhere on the map.
    MovePlace,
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
    // As it was before this frame, since the name gives up the keyboard on Escape.
    let typing = postcard.typing;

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

    // Escape closes the photo browser first, while it is open. While a name is typed, it only
    // stops the typing, as the name gives up the keyboard on it.
    let escaped =
        postcard.browser.is_none() && !typing && ctx.input(|input| input.key_pressed(Key::Escape));
    choose_photos(ctx, postcard, journal, thumbnails, center);

    if let Some(removing) = postcard.removing {
        let answer = ask(ctx, &question(postcard, removing), center);
        if answer.is_some() {
            postcard.removing = None;
        }
        return match (answer, removing) {
            (Some(true), Removing::Journey) => Outcome::Remove,
            (Some(true), Removing::Place(index)) => {
                postcard.remove_place(index);
                Outcome::StillOpen
            }
            (Some(true), Removing::Photo(place, photo)) => {
                postcard.take_out(place, photo);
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
fn question(postcard: &Postcard, removing: Removing) -> Question {
    let journey = &postcard.journey;
    let named = |name: &str| !name.trim().is_empty();
    let question = match removing {
        Removing::Journey if named(&journey.name) => {
            format!("Remove {} from the journal?", journey.name)
        }
        Removing::Journey => "Remove this journey from the journal?".to_owned(),
        Removing::Place(index) => match journey.places.get(index) {
            Some(place) if named(&place.name) => {
                format!("Remove {} from the journey?", place.name)
            }
            _ => "Remove this place from the journey?".to_owned(),
        },
        Removing::Photo(place, photo) => {
            let place = journey.places.get(place);
            let path = place.and_then(|place| place.photos.get(photo));
            // Only the file's name, without the folders.
            let file = path.and_then(|path| path.rsplit('/').next());
            match (file, place.map(|place| journey.name_of(place))) {
                (Some(file), Some(name)) if named(name) => format!("Take {file} out of {name}?"),
                (Some(file), _) => format!("Take {file} out of this place?"),
                _ => "Take this photo out of the place?".to_owned(),
            }
        }
    };
    match removing {
        Removing::Photo(..) => Question {
            question,
            kept: "The photo stays where it is.",
            yes: "Take it out",
            no: "Keep it",
        },
        _ => Question {
            question,
            kept: "Its photos stay where they are.",
            yes: "Remove",
            no: "Keep it",
        },
    }
}

/// The photo shown filling the window. Over it: the journey's name and days at the bottom left,
/// over the strip of the photos of all its places along the bottom, and buttons to close and to
/// remove the journey at the top right. A guessed journey also has buttons to add it or say it
/// was no journey at the top left.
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
    let shadow = Color32::from_black_alpha(210);
    shade(
        ui,
        all.with_min_y(all.bottom() - 280.),
        Color32::TRANSPARENT,
        shadow,
    );

    // From the right, each button left of the one before.
    let mut right = all.right_top() + vec2(-26., 26.);
    let closed = round(ui, "close", right, 16., "✕").clicked();
    if matches!(postcard.kind, Kind::InJournal) {
        right.x -= 40.;
        let remove = round(ui, "remove", right, 16., "🗑").on_hover_text("Remove the journey");
        if remove.clicked() {
            postcard.removing = Some(Removing::Journey);
        }
    }
    right.x -= 40.;
    let moving = round(ui, "move", right, 16., "")
        .on_hover_text("Move this place on the map")
        .clicked();
    map_pin(ui, right);
    let not_a_journey = from_photos(ui, postcard, all.left_top() + vec2(20., 10.));
    arrows(ui, postcard, all);

    let focus = postcard.focus.take();
    // Across the whole window, so that the photos scroll out at its edges.
    let bottom = all.with_max_y(all.bottom() - 16. + FRAMED);
    let done = strip(
        ui,
        postcard,
        journal,
        thumbnails,
        bottom,
        focus == Some(Focus::Place),
    );
    let above = Rect::from_min_max(
        pos2(all.left() + 24., done.top - 140.),
        pos2(all.center().x + 60., done.top - 14.),
    );
    let naming = about(
        ui,
        &mut postcard.journey,
        above,
        focus == Some(Focus::Journey),
    );
    postcard.typing = naming || done.typing;

    if let Some(shown) = done.show {
        postcard.go(shown);
    }
    if let Some((place, photo)) = done.take_out {
        postcard.removing = Some(Removing::Photo(place, photo));
    }
    if let Some(place) = done.choose {
        postcard.go((place, 0));
        choose_from(postcard, journal);
    }
    if let Some(place) = done.remove {
        postcard.removing = Some(Removing::Place(place));
    }

    if not_a_journey {
        Outcome::NotAJourney
    } else if done.add_place {
        Outcome::AddPlace
    } else if moving {
        Outcome::MovePlace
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
    over(ui, UiBuilder::new().max_rect(rect).layout(layout), |ui| {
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

/// Lays out `add` where `builder` places it over the photo, taking no room in `ui`. What is over
/// the photo would otherwise make the window grow, if it reached past it.
fn over<R>(ui: &mut Ui, builder: UiBuilder, add: impl FnOnce(&mut Ui) -> R) -> R {
    add(&mut ui.new_child(builder))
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

/// A round button over the photo, which lets the photo show through. It takes no room in `ui`, so
/// it shows and goes away without moving anything.
fn round(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    center: Pos2,
    radius: f32,
    text: &str,
) -> Response {
    let rect = Rect::from_center_size(center, Vec2::splat(2. * radius));
    let response = ui
        .interact(rect, ui.scope_id().with(id_salt), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let alpha = if response.hovered() { 200 } else { 130 };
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

/// A small map pin with its head a little over `center`, like those on the map.
fn map_pin(ui: &Ui, center: Pos2) {
    let head = center - vec2(0., 3.);
    let painter = ui.painter();
    let point = vec![
        head + vec2(-4.4, 2.4),
        head + vec2(4.4, 2.4),
        head + vec2(0., 10.),
    ];
    painter.add(Shape::convex_polygon(point, Color32::WHITE, Stroke::NONE));
    painter.circle_filled(head, 5., Color32::WHITE);
    painter.circle_filled(head, 2., Color32::from_black_alpha(170));
}

/// Buttons over the sides of `rect` to show the photo before or after, while it is pointed at.
fn arrows(ui: &mut Ui, postcard: &mut Postcard, rect: Rect) {
    if !ui.rect_contains_pointer(rect) {
        return;
    }

    let middle = rect.left_center().y - 60.;
    if let Some(previous) = postcard.previous()
        && round(ui, "previous", pos2(rect.left() + 32., middle), 20., "‹").clicked()
    {
        postcard.go(previous);
    }
    if let Some(next) = postcard.next()
        && round(ui, "next", pos2(rect.right() - 32., middle), 20., "›").clicked()
    {
        postcard.go(next);
    }
}

/// Over the bottom left of `rect`, from the bottom up: the journey's days and its name, which
/// takes the keyboard if `focus`. Returns whether the name has the keyboard.
fn about(ui: &mut Ui, journey: &mut Journey, rect: Rect, focus: bool) -> bool {
    let layout = Layout::bottom_up(Align::Min);
    over(ui, UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        let days = days(ui, journey);
        outline(ui, &days);

        let name = ui.add(
            TextEdit::singleline(&mut journey.name)
                .hint_text(RichText::new("Name the journey").size(NAME))
                .font(FontId::proportional(NAME))
                .text_color(Color32::WHITE)
                .frame(Frame::NONE)
                .desired_width(ui.available_width()),
        );
        if focus {
            name.request_focus();
        }
        outline(ui, &name);
        name.has_focus()
    })
}

/// The journey's days, written out, which open calendars. A journey of one day has a button to
/// make it longer. While pointed at, a button after the days takes the last day away.
fn days(ui: &mut Ui, journey: &mut Journey) -> Response {
    let id = ui.scope_id().with("days");
    let pointed_at = pointed_at(ui, id);
    let response = ui
        .scope(|ui| {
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

                let one_day = match &mut journey.last {
                    Some(last) if *last != first => {
                        ui.label("–");
                        ui.add(
                            DatePickerButton::new(last)
                                .id_salt("last day")
                                .format(DAY)
                                .show_icon(false),
                        );
                        false
                    }
                    _ => {
                        let longer = ui
                            .small_button("＋ days")
                            .on_hover_text("It took more days");
                        if longer.clicked() {
                            journey.last = Some(first.tomorrow().unwrap_or(first));
                        }
                        true
                    }
                };

                // A journey ends no sooner than it starts.
                if journey.last.is_some_and(|last| last < first) {
                    journey.last = Some(first);
                }

                let tip = if one_day {
                    "Remove the day"
                } else {
                    "Make it one day"
                };
                if pointed_at && remove(ui).on_hover_text(tip).clicked() {
                    take_last_day(journey);
                }
            })
            .response
        })
        .inner;
    ui.data_mut(|data| data.insert_temp(id, response.rect));
    response
}

/// A journey of more days becomes one of its first day, and one of a day has no days.
fn take_last_day(journey: &mut Journey) {
    if journey.last.is_some_and(|last| Some(last) != journey.first) {
        journey.last = journey.first;
    } else {
        journey.first = None;
        journey.last = None;
    }
}

/// The pointer is over what was laid out with `id` in the frame before, as remembered in it.
fn pointed_at(ui: &Ui, id: Id) -> bool {
    ui.data(|data| data.get_temp::<Rect>(id))
        .is_some_and(|rect| ui.rect_contains_pointer(rect))
}

/// A small button which takes something away.
fn remove(ui: &mut Ui) -> Response {
    ui.add(
        Button::new(
            RichText::new("✕")
                .small()
                .color(Color32::from_white_alpha(170)),
        )
        .frame(false),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

/// What was done in the strip of photos, to be done to the journey once it is drawn.
#[derive(Default)]
struct Strip {
    /// The place and the photo to show.
    show: Option<(usize, usize)>,

    /// The place to choose photos for.
    choose: Option<usize>,

    /// The place and the photo to take out of it.
    take_out: Option<(usize, usize)>,

    /// The place to remove.
    remove: Option<usize>,

    add_place: bool,

    /// A place's name has the keyboard.
    typing: bool,

    /// Where the strip starts, as it is as tall as what is in it.
    top: f32,
}

/// The photos of all the places in one row along the bottom of `rect`, which scrolls to the photo
/// shown. With more than one place, each place's photos are under its name and day, and those of
/// the place shown stand out. Each place ends with a tile to add photos to it, and the row ends
/// with a tile to add a place. The name of the place shown takes the keyboard if `focus`.
fn strip(
    ui: &mut Ui,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
    rect: Rect,
    focus: bool,
) -> Strip {
    let mut done = Strip::default();
    let shown = (postcard.place, postcard.shown);
    let id = ui.scope_id().with("strip");
    let moved = ui.data_mut(|data| {
        let before = data.get_temp(id);
        data.insert_temp(id, shown);
        before != Some(shown)
    });
    let journey = postcard.journey.name.clone();
    let places = &mut postcard.journey.places;
    let headers = places.len() > 1;
    let mut dividers = Vec::new();

    // As tall as it was the last time, along the bottom of `rect`, as how tall it is shows only
    // once it is laid out.
    let tall = id.with("tall");
    let height = ui.data(|data| data.get_temp(tall)).unwrap_or(PHOTO);
    let rect = rect.with_min_y(rect.bottom() - height);
    done.top = rect.top();

    let laid_out = over(ui, UiBuilder::new().max_rect(rect), |ui| {
        ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
            // Lined up with the journey's name, and with room for the frame of the photo shown.
            let margin = Margin::symmetric(24, FRAMED as i8);
            Frame::NONE.inner_margin(margin).show(ui, |ui| {
                // Along the bottom, as the button to add a place is lower than a place.
                ui.with_layout(Layout::left_to_right(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    let count = places.len();
                    for (index, place) in places.iter_mut().enumerate() {
                        if index > 0 {
                            dividers.push(divider(ui));
                        }
                        let current = index == shown.0;
                        let group = ui.push_id(place.id, |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                if headers {
                                    // Set, as near the edge the room left would squeeze it.
                                    let width = group_width(ui, place, &journey);
                                    ui.set_width(width);
                                    let name = header(ui, place, &journey, current, width, focus);
                                    done.typing |= name.has_focus();
                                    if name.gained_focus() && !current {
                                        done.show = Some((index, 0));
                                    }
                                    ui.add_space(4.);
                                }
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = GAP;
                                    for (photo, path) in place.photos.iter().enumerate() {
                                        let path = journal.photo(path);
                                        let dim = match (current, headers) {
                                            (true, true) => 40,
                                            _ => 110,
                                        };
                                        let response = tile(
                                            ui,
                                            thumbnails,
                                            &path,
                                            shown == (index, photo),
                                            dim,
                                        );
                                        if response.clicked() {
                                            done.show = Some((index, photo));
                                        }
                                        if moved && shown == (index, photo) {
                                            response.scroll_to_me(Some(Align::Center));
                                        }
                                        if ui.rect_contains_pointer(response.rect) {
                                            let center = response.rect.right_top() + vec2(-9., 9.);
                                            let out =
                                                round(ui, ("take out", photo), center, 8., "✕");
                                            if out
                                                .on_hover_text("Take it out of the place")
                                                .clicked()
                                            {
                                                done.take_out = Some((index, photo));
                                            }
                                        }
                                    }
                                    let more = ghost(ui, "＋", PHOTO)
                                        .on_hover_text("Add photos to this place");
                                    if more.clicked() {
                                        done.choose = Some(index);
                                    }
                                });
                            })
                            .response
                        });

                        let group = group.inner.rect;
                        if headers && count > 1 && ui.rect_contains_pointer(group) {
                            let center = group.right_top() + vec2(-9., 9.);
                            let remove = round(ui, ("remove", index), center, 9., "✕");
                            if remove.on_hover_text("Remove this place").clicked() {
                                done.remove = Some(index);
                            }
                        }
                    }
                    dividers.push(divider(ui));
                    if ghost(ui, "＋ Place", 2. * PHOTO)
                        .on_hover_text("Put a pin on the map for another place")
                        .clicked()
                    {
                        done.add_place = true;
                    }
                });

                // As tall as the places, which is known only once they are laid out.
                let row = ui.min_rect();
                for x in dividers {
                    let line = Rect::from_x_y_ranges(x..=x + 1., row.y_range());
                    ui.painter()
                        .rect_filled(line, 0., Color32::from_white_alpha(70));
                }
            });
        });
        ui.min_rect().height()
    });
    if laid_out != height {
        ui.data_mut(|data| data.insert_temp(tall, laid_out));
        ui.ctx()
            .request_discard("the strip of photos changed its height");
    }
    done
}

/// How wide a place is in the strip: as wide as its photos and the tile after them, or as its name,
/// if that is wider, but no narrower than [`HEADER_WIDTH`] and no wider than [`NAME_WIDTH`].
fn group_width(ui: &Ui, place: &Place, journey: &str) -> f32 {
    let photos = (place.photos.len() + 1) as f32 * (PHOTO + GAP) - GAP;
    let name = if place.name.is_empty() {
        journey
    } else {
        &place.name
    };
    let font = FontId::proportional(PLACE_NAME);
    // A little more, for the cursor while it is typed.
    let name = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font, Color32::WHITE)
        .size()
        .x
        + 4.;
    photos.max(name.clamp(HEADER_WIDTH, NAME_WIDTH))
}

/// The name of `place` and the day it was visited on, over its photos, `width` wide.
/// Dimmed unless it is the place `shown`. Its name takes the keyboard if it is shown and `focus`.
/// Returns the name's response.
fn header(
    ui: &mut Ui,
    place: &mut Place,
    journey: &str,
    shown: bool,
    width: f32,
    focus: bool,
) -> Response {
    let alpha = if shown { 255 } else { 150 };
    let hint = if journey.trim().is_empty() {
        "Name the place"
    } else {
        journey
    };
    let name = ui.add(
        TextEdit::singleline(&mut place.name)
            .hint_text(RichText::new(hint).size(PLACE_NAME))
            .font(FontId::proportional(PLACE_NAME))
            .text_color(Color32::from_white_alpha(alpha))
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(width),
    );
    if shown && focus {
        name.request_focus();
    }
    outline(ui, &name);

    ui.scope(|ui| {
        // On one line, however little room there is.
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        ui.visuals_mut().button_frame = false;
        ui.visuals_mut().override_text_color = Some(Color32::from_white_alpha(alpha / 3 * 2));
        ui.spacing_mut().button_padding = Vec2::ZERO;
        let id = ui.scope_id().with("day");
        let pointed_at = pointed_at(ui, id);
        let row = ui.horizontal(|ui| {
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
            if place.date.is_some()
                && pointed_at
                && remove(ui).on_hover_text("Remove the day").clicked()
            {
                place.date = None;
            }
        });
        ui.data_mut(|data| data.insert_temp(id, row.response.rect));
    });
    name
}

/// Room for a thin line between the places in the strip. Returns where it goes across.
fn divider(ui: &mut Ui) -> f32 {
    let (rect, _) = ui.allocate_exact_size(vec2(1., 0.), Sense::hover());
    rect.left()
}

/// A tile as tall as a photo and `width` wide, with `text` in it, to add something.
fn ghost(ui: &mut Ui, text: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, PHOTO), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let alpha = if response.hovered() { 230 } else { 120 };
    let corner_radius = CornerRadius::same(ROUNDING);
    ui.painter()
        .rect_filled(rect, corner_radius, Color32::from_black_alpha(alpha / 2));
    ui.painter().rect_stroke(
        rect,
        corner_radius,
        Stroke::new(1., Color32::from_white_alpha(alpha)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(16.),
        Color32::from_white_alpha(alpha),
    );
    response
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

/// A photo in the strip, cut to a square. Framed if it is `shown`, or else dimmed by `dim` unless
/// it is pointed at.
fn tile(
    ui: &mut Ui,
    thumbnails: &Thumbnails,
    path: &std::path::Path,
    shown: bool,
    dim: u8,
) -> Response {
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
            Color32::from_black_alpha(dim),
        );
    }
    response
}

/// Opens the window to choose the photos of the place shown in.
fn choose_from(postcard: &mut Postcard, journal: &Journal) {
    postcard.browser = Some(Browser::new(journal, postcard.photos().to_vec()));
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
    fn the_photo_shown_stays_shown_when_one_before_it_is_taken_out() {
        let mut postcard = lanzarote();
        postcard.go((0, 1));

        postcard.take_out(0, 0);

        assert_eq!(postcard.photos(), ["b.jpg"]);
        assert_eq!(postcard.shown, 0);
    }

    #[test]
    fn the_place_shown_stays_shown_when_one_before_it_is_removed() {
        let mut postcard = lanzarote();
        postcard.go((2, 0));
        let shown = postcard.place().unwrap().id;

        postcard.remove_place(0);

        assert_eq!(postcard.place().unwrap().id, shown);
    }

    #[test]
    fn the_place_before_is_shown_when_the_one_shown_is_removed() {
        let mut postcard = lanzarote();
        let before = postcard.journey.places[1].id;
        postcard.go((2, 0));

        postcard.remove_place(2);

        assert_eq!(postcard.place().unwrap().id, before);
    }

    #[test]
    fn taking_a_photo_out_asks_about_it_by_its_file_and_its_place() {
        let mut postcard = lanzarote();
        postcard.journey.places[0].photos[1] = "2025/Lanzarote/DSC02872.jpg".to_owned();
        postcard.journey.places[0].name = "Teguise".to_owned();

        let asked = question(&postcard, Removing::Photo(0, 1));

        assert_eq!(asked.question, "Take DSC02872.jpg out of Teguise?");
        assert_eq!(asked.yes, "Take it out");
    }

    #[test]
    fn the_window_keeps_its_size_with_many_photos_in_more_than_one_place() {
        let ctx = egui::Context::default();
        let thumbnails = Thumbnails::new(ctx.clone());
        let journal = Journal::default();
        let mut journey = Journey::new("Gran Canaria");
        for place in 0..2 {
            let mut found = Place::new(lon_lat(-15.6, 27.9));
            found.date = Some(jiff::civil::date(2026, 12, 20));
            found.photos = (0..30).map(|n| format!("{place}/{n}.jpg")).collect();
            journey.places.push(found);
        }
        let mut postcard = Postcard::of(&journey);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400., 1000.));

        let mut heights = Vec::new();
        for _ in 0..10 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                show(ui.ctx(), screen, &mut postcard, &journal, &thumbnails);
            });
            // Nothing is drawn.
            output.textures_delta.clear();
            let window = ctx.memory(|memory| memory.area_rect(Id::unique("journey")));
            heights.push(window.unwrap().height());
        }

        assert!(
            heights.iter().all(|height| *height == heights[0]),
            "{heights:?}"
        );
    }

    #[test]
    fn taking_the_last_day_makes_a_journey_one_day_and_then_one_without_days() {
        let mut journey = Journey::new("Lanzarote");
        let (first, last) = (
            jiff::civil::date(2026, 11, 4),
            jiff::civil::date(2026, 11, 11),
        );
        journey.first = Some(first);
        journey.last = Some(last);

        take_last_day(&mut journey);
        assert_eq!((journey.first, journey.last), (Some(first), Some(first)));

        take_last_day(&mut journey);
        assert_eq!((journey.first, journey.last), (None, None));
    }

    #[test]
    fn a_new_journey_is_worth_adding_once_it_has_a_name() {
        let mut postcard = Postcard::new(lon_lat(17.0, 51.0));
        assert!(!postcard.worth_adding());

        postcard.journey.name = "Rynek".to_owned();
        assert!(postcard.worth_adding());
    }
}
