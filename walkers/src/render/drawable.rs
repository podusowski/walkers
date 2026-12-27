use ecolor::Color32;
use emath::{Pos2, Rect, Vec2, pos2};

pub use crate::text::{Font, Fonts, Glyph};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: Pos2,
    pub color: Color32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// A rectangle of one color.
    pub fn rect(rect: Rect, color: Color32) -> Self {
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];

        Self {
            vertices: corners
                .into_iter()
                .map(|position| Vertex { position, color })
                .collect(),
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    /// Take another mesh into this one, moving its indices along to match.
    pub fn append(&mut self, other: &Mesh) {
        let offset = self.vertices.len() as u32;

        self.vertices.extend_from_slice(&other.vertices);
        self.indices
            .extend(other.indices.iter().map(|index| index + offset));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub points: Vec<Pos2>,

    /// In screen pixels, so it does not follow the map's scaling.
    pub width: f32,

    pub color: Color32,

    /// Alternating dash and gap lengths, starting with a dash, in screen pixels for the same
    /// reason as `width`. Empty for a solid line.
    pub dasharray: Vec<f32>,
}

/// A label, shaped and laid out with the font Walkers bundles.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    pub glyphs: Vec<Glyph>,

    /// What the glyphs are from.
    pub fonts: Fonts,

    /// Where the label's top-left corner is.
    pub origin: Pos2,

    /// How the label is turned around `origin`, in radians.
    pub angle: f32,

    /// Before turning.
    pub size: Vec2,

    pub font_size: f32,
    pub color: Color32,
    pub halo_color: Color32,

    /// How far the halo reaches out from the glyphs, in screen pixels. Zero for no halo.
    pub halo_width: f32,

    /// How far the halo's edge fades out over, in screen pixels.
    pub halo_blur: f32,
}

impl GlyphRun {
    /// The label's corners, turned with it.
    fn corners(&self) -> [Pos2; 4] {
        let (sin, cos) = self.angle.sin_cos();
        let turn = |x: f32, y: f32| self.origin + emath::vec2(x * cos - y * sin, x * sin + y * cos);
        [
            turn(0., 0.),
            turn(self.size.x, 0.),
            turn(self.size.x, self.size.y),
            turn(0., self.size.y),
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Drawable {
    Fill(Mesh),
    Lines(Vec<Line>),
    Text(Vec<GlyphRun>),
}

impl Drawable {
    /// Turned by `angle`, in radians, around the origin.
    pub(crate) fn rotated(&self, angle: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        let turn = |p: Pos2| pos2(p.x * cos - p.y * sin, p.x * sin + p.y * cos);

        match self {
            Drawable::Fill(mesh) => Drawable::Fill(Mesh {
                vertices: mesh
                    .vertices
                    .iter()
                    .map(|vertex| Vertex {
                        position: turn(vertex.position),
                        ..*vertex
                    })
                    .collect(),
                indices: mesh.indices.clone(),
            }),
            Drawable::Lines(lines) => Drawable::Lines(
                lines
                    .iter()
                    .map(|line| Line {
                        points: line.points.iter().map(|point| turn(*point)).collect(),
                        ..line.clone()
                    })
                    .collect(),
            ),
            Drawable::Text(runs) => Drawable::Text(
                runs.iter()
                    .map(|run| GlyphRun {
                        origin: turn(run.origin),
                        angle: run.angle + angle,
                        ..run.clone()
                    })
                    .collect(),
            ),
        }
    }

    /// The area it covers, with lines taken as having no width, and labels without their halos.
    pub(crate) fn bounds(&self) -> Rect {
        let mut bounds = Rect::NOTHING;
        match self {
            Drawable::Fill(mesh) => {
                for vertex in &mesh.vertices {
                    bounds.extend_with(vertex.position);
                }
            }
            Drawable::Lines(lines) => {
                for point in lines.iter().flat_map(|line| &line.points) {
                    bounds.extend_with(*point);
                }
            }
            Drawable::Text(runs) => {
                for corner in runs.iter().flat_map(GlyphRun::corners) {
                    bounds.extend_with(corner);
                }
            }
        }
        bounds
    }

    pub fn background(size: f32, color: Color32) -> Self {
        Self::Fill(Mesh::rect(
            Rect::from_min_max(pos2(0., 0.), pos2(size, size)),
            color,
        ))
    }
}
