// Wood (`grain.rs`): the colour and roughness of a point from
// where in its body it is, joined to `scene.wgsl`.
//
// The body is a piece of a tree: rings round a middle that lies off to one side
// of it and wanders along it, each ring darker towards its end. Faces along the
// grain show them as lines and arches, a face across it as arcs. Over them
// fibres, streaks along the grain, and pores, short dark strokes. Each is faded
// out as it comes to be finer than a pixel, to the middle of what it was, so
// nothing shimmers as the view moves and a part seen whole is its look's colour.

// Whether the pipeline draws wood. A shader with this in it is a fifth slower on
// a face that has none, though it is never run there: so the runs with none are
// drawn by pipelines made without it.
override GRAINED: bool = false;

fn wood_mix(h: u32) -> u32 {
    let s = h * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn wood_hash(p: vec3<i32>) -> u32 {
    return wood_mix(bitcast<u32>(p.x) + wood_mix(bitcast<u32>(p.y) + wood_mix(bitcast<u32>(p.z))));
}

fn wood_unit(h: u32) -> f32 {
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

// Smooth noise, -1 to 1.
fn wood_noise(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let x = i.x;
    let near = mix(
        mix(wood_unit(wood_hash(i)), wood_unit(wood_hash(vec3<i32>(x + 1, i.y, i.z))), w.x),
        mix(wood_unit(wood_hash(vec3<i32>(x, i.y + 1, i.z))), wood_unit(wood_hash(vec3<i32>(x + 1, i.y + 1, i.z))), w.x),
        w.y);
    let far = mix(
        mix(wood_unit(wood_hash(vec3<i32>(x, i.y, i.z + 1))), wood_unit(wood_hash(vec3<i32>(x + 1, i.y, i.z + 1))), w.x),
        mix(wood_unit(wood_hash(vec3<i32>(x, i.y + 1, i.z + 1))), wood_unit(wood_hash(vec3<i32>(x + 1, i.y + 1, i.z + 1))), w.x),
        w.y);
    return mix(near, far, w.z) * 2.0 - 1.0;
}

// How much of a detail `size` mm across is left where a pixel is `foot` mm.
fn wood_left(size: f32, foot: f32) -> f32 {
    return 1.0 - smoothstep(0.35, 1.1, foot / size);
}

struct Wood {
    color: vec3<f32>,
    roughness: f32,
};

fn wood_texel(e: u32, t: u32) -> vec4<f32> {
    let i = e + t;
    return textureLoad(look_table, vec2<u32>(i % LOOK_ROW, i / LOOK_ROW), 0);
}

// `e`: the texel its grain starts at in the look table; `world`: the point; `n`:
// its face's normal.
fn wood(base: vec3<f32>, roughness: f32, e: u32, world: vec3<f32>, n: vec3<f32>) -> Wood {
    let how = wood_texel(e, 0u);
    let along = wood_texel(e, 1u);
    let across = wood_texel(e, 2u);
    let centre = wood_texel(e, 3u).xyz;
    let boards = along.w;
    // where in the body, and how that changes from this pixel to the next
    let turn = transpose(mat3x3<f32>(object.model[0].xyz, object.model[1].xyz, object.model[2].xyz));
    let q = turn * (world - object.model[3].xyz) - centre;
    let up = cross(along.xyz, across.xyz);
    let frame = transpose(mat3x3<f32>(across.xyz, up, along.xyz));
    var p = frame * q;
    var dx = frame * (turn * dpdx(world));
    var dy = frame * (turn * dpdy(world));
    var seed = wood_hash(vec3<i32>(floor(centre * 4.0)));
    var joint = 0.0;
    let plies = across.w;
    // how squarely the grain is seen from its end, which is darker
    var end_on = abs(dot(turn * n, along.xyz));
    if (plies > 0.0) {
        // one layer's grain across the next's, a dark line of glue between
        let at = p.y / plies + 0.5;
        let ply = floor(at);
        let w = max(max(abs(dx.y), abs(dy.y)), 0.02) / plies;
        let edge = 0.5 - abs(at - ply - 0.5);
        joint = (1.0 - smoothstep(0.03, 0.03 + w, edge)) * min(1.0, 0.06 / w) * 0.55;
        seed = wood_mix(seed + bitcast<u32>(i32(ply)));
        if ((i32(ply) & 1) != 0) {
            p = p.zyx;
            dx = dx.zyx;
            dy = dy.zyx;
            end_on = abs(dot(turn * n, across.xyz));
        }
        // finer than a pixel, every other one
        end_on = mix(end_on, 0.5, smoothstep(0.4, 1.0, w));
    }
    // across the grain, and along it
    let foot = max(length(dx.xy), length(dy.xy));
    let run = max(abs(dx.z), abs(dy.z));

    if (boards > 0.0) {
        let k = floor(p.x / boards + 0.5);
        p.x = p.x - k * boards;
        seed = wood_mix(seed + bitcast<u32>(i32(k)));
        let edge = 0.5 * boards - abs(p.x);
        let line = 0.25;
        let w = max(max(abs(dx.x), abs(dy.x)), 0.05);
        joint = max(joint, (1.0 - smoothstep(line, line + w, edge)) * min(1.0, 2.0 * line / w));
    }
    let h1 = wood_unit(seed);
    let h2 = wood_unit(wood_mix(seed + 1u));
    let h3 = wood_unit(wood_mix(seed + 2u));
    // each piece from a place of its own along the tree
    let z = p.z + h3 * 9000.0;

    let rings = how.x;
    let wild = how.z;
    // the tree's middle, off below the piece and to one side, wandering
    let bend = vec2<f32>(
        wood_noise(vec3<f32>(z * 0.0035, 1.5 + h1 * 50.0, 0.5)),
        wood_noise(vec3<f32>(z * 0.0045, 9.5 + h2 * 50.0, 0.5)));
    var c = p.xy + vec2<f32>((h1 - 0.5) * 9.0, 6.0 + 9.0 * h2) * rings;
    c = c + bend * rings * (1.0 + 3.5 * wild);
    // and the tree is thicker towards its foot
    var r = length(c) + z * 0.006;
    let out = c / max(length(c), 0.001);
    r = r + wood_noise(vec3<f32>(c * 0.22 / rings, z * 0.006)) * rings * 1.6 * wild;
    r = r + wood_noise(vec3<f32>(c * 0.9 / rings, z * 0.022)) * rings * 0.28 * wild;
    // some years are better than others
    let years = r / rings + 0.55 * wood_noise(vec3<f32>(r / rings * 0.45, h1 * 90.0, 3.5));
    let year = fract(years);
    let wide = max(abs(dot(out, dx.xy)) + 0.006 * abs(dx.z), abs(dot(out, dy.xy)) + 0.006 * abs(dy.z)) / rings;
    let end = max(0.07, min(wide, 0.5));
    // late wood: darker and darker, then the next spring at once
    let late = pow(year, 2.6) * (1.0 - smoothstep(1.0 - end, 1.0, year));
    let that = 0.65 + 0.7 * wood_unit(wood_hash(vec3<i32>(i32(floor(years)), 7, 7)));
    var tone = (late * that - 0.24) * how.y * 1.5 * (1.0 - smoothstep(0.3, 0.9, wide));

    // broad streaks, then fibres, both long along the grain
    tone = tone + 0.16 * wood_noise(vec3<f32>(p.xy * 0.16, z * 0.0016)) * wood_left(6.0, foot);
    tone = tone + 0.13 * wood_noise(vec3<f32>(p.xy * 0.9, z * 0.012)) * wood_left(1.1, foot);
    tone = tone + 0.17 * wood_noise(vec3<f32>(p.xy * 3.6, z * 0.05)) * wood_left(0.28, foot);
    // a board is not just its neighbour's colour
    tone = tone + (h2 - 0.5) * 0.34;

    var rough = roughness;
    let fine = wood_left(0.7, foot);
    if (how.w > 0.0 && fine > 0.0) {
        // one stroke to a cell: more and wider where the year began
        let cell = vec3<f32>(0.62, 0.62, 9.0);
        let shift = f32(i32(floor(p.x / cell.x)) * 5 + i32(floor(p.y / cell.y)) * 3) * 2.3;
        let at = vec3<f32>(p.xy, z + shift) / cell;
        let id = wood_hash(vec3<i32>(floor(at)));
        let spring = 1.0 - smoothstep(0.12, 0.5, year);
        if (wood_unit(id) < how.w * (0.2 + 0.8 * spring)) {
            let f = fract(at);
            let k1 = wood_mix(id + 1u);
            let k2 = wood_mix(id + 2u);
            let mid = vec2<f32>(0.3 + 0.4 * wood_unit(k1), 0.3 + 0.4 * wood_unit(k2));
            let size = (0.07 + 0.09 * wood_unit(wood_mix(id + 3u))) * (0.7 + 0.5 * spring);
            let ends = smoothstep(0.02, 0.2, f.z) * (1.0 - smoothstep(0.6, 0.98, f.z));
            let far = length((f.xy - mid) * cell.xy) - size * sqrt(ends);
            // thinner than a pixel, as much fainter
            let soft = max(foot * 0.6, 0.03);
            let pore = (1.0 - smoothstep(-soft, soft, far)) * min(1.0, size / soft) * fine * step(0.01, ends);
            tone = tone + pore * 1.15;
            rough = min(rough + pore * 0.3, 1.0);
        }
    }
    tone = tone + joint * 1.3 + smoothstep(0.5, 1.0, end_on) * 0.36;
    // a wood darkens towards its own colour, not to grey
    let depth = pow(max(base, vec3<f32>(0.002)), vec3<f32>(clamp(tone, -0.6, 2.2) * 0.62));
    return Wood(min(base * depth, vec3<f32>(0.95)), rough);
}
