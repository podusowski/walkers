//! Glyphs as distance fields: each pixel says how far it is from the glyph's outline.

use emath::{Pos2, Vec2, pos2, vec2};
use skrifa::{
    FontRef, GlyphId, MetadataProvider as _,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};

use super::Font;

/// The size glyphs are drawn at in their fields, in pixels per em.
pub(crate) const FIELD_EM: f32 = 24.0;

/// How far from a glyph's outline its field reaches, in field pixels.
pub(crate) const SPREAD: f32 = 8.0;

/// A glyph's distance field, drawn at [`FIELD_EM`].
#[derive(Debug)]
pub(crate) struct DistanceField {
    pub width: u32,
    pub height: u32,

    /// From where the glyph starts on its baseline to the field's top-left corner, in field
    /// pixels.
    pub offset: Vec2,

    /// Row by row. 128 on the outline, more inside and less outside. 0 and 255 are [`SPREAD`]
    /// away from it.
    pub pixels: Vec<u8>,
}

/// The field of glyph `id` of `font`. `None` for a glyph with nothing to draw, such as a space.
pub(crate) fn distance_field(font: &Font, id: u32) -> Option<DistanceField> {
    let outline = FontRef::new(font.bytes())
        .ok()?
        .outline_glyphs()
        .get(GlyphId::new(id))?;
    let mut pen = Flattening::default();
    outline
        .draw(
            DrawSettings::unhinted(Size::new(FIELD_EM), LocationRef::default()),
            &mut pen,
        )
        .ok()?;
    pen.finish_contour();
    from_segments(&pen.segments)
}

fn from_segments(segments: &[(Pos2, Pos2)]) -> Option<DistanceField> {
    if segments.is_empty() {
        return None;
    }

    let mut bounds = emath::Rect::NOTHING;
    for &(a, b) in segments {
        bounds.extend_with(a);
        bounds.extend_with(b);
    }

    let origin = (bounds.min - Vec2::splat(SPREAD)).floor();
    let width = (bounds.max.x + SPREAD - origin.x).ceil() as u32;
    let height = (bounds.max.y + SPREAD - origin.y).ceil() as u32;

    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            // The middle of the pixel.
            let point = origin + vec2(x as f32 + 0.5, y as f32 + 0.5);
            let distance = signed_distance(point, segments);
            let value = (0.5 - distance / (2. * SPREAD)).clamp(0., 1.);
            pixels.push((value * 255.).round() as u8);
        }
    }

    Some(DistanceField {
        width,
        height,
        offset: origin.to_vec2(),
        pixels,
    })
}

/// How far `point` is from the nearest segment, below zero inside the outline. Inside is where
/// the outline winds around the point, as fonts fill by the non-zero rule.
fn signed_distance(point: Pos2, segments: &[(Pos2, Pos2)]) -> f32 {
    let mut distance = f32::MAX;
    let mut winding = 0;

    for &(a, b) in segments {
        distance = distance.min(distance_to_segment(point, a, b));

        // Which side of the segment the point is on, for those crossing its row.
        let side = (b.x - a.x) * (point.y - a.y) - (point.x - a.x) * (b.y - a.y);
        if a.y <= point.y && b.y > point.y && side > 0. {
            winding += 1;
        } else if b.y <= point.y && a.y > point.y && side < 0. {
            winding -= 1;
        }
    }

    if winding == 0 { distance } else { -distance }
}

fn distance_to_segment(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let along = b - a;
    let length_sq = along.length_sq();
    let t = if length_sq > 0. {
        ((point - a).dot(along) / length_sq).clamp(0., 1.)
    } else {
        0.
    };
    (a + along * t).distance(point)
}

/// How many straight pieces a curve is cut into.
const CURVE_STEPS: usize = 8;

/// A glyph's outline as straight segments, with y going down.
#[derive(Default)]
struct Flattening {
    segments: Vec<(Pos2, Pos2)>,
    start: Option<Pos2>,
    current: Pos2,
}

impl Flattening {
    fn to(&mut self, point: Pos2) {
        if point != self.current {
            self.segments.push((self.current, point));
        }
        self.current = point;
    }

    /// Back to where the contour started, as fonts do not always say so.
    fn finish_contour(&mut self) {
        if let Some(start) = self.start.take() {
            self.to(start);
        }
    }
}

impl OutlinePen for Flattening {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish_contour();
        self.current = pos2(x, -y);
        self.start = Some(self.current);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.to(pos2(x, -y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.current, pos2(cx0, -cy0), pos2(x, -y));
        for step in 1..=CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            let u = 1. - t;
            self.to(pos2(
                u * u * p0.x + 2. * u * t * p1.x + t * t * p2.x,
                u * u * p0.y + 2. * u * t * p1.y + t * t * p2.y,
            ));
        }
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.current, pos2(cx0, -cy0), pos2(cx1, -cy1), pos2(x, -y));
        for step in 1..=CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            let u = 1. - t;
            let (a, b, c, d) = (u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t);
            self.to(pos2(
                a * p0.x + b * p1.x + c * p2.x + d * p3.x,
                a * p0.y + b * p1.y + c * p2.y + d * p3.y,
            ));
        }
    }

    fn close(&mut self) {
        self.finish_contour();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field of the first glyph of `text`, with the style's default fonts.
    fn field_of(text: &str) -> Option<DistanceField> {
        let fonts = &crate::style::DEFAULT_FONTS;
        let glyph = crate::text::lay_out(text, 12., &fonts).glyphs[0];
        distance_field(fonts.get(glyph.font as usize)?, glyph.id)
    }

    /// A square from (0, 0) to (10, 10).
    fn square() -> Vec<(Pos2, Pos2)> {
        let corners = [pos2(0., 0.), pos2(10., 0.), pos2(10., 10.), pos2(0., 10.)];
        (0..4).map(|i| (corners[i], corners[(i + 1) % 4])).collect()
    }

    /// The field's value at `point`, which is in the same pixels as the outline.
    fn value_at(field: &DistanceField, point: Pos2) -> u8 {
        let pixel = point - field.offset;
        field.pixels[pixel.y as usize * field.width as usize + pixel.x as usize]
    }

    #[test]
    fn values_follow_the_distance_from_the_outline() {
        let field = from_segments(&square()).unwrap();

        // It reaches the spread around the outline.
        assert_eq!(field.offset, vec2(-SPREAD, -SPREAD));
        assert_eq!(field.width as f32, 10. + 2. * SPREAD);
        assert_eq!(field.height as f32, 10. + 2. * SPREAD);

        // Half a pixel off the left edge, inside and outside, and in the middle, five pixels in.
        let inside = value_at(&field, pos2(0.5, 5.5));
        let outside = value_at(&field, pos2(-0.5, 5.5));
        let middle = value_at(&field, pos2(5.5, 5.5));
        let step = 255. / (2. * SPREAD);

        assert!(
            (inside as f32 - (127.5 + step * 0.5)).abs() <= 1.,
            "{inside}"
        );
        assert!(
            (outside as f32 - (127.5 - step * 0.5)).abs() <= 1.,
            "{outside}"
        );
        assert!(
            (middle as f32 - (127.5 + step * 4.5)).abs() <= 1.,
            "{middle}"
        );

        // The corner of the field is as far out as it reaches.
        assert_eq!(field.pixels[0], 0);
    }

    /// An "o" is an outer contour with an inner one going round the other way.
    #[test]
    fn a_hole_is_outside() {
        let mut segments = square();
        let hole = [pos2(3., 3.), pos2(3., 7.), pos2(7., 7.), pos2(7., 3.)];
        segments.extend((0..4).map(|i| (hole[i], hole[(i + 1) % 4])));
        let field = from_segments(&segments).unwrap();

        assert!(value_at(&field, pos2(5.5, 5.5)) < 128);
        assert!(value_at(&field, pos2(1.5, 5.5)) > 128);
    }

    #[test]
    fn a_letter_is_inside_at_its_stem_and_sits_above_the_baseline() {
        let field = field_of("l").unwrap();

        let middle_row = field.height as usize / 2 * field.width as usize;
        let row = &field.pixels[middle_row..middle_row + field.width as usize];
        assert!(row.iter().any(|&value| value > 128), "{row:?}");
        // The field reaches at least the spread past the outline, so its edges are nearly empty.
        assert!(row[0] < 16, "{}", row[0]);
        assert!(row[row.len() - 1] < 16, "{}", row[row.len() - 1]);

        // The field starts above the baseline, and an "l" does not reach below it by more than
        // the spread.
        assert!(field.offset.y < -SPREAD);
        assert!(field.offset.y + field.height as f32 <= SPREAD + 1.);
    }

    /// The "o" is made of curves, and has a hole.
    #[test]
    fn only_a_glyph_with_an_outline_has_a_field() {
        assert!(field_of(" ").is_none());

        let o = field_of("o").unwrap();
        let middle_row = o.height as usize / 2 * o.width as usize;
        let row = &o.pixels[middle_row..middle_row + o.width as usize];
        assert!(row[row.len() / 2] < 128, "{row:?}");
        assert!(
            row.iter().filter(|&&value| value > 128).count() > 2,
            "{row:?}"
        );
    }
}
