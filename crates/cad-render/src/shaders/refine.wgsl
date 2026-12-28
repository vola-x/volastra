// Refining the view while it is still (`refine.rs`):
// each frame, drawn a fraction of a pixel aside, is added to a running
// mean in linear light (`fs_add`, blended by the renderer at 1 / (k + 1)),
// and the mean is shown (`fs_show`). The frames come encoded for the
// screen (`scene.wgsl`'s `encode`): decoded to add, encoded to show, so
// an edge half over the background averages as light does.

@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn to_linear(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn to_screen(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

@fragment
fn fs_add(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(source, vec2<i32>(p.xy), 0);
    return vec4<f32>(to_linear(c.r), to_linear(c.g), to_linear(c.b), c.a);
}

@fragment
fn fs_show(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(source, vec2<i32>(p.xy), 0);
    return vec4<f32>(to_screen(c.r), to_screen(c.g), to_screen(c.b), c.a);
}
