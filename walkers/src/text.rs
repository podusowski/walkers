//! Labels shaped and laid out with fonts.

use std::{
    fmt,
    hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher, Hash, Hasher},
    num::NonZeroUsize,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use emath::{Pos2, Vec2, pos2, vec2};
use lru::LruCache;
use skrifa::{FontRef, MetadataProvider as _, instance::Size};

mod distance_field;

pub(crate) use distance_field::{DistanceField, FIELD_EM, SPREAD, distance_field};

/// A font to draw labels with.
#[derive(Clone)]
pub struct Font(Arc<FontData>);

struct FontData {
    /// Tells fonts apart where their glyphs are kept, as two may share a name or bytes.
    id: u64,
    name: String,
    bytes: Arc<dyn AsRef<[u8]> + Send + Sync>,
    shaping: harfrust::Font,
    units_per_em: f32,

    /// In font units, with y going up, so the descent is below zero.
    ascent: f32,
    descent: f32,
    line_gap: f32,
}

/// The bytes given to [`Font::new`] are not a font Walkers can read.
#[derive(Debug, thiserror::Error)]
#[error("not a font Walkers can read")]
pub struct InvalidFont;

impl Font {
    /// The font in `bytes`, which a style's layers find by `name` in their `text-font`. The bytes
    /// are those of a TrueType or OpenType file, such as `include_bytes!` or `std::fs::read`
    /// give.
    pub fn new(
        name: impl Into<String>,
        bytes: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> Result<Self, InvalidFont> {
        let bytes: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(bytes);
        let metrics = FontRef::new((*bytes).as_ref())
            .map_err(|_| InvalidFont)?
            .metrics(Size::unscaled(), skrifa::instance::LocationRef::default());
        let shaping = harfrust::Font::new(bytes.clone(), 0).ok_or(InvalidFont)?;

        Ok(Self(Arc::new(FontData {
            id: next_font_id(),
            name: name.into(),
            bytes,
            shaping,
            units_per_em: metrics.units_per_em as f32,
            ascent: metrics.ascent,
            descent: metrics.descent,
            line_gap: metrics.leading,
        })))
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// The font file's bytes.
    pub(crate) fn bytes(&self) -> &[u8] {
        (*self.0.bytes).as_ref()
    }

    pub(crate) fn id(&self) -> u64 {
        self.0.id
    }

    fn has(&self, character: char) -> bool {
        self.0
            .shaping
            .charmap()
            .map_unicode(character as u32)
            .is_some()
    }
}

fn next_font_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Font").field(&self.0.name).finish()
    }
}

impl PartialEq for Font {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Hash for Font {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id().hash(state);
    }
}

/// Fonts to draw a label with. A character is taken from the first one which has it, and lines are
/// as high as in the first.
#[derive(Clone, PartialEq, Hash)]
pub struct Fonts(Arc<[Font]>);

impl Fonts {
    pub fn new(fonts: impl IntoIterator<Item = Font>) -> Self {
        Self(fonts.into_iter().collect())
    }

    pub fn iter(&self) -> impl Iterator<Item = &Font> {
        self.0.iter()
    }

    pub fn get(&self, index: usize) -> Option<&Font> {
        self.0.get(index)
    }
}

impl fmt::Debug for Fonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.iter()).finish()
    }
}

/// One glyph of a laid out label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// Which of the label's [`Fonts`] it is from.
    pub font: u8,

    /// Its id in the font.
    pub id: u32,

    /// Where it starts on its line's baseline, from the label's top-left corner.
    pub position: Pos2,
}

/// A label shaped and laid out.
#[derive(Debug, PartialEq)]
pub(crate) struct LaidOut {
    pub size: Vec2,
    pub glyphs: Vec<Glyph>,
}

/// How many laid out labels are kept. More than a screen holds, as labels are laid out again
/// every frame.
const CACHE_SIZE: NonZeroUsize = NonZeroUsize::new(8192).expect("not zero");

/// Laid out labels, by a hash of their text, size and fonts. Those are kept as well, so that two
/// labels with the same hash are told apart.
type Cache = LruCache<u64, (String, u32, Fonts, Arc<LaidOut>)>;

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(LruCache::new(CACHE_SIZE)));

/// `text` laid out at `font_size` with `fonts`: lines split on `\n`, each centred on the others.
/// Nothing wraps.
pub(crate) fn lay_out(text: &str, font_size: f32, fonts: &Fonts) -> Arc<LaidOut> {
    let size_bits = font_size.to_bits();
    // A fixed hasher, so that a hash means the same on every call.
    let key = BuildHasherDefault::<DefaultHasher>::default().hash_one((text, size_bits, fonts));

    let Ok(mut cache) = CACHE.lock() else {
        return Arc::new(lay_out_uncached(text, font_size, fonts));
    };

    if let Some((cached_text, cached_size, cached_fonts, laid_out)) = cache.get(&key)
        && cached_text == text
        && *cached_size == size_bits
        && cached_fonts == fonts
    {
        return laid_out.clone();
    }

    let laid_out = Arc::new(lay_out_uncached(text, font_size, fonts));
    cache.put(
        key,
        (text.to_owned(), size_bits, fonts.clone(), laid_out.clone()),
    );
    laid_out
}

fn lay_out_uncached(text: &str, font_size: f32, fonts: &Fonts) -> LaidOut {
    let Some(font) = fonts.get(0) else {
        return LaidOut {
            size: Vec2::ZERO,
            glyphs: Vec::new(),
        };
    };
    let font = &font.0;
    let scale = font_size / font.units_per_em;
    let row_height = (font.ascent - font.descent + font.line_gap) * scale;

    let lines: Vec<(Vec<Glyph>, f32)> = text
        .split('\n')
        .map(|line| shape(line, font_size, fonts))
        .collect();
    let width = lines.iter().map(|(_, width)| *width).fold(0., f32::max);

    let mut glyphs = Vec::new();
    for (row, (line, line_width)) in lines.iter().enumerate() {
        let shift = vec2(
            (width - line_width) / 2.,
            row as f32 * row_height + font.ascent * scale,
        );
        glyphs.extend(line.iter().map(|glyph| Glyph {
            position: glyph.position + shift,
            ..*glyph
        }));
    }

    LaidOut {
        size: vec2(width, row_height * lines.len() as f32),
        glyphs,
    }
}

/// One line's glyphs, from where it starts on its baseline, and how wide it is.
fn shape(line: &str, font_size: f32, fonts: &Fonts) -> (Vec<Glyph>, f32) {
    let mut x = 0.;
    let mut glyphs = Vec::new();

    for (index, piece) in pieces_by_font(line, fonts) {
        let Some(font) = fonts.get(index) else {
            continue;
        };
        let font = &font.0;
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(piece);
        buffer.guess_segment_properties();

        let shaper = harfrust::ShaperFont::new(&font.shaping);
        if let Err(error) = harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::new()) {
            log::warn!("Could not shape {piece:?}: {error}");
            continue;
        }

        let scale = font_size / font.units_per_em;
        for (info, position) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            glyphs.push(Glyph {
                font: index as u8,
                id: info.glyph_id,
                // The font's y goes up, the screen's down.
                position: pos2(
                    x + position.x_offset as f32 * scale,
                    -(position.y_offset as f32) * scale,
                ),
            });
            x += position.x_advance as f32 * scale;
        }
    }

    (glyphs, x)
}

/// `line` cut where the font it is drawn with changes, with which of `fonts` each piece is in. A
/// character no font has stays in the font before it, to be drawn as that font's missing glyph.
fn pieces_by_font<'a>(line: &'a str, fonts: &Fonts) -> Vec<(usize, &'a str)> {
    let mut pieces: Vec<(usize, &str)> = Vec::new();
    let mut start = 0;
    let mut current = None;

    for (index, character) in line.char_indices() {
        // A glyph tells its font by a byte, so fonts past 256 are never used.
        let found = fonts.iter().take(256).position(|font| font.has(character));
        let font = match (current, found) {
            // Such as an accent, or what joins and tints emoji, which belong with what comes
            // before them, whichever font has them.
            (Some(current), _) if belongs_to_previous(character) => current,
            (_, Some(found)) => found,
            (Some(current), None) => current,
            (None, None) => 0,
        };

        if let Some(previous) = current
            && previous != font
        {
            pieces.push((previous, &line[start..index]));
            start = index;
        }
        current = Some(font);
    }

    if let Some(current) = current {
        pieces.push((current, &line[start..]));
    }
    pieces
}

/// Whether `character` changes the one before it, rather than standing on its own.
fn belongs_to_previous(character: char) -> bool {
    matches!(character,
        '\u{0300}'..='\u{036F}' // Combining diacritical marks.
        | '\u{1AB0}'..='\u{1AFF}'
        | '\u{1DC0}'..='\u{1DFF}'
        | '\u{200C}'..='\u{200D}' // Joiners.
        | '\u{20D0}'..='\u{20FF}' // Marks for symbols, such as a keycap.
        | '\u{FE00}'..='\u{FE0F}' // Variation selectors, such as one asking for an emoji.
        | '\u{FE20}'..='\u{FE2F}'
        | '\u{1F3FB}'..='\u{1F3FF}' // Skin tones.
        | '\u{E0020}'..='\u{E007F}' // Tags, as in flags of regions.
        | '\u{E0100}'..='\u{E01EF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::DEFAULT_FONTS;

    /// With the style's default fonts.
    fn lay_out(text: &str, font_size: f32) -> Arc<LaidOut> {
        super::lay_out(text, font_size, &DEFAULT_FONTS)
    }

    fn pieces_by_font(line: &str) -> Vec<(usize, &str)> {
        super::pieces_by_font(line, &DEFAULT_FONTS)
    }

    fn hack() -> Font {
        Font::new("Hack", epaint_default_fonts::HACK_REGULAR).unwrap()
    }

    fn width(text: &str) -> f32 {
        lay_out(text, 12.).size.x
    }

    #[test]
    fn a_longer_text_is_wider() {
        assert!(width("Wrocław") > width("Wro"));
        assert!(width("Wro") > 0.);
    }

    #[test]
    fn the_size_follows_the_font_size() {
        let small = lay_out("Odra", 12.).size;
        let big = lay_out("Odra", 24.).size;
        assert!((big - small * 2.).length() < 0.01, "{small:?} and {big:?}");
    }

    /// Kerning comes from shaping. Adding up the letters' own widths would miss it.
    #[test]
    fn letters_which_fit_into_each_other_are_pulled_together() {
        assert!(width("AV") < width("A") + width("V"));
    }

    #[test]
    fn lines_are_centred_on_each_other() {
        let lines = ["Wzgórze Partyzantów", "52 m"];
        let laid_out = lay_out(&lines.join("\n"), 12.);

        assert_eq!(laid_out.size.x, width(lines[0]));
        assert_eq!(laid_out.size.y, lay_out(lines[0], 12.).size.y * 2.);

        // The first glyph of each line starts halfway into what the line leaves of the width.
        let first_glyphs = [0, lay_out(lines[0], 12.).glyphs.len()];
        for (line, first) in lines.iter().zip(first_glyphs) {
            let expected = (laid_out.size.x - width(line)) / 2.;
            let x = laid_out.glyphs[first].position.x;
            assert!(
                (x - expected).abs() < 0.01,
                "{line}: {x} instead of {expected}"
            );
        }
    }

    #[test]
    fn glyphs_sit_on_the_baseline_of_their_line() {
        let laid_out = lay_out("a\nb", 12.);
        let [first, second] = [laid_out.glyphs[0], laid_out.glyphs[1]];
        let row_height = laid_out.size.y / 2.;

        // The baseline is below the middle of its row, as letters reach higher than they hang.
        assert!(first.position.y > row_height / 2. && first.position.y < row_height);
        assert!((second.position.y - first.position.y - row_height).abs() < 0.01);
    }

    #[test]
    fn an_empty_text_takes_one_empty_line() {
        let laid_out = lay_out("", 12.);
        assert!(laid_out.glyphs.is_empty());
        assert_eq!(laid_out.size.x, 0.);
        assert_eq!(laid_out.size.y, lay_out("a", 12.).size.y);
    }

    #[test]
    fn a_character_missing_from_ubuntu_comes_from_the_next_font() {
        let laid_out = lay_out("Szczyt ⭐ 1603", 12.);
        let fonts: Vec<u8> = laid_out.glyphs.iter().map(|glyph| glyph.font).collect();

        assert_eq!(
            fonts.iter().filter(|&&font| font != 0).count(),
            1,
            "{fonts:?}"
        );
        assert_eq!(fonts[7], 1);
        assert!(laid_out.glyphs[7].id != 0);
    }

    #[test]
    fn a_line_is_cut_into_pieces_where_its_font_changes() {
        assert_eq!(pieces_by_font("ab"), [(0, "ab")]);
        assert_eq!(pieces_by_font("a⭐b"), [(0, "a"), (1, "⭐"), (0, "b")]);
        assert_eq!(pieces_by_font(""), []);
    }

    /// The variation selector asks for the star to be drawn as an emoji, and has to be shaped with
    /// it.
    #[test]
    fn what_changes_a_character_stays_with_it() {
        assert_eq!(pieces_by_font("⭐\u{FE0F}a"), [(1, "⭐\u{FE0F}"), (0, "a")]);
        assert_eq!(pieces_by_font("e\u{0301}"), [(0, "e\u{0301}")]);
    }

    /// Hack is monospaced, so an "i" is as wide as an "m" in it, unlike in Ubuntu.
    #[test]
    fn a_label_is_laid_out_with_the_fonts_it_is_given() {
        let fonts = Fonts::new([hack()]);
        let width = |text| super::lay_out(text, 12., &fonts).size.x;

        assert!((width("iiii") - width("mmmm")).abs() < 0.01);
        assert!(super::lay_out("i", 12., &fonts).glyphs[0].font == 0);
    }

    /// Hack has no star.
    #[test]
    fn a_character_no_font_has_is_the_first_fonts_missing_glyph() {
        let star = super::lay_out("⭐", 12., &Fonts::new([hack()])).glyphs[0];
        assert_eq!((star.font, star.id), (0, 0));
    }

    #[test]
    fn a_label_without_fonts_has_no_glyphs() {
        assert!(
            super::lay_out("Ślęża", 12., &Fonts::new([]))
                .glyphs
                .is_empty()
        );
    }

    #[test]
    fn bytes_which_are_not_a_font_are_refused() {
        assert!(Font::new("Nothing", b"not a font".as_slice()).is_err());
    }

    #[test]
    fn a_label_is_laid_out_again_with_other_fonts() {
        let with_default = lay_out("Ostrów Tumski", 13.);
        let with_hack = super::lay_out("Ostrów Tumski", 13., &Fonts::new([hack()]));
        assert!(!Arc::ptr_eq(&with_default, &with_hack));
        assert_ne!(with_default.size, with_hack.size);
    }

    #[test]
    fn a_label_is_laid_out_once() {
        let first = lay_out("Ostrów Tumski", 13.);
        let second = lay_out("Ostrów Tumski", 13.);
        assert!(Arc::ptr_eq(&first, &second));

        let other_size = lay_out("Ostrów Tumski", 14.);
        assert!(!Arc::ptr_eq(&first, &other_size));
    }
}
