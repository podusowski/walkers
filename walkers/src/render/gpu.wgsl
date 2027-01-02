struct Uniform {
    // Turns a tile coordinate into a point on the screen.
    scale: vec2<f32>,
    offset: vec2<f32>,

    // The part of the screen being drawn to. Clip space is relative to it, so the vertices
    // have to be too - a host may well have narrowed the viewport down to one tile.
    viewport_origin: vec2<f32>,
    viewport_size: vec2<f32>,

    @size(16) transparency: f32,
};

@group(0) @binding(0) var<uniform> settings: Uniform;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

// Straight out of egui's own shader, so that what is drawn here matches what it draws.
fn linear_from_gamma(srgb: vec3<f32>) -> vec3<f32> {
    let cutoff = srgb < vec3<f32>(0.04045);
    let lower = srgb / vec3<f32>(12.92);
    let higher = pow((srgb + vec3<f32>(0.055)) / vec3<f32>(1.055), vec3<f32>(2.4));
    return select(higher, lower, cutoff);
}

@vertex
fn vs_fill(
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
) -> VertexOut {
    // Tile coordinates to points on the screen...
    let point = position * settings.scale + settings.offset;

    // ...to points inside the viewport...
    let local = point - settings.viewport_origin;

    // ...and on to clip space.
    var out: VertexOut;
    out.position = vec4<f32>(
        2.0 * local.x / settings.viewport_size.x - 1.0,
        1.0 - 2.0 * local.y / settings.viewport_size.y,
        0.0,
        1.0,
    );

    // Colours stay in gamma space here, exactly as egui leaves them.
    out.color = color * settings.transparency;
    return out;
}

// A target which is not sRGB-aware wants what egui already has.
@fragment
fn fs_fill_gamma_framebuffer(in: VertexOut) -> @location(0) vec4<f32> {
    return in.color;
}

// An sRGB target converts back on write, so the colour has to be linear going in.
@fragment
fn fs_fill_linear_framebuffer(in: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(linear_from_gamma(in.color.rgb), in.color.a);
}

struct LineOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,

    /// How far from the middle of the line this is, in pixels.
    @location(1) distance: f32,

    /// Where the line's real edge is, which is half a pixel inside what was drawn.
    @location(2) half_width: f32,

    /// How far along the line this is, in pixels.
    @location(3) along: f32,

    @location(4) @interpolate(flat) dasharray: vec4<f32>,
};

@vertex
fn vs_line(
    @location(0) position: vec2<f32>,
    @location(1) extrude: vec2<f32>,
    @location(2) offset: f32,
    @location(3) color: vec4<f32>,
    @location(4) along: f32,
    @location(5) dasharray: vec4<f32>,
) -> LineOut {
    // The line is pushed out sideways after the map's transform, so its width is in screen
    // pixels however far the map is zoomed.
    let point = position * settings.scale + settings.offset + extrude;
    let local = point - settings.viewport_origin;

    var out: LineOut;
    out.position = vec4<f32>(
        2.0 * local.x / settings.viewport_size.x - 1.0,
        1.0 - 2.0 * local.y / settings.viewport_size.y,
        0.0,
        1.0,
    );
    out.color = color * settings.transparency;
    out.distance = offset;
    out.half_width = abs(offset) - 0.5;
    out.along = along * settings.scale.x;
    out.dasharray = dasharray;
    return out;
}

// How much of the line's length up to `x` is dashes rather than gaps.
fn dashed_up_to(x: f32, pattern: vec4<f32>, period: f32) -> f32 {
    let repeats = floor(x / period);
    let rest = x - repeats * period;
    let first = min(rest, pattern.x);
    let second = clamp(rest - pattern.x - pattern.y, 0.0, pattern.z);
    return repeats * (pattern.x + pattern.z) + first + second;
}

// How much of this pixel, along the line, falls on dashes rather than gaps. Dashes shorter than
// a pixel blend into a fainter line, instead of each pixel being all dash or all gap. A pattern
// which adds up to nothing is a solid line.
fn dash_coverage(in: LineOut) -> f32 {
    let pattern = in.dasharray;
    let period = pattern.x + pattern.y + pattern.z + pattern.w;
    if period <= 0.0 {
        return 1.0;
    }

    return dashed_up_to(in.along + 0.5, pattern, period)
        - dashed_up_to(in.along - 0.5, pattern, period);
}

// How much of this pixel the line covers. Full in the middle, fading over the last half pixel
// at each edge, and never more than the line's own width - which is what keeps a road thinner
// than a pixel looking thin rather than disappearing or turning into a solid one.
fn line_alpha(in: LineOut) -> f32 {
    return dash_coverage(in) * clamp(in.half_width - abs(in.distance) + 0.5, 0.0, 1.0);
}

@fragment
fn fs_line_gamma_framebuffer(in: LineOut) -> @location(0) vec4<f32> {
    // Premultiplied, so the colour fades with the alpha.
    return in.color * line_alpha(in);
}

@fragment
fn fs_line_linear_framebuffer(in: LineOut) -> @location(0) vec4<f32> {
    let faded = in.color * line_alpha(in);
    return vec4<f32>(linear_from_gamma(faded.rgb), faded.a);
}

// Text, and the halos around it, from the glyphs' distance fields.

@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

struct GlyphOut {
    @builtin(position) position: vec4<f32>,

    // Where in the label this is, before turning, in field pixels.
    @location(0) field: vec2<f32>,
    // Of the text, or of its halo.
    @location(1) color: vec4<f32>,

    // How many pixels one unit of the field's value is, where the edge is in pixels out from the
    // outline, whether this is the text rather than its halo, and how far the halo's edge fades
    // out over.
    @location(2) @interpolate(flat) params: vec4<f32>,

    // Up to three glyphs' fields: their corners in the atlas, and what to add to `field` to get
    // there.
    @location(3) @interpolate(flat) slot_0: vec4<f32>,
    @location(4) @interpolate(flat) slot_1: vec4<f32>,
    @location(5) @interpolate(flat) slot_2: vec4<f32>,
    @location(6) @interpolate(flat) shift_0: vec2<f32>,
    @location(7) @interpolate(flat) shift_1: vec2<f32>,
    @location(8) @interpolate(flat) shift_2: vec2<f32>,
};

@vertex
fn vs_glyph(
    @location(0) position: vec2<f32>,
    @location(1) field: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) slot_0: vec4<f32>,
    @location(5) slot_1: vec4<f32>,
    @location(6) slot_2: vec4<f32>,
    @location(7) shift_0: vec2<f32>,
    @location(8) shift_1: vec2<f32>,
    @location(9) shift_2: vec2<f32>,
) -> GlyphOut {
    let point = position * settings.scale + settings.offset;
    let local = point - settings.viewport_origin;

    var out: GlyphOut;
    out.position = vec4<f32>(
        2.0 * local.x / settings.viewport_size.x - 1.0,
        1.0 - 2.0 * local.y / settings.viewport_size.y,
        0.0,
        1.0,
    );
    out.field = field;
    out.color = color * settings.transparency;
    out.params = params;
    out.slot_0 = slot_0;
    out.slot_1 = slot_1;
    out.slot_2 = slot_2;
    out.shift_0 = shift_0;
    out.shift_1 = shift_1;
    out.shift_2 = shift_2;
    return out;
}

// One glyph's field at `field`, and nothing outside it.
fn field_value(field: vec2<f32>, slot: vec4<f32>, shift: vec2<f32>) -> f32 {
    let at = field + shift;
    let inside = all(at >= slot.xy) && all(at <= slot.zw);
    // At level 0, as there are no others, which also lets it be read outside uniform control.
    let value = textureSampleLevel(atlas, atlas_sampler, at / vec2<f32>(textureDimensions(atlas)), 0.0).r;
    return select(0.0, value, inside);
}

// Thin strokes cover little of any pixel, and would look faint. egui's text makes them darker the
// same way.
fn alpha_from_coverage(coverage: f32) -> f32 {
    return 2.0 * coverage - coverage * coverage;
}

// How far a field reaches past the outline, in the field's pixels. `SPREAD` in
// `text/distance_field.rs`.
const SPREAD: f32 = 8.0;

fn glyph_color(in: GlyphOut) -> vec4<f32> {
    // The nearest of the glyphs, which is the one with the highest value.
    let value = max(
        field_value(in.field, in.slot_0, in.shift_0),
        max(field_value(in.field, in.slot_1, in.shift_1), field_value(in.field, in.slot_2, in.shift_2)),
    );

    // How far outside the outline this is, in pixels: below zero inside.
    let distance = (0.5 - value) * in.params.x;

    // How much the distance changes from one pixel to the next, so that edges fade over one pixel
    // at any size and angle. Worked out from where in the field this is, which changes evenly.
    // The distance itself bends in the middle of thin strokes and where glyphs meet, so it would
    // make some edges fade over a fraction of a pixel, and look jagged.
    let field_per_pixel = 0.5 * (length(dpdx(in.field)) + length(dpdy(in.field)));
    let pixel = max(field_per_pixel * in.params.x / (2.0 * SPREAD), 0.0001);

    if in.params.z > 0.5 {
        let text = clamp(0.5 + (in.params.y - distance) / pixel, 0.0, 1.0);
        return in.color * alpha_from_coverage(text);
    }

    // Without a blur, the halo's edge fades over one pixel, like the text's. A blur widens that,
    // around the same edge.
    let fade = pixel + in.params.w;
    let halo = 1.0 - smoothstep(in.params.y - fade / 2.0, in.params.y + fade / 2.0, distance);
    return in.color * alpha_from_coverage(halo);
}

@fragment
fn fs_glyph_gamma_framebuffer(in: GlyphOut) -> @location(0) vec4<f32> {
    return glyph_color(in);
}

@fragment
fn fs_glyph_linear_framebuffer(in: GlyphOut) -> @location(0) vec4<f32> {
    let color = glyph_color(in);
    return vec4<f32>(linear_from_gamma(color.rgb), color.a);
}
