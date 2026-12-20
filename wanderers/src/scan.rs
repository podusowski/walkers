//! Reading when and where the photos in the journal's folder were taken, in the background.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use exif::{Exif, In, Tag, Value};
use jiff::civil::DateTime;
use walkers::{Position, lon_lat};

use crate::browser::is_photo;

/// How many photos are read between repaints, so that the count moves without repainting for
/// each one.
const REPAINT_EVERY: usize = 25;

/// A photo, with when and where it was taken, as far as it tells.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    /// Within the journal's folder, with `/` between folders.
    pub path: String,
    pub taken: Option<DateTime>,
    pub position: Option<Position>,
}

/// What the scan found so far.
#[derive(Default)]
pub struct Progress {
    pub shots: Vec<Shot>,

    /// How many of the shots have a position.
    pub with_position: usize,

    /// Every photo was read.
    pub done: bool,
}

/// Photos of a folder and the folders in it, read one at a time on a thread of their own. The
/// thread stops once the scan is dropped.
pub struct Scan {
    progress: Arc<Mutex<Progress>>,
}

impl Scan {
    pub fn start(folder: PathBuf, egui_ctx: egui::Context) -> Self {
        let progress = Arc::new(Mutex::new(Progress::default()));

        std::thread::spawn({
            let progress = Arc::downgrade(&progress);
            move || {
                let mut found = 0;
                walk(&folder, "", &mut |shot| {
                    let Some(progress) = progress.upgrade() else {
                        return false;
                    };
                    let mut progress = lock(&progress);
                    progress.with_position += usize::from(shot.position.is_some());
                    progress.shots.push(shot);
                    found += 1;
                    if found % REPAINT_EVERY == 0 {
                        egui_ctx.request_repaint();
                    }
                    true
                });

                if let Some(progress) = Weak::upgrade(&progress) {
                    lock(&progress).done = true;
                }
                egui_ctx.request_repaint();
            }
        });

        Self { progress }
    }

    /// What was found so far.
    pub fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        lock(&self.progress)
    }

    pub fn counts(&self) -> Counts {
        let progress = self.progress();
        Counts {
            read: progress.shots.len(),
            with_position: progress.with_position,
            done: progress.done,
        }
    }
}

/// How far the scan got.
#[derive(Clone, Copy)]
pub struct Counts {
    pub read: usize,
    pub with_position: usize,
    pub done: bool,
}

fn lock(progress: &Mutex<Progress>) -> std::sync::MutexGuard<'_, Progress> {
    progress.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Read every photo in `folder` and the folders in it, skipping hidden ones, and hand each to
/// `found` with its path after `prefix`. Stops once `found` returns false. Returns whether it went
/// through all of them.
fn walk(folder: &Path, prefix: &str, found: &mut impl FnMut(Shot) -> bool) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return true;
    };

    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }

        let path = format!("{prefix}{name}");
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());

        let went_on = if is_folder {
            walk(&entry.path(), &format!("{path}/"), found)
        } else if is_photo(&name) {
            found(shot(&entry.path(), path))
        } else {
            true
        };

        if !went_on {
            return false;
        }
    }
    true
}

/// The photo at `file`, known as `path`. One whose EXIF data cannot be read was taken who knows
/// when and where.
fn shot(file: &Path, path: String) -> Shot {
    let exif = File::open(file).ok().and_then(|file| {
        exif::Reader::new()
            .read_from_container(&mut BufReader::new(file))
            .ok()
    });

    Shot {
        path,
        taken: exif.as_ref().and_then(taken),
        position: exif.as_ref().and_then(position),
    }
}

/// When the camera took it, in its own time zone.
fn taken(exif: &Exif) -> Option<DateTime> {
    let field = exif
        .get_field(Tag::DateTimeOriginal, In::PRIMARY)
        .or_else(|| exif.get_field(Tag::DateTime, In::PRIMARY))?;
    let Value::Ascii(text) = &field.value else {
        return None;
    };
    let taken = exif::DateTime::from_ascii(text.first()?).ok()?;

    DateTime::new(
        taken.year.try_into().ok()?,
        taken.month.try_into().ok()?,
        taken.day.try_into().ok()?,
        taken.hour.try_into().ok()?,
        taken.minute.try_into().ok()?,
        taken.second.try_into().ok()?,
        0,
    )
    .ok()
}

fn position(exif: &Exif) -> Option<Position> {
    let lat = degrees(exif, Tag::GPSLatitude, Tag::GPSLatitudeRef, b'S')?;
    let lon = degrees(exif, Tag::GPSLongitude, Tag::GPSLongitudeRef, b'W')?;

    // Cameras without a fix write zeros.
    if lat == 0. && lon == 0. {
        return None;
    }
    Some(lon_lat(lon, lat))
}

/// Degrees, minutes and seconds of `tag` as degrees, negative if `side` says `negative`.
fn degrees(exif: &Exif, tag: Tag, side: Tag, negative: u8) -> Option<f64> {
    let Value::Rational(parts) = &exif.get_field(tag, In::PRIMARY)?.value else {
        return None;
    };
    let [degrees, minutes, seconds] = parts.as_slice() else {
        return None;
    };
    let value = degrees.to_f64() + minutes.to_f64() / 60. + seconds.to_f64() / 3600.;
    if !value.is_finite() {
        return None;
    }

    let negated = match &exif.get_field(side, In::PRIMARY)?.value {
        Value::Ascii(text) => text.first().and_then(|text| text.first()) == Some(&negative),
        _ => false,
    };
    Some(if negated { -value } else { value })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use exif::{Field, Rational};

    use super::*;

    fn ascii(tag: Tag, text: &str) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![text.as_bytes().to_vec()]),
        }
    }

    /// `degrees` as whole degrees, minutes and hundredths of a second.
    fn dms(tag: Tag, degrees: f64) -> Field {
        let whole = degrees.trunc();
        let minutes = ((degrees - whole) * 60.).trunc();
        let seconds = ((degrees - whole) * 60. - minutes) * 60.;
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Rational(vec![
                Rational::from((whole as u32, 1)),
                Rational::from((minutes as u32, 1)),
                Rational::from(((seconds * 100.).round() as u32, 100)),
            ]),
        }
    }

    /// A small JPEG carrying `fields` as its EXIF data.
    fn jpeg(fields: &[Field]) -> Vec<u8> {
        let mut writer = exif::experimental::Writer::new();
        for field in fields {
            writer.push_field(field);
        }
        let mut tiff = Cursor::new(Vec::new());
        writer.write(&mut tiff, false).unwrap();
        let tiff = tiff.into_inner();

        let mut image = Cursor::new(Vec::new());
        image::RgbImage::new(8, 8)
            .write_to(&mut image, image::ImageFormat::Jpeg)
            .unwrap();
        let image = image.into_inner();

        // The start of the image, then the EXIF data as its first segment, then the rest of it.
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1];
        jpeg.extend(u16::try_from(2 + 6 + tiff.len()).unwrap().to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(tiff);
        jpeg.extend(&image[2..]);
        jpeg
    }

    /// A folder of its own, removed once dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("wanderers-scan-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, path: &str, contents: &[u8]) -> PathBuf {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, contents).unwrap();
            path
        }

        /// Paths of the photos found in it.
        fn walked(&self) -> Vec<String> {
            let mut paths = Vec::new();
            walk(&self.0, "", &mut |shot| {
                paths.push(shot.path);
                true
            });
            paths
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn when_and_where_a_photo_was_taken_is_read() {
        let folder = Folder::new("read");
        let file = folder.file(
            "morskie.jpg",
            &jpeg(&[
                ascii(Tag::DateTimeOriginal, "2025:07:13 08:40:12"),
                dms(Tag::GPSLatitude, 49.2013),
                ascii(Tag::GPSLatitudeRef, "N"),
                dms(Tag::GPSLongitude, 20.0712),
                ascii(Tag::GPSLongitudeRef, "E"),
            ]),
        );

        let shot = shot(&file, "morskie.jpg".to_owned());

        assert_eq!(
            shot.taken,
            Some(jiff::civil::date(2025, 7, 13).at(8, 40, 12, 0))
        );
        let position = shot.position.unwrap();
        assert!((position.y() - 49.2013).abs() < 1e-5);
        assert!((position.x() - 20.0712).abs() < 1e-5);
    }

    #[test]
    fn south_and_west_are_negative() {
        let folder = Folder::new("south-west");
        let file = folder.file(
            "rio.jpg",
            &jpeg(&[
                dms(Tag::GPSLatitude, 22.9519),
                ascii(Tag::GPSLatitudeRef, "S"),
                dms(Tag::GPSLongitude, 43.2105),
                ascii(Tag::GPSLongitudeRef, "W"),
            ]),
        );

        let position = shot(&file, "rio.jpg".to_owned()).position.unwrap();

        assert!((position.y() + 22.9519).abs() < 1e-5);
        assert!((position.x() + 43.2105).abs() < 1e-5);
    }

    #[test]
    fn a_position_of_zeros_is_no_position() {
        let folder = Folder::new("zeros");
        let file = folder.file(
            "no-fix.jpg",
            &jpeg(&[
                dms(Tag::GPSLatitude, 0.),
                ascii(Tag::GPSLatitudeRef, "N"),
                dms(Tag::GPSLongitude, 0.),
                ascii(Tag::GPSLongitudeRef, "E"),
            ]),
        );

        assert_eq!(shot(&file, "no-fix.jpg".to_owned()).position, None);
    }

    #[test]
    fn a_photo_without_exif_data_was_taken_who_knows_when_and_where() {
        let folder = Folder::new("plain");
        let file = folder.file("plain.jpg", b"not really a photo");

        let shot = shot(&file, "plain.jpg".to_owned());

        assert_eq!(shot.taken, None);
        assert_eq!(shot.position, None);
    }

    #[test]
    fn photos_are_found_in_folders_within_folders_but_not_hidden_ones() {
        let folder = Folder::new("walk");
        folder.file("a.jpg", b"");
        folder.file("2025/Tatry/b.JPG", b"");
        folder.file("2025/notes.txt", b"");
        folder.file(".thumbnails/c.jpg", b"");
        folder.file("2025/.d.jpg", b"");

        assert_eq!(folder.walked(), ["2025/Tatry/b.JPG", "a.jpg"]);
    }

    #[test]
    fn walking_stops_when_told_to() {
        let folder = Folder::new("stop");
        folder.file("a.jpg", b"");
        folder.file("b.jpg", b"");

        let mut seen = 0;
        let finished = walk(&folder.0, "", &mut |_| {
            seen += 1;
            false
        });

        assert!(!finished);
        assert_eq!(seen, 1);
    }
}
