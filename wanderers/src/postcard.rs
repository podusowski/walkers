//! The window with a place, as a postcard, where its date, name and photos change.

use egui::containers::menu::MenuButton;
use egui::{
    Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Mesh, Modal,
    Order, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit, TextStyle,
    Ui, UiBuilder, Vec2, Window, pos2, vec2,
};
use egui_extras::DatePickerButton;
use jiff::civil::{Date, DateTime};
use walkers::Position;

use crate::browser::{self, Browser};
use crate::guesses::Guess;
use crate::journal::{Journal, Journey, Place};
use crate::thumbnails::{self, LARGE, ROUNDING, Thumbnails, cover};

/// Side of a photo in the row over the bottom right, in points.
const PHOTO: f32 = 44.;

/// Size of the name, in points.
const NAME: f32 = 32.;

/// How the date of the visit is written, such as "Sunday, 13 July 2025".
const DATE: &str = "%A, %-d %B %Y";

/// Largest the window starts, in points.
const MOST: egui::Vec2 = vec2(960., 720.);

/// Room left around the window, within the map, when it opens.
const MARGIN: f32 = 40.;

/// Smallest the window gets, in points.
const MIN: egui::Vec2 = vec2(480., 360.);

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// A place open in its window: a new one, one of the journal's, or one guessed from the photos.
pub struct Postcard {
    /// A copy, which replaces the journal's once saved.
    pub place: Place,

    pub kind: Kind,

    /// Index of the photo shown big.
    shown: usize,

    /// Open while choosing the photos.
    browser: Option<Browser>,

    /// The name is yet to take the keyboard.
    wants_focus: bool,

    /// The name has the keyboard, so it is still being typed.
    typing: bool,

    /// Asking whether to really remove the place.
    removing: bool,
}

impl Postcard {
    /// Visited today, unless told otherwise. Its name is typed first.
    pub fn new(position: Position) -> Self {
        let mut place = Place::new(position, "");
        place.date = Some(today());
        Self {
            kind: Kind::New,
            wants_focus: true,
            ..Self::of(&place)
        }
    }

    /// The guess, as a new place on a new journey. Both go in the journal once the place is
    /// changed, or added as it is.
    pub fn guessed(guess: &Guess) -> Self {
        let (journey, place) = guess.journey();
        Self {
            kind: Kind::Guessed(Box::new(Guessed {
                place: place.clone(),
                journey,
                span: guess.span(),
                adding: false,
            })),
            ..Self::of(&place)
        }
    }

    pub fn of(place: &Place) -> Self {
        Self {
            place: place.clone(),
            kind: Kind::InJournal,
            shown: 0,
            browser: None,
            wants_focus: false,
            typing: false,
            removing: false,
        }
    }

    /// Show the photo at `index` big.
    pub fn show_photo(&mut self, index: usize) {
        // Kept within the photos when it is drawn.
        self.shown = index;
    }

    /// The name is being typed, so the place is not worth saving yet.
    pub fn typing(&self) -> bool {
        self.typing
    }

    /// Enough is known of a place not in the journal yet for it to go in. A guessed one is worth it
    /// once it is changed, or added as it is.
    pub fn worth_adding(&self) -> bool {
        match &self.kind {
            Kind::InJournal => false,
            Kind::New => !self.place.name.trim().is_empty() || !self.place.photos.is_empty(),
            Kind::Guessed(guessed) => guessed.adding || self.place != guessed.place,
        }
    }

    /// A guessed place is to go in the journal as it is.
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

/// Where the open place stands with the journal.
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
    place: Place,

    /// Which the place is on, and which goes in the journal with it.
    pub journey: Journey,

    /// When its first and its last photo were taken.
    span: [DateTime; 2],

    /// It is to go in the journal as it is.
    adding: bool,
}

pub enum Outcome {
    StillOpen,
    Close,
    Remove,

    /// The guessed place was no journey.
    NotAJourney,
}

/// The window with the place, as a postcard: one of its photos fills it, with the rest over it. Its
/// name, date and photos change in place. It starts over most of the `map`.
pub fn show(
    ctx: &egui::Context,
    map: Rect,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Outcome {
    let mut outcome = Outcome::StillOpen;
    let size = (map.size() - egui::Vec2::splat(2. * MARGIN)).min(MOST);

    let window = Window::new("Place")
        .id(Id::unique("place"))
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

    if postcard.removing {
        return match ask_to_remove(ctx, &postcard.place.name, center) {
            Some(true) => Outcome::Remove,
            Some(false) => {
                postcard.removing = false;
                Outcome::StillOpen
            }
            None => Outcome::StillOpen,
        };
    }

    match outcome {
        Outcome::StillOpen if escaped => Outcome::Close,
        outcome => outcome,
    }
}

/// The photo shown filling the window. Over it: the name and date at the bottom left, the photos
/// at the bottom right, and buttons to close and for more at the top right. A guessed place also
/// has buttons to add it or say it was no journey at the top left.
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
        all.with_min_y(all.bottom() - 190.),
        Color32::TRANSPARENT,
        shadow,
    );

    let closed = round(ui, all.right_top() + vec2(-26., 26.), 16., "✕").clicked();
    more(ui, postcard, journal, all.right_top() + vec2(-66., 26.));
    let not_a_journey = from_photos(ui, postcard, all.left_top() + vec2(20., 10.));
    arrows(ui, postcard, all);
    about(ui, postcard, all);
    row(ui, postcard, journal, thumbnails, all);

    if not_a_journey {
        Outcome::NotAJourney
    } else if closed {
        Outcome::Close
    } else {
        Outcome::StillOpen
    }
}

/// For a guessed place: where it comes from, and buttons to add it as it is or to say it was no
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

/// The arrow keys flip through the photos.
fn flip(ui: &Ui, postcard: &mut Postcard) {
    let count = postcard.place.photos.len();
    if ui.input(|input| input.key_pressed(Key::ArrowRight)) && postcard.shown + 1 < count {
        postcard.shown += 1;
    }
    if ui.input(|input| input.key_pressed(Key::ArrowLeft)) {
        postcard.shown = postcard.shown.saturating_sub(1);
    }
}

/// The photo shown, filling `rect`, or a button to choose some when there are none.
fn photo(
    ui: &mut Ui,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
    rect: Rect,
) {
    let corner_radius = ui.visuals().window_corner_radius;
    let count = postcard.place.photos.len();
    if count == 0 {
        ui.painter()
            .rect_filled(rect, corner_radius, Color32::from_rgb(0x24, 0x2e, 0x40));
        let button = Rect::from_center_size(rect.center() - vec2(0., 30.), vec2(170., 40.));
        let choose = Button::new(RichText::new("＋ Add photos…").size(17.));
        if ui.put(button, choose).clicked() {
            choose_from(postcard, journal);
        }
        return;
    }

    postcard.shown = postcard.shown.min(count - 1);
    let path = journal.photo(&postcard.place.photos[postcard.shown]);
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

/// A menu of what else can be done with the place, behind a round button at `center`.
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
            if !postcard.place.photos.is_empty()
                && ui.button("Take this photo out of the place").clicked()
            {
                postcard.place.photos.remove(postcard.shown);
            }
            if matches!(postcard.kind, Kind::InJournal) {
                ui.separator();
                if ui.button("Remove the place…").clicked() {
                    postcard.removing = true;
                }
            }
        });
    });
}

/// Buttons over the sides of `rect` to show the photo before or after, while it is pointed at.
fn arrows(ui: &mut Ui, postcard: &mut Postcard, rect: Rect) {
    if !ui.rect_contains_pointer(rect) {
        return;
    }

    let count = postcard.place.photos.len();
    let middle = rect.left_center().y - 20.;
    if postcard.shown > 0 && round(ui, pos2(rect.left() + 32., middle), 20., "‹").clicked() {
        postcard.shown -= 1;
    }
    if postcard.shown + 1 < count && round(ui, pos2(rect.right() - 32., middle), 20., "›").clicked()
    {
        postcard.shown += 1;
    }
}

/// The name, and the date under it, over the bottom left of `rect`. The name takes the keyboard
/// when the place is new.
fn about(ui: &mut Ui, postcard: &mut Postcard, rect: Rect) {
    let left = Rect::from_min_max(
        pos2(rect.left() + 24., rect.bottom() - 100.),
        pos2(rect.center().x + 60., rect.bottom() - 16.),
    );
    let layout = Layout::bottom_up(Align::Min);
    ui.scope_builder(UiBuilder::new().max_rect(left).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.y = 6.;

        let date = date(ui, postcard);
        outline(ui, &date);

        let name = ui.add(
            TextEdit::singleline(&mut postcard.place.name)
                .hint_text(RichText::new("Name the place").size(NAME))
                .font(FontId::proportional(NAME))
                .text_color(Color32::WHITE)
                .frame(Frame::NONE)
                .desired_width(ui.available_width()),
        );
        if postcard.wants_focus {
            postcard.wants_focus = false;
            name.request_focus();
        }
        postcard.typing = name.has_focus();
        outline(ui, &name);
    });
}

/// The date of the visit, written out, which opens a calendar.
fn date(ui: &mut Ui, postcard: &mut Postcard) -> Response {
    ui.scope(|ui| {
        ui.visuals_mut().button_frame = false;
        ui.visuals_mut().override_text_color = Some(Color32::from_white_alpha(210));
        match &mut postcard.place.date {
            Some(date) => ui.add(DatePickerButton::new(date).format(DATE).show_icon(false)),
            None => {
                let add = ui.button("Add the date of the visit");
                if add.clicked() {
                    postcard.place.date = Some(today());
                }
                add
            }
        }
    })
    .inner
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

/// The photos in a row over the bottom right of `rect`, as many as fit around the one shown.
/// Clicking one shows it.
fn row(
    ui: &mut Ui,
    postcard: &mut Postcard,
    journal: &Journal,
    thumbnails: &Thumbnails,
    rect: Rect,
) {
    let count = postcard.place.photos.len();
    if count < 2 {
        return;
    }

    let step = PHOTO + 6.;
    // The left half is for the name.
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
            let path = journal.photo(&postcard.place.photos[index]);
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

    if let Some(index) = taken_out {
        postcard.place.photos.remove(index);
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

/// Opens the window to choose the place's photos in.
fn choose_from(postcard: &mut Postcard, journal: &Journal) {
    postcard.browser = Some(Browser::new(journal, postcard.place.photos.clone()));
}

/// Asks whether to remove the place called `name`, in the middle of its window at `center`, with
/// everything else out of reach. Returns the answer, once there is one. Escape or a click beside it
/// is a no.
fn ask_to_remove(ctx: &egui::Context, name: &str, center: Pos2) -> Option<bool> {
    let mut answer = None;

    let area = Modal::default_area(Id::unique("remove place"))
        .anchor(Align2::CENTER_CENTER, center - ctx.content_rect().center());
    let modal = Modal::new(Id::unique("remove place"))
        .area(area)
        .show(ctx, |ui| {
            ui.set_max_width(320.);
            let question = if name.trim().is_empty() {
                "Remove this place from the journal?".to_owned()
            } else {
                format!("Remove {name} from the journal?")
            };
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

/// The window to choose the place's photos in, while it is open, starting in the middle of the
/// place's window at `center`.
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
            postcard.place.photos = chosen;
            postcard.browser = None;
        }
        browser::Outcome::Cancel => postcard.browser = None,
    }
}
