//! Photos made small enough to show next to a place.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use egui::{
    Align2, ColorImage, FontId, Image, Rect, Response, Sense, Spinner, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2,
};
use image::{DynamicImage, ImageDecoder as _, ImageReader};

/// Longest side of a thumbnail, in pixels.
const SIZE: u32 = 256;

/// Side of the square a photo is shown in, in points.
pub const TILE: f32 = 112.;

/// Thumbnails of photos, made one at a time on a thread of their own, and kept for as long as the
/// app runs.
pub struct Thumbnails {
    made: Arc<Mutex<HashMap<PathBuf, Thumbnail>>>,
    wanted: mpsc::Sender<PathBuf>,
}

#[derive(Clone)]
pub enum Thumbnail {
    Making,
    Made(TextureHandle),

    /// Such as when the photo is gone, or is not an image.
    Failed(String),
}

impl Thumbnails {
    pub fn new(egui_ctx: egui::Context) -> Self {
        let made = Arc::new(Mutex::new(HashMap::new()));
        let (wanted, requests) = mpsc::channel::<PathBuf>();

        // Ends once the sender is dropped, along with the thumbnails.
        std::thread::spawn({
            let made = made.clone();
            move || {
                for path in requests {
                    let one = match thumbnail(&path) {
                        Ok(image) => Thumbnail::Made(egui_ctx.load_texture(
                            path.to_string_lossy(),
                            image,
                            TextureOptions::LINEAR,
                        )),
                        Err(error) => Thumbnail::Failed(error.to_string()),
                    };
                    made.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(path, one);
                    egui_ctx.request_repaint();
                }
            }
        });

        Self { made, wanted }
    }

    /// Of the photo at `path`. One not asked for before starts being made.
    pub fn get(&self, path: &Path) -> Thumbnail {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(thumbnail) = made.get(path) {
            return thumbnail.clone();
        }

        made.insert(path.to_owned(), Thumbnail::Making);
        let _ = self.wanted.send(path.to_owned());
        Thumbnail::Making
    }
}

/// The photo at `path` fit in a square `side` points wide, or a sign that it is still being made
/// or cannot be. A chosen one is outlined.
pub fn tile(
    ui: &mut Ui,
    thumbnails: &Thumbnails,
    path: &Path,
    side: f32,
    chosen: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());

    // Made only once scrolled into view, so that a big folder does not make all of them at once.
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut hover = name.into_owned();

    match thumbnails.get(path) {
        Thumbnail::Made(texture) => {
            let size = texture.resolution_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            Image::new(&texture).paint_at(ui, Rect::from_center_size(rect.center(), size * scale));
        }
        Thumbnail::Making => Spinner::new().paint_at(ui, rect.shrink(side / 3.)),
        Thumbnail::Failed(error) => {
            hover = format!("{hover}\n{error}");
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "⚠",
                FontId::proportional(side / 4.),
                ui.visuals().warn_fg_color,
            );
        }
    }

    if chosen {
        let stroke = Stroke::new(3., ui.visuals().selection.stroke.color);
        ui.painter()
            .rect_stroke(rect, 0., stroke, StrokeKind::Inside);
    }

    response.on_hover_text(hover)
}

/// The photo at `path`, turned the way the camera was held, and made no bigger than [`SIZE`] on
/// either side.
fn thumbnail(path: &Path) -> Result<ColorImage, image::ImageError> {
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);

    if image.width() > SIZE || image.height() > SIZE {
        image = image.thumbnail(SIZE, SIZE);
    }

    let image = image.to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A photo `width` by `height`, saved as a PNG.
    fn photo(name: &str, width: u32, height: u32) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("wanderers-{}-{name}", std::process::id()));
        image::RgbImage::new(width, height).save(&path).unwrap();
        path
    }

    #[test]
    fn a_photo_is_made_small_keeping_its_shape() {
        let path = photo("wide.png", 1200, 600);

        let thumbnail = thumbnail(&path).unwrap();
        assert_eq!(thumbnail.resolution(), [SIZE as usize, SIZE as usize / 2]);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_small_photo_is_not_made_bigger() {
        let path = photo("small.png", 40, 30);

        assert_eq!(thumbnail(&path).unwrap().resolution(), [40, 30]);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_missing_photo_is_an_error() {
        assert!(thumbnail(std::path::Path::new("there/is/no/such/photo.jpg")).is_err());
    }
}
