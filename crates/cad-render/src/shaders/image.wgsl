// A picture laid flat in the model (a part's reference image): two triangles between its four corners, the picture
// sampled across them, see-through as its opacity says. It writes no depth
// and is drawn only in colour, never in the pick ids, so it takes no click.

// The start of scene.wgsl's globals, which this pipeline shares: the one
// matrix it reads.
struct Globals {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;

struct Image {
    // bottom-left, bottom-right, top-right, top-left; w unused
    corners: array<vec4<f32>, 4>,
    // x: opacity
    look: vec4<f32>,
};
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var picture_sampler: sampler;
@group(1) @binding(2) var<uniform> image: Image;

struct ImageOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_image(@builtin(vertex_index) i: u32) -> ImageOut {
    var order = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    // the picture's top row is its first
    var uvs = array<vec2<f32>, 4>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 0.0),
    );
    let k = order[i];
    var out: ImageOut;
    out.clip = globals.view_proj * vec4<f32>(image.corners[k].xyz, 1.0);
    out.uv = uvs[k];
    return out;
}

@fragment
fn fs_image(in: ImageOut) -> @location(0) vec4<f32> {
    let c = textureSample(picture, picture_sampler, in.uv);
    return vec4<f32>(c.rgb, c.a * image.look.x);
}
