//! The journal's places, listed by when they were visited.

use egui::{
    Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, ScrollArea,
    Sense, Separator, Shape, Ui, UiBuilder, vec2,
};
use jiff::civil::Date;
use uuid::Uuid;

use crate::journal::{Journal, Place};
use crate::overlay::Marker;
use crate::scan::Counts;
use crate::thumbnails::{Thumbnails, tile};
use crate::trips::Trip;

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
    pub clicked: Option<Marker>,

    /// The photo clicked, by its place among those of what was clicked.
    pub photo: Option<usize>,

    pub hovered: Option<Uuid>,

    /// A new place is to be added.
    pub add: bool,

    /// Home is to be set.
    pub set_home: bool,

    /// The trip the photos tell of, by its place among them, is to go into the journal.
    pub add_trip: Option<usize>,

    /// The trip the photos tell of, by its place among them, was no trip.
    pub not_a_trip: Option<usize>,
}

/// What reading the photos found so far.
pub struct FromPhotos<'a> {
    pub counts: Counts,

    /// Not in the journal yet.
    pub trips: &'a [Trip],

    /// The trip selected, by its place among them.
    pub selected: Option<usize>,
}

/// The journal's places, by month, a button to add one unless `pinning` already, and what reading
/// the photos found, `from_photos`. The `selected` place stands out, and is scrolled to if
/// `scroll_to_selected`.
pub fn show(
    ui: &mut Ui,
    journal: &Journal,
    selected: Option<Uuid>,
    scroll_to_selected: bool,
    pinning: bool,
    from_photos: Option<FromPhotos>,
    thumbnails: &Thumbnails,
) -> Picked {
    let mut picked = Picked::default();

    ui.add_space(8.);
    ui.horizontal(|ui| {
        ui.heading("Journal");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            picked.add = ui.add_enabled(!pinning, Button::new("+ Add")).clicked();
        });
    });
    ui.weak(match journal.places.len() {
        1 => "1 place".to_owned(),
        count => format!("{count} places"),
    });
    ui.add_space(4.);

    ScrollArea::vertical().show(ui, |ui| {
        for month in by_month(&journal.places) {
            ui.add_space(10.);
            heading(ui, &month.title);

            for place in month.places {
                let is_selected = selected == Some(place.id);
                let (response, photo) = place_card(ui, place, journal, thumbnails, is_selected);

                if response.clicked() || photo.is_some() {
                    picked.clicked = Some(Marker::Place(place.id));
                    picked.photo = photo;
                }
                if response.contains_pointer() {
                    picked.hovered = Some(place.id);
                }
                if is_selected && scroll_to_selected {
                    response.scroll_to_me(Some(Align::Center));
                }
            }
        }

        if let Some(from_photos) = from_photos {
            ui.add_space(10.);
            heading(ui, "From your photos");
            if journal.home.is_none() {
                ui.weak("Set your home, and trips away from it show up here.");
                let set_home = Button::new("Set home…");
                picked.set_home = ui.add_enabled(!pinning, set_home).clicked();
            } else {
                for (index, trip) in from_photos.trips.iter().enumerate() {
                    let is_selected = from_photos.selected == Some(index);
                    let scroll = is_selected && scroll_to_selected;
                    match trip_card(ui, trip, journal, thumbnails, is_selected, scroll) {
                        Some(Answer::Click(photo)) => {
                            picked.clicked = Some(Marker::Trip(index));
                            picked.photo = photo;
                        }
                        Some(Answer::Add) => picked.add_trip = Some(index),
                        Some(Answer::NotATrip) => picked.not_a_trip = Some(index),
                        None => {}
                    }
                }
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    guessing(ui, from_photos);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let change = Button::new("Change home").small().frame(false);
                        picked.set_home = ui.add_enabled(!pinning, change).clicked();
                    });
                });
            }
        }
    });

    picked
}

/// A heading over part of the list, with a line after it.
fn heading(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.strong(text);
        ui.add(Separator::default().horizontal());
    });
}

/// What is to become of a trip the photos tell of.
enum Answer {
    /// The trip, or one of its photos, by its place among them.
    Click(Option<usize>),
    Add,
    NotATrip,
}

/// A trip the photos tell of: the day it started, its name, its days and some of its photos. It is
/// dimmed, as it is not in the journal yet. Its buttons are not. It stands out while `selected`,
/// and is scrolled to if `scroll`.
fn trip_card(
    ui: &mut Ui,
    trip: &Trip,
    journal: &Journal,
    thumbnails: &Thumbnails,
    selected: bool,
    scroll: bool,
) -> Option<Answer> {
    let mut answer = None;
    let card = card(ui, trip.span(), selected, |ui| {
        ui.horizontal_top(|ui| {
            ui.scope(|ui| {
                ui.multiply_opacity(0.5);
                day(ui, Some(trip.first.date()));
            });

            ui.vertical(|ui| {
                let photo = ui
                    .scope(|ui| {
                        ui.multiply_opacity(0.5);
                        let name = trip.name.as_deref().unwrap_or("Away from home");
                        ui.label(RichText::new(name).size(15.).strong());
                        let count = match trip.photos.len() {
                            1 => "1 photo".to_owned(),
                            count => format!("{count} photos"),
                        };
                        ui.weak(format!(
                            "{} · {count}",
                            days(trip.first.date(), trip.last.date())
                        ));
                        photos(ui, &trip.photos, journal, thumbnails)
                    })
                    .inner;
                if photo.is_some() {
                    answer = Some(Answer::Click(photo));
                }

                ui.horizontal(|ui| {
                    if ui.button("Add to journal").clicked() {
                        answer = Some(Answer::Add);
                    }
                    if ui.button("Not a trip").clicked() {
                        answer = Some(Answer::NotATrip);
                    }
                });
            });
        });
    });

    if card.clicked() {
        answer = Some(Answer::Click(None));
    }
    if scroll {
        card.scroll_to_me(Some(Align::Center));
    }
    answer
}

/// The days from `first` to `last`, such as "12–13 July 2025".
fn days(first: Date, last: Date) -> String {
    let last_day = last.strftime("%-d %B %Y");
    if first == last {
        last_day.to_string()
    } else if (first.year(), first.month()) == (last.year(), last.month()) {
        format!("{}–{last_day}", first.day())
    } else if first.year() == last.year() {
        format!("{} – {last_day}", first.strftime("%-d %B"))
    } else {
        format!("{} – {last_day}", first.strftime("%-d %B %Y"))
    }
}

/// Some of the `photos` in a row, and how many more there are. Returns the one clicked, by its
/// place among them.
fn photos(
    ui: &mut Ui,
    photos: &[String],
    journal: &Journal,
    thumbnails: &Thumbnails,
) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        for (index, photo) in photos.iter().take(PHOTOS_SHOWN).enumerate() {
            if tile(ui, thumbnails, &journal.photo(photo), PHOTO).clicked() {
                clicked = Some(index);
            }
        }
        if photos.len() > PHOTOS_SHOWN {
            ui.weak(format!("+{}", photos.len() - PHOTOS_SHOWN));
        }
    });
    clicked
}

/// How many photos the trips were guessed from, or are being guessed from.
fn guessing(ui: &mut Ui, from_photos: FromPhotos) {
    let Counts { read, done } = from_photos.counts;
    if !done {
        ui.spinner();
        let more = if from_photos.trips.is_empty() {
            ""
        } else {
            "more "
        };
        ui.weak(format!("Guessing {more}trips: {read} photos read"));
    } else if from_photos.trips.is_empty() {
        ui.weak(format!("No trips in {read} photos"));
    } else {
        ui.weak(format!("Guessed from {read} photos"));
    }
}

/// One place: the day of the visit, its name and some of its photos. Returns the photo clicked, by
/// its place among them, if one was.
fn place_card(
    ui: &mut Ui,
    place: &Place,
    journal: &Journal,
    thumbnails: &Thumbnails,
    selected: bool,
) -> (Response, Option<usize>) {
    let mut photo = None;
    let response = card(ui, place.id, selected, |ui| {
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
                    photo = photos(ui, &place.photos, journal, thumbnails);
                }
            });
        });
    });
    (response, photo)
}

/// Part of the list, which takes the clicks that what it holds does not take. It stands out while
/// `selected`, or pointed at.
fn card(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    selected: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    // Painted once it is known whether the card is pointed at.
    let background = ui.painter().add(Shape::Noop);

    let builder = UiBuilder::new().id_salt(id_salt).sense(Sense::click());
    let response = ui
        .scope_builder(builder, |ui| {
            Frame::new().inner_margin(Margin::same(6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                add_contents(ui);
            });
        })
        .response;

    let visuals = ui.visuals();
    let fill = if selected {
        visuals.selection.bg_fill
    } else if response.contains_pointer() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().set(
        background,
        Shape::rect_filled(response.rect, CornerRadius::same(4), fill),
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

    #[test]
    fn days_are_written_with_as_little_repeated_as_can_be() {
        assert_eq!(days(date(2025, 7, 13), date(2025, 7, 13)), "13 July 2025");
        assert_eq!(
            days(date(2025, 7, 12), date(2025, 7, 15)),
            "12–15 July 2025"
        );
        assert_eq!(
            days(date(2025, 6, 30), date(2025, 7, 2)),
            "30 June – 2 July 2025"
        );
        assert_eq!(
            days(date(2024, 12, 30), date(2025, 1, 2)),
            "30 December 2024 – 2 January 2025"
        );
    }
}
