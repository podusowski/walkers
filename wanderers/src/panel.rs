//! The journal's places, listed by when they were visited.

use egui::{
    Align, Button, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Sense,
    Separator, Shape, Ui, vec2,
};
use jiff::civil::Date;
use uuid::Uuid;

use crate::journal::{Journal, Place};
use crate::scan::Counts;
use crate::thumbnails::{Thumbnails, tile};

/// Side of a photo in the list, in points.
const PHOTO: f32 = 48.;

/// How many photos of a place the list shows.
const PHOTOS_SHOWN: usize = 5;

/// Places visited in the same month.
#[derive(Debug, PartialEq)]
struct Month<'a> {
    /// Such as "July 2025".
    pub title: String,
    pub places: Vec<&'a Place>,
}

/// The newest visits first. Places of the same day stay in the journal's order. Those without a
/// date come last.
fn by_month(places: &[Place]) -> Vec<Month<'_>> {
    let mut sorted: Vec<&Place> = places.iter().collect();
    sorted.sort_by_key(|place| std::cmp::Reverse(place.date));

    let mut months: Vec<Month> = Vec::new();
    for place in sorted {
        let title = place.date.map_or("No date".to_owned(), |date| {
            date.strftime("%B %Y").to_string()
        });
        match months.last_mut() {
            Some(month) if month.title == title => month.places.push(place),
            _ => months.push(Month {
                title,
                places: vec![place],
            }),
        }
    }
    months
}

/// What happened to the list this frame.
#[derive(Default)]
pub struct Picked {
    pub clicked: Option<Uuid>,
    pub hovered: Option<Uuid>,

    /// A new place is to be added.
    pub add: bool,
}

/// The journal's places, by month, a button to add one unless `adding` already, and how far
/// reading the photos got. The `selected` place stands out, and is scrolled to if
/// `scroll_to_selected`.
pub fn show(
    ui: &mut Ui,
    journal: &Journal,
    selected: Option<Uuid>,
    scroll_to_selected: bool,
    adding: bool,
    scanned: Option<Counts>,
    thumbnails: &Thumbnails,
) -> Picked {
    let mut picked = Picked::default();

    ui.add_space(8.);
    ui.horizontal(|ui| {
        ui.heading("Journal");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            picked.add = ui.add_enabled(!adding, Button::new("+ Add")).clicked();
        });
    });
    ui.weak(match journal.places.len() {
        1 => "1 place".to_owned(),
        count => format!("{count} places"),
    });
    if let Some(scanned) = scanned {
        scan(ui, scanned);
    }
    ui.add_space(4.);

    ScrollArea::vertical().show(ui, |ui| {
        for month in by_month(&journal.places) {
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.strong(month.title);
                ui.add(Separator::default().horizontal());
            });

            for place in month.places {
                let is_selected = selected == Some(place.id);
                let response = entry(ui, place, journal, thumbnails, is_selected);

                if response.clicked() {
                    picked.clicked = Some(place.id);
                }
                if response.hovered() {
                    picked.hovered = Some(place.id);
                }
                if is_selected && scroll_to_selected {
                    response.scroll_to_me(Some(Align::Center));
                }
            }
        }
    });

    picked
}

/// How many photos were read, and how many of them tell where they were taken.
fn scan(ui: &mut Ui, scanned: Counts) {
    let Counts {
        read,
        with_position,
        done,
    } = scanned;
    ui.horizontal(|ui| {
        if done {
            ui.weak(format!(
                "Read {read} photos, {with_position} with a position"
            ));
        } else {
            ui.spinner();
            ui.weak(format!(
                "Reading the photos: {read} so far, {with_position} with a position"
            ));
        }
    });
}

/// One place: the day of the visit, its name and some of its photos. Clicked anywhere, it is
/// clicked as a whole.
fn entry(
    ui: &mut Ui,
    place: &Place,
    journal: &Journal,
    thumbnails: &Thumbnails,
    selected: bool,
) -> egui::Response {
    // Painted once it is known whether the entry is hovered.
    let background = ui.painter().add(Shape::Noop);

    let inner = Frame::new().inner_margin(Margin::same(6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            day(ui, place.date);

            ui.vertical(|ui| {
                let name = if place.name.trim().is_empty() {
                    RichText::new("Unnamed place").italics()
                } else {
                    RichText::new(&place.name)
                };
                ui.label(name.size(15.).strong());

                if place.photos.is_empty() {
                    ui.weak("No photos");
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        for photo in place.photos.iter().take(PHOTOS_SHOWN) {
                            tile(ui, thumbnails, &journal.photo(photo), PHOTO);
                        }
                        if place.photos.len() > PHOTOS_SHOWN {
                            ui.weak(format!("+{}", place.photos.len() - PHOTOS_SHOWN));
                        }
                    });
                }
            });
        });
    });

    let rect = inner.response.rect;
    let response = ui.interact(rect, ui.scope_id().with(place.id), Sense::click());

    let visuals = ui.visuals();
    let fill = if selected {
        visuals.selection.bg_fill
    } else if response.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().set(
        background,
        Shape::rect_filled(rect, CornerRadius::same(4), fill),
    );

    response
}

/// The day of the month over the day of the week, or a dash with no date.
fn day(ui: &mut Ui, date: Option<Date>) {
    let column = Layout::top_down(Align::Center);
    ui.allocate_ui_with_layout(vec2(32., 0.), column, |ui| {
        ui.set_width(32.);
        match date {
            Some(date) => {
                ui.label(RichText::new(date.day().to_string()).size(20.).strong());
                ui.weak(date.strftime("%a").to_string());
            }
            None => {
                ui.weak("–");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use walkers::lon_lat;

    use super::*;

    fn visited(name: &str, date: Option<Date>) -> Place {
        let mut place = Place::new(lon_lat(17.0321, 51.1101), name);
        place.date = date;
        place
    }

    /// Names of the places in each month, under its title.
    fn names(months: Vec<Month<'_>>) -> Vec<(String, Vec<&str>)> {
        months
            .into_iter()
            .map(|month| {
                let names = month
                    .places
                    .iter()
                    .map(|place| place.name.as_str())
                    .collect();
                (month.title, names)
            })
            .collect()
    }

    #[test]
    fn places_are_grouped_by_month_newest_first() {
        let places = [
            visited("Rynek", Some(date(2024, 5, 3))),
            visited("Morskie Oko", Some(date(2025, 7, 13))),
            visited("Śnieżka", Some(date(2024, 5, 5))),
        ];

        assert_eq!(
            names(by_month(&places)),
            [
                ("July 2025".to_owned(), vec!["Morskie Oko"]),
                ("May 2024".to_owned(), vec!["Śnieżka", "Rynek"]),
            ]
        );
    }

    #[test]
    fn places_of_the_same_day_keep_the_journals_order() {
        let places = [
            visited("Rynek", Some(date(2024, 5, 3))),
            visited("Ostrów Tumski", Some(date(2024, 5, 3))),
        ];

        assert_eq!(
            names(by_month(&places)),
            [("May 2024".to_owned(), vec!["Rynek", "Ostrów Tumski"])]
        );
    }

    #[test]
    fn places_without_a_date_come_last() {
        let places = [
            visited("Somewhere", None),
            visited("Rynek", Some(date(2024, 5, 3))),
        ];

        assert_eq!(
            names(by_month(&places)),
            [
                ("May 2024".to_owned(), vec!["Rynek"]),
                ("No date".to_owned(), vec!["Somewhere"]),
            ]
        );
    }

    #[test]
    fn an_empty_journal_has_no_months() {
        assert!(by_month(&[]).is_empty());
    }
}
