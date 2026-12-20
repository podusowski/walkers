//! Photos made small enough to show next to a place.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use egui::{
    Align2, ColorImage, CornerRadius, FontId, Image, Rect, Response, Sense, Spinner, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2,
};
use image::{DynamicImage, ImageDecoder as _, ImageReader};

/// Longest side of a photo made for a tile, in pixels.
pub const SMALL: u32 = 256;

/// Longest side of a photo made to be looked at, in pixels.
pub const LARGE: u32 = 1600;

/// Smaller copies of photos, made one at a time on a thread of their own, and kept for as long as
/// the app runs.
pub struct Thumbnails {
    made: Arc<Mutex<HashMap<(PathBuf, u32), Thumbnail>>>,
    wanted: mpsc::Sender<(PathBuf, u32)>,
}

#[derive(Clone)]
enum Thumbnail {
    Making,
    Made(TextureHandle),

    /// Such as when the photo is gone, or is not an image.
    Failed(String),
}

impl Thumbnails {
    pub fn new(egui_ctx: egui::Context) -> Self {
        let made = Arc::new(Mutex::new(HashMap::new()));
        let (wanted, requests) = mpsc::channel::<(PathBuf, u32)>();

        // Ends once the sender is dropped, along with the thumbnails.
        std::thread::spawn({
            let made = made.clone();
            move || {
                for (path, longest) in requests {
                    let one = match thumbnail(&path, longest) {
                        Ok(image) => Thumbnail::Made(egui_ctx.load_texture(
                            format!("{}@{longest}", path.to_string_lossy()),
                            image,
                            TextureOptions::LINEAR,
                        )),
                        Err(error) => Thumbnail::Failed(error.to_string()),
                    };
                    made.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert((path, longest), one);
                    egui_ctx.request_repaint();
                }
            }
        });

        Self { made, wanted }
    }

    /// Of the photo at `path`, no bigger than `longest` pixels on either side. One not asked for
    /// before starts being made.
    fn get(&self, path: &Path, longest: u32) -> Thumbnail {
        let key = (path.to_owned(), longest);
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(thumbnail) = made.get(&key) {
            return thumbnail.clone();
        }

        made.insert(key.clone(), Thumbnail::Making);
        let _ = self.wanted.send(key);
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

    if let Some(error) = paint(ui, thumbnails.get(path, SMALL), rect) {
        hover = format!("{hover}\n{error}");
    }

    if chosen {
        let stroke = Stroke::new(3., ui.visuals().selection.stroke.color);
        ui.painter()
            .rect_stroke(rect, 0., stroke, StrokeKind::Inside);
    }

    response.on_hover_text(hover)
}

/// The photo at `path`, made no bigger than `longest` pixels, filling all of `rect` with what sticks
/// out cut off. Returns why it cannot be shown, if it cannot.
pub fn cover(
    ui: &Ui,
    thumbnails: &Thumbnails,
    path: &Path,
    longest: u32,
    rect: Rect,
    corner_radius: CornerRadius,
) -> Option<String> {
    match thumbnails.get(path, longest) {
        Thumbnail::Made(texture) => {
            let size = texture.resolution_vec2();
            let scale = (rect.width() / size.x).max(rect.height() / size.y);

            // The middle of the photo, as much of it as fits, in texture coordinates.
            let uv = Rect::from_center_size(pos2(0.5, 0.5), rect.size() / (size * scale));
            Image::new(&texture)
                .uv(uv)
                .corner_radius(corner_radius)
                .paint_at(ui, rect);
            None
        }
        thumbnail => {
            ui.painter()
                .rect_filled(rect, corner_radius, ui.visuals().extreme_bg_color);
            paint(ui, thumbnail, rect)
        }
    }
}

/// `thumbnail` fit in `rect`, or a sign that it is still being made or cannot be. Returns why it
/// cannot be, if it cannot.
fn paint(ui: &Ui, thumbnail: Thumbnail, rect: Rect) -> Option<String> {
    let side = rect.width().min(rect.height());
    match thumbnail {
        Thumbnail::Made(texture) => {
            let size = texture.resolution_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            Image::new(&texture).paint_at(ui, Rect::from_center_size(rect.center(), size * scale));
            None
        }
        Thumbnail::Making => {
            let spinner = Vec2::splat((side / 3.).min(48.));
            Spinner::new().paint_at(ui, Rect::from_center_size(rect.center(), spinner));
            None
        }
        Thumbnail::Failed(error) => {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "⚠",
                FontId::proportional((side / 4.).min(48.)),
                ui.visuals().warn_fg_color,
            );
            Some(error)
        }
    }
}

/// The photo at `path`, turned the way the camera was held, and made no bigger than `longest`
/// pixels on either side.
fn thumbnail(path: &Path, longest: u32) -> Result<ColorImage, image::ImageError> {
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);

    if image.width() > longest || image.height() > longest {
        image = image.thumbnail(longest, longest);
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

        let thumbnail = thumbnail(&path, SMALL).unwrap();
        assert_eq!(thumbnail.resolution(), [SMALL as usize, SMALL as usize / 2]);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_small_photo_is_not_made_bigger() {
        let path = photo("small.png", 40, 30);

        assert_eq!(thumbnail(&path, SMALL).unwrap().resolution(), [40, 30]);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_missing_photo_is_an_error() {
        assert!(thumbnail(std::path::Path::new("there/is/no/such/photo.jpg"), SMALL).is_err());
    }
}
