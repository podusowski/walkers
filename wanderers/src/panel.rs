//! The journal's journeys, listed by when they started.

use egui::{
    Align, Button, CollapsingHeader, Color32, CornerRadius, Frame, Layout, Margin, Response,
    RichText, ScrollArea, Sense, Separator, Shape, Ui, UiBuilder, vec2,
};
use jiff::civil::{Date, DateTime};
use uuid::Uuid;

use crate::guesses::Guess;
use crate::journal::{Journal, Journey};
use crate::overlay::Marker;
use crate::scan::Counts;
use crate::thumbnails::{Thumbnails, tile};

/// Side of a photo in the list, in points.
const PHOTO: f32 = 48.;

/// How many photos of a journey the list shows.
const PHOTOS_SHOWN: usize = 5;

/// Journeys which started in the same month.
#[derive(Debug, PartialEq)]
struct Month<'a> {
    /// Such as "July 2025".
    pub title: String,
    pub journeys: Vec<&'a Journey>,
}

/// The newest first. Journeys which started on the same day stay in the journal's order. Those
/// without a date come last.
fn by_month(journeys: &[Journey]) -> Vec<Month<'_>> {
    let mut sorted: Vec<&Journey> = journeys.iter().collect();
    sorted.sort_by_key(|journey| std::cmp::Reverse(journey.start()));

    let mut months: Vec<Month> = Vec::new();
    for journey in sorted {
        let title = journey.start().map_or("No date".to_owned(), |date| {
            date.strftime("%B %Y").to_string()
        });
        match months.last_mut() {
            Some(month) if month.title == title => month.journeys.push(journey),
            _ => months.push(Month {
                title,
                journeys: vec![journey],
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

    /// The journey under the pointer.
    pub hovered: Option<Uuid>,

    /// A new journey is to be added.
    pub add: bool,

    /// Home is to be set.
    pub set_home: bool,

    /// The guess, by its place among them, is to go into the journal.
    pub add_guess: Option<usize>,

    /// The guess, by its place among them, was no journey.
    pub not_a_journey: Option<usize>,

    /// The time which was no journey, by its place among the journal's, is to be guessed from
    /// again.
    pub bring_back: Option<usize>,
}

/// What reading the photos found so far.
pub struct FromPhotos<'a> {
    pub counts: Counts,

    /// Not in the journal yet.
    pub guesses: &'a [Guess],

    /// The guess selected, by its place among them.
    pub selected: Option<usize>,
}

/// The journal's journeys, by month, a button to add one unless `pinning` already, and what reading
/// the photos found, `from_photos`. The `selected` journey stands out, and is scrolled to if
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
    ui.weak(count(journal.journeys.len(), "journey", "journeys"));
    ui.add_space(4.);

    ScrollArea::vertical().show(ui, |ui| {
        for month in by_month(&journal.journeys) {
            ui.add_space(10.);
            heading(ui, &month.title);

            for journey in month.journeys {
                let is_selected = selected == Some(journey.id);
                let (response, photo) = journey_card(ui, journey, journal, thumbnails, is_selected);

                if response.clicked() || photo.is_some() {
                    picked.clicked = Some(Marker::Journey(journey.id));
                    picked.photo = photo;
                }
                if response.contains_pointer() {
                    picked.hovered = Some(journey.id);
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
                ui.weak("Set your home, and journeys away from it show up here.");
                let set_home = Button::new("Set home…");
                picked.set_home = ui.add_enabled(!pinning, set_home).clicked();
            } else {
                for (index, guess) in from_photos.guesses.iter().enumerate() {
                    let is_selected = from_photos.selected == Some(index);
                    let scroll = is_selected && scroll_to_selected;
                    match guess_card(ui, guess, journal, thumbnails, is_selected, scroll) {
                        Some(Answer::Click(photo)) => {
                            picked.clicked = Some(Marker::Guess(index));
                            picked.photo = photo;
                        }
                        Some(Answer::Add) => picked.add_guess = Some(index),
                        Some(Answer::NotAJourney) => picked.not_a_journey = Some(index),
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
                picked.bring_back = not_journeys(ui, &journal.not_journeys);
            }
        }
    });

    picked
}

/// `count` of something, in words, such as "1 place" or "3 places".
fn count(count: usize, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    }
}

/// A heading over part of the list, with a line after it.
fn heading(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.strong(text);
        ui.add(Separator::default().horizontal());
    });
}

/// What is to become of a guess.
enum Answer {
    /// The guess, or one of its photos, by its place among them.
    Click(Option<usize>),
    Add,
    NotAJourney,
}

/// A journey guessed from the photos: the day it started, its name, its days and some of its
/// photos. It is dimmed, as it is not in the journal yet. Its buttons are not. It stands out while
/// `selected`, and is scrolled to if `scroll`.
fn guess_card(
    ui: &mut Ui,
    guess: &Guess,
    journal: &Journal,
    thumbnails: &Thumbnails,
    selected: bool,
    scroll: bool,
) -> Option<Answer> {
    let mut answer = None;
    let card = card(ui, guess.span(), selected, |ui| {
        ui.horizontal_top(|ui| {
            ui.scope(|ui| {
                ui.multiply_opacity(0.5);
                day(ui, Some(guess.first.date()));
            });

            ui.vertical(|ui| {
                let photo = ui
                    .scope(|ui| {
                        ui.multiply_opacity(0.5);
                        let name = guess.name.as_deref().unwrap_or("Away from home");
                        ui.label(RichText::new(name).size(15.).strong());
                        ui.weak(format!(
                            "{} · {}",
                            days(guess.first.date(), guess.last.date()),
                            count(guess.photos.len(), "photo", "photos")
                        ));
                        photos(ui, &guess.photos, journal, thumbnails)
                    })
                    .inner;
                if photo.is_some() {
                    answer = Some(Answer::Click(photo));
                }

                ui.horizontal(|ui| {
                    if ui.button("Add to journal").clicked() {
                        answer = Some(Answer::Add);
                    }
                    if ui.button("Not a journey").clicked() {
                        answer = Some(Answer::NotAJourney);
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

/// The times which were no journey, newest first, folded away. Each has a button to guess from
/// its photos again. Returns the one to guess from again, by its place among them.
fn not_journeys(ui: &mut Ui, spans: &[[DateTime; 2]]) -> Option<usize> {
    if spans.is_empty() {
        return None;
    }

    let mut newest_first: Vec<(usize, &[DateTime; 2])> = spans.iter().enumerate().collect();
    newest_first.sort_by_key(|(_, [first, _])| std::cmp::Reverse(*first));

    let mut brought_back = None;
    ui.add_space(4.);
    CollapsingHeader::new(RichText::new(format!("Not journeys · {}", spans.len())).weak())
        .id_salt("not journeys")
        .show(ui, |ui| {
            for (index, [first, last]) in newest_first {
                ui.horizontal(|ui| {
                    ui.weak(days(first.date(), last.date()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let again = Button::new("Bring back").small();
                        let again = ui.add(again).on_hover_text("Guess a journey from it again");
                        if again.clicked() {
                            brought_back = Some(index);
                        }
                    });
                });
            }
        });
    brought_back
}

/// How many photos the journeys were guessed from, or are being guessed from.
fn guessing(ui: &mut Ui, from_photos: FromPhotos) {
    let Counts { read, done } = from_photos.counts;
    if !done {
        ui.spinner();
        let more = if from_photos.guesses.is_empty() {
            ""
        } else {
            "more "
        };
        ui.weak(format!("Guessing {more}journeys: {read} photos read"));
    } else if from_photos.guesses.is_empty() {
        ui.weak(format!("No journeys in {read} photos"));
    } else {
        ui.weak(format!("Guessed from {read} photos"));
    }
}

/// A journey: the day it started, its name, its days and places if there are more than one, and
/// some of its photos. Returns the photo clicked, by its place among them, if one was.
fn journey_card(
    ui: &mut Ui,
    journey: &Journey,
    journal: &Journal,
    thumbnails: &Thumbnails,
    selected: bool,
) -> (Response, Option<usize>) {
    let photos: Vec<String> = journey.photos().cloned().collect();

    let mut photo = None;
    let response = card(ui, journey.id, selected, |ui| {
        ui.horizontal_top(|ui| {
            day(ui, journey.start());

            ui.vertical(|ui| {
                let name = if journey.name.trim().is_empty() {
                    RichText::new("Unnamed journey").italics()
                } else {
                    RichText::new(&journey.name)
                };
                ui.label(name.size(15.).strong());

                let mut about = Vec::new();
                if let (Some(first), Some(last)) = (journey.first, journey.last)
                    && first != last
                {
                    about.push(days(first, last));
                }
                if journey.places.len() > 1 {
                    about.push(count(journey.places.len(), "place", "places"));
                }
                if !about.is_empty() {
                    ui.weak(about.join(" · "));
                }

                if photos.is_empty() {
                    ui.weak("No photos");
                } else {
                    photo = self::photos(ui, &photos, journal, thumbnails);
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
    use crate::journal::Place;

    /// A journey called `name`, from `first` to `last`, with one place.
    fn journey(name: &str, first: Option<Date>, last: Option<Date>) -> Journey {
        let mut journey = Journey::new(name);
        journey.first = first;
        journey.last = last;
        journey.places.push(Place::new(lon_lat(17.0321, 51.1101)));
        journey
    }

    /// Each month: its title, then the names of its journeys.
    fn months(journeys: &[Journey]) -> Vec<String> {
        by_month(journeys)
            .into_iter()
            .map(|month| {
                let names: Vec<&str> = month
                    .journeys
                    .iter()
                    .map(|journey| journey.name.as_str())
                    .collect();
                format!("{}: {}", month.title, names.join("; "))
            })
            .collect()
    }

    #[test]
    fn journeys_are_grouped_by_the_month_they_started_newest_first() {
        let journeys = [
            journey("Rynek", Some(date(2024, 5, 3)), None),
            journey(
                "Lanzarote",
                Some(date(2026, 10, 30)),
                Some(date(2026, 11, 6)),
            ),
            journey("Śnieżka", Some(date(2024, 5, 5)), None),
        ];

        assert_eq!(
            months(&journeys),
            ["October 2026: Lanzarote", "May 2024: Śnieżka; Rynek"]
        );
    }

    #[test]
    fn journeys_of_the_same_day_keep_the_journals_order() {
        let journeys = [
            journey("Rynek", Some(date(2024, 5, 3)), None),
            journey("Ostrów Tumski", Some(date(2024, 5, 3)), None),
        ];

        assert_eq!(months(&journeys), ["May 2024: Rynek; Ostrów Tumski"]);
    }

    #[test]
    fn a_journey_without_days_starts_when_its_first_place_was_visited() {
        let mut lanzarote = journey("Lanzarote", None, None);
        lanzarote.places[0].date = Some(date(2026, 11, 4));

        assert_eq!(months(&[lanzarote]), ["November 2026: Lanzarote"]);
    }

    #[test]
    fn journeys_without_a_date_come_last() {
        let journeys = [
            journey("Somewhere", None, None),
            journey("Rynek", Some(date(2024, 5, 3)), None),
        ];

        assert_eq!(months(&journeys), ["May 2024: Rynek", "No date: Somewhere"]);
    }

    #[test]
    fn an_empty_journal_has_no_months() {
        assert!(months(&[]).is_empty());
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
