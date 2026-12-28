// An environment's reflections, blurred for each roughness
// (`environment.rs`): each level of the prefiltered
// image is the source seen in a mirror of that roughness (GGX, the view
// along the normal), its samples read from the source's halvings by how
// wide each is (Karis' filtered importance sampling), so a few dozen
// give a smooth level.

struct Prefilter {
    // x: roughness; y: the source's levels; z, w: the level drawn's size
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> pf: Prefilter;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;

const PI: f32 = 3.14159265;
const SAMPLES: u32 = 96u;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

// `environment::uv` and `direction`
fn env_uv(d: vec3<f32>) -> vec2<f32> {
    let phi = atan2(d.x, -d.z);
    let theta = acos(clamp(d.y, -1.0, 1.0));
    return vec2<f32>(phi / (2.0 * PI) + 0.5, theta / PI);
}

fn env_dir(uv: vec2<f32>) -> vec3<f32> {
    let theta = uv.y * PI;
    let phi = uv.x * 2.0 * PI - PI;
    return vec3<f32>(sin(theta) * sin(phi), cos(theta), -sin(theta) * cos(phi));
}

fn hammersley(i: u32, n: u32) -> vec2<f32> {
    var b = i;
    b = (b << 16u) | (b >> 16u);
    b = ((b & 0x55555555u) << 1u) | ((b & 0xAAAAAAAAu) >> 1u);
    b = ((b & 0x33333333u) << 2u) | ((b & 0xCCCCCCCCu) >> 2u);
    b = ((b & 0x0F0F0F0Fu) << 4u) | ((b & 0xF0F0F0F0u) >> 4u);
    b = ((b & 0x00FF00FFu) << 8u) | ((b & 0xFF00FF00u) >> 8u);
    return vec2<f32>(f32(i) / f32(n), f32(b) * 2.3283064365386963e-10);
}

@fragment
fn fs_prefilter(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(source, 0));
    let n = env_dir(p.xy / pf.params.zw);
    let r = pf.params.x;
    if (r < 0.01) {
        return vec4<f32>(textureSampleLevel(source, source_sampler, env_uv(n), 0.0).rgb, 1.0);
    }
    let a = r * r;
    // a frame round the normal
    var up = vec3<f32>(0.0, 1.0, 0.0);
    if (abs(n.y) > 0.999) {
        up = vec3<f32>(1.0, 0.0, 0.0);
    }
    let tx = normalize(cross(up, n));
    let ty = cross(n, tx);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var i = 0u; i < SAMPLES; i = i + 1u) {
        let xi = hammersley(i, SAMPLES);
        let phi = 2.0 * PI * xi.x;
        let cos_t = sqrt((1.0 - xi.y) / (1.0 + (a * a - 1.0) * xi.y));
        let sin_t = sqrt(1.0 - cos_t * cos_t);
        let h = normalize(tx * (sin_t * cos(phi)) + ty * (sin_t * sin(phi)) + n * cos_t);
        let l = normalize(2.0 * dot(n, h) * h - n);
        let nl = dot(n, l);
        if (nl > 0.0) {
            // the sample's share of the sphere against a texel's there
            let nh = max(dot(n, h), 0.0);
            let d = (a * a) / (PI * pow(nh * nh * (a * a - 1.0) + 1.0, 2.0));
            let pdf = d / 4.0;
            let omega_s = 1.0 / (f32(SAMPLES) * pdf + 1e-6);
            let sin_l = max(sqrt(1.0 - l.y * l.y), 1e-3);
            let omega_p = (2.0 * PI / size.x) * (PI / size.y) * sin_l;
            let lod = clamp(0.5 * log2(omega_s / omega_p) + 1.0, 0.0, pf.params.y - 1.0);
            sum = sum + textureSampleLevel(source, source_sampler, env_uv(l), lod).rgb * nl;
            weight = weight + nl;
        }
    }
    return vec4<f32>(sum / max(weight, 1e-6), 1.0);
}
