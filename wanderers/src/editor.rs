//! Changing a place: its date, name and photos.

use egui::containers::menu::MenuButton;
use egui::{
    Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Mesh,
    Modal, Order, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit,
    TextStyle, Ui, UiBuilder, Vec2, Window, pos2, vec2,
};
use egui_extras::DatePickerButton;
use jiff::civil::{Date, DateTime};
use walkers::Position;

use crate::browser::{self, Browser};
use crate::journal::{Journal, Place};
use crate::thumbnails::{LARGE, SMALL, Thumbnails, cover};
use crate::trips::Trip;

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

/// A place being edited: a new one, one of the journal's, or a trip the photos tell of.
pub struct Editing {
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

impl Editing {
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

    /// The trip, as a new place. It goes in the journal once it is changed, or added as it is.
    pub fn suggested(trip: &Trip) -> Self {
        let place = trip.place();
        Self {
            kind: Kind::Suggested(Suggested {
                place: place.clone(),
                span: trip.span(),
            }),
            ..Self::of(&place)
        }
    }

    pub fn of(place: &Place) -> Self {
        Self {
            place: place.clone(),
            kind: Kind::Saved,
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

    /// Enough is known of a place not in the journal yet for it to go in. A suggested one is worth
    /// it once it is changed.
    pub fn worth_adding(&self) -> bool {
        match &self.kind {
            Kind::Saved => false,
            Kind::New => !self.place.name.trim().is_empty() || !self.place.photos.is_empty(),
            Kind::Suggested(suggested) => self.place != suggested.place,
        }
    }

    /// When the trip it was suggested from was, if it is still a suggestion.
    pub fn suggested_span(&self) -> Option<[DateTime; 2]> {
        match &self.kind {
            Kind::Suggested(suggested) => Some(suggested.span),
            _ => None,
        }
    }
}

/// Where the place being edited stands with the journal.
pub enum Kind {
    /// In the journal.
    Saved,

    /// Not in the journal yet.
    New,

    /// Not in the journal yet, as it is suggested from a trip the photos tell of.
    Suggested(Suggested),
}

/// A trip the photos tell of, as it was suggested.
pub struct Suggested {
    place: Place,

    /// When its first and its last photo were taken.
    span: [DateTime; 2],
}

pub enum Outcome {
    StillOpen,
    Close,
    Remove,

    /// The suggested place was no trip.
    NotATrip,
}

/// The window with the place, as a postcard: one of its photos fills it, with the rest over it. Its
/// name, date and photos change in place. It starts over most of the `map`.
pub fn show(
    ctx: &egui::Context,
    map: Rect,
    editing: &mut Editing,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Outcome {
    let mut closed = false;
    let mut not_a_trip = false;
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
        .show(ctx, |ui| {
            (closed, not_a_trip) = postcard(ui, editing, journal, thumbnails)
        });

    let center = window.map_or(map.center(), |window| window.response.rect.center());

    // Escape closes the photo browser first, while it is open.
    let escaped = editing.browser.is_none() && ctx.input(|input| input.key_pressed(Key::Escape));
    choose_photos(ctx, editing, journal, thumbnails, center);

    if editing.removing {
        return match ask_to_remove(ctx, &editing.place.name, center) {
            Some(true) => Outcome::Remove,
            Some(false) => {
                editing.removing = false;
                Outcome::StillOpen
            }
            None => Outcome::StillOpen,
        };
    }

    if not_a_trip {
        Outcome::NotATrip
    } else if closed || escaped {
        Outcome::Close
    } else {
        Outcome::StillOpen
    }
}

/// The photo shown filling the window. Over it: the name and date at the bottom left, the photos
/// at the bottom right, and buttons to close and for more at the top right. A suggested place also
/// has buttons to add it or say it was no trip at the top left. Returns whether to close, and
/// whether it was no trip.
fn postcard(
    ui: &mut Ui,
    editing: &mut Editing,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> (bool, bool) {
    let all = ui.available_rect_before_wrap();
    ui.allocate_rect(all, Sense::hover());

    if !editing.typing {
        flip(ui, editing);
    }
    photo(ui, editing, journal, thumbnails, all);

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
    more(ui, editing, journal, all.right_top() + vec2(-66., 26.));
    let not_a_trip = suggestion(ui, editing, all.left_top() + vec2(20., 10.));
    arrows(ui, editing, all);
    about(ui, editing, all);
    row(ui, editing, journal, thumbnails, all);
    (closed, not_a_trip)
}

/// For a suggested place: where it comes from, and buttons to add it as it is or to say it was no
/// trip, starting at `left_top`. Returns whether it was no trip.
fn suggestion(ui: &mut Ui, editing: &mut Editing, left_top: Pos2) -> bool {
    if !matches!(editing.kind, Kind::Suggested(_)) {
        return false;
    }

    let mut not_a_trip = false;
    let rect = Rect::from_min_size(left_top, vec2(400., 32.));
    let layout = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        dark_buttons(ui);
        ui.label(RichText::new("From your photos").color(Color32::from_white_alpha(210)));
        ui.add_space(4.);
        if ui.button("Add to journal").clicked() {
            // As a new place with photos, it is worth adding as it is.
            editing.kind = Kind::New;
        }
        not_a_trip = ui.button("Not a trip").clicked();
    });
    not_a_trip
}

/// Buttons in `ui` which let the photo under them show through.
fn dark_buttons(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    visuals.override_text_color = Some(Color32::WHITE);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_black_alpha(110);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_black_alpha(170);
}

/// The arrow keys flip through the photos.
fn flip(ui: &Ui, editing: &mut Editing) {
    let count = editing.place.photos.len();
    if ui.input(|input| input.key_pressed(Key::ArrowRight)) && editing.shown + 1 < count {
        editing.shown += 1;
    }
    if ui.input(|input| input.key_pressed(Key::ArrowLeft)) {
        editing.shown = editing.shown.saturating_sub(1);
    }
}

/// The photo shown, filling `rect`, or a button to choose some when there are none.
fn photo(
    ui: &mut Ui,
    editing: &mut Editing,
    journal: &Journal,
    thumbnails: &Thumbnails,
    rect: Rect,
) {
    let corner_radius = ui.visuals().window_corner_radius;
    let count = editing.place.photos.len();
    if count == 0 {
        ui.painter()
            .rect_filled(rect, corner_radius, Color32::from_rgb(0x24, 0x2e, 0x40));
        let button = Rect::from_center_size(rect.center() - vec2(0., 30.), vec2(170., 40.));
        let choose = Button::new(RichText::new("＋ Add photos…").size(17.));
        if ui.put(button, choose).clicked() {
            choose_from(editing, journal);
        }
        return;
    }

    editing.shown = editing.shown.min(count - 1);
    let path = journal.photo(&editing.place.photos[editing.shown]);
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
fn more(ui: &mut Ui, editing: &mut Editing, journal: &Journal, center: Pos2) {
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
                choose_from(editing, journal);
            }
            if !editing.place.photos.is_empty()
                && ui.button("Take this photo out of the place").clicked()
            {
                editing.place.photos.remove(editing.shown);
            }
            if matches!(editing.kind, Kind::Saved) {
                ui.separator();
                if ui.button("Remove the place…").clicked() {
                    editing.removing = true;
                }
            }
        });
    });
}

/// Buttons over the sides of `rect` to show the photo before or after, while it is pointed at.
fn arrows(ui: &mut Ui, editing: &mut Editing, rect: Rect) {
    if !ui.rect_contains_pointer(rect) {
        return;
    }

    let count = editing.place.photos.len();
    let middle = rect.left_center().y - 20.;
    if editing.shown > 0 && round(ui, pos2(rect.left() + 32., middle), 20., "‹").clicked() {
        editing.shown -= 1;
    }
    if editing.shown + 1 < count && round(ui, pos2(rect.right() - 32., middle), 20., "›").clicked()
    {
        editing.shown += 1;
    }
}

/// The name, and the date under it, over the bottom left of `rect`. The name takes the keyboard
/// when the place is new.
fn about(ui: &mut Ui, editing: &mut Editing, rect: Rect) {
    let left = Rect::from_min_max(
        pos2(rect.left() + 24., rect.bottom() - 100.),
        pos2(rect.center().x + 60., rect.bottom() - 16.),
    );
    let layout = Layout::bottom_up(Align::Min);
    ui.scope_builder(UiBuilder::new().max_rect(left).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.y = 6.;

        let date = date(ui, editing);
        outline(ui, &date);

        let name = ui.add(
            TextEdit::singleline(&mut editing.place.name)
                .hint_text(RichText::new("Name the place").size(NAME))
                .font(FontId::proportional(NAME))
                .text_color(Color32::WHITE)
                .frame(Frame::NONE)
                .desired_width(ui.available_width()),
        );
        if editing.wants_focus {
            editing.wants_focus = false;
            name.request_focus();
        }
        editing.typing = name.has_focus();
        outline(ui, &name);
    });
}

/// The date of the visit, written out, which opens a calendar.
fn date(ui: &mut Ui, editing: &mut Editing) -> Response {
    ui.scope(|ui| {
        ui.visuals_mut().button_frame = false;
        ui.visuals_mut().override_text_color = Some(Color32::from_white_alpha(210));
        match &mut editing.place.date {
            Some(date) => ui.add(DatePickerButton::new(date).format(DATE).show_icon(false)),
            None => {
                let add = ui.button("Add the date of the visit");
                if add.clicked() {
                    editing.place.date = Some(today());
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
fn row(ui: &mut Ui, editing: &mut Editing, journal: &Journal, thumbnails: &Thumbnails, rect: Rect) {
    let count = editing.place.photos.len();
    if count < 2 {
        return;
    }

    let step = PHOTO + 6.;
    // The left half is for the name.
    let fit = (((rect.width() / 2. - 70.) / step) as usize).clamp(1, count);
    let first = editing.shown.saturating_sub(fit / 2).min(count - fit);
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
            let path = journal.photo(&editing.place.photos[index]);
            let response = tile(ui, thumbnails, &path, index == editing.shown);
            if response.clicked() {
                editing.shown = index;
            }
            response.context_menu(|ui| {
                if ui.button("Take out of the place").clicked() {
                    taken_out = Some(index);
                }
            });
        }
    });

    if let Some(index) = taken_out {
        editing.place.photos.remove(index);
    }
}

/// A photo in the row, cut to a square. Dimmed unless it is shown or pointed at.
fn tile(ui: &mut Ui, thumbnails: &Thumbnails, path: &std::path::Path, shown: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(PHOTO), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let corner_radius = CornerRadius::same(6);
    cover(ui, thumbnails, path, SMALL, rect, corner_radius);

    if shown {
        ui.painter().rect_stroke(
            rect.expand(2.),
            8.,
            Stroke::new(2., ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    } else if !response.hovered() {
        ui.painter()
            .rect_filled(rect, corner_radius, Color32::from_black_alpha(100));
    }
    response
}

/// Opens the window to choose the place's photos in.
fn choose_from(editing: &mut Editing, journal: &Journal) {
    editing.browser = Some(Browser::new(journal, editing.place.photos.clone()));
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
    editing: &mut Editing,
    journal: &Journal,
    thumbnails: &Thumbnails,
    center: Pos2,
) {
    let Some(browser) = &mut editing.browser else {
        return;
    };

    match browser.show(ctx, journal, thumbnails, center) {
        browser::Outcome::StillBrowsing => {}
        browser::Outcome::Done(chosen) => {
            editing.place.photos = chosen;
            editing.browser = None;
        }
        browser::Outcome::Cancel => editing.browser = None,
    }
}
