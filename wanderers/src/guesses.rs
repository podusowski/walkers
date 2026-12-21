//! Journeys guessed from the photos, which could go into the journal.

use std::collections::{HashMap, HashSet};

use jiff::SignedDuration;
use jiff::civil::DateTime;
use walkers::Position;

use crate::journal::{Journal, Journey, Place};
use crate::scan::Shot;

/// How far from home a photo is taken away from it, in kilometres.
const AWAY: f64 = 30.;

/// How long without photos ends a journey.
const GAP: SignedDuration = SignedDuration::from_hours(3 * 24);

/// Fewest photos a journey is guessed from.
const FEWEST: usize = 3;

/// Photos taken away from home, close together in time, and not in the journal yet.
#[derive(Debug, PartialEq)]
pub struct Guess {
    /// Within the journal's folder, in the order they were taken.
    pub photos: Vec<String>,

    /// Where the photo nearest the middle of the others was taken.
    pub position: Position,

    pub first: DateTime,
    pub last: DateTime,

    /// Of the folder most of its photos are in, unless that tells nothing, like a year.
    pub name: Option<String>,
}

impl Guess {
    /// A journey of the guessed days and name, and a place on it: where the photo nearest the
    /// middle was taken, visited on the first day, with all the photos.
    pub fn journey(&self) -> (Journey, Place) {
        let name = self.name.clone().unwrap_or_default();
        let mut journey = Journey::new(name.clone());
        journey.first = Some(self.first.date());
        journey.last = Some(self.last.date());

        let mut place = Place::new(self.position, name);
        place.date = Some(self.first.date());
        place.photos = self.photos.clone();
        place.journey = Some(journey.id);
        (journey, place)
    }

    /// When its first and its last photo were taken.
    pub fn span(&self) -> [DateTime; 2] {
        [self.first, self.last]
    }
}

/// The journeys in `shots` away from the journal's home, newest first. Photos already in one of its
/// places or journeys, or taken when it says there was no journey, are left out. None without a
/// home.
pub fn guess(shots: &[Shot], journal: &Journal) -> Vec<Guess> {
    let Some(home) = journal.home else {
        return Vec::new();
    };
    let used: HashSet<&str> = journal
        .places
        .iter()
        .flat_map(|place| &place.photos)
        .chain(journal.journeys.iter().flat_map(|journey| &journey.photos))
        .map(String::as_str)
        .collect();
    let no_journey = |taken: DateTime| {
        journal
            .not_journeys
            .iter()
            .any(|[first, last]| *first <= taken && taken <= *last)
    };

    let mut dated: Vec<(DateTime, &Shot)> = shots
        .iter()
        .filter(|shot| !used.contains(shot.path.as_str()))
        .filter_map(|shot| Some((shot.taken?, shot)))
        .filter(|(taken, _)| !no_journey(*taken))
        .collect();
    dated.sort_by_key(|(taken, _)| *taken);

    // Runs of photos taken away from home, as far as their positions tell.
    let mut runs: Vec<Vec<(DateTime, &Shot)>> = Vec::new();
    let mut away = false;
    for &(taken, shot) in &dated {
        let Some(position) = shot.position else {
            continue;
        };
        if km(position, home) <= AWAY {
            away = false;
            continue;
        }

        let last = runs
            .last()
            .and_then(|run| run.last())
            .map(|(last, _)| *last);
        match last {
            Some(last) if away && last.duration_until(taken) <= GAP => {
                runs.last_mut().unwrap().push((taken, shot));
            }
            _ => runs.push(vec![(taken, shot)]),
        }
        away = true;
    }

    // Photos which do not tell where they were taken belong to the run they were taken during.
    for &(taken, shot) in &dated {
        if shot.position.is_some() {
            continue;
        }
        let during = runs
            .iter_mut()
            .find(|run| run[0].0 <= taken && taken <= run[run.len() - 1].0);
        if let Some(run) = during {
            run.push((taken, shot));
        }
    }

    let mut guesses: Vec<Guess> = runs
        .into_iter()
        .filter(|run| run.len() >= FEWEST)
        .map(|mut run| {
            run.sort_by_key(|(taken, _)| *taken);
            let photos: Vec<String> = run.iter().map(|(_, shot)| shot.path.clone()).collect();
            let positions: Vec<Position> =
                run.iter().filter_map(|(_, shot)| shot.position).collect();
            Guess {
                position: middle(&positions),
                first: run[0].0,
                last: run[run.len() - 1].0,
                name: name(&photos),
                photos,
            }
        })
        .collect();
    guesses.reverse();
    guesses
}

/// The one of the `positions` nearest to their average, so that it is where a photo was taken.
/// There has to be at least one.
fn middle(positions: &[Position]) -> Position {
    let count = positions.len() as f64;
    let average = walkers::lon_lat(
        positions.iter().map(|position| position.x()).sum::<f64>() / count,
        positions.iter().map(|position| position.y()).sum::<f64>() / count,
    );
    positions
        .iter()
        .copied()
        .min_by(|a, b| km(*a, average).total_cmp(&km(*b, average)))
        .unwrap_or(average)
}

/// Distance between `a` and `b` along the Earth's surface, in kilometres.
fn km(a: Position, b: Position) -> f64 {
    const RADIUS: f64 = 6371.;
    let (lat_a, lat_b) = (a.y().to_radians(), b.y().to_radians());
    let lat = (lat_b - lat_a) / 2.;
    let lon = (b.x() - a.x()).to_radians() / 2.;
    let h = lat.sin().powi(2) + lat_a.cos() * lat_b.cos() * lon.sin().powi(2);
    2. * RADIUS * h.sqrt().asin()
}

/// The name of the folder most of the `photos` are in. Not a year, nor the top of the journal's
/// folder.
fn name(photos: &[String]) -> Option<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for photo in photos {
        let Some((folder, _)) = photo.rsplit_once('/') else {
            continue;
        };
        let folder = folder.rsplit('/').next().unwrap_or(folder);
        if !folder.chars().all(|c| c.is_ascii_digit()) {
            *counts.entry(folder).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|&(folder, count)| (count, std::cmp::Reverse(folder)))
        .map(|(folder, _)| folder.to_owned())
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use walkers::lon_lat;

    use super::*;

    fn wroclaw() -> Position {
        lon_lat(17.0321, 51.1101)
    }

    fn tatry() -> Position {
        lon_lat(20.0712, 49.2013)
    }

    fn shot(path: &str, taken: DateTime, position: Option<Position>) -> Shot {
        Shot {
            path: path.to_owned(),
            taken: Some(taken),
            position,
        }
    }

    /// Photos at home, in Wrocław, one on each day of May 2024.
    fn at_home() -> Vec<Shot> {
        (1..=5)
            .map(|day| {
                let taken = date(2024, 5, day).at(12, 0, 0, 0);
                shot(&format!("2024/home/{day}.jpg"), taken, Some(wroclaw()))
            })
            .collect()
    }

    /// Photos in the Tatras on 12 July 2025, from 10:00, one every 20 minutes.
    fn in_tatry(count: i64) -> Vec<Shot> {
        (0..count)
            .map(|index| {
                let taken =
                    date(2025, 7, 12).at(10, 0, 0, 0) + SignedDuration::from_mins(20 * index);
                shot(&format!("2025/Tatry/{index}.jpg"), taken, Some(tatry()))
            })
            .collect()
    }

    /// A journal with home in Wrocław, and `places`.
    fn journal(places: Vec<Place>) -> Journal {
        Journal {
            path: "wanderers.geojson".into(),
            places,
            home: Some(wroclaw()),
            ..Default::default()
        }
    }

    fn paths(guess: &Guess) -> Vec<&str> {
        guess.photos.iter().map(String::as_str).collect()
    }

    #[test]
    fn photos_taken_away_from_home_make_a_journey() {
        let shots = [at_home(), in_tatry(3)].concat();

        let guesses = guess(&shots, &journal(Vec::new()));

        assert_eq!(guesses.len(), 1);
        assert_eq!(
            paths(&guesses[0]),
            ["2025/Tatry/0.jpg", "2025/Tatry/1.jpg", "2025/Tatry/2.jpg"]
        );
        assert_eq!(guesses[0].first, date(2025, 7, 12).at(10, 0, 0, 0));
        assert_eq!(guesses[0].last, date(2025, 7, 12).at(10, 40, 0, 0));
        assert_eq!(guesses[0].name.as_deref(), Some("Tatry"));
    }

    #[test]
    fn too_few_photos_make_no_journey() {
        let shots = [at_home(), in_tatry(2)].concat();

        assert!(guess(&shots, &journal(Vec::new())).is_empty());
    }

    #[test]
    fn days_without_photos_end_a_journey_newest_first() {
        let mut later = in_tatry(3);
        for shot in &mut later {
            shot.path = shot.path.replace("Tatry", "Pieniny");
            shot.taken = shot
                .taken
                .map(|taken| taken + SignedDuration::from_hours(4 * 24));
        }
        let shots = [at_home(), in_tatry(3), later].concat();

        let guesses = guess(&shots, &journal(Vec::new()));

        let names: Vec<_> = guesses.iter().map(|guess| guess.name.as_deref()).collect();
        assert_eq!(names, [Some("Pieniny"), Some("Tatry")]);
    }

    #[test]
    fn a_photo_at_home_ends_a_journey() {
        let mut shots = [at_home(), in_tatry(6)].concat();
        let between = date(2025, 7, 12).at(10, 50, 0, 0);
        shots.push(shot("2025/home.jpg", between, Some(wroclaw())));

        let guesses = guess(&shots, &journal(Vec::new()));

        assert_eq!(guesses.len(), 2);
        assert_eq!(guesses[0].photos.len(), 3);
        assert_eq!(guesses[1].photos.len(), 3);
    }

    #[test]
    fn a_photo_without_a_position_belongs_to_the_journey_it_was_taken_during() {
        let mut shots = [at_home(), in_tatry(3)].concat();
        let during = date(2025, 7, 12).at(10, 10, 0, 0);
        shots.push(shot("2025/Tatry/unknown.jpg", during, None));
        let after = date(2025, 7, 20).at(10, 0, 0, 0);
        shots.push(shot("2025/later.jpg", after, None));

        let guesses = guess(&shots, &journal(Vec::new()));

        assert_eq!(
            paths(&guesses[0]),
            [
                "2025/Tatry/0.jpg",
                "2025/Tatry/unknown.jpg",
                "2025/Tatry/1.jpg",
                "2025/Tatry/2.jpg"
            ]
        );
    }

    #[test]
    fn photos_already_in_a_place_are_left_out() {
        let shots = [at_home(), in_tatry(4)].concat();
        let mut place = Place::new(tatry(), "Morskie Oko");
        place.photos = vec!["2025/Tatry/0.jpg".to_owned(), "2025/Tatry/1.jpg".to_owned()];

        assert!(guess(&shots, &journal(vec![place])).is_empty());
    }

    #[test]
    fn a_guess_goes_in_as_a_journey_with_a_place_on_it() {
        let shots = [at_home(), in_tatry(3)].concat();
        let guess = guess(&shots, &journal(Vec::new())).remove(0);

        let (journey, place) = guess.journey();

        assert_eq!(journey.name, "Tatry");
        assert_eq!(journey.first, Some(date(2025, 7, 12)));
        assert_eq!(journey.last, Some(date(2025, 7, 12)));
        assert!(journey.photos.is_empty());
        assert_eq!(place.journey, Some(journey.id));
        assert_eq!(place.name, "Tatry");
        assert_eq!(place.date, Some(date(2025, 7, 12)));
        assert_eq!(place.position, tatry());
        assert_eq!(place.photos, guess.photos);
    }

    #[test]
    fn photos_already_in_a_journey_are_left_out() {
        let shots = [at_home(), in_tatry(4)].concat();
        let mut journey = Journey::new("Tatry");
        journey.photos = vec!["2025/Tatry/0.jpg".to_owned(), "2025/Tatry/1.jpg".to_owned()];
        let mut journal = journal(Vec::new());
        journal.journeys = vec![journey];

        assert!(guess(&shots, &journal).is_empty());
    }

    #[test]
    fn a_guess_is_not_named_after_a_year_or_the_top_folder() {
        let photos = ["2025/a.jpg", "b.jpg", "2025/Tatry/c.jpg"].map(String::from);

        assert_eq!(name(&photos[..2]), None);
        assert_eq!(name(&photos), Some("Tatry".to_owned()));
    }

    #[test]
    fn distances_are_along_the_earth() {
        let km = km(wroclaw(), lon_lat(21.0122, 52.2297));

        // Wrocław to Warsaw.
        assert!((km - 301.).abs() < 2., "{km}");
    }

    #[test]
    fn photos_taken_when_there_was_no_journey_are_left_out() {
        let shots = [at_home(), in_tatry(4)].concat();
        let mut journal = journal(Vec::new());
        journal.not_journeys = vec![[
            date(2025, 7, 12).at(10, 0, 0, 0),
            date(2025, 7, 12).at(10, 20, 0, 0),
        ]];

        assert!(guess(&shots, &journal).is_empty());
    }

    #[test]
    fn there_are_no_guesses_without_a_home() {
        let shots = [at_home(), in_tatry(3)].concat();
        let mut journal = journal(Vec::new());
        journal.home = None;

        assert!(guess(&shots, &journal).is_empty());
    }

    #[test]
    fn a_guess_is_where_the_photo_nearest_the_middle_was_taken() {
        let positions = [
            lon_lat(20.0, 49.0),
            lon_lat(20.1, 49.1),
            lon_lat(20.5, 49.5),
        ];

        assert_eq!(middle(&positions), lon_lat(20.1, 49.1));
    }
}
