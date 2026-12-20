//! Trips the photos tell of, which could become places in the journal.

use std::collections::{HashMap, HashSet};

use jiff::SignedDuration;
use jiff::civil::DateTime;
use walkers::Position;

use crate::journal::Place;
use crate::scan::Shot;

/// How far from home a photo is taken away from it, in kilometres.
const AWAY: f64 = 30.;

/// How long without photos ends a trip.
const GAP: SignedDuration = SignedDuration::from_hours(3 * 24);

/// Fewest photos a trip has.
const FEWEST: usize = 3;

/// Photos taken away from home, close together in time, and not in the journal yet.
#[derive(Debug, PartialEq)]
pub struct Trip {
    /// Within the journal's folder, in the order they were taken.
    pub photos: Vec<String>,

    pub first: DateTime,
    pub last: DateTime,

    /// Of the folder most of its photos are in, unless that tells nothing, like a year.
    pub name: Option<String>,
}

/// The trips in `shots` away from `home`, newest first. Photos already in one of the `places` are
/// left out.
pub fn suggest(shots: &[Shot], places: &[Place], home: Position) -> Vec<Trip> {
    let used: HashSet<&str> = places
        .iter()
        .flat_map(|place| place.photos.iter().map(String::as_str))
        .collect();

    let mut dated: Vec<(DateTime, &Shot)> = shots
        .iter()
        .filter(|shot| !used.contains(shot.path.as_str()))
        .filter_map(|shot| Some((shot.taken?, shot)))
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

    let mut trips: Vec<Trip> = runs
        .into_iter()
        .filter(|run| run.len() >= FEWEST)
        .map(|mut run| {
            run.sort_by_key(|(taken, _)| *taken);
            let photos: Vec<String> = run.iter().map(|(_, shot)| shot.path.clone()).collect();
            Trip {
                first: run[0].0,
                last: run[run.len() - 1].0,
                name: name(&photos),
                photos,
            }
        })
        .collect();
    trips.reverse();
    trips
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

    fn paths(trip: &Trip) -> Vec<&str> {
        trip.photos.iter().map(String::as_str).collect()
    }

    #[test]
    fn photos_taken_away_from_home_make_a_trip() {
        let shots = [at_home(), in_tatry(3)].concat();

        let trips = suggest(&shots, &[], wroclaw());

        assert_eq!(trips.len(), 1);
        assert_eq!(
            paths(&trips[0]),
            ["2025/Tatry/0.jpg", "2025/Tatry/1.jpg", "2025/Tatry/2.jpg"]
        );
        assert_eq!(trips[0].first, date(2025, 7, 12).at(10, 0, 0, 0));
        assert_eq!(trips[0].last, date(2025, 7, 12).at(10, 40, 0, 0));
        assert_eq!(trips[0].name.as_deref(), Some("Tatry"));
    }

    #[test]
    fn too_few_photos_make_no_trip() {
        let shots = [at_home(), in_tatry(2)].concat();

        assert!(suggest(&shots, &[], wroclaw()).is_empty());
    }

    #[test]
    fn days_without_photos_end_a_trip_newest_first() {
        let mut later = in_tatry(3);
        for shot in &mut later {
            shot.path = shot.path.replace("Tatry", "Pieniny");
            shot.taken = shot
                .taken
                .map(|taken| taken + SignedDuration::from_hours(4 * 24));
        }
        let shots = [at_home(), in_tatry(3), later].concat();

        let trips = suggest(&shots, &[], wroclaw());

        let names: Vec<_> = trips.iter().map(|trip| trip.name.as_deref()).collect();
        assert_eq!(names, [Some("Pieniny"), Some("Tatry")]);
    }

    #[test]
    fn a_photo_at_home_ends_a_trip() {
        let mut shots = [at_home(), in_tatry(6)].concat();
        let between = date(2025, 7, 12).at(10, 50, 0, 0);
        shots.push(shot("2025/home.jpg", between, Some(wroclaw())));

        let trips = suggest(&shots, &[], wroclaw());

        assert_eq!(trips.len(), 2);
        assert_eq!(trips[0].photos.len(), 3);
        assert_eq!(trips[1].photos.len(), 3);
    }

    #[test]
    fn a_photo_without_a_position_belongs_to_the_trip_it_was_taken_during() {
        let mut shots = [at_home(), in_tatry(3)].concat();
        let during = date(2025, 7, 12).at(10, 10, 0, 0);
        shots.push(shot("2025/Tatry/unknown.jpg", during, None));
        let after = date(2025, 7, 20).at(10, 0, 0, 0);
        shots.push(shot("2025/later.jpg", after, None));

        let trips = suggest(&shots, &[], wroclaw());

        assert_eq!(
            paths(&trips[0]),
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

        assert!(suggest(&shots, &[place], wroclaw()).is_empty());
    }

    #[test]
    fn a_trip_is_not_named_after_a_year_or_the_top_folder() {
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
}
