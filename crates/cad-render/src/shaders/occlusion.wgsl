// Ambient occlusion (`effects.rs`): how much of the sky
// round each pixel's point the scene hides, from the prepass's normals
// and view depths (`scene.wgsl`'s `fs_prepass`), then blurred. Both at
// AO's share of the view's pixels; the faces' shader reads the result.

struct Occlusion {
    // a point on the screen and its view depth to its point in view
    // space: ndc × (xy + depth × zw) (`effects::unproject`)
    unproject: vec4<f32>,
    // x: radius (view units); y: how far in front a point must be to
    // hide a sample; z: strength; w: samples
    params: vec4<f32>,
    // x, y: the AO textures' size; z: how far off a pixel's plane the
    // blur still takes a neighbour (view units)
    size: vec4<f32>,
    // points in the hemisphere round +z (`effects::kernel`)
    kernel: array<vec4<f32>, 32>,
};

@group(0) @binding(0) var<uniform> occ: Occlusion;
// occlusion: the normals (view space, 0.5 + 0.5 n; alpha 0 where
// nothing is) and view depths (`effects::NOTHING_Z` where nothing is);
// blur: the occlusion worked out, the view depths and the normals
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var tex_c: texture_2d<f32>;

const NOTHING: f32 = -1.0e29;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

// The view-space point at pixel `px` (its centre) of view depth `z`.
fn view_at(px: vec2<f32>, z: f32) -> vec3<f32> {
    let ndc = vec2<f32>(px.x / occ.size.x * 2.0 - 1.0, 1.0 - px.y / occ.size.y * 2.0);
    return vec3<f32>(ndc * (occ.unproject.xy + (-z) * occ.unproject.zw), z);
}

// The pixel a view-space point is at, or (-1, -1) off the screen.
fn pixel_of(p: vec3<f32>) -> vec2<i32> {
    let ndc = p.xy / (occ.unproject.xy + (-p.z) * occ.unproject.zw);
    if (abs(ndc.x) >= 1.0 || abs(ndc.y) >= 1.0) {
        return vec2<i32>(-1, -1);
    }
    return vec2<i32>((ndc * vec2<f32>(0.5, -0.5) + 0.5) * occ.size.xy);
}

// A four by four ordered dither: each pixel of a block turns the samples
// by its own sixteenth of a turn, which the blur's four by four evens out.
fn turn(px: vec2<i32>) -> f32 {
    let x = u32(px.x) & 3u;
    let y = u32(px.y) & 3u;
    let bayer = array<u32, 16>(0u, 8u, 2u, 10u, 12u, 4u, 14u, 6u, 3u, 11u, 1u, 9u, 15u, 7u, 13u, 5u);
    return (f32(bayer[x + 4u * y]) + 0.5) / 16.0 * 6.2831853;
}

@fragment
fn fs_occlusion(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(pos.xy);
    let z = textureLoad(tex_b, px, 0).r;
    if (z < NOTHING) {
        return vec4<f32>(1.0);
    }
    let n = normalize(textureLoad(tex_a, px, 0).xyz * 2.0 - 1.0);
    let p = view_at(pos.xy, z);
    // a frame round the normal, turned by the pixel's dither
    let a = turn(px);
    var r = vec3<f32>(cos(a), sin(a), 0.0);
    if (abs(dot(r, n)) > 0.9) {
        r = vec3<f32>(0.0, -sin(a), cos(a));
    }
    let t = normalize(r - n * dot(r, n));
    let b = cross(n, t);
    let radius = occ.params.x;
    let bias = occ.params.y;
    let count = u32(occ.params.w);
    var hidden = 0.0;
    // of the samples on the screen: one off it is not known to be open, and
    // counted so a point zoomed in to (its reach the part's, wider than the
    // view) lost the shade it has zoomed out
    var seen = 0u;
    for (var i = 0u; i < count; i = i + 1u) {
        let k = occ.kernel[i].xyz;
        let s = p + (t * k.x + b * k.y + n * k.z) * radius;
        let at = pixel_of(s);
        if (at.x < 0) {
            continue;
        }
        seen = seen + 1u;
        let sz = textureLoad(tex_b, at, 0).r;
        // what is at that pixel is nearer the eye than the sample (it
        // hides it), and near enough to the point to shade it; and stands
        // above the point's face: the face itself, flat or curving away,
        // seen at a slant across pixels, hides none of its own sky
        let q = view_at(vec2<f32>(at) + 0.5, sz);
        let near = smoothstep(0.0, 1.0, radius / max(abs(p.z - sz), 1e-6));
        let over = dot(n, q - p) > bias;
        hidden = hidden + select(0.0, near, sz >= s.z + bias && over);
    }
    let ao = 1.0 - occ.params.z * hidden / f32(max(seen, 1u));
    return vec4<f32>(clamp(ao, 0.0, 1.0), 0.0, 0.0, 1.0);
}

// Four by four round the pixel, the dither's block, each neighbour by how
// near its point is to the pixel's plane: a step in depth (a silhouette
// over what is behind) does not blur across.
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(pos.xy);
    let z = textureLoad(tex_b, px, 0).r;
    if (z < NOTHING) {
        return vec4<f32>(1.0);
    }
    let n = normalize(textureLoad(tex_c, px, 0).xyz * 2.0 - 1.0);
    let p = view_at(pos.xy, z);
    let last = vec2<i32>(occ.size.xy) - 1;
    let tolerance = max(occ.size.z, 1e-6);
    var sum = 0.0;
    var weight = 0.0;
    for (var j = -2; j <= 1; j = j + 1) {
        for (var i = -2; i <= 1; i = i + 1) {
            let q = clamp(px + vec2<i32>(i, j), vec2<i32>(0), last);
            let qz = textureLoad(tex_b, q, 0).r;
            if (qz < NOTHING) {
                continue;
            }
            let off = abs(dot(n, view_at(vec2<f32>(q) + 0.5, qz) - p));
            let w = exp(-off / tolerance);
            sum = sum + textureLoad(tex_a, q, 0).r * w;
            weight = weight + w;
        }
    }
    return vec4<f32>(sum / max(weight, 1e-6), 0.0, 0.0, 1.0);
}
