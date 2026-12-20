//! Browsing the photos in the journal's folder, to choose those of a place.

use std::io;
use std::path::Path;

use egui::{Align2, Key, Order, ScrollArea, Ui, Window, vec2};

use crate::journal::Journal;
use crate::thumbnails::{Thumbnails, tile};

/// Side of the square a photo is shown in, in points.
const PHOTO: f32 = 112.;

/// Extensions of the files shown as photos, in lower case.
const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];

/// A folder's subfolders and photos, by name, in order.
#[derive(Debug, Default, PartialEq)]
struct Listing {
    folders: Vec<String>,
    photos: Vec<String>,
}

/// The photos in the journal's folder, one of its folders at a time, of which some are chosen.
pub struct Browser {
    /// Name of the journal's folder, at the start of the breadcrumbs.
    top: String,

    /// Path of the folder shown, within the journal's folder. Empty at its top.
    folder: String,
    listing: Result<Listing, String>,

    /// Paths within the journal's folder, in the order they were chosen.
    chosen: Vec<String>,
}

pub enum Outcome {
    StillBrowsing,
    Done(Vec<String>),
    Cancel,
}

impl Browser {
    /// With `chosen` already chosen, showing the folder of the last of them, or the top of the
    /// journal's folder.
    pub fn new(journal: &Journal, chosen: Vec<String>) -> Self {
        let folder = chosen
            .last()
            .and_then(|photo| photo.rsplit_once('/'))
            .map(|(folder, _)| folder.to_owned())
            .unwrap_or_default();

        // Resolved, as it is `.` for a journal given as a relative path.
        let top = journal
            .folder()
            .canonicalize()
            .ok()
            .and_then(|folder| Some(folder.file_name()?.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Photos".to_owned());

        let mut browser = Self {
            top,
            folder: String::new(),
            listing: Ok(Listing::default()),
            chosen,
        };
        browser.go(journal, folder);
        browser
    }

    /// Show `folder`, within the journal's folder.
    fn go(&mut self, journal: &Journal, folder: String) {
        self.listing = list(&journal.photo(&folder)).map_err(|error| error.to_string());
        self.folder = folder;
    }

    /// Choose the photo, or unchoose it if it was chosen.
    fn toggle(&mut self, photo: String) {
        match self.chosen.iter().position(|chosen| *chosen == photo) {
            Some(index) => {
                self.chosen.remove(index);
            }
            None => self.chosen.push(photo),
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        journal: &Journal,
        thumbnails: &Thumbnails,
    ) -> Outcome {
        let mut outcome = Outcome::StillBrowsing;
        let mut open = true;

        // Collected while showing, and acted on after.
        let mut go_to = None;
        let mut toggled = None;

        // Near the top of the screen, until moved.
        let top = ctx.content_rect().center_top() + vec2(0., 50.);

        Window::new("Photos")
            .open(&mut open)
            .default_size([640., 420.])
            // Over the place's window, as it opens after it.
            .order(Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .default_pos(top)
            .show(ctx, |ui| {
                go_to = self.breadcrumbs(ui);

                ui.horizontal(|ui| {
                    if ui.button("Done").clicked() {
                        outcome = Outcome::Done(self.chosen.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        outcome = Outcome::Cancel;
                    }
                    ui.weak(format!("{} chosen", self.chosen.len()));
                });

                ui.separator();

                let listing = match &self.listing {
                    Ok(listing) => listing,
                    Err(error) => {
                        ui.colored_label(ui.visuals().warn_fg_color, error);
                        return;
                    }
                };

                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for name in &listing.folders {
                            if ui.button(format!("🗀 {name}")).clicked() {
                                go_to = Some(joined(&self.folder, name));
                            }
                        }
                    });

                    ui.horizontal_wrapped(|ui| {
                        for name in &listing.photos {
                            let photo = joined(&self.folder, name);
                            let chosen = self.chosen.contains(&photo);
                            if tile(ui, thumbnails, &journal.photo(&photo), PHOTO, chosen).clicked()
                            {
                                toggled = Some(photo);
                            }
                        }
                    });
                });
            });

        if let Some(folder) = go_to {
            self.go(journal, folder);
        }
        if let Some(photo) = toggled {
            self.toggle(photo);
        }

        // Closed with the window's own button, or Escape.
        if !open || ctx.input(|input| input.key_pressed(Key::Escape)) {
            outcome = Outcome::Cancel;
        }
        outcome
    }

    /// The way from the top of the journal's folder to the one shown, each folder a link to it.
    /// Gives the one clicked.
    fn breadcrumbs(&self, ui: &mut Ui) -> Option<String> {
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            if ui.link(&self.top).clicked() {
                clicked = Some(String::new());
            }

            let mut path = String::new();
            for part in self.folder.split('/').filter(|part| !part.is_empty()) {
                path = joined(&path, part);
                ui.label("›");
                if ui.link(part).clicked() {
                    clicked = Some(path.clone());
                }
            }
        });
        clicked
    }
}

/// Path within the journal's folder of `name`, which is in `folder`, also within it.
fn joined(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// What is in `folder`. Hidden files, and those which are not photos, are left out.
fn list(folder: &Path) -> io::Result<Listing> {
    let mut listing = Listing::default();

    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;

        // A place could not refer to it in the journal.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }

        // Following links, which a library on a NAS may well have.
        if entry.path().is_dir() {
            listing.folders.push(name);
        } else if is_photo(&name) {
            listing.photos.push(name);
        }
    }

    listing.folders.sort();
    listing.photos.sort();
    Ok(listing)
}

fn is_photo(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.contains(&extension.to_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// A folder of its own for each test, removed once it ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("wanderers-browser-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// An empty file, at a path within the folder.
        fn file(&self, path: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"").unwrap();
        }

        fn journal(&self) -> Journal {
            Journal {
                path: self.0.join("wanderers.geojson"),
                places: Vec::new(),
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_lists_its_folders_and_photos_in_order() {
        let folder = Folder::new("listing");
        folder.file("b.jpg");
        folder.file("a.JPG");
        folder.file("2025/c.png");
        folder.file("2024/d.webp");

        assert_eq!(
            list(&folder.0).unwrap(),
            Listing {
                folders: vec!["2024".to_owned(), "2025".to_owned()],
                photos: vec!["a.JPG".to_owned(), "b.jpg".to_owned()],
            }
        );
    }

    #[test]
    fn hidden_files_and_other_files_are_left_out() {
        let folder = Folder::new("left-out");
        folder.file("wanderers.geojson");
        folder.file("notes.txt");
        folder.file(".thumbnail.jpg");
        folder.file(".hidden/e.jpg");

        assert_eq!(list(&folder.0).unwrap(), Listing::default());
    }

    #[test]
    fn browsing_starts_in_the_folder_of_the_last_photo_chosen() {
        let folder = Folder::new("start");
        folder.file("2024/Wrocław/a.jpg");
        let chosen = vec!["b.jpg".to_owned(), "2024/Wrocław/a.jpg".to_owned()];

        let browser = Browser::new(&folder.journal(), chosen);

        assert_eq!(browser.folder, "2024/Wrocław");
        assert_eq!(browser.listing.unwrap().photos, ["a.jpg"]);
    }

    #[test]
    fn browsing_starts_at_the_top_without_photos_chosen() {
        let folder = Folder::new("top");

        assert_eq!(Browser::new(&folder.journal(), Vec::new()).folder, "");
    }

    #[test]
    fn a_folder_which_cannot_be_read_is_reported() {
        let folder = Folder::new("gone");
        let chosen = vec!["gone/a.jpg".to_owned()];

        assert!(Browser::new(&folder.journal(), chosen).listing.is_err());
    }

    #[test]
    fn a_photo_is_chosen_and_unchosen_by_toggling_it() {
        let folder = Folder::new("toggle");
        let mut browser = Browser::new(&folder.journal(), vec!["a.jpg".to_owned()]);

        browser.toggle("b.jpg".to_owned());
        browser.toggle("a.jpg".to_owned());

        assert_eq!(browser.chosen, ["b.jpg"]);
    }
}
