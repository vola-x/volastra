// The shadow map fitted to what the view shows (`effects.rs`'s `LightView`). Its window of the light's view spans the
// faces seen this frame (the prepass's view depths), found here on the
// GPU, before the shadow pass draws the map: a fit a frame late cut a
// shadow off where the view had moved on. `reduce` takes every texel
// seen into the light's view, with the square round it that reaches its
// neighbours' middles, and keeps the most of each way, for its workgroup
// and then for all of them in four atomics; `place` cuts that window to
// the lit box, steps and centres it as `LightView::frame` does, and
// writes the map's view and texel, which `renderer.rs` copies into the
// globals the shadow pass and the faces' shader read.

struct Fit {
    // the camera's view space to the light's view (`LightView::view`
    // after the camera's view, inverted)
    to_light: mat4x4<f32>,
    // world to the light's view (`LightView::view`)
    light_view: mat4x4<f32>,
    // a point on the screen and its view depth to its point in view
    // space: ndc × (xy + depth × zw) (`effects::unproject`)
    unproject: vec4<f32>,
    // x, y: the prepass's size, texels; z: the map's side, texels; w: the
    // least a window spans (`LightView::least`)
    size: vec4<f32>,
    // the lit box in the light's view: least x, y; most x, y
    bounds: vec4<f32>,
    // the window where nothing shows (`LightView::in_view`): least x, y;
    // most x, y
    fallback: vec4<f32>,
    // x, y: the map's near and far (`LightView::depths`)
    depth: vec4<f32>,
};

// What `place` makes (`effects::GpuFit`).
struct Made {
    // world to the map's clip space
    view_proj: mat4x4<f32>,
    // x: a texel, world units, the larger way; y: 1 fitted to what shows,
    // 0 to the fallback
    texel: vec4<f32>,
    // the window it was fitted to, before it was cut to the box: least x,
    // y; most x, y
    window: vec4<f32>,
};

@group(0) @binding(0) var<uniform> fit: Fit;
// the prepass's view depths (`effects::NOTHING_Z` where nothing is)
@group(0) @binding(1) var view_z: texture_2d<f32>;
// the most of -x, x, -y and y seen, as `ordered` keeps them; 0 for none
@group(0) @binding(2) var<storage, read_write> seen: array<atomic<u32>, 4>;
@group(0) @binding(3) var<storage, read_write> made: Made;

// A view depth below this is nothing (`effects::NOTHING_Z`).
const NOTHING: f32 = -1.0e29;
// The most of nothing.
const NONE: f32 = -3.0e38;
// An invocation takes BLOCK × BLOCK texels, a workgroup GROUP × GROUP
// invocations (`effects::FIT_BLOCK`, `FIT_GROUP`).
const BLOCK: u32 = 4u;
const GROUP: u32 = 16u;

// a workgroup's invocations' most of -x, x, -y and y: GROUP × GROUP
var<workgroup> most: array<vec4<f32>, 256>;

// `f`'s bits as an unsigned number in the floats' order, which
// `atomicMax` compares: a negative's flipped, a positive's sign set.
fn ordered(f: f32) -> u32 {
    let b = bitcast<u32>(f);
    if ((b & 0x80000000u) != 0u) {
        return ~b;
    }
    return b | 0x80000000u;
}

fn unordered(u: u32) -> f32 {
    if ((u & 0x80000000u) != 0u) {
        return bitcast<f32>(u & 0x7fffffffu);
    }
    return bitcast<f32>(~u);
}

// The texel `px` seen at view depth `z`, with the square round it that
// reaches its neighbours' middles, in the light's view: the most of -x,
// x, -y and y. The square takes in what of a face the texels miss
// between them, and out to the edge of the screen.
fn reach(px: vec2<u32>, z: f32) -> vec4<f32> {
    let size = fit.size.xy;
    let ndc = vec2<f32>(
        (f32(px.x) + 0.5) / size.x * 2.0 - 1.0,
        1.0 - (f32(px.y) + 0.5) / size.y * 2.0,
    );
    let half = fit.unproject.xy + (-z) * fit.unproject.zw;
    let p = (fit.to_light * vec4<f32>(ndc * half, z, 1.0)).xy;
    let across = (fit.to_light * vec4<f32>(2.0 * half.x / size.x, 0.0, 0.0, 0.0)).xy;
    let up = (fit.to_light * vec4<f32>(0.0, 2.0 * half.y / size.y, 0.0, 0.0)).xy;
    let r = abs(across) + abs(up);
    return vec4<f32>(r.x - p.x, p.x + r.x, r.y - p.y, p.y + r.y);
}

@compute @workgroup_size(GROUP, GROUP)
fn reduce(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(local_invocation_index) i: u32,
) {
    let size = vec2<u32>(fit.size.xy);
    var m = vec4<f32>(NONE);
    for (var y = 0u; y < BLOCK; y = y + 1u) {
        for (var x = 0u; x < BLOCK; x = x + 1u) {
            let px = id.xy * BLOCK + vec2<u32>(x, y);
            if (all(px < size)) {
                let z = textureLoad(view_z, px, 0).r;
                if (z > NOTHING) {
                    m = max(m, reach(px, z));
                }
            }
        }
    }
    most[i] = m;
    workgroupBarrier();
    for (var s = GROUP * GROUP / 2u; s > 0u; s = s >> 1u) {
        if (i < s) {
            most[i] = max(most[i], most[i + s]);
        }
        workgroupBarrier();
    }
    if (i == 0u && most[0].y > NONE) {
        let r = most[0];
        atomicMax(&seen[0], ordered(r.x));
        atomicMax(&seen[1], ordered(r.y));
        atomicMax(&seen[2], ordered(r.z));
        atomicMax(&seen[3], ordered(r.w));
    }
}

// `LightView::frame`'s step: the least of the window's sizes, in eighths
// of an octave, that spans `e` with two texels to spare each side.
fn stepped(e: f32) -> f32 {
    let x = max(e, fit.size.w) * (1.0 + 4.0 / fit.size.z);
    return exp2(ceil(log2(x) * 8.0) / 8.0);
}

// Rounded half away from nought, as Rust's `f64::round` (WGSL's `round`
// takes a half to the even).
fn rounded(x: vec2<f32>) -> vec2<f32> {
    return sign(x) * floor(abs(x) + 0.5);
}

@compute @workgroup_size(1)
fn place() {
    var lo = fit.fallback.xy;
    var hi = fit.fallback.zw;
    var fitted = 0.0;
    let most_x = atomicLoad(&seen[1]);
    if (most_x != 0u) {
        lo = vec2<f32>(-unordered(atomicLoad(&seen[0])), -unordered(atomicLoad(&seen[2])));
        hi = vec2<f32>(unordered(most_x), unordered(atomicLoad(&seen[3])));
        fitted = 1.0;
    }
    made.window = vec4<f32>(lo, hi);
    // cut to the box; all of it where that leaves nothing
    lo = max(lo, fit.bounds.xy);
    hi = min(hi, fit.bounds.zw);
    if (!(lo.x <= hi.x && lo.y <= hi.y)) {
        lo = fit.bounds.xy;
        hi = fit.bounds.zw;
    }
    let e = vec2<f32>(stepped(hi.x - lo.x), stepped(hi.y - lo.y));
    let t = e / fit.size.z;
    let c = rounded((lo + hi) * 0.5 / t) * t;
    // glam's `orthographic_rh` over c ± e / 2, as deep as `fit.depth`
    let left = c - e * 0.5;
    let right = c + e * 0.5;
    let rcp = 1.0 / (right - left);
    let near = fit.depth.x;
    let far = fit.depth.y;
    let r = 1.0 / (near - far);
    let proj = mat4x4<f32>(
        vec4<f32>(rcp.x + rcp.x, 0.0, 0.0, 0.0),
        vec4<f32>(0.0, rcp.y + rcp.y, 0.0, 0.0),
        vec4<f32>(0.0, 0.0, r, 0.0),
        vec4<f32>(-(left + right) * rcp, r * near, 1.0),
    );
    made.view_proj = proj * fit.light_view;
    made.texel = vec4<f32>(max(t.x, t.y), fitted, 0.0, 0.0);
}
