//! Browsing the photos in the journal's folder, to choose those of a place.

use std::io;
use std::path::Path;

use egui::{
    Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, Modifiers,
    Order, Panel, Pos2, Response, RichText, ScrollArea, Stroke, StrokeKind, Ui, Window, vec2,
};

use crate::ask::{Question, ask};
use crate::journal::Journal;
use crate::thumbnails::{self, ROUNDING, Thumbnails};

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

    /// Those chosen when browsing started.
    before: Vec<String>,

    /// Asking whether to leave without the changes to what is chosen.
    leaving: bool,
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
            before: chosen.clone(),
            chosen,
            leaving: false,
        };
        browser.go(journal, folder);
        browser
    }

    /// Show `folder`, within the journal's folder.
    fn go(&mut self, journal: &Journal, folder: String) {
        self.listing = list(&journal.photo(&folder)).map_err(|error| error.to_string());
        self.folder = folder;
    }

    /// Paths of the photos in the folder shown, within the journal's folder.
    fn here(&self) -> Vec<String> {
        let Ok(listing) = &self.listing else {
            return Vec::new();
        };
        listing
            .photos
            .iter()
            .map(|name| joined(&self.folder, name))
            .collect()
    }

    /// Choose all the photos in the folder shown, in its order, or unchoose them all if they all
    /// were chosen.
    fn toggle_all(&mut self) {
        let here = self.here();
        if here.iter().all(|photo| self.chosen.contains(photo)) {
            self.chosen.retain(|photo| !here.contains(photo));
        } else {
            for photo in here {
                if !self.chosen.contains(&photo) {
                    self.chosen.push(photo);
                }
            }
        }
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

    /// What is chosen is not what was chosen when browsing started.
    fn changed(&self) -> bool {
        self.chosen != self.before
    }

    /// The window, starting with its middle at `center`. Leaving it without the changes to what
    /// is chosen asks first.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        journal: &Journal,
        thumbnails: &Thumbnails,
        center: Pos2,
    ) -> Outcome {
        let mut outcome = Outcome::StillBrowsing;
        let mut open = true;

        // Collected while showing, and acted on after.
        let mut go_to = None;
        let mut toggled = None;
        let mut toggled_all = false;
        let mut leave = false;

        Window::new("Choose photos")
            .open(&mut open)
            .collapsible(false)
            .default_size([720., 480.])
            // Over the place's window, as it opens after it.
            .order(Order::Foreground)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(center)
            .show(ctx, |ui| {
                let buttons = Frame::NONE.inner_margin(Margin {
                    top: 8,
                    ..Margin::ZERO
                });
                Panel::bottom("photo browser buttons")
                    .frame(buttons)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.weak(chosen(self.chosen.len()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let done = Button::new(RichText::new("Done").strong())
                                    .fill(ui.visuals().selection.bg_fill)
                                    .min_size(vec2(80., 0.));
                                if ui.add(done).clicked() {
                                    outcome = Outcome::Done(self.chosen.clone());
                                }
                                leave = ui.button("Cancel").clicked();
                            });
                        });
                    });

                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let here = self.here();
                        if !here.is_empty() {
                            let all = here.iter().all(|photo| self.chosen.contains(photo));
                            let text = if all { "Unchoose all" } else { "Choose all" };
                            let text = format!("{text} {}", here.len());
                            toggled_all = ui.button(text).clicked();
                        }

                        let layout = Layout::left_to_right(Align::Center);
                        ui.with_layout(layout, |ui| go_to = self.breadcrumbs(ui));
                    });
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
                    if listing.folders.is_empty() && listing.photos.is_empty() {
                        ui.weak("No photos or folders here.");
                    }

                    ui.horizontal_wrapped(|ui| {
                        for name in &listing.folders {
                            let folder = Button::new(format!("🗀  {name}")).min_size(vec2(0., 30.));
                            if ui.add(folder).clicked() {
                                go_to = Some(joined(&self.folder, name));
                            }
                        }
                    });
                    if !listing.folders.is_empty() {
                        ui.add_space(8.);
                    }

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8., 8.);
                        for name in &listing.photos {
                            let photo = joined(&self.folder, name);
                            let number = self.chosen.iter().position(|chosen| *chosen == photo);
                            let path = journal.photo(&photo);
                            if tile(ui, thumbnails, &path, number).clicked() {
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
        if toggled_all {
            self.toggle_all();
        }

        // Closed with the window's own button, or Escape. Escape is used up, so that it does not
        // answer the question it brings up as well.
        leave |= !open;
        leave |=
            !self.leaving && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if leave && self.changed() {
            self.leaving = true;
        } else if leave {
            outcome = Outcome::Cancel;
        }

        if self.leaving {
            let question = Question {
                question: "Leave without your changes?".to_owned(),
                kept: "The place keeps the photos it had.",
                yes: "Leave",
                no: "Keep choosing",
            };
            match ask(ctx, &question, center) {
                Some(true) => outcome = Outcome::Cancel,
                Some(false) => self.leaving = false,
                None => {}
            }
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

/// How many photos are chosen, in words.
fn chosen(count: usize) -> String {
    match count {
        0 => "No photos chosen".to_owned(),
        1 => "1 photo chosen".to_owned(),
        count => format!("{count} photos chosen"),
    }
}

/// A photo cut to a square. A chosen one is outlined, with its `number` among the chosen in a
/// corner. Pointing at one which is not chosen shows an empty circle there.
fn tile(ui: &mut Ui, thumbnails: &Thumbnails, path: &Path, number: Option<usize>) -> Response {
    let response = thumbnails::tile(ui, thumbnails, path, PHOTO);
    let rect = response.rect;
    let corner_radius = CornerRadius::same(ROUNDING);
    let selection = ui.visuals().selection.bg_fill;
    let corner = rect.right_top() + vec2(-16., 16.);
    match number {
        Some(number) => {
            ui.painter().rect_stroke(
                rect,
                corner_radius,
                Stroke::new(3., selection),
                StrokeKind::Inside,
            );
            ui.painter()
                .circle(corner, 11., selection, Stroke::new(1.5, Color32::WHITE));
            ui.painter().text(
                corner,
                Align2::CENTER_CENTER,
                (number + 1).to_string(),
                FontId::proportional(12.),
                Color32::WHITE,
            );
        }
        None if response.hovered() => {
            ui.painter().circle(
                corner,
                11.,
                Color32::from_black_alpha(80),
                Stroke::new(1.5, Color32::WHITE),
            );
        }
        None => {}
    }

    response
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

pub fn is_photo(name: &str) -> bool {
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
                ..Default::default()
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

    #[test]
    fn choosing_a_photo_and_unchoosing_it_again_changes_nothing() {
        let folder = Folder::new("changed");
        let mut browser = Browser::new(&folder.journal(), vec!["a.jpg".to_owned()]);
        assert!(!browser.changed());

        browser.toggle("b.jpg".to_owned());
        assert!(browser.changed());

        browser.toggle("b.jpg".to_owned());
        assert!(!browser.changed());
    }

    #[test]
    fn choosing_all_adds_the_photos_of_the_folder_not_chosen_yet_in_its_order() {
        let folder = Folder::new("all");
        folder.file("2024/a.jpg");
        folder.file("2024/b.jpg");
        folder.file("2024/c.jpg");
        let chosen = vec!["x.jpg".to_owned(), "2024/b.jpg".to_owned()];
        let mut browser = Browser::new(&folder.journal(), chosen);

        browser.toggle_all();

        assert_eq!(
            browser.chosen,
            ["x.jpg", "2024/b.jpg", "2024/a.jpg", "2024/c.jpg"]
        );
    }

    #[test]
    fn choosing_all_once_all_are_chosen_unchooses_them() {
        let folder = Folder::new("none");
        folder.file("2024/a.jpg");
        folder.file("2024/b.jpg");
        let chosen = vec![
            "2024/a.jpg".to_owned(),
            "x.jpg".to_owned(),
            "2024/b.jpg".to_owned(),
        ];
        let mut browser = Browser::new(&folder.journal(), chosen);

        browser.toggle_all();

        assert_eq!(browser.chosen, ["x.jpg"]);
    }
}
