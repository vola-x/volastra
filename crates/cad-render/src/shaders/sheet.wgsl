// the app sheet canvas: 2D drawings in paper millimetres, x right, y down
// (sheet 1's top-left at the origin). Filled triangles (paper, hatches,
// glyphs, arrowheads) and wide anti-aliased lines (instanced quads). The
// Rust mirror is `sheet.rs`.

struct Globals {
    // mm at the centre of the view
    center: vec2<f32>,
    // target size, device pixels
    viewport: vec2<f32>,
    // device pixels per mm
    px_per_mm: f32,
    // device pixels per logical pixel
    dpr: f32,
    // thinnest a line in mm is drawn, device pixels
    min_line: f32,
    // device pixels per mm of a line's width: the zoom's, or fixed so lines
    // stay as wide on screen at any zoom (`LineWeights`)
    line_px_per_mm: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;

// Paper mm to device pixels from the target's top-left, y down: the same
// way round as the paper, so no flip until clip space.
fn to_device(p: vec2<f32>) -> vec2<f32> {
    return (p - globals.center) * globals.px_per_mm + 0.5 * globals.viewport;
}

fn device_to_clip(d: vec2<f32>) -> vec4<f32> {
    let n = d / globals.viewport * 2.0 - 1.0;
    return vec4<f32>(n.x, -n.y, 0.0, 1.0);
}

// ------------------------------------------------------------- triangles

struct TriIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct TriOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_tri(in: TriIn) -> TriOut {
    var out: TriOut;
    out.clip = device_to_clip(to_device(in.pos));
    out.color = in.color;
    return out;
}

@fragment
fn fs_tri(in: TriOut) -> @location(0) vec4<f32> {
    return in.color;
}

// ----------------------------------------------------------- wide lines

// One instance per segment, expanded to a quad along it, reaching a pixel
// past the stroke on every side so the edge can be feathered. Widths are
// paper mm, drawn at `line_px_per_mm`, unless flag bit 0 says logical
// pixels.
struct LineIn {
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) width: f32,
    @location(3) color: vec4<f32>,
    // bit 0: width in logical pixels; bit 1: round caps; bit 2: butt caps
    @location(4) flags: u32,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    // device pixels from `a`: x along the segment, y across it
    @location(1) local: vec2<f32>,
    // x: segment length, y: half the stroke width, device pixels
    @location(2) @interpolate(flat) len_hw: vec2<f32>,
    // 0: square (projecting), 1: round, 2: butt
    @location(3) @interpolate(flat) caps: u32,
};

@vertex
fn vs_line(@builtin(vertex_index) vi: u32, in: LineIn) -> LineOut {
    var out: LineOut;
    let da = to_device(in.a);
    let db = to_device(in.b);
    var dir = db - da;
    let len = length(dir);
    if (len > 1e-4) {
        dir = dir / len;
    } else {
        dir = vec2<f32>(1.0, 0.0);
    }
    let normal = vec2<f32>(-dir.y, dir.x);

    var width: f32;
    if ((in.flags & 1u) != 0u) {
        width = in.width * globals.dpr;
    } else {
        // Hairlines stay visible however far out the view is.
        width = max(in.width * globals.line_px_per_mm, globals.min_line);
    }
    // Thinner than a device pixel: drawn a pixel wide and fainter by as
    // much, which reads as thinner without breaking up into dots.
    var color = in.color;
    if (width < 1.0) {
        color.a = color.a * max(width, 0.0);
        width = 1.0;
    }
    let hw = 0.5 * width;
    let reach = hw + 1.0;

    // corners: 0 (a, -), 1 (a, +), 2 (b, -), 3 (b, +), a strip of the
    // triangles 0 1 2 and 2 1 3
    let at_b = vi >= 2u;
    let side = select(-1.0, 1.0, (vi & 1u) == 1u);
    let along = select(-reach, len + reach, at_b);
    let across = side * reach;
    out.clip = device_to_clip(da + dir * along + normal * across);
    out.color = color;
    out.local = vec2<f32>(along, across);
    out.len_hw = vec2<f32>(len, hw);
    if ((in.flags & 2u) != 0u) {
        out.caps = 1u;
    } else if ((in.flags & 4u) != 0u) {
        out.caps = 2u;
    } else {
        out.caps = 0u;
    }
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    let len = in.len_hw.x;
    let hw = in.len_hw.y;
    let along = in.local.x;
    let across = in.local.y;
    // how far past an end, device pixels (negative inside)
    let beyond = max(-along, along - len);
    // signed distance from the stroke's outline, device pixels
    var d: f32;
    if (in.caps == 1u) {
        d = length(vec2<f32>(max(beyond, 0.0), across)) - hw;
    } else if (in.caps == 2u) {
        d = max(abs(across) - hw, beyond);
    } else {
        d = max(abs(across) - hw, beyond - hw);
    }
    let coverage = clamp(0.5 - d, 0.0, 1.0);
    if (coverage <= 0.0) {
        discard;
    }
    return vec4<f32>(in.color.rgb, in.color.a * coverage);
}
