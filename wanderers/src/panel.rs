//! The journal's journeys and places, listed by when they were visited.

use std::collections::HashSet;

use egui::collapsing_header::CollapsingState;
use egui::{
    Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, ScrollArea,
    Sense, Separator, Shape, Ui, UiBuilder, vec2,
};
use jiff::civil::Date;
use uuid::Uuid;

use crate::guesses::Guess;
use crate::journal::{Journal, Journey, Place};
use crate::overlay::Marker;
use crate::scan::Counts;
use crate::thumbnails::{Thumbnails, tile};

/// Side of a photo in the list, in points.
const PHOTO: f32 = 48.;

/// How many photos of a place the list shows.
const PHOTOS_SHOWN: usize = 5;

/// What the panel lists: a place, or a journey with the places visited on it.
#[derive(Debug, PartialEq)]
enum Entry<'a> {
    Place(&'a Place),

    /// With its places in the order they were visited. Those without a date come last.
    Journey(&'a Journey, Vec<&'a Place>),
}

impl Entry<'_> {
    /// When it was visited, or when the journey started. A journey without days starts when the
    /// first of its places was visited.
    fn date(&self) -> Option<Date> {
        match self {
            Entry::Place(place) => place.date,
            Entry::Journey(journey, places) => journey
                .first
                .or_else(|| places.iter().filter_map(|place| place.date).min()),
        }
    }
}

/// The journal's journeys, and its places which are on none of them. A place on a journey which
/// the journal does not have is on none.
fn entries(journal: &Journal) -> Vec<Entry<'_>> {
    let mut entries: Vec<Entry> = journal
        .journeys
        .iter()
        .map(|journey| {
            let mut places: Vec<&Place> = journal
                .places
                .iter()
                .filter(|place| place.journey == Some(journey.id))
                .collect();
            places.sort_by_key(|place| (place.date.is_none(), place.date));
            Entry::Journey(journey, places)
        })
        .collect();

    let journeys: HashSet<Uuid> = journal.journeys.iter().map(|journey| journey.id).collect();
    entries.extend(
        journal
            .places
            .iter()
            .filter(|place| !place.journey.is_some_and(|id| journeys.contains(&id)))
            .map(Entry::Place),
    );
    entries
}

/// Entries of the same month.
#[derive(Debug, PartialEq)]
struct Month<'a> {
    /// Such as "July 2025".
    pub title: String,
    pub entries: Vec<Entry<'a>>,
}

/// The newest first. Entries of the same day stay in their order, journeys first. Those without a
/// date come last.
fn by_month(mut entries: Vec<Entry<'_>>) -> Vec<Month<'_>> {
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.date()));

    let mut months: Vec<Month> = Vec::new();
    for entry in entries {
        let title = entry.date().map_or("No date".to_owned(), |date| {
            date.strftime("%B %Y").to_string()
        });
        match months.last_mut() {
            Some(month) if month.title == title => month.entries.push(entry),
            _ => months.push(Month {
                title,
                entries: vec![entry],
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

    /// The guess, by its place among them, is to go into the journal.
    pub add_guess: Option<usize>,

    /// The guess, by its place among them, was no journey.
    pub not_a_journey: Option<usize>,
}

/// What reading the photos found so far.
pub struct FromPhotos<'a> {
    pub counts: Counts,

    /// Not in the journal yet.
    pub guesses: &'a [Guess],

    /// The guess selected, by its place among them.
    pub selected: Option<usize>,
}

/// The journal's journeys and places, by month, a button to add a place unless `pinning` already,
/// and what reading the photos found, `from_photos`. The `selected` place stands out, and is
/// scrolled to if `scroll_to_selected`.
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
    let places = count(journal.places.len(), "place", "places");
    ui.weak(match journal.journeys.len() {
        0 => places,
        journeys => format!("{} · {places}", count(journeys, "journey", "journeys")),
    });
    ui.add_space(4.);

    let listed = Listed {
        journal,
        thumbnails,
        selected,
        scroll_to_selected,
    };
    ScrollArea::vertical().show(ui, |ui| {
        for month in by_month(entries(journal)) {
            ui.add_space(10.);
            heading(ui, &month.title);

            for entry in month.entries {
                match entry {
                    Entry::Place(place) => listed.place(ui, place, &mut picked),
                    Entry::Journey(journey, places) => {
                        listed.journey(ui, journey, &places, &mut picked)
                    }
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

/// What the journey and place cards of the list are drawn with.
struct Listed<'a> {
    journal: &'a Journal,
    thumbnails: &'a Thumbnails,

    /// The place which stands out.
    selected: Option<Uuid>,

    /// The selected place is to be scrolled to.
    scroll_to_selected: bool,
}

impl Listed<'_> {
    /// The place's card, which is picked by a click on it or one of its photos.
    fn place(&self, ui: &mut Ui, place: &Place, picked: &mut Picked) {
        let is_selected = self.selected == Some(place.id);
        let (response, photo) = place_card(ui, place, self.journal, self.thumbnails, is_selected);

        if response.clicked() || photo.is_some() {
            picked.clicked = Some(Marker::Place(place.id));
            picked.photo = photo;
        }
        if response.contains_pointer() {
            picked.hovered = Some(place.id);
        }
        if is_selected && self.scroll_to_selected {
            response.scroll_to_me(Some(Align::Center));
        }
    }

    /// The journey's card, which a click opens, to list its `places` under it, and closes again.
    /// It opens by itself to scroll to the selected place, if that is one of them.
    fn journey(&self, ui: &mut Ui, journey: &Journey, places: &[&Place], picked: &mut Picked) {
        let id = ui.make_persistent_id(journey.id);
        let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, false);
        let holds_selected = places.iter().any(|place| self.selected == Some(place.id));
        if holds_selected && self.scroll_to_selected {
            state.set_open(true);
        }

        let (response, photo) = journey_card(
            ui,
            journey,
            places,
            self.journal,
            self.thumbnails,
            state.is_open(),
        );
        if response.clicked() || photo.is_some() {
            state.toggle(ui);
        }

        state.show_body_indented(&response, ui, |ui| {
            for place in places {
                self.place(ui, place, picked);
            }
        });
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

/// A journey: the day it started, its name, its days, how many places and photos it has, and some
/// of its photos while it is not `open`. Returns the photo clicked, by its place among them, if one
/// was.
fn journey_card(
    ui: &mut Ui,
    journey: &Journey,
    places: &[&Place],
    journal: &Journal,
    thumbnails: &Thumbnails,
    open: bool,
) -> (Response, Option<usize>) {
    // Those of its places first, in the order they were visited.
    let photos: Vec<String> = places
        .iter()
        .flat_map(|place| place.photos.iter())
        .chain(&journey.photos)
        .cloned()
        .collect();

    let mut photo = None;
    let response = card(ui, journey.id, false, |ui| {
        ui.horizontal_top(|ui| {
            day(ui, journey.first);

            ui.vertical(|ui| {
                let name = if journey.name.trim().is_empty() {
                    RichText::new("Unnamed journey").italics()
                } else {
                    RichText::new(&journey.name)
                };
                let toggle = if open { "⏷" } else { "⏵" };
                ui.horizontal(|ui| {
                    ui.label(name.size(15.).strong());
                    ui.weak(toggle);
                });

                let mut about = Vec::new();
                if let Some(first) = journey.first {
                    about.push(days(first, journey.last.unwrap_or(first)));
                }
                about.push(count(places.len(), "place", "places"));
                about.push(count(photos.len(), "photo", "photos"));
                ui.weak(about.join(" · "));

                if !open && !photos.is_empty() {
                    photo = self::photos(ui, &photos, journal, thumbnails);
                }
            });
        });
    });
    (response, photo)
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

    /// Each month of a journal of `places` and `journeys`: its title, then the names of its
    /// entries. A journey's places follow its name.
    fn months(places: Vec<Place>, journeys: Vec<Journey>) -> Vec<String> {
        let journal = Journal {
            places,
            journeys,
            ..Default::default()
        };
        by_month(entries(&journal))
            .into_iter()
            .map(|month| {
                let names: Vec<String> = month
                    .entries
                    .iter()
                    .map(|entry| match entry {
                        Entry::Place(place) => place.name.clone(),
                        Entry::Journey(journey, places) => {
                            let places: Vec<&str> =
                                places.iter().map(|place| place.name.as_str()).collect();
                            format!("{} ({})", journey.name, places.join(", "))
                        }
                    })
                    .collect();
                format!("{}: {}", month.title, names.join("; "))
            })
            .collect()
    }

    /// A place visited on `date`, on `journey`.
    fn on(journey: &Journey, name: &str, date: Option<Date>) -> Place {
        let mut place = visited(name, date);
        place.journey = Some(journey.id);
        place
    }

    /// A week on Lanzarote, in November 2026.
    fn lanzarote() -> Journey {
        let mut journey = Journey::new("Lanzarote");
        journey.first = Some(date(2026, 11, 2));
        journey.last = Some(date(2026, 11, 9));
        journey
    }

    #[test]
    fn places_are_grouped_by_month_newest_first() {
        let places = [
            visited("Rynek", Some(date(2024, 5, 3))),
            visited("Morskie Oko", Some(date(2025, 7, 13))),
            visited("Śnieżka", Some(date(2024, 5, 5))),
        ];

        assert_eq!(
            months(places.into(), Vec::new()),
            ["July 2025: Morskie Oko", "May 2024: Śnieżka; Rynek"]
        );
    }

    #[test]
    fn places_of_the_same_day_keep_the_journals_order() {
        let places = [
            visited("Rynek", Some(date(2024, 5, 3))),
            visited("Ostrów Tumski", Some(date(2024, 5, 3))),
        ];

        assert_eq!(
            months(places.into(), Vec::new()),
            ["May 2024: Rynek; Ostrów Tumski"]
        );
    }

    #[test]
    fn places_without_a_date_come_last() {
        let places = [
            visited("Somewhere", None),
            visited("Rynek", Some(date(2024, 5, 3))),
        ];

        assert_eq!(
            months(places.into(), Vec::new()),
            ["May 2024: Rynek", "No date: Somewhere"]
        );
    }

    #[test]
    fn an_empty_journal_has_no_months() {
        assert!(months(Vec::new(), Vec::new()).is_empty());
    }

    #[test]
    fn a_journey_is_listed_when_it_started_with_its_places_in_order() {
        let lanzarote = lanzarote();
        let places = vec![
            visited("Rynek", Some(date(2026, 11, 20))),
            on(&lanzarote, "Teguise", Some(date(2026, 11, 8))),
            on(&lanzarote, "Somewhere", None),
            on(&lanzarote, "Timanfaya", Some(date(2026, 11, 4))),
            visited("Śnieżka", Some(date(2026, 10, 30))),
        ];

        assert_eq!(
            months(places, vec![lanzarote]),
            [
                "November 2026: Rynek; Lanzarote (Timanfaya, Teguise, Somewhere)",
                "October 2026: Śnieżka",
            ]
        );
    }

    #[test]
    fn a_journey_without_days_starts_when_its_first_place_was_visited() {
        let mut lanzarote = lanzarote();
        lanzarote.first = None;
        lanzarote.last = None;
        let places = vec![
            on(&lanzarote, "Teguise", Some(date(2026, 12, 8))),
            on(&lanzarote, "Timanfaya", Some(date(2026, 11, 30))),
        ];

        assert_eq!(
            months(places, vec![lanzarote]),
            ["November 2026: Lanzarote (Timanfaya, Teguise)"]
        );
    }

    /// Such as one whose journey was removed by hand.
    #[test]
    fn a_place_on_a_journey_the_journal_does_not_have_is_listed_on_its_own() {
        let places = vec![on(&lanzarote(), "Timanfaya", Some(date(2026, 11, 4)))];

        assert_eq!(months(places, Vec::new()), ["November 2026: Timanfaya"]);
    }

    #[test]
    fn a_journey_without_places_or_days_has_no_date() {
        let mut lanzarote = lanzarote();
        lanzarote.first = None;

        assert_eq!(
            months(Vec::new(), vec![lanzarote]),
            ["No date: Lanzarote ()"]
        );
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
