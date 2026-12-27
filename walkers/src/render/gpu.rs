use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Weak};

use egui_wgpu::wgpu;
use egui_wgpu::wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, Device, RenderPipeline,
    ShaderModuleDescriptor, ShaderSource, ShaderStages, TextureFormat,
    util::{BufferInitDescriptor, DeviceExt as _},
};
use emath::{Pos2, Rect, TSTransform, Vec2, vec2};

use crate::render::atlas::{ATLAS_SIZE, Atlas, Slot};
use crate::render::drawable::GlyphRun;
use crate::text::{FIELD_EM, Font, Glyph, SPREAD};
use crate::{Drawable, Line};

/// What the shader needs to put a tile's vertices on the screen.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    scale: [f32; 2],
    offset: [f32; 2],
    viewport_origin: [f32; 2],
    viewport_size: [f32; 2],
    transparency: f32,

    /// A uniform buffer is bound in 16 byte chunks, so the struct has to fill whole ones.
    _padding: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FillVertex {
    position: [f32; 2],
    color: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineVertex {
    /// Where on the line this is, in tile coordinates.
    position: [f32; 2],

    /// How far to push it sideways once it is on the screen.
    extrude: [f32; 2],

    /// How far from the middle of the line it is, on the screen, positive on the left. Pushed
    /// out to a miter, a vertex is further away than this, so it is not just `extrude`'s length.
    offset: f32,

    color: [u8; 4],

    /// How far along the line this is, in tile coordinates, for the shader to find the dashes.
    along: f32,

    dasharray: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphVertex {
    /// In tile coordinates, which for labels are points on the screen.
    position: [f32; 2],

    /// Where in the label this is, before turning, in field pixels.
    field: [f32; 2],

    /// Of the text, or of its halo.
    color: [u8; 4],

    /// How many screen pixels one unit of the field's value is, where the edge is, in screen
    /// pixels out from the glyph's outline, 1 for the text or 0 for its halo, and how far the
    /// halo's edge fades out over, in screen pixels.
    params: [f32; 4],

    /// Up to three glyphs whose fields this quad reads: where each field is in the atlas, as its
    /// corners in atlas pixels...
    slots: [[f32; 4]; 3],

    /// ...and what to add to `field` to get there.
    shifts: [[f32; 2]; 3],
}

/// Where a slot's field is for the shader to read, and what to add to a point of the label to find
/// it there. A field in no slot is never read.
fn atlas_place(field: Option<&GlyphField>) -> ([f32; 4], [f32; 2]) {
    match field {
        Some(field) => {
            let max = field.slot_position + field.size;
            let shift = field.slot_position - field.origin;
            (
                [field.slot_position.x, field.slot_position.y, max.x, max.y],
                [shift.x, shift.y],
            )
        }
        None => ([1., 1., 0., 0.], [0., 0.]),
    }
}

/// A glyph's field, placed in its label. In field pixels, which are the same size for all glyphs
/// of a label.
struct GlyphField {
    /// Of the field's top-left corner, from the label's.
    origin: Vec2,
    size: Vec2,
    slot_position: Vec2,
    baseline: f32,
}

impl GlyphField {
    /// Where the outline is across, without the spread around it.
    fn outline_x(&self) -> (f32, f32) {
        (self.origin.x + SPREAD, self.origin.x + self.size.x - SPREAD)
    }
}

/// How far the text's edge is pushed out, in screen pixels. Thin strokes look faint otherwise.
const EMBOLDEN: f32 = 0.2;

/// Turn labels into quads: first those of every halo, then those of the text, so that no halo
/// covers any text. `slot` says where a glyph is in the atlas.
///
/// Text is one quad per glyph. A halo reaches further, and the quads of neighbouring glyphs would
/// overlap, so a see-through halo would be drawn twice there. So each line of a halo is cut into
/// quads which do not overlap, each reading its own glyph's field and its neighbours'.
fn glyph_vertices(
    runs: &[GlyphRun],
    slot: impl Fn(&GlyphRun, &Glyph) -> Option<Slot>,
) -> (Vec<GlyphVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // Each run's glyphs, in field pixels, which are the same size for all glyphs of a run.
    let fields: Vec<Vec<GlyphField>> = runs
        .iter()
        .map(|run| {
            let scale = run.font_size / FIELD_EM;
            run.glyphs
                .iter()
                .filter_map(|glyph| {
                    let slot = slot(run, glyph)?;
                    Some(GlyphField {
                        origin: glyph.position.to_vec2() / scale + slot.offset,
                        size: vec2(slot.size[0] as f32, slot.size[1] as f32),
                        slot_position: vec2(slot.position[0] as f32, slot.position[1] as f32),
                        baseline: glyph.position.y,
                    })
                })
                .collect()
        })
        .collect();

    for text in [false, true] {
        for (run, fields) in runs.iter().zip(&fields) {
            let has_halo = run.halo_width > 0. && run.halo_color.a() > 0;
            if !text && !has_halo {
                continue;
            }

            // Field pixels to screen pixels.
            let scale = run.font_size / FIELD_EM;

            // The field goes no further than its spread, and an edge reaching past it would be
            // cut off square at the quad's edge. The half pixel is where the edge fades.
            let reach = SPREAD * scale - 0.5;
            let embolden = EMBOLDEN.min(reach);
            let halo_width = run.halo_width.min(reach - embolden);
            // A blur fades out as far past the halo's edge as inside it.
            let halo_blur = run
                .halo_blur
                .clamp(0., 2. * (reach - embolden - halo_width));
            let (color, params) = if text {
                (run.color, [2. * SPREAD * scale, embolden, 1., 0.])
            } else {
                let edge = embolden + halo_width;
                (run.halo_color, [2. * SPREAD * scale, edge, 0., halo_blur])
            };

            let (sin, cos) = run.angle.sin_cos();
            let turn = |point: Vec2| {
                run.origin + vec2(point.x * cos - point.y * sin, point.x * sin + point.y * cos)
            };

            // A rectangle of the label, in field pixels, reading `fields`.
            let mut quad = |min: Vec2, max: Vec2, fields: [Option<&GlyphField>; 3]| {
                let places = fields.map(atlas_place);
                let first = vertices.len() as u32;
                for corner in [min, vec2(max.x, min.y), max, vec2(min.x, max.y)] {
                    let position = turn(corner * scale);
                    vertices.push(GlyphVertex {
                        position: [position.x, position.y],
                        field: [corner.x, corner.y],
                        color: color.to_array(),
                        params,
                        slots: places.map(|(slot, _)| slot),
                        shifts: places.map(|(_, shift)| shift),
                    });
                }
                indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
            };

            if text {
                for field in fields {
                    quad(
                        field.origin,
                        field.origin + field.size,
                        [Some(field), None, None],
                    );
                }
                continue;
            }

            for line in fields.chunk_by(|a, b| (a.baseline - b.baseline).abs() < run.font_size / 2.)
            {
                let top = line
                    .iter()
                    .map(|field| field.origin.y)
                    .fold(f32::MAX, f32::min);
                let bottom = line
                    .iter()
                    .map(|field| field.origin.y + field.size.y)
                    .fold(f32::MIN, f32::max);

                // Left to right, as each glyph's neighbours are those on either side of it.
                let mut line: Vec<&GlyphField> = line.iter().collect();
                line.sort_by(|a, b| {
                    let centre = |field: &GlyphField| field.outline_x().0 + field.outline_x().1;
                    centre(a).total_cmp(&centre(b))
                });

                // Halfway between one glyph's outline and the next one's.
                let between =
                    |a: &GlyphField, b: &GlyphField| (a.outline_x().1 + b.outline_x().0) / 2.;

                for (index, field) in line.iter().enumerate() {
                    let before = index.checked_sub(1).map(|before| line[before]);
                    let after = line.get(index + 1).copied();

                    let mut left = field.origin.x;
                    let mut right = field.origin.x + field.size.x;
                    if let Some(before) = before {
                        left = left.max(between(before, field));
                    }
                    if let Some(after) = after {
                        right = right.min(between(field, after));
                    }
                    if left < right {
                        quad(
                            vec2(left, top),
                            vec2(right, bottom),
                            [Some(field), before, after],
                        );
                    }
                }
            }
        }
    }

    (vertices, indices)
}

/// Which glyph it is in the atlas: its font and its id in that font.
fn atlas_key<'a>(run: &'a GlyphRun, glyph: &Glyph) -> Option<(u64, &'a Font)> {
    let font = run.fonts.get(glyph.font.into())?;
    Some((font.id() << 32 | u64::from(glyph.id), font))
}

/// How far past its real edge a line is drawn, so that the edge can be faded rather than
/// ending on a hard pixel.
const FEATHER: f32 = 0.5;

/// Dashes are worked out on the screen, so that they keep their length when a tile is
/// stretched. A pattern is passed to the shader whole, so it has to fit a fixed size.
fn dasharray_of(line: &Line) -> [f32; 4] {
    let mut pattern = line.dasharray.clone();

    // An odd pattern is repeated to make it even, like in SVG, otherwise its dashes and gaps
    // would swap on every repetition.
    if pattern.len() % 2 == 1 {
        pattern.extend_from_within(..);
    }

    if pattern.len() > 4 {
        log::warn!("Dash patterns longer than 4 are not supported, drawing a solid line.");
        return [0.; 4];
    }

    let mut packed = [0.; 4];
    packed[..pattern.len()].copy_from_slice(&pattern);
    packed
}

/// How far the point of a bend may reach, in half widths of the line, before it is cut off.
const MITER_LIMIT: f32 = 2.;

/// How the ends of two segments meeting at a bend are pushed out, on the left and on the right.
struct Join {
    before: [Vec2; 2],
    after: [Vec2; 2],

    /// The side whose point is cut off, leaving a wedge between the two segments to fill.
    cut: Option<usize>,
}

/// Where a segment going `from` one direction meets one going `to` the next, both of them
/// unit vectors. Each end is pushed out `half` the line's width.
fn join(from: Vec2, to: Vec2, half: f32, shortest: f32) -> Join {
    let (from_left, to_left) = (from.rot90() * half, to.rot90() * half);
    let separate = Join {
        before: [from_left, -from_left],
        after: [to_left, -to_left],
        cut: None,
    };

    let bisector = (from.rot90() + to.rot90()).normalized();
    let cos = bisector.dot(from.rot90());

    // Doubling back, or reaching past a whole segment, the inside of the bend would fold over
    // and the segments would cross. Overlapping there is the lesser evil.
    if cos.is_nan() || cos <= 0. || half * (1. / (cos * cos) - 1.).sqrt() > shortest {
        return separate;
    }

    let miter = bisector * half / cos;
    if 1. / cos <= MITER_LIMIT {
        return Join {
            before: [miter, -miter],
            after: [miter, -miter],
            cut: None,
        };
    }

    // The inside is the side the line turns towards, and the outside is cut off.
    if from.rot90().dot(to) > 0. {
        Join {
            before: [miter, -from_left],
            after: [miter, -to_left],
            cut: Some(1),
        }
    } else {
        Join {
            before: [from_left, -miter],
            after: [to_left, -miter],
            cut: Some(0),
        }
    }
}

/// Turn a run of lines into triangles. Segments meet along the bisector of each bend, so that
/// a translucent line is not drawn twice over there, and sharp bends are cut off. Ends are
/// square, without caps.
fn line_vertices(run: &[Line]) -> (Vec<LineVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for line in run {
        let dasharray = dasharray_of(line);

        // Half a pixel wider than asked for, on each side, so that the fragment shader has
        // somewhere to fade out. What the line is really meant to be is worked back out from
        // this in the shader.
        let half = line.width / 2. + FEATHER;

        let mut points = line.points.clone();
        points.dedup();
        let segments: Vec<(Pos2, Pos2, f32)> = points
            .windows(2)
            .map(|pair| (pair[0], pair[1], (pair[1] - pair[0]).length()))
            .collect();
        // An outline ends where it starts, so its last segment bends into its first.
        let closed = segments.len() > 2 && points.first() == points.last();
        let bends = if closed {
            segments.len()
        } else {
            segments.len().saturating_sub(1)
        };

        // The bend after each segment, but the last one of a line which is not closed.
        let joins: Vec<Join> = (0..bends)
            .map(|index| {
                let (from, bend, before) = segments[index];
                let (_, to, after) = segments[(index + 1) % segments.len()];
                join(
                    (bend - from) / before,
                    (to - bend) / after,
                    half,
                    before.min(after),
                )
            })
            .collect();
        let first_corner = vertices.len() as u32;

        let mut travelled = 0.;
        for (index, &(from, to, length)) in segments.iter().enumerate() {
            let left = ((to - from) / length).rot90() * half;
            let square = [left, -left];
            let previous_join = match index.checked_sub(1) {
                Some(previous) => joins.get(previous),
                None if closed => joins.last(),
                None => None,
            };
            let start = previous_join.map_or(square, |join| join.after);
            let end = joins.get(index).map_or(square, |join| join.before);
            let corner = vertices.len() as u32;

            for (position, along, extrude, offset) in [
                (from, travelled, start[0], half),
                (from, travelled, start[1], -half),
                (to, travelled + length, end[0], half),
                (to, travelled + length, end[1], -half),
            ] {
                vertices.push(LineVertex {
                    position: [position.x, position.y],
                    extrude: [extrude.x, extrude.y],
                    offset,
                    color: line.color.to_array(),
                    along,
                    dasharray,
                });
            }

            indices.extend([
                corner,
                corner + 1,
                corner + 2,
                corner + 2,
                corner + 1,
                corner + 3,
            ]);

            // The wedge between the end of the previous segment and the start of this one,
            // where the outside of the bend is cut off.
            if let Some(cut) = index
                .checked_sub(1)
                .and_then(|previous| joins[previous].cut)
            {
                let previous = corner - 4;
                let inside = 1 - cut as u32;
                indices.extend([
                    previous + 2 + inside,
                    previous + 2 + cut as u32,
                    corner + cut as u32,
                ]);
            }

            travelled += length;
        }

        // The wedge where a closed line's last segment meets its first.
        if closed && let Some(cut) = joins.last().and_then(|join| join.cut) {
            let previous = vertices.len() as u32 - 4;
            let inside = 1 - cut as u32;
            indices.extend([
                previous + 2 + inside,
                previous + 2 + cut as u32,
                first_corner + cut as u32,
            ]);
        }
    }

    (vertices, indices)
}

/// Number of frames after which a mesh is freed.
const FORGET_AFTER: u64 = 120;

/// What is uploaded for which drawable, and when it is let go of. Apart from the GPU, so that it
/// can be tested without one.
struct Uploads<T> {
    /// By the address of the drawables and the index of the one among them.
    entries: HashMap<(usize, usize), Entry<T>>,

    /// Counted here rather than taken from egui, which numbers the frames of each viewport on
    /// their own.
    frame: u64,

    /// The frame of egui's which `frame` was last counted for.
    seen: Option<u64>,
}

struct Entry<T> {
    /// Keeps the address used as the key from being given to other drawables, without keeping
    /// the drawables themselves.
    owner: Weak<Vec<Drawable>>,
    last_drawn: u64,
    uploaded: T,
}

impl<T> Uploads<T> {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            frame: 0,
            seen: None,
        }
    }

    /// To be called before anything is drawn in `egui_frame`, any number of times. Lets go of
    /// what has not been drawn for a while, and right away of what nobody holds anymore, as
    /// otherwise drawables made anew every frame would pile up.
    fn begin_frame(&mut self, egui_frame: u64) {
        if self.seen.replace(egui_frame) == Some(egui_frame) {
            return;
        }

        self.frame += 1;
        let frame = self.frame;
        self.entries.retain(|_, entry| {
            entry.owner.strong_count() > 0 && frame - entry.last_drawn < FORGET_AFTER
        });
    }

    /// What is uploaded for that drawable, made with `upload` unless it is there already. Says
    /// that it is still wanted.
    fn wanted(
        &mut self,
        drawables: &Arc<Vec<Drawable>>,
        index: usize,
        upload: impl FnOnce() -> T,
    ) -> &T {
        let entry = self
            .entries
            .entry(key_of(drawables, index))
            .or_insert_with(|| Entry {
                owner: Arc::downgrade(drawables),
                last_drawn: self.frame,
                uploaded: upload(),
            });
        entry.last_drawn = self.frame;
        &entry.uploaded
    }

    fn forget(&mut self, drawables: &Arc<Vec<Drawable>>, index: usize) {
        self.entries.remove(&key_of(drawables, index));
    }

    fn get(&self, drawables: &Arc<Vec<Drawable>>, index: usize) -> Option<&T> {
        self.entries
            .get(&key_of(drawables, index))
            .map(|entry| &entry.uploaded)
    }
}

fn key_of(drawables: &Arc<Vec<Drawable>>, index: usize) -> (usize, usize) {
    (Arc::as_ptr(drawables) as usize, index)
}

/// Which pipeline draws a piece of geometry.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Fill,
    Lines,
    Glyphs,
}

/// One drawable's buffers, kept between frames.
struct Uploaded {
    kind: Kind,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    indices_count: u32,

    /// For glyphs, the [`Atlas::generation`] their slots are from.
    atlas_generation: Option<u64>,
}

/// The texture glyphs' distance fields are kept in, and what is in it.
struct GlyphAtlas {
    atlas: Atlas,
    texture: wgpu::Texture,
    bind_group: BindGroup,
}

impl GlyphAtlas {
    fn new(device: &Device, layout: &BindGroupLayout) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("walkers glyphs"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("walkers glyphs"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("walkers glyphs"),
            layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        Self {
            atlas: Atlas::default(),
            texture,
            bind_group,
        }
    }

    /// The labels' vertices and indices, with their glyphs put into the atlas first.
    fn vertices(
        &mut self,
        queue: &wgpu::Queue,
        runs: &[GlyphRun],
        frame: u64,
    ) -> (Vec<GlyphVertex>, Vec<u32>) {
        let fonts: BTreeMap<u64, &Font> = runs
            .iter()
            .flat_map(|run| run.glyphs.iter().filter_map(|glyph| atlas_key(run, glyph)))
            .collect();
        let keys: Vec<u64> = fonts.keys().copied().collect();

        let field = |key: u64| {
            let font = fonts.get(&key)?;
            crate::text::distance_field(font, key as u32)
        };
        let texture = &self.texture;
        self.atlas.insert(&keys, frame, field, |field, slot| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: slot.position[0],
                        y: slot.position[1],
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &field.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(field.width),
                    rows_per_image: Some(field.height),
                },
                wgpu::Extent3d {
                    width: field.width,
                    height: field.height,
                    depth_or_array_layers: 1,
                },
            );
        });

        glyph_vertices(runs, |run, glyph| {
            let (key, _) = atlas_key(run, glyph)?;
            self.atlas.slot(key)
        })
    }
}

pub(crate) struct Renderer {
    fills: RenderPipeline,
    lines: RenderPipeline,
    glyphs: RenderPipeline,
    bind_group_layout: BindGroupLayout,
    uploads: Uploads<Uploaded>,
    atlas: GlyphAtlas,
}

impl Renderer {
    pub(crate) fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("walkers"),
            source: ShaderSource::Wgsl(include_str!("gpu.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("walkers"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let atlas_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("walkers glyphs"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("walkers"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let glyph_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("walkers glyphs"),
            bind_group_layouts: &[Some(&bind_group_layout), Some(&atlas_layout)],
            immediate_size: 0,
        });

        let fragment_suffix = if format.is_srgb() {
            "linear_framebuffer"
        } else {
            "gamma_framebuffer"
        };

        let pipeline = |layout: &wgpu::PipelineLayout,
                        vertex_entry: &str,
                        fragment_entry: &str,
                        attributes: &[wgpu::VertexAttribute],
                        stride: u64| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("walkers"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex_entry),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment_entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        // egui works in premultiplied alpha, and so must anything drawn beside it.
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let fills = pipeline(
            &layout,
            "vs_fill",
            &format!("fs_fill_{fragment_suffix}"),
            &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Unorm8x4,
                    offset: 8,
                    shader_location: 1,
                },
            ],
            std::mem::size_of::<FillVertex>() as u64,
        );

        let lines = pipeline(
            &layout,
            "vs_line",
            &format!("fs_line_{fragment_suffix}"),
            &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 16,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Unorm8x4,
                    offset: 20,
                    shader_location: 3,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 24,
                    shader_location: 4,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 28,
                    shader_location: 5,
                },
            ],
            std::mem::size_of::<LineVertex>() as u64,
        );

        let glyphs = pipeline(
            &glyph_layout,
            "vs_glyph",
            &format!("fs_glyph_{fragment_suffix}"),
            &wgpu::vertex_attr_array![
                0 => Float32x2,
                1 => Float32x2,
                2 => Unorm8x4,
                3 => Float32x4,
                4 => Float32x4,
                5 => Float32x4,
                6 => Float32x4,
                7 => Float32x2,
                8 => Float32x2,
                9 => Float32x2,
            ],
            std::mem::size_of::<GlyphVertex>() as u64,
        );

        Self {
            fills,
            lines,
            glyphs,
            bind_group_layout,
            uploads: Uploads::new(),
            atlas: GlyphAtlas::new(device, &atlas_layout),
        }
    }

    /// Put the drawable at `index` of `drawables` on the GPU, unless it is already there, and say
    /// it is still wanted. `frame` is egui's.
    pub(crate) fn upload(
        &mut self,
        device: &Device,
        queue: &wgpu::Queue,
        drawables: &Arc<Vec<Drawable>>,
        index: usize,
        frame: u64,
    ) {
        let Some(drawable) = drawables.get(index) else {
            return;
        };

        self.uploads.begin_frame(frame);

        // Glyphs uploaded before the atlas was emptied point at what is no longer there.
        if let Some(generation) = self
            .uploads
            .get(drawables, index)
            .and_then(|uploaded| uploaded.atlas_generation)
        {
            if generation == self.atlas.atlas.generation {
                self.atlas.atlas.used_in(frame);
            } else {
                self.uploads.forget(drawables, index);
            }
        }

        let atlas = &mut self.atlas;
        self.uploads.wanted(drawables, index, || {
            let buffer = |contents: &[u8], usage| {
                device.create_buffer_init(&BufferInitDescriptor {
                    label: Some("walkers"),
                    contents,
                    usage,
                })
            };

            let (kind, vertices, indices, indices_count) = match drawable {
                Drawable::Fill(mesh) => {
                    let vertices: Vec<FillVertex> = mesh
                        .vertices
                        .iter()
                        .map(|vertex| FillVertex {
                            position: [vertex.position.x, vertex.position.y],
                            color: vertex.color.to_array(),
                        })
                        .collect();

                    (
                        Kind::Fill,
                        buffer(bytemuck::cast_slice(&vertices), BufferUsages::VERTEX),
                        buffer(bytemuck::cast_slice(&mesh.indices), BufferUsages::INDEX),
                        mesh.indices.len() as u32,
                    )
                }
                Drawable::Lines(run) => {
                    let (vertices, indices) = line_vertices(run);

                    (
                        Kind::Lines,
                        buffer(bytemuck::cast_slice(&vertices), BufferUsages::VERTEX),
                        buffer(bytemuck::cast_slice(&indices), BufferUsages::INDEX),
                        indices.len() as u32,
                    )
                }
                Drawable::Text(runs) => {
                    let (vertices, indices) = atlas.vertices(queue, runs, frame);

                    (
                        Kind::Glyphs,
                        buffer(bytemuck::cast_slice(&vertices), BufferUsages::VERTEX),
                        buffer(bytemuck::cast_slice(&indices), BufferUsages::INDEX),
                        indices.len() as u32,
                    )
                }
            };

            Uploaded {
                kind,
                vertices,
                indices,
                indices_count,
                atlas_generation: (kind == Kind::Glyphs).then_some(atlas.atlas.generation),
            }
        });
    }

    /// Where a tile's vertices should end up, ready to be handed to the shader.
    pub(crate) fn placement(
        &self,
        device: &Device,
        transform: TSTransform,
        viewport: Rect,
        transparency: f32,
    ) -> BindGroup {
        let uniform = Uniform {
            scale: [transform.scaling, transform.scaling],
            offset: [transform.translation.x, transform.translation.y],
            viewport_origin: [viewport.min.x, viewport.min.y],
            viewport_size: [viewport.width(), viewport.height()],
            transparency,
            _padding: Default::default(),
        };

        let buffer = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("walkers"),
            contents: bytemuck::bytes_of(&uniform),
            usage: BufferUsages::UNIFORM,
        });

        device.create_bind_group(&BindGroupDescriptor {
            label: Some("walkers"),
            layout: &self.bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    }

    /// Draw one uploaded drawable, wherever `placement` says.
    pub(crate) fn draw(
        &self,
        render_pass: &mut wgpu::RenderPass<'static>,
        drawables: &Arc<Vec<Drawable>>,
        index: usize,
        placement: &BindGroup,
    ) {
        let Some(uploaded) = self.uploads.get(drawables, index) else {
            return;
        };

        // Like a label of spaces only. An empty buffer cannot be bound.
        if uploaded.indices_count == 0 {
            return;
        }

        render_pass.set_pipeline(match uploaded.kind {
            Kind::Fill => &self.fills,
            Kind::Lines => &self.lines,
            Kind::Glyphs => &self.glyphs,
        });
        render_pass.set_bind_group(0, placement, &[]);
        if uploaded.kind == Kind::Glyphs {
            render_pass.set_bind_group(1, &self.atlas.bind_group, &[]);
        }
        render_pass.set_vertex_buffer(0, uploaded.vertices.slice(..));
        render_pass.set_index_buffer(uploaded.indices.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..uploaded.indices_count, 0, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::drawable::Line;
    use crate::text::Fonts;
    use ecolor::Color32;
    use emath::pos2;

    fn drawables() -> Arc<Vec<Drawable>> {
        Arc::new(Vec::new())
    }

    /// Like those of a layer which makes them anew every frame. Nothing can draw them again.
    #[test]
    fn drawables_nobody_holds_anymore_are_forgotten_in_the_next_frame() {
        let mut uploads = Uploads::new();
        let made_this_frame = drawables();

        uploads.begin_frame(0);
        uploads.wanted(&made_this_frame, 0, || ());
        uploads.wanted(&made_this_frame, 1, || ());
        assert_eq!(uploads.entries.len(), 2);

        drop(made_this_frame);
        uploads.begin_frame(1);
        assert!(uploads.entries.is_empty());
    }

    /// Like those of a tile, which are uploaded once for as long as it is drawn.
    #[test]
    fn drawables_which_keep_being_drawn_stay() {
        let mut uploads = Uploads::new();
        let tile = drawables();
        let mut uploaded = 0;

        for frame in 0..FORGET_AFTER * 2 {
            uploads.begin_frame(frame);
            uploads.wanted(&tile, 0, || uploaded += 1);
        }

        assert_eq!(uploaded, 1);
    }

    /// Like those of a tile which is still cached, but no longer visible.
    #[test]
    fn drawables_not_drawn_for_a_while_are_forgotten() {
        let mut uploads = Uploads::new();
        let tile = drawables();

        uploads.begin_frame(0);
        uploads.wanted(&tile, 0, || ());

        for frame in 1..FORGET_AFTER {
            uploads.begin_frame(frame);
        }
        assert!(uploads.get(&tile, 0).is_some());

        uploads.begin_frame(FORGET_AFTER);
        assert!(uploads.get(&tile, 0).is_none());
    }

    /// Every drawable drawn in a frame begins it, and viewports number their frames on their
    /// own, so the same number says nothing about how much time has passed.
    #[test]
    fn frame_begun_again_is_still_the_same_frame() {
        let mut uploads = Uploads::new();
        let tile = drawables();

        uploads.begin_frame(0);
        uploads.wanted(&tile, 0, || ());

        for _ in 0..FORGET_AFTER * 2 {
            uploads.begin_frame(1);
        }
        assert!(uploads.get(&tile, 0).is_some());
    }

    fn horizontal(width: f32) -> Vec<Line> {
        vec![Line {
            points: vec![pos2(0., 0.), pos2(10., 0.)],
            width,
            color: Color32::WHITE,
            dasharray: Vec::new(),
        }]
    }

    /// A tile is drawn at whatever size the current zoom calls for, but `line-width` is in
    /// screen pixels. Pushing the vertices out after the transform is what keeps it that way,
    /// so how far they are pushed is what has to be right.
    #[test]
    fn a_line_is_pushed_out_by_half_its_width() {
        let (vertices, _) = line_vertices(&horizontal(4.));

        for vertex in &vertices {
            let [x, y] = vertex.extrude;
            assert!(
                x.abs() < f32::EPSILON,
                "pushed along the line, not across it"
            );
            assert!((y.abs() - (2. + FEATHER)).abs() < 0.001, "pushed {y} out");
        }
    }

    /// Every segment is two triangles, and the ends are not joined up to anything.
    #[test]
    fn every_segment_is_a_quad() {
        let (vertices, indices) = line_vertices(&horizontal(1.));

        assert_eq!(vertices.len(), 4);
        assert_eq!(indices.len(), 6);
    }

    /// How many of the line's triangles cover `point`, with the map drawn at its own size.
    fn layers_at(vertices: &[LineVertex], indices: &[u32], point: emath::Pos2) -> usize {
        let on_screen = |index: u32| {
            let vertex = &vertices[index as usize];
            emath::pos2(
                vertex.position[0] + vertex.extrude[0],
                vertex.position[1] + vertex.extrude[1],
            )
        };
        let cross = |a: emath::Pos2, b: emath::Pos2, c: emath::Pos2| {
            (b - a).x * (c - a).y - (b - a).y * (c - a).x
        };

        indices
            .chunks(3)
            .filter(|triangle| {
                let [a, b, c] = [0, 1, 2].map(|corner| on_screen(triangle[corner]));
                let sides = [cross(a, b, point), cross(b, c, point), cross(c, a, point)];
                sides.iter().all(|side| *side > 0.) || sides.iter().all(|side| *side < 0.)
            })
            .count()
    }

    /// A translucent line drawn twice over at its bends shows knots there, and one with a
    /// notch cut out of the outside of each bend looks frayed.
    #[test]
    fn a_bend_is_covered_once_without_gaps() {
        // Right angles, and a sharp turn which is cut off at the outside.
        for points in [
            vec![pos2(0., 0.), pos2(20., 0.), pos2(20., 20.)],
            vec![pos2(0., 0.), pos2(20., 0.), pos2(20., -20.)],
            vec![pos2(0., 0.), pos2(20., 0.), pos2(2., 6.)],
        ] {
            let (vertices, indices) = line_vertices(&[Line {
                points: points.clone(),
                width: 4.,
                color: Color32::WHITE,
                dasharray: Vec::new(),
            }]);

            // A grid offset from whole numbers, so that no point lies on an edge.
            for x in -10..=30 {
                for y in -30..=30 {
                    let point = pos2(x as f32 + 0.13, y as f32 + 0.37);
                    assert!(
                        layers_at(&vertices, &indices, point) <= 1,
                        "{points:?}: {point:?} covered more than once"
                    );
                }
            }

            // Just past the bend, outwards, which is covered even where its point is cut off.
            let [before, bend, after] = [points[0], points[1], points[2]];
            let outward =
                -((before - bend).normalized() + (after - bend).normalized()).normalized();
            let point = bend + outward * 0.3;
            assert_eq!(
                layers_at(&vertices, &indices, point),
                1,
                "{points:?}: {point:?} at the outside of the bend"
            );
        }
    }

    /// An outline ends where it starts, and that corner is a bend like any other.
    #[test]
    fn a_closed_line_is_joined_where_it_starts() {
        let (vertices, indices) = line_vertices(&[Line {
            points: vec![
                pos2(0., 0.),
                pos2(20., 0.),
                pos2(20., 20.),
                pos2(0., 20.),
                pos2(0., 0.),
            ],
            width: 4.,
            color: Color32::WHITE,
            dasharray: Vec::new(),
        }]);

        for x in -10..=30 {
            for y in -10..=30 {
                let point = pos2(x as f32 + 0.13, y as f32 + 0.37);
                assert!(
                    layers_at(&vertices, &indices, point) <= 1,
                    "{point:?} covered more than once"
                );
            }
        }

        // Just outside the corner the line starts and ends at, on either side of where its
        // first and last segments meet.
        for point in [pos2(-1.3, -0.4), pos2(-0.4, -1.3)] {
            assert_eq!(layers_at(&vertices, &indices, point), 1, "{point:?}");
        }
    }

    /// Glyphs 20 pixels apart, at the size their fields are drawn at, so that a field pixel is
    /// a screen pixel.
    fn run(glyphs: &[u32], halo_width: f32) -> GlyphRun {
        GlyphRun {
            glyphs: glyphs
                .iter()
                .enumerate()
                .map(|(i, &id)| Glyph {
                    font: 0,
                    id,
                    position: pos2(i as f32 * 20., 20.),
                })
                .collect(),
            fonts: crate::style::DEFAULT_FONTS.clone(),
            origin: pos2(100., 100.),
            angle: 0.,
            size: emath::vec2(20. * glyphs.len() as f32, 24.),
            font_size: FIELD_EM,
            color: Color32::BLACK,
            halo_color: Color32::WHITE,
            halo_width,
            halo_blur: 0.,
        }
    }

    /// A field of 30 by 30, whose outline is 14 wide, from where the glyph starts to 14 pixels to
    /// its right, and 14 high, standing on the baseline. Glyph 0 has nothing to draw.
    fn slot(_: &GlyphRun, glyph: &Glyph) -> Option<Slot> {
        (glyph.id != 0).then_some(Slot {
            position: [glyph.id * 40, 0],
            size: [30, 30],
            offset: emath::vec2(-SPREAD, -14. - SPREAD),
        })
    }

    fn is_text(vertex: &GlyphVertex) -> bool {
        vertex.params[2] > 0.5
    }

    /// Where each quad is across the label, in field pixels.
    fn spans(vertices: &[GlyphVertex]) -> Vec<(f32, f32)> {
        vertices
            .chunks(4)
            .map(|quad| (quad[0].field[0], quad[2].field[0]))
            .collect()
    }

    /// A halo drawn after a neighbouring label's text would cover it.
    #[test]
    fn every_halo_goes_before_any_text() {
        let (vertices, indices) = glyph_vertices(&[run(&[1, 2], 1.), run(&[3], 1.)], slot);

        assert_eq!(vertices.len(), 2 * 3 * 4);
        assert_eq!(indices.len(), 2 * 3 * 6);
        let first_text = vertices.iter().position(is_text).unwrap();
        assert_eq!(first_text, 3 * 4);
        assert!(vertices[first_text..].iter().all(is_text));
    }

    #[test]
    fn a_label_without_a_halo_is_only_its_text() {
        let (vertices, _) = glyph_vertices(&[run(&[1], 0.)], slot);
        assert_eq!(vertices.len(), 4);
        assert!(vertices.iter().all(is_text));
    }

    #[test]
    fn a_glyph_with_nothing_to_draw_has_no_quad() {
        let (vertices, _) = glyph_vertices(&[run(&[1, 0, 2], 0.)], slot);
        assert_eq!(vertices.len(), 2 * 4);
    }

    #[test]
    fn a_text_quad_covers_its_glyphs_field() {
        let (vertices, _) = glyph_vertices(&[run(&[1], 0.)], slot);
        let [top_left, _, bottom_right, _] = [0, 1, 2, 3].map(|i| vertices[i]);

        // At the size the field was drawn at, one field pixel is one screen pixel.
        assert_eq!(
            top_left.position,
            [100. - SPREAD, 100. + 20. - 14. - SPREAD]
        );
        assert_eq!(bottom_right.position[0] - top_left.position[0], 30.);

        // Its corners read the slot's corners.
        let read = |vertex: GlyphVertex| {
            [
                vertex.field[0] + vertex.shifts[0][0],
                vertex.field[1] + vertex.shifts[0][1],
            ]
        };
        assert_eq!(read(top_left), [40., 0.]);
        assert_eq!(read(bottom_right), [70., 30.]);
        assert_eq!(top_left.slots[0], [40., 0., 70., 30.]);

        // Nothing else.
        assert!(top_left.slots[1][0] > top_left.slots[1][2]);
        assert!(top_left.slots[2][0] > top_left.slots[2][2]);
    }

    /// Where two halo quads overlapped, a see-through halo would be drawn twice.
    #[test]
    fn halo_quads_meet_without_overlapping() {
        let (vertices, _) = glyph_vertices(&[run(&[1, 2, 3], 1.)], slot);
        let halos: Vec<GlyphVertex> = vertices.into_iter().filter(|v| !is_text(v)).collect();

        // Each glyph's outline is 14 wide, with 6 between them, so they meet halfway, 3 pixels past
        // each outline. The first and last reach as far as their fields do.
        assert_eq!(
            spans(&halos),
            [(-SPREAD, 17.), (17., 37.), (37., 54. + SPREAD)]
        );
    }

    #[test]
    fn a_halo_quad_reads_its_neighbours() {
        let (vertices, _) = glyph_vertices(&[run(&[1, 2, 3], 1.)], slot);
        let middle = vertices[4];

        assert_eq!(middle.slots.map(|slot| slot[0]), [80., 40., 120.]);
    }

    /// The halo of a tall letter next to a short one reaches above the short one's field.
    #[test]
    fn a_halo_quad_is_as_tall_as_its_line() {
        let tall = |run: &GlyphRun, glyph: &Glyph| {
            slot(run, glyph).map(|slot| Slot {
                size: [30, 30 + 10 * glyph.id],
                offset: emath::vec2(-SPREAD, -14. - SPREAD - 10. * glyph.id as f32),
                ..slot
            })
        };
        let (vertices, _) = glyph_vertices(&[run(&[1, 2], 1.)], tall);

        for quad in vertices.chunks(4).filter(|quad| !is_text(&quad[0])) {
            assert_eq!(quad[0].field[1], 20. - 14. - SPREAD - 20.);
            assert_eq!(quad[2].field[1], 20. + SPREAD);
        }
    }

    /// Glyphs of the next line are not neighbours, however close across.
    #[test]
    fn each_line_of_a_halo_is_cut_on_its_own() {
        let mut two_lines = run(&[1, 2], 1.);
        two_lines.glyphs[1].position = pos2(0., 50.);
        let (vertices, _) = glyph_vertices(&[two_lines], slot);

        let halos: Vec<GlyphVertex> = vertices.into_iter().filter(|v| !is_text(v)).collect();
        assert_eq!(spans(&halos), [(-SPREAD, 14. + SPREAD); 2]);
    }

    /// Past the field's spread, a halo would be cut off square at the edge of its quad.
    #[test]
    fn a_halo_reaches_no_further_than_the_field() {
        let (vertices, _) = glyph_vertices(&[run(&[1], 100.)], slot);
        assert_eq!(vertices[0].params[1], SPREAD - 0.5);
    }

    #[test]
    fn a_blur_fades_out_inside_the_field() {
        let mut blurred = run(&[1], 2.);
        blurred.halo_blur = 100.;
        let (vertices, _) = glyph_vertices(&[blurred], slot);

        let [_, edge, _, blur] = vertices[0].params;
        assert_eq!(edge + blur / 2., SPREAD - 0.5);
    }

    /// Thin strokes of small text would look faint otherwise.
    #[test]
    fn text_is_drawn_a_little_bolder_than_its_outline() {
        let (vertices, _) = glyph_vertices(&[run(&[1], 0.)], slot);
        assert_eq!(vertices[0].params[1], EMBOLDEN);
    }

    #[test]
    fn a_halo_starts_where_the_bolder_text_ends() {
        let (vertices, _) = glyph_vertices(&[run(&[1], 1.)], slot);
        let [halo, text] = [vertices[0], vertices[4]];
        assert_eq!(halo.params[1], text.params[1] + 1.);
    }

    #[test]
    fn a_turned_label_turns_its_glyphs_around_its_origin() {
        let mut turned = run(&[1], 0.);
        turned.angle = std::f32::consts::FRAC_PI_2;
        let (vertices, _) = glyph_vertices(&[turned], slot);

        // (-8, -2) from the origin, turned a quarter clockwise on a screen whose y goes down.
        let [x, y] = vertices[0].position;
        assert!((x - (100. + 2.)).abs() < 0.001 && (y - (100. - 8.)).abs() < 0.001);
    }

    #[test]
    fn a_glyph_is_told_apart_by_its_font_and_id() {
        let run = run(&[], 0.);
        let key = |font, id| {
            let glyph = Glyph {
                font,
                id,
                position: Pos2::ZERO,
            };
            atlas_key(&run, &glyph).unwrap().0
        };
        assert_ne!(key(0, 1), key(1, 1));
        assert_ne!(key(0, 1), key(0, 2));
    }

    /// A font which is first in one list and second in another.
    #[test]
    fn a_glyph_is_the_same_whatever_list_its_font_is_in() {
        let hack = Font::new("Hack", epaint_default_fonts::HACK_REGULAR).unwrap();
        let mut second = run(&[], 0.);
        let ubuntu = crate::style::DEFAULT_FONTS.get(0).unwrap().clone();
        second.fonts = Fonts::new([hack, ubuntu]);
        let first = run(&[], 0.);
        let glyph = |font| Glyph {
            font,
            id: 1,
            position: Pos2::ZERO,
        };

        assert_eq!(
            atlas_key(&first, &glyph(0)).unwrap().0,
            atlas_key(&second, &glyph(1)).unwrap().0
        );
    }

    #[test]
    fn a_glyph_of_a_font_not_in_its_list_is_not_drawn() {
        let run = run(&[], 0.);
        let glyph = Glyph {
            font: 9,
            id: 1,
            position: Pos2::ZERO,
        };
        assert!(atlas_key(&run, &glyph).is_none());
    }

    /// A line which doubles back on itself has nothing to be pushed out from.
    #[test]
    fn a_segment_going_nowhere_is_skipped() {
        let (vertices, _) = line_vertices(&[Line {
            points: vec![pos2(3., 3.), pos2(3., 3.)],
            width: 2.,
            color: Color32::WHITE,
            dasharray: Vec::new(),
        }]);

        assert!(vertices.is_empty());
    }
}
