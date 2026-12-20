//! Changing a place: its date, name and photos.

use egui::{
    Align, Align2, Button, Id, Key, Layout, Modal, Order, Pos2, Rect, RichText, ScrollArea, Sense,
    TextEdit, TextStyle, Ui, UiBuilder, Window, vec2,
};
use egui_extras::DatePickerButton;
use jiff::civil::Date;
use walkers::Position;

use crate::browser::{self, Browser};
use crate::journal::{Journal, Place};
use crate::thumbnails::{Thumbnails, large, tile};

/// Side of a photo in the row under the big one, in points.
const PHOTO: f32 = 64.;

/// Height of that row, with room for its scroll bar.
const ROW: f32 = PHOTO + 10.;

/// Largest the window starts, in points.
const MOST: egui::Vec2 = vec2(960., 720.);

/// Room left around the window, within the map, when it opens.
const MARGIN: f32 = 40.;

/// Smallest the window gets, in points.
const MIN: egui::Vec2 = vec2(320., 300.);

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// A place being edited: a new one, or one of the journal's.
pub struct Editing {
    /// A copy, which replaces the journal's once saved.
    pub place: Place,

    /// Not in the journal yet.
    pub new: bool,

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
            new: true,
            wants_focus: true,
            ..Self::of(&place)
        }
    }

    pub fn of(place: &Place) -> Self {
        Self {
            place: place.clone(),
            new: false,
            shown: 0,
            browser: None,
            wants_focus: false,
            typing: false,
            removing: false,
        }
    }

    /// The name is being typed, so the place is not worth saving yet.
    pub fn typing(&self) -> bool {
        self.typing
    }

    /// Enough is known of a new place for it to go in the journal.
    pub fn worth_adding(&self) -> bool {
        !self.place.name.trim().is_empty() || !self.place.photos.is_empty()
    }
}

pub enum Outcome {
    StillOpen,
    Close,
    Remove,
}

/// The window with the place: its date and name, and one of its photos big with the others in a
/// row under it. All of them change in place. It starts over most of the `map`. The window to
/// choose the photos in shows over it, while open.
pub fn show(
    ctx: &egui::Context,
    map: Rect,
    editing: &mut Editing,
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Outcome {
    let mut open = true;
    let title = if editing.new { "New place" } else { "Place" };
    let size = (map.size() - egui::Vec2::splat(2. * MARGIN)).min(MOST);

    let window = Window::new(title)
        .id(Id::unique("place"))
        .collapsible(false)
        .open(&mut open)
        .default_size(size)
        .min_size(MIN)
        // Over the windows on the map, such as the credits.
        .order(Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(map.center())
        .show(ctx, |ui| {
            let name = ui
                .horizontal(|ui| {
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

                    ui.add(
                        TextEdit::singleline(&mut editing.place.name)
                            .hint_text("Name")
                            .font(TextStyle::Heading)
                            .desired_width(f32::INFINITY),
                    )
                })
                .inner;

            if editing.wants_focus {
                editing.wants_focus = false;
                name.request_focus();
            }

            editing.typing = name.has_focus();

            // The arrows flip through the photos, unless they move the cursor in the name.
            if !name.has_focus() {
                let count = editing.place.photos.len();
                if ui.input(|input| input.key_pressed(Key::ArrowRight)) && editing.shown + 1 < count
                {
                    editing.shown += 1;
                }
                if ui.input(|input| input.key_pressed(Key::ArrowLeft)) {
                    editing.shown = editing.shown.saturating_sub(1);
                }
            }

            ui.add_space(4.);

            // The bottom row goes at the bottom, the row of photos over it, and the big photo takes
            // what they leave.
            let all = ui.available_rect_before_wrap();
            let spacing = ui.spacing().item_spacing.y;
            let (rest, buttons) =
                all.split_top_bottom_at_y(all.bottom() - ui.spacing().interact_size.y);
            let (rest, row) = rest.split_top_bottom_at_y(rest.bottom() - spacing - ROW);
            let photo = Rect::from_min_max(rest.min, rest.max - vec2(0., spacing));
            ui.allocate_rect(all, Sense::hover());

            big(ui, editing, journal, thumbnails, photo);

            ui.scope_builder(UiBuilder::new().max_rect(row), |ui| {
                photos(ui, editing, journal, thumbnails);
            });

            ui.scope_builder(UiBuilder::new().max_rect(buttons), |ui| {
                ui.horizontal(|ui| {
                    let choose = Button::new("Choose photos…");
                    if ui.add_enabled(editing.browser.is_none(), choose).clicked() {
                        editing.browser = Some(Browser::new(journal, editing.place.photos.clone()));
                    }

                    ui.weak(format!(
                        "{:.04} {:.04}",
                        editing.place.position.x(),
                        editing.place.position.y()
                    ));

                    if !editing.new {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Remove the place").clicked() {
                                editing.removing = true;
                            }
                        });
                    }
                });
            });
        });

    // Escape closes the photo browser first, while it is open.
    let escaped = editing.browser.is_none() && ctx.input(|input| input.key_pressed(Key::Escape));
    choose_photos(ctx, editing, journal, thumbnails);

    if editing.removing {
        let center = window.map_or(map.center(), |window| window.response.rect.center());
        return match ask_to_remove(ctx, &editing.place.name, center) {
            Some(true) => Outcome::Remove,
            Some(false) => {
                editing.removing = false;
                Outcome::StillOpen
            }
            None => Outcome::StillOpen,
        };
    }

    if !open || escaped {
        Outcome::Close
    } else {
        Outcome::StillOpen
    }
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

/// The photo shown big, filling `rect`, with buttons over its sides to show the one before or
/// after it.
fn big(ui: &mut Ui, editing: &mut Editing, journal: &Journal, thumbnails: &Thumbnails, rect: Rect) {
    ui.painter()
        .rect_filled(rect, 4., ui.visuals().extreme_bg_color);

    let count = editing.place.photos.len();
    if count == 0 {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No photos yet",
            TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        return;
    }

    editing.shown = editing.shown.min(count - 1);
    let photo = journal.photo(&editing.place.photos[editing.shown]);
    if let Some(error) = large(ui, thumbnails, &photo, rect.shrink(4.)) {
        ui.painter().text(
            rect.center() + vec2(0., 40.),
            Align2::CENTER_TOP,
            error,
            TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    }

    let side = vec2(36., 48.);
    if editing.shown > 0 {
        let at = Rect::from_center_size(rect.left_center() + vec2(28., 0.), side);
        if ui
            .put(at, Button::new(RichText::new("‹").heading()))
            .clicked()
        {
            editing.shown -= 1;
        }
    }
    if editing.shown + 1 < count {
        let at = Rect::from_center_size(rect.right_center() - vec2(28., 0.), side);
        if ui
            .put(at, Button::new(RichText::new("›").heading()))
            .clicked()
        {
            editing.shown += 1;
        }
    }
}

/// The place's photos in a row, which scrolls once it is wide. Clicking one shows it big.
fn photos(ui: &mut Ui, editing: &mut Editing, journal: &Journal, thumbnails: &Thumbnails) {
    let mut removed = None;

    ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            for (index, photo) in editing.place.photos.iter().enumerate() {
                let shown = index == editing.shown;
                let response = tile(ui, thumbnails, &journal.photo(photo), PHOTO, shown);
                if response.clicked() {
                    editing.shown = index;
                }
                response.context_menu(|ui| {
                    if ui.button("Remove from the place").clicked() {
                        removed = Some(index);
                    }
                });
            }
        });
    });

    if let Some(index) = removed {
        editing.place.photos.remove(index);
    }
}

/// The window to choose the place's photos in, while it is open.
fn choose_photos(
    ctx: &egui::Context,
    editing: &mut Editing,
    journal: &Journal,
    thumbnails: &Thumbnails,
) {
    let Some(browser) = &mut editing.browser else {
        return;
    };

    match browser.show(ctx, journal, thumbnails) {
        browser::Outcome::StillBrowsing => {}
        browser::Outcome::Done(chosen) => {
            editing.place.photos = chosen;
            editing.browser = None;
        }
        browser::Outcome::Cancel => editing.browser = None,
    }
}
