// the app viewport shaders: background, shaded B-rep faces, translucent
// fills (datum planes), wide anti-aliased lines (edges, axes, grid, sketch
// geometry), and the ID pass for picking. One file so the layouts stay in
// one place; the Rust mirror is `renderer.rs`.

// Zebra stripes take their edges' softness from how fast they change
// across the screen (`fwidth`), in `shade`, which the face passes reach
// after discarding cut-away and hidden fragments: a discarded fragment
// still helps its neighbours' derivatives (it is demoted, not gone).
diagnostic(off, derivative_uniformity);

struct Globals {
    view_proj: mat4x4<f32>,
    // world to view space, where materials and matcaps are lit
    view: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    face_color: vec4<f32>,
    edge_color: vec4<f32>,
    selected_color: vec4<f32>,
    preselected_color: vec4<f32>,
    edge_selected_color: vec4<f32>,
    edge_preselected_color: vec4<f32>,
    created_color: vec4<f32>,
    // x, y: target size in device pixels; z: device pixels per logical pixel;
    // w: world units per device pixel at the camera target
    viewport: vec4<f32>,
    bg_top: vec4<f32>,
    bg_bottom: vec4<f32>,
    preselected_id: u32,
    selected_count: u32,
    created_count: u32,
    // a second pick id lit with preselected_id (a mate's other entity)
    preselected_also: u32,
    // x: shading (0 plain, 1 materials, 2 matcap, 3 zebra, 4 draft); y:
    // bodies' edges drawn; z: perspective; w: a section view cuts
    modes: vec4<u32>,
    // the section's plane, normal and offset: cut away where
    // dot(n, p) + w > 0; the cut faces' colour
    section: vec4<f32>,
    section_color: vec4<f32>,
    // Shadows and ambient occlusion (`effects.rs`): world
    // to the shadow map
    light_view_proj: mat4x4<f32>,
    // the light casting them, towards it (world): the studio's key
    shadow_light: vec4<f32>,
    // x: shadows; y: ambient occlusion; z: the shadow filter's taps a side
    effects: vec4<u32>,
    // x: a shadow map texel, world units; y: one over the map's side;
    // z: the shadow filter's step, texels
    shadow_params: vec4<f32>,
    // x, y: AO's textures' size; z: how far off a fragment's plane an AO
    // texel still counts for it (view units)
    occlusion: vec4<f32>,
    // a point on the screen and its view depth to its point in view
    // space (`effects::unproject`)
    unproject: vec4<f32>,
    // Draft Analysis: the pull (world) and the sine of
    // the draft angle; positive draft's colour, requires draft's,
    // negative draft's
    draft: vec4<f32>,
    draft_positive: vec4<f32>,
    draft_requires: vec4<f32>,
    draft_negative: vec4<f32>,
    // The ground: its centre (x, y), its height (z) and
    // half its width (w, 0 with none), world
    ground: vec4<f32>,
    // An environment lighting the Render look (`environment.rs`): x: on; z: its reflections' last level
    env: vec4<f32>,
    // its turn about the up, view to it: cos, sin
    env_turn: vec4<f32>,
    // its key: towards it (view space) and its half-size; its radiance
    // and whether it has one
    env_key: vec4<f32>,
    env_key_light: vec4<f32>,
    // its irradiance less the key, over pi: nine spherical harmonics
    env_sh: array<vec4<f32>, 9>,
    // wireframe's edges (modes.y 2)
    wire_color: vec4<f32>,
    // x: how many ids the id sets hold after the selected and the created,
    // lit as the hover is (the set a click would take);
    // y: what is lit through whatever is in front of it (`lit_through`):
    // 1 the selected, 2 the hovered (`Scene::through`)
    sets: vec4<u32>,
};

// flags.x bit 0: use object.color instead of globals.face_color
// flags.x bit 1: rolled back (dimmed)
// flags.x bit 2: error tint
// flags.x bit 3: a preview, see-through (the solid an extrude adds)
// flags.x bit 4: a mesh of bodies: lit as their materials or the matcap
// flags.x bit 5: has faces: its edges are bodies' edges (the Edges switch)
// flags.x bit 6: a body of it is see-through (a clear look): drawn again
//   in the clear passes
// flags.x bit 7: a ghost (with bit 3): a preview, fainter (what an
//   extension's view leaves out)
// flags.x bit 8: lit whole as hovered (an assembly's component, its row
//   pointed at in the tree)
// flags.x bit 9: a ghost (with bits 3 and 7) whose edges are faint too
// flags.x bit 11: a section's own cut faces, on its plane: never cut away
//   (`cut_away`)
// flags.z, flags.w: its first body's place in `look_table`, and how many
//   bodies it has there (w's low 16 bits) and faces with a look of their
//   own after them (its high 16 bits, `look_at`)
struct Object {
    model: mat4x4<f32>,
    color: vec4<f32>,
    flags: vec4<u32>,
    // a run of a part's bodies (`MeshBatch::bases`): what its faces',
    // edges' and vertices' indices (x, y, z) and its groups (w) count on
    // from; its pick ids and groups are held less these
    bases: vec4<u32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var matcap_tex: texture_2d<f32>;
@group(0) @binding(2) var matcap_sampler: sampler;
// The ids lit as selected, sorted, then those made by the running tool,
// sorted (`IdSets`): ID_ROW to a row, as many as there are
// (a uniform array held 256).
@group(0) @binding(3) var id_sets: texture_2d<u32>;
// An environment's reflections, a level for each roughness.
@group(0) @binding(4) var env_tex: texture_2d<f32>;
@group(0) @binding(5) var env_sampler: sampler;
const ID_ROW: u32 = 1024u;
// Every object's bodies' looks, two texels a body, LOOK_ROW to a row, as
// many as there are (a uniform array held 64, and the rest
// drew as the 64th): linear colour and whether it has a look (w: 0 none,
// else 1 plus its coat), then metallic, roughness, clear, solid (`looks.rs`).
@group(0) @binding(6) var look_table: texture_2d<f32>;
const LOOK_ROW: u32 = 1024u;
@group(1) @binding(0) var<uniform> object: Object;
// The nearest clear face's depth at each pixel (0 where none), from the
// clear-depth pass: a line behind it is drawn under the
// clear body, dimmed as what is behind it is; the rest over it, sharp.
@group(2) @binding(0) var clear_depth: texture_depth_2d;
// While a section view cuts: how many solids the cut is inside at each
// pixel (`fs_solid_count`), x the plain ones, y the dimmed ones
// (rolled back).
@group(2) @binding(1) var solid_count: texture_2d<f32>;
// Ambient occlusion: how much of the sky each AO texel
// sees, blurred, and the view depth it was worked out at (`fs_prepass`).
@group(2) @binding(2) var occlusion_tex: texture_2d<f32>;
@group(2) @binding(3) var occlusion_z: texture_2d<f32>;
// The shadow map (`fs_shadow`), compared through `shadow_sampler`.
@group(2) @binding(4) var shadow_map: texture_depth_2d;
@group(2) @binding(5) var shadow_sampler: sampler_comparison;
// The faces' depth as drawn, read by the edges drawn after them
// (`hidden_at_centre`); a stand-in while the faces are drawn.
@group(2) @binding(6) var face_depth: texture_depth_2d;

fn behind_clear(pos: vec4<f32>) -> bool {
    // reversed depth: behind it is the lesser
    return pos.z < textureLoad(clear_depth, vec2<i32>(pos.xy), 0);
}

// A section view: what is beyond its plane is cut away,
// the bodies' faces and edges alike (sketches, planes and the grid stay).
fn cut_away(p: vec3<f32>) -> bool {
    return globals.modes.w != 0u && (object.flags.x & 2048u) == 0u
        && dot(globals.section.xyz, p) + globals.section.w > 0.0;
}

// Whether `id` is among the `count` sorted ids from the `start`th of
// the id sets: a binary search, a few reads for thousands.
fn in_set(id: u32, start: u32, count: u32) -> bool {
    var lo = start;
    var hi = start + count;
    while (lo < hi) {
        let mid = (lo + hi) / 2u;
        let v = textureLoad(id_sets, vec2<i32>(i32(mid % ID_ROW), i32(mid / ID_ROW)), 0).x;
        if (v == id) {
            return true;
        }
        if (v < id) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return false;
}

fn is_selected(id: u32) -> bool {
    return in_set(id, 0u, globals.selected_count);
}

fn is_created(id: u32) -> bool {
    return in_set(id, globals.selected_count, globals.created_count);
}

// Hovered: the pick id under the pointer (and a mate's other entity), any
// of an object lit whole, or one of the set a click with the keys held
// would take.
fn is_preselected(id: u32) -> bool {
    return id != 0u && (globals.preselected_id == id || globals.preselected_also == id
        || (object.flags.x & 256u) != 0u
        || in_set(id, globals.selected_count + globals.created_count, globals.sets.x));
}

fn apply_highlight(base: vec4<f32>, id: u32) -> vec4<f32> {
    if (id == 0u) {
        return base;
    }
    var color = base;
    // Lit at full strength: a faint line (the edges a fillet picks from)
    // must show clearly when hovered or picked.
    if (is_selected(id)) {
        color = vec4<f32>(mix(color.rgb, globals.selected_color.rgb, globals.selected_color.a), 1.0);
    } else if (is_preselected(id)) {
        color = vec4<f32>(mix(color.rgb, globals.preselected_color.rgb, globals.preselected_color.a), 1.0);
    } else if (is_created(id)) {
        // what a running tool makes: tinted, see-through stays as it was
        color = vec4<f32>(mix(color.rgb, globals.created_color.rgb, globals.created_color.a), color.a);
    }
    return color;
}

// Lines light in the edge colours, wholly: a light edge tinted with the
// faces' see-through colours barely changes.
fn line_highlight(base: vec4<f32>, id: u32) -> vec4<f32> {
    if (id == 0u) {
        return base;
    }
    if (is_selected(id)) {
        return vec4<f32>(globals.edge_selected_color.rgb, 1.0);
    }
    if (is_preselected(id)) {
        return vec4<f32>(globals.edge_preselected_color.rgb, 1.0);
    }
    return base;
}

fn line_lit(id: u32) -> bool {
    return id != 0u && (is_selected(id) || is_preselected(id));
}

// ------------------------------------------------------------ background

struct BgOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) t: f32,
};

// One triangle covering the screen; t runs 0 at the top to 1 at the bottom.
@vertex
fn vs_background(@builtin(vertex_index) vi: u32) -> BgOut {
    var out: BgOut;
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    out.clip = vec4<f32>(x, y, 1.0, 1.0);
    out.t = 0.5 - 0.5 * y;
    return out;
}

// The theme's, an environment or not: the part
// stands out from it.
@fragment
fn fs_background(in: BgOut) -> @location(0) vec4<f32> {
    return mix(globals.bg_top, globals.bg_bottom, clamp(in.t, 0.0, 1.0));
}

// ---------------------------------------------------------------- meshes

struct MeshIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) pick_id: u32,
    @location(3) group: u32,
};

struct MeshOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) @interpolate(flat) pick_id: u32,
    @location(2) world_pos: vec3<f32>,
    @location(3) @interpolate(flat) group: u32,
};

// flags.y: the object's slot + 1, written over the slot a shared mesh's
// pick ids carry (instances of one part draw one mesh)
fn with_slot(id: u32) -> u32 {
    if (id == 0u || object.flags.y == 0u) {
        return id;
    }
    return (object.flags.y << 20u) | (id & 0xFFFFFu);
}

// A pick id as the part numbers it: the run's own index plus where the
// run's faces, edges or vertices start (`object.bases`).
fn rebase(id: u32) -> u32 {
    let kind = (id >> 18u) & 3u;
    let index = id & 0x3FFFFu;
    if (kind == 0u || index == 0u) {
        return id;
    }
    return (id & ~0x3FFFFu) | ((index + object.bases[kind - 1u]) & 0x3FFFFu);
}

@vertex
fn vs_mesh(in: MeshIn) -> MeshOut {
    var out: MeshOut;
    let world = object.model * vec4<f32>(in.position, 1.0);
    out.clip = globals.view_proj * world;
    out.world_normal = normalize((object.model * vec4<f32>(in.normal, 0.0)).xyz);
    out.world_pos = world.xyz;
    out.pick_id = with_slot(rebase(in.pick_id));
    out.group = in.group + object.bases.w;
    return out;
}

// What an extrude adds is previewed see-through over the part as it was,
// so the sketch driving it shows behind: `fs_mesh` leaves preview
// objects out and `fs_mesh_preview` draws them after the rest, blended,
// writing no depth. A cut's preview is its result, opaque, the faces it
// makes tinted.
const PREVIEW_OPACITY: f32 = 0.55;
const GHOST_OPACITY: f32 = 0.2;
const ASIDE_EDGES: f32 = 0.3;
// What a cut takes away, through what hides it: twice
// where it shows (its near and far sides), so a slot inside the part
// reads, but far fainter than where nothing hides it.
const XRAY_OPACITY: f32 = 0.2;

@fragment
fn fs_mesh(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if ((object.flags.x & 8u) != 0u || cut_away(in.world_pos)) {
        discard;
    }
    // a clear body is drawn after, over what is behind it
    if (fragment_clear(in) > 0.0) {
        discard;
    }
    return shade(in, true, front);
}

// `fs_mesh` for a run nothing shows through (`GpuBatch::solid`): the same
// colour, with nothing left out and nothing to blend, which is what lets the
// GPU leave every fragment another hides unshaded. On a big
// model most of what is drawn is hidden.
@fragment
fn fs_mesh_solid(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    return vec4<f32>(shade(in, true, front).rgb, 1.0);
}

// Wireframe: faces write their depth, for the edges drawn
// after them, and show nothing but a face hovered, picked or made by a
// running tool, faintly, lit as it is.
const WIRE_LIT_OPACITY: f32 = 0.35;
// Wireframe's edges a face hides: drawn this faint.
const WIRE_HIDDEN: f32 = 0.3;

@fragment
fn fs_mesh_wire(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // a curved face's outline where it turns away from the eye, which no
    // edge draws (a fuselage, a cylinder's sides): where the way to the eye
    // grazes it, about an edge's width wide, worked out before anything
    // leaves, as derivatives want
    let f = dot(normalize(in.world_normal), to_eye(in.world_pos));
    let across = abs(f) / max(fwidth(f), 1e-6);
    let rim = clamp(1.6 - across / max(globals.viewport.z, 1.0), 0.0, 1.0);
    if ((object.flags.x & 8u) != 0u || cut_away(in.world_pos)) {
        discard;
    }
    let id = in.pick_id;
    var out = vec4<f32>(0.0);
    if (is_selected(id) || is_preselected(id) || is_created(id)) {
        out = vec4<f32>(shade(in, false, front).rgb, WIRE_LIT_OPACITY);
    }
    if (rim > 0.0) {
        out = mix(out, vec4<f32>(globals.wire_color.rgb, 1.0), rim);
    }
    return out;
}

// While a section view cuts: as `fs_mesh`, and a solid's
// inside seen through the cut (its faces turned away, where the cut is
// inside a solid: `solid_count`) is the cut face: flat in the
// section colour, at the plane's depth, so what is inside the solid
// behind it (a hole's far edges) stays hidden as it would by a real cut
// face. Meshes are wound outward.
struct CutOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_mesh_cut(in: MeshOut, @builtin(front_facing) front: bool) -> CutOut {
    if ((object.flags.x & 8u) != 0u || cut_away(in.world_pos)) {
        discard;
    }
    if (fragment_clear(in) > 0.0) {
        discard;
    }
    var out: CutOut;
    let solid = (object.flags.x & 16u) != 0u && look_of(in.group, 1u).w > 0.5;
    if (!front && solid) {
        // seen through the part, not through the cut: hidden as before
        if (!cut_inside(vec2<i32>(in.clip.xy))) {
            discard;
        }
        let at = section_point(in.world_pos);
        let c = globals.view_proj * vec4<f32>(at, 1.0);
        out.depth = clamp(c.z / c.w, 0.0, 1.0);
        out.color = vec4<f32>(globals.section_color.rgb, 1.0);
        if ((object.flags.x & 2u) != 0u) {
            out.color.a = 0.25;
        }
        return out;
    }
    out.color = shade(in, true, front);
    out.depth = in.clip.z;
    return out;
}

// The solid-count pass, its fragments added up: from the cut on, a line of
// sight leaves each solid once more than it enters it where the cut is inside
// that solid, and as often where it is not. Which face is nearest says
// nothing: where two solids touch along a curved face, each has a mesh of its
// own there, and the one's faces poke through the other's.
@fragment
fn fs_solid_count(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec2<f32> {
    let solid = (object.flags.x & 16u) != 0u && look_of(in.group, 1u).w > 0.5;
    if (!solid || (object.flags.x & 8u) != 0u || cut_away(in.world_pos)
        || fragment_clear(in) > 0.0) {
        discard;
    }
    let one = select(1.0, -1.0, front);
    return select(vec2<f32>(one, 0.0), vec2<f32>(0.0, one), (object.flags.x & 2u) != 0u);
}

// Whether the cut at pixel `at` is inside a solid of the object's kind: a
// dimmed one's cut shows what is behind it, which a plain one would hide.
fn cut_inside(at: vec2<i32>) -> bool {
    let n = textureLoad(solid_count, at, 0);
    return select(n.x, n.y, (object.flags.x & 2u) != 0u) > 0.5;
}

// The way to the eye from `p` (world, unit length): to the eye's point in
// perspective, the view's own direction in an orthographic view. There
// the eye's point is no eye: zooming in moves it in (`Camera::eye`), past
// the nearer faces of what is zoomed into, and taken as the eye it turned
// those faces' backs to the view, a mirror at grazing, dark and bright by
// the zoom.
fn to_eye(p: vec3<f32>) -> vec3<f32> {
    if (globals.modes.z != 0u) {
        return normalize(globals.camera_pos.xyz - p);
    }
    return vec3<f32>(globals.view[0].z, globals.view[1].z, globals.view[2].z);
}

// Where the line of sight through `p` crosses the section's plane: from
// the eye in perspective, along the view otherwise.
fn section_point(p: vec3<f32>) -> vec3<f32> {
    let r = -to_eye(p);
    let n = globals.section.xyz;
    let across = dot(n, r);
    if (abs(across) < 1e-6) {
        return p;
    }
    return p - r * ((dot(n, p) + globals.section.w) / across);
}

// How clear the fragment's body is: rendered in its material, else 0.
fn fragment_clear(in: MeshOut) -> f32 {
    return clear_at(in.group, in.pick_id);
}

// Texel `t` (0, 1) of the look of the object's body `group`; zeros, no
// look, for a body with none in the table.
fn look_of(group: u32, t: u32) -> vec4<f32> {
    if (group >= (object.flags.w & 0xFFFFu)) {
        return vec4<f32>(0.0);
    }
    return look_texel(object.flags.z + group, t);
}

// Texel `t` of entry `e` of the look table (two texels an entry).
fn look_texel(e: u32, t: u32) -> vec4<f32> {
    let i = 2u * e + t;
    return textureLoad(look_table, vec2<u32>(i % LOOK_ROW, i / LOOK_ROW), 0);
}

// Texel `t` of the look the fragment of pick id `id` on body `group` shows:
// its face's own where it has one (a face's finish, the
// faces' numbers sorted after the bodies' looks, found by halving), else
// its body's.
fn look_at(group: u32, id: u32, t: u32) -> vec4<f32> {
    let n = object.flags.w >> 16u;
    if (n > 0u && ((id >> 18u) & 3u) == 1u) {
        let face = f32(id & 0x3FFFFu);
        let keys = object.flags.z + (object.flags.w & 0xFFFFu);
        var lo = 0u;
        var hi = n;
        while (lo < hi) {
            let mid = (lo + hi) / 2u;
            if (look_texel(keys + mid, 0u).x < face) {
                lo = mid + 1u;
            } else {
                hi = mid;
            }
        }
        if (lo < n && look_texel(keys + lo, 0u).x == face) {
            return look_texel(keys + n + lo, t);
        }
    }
    return look_of(group, t);
}

// How clear the object's body `group` is: rendered in its material, else 0.
fn clear_of(group: u32) -> f32 {
    return clear_at(group, 0u);
}

// How clear the fragment of pick id `id` on body `group` is (`look_at`).
fn clear_at(group: u32, id: u32) -> f32 {
    if ((object.flags.x & 16u) == 0u || globals.modes.x != 1u) {
        return 0.0;
    }
    if (look_at(group, id, 0u).w < 0.5) {
        return 0.0;
    }
    return look_at(group, id, 1u).z;
}

// The clear-depth pass: where the nearest clear face is, for the lines.
@fragment
fn fs_clear_depth(in: MeshOut) {
    if (fragment_clear(in) <= 0.0 || (object.flags.x & 8u) != 0u || cut_away(in.world_pos)) {
        discard;
    }
}

// Clear bodies, after the opaque ones and the lines behind
// them, before the rest, premultiplied, writing no depth: the faces
// turned away first, then those facing the eye, so a glass block shows
// its far side through its near one. Which way a face turns is its
// normal's, not its winding's.
@fragment
fn fs_mesh_clear_back(in: MeshOut) -> @location(0) vec4<f32> {
    return shade_clear_side(in, false);
}

@fragment
fn fs_mesh_clear_front(in: MeshOut) -> @location(0) vec4<f32> {
    return shade_clear_side(in, true);
}

fn shade_clear_side(in: MeshOut, front: bool) -> vec4<f32> {
    let clear = fragment_clear(in);
    if (clear <= 0.0 || (object.flags.x & 8u) != 0u || cut_away(in.world_pos)) {
        discard;
    }
    let n = normalize(in.world_normal);
    let view_dir = to_eye(in.world_pos);
    let facing = dot(n, view_dir) >= 0.0;
    if (facing != front) {
        discard;
    }
    let n_facing = select(-n, n, facing);
    let nv = normalize((globals.view * vec4<f32>(n_facing, 0.0)).xyz);
    var vv = vec3<f32>(0.0, 0.0, 1.0);
    if (globals.modes.z != 0u) {
        vv = normalize(-(globals.view * vec4<f32>(in.world_pos, 1.0)).xyz);
    }
    let a = look_at(in.group, in.pick_id, 0u);
    let b = look_at(in.group, in.pick_id, 1u);
    var out = shade_clear(a.rgb, b.x, b.y, clear, nv, vv);
    if (!front) {
        out = shade_clear_back(a.rgb, b.x, b.y, clear, nv, -nv, vv);
    }
    // picked or hovered: lit as such, and more solid to show it
    if (in.pick_id != 0u && (is_selected(in.pick_id) || is_preselected(in.pick_id))) {
        let lit = apply_highlight(vec4<f32>(out.rgb / max(out.a, 0.001), 1.0), in.pick_id);
        let cover = max(out.a, 0.6);
        out = vec4<f32>(lit.rgb * cover, cover);
    }
    if ((object.flags.x & 2u) != 0u) {
        out = out * 0.25;
    }
    return out;
}

@fragment
fn fs_mesh_preview(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (cut_away(in.world_pos)) {
        discard;
    }
    let color = shade(in, false, front);
    var opacity = PREVIEW_OPACITY;
    if ((object.flags.x & 128u) != 0u) {
        opacity = GHOST_OPACITY;
    }
    return vec4<f32>(color.rgb, color.a * opacity);
}

@fragment
fn fs_mesh_xray(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (cut_away(in.world_pos)) {
        discard;
    }
    let color = shade(in, false, front);
    return vec4<f32>(color.rgb, color.a * XRAY_OPACITY);
}

// What is picked or pointed at from a list (an assembly's mate, a
// component's row), where something is in front of it:
// its nearest faces alone, flat in its colour and a little darker where it
// turns away, so a shape buried in others still reads.
const THROUGH_OPACITY: f32 = 0.8;

fn lit_through(id: u32) -> bool {
    return id != 0u && (((globals.sets.y & 1u) != 0u && is_selected(id))
        || ((globals.sets.y & 2u) != 0u && (is_preselected(id) || is_created(id))));
}

// First where the nearest of them is, whatever hides it ...
@fragment
fn fs_through_depth(in: MeshOut) {
    if (!lit_through(in.pick_id) || cut_away(in.world_pos)) {
        discard;
    }
}

// ... then that, where a face drawn is in front of it.
@fragment
fn fs_through(in: MeshOut) -> @location(0) vec4<f32> {
    if (!lit_through(in.pick_id) || cut_away(in.world_pos)) {
        discard;
    }
    // reversed depth: behind it is the lesser; and a hair for rounding
    if (in.clip.z >= textureLoad(face_depth, vec2<i32>(in.clip.xy), 0) - 1e-6) {
        discard;
    }
    var color = globals.preselected_color.rgb;
    if ((globals.sets.y & 1u) != 0u && is_selected(in.pick_id)) {
        color = globals.selected_color.rgb;
    } else if (is_created(in.pick_id)) {
        color = globals.created_color.rgb;
    }
    let turned = abs(dot(normalize(in.world_normal), to_eye(in.world_pos)));
    return vec4<f32>(color * (0.45 + 0.55 * turned), THROUGH_OPACITY);
}

// Zebra stripes: upright bands round the room seen in
// the reflection, as the zebra matcap paints them (`looks.rs`), worked out
// at the pixel: 18 bands a turn, white where cos(18 θ) of the reflection's
// angle round the upright is above nought, θ taken as a power of
// (z + i x) so that no branch cut shows as a seam. Each band's edge is a
// pixel soft wherever it is; where the bands crowd closer than a pixel
// they fade to their grey rather than alias. A smooth join keeps the
// bands unbroken across it, a tangent one kinks them, a mere touch steps
// them.
fn zebra(nv: vec3<f32>, vv: vec3<f32>) -> f32 {
    let r = reflect(-vv, nv);
    let c = vec2<f32>(r.z, r.x) / max(length(vec2<f32>(r.z, r.x)), 1e-6);
    let c2 = vec2<f32>(c.x * c.x - c.y * c.y, 2.0 * c.x * c.y);
    let c4 = vec2<f32>(c2.x * c2.x - c2.y * c2.y, 2.0 * c2.x * c2.y);
    let c8 = vec2<f32>(c4.x * c4.x - c4.y * c4.y, 2.0 * c4.x * c4.y);
    let c16 = vec2<f32>(c8.x * c8.x - c8.y * c8.y, 2.0 * c8.x * c8.y);
    let f = c16.x * c2.x - c16.y * c2.y;
    let edge = max(fwidth(f), 1e-4);
    let band = clamp(0.5 + 0.5 * f / edge, 0.0, 1.0);
    let shade = 0.82 + 0.18 * nv.z;
    return (0.06 + 0.9 * band) * shade;
}

// Draft Analysis: the face's colour by its draft, from
// its own normal `n` (world; its outside, whichever side is seen): along
// the pull by at least the draft angle, positive; as far against it,
// negative; between, it requires draft. A face drafted exactly the angle
// is positive (a hair's give for the mesh's normals); a wall square to the
// pull requires draft whatever the angle, 0 too. Where a curved face
// crosses from one to another the change is a pixel soft.
const DRAFT_GIVE: f32 = 1e-4;

fn draft_color(n: vec3<f32>) -> vec3<f32> {
    let s = dot(n, globals.draft.xyz);
    let at = max(globals.draft.w - DRAFT_GIVE, DRAFT_GIVE);
    let soft = max(fwidth(s), 1e-6);
    let positive = clamp((s - at) / soft + 0.5, 0.0, 1.0);
    let negative = clamp((-at - s) / soft + 0.5, 0.0, 1.0);
    var c = mix(globals.draft_requires.rgb, globals.draft_positive.rgb, positive);
    return mix(c, globals.draft_negative.rgb, negative);
}

// The normal `n` of a triangle facing the eye (`front`, its winding's)
// or not, turned to the side of it the eye sees. The back of a face (a
// surface body's) lights as its own side. Which side is seen is the
// triangle's (meshes are wound outward), never the normal's:
// told by the normal, a surface whose normals face away, seen near
// edge-on (a tube seen end-on, all of it), was lit with its normals
// mirrored in the screen plane, the light upside down, so one surface of a
// mirrored pair was dark where its twin was lit, from every side. Past that the turn is smooth: an interpolated normal
// passes edge-on near a curved face's silhouette while its triangle still
// faces the eye, and flipped there it lit slivers apart from the face
// beside them; just past edge-on it is mirrored in the
// screen plane (equal to it at edge-on), well past it (a normal at odds
// with its winding) turned round.
fn seen(n: vec3<f32>, eye: vec3<f32>, front: bool) -> vec3<f32> {
    let side = select(-n, n, front);
    let facing = dot(side, eye);
    let mirrored = side - 2.0 * min(facing, 0.0) * eye;
    return normalize(mix(mirrored, -side, smoothstep(0.0, 0.35, -facing)));
}

// `effects`: shadows and AO fall on it: the opaque faces
// they were made from, not a preview drawn over them.
// `front`: its triangle faces the eye (`seen`).
fn shade(in: MeshOut, effects: bool, front: bool) -> vec4<f32> {
    var base = globals.face_color;
    if ((object.flags.x & 1u) != 0u) {
        base = object.color;
    }
    let n = normalize(in.world_normal);
    let view_dir = to_eye(in.world_pos);
    let n_facing = seen(n, view_dir, front);
    let nv = normalize((globals.view * vec4<f32>(n_facing, 0.0)).xyz);
    // how much of the key reaches it, and of the room; a rolled-back
    // feature (faint) takes neither
    var key = 1.0;
    var ao = 1.0;
    if (effects && (object.flags.x & 2u) == 0u) {
        key = shadow_at(in.world_pos, n_facing);
        ao = occlusion_at(in.clip, in.world_pos, nv);
    }
    var color: vec4<f32>;
    let bodies = (object.flags.x & 16u) != 0u;
    if (bodies && globals.modes.x != 0u) {
        // lit in view space, as a studio fixed to the camera
        var vv = vec3<f32>(0.0, 0.0, 1.0);
        if (globals.modes.z != 0u) {
            vv = normalize(-(globals.view * vec4<f32>(in.world_pos, 1.0)).xyz);
        }
        if (globals.modes.x == 4u) {
            // lit plainly, as the theme's faces are, so the shape reads
            let diffuse = max(dot(n_facing, normalize(globals.light_dir.xyz)), 0.0);
            let fill = max(dot(n_facing, view_dir), 0.0) * 0.25;
            color = vec4<f32>(draft_color(n) * (0.35 + 0.5 * diffuse + fill), base.a);
        } else if (globals.modes.x == 3u) {
            let v = zebra(nv, vv);
            color = vec4<f32>(v, v, v, base.a);
        } else if (globals.modes.x == 2u) {
            // a matcap: the image's point that faces the same way
            let uv = vec2<f32>(nv.x, -nv.y) * 0.49 + vec2<f32>(0.5, 0.5);
            let m = textureSampleLevel(matcap_tex, matcap_sampler, uv, 0.0).rgb;
            color = vec4<f32>(m * ao * key_shadow(nv, key), base.a);
        } else {
            let a = look_at(in.group, in.pick_id, 0u);
            let b = look_at(in.group, in.pick_id, 1u);
            var albedo = vec3<f32>(srgb_to_linear(base.r), srgb_to_linear(base.g), srgb_to_linear(base.b));
            var metallic = 0.0;
            var roughness = 0.55;
            var coat = 0.0;
            if (a.w > 0.5) {
                albedo = a.rgb;
                metallic = b.x;
                roughness = b.y;
                // twos over it count its grain among the object's (`push_looks`)
                let grain = floor((a.w - 1.0) * 0.5);
                coat = a.w - 1.0 - 2.0 * grain;
                if (GRAINED && grain > 0.0) {
                    let held = (object.flags.w & 0xFFFFu) + 2u * (object.flags.w >> 16u);
                    let w = wood(albedo, roughness, 2u * (object.flags.z + held) + 4u * (u32(grain) - 1u), in.world_pos, n);
                    albedo = w.color;
                    roughness = w.roughness;
                }
            }
            var look = encode(shade_look(albedo, metallic, roughness, coat, nv, vv, key, ao));
            // A shadow takes only the key's light from it, which may be
            // little of what lights it (an environment's share, a metal's
            // reflections of the room), and the tone curve flattens what is
            // left of that and of the occlusion on a pale or a saturated
            // colour: they hardly showed. So they go at least as dark as
            // the plain looks do, whatever it is made of.
            // Only where they fall: `looks::shade`, which has neither, stays
            // this one's twin. The faint occlusion of an open face is left
            // out: it is mostly AO's noise, and would blot a pale face.
            let keeps = min(ao / AO_FLOOR_FROM, 1.0) * key_shadow(nv, key);
            if (keeps < 1.0) {
                look = min(look, encode(shade_look(albedo, metallic, roughness, coat, nv, vv, 1.0, 1.0)) * keeps);
            }
            color = vec4<f32>(look, base.a);
        }
    } else {
        // two-sided lambert with a soft ambient term; AO darkens it all,
        // as it does a matcap, so a crease reads whichever way the light
        // falls
        let diffuse = max(dot(n_facing, normalize(globals.light_dir.xyz)), 0.0);
        let fill = max(dot(n_facing, view_dir), 0.0) * 0.25;
        let shade = 0.35 + 0.5 * diffuse + fill;
        color = vec4<f32>(base.rgb * shade * ao * key_shadow(nv, key), base.a);
    }
    // faces are opaque unless the object is rolled back
    if ((object.flags.x & 2u) != 0u) {
        color.a = color.a * 0.25;
    }
    if ((object.flags.x & 4u) != 0u) {
        color = vec4<f32>(mix(color.rgb, vec3<f32>(1.0, 0.2, 0.2), 0.4), color.a);
    }
    return apply_highlight(color, in.pick_id);
}

// -------------------------------------------- shadows and occlusion
// `effects.rs`.

// How dark a face turned full to the key goes in its shadow, on what is
// drawn: the studio key's share of the light in the plain looks (Studio, the
// matcaps), and the least any material goes in the Render look.
const KEY_SHADOW: f32 = 0.42;

// How much occlusion the Render look's least darkening starts from: less
// than this (1 is none) is left to the lighting alone.
const AO_FLOOR_FROM: f32 = 0.85;

// What a face of view normal `nv` keeps of its light where `key` of the
// key light reaches it: the less it faces the key, the less the key lit
// it, so a face turned away is not darkened twice. The key is the light the
// shadow map is cast by, the studio's or an environment's.
fn key_shadow(nv: vec3<f32>, key: f32) -> f32 {
    let towards = (globals.view * vec4<f32>(globals.shadow_light.xyz, 0.0)).xyz;
    return 1.0 - KEY_SHADOW * (1.0 - key) * max(dot(nv, towards), 0.0);
}

// How much of the key light reaches `p` (world), its side seen facing
// `n` (world): 1 lit, 0 in shadow, between at a shadow's soft edge.
fn shadow_at(p: vec3<f32>, n: vec3<f32>) -> f32 {
    if (globals.effects.x == 0u) {
        return 1.0;
    }
    // turned away from the key: in its own shadow, nothing to look up
    if (dot(n, globals.shadow_light.xyz) <= 0.0) {
        return 0.0;
    }
    // looked up a texel and a half off the face, on the light's side, so
    // the face does not shadow itself in stripes (acne)
    let q = p + n * (1.5 * globals.shadow_params.x);
    let c = globals.light_view_proj * vec4<f32>(q, 1.0);
    let uv = vec2<f32>(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || c.z > 1.0) {
        return 1.0;
    }
    let taps = globals.effects.z;
    let step = globals.shadow_params.y * globals.shadow_params.z;
    let middle = (f32(taps) - 1.0) * 0.5;
    var lit = 0.0;
    for (var j = 0u; j < taps; j = j + 1u) {
        for (var i = 0u; i < taps; i = i + 1u) {
            let o = (vec2<f32>(f32(i), f32(j)) - middle) * step;
            lit = lit + textureSampleCompareLevel(shadow_map, shadow_sampler, uv + o, c.z);
        }
    }
    return lit / f32(taps * taps);
}

// How much of the room reaches the fragment at `clip` (world point `p`,
// view normal `nv`): AO's texel there, or at half the pixels the four
// round it, each by how near and by how near its point is to the
// fragment's plane, so a silhouette takes no shade from what is behind it.
fn occlusion_at(clip: vec4<f32>, p: vec3<f32>, nv: vec3<f32>) -> f32 {
    if (globals.effects.y == 0u) {
        return 1.0;
    }
    let size = globals.occlusion.xy;
    let f = clip.xy * size / globals.viewport.xy - 0.5;
    let base = vec2<i32>(floor(f));
    let t = fract(f);
    let last = vec2<i32>(size) - 1;
    let pv = (globals.view * vec4<f32>(p, 1.0)).xyz;
    let tolerance = max(globals.occlusion.z, 1e-6);
    var sum = 0.0;
    var weight = 0.0;
    var nearest = 1.0;
    var nearest_off = 1e30;
    for (var j = 0; j < 2; j = j + 1) {
        for (var i = 0; i < 2; i = i + 1) {
            let q = clamp(base + vec2<i32>(i, j), vec2<i32>(0), last);
            let qz = textureLoad(occlusion_z, q, 0).r;
            let ndc = vec2<f32>((f32(q.x) + 0.5) / size.x * 2.0 - 1.0, 1.0 - (f32(q.y) + 0.5) / size.y * 2.0);
            let qv = vec3<f32>(ndc * (globals.unproject.xy + (-qz) * globals.unproject.zw), qz);
            let off = abs(dot(nv, qv - pv));
            let ao = textureLoad(occlusion_tex, q, 0).r;
            let near = select(1.0 - t.x, t.x, i == 1) * select(1.0 - t.y, t.y, j == 1);
            let w = (near + 1e-3) * exp(-off / tolerance);
            sum = sum + ao * w;
            weight = weight + w;
            if (off < nearest_off) {
                nearest_off = off;
                nearest = ao;
            }
        }
    }
    if (weight < 1e-12) {
        return nearest;
    }
    return sum / weight;
}

// What the shadow map and AO see: the opaque faces as `fs_mesh` draws
// them; not a preview, a rolled-back feature's (faint), a clear body or
// what a section cuts away.
fn in_effects(group: u32, p: vec3<f32>) -> bool {
    return (object.flags.x & 10u) == 0u && !cut_away(p) && clear_of(group) <= 0.0;
}

struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) @interpolate(flat) group: u32,
};

// The shadow pass: the faces seen from the key, depth only.
@vertex
fn vs_shadow(in: MeshIn) -> ShadowOut {
    var out: ShadowOut;
    let world = object.model * vec4<f32>(in.position, 1.0);
    out.clip = globals.light_view_proj * world;
    out.world_pos = world.xyz;
    out.group = in.group + object.bases.w;
    return out;
}

@fragment
fn fs_shadow(in: ShadowOut) {
    if (!in_effects(in.group, in.world_pos)) {
        discard;
    }
}

// The same of a run nothing shows through: where its faces are, and no
// fragment to shade.
@vertex
fn vs_shadow_solid(in: MeshIn) -> @builtin(position) vec4<f32> {
    return globals.light_view_proj * (object.model * vec4<f32>(in.position, 1.0));
}

// AO's prepass, at its share of the view's pixels: each pixel's normal
// turned to the eye (view space) and its view depth.
struct PrepassOut {
    @location(0) normal: vec4<f32>,
    @location(1) z: f32,
};

struct PrepassCutOut {
    @location(0) normal: vec4<f32>,
    @location(1) z: f32,
    @builtin(frag_depth) depth: f32,
};

// The normal `n` at `p` of a triangle facing the eye (`front`) or not,
// turned to the side seen as `shade` turns it (`seen`), along the view's
// true direction (`to_eye`): flipped outright by the direction to the
// eye's point, a face seen edge-on at the side of an orthographic view
// turned into its solid and came out wholly hidden, black.
fn prepass(p: vec3<f32>, n: vec3<f32>, front: bool) -> PrepassOut {
    var out: PrepassOut;
    let towards = seen(n, to_eye(p), front);
    let nv = normalize((globals.view * vec4<f32>(towards, 0.0)).xyz);
    out.normal = vec4<f32>(nv * 0.5 + 0.5, 1.0);
    out.z = (globals.view * vec4<f32>(p, 1.0)).z;
    return out;
}

@fragment
fn fs_prepass(in: MeshOut, @builtin(front_facing) front: bool) -> PrepassOut {
    if (!in_effects(in.group, in.world_pos)) {
        discard;
    }
    return prepass(in.world_pos, normalize(in.world_normal), front);
}

// `fs_prepass` of a run nothing shows through (`fs_mesh_solid`).
@fragment
fn fs_prepass_solid(in: MeshOut, @builtin(front_facing) front: bool) -> PrepassOut {
    return prepass(in.world_pos, normalize(in.world_normal), front);
}

// As `fs_mesh_cut`: a solid's inside seen through the cut is the cut face,
// at the plane.
@fragment
fn fs_prepass_cut(in: MeshOut, @builtin(front_facing) front: bool) -> PrepassCutOut {
    if (!in_effects(in.group, in.world_pos)) {
        discard;
    }
    var out: PrepassCutOut;
    let solid = (object.flags.x & 16u) != 0u && look_of(in.group, 1u).w > 0.5;
    if (!front && solid) {
        let full = in.clip.xy * globals.viewport.xy / globals.occlusion.xy;
        if (!cut_inside(vec2<i32>(full))) {
            discard;
        }
        let at = section_point(in.world_pos);
        let c = globals.view_proj * vec4<f32>(at, 1.0);
        // the cut face, a plane: the side of it the eye is on
        let made = prepass(at, globals.section.xyz, dot(globals.section.xyz, to_eye(at)) >= 0.0);
        out.normal = made.normal;
        out.z = made.z;
        out.depth = clamp(c.z / c.w, 0.0, 1.0);
        return out;
    }
    let made = prepass(in.world_pos, normalize(in.world_normal), front);
    out.normal = made.normal;
    out.z = made.z;
    out.depth = in.clip.z;
    return out;
}

// ---------------------------------------------------------------- ground
// `effects::ground`: a floor under the part that shows
// only what falls on it, the key's shadow and the occlusion round where
// the part meets it, darkening the theme's background; faded out to its
// edge.

struct GroundOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
};

@vertex
fn vs_ground(@builtin(vertex_index) vi: u32) -> GroundOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let g = globals.ground;
    let p = vec3<f32>(g.xy + corners[vi] * g.w, g.z);
    var out: GroundOut;
    out.clip = globals.view_proj * vec4<f32>(p, 1.0);
    out.world = p;
    return out;
}

// How dark the ground goes where none of the light reaches it, and the
// key's share of that light.
const GROUND_SHADE: f32 = 0.6;
const GROUND_KEY: f32 = 0.7;

@fragment
fn fs_ground(in: GroundOut) -> @location(0) vec4<f32> {
    let up = vec3<f32>(0.0, 0.0, 1.0);
    // the key's shadow, as far as the key lights the ground at all (a key
    // low over it lights it little)
    let lights = clamp(dot(up, globals.shadow_light.xyz) * 2.0, 0.0, 1.0);
    let shadow = (1.0 - shadow_at(in.world, up)) * lights;
    let nv = normalize((globals.view * vec4<f32>(up, 0.0)).xyz);
    let ao = occlusion_at(in.clip, in.world, nv);
    let dark = 1.0 - (1.0 - shadow * GROUND_KEY) * ao;
    let r = length(in.world.xy - globals.ground.xy) / max(globals.ground.w, 1e-6);
    let fade = 1.0 - smoothstep(0.4, 1.0, r);
    return vec4<f32>(0.0, 0.0, 0.0, clamp(dark * fade * GROUND_SHADE, 0.0, 1.0));
}

// AO's prepass: the ground is a face, so what stands on it shades it and
// it shades what stands on it.
@fragment
fn fs_ground_prepass(in: GroundOut) -> PrepassOut {
    // a plane: the side of it the eye is on
    let up = vec3<f32>(0.0, 0.0, 1.0);
    return prepass(in.world, up, dot(up, to_eye(in.world)) >= 0.0);
}

// ------------------------------------------------------------- materials
// Line for line `looks.rs` (environment, irradiance, shade, encode): a
// chip in the Materials tab shows what the view does. `key` (how much of
// the key softbox reaches the point) and `ao` (how much of the room) are
// the view's shadows and AO; a chip has both at 1.

fn srgb_to_linear(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn linear_to_srgb(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

const CEILING = vec3<f32>(0.78, 0.8, 0.84);
const HORIZON = vec3<f32>(0.46, 0.47, 0.5);
const FLOOR = vec3<f32>(0.24, 0.24, 0.25);

// the studio's lights: direction, half-size (radians), brightness
fn box_dir(i: u32) -> vec3<f32> {
    switch i {
        case 0u: { return normalize(vec3<f32>(-0.55, 0.62, 0.56)); }
        case 1u: { return normalize(vec3<f32>(0.86, 0.18, -0.47)); }
        case 2u: { return normalize(vec3<f32>(0.75, -0.35, 0.55)); }
        default: { return normalize(vec3<f32>(-0.8, -0.25, 0.3)); }
    }
}

fn box_size(i: u32) -> f32 {
    switch i {
        case 0u: { return 0.42; }
        case 1u: { return 0.2; }
        case 2u: { return 0.5; }
        default: { return 0.16; }
    }
}

fn box_power(i: u32) -> f32 {
    switch i {
        case 0u: { return 3.0; }
        case 1u: { return 2.0; }
        case 2u: { return 0.9; }
        default: { return 0.8; }
    }
}

// A light's power as it reaches the point: the key's (the first) by `key`.
fn box_reach(i: u32, key: f32) -> f32 {
    return box_power(i) * select(1.0, key, i == 0u);
}

fn environment(d: vec3<f32>, r: f32, key: f32) -> vec3<f32> {
    if (globals.env.x > 0.5) {
        return env_reflection(d, r, key);
    }
    let sky = mix(HORIZON, CEILING, smoothstep(0.0, 0.9, d.y));
    let ground = mix(HORIZON * 0.22, FLOOR, smoothstep(0.05, 0.75, -d.y));
    let edge = 0.05 + 0.6 * r;
    var c = mix(ground, sky, smoothstep(-edge, edge, d.y));
    c = mix(c, vec3<f32>(0.3), 0.6 * r * r);
    for (var i = 0u; i < 4u; i = i + 1u) {
        let a = acos(clamp(dot(d, box_dir(i)), -1.0, 1.0));
        let size = box_size(i);
        let soft = 0.04 + 1.1 * r;
        let k = 1.0 - smoothstep(size - 0.5 * soft, size + soft, a);
        let spread = (size * size) / ((size + 0.6 * soft) * (size + 0.6 * soft));
        c = c + vec3<f32>(box_reach(i, key) * k * spread);
    }
    return c;
}

fn irradiance(n: vec3<f32>, key: f32) -> vec3<f32> {
    if (globals.env.x > 0.5) {
        return env_irradiance(n, key);
    }
    var c = mix(FLOOR * 2.0, CEILING * 0.75, n.y * 0.5 + 0.5);
    for (var i = 0u; i < 4u; i = i + 1u) {
        let size = box_size(i);
        c = c + vec3<f32>(box_reach(i, key) * size * size * 1.6 * max(dot(n, box_dir(i)), 0.0));
    }
    return c;
}

// ------------------------------------------------------ environments
// `environment.rs`: an HDR image of a place, turned with
// the camera, its brightest light (the key) taken out of it and drawn as
// the studio draws its lights, so shadows fall from it.

const ENV_PI: f32 = 3.14159265;

// A view-space direction as the environment's own: turned back about
// the up.
fn env_turned(d: vec3<f32>) -> vec3<f32> {
    let c = globals.env_turn.x;
    let s = globals.env_turn.y;
    return vec3<f32>(d.x * c + d.z * s, d.y, d.z * c - d.x * s);
}

// `environment::uv`
fn env_uv(d: vec3<f32>) -> vec2<f32> {
    let phi = atan2(d.x, -d.z);
    let theta = acos(clamp(d.y, -1.0, 1.0));
    return vec2<f32>(phi / (2.0 * ENV_PI) + 0.5, theta / ENV_PI);
}

// What a mirror of roughness `r` sees along `d` (view space), less the key.
fn env_radiance(d: vec3<f32>, r: f32) -> vec3<f32> {
    let level = clamp(r, 0.0, 1.0) * globals.env.z;
    return textureSampleLevel(env_tex, env_sampler, env_uv(env_turned(d)), level).rgb;
}

// `environment`'s in an environment: its reflections and its key, the key
// by `key` (the shadows'), blurred as the studio's lights are.
fn env_reflection(d: vec3<f32>, r: f32, key: f32) -> vec3<f32> {
    var c = env_radiance(d, r);
    if (globals.env_key_light.w > 0.5) {
        let size = globals.env_key.w;
        let a = acos(clamp(dot(d, globals.env_key.xyz), -1.0, 1.0));
        let soft = 0.04 + 1.1 * r;
        let k = 1.0 - smoothstep(size - 0.5 * soft, size + soft, a);
        let spread = (size * size) / ((size + 0.6 * soft) * (size + 0.6 * soft));
        c = c + globals.env_key_light.rgb * (k * spread * key);
    }
    return c;
}

// `irradiance`'s in an environment (`environment::irradiance_sh`), the
// key's share by `key`.
fn env_irradiance(n: vec3<f32>, key: f32) -> vec3<f32> {
    let e = env_turned(n);
    var b = array<f32, 9>(
        0.282095,
        0.488603 * e.y,
        0.488603 * e.z,
        0.488603 * e.x,
        1.092548 * e.x * e.y,
        1.092548 * e.y * e.z,
        0.315392 * (3.0 * e.z * e.z - 1.0),
        1.092548 * e.x * e.z,
        0.546274 * (e.x * e.x - e.y * e.y),
    );
    var c = vec3<f32>(0.0);
    for (var i = 0u; i < 9u; i = i + 1u) {
        c = c + globals.env_sh[i].rgb * b[i];
    }
    c = max(c, vec3<f32>(0.0));
    if (globals.env_key_light.w > 0.5) {
        let size = globals.env_key.w;
        c = c + globals.env_key_light.rgb * (size * size * max(dot(n, globals.env_key.xyz), 0.0) * key);
    }
    return c;
}

// How much of a reflection the room's occlusion `ao` leaves, at the
// view's angle `nv` to the face and roughness `r` (Lagarde's fit): a
// mirror in a crease still shows what it faces. Never less than `ao`, the
// matte light's: what hides the room is lit itself, and the fit took a
// glossy face in a corner, seen at an angle, to black.
fn specular_occlusion(nv: f32, ao: f32, r: f32) -> f32 {
    let fit = pow(nv + ao, exp2(-16.0 * r - 1.0)) - 1.0 + ao;
    return clamp(max(fit, ao), 0.0, 1.0);
}

// `looks::shade_clear`: over what is behind, premultiplied (rgb, cover).
fn shade_clear(base: vec3<f32>, metallic: f32, roughness: f32, clear: f32, n: vec3<f32>, v: vec3<f32>) -> vec4<f32> {
    let r = max(roughness, 0.02);
    let nv = max(dot(n, v), 0.0);
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let f = f0 + (max(vec3<f32>(1.0 - r), f0) - f0) * pow(1.0 - nv, 5.0);
    let reflected = normalize(n * (2.0 * dot(n, v)) - v);
    let spec = environment(reflected, r, 1.0) * f;
    let diffuse = base * irradiance(n, 1.0) * (1.0 - metallic) * (vec3<f32>(1.0) - f);
    let cover = clamp((1.0 - clear) + clear * max(f.r, max(f.g, f.b)), 0.0, 1.0);
    let solid = encode(diffuse + spec);
    let shine = encode(spec);
    return vec4<f32>(solid * cover + shine * (1.0 - cover), cover);
}

// A clear body's face seen from inside: its reflections as seen
// (`n_seen`, toward the eye), but lit as the side it really turns to
// (`n`, away from the eye), so a far wall or the floor seen through the
// body reads in the shade, and covering at least BACK_COVER of what is
// behind it. Shaded as from outside it took the tone of what was round it
// and vanished, most of all on a light ground.
const BACK_COVER: f32 = 0.1;

fn shade_clear_back(base: vec3<f32>, metallic: f32, roughness: f32, clear: f32, n_seen: vec3<f32>, n: vec3<f32>, v: vec3<f32>) -> vec4<f32> {
    let r = max(roughness, 0.02);
    let nv = max(dot(n_seen, v), 0.0);
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let f = f0 + (max(vec3<f32>(1.0 - r), f0) - f0) * pow(1.0 - nv, 5.0);
    let reflected = normalize(n_seen * (2.0 * dot(n_seen, v)) - v);
    let spec = environment(reflected, r, 1.0) * f;
    let diffuse = base * irradiance(n, 1.0) * (1.0 - metallic) * (vec3<f32>(1.0) - f);
    let cover = clamp((1.0 - clear) + clear * max(max(f.r, max(f.g, f.b)), BACK_COVER), 0.0, 1.0);
    let solid = encode(diffuse + spec);
    let shine = encode(spec);
    return vec4<f32>(solid * cover + shine * (1.0 - cover), cover);
}

// `looks::COAT_ROUGHNESS`, `looks::coat_fresnel`: a clear lacquer.
const COAT_ROUGHNESS: f32 = 0.04;

fn coat_fresnel(nv: f32) -> f32 {
    return 0.04 + (1.0 - COAT_ROUGHNESS - 0.04) * pow(1.0 - nv, 5.0);
}

fn shade_look(base: vec3<f32>, metallic: f32, roughness: f32, coat: f32, n: vec3<f32>, v: vec3<f32>, key: f32, ao: f32) -> vec3<f32> {
    let r = max(roughness, 0.02);
    let nv = max(dot(n, v), 0.0);
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let f = f0 + (max(vec3<f32>(1.0 - r), f0) - f0) * pow(1.0 - nv, 5.0);
    let reflected = normalize(n * (2.0 * dot(n, v)) - v);
    let spec = environment(reflected, r, key) * f * specular_occlusion(nv, ao, r);
    let diffuse = base * irradiance(n, key) * (1.0 - metallic) * (vec3<f32>(1.0) - f) * ao;
    let fc = coat * coat_fresnel(nv);
    let gloss = environment(reflected, COAT_ROUGHNESS, key) * fc * specular_occlusion(nv, ao, COAT_ROUGHNESS);
    return (diffuse + spec) * (1.0 - fc) + gloss;
}

fn encode(c: vec3<f32>) -> vec3<f32> {
    let x = c * 0.8;
    let t = (x * (x * 2.51 + 0.03)) / (x * (x * 2.43 + 0.59) + 0.14);
    return vec3<f32>(linear_to_srgb(t.x), linear_to_srgb(t.y), linear_to_srgb(t.z));
}

@fragment
fn fs_mesh_id(in: MeshOut) -> @location(0) u32 {
    if (cut_away(in.world_pos)) {
        discard;
    }
    return in.pick_id;
}

// ----------------------------------------------------------------- fills

struct FillIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct FillOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_fill(in: FillIn) -> FillOut {
    var out: FillOut;
    out.clip = globals.view_proj * vec4<f32>(in.position, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_fill(in: FillOut) -> @location(0) vec4<f32> {
    return in.color;
}

// ------------------------------------------------------- data surfaces

// A value shown as colour on a surface or a slice (an extension's layers): the
// colour is the data's, from its palette, so the light
// only shapes it: a soft light from the eye, the same on both sides (a
// slice has no outside), never tinting it.
struct DataIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct DataOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_data(in: DataIn) -> DataOut {
    var out: DataOut;
    out.clip = globals.view_proj * vec4<f32>(in.position, 1.0);
    out.world_pos = in.position;
    out.normal = in.normal;
    out.color = in.color;
    return out;
}

@fragment
fn fs_data(in: DataOut) -> @location(0) vec4<f32> {
    let facing = abs(dot(normalize(in.normal), to_eye(in.world_pos)));
    let lit = 0.68 + 0.32 * facing;
    return vec4<f32>(in.color.rgb * lit, in.color.a);
}

// ----------------------------------------------------------- wide lines

// One instance per segment, expanded to a screen-aligned quad of
// `width` logical pixels plus a one-pixel feather for anti-aliasing.
struct LineIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) pick_id: u32,
    @location(4) width: f32,
    // flags: 1, at the far plane, behind every face (the sketch grid);
    // 2, shaded as a tube
    @location(5) background: u32,
    // how far its body's mesh strays, world (`LineSet::pulls`); negative,
    // no test at its centre line
    @location(6) pull: f32,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) @interpolate(flat) pick_id: u32,
    // signed distance from the centre line, device pixels
    @location(2) across: f32,
    @location(3) @interpolate(flat) half_width: f32,
    // where along the segment, for a section view's cut
    @location(4) world: vec3<f32>,
    @location(5) @interpolate(flat) tube: u32,
    // the point of its centre line beside this one, framebuffer pixels;
    // and the line's depth there, with its body's `pull` as a depth and
    // in framebuffer pixels: a negative pull, no test there
    // (`hidden_at_centre`)
    @location(6) @interpolate(linear) centre: vec2<f32>,
    @location(7) @interpolate(linear) tight: vec3<f32>,
};

@vertex
fn vs_line(@builtin(vertex_index) vi: u32, in: LineIn) -> LineOut {
    var out: LineOut;
    let wa = object.model * vec4<f32>(in.a, 1.0);
    let wb = object.model * vec4<f32>(in.b, 1.0);
    let ca = globals.view_proj * wa;
    let cb = globals.view_proj * wb;
    let half_px = 0.5 * globals.viewport.xy;
    let sa = ca.xy / ca.w * half_px;
    let sb = cb.xy / cb.w * half_px;
    var dir = sb - sa;
    let len = length(dir);
    if (len > 1e-4) {
        dir = dir / len;
    } else {
        dir = vec2<f32>(1.0, 0.0);
    }
    let normal = vec2<f32>(-dir.y, dir.x);
    // Hovered and picked lines are drawn wider, so they show whatever the
    // colours.
    let id = rebase(in.pick_id);
    // an object lit whole keeps its lines' width: a dense one's, each wider,
    // ran together over the model
    let itself = is_selected(id) || globals.preselected_id == id || globals.preselected_also == id
        || (object.flags.x & 256u) == 0u;
    let width = in.width + select(0.0, 2.0, line_lit(id) && itself);
    let half_width = 0.5 * width * globals.viewport.z;
    let reach = half_width + 2.0;
    // corners: 0 (a, -), 1 (a, +), 2 (b, -), 3 (b, +); a strip, so its
    // triangles are 0 1 2 and 2 1 3
    let corner = vi;
    let at_b = corner >= 2u;
    let side = select(-1.0, 1.0, (corner & 1u) == 1u);
    let base = select(ca, cb, at_b);
    let along = select(-1.0, 1.0, at_b) * 0.5;
    let offset = (normal * side * reach + dir * along) / half_px * base.w;
    // Pull lines towards the camera so edges win over the faces they bound,
    // by a few pixels' worth of world units: a fixed share of the depth range
    // was ~10 mm and let hidden edges poke out at corners.
    // Only depth moves; the position on screen stays.
    let world = select(wa, wb, at_b);
    let pull = 3.0 * globals.viewport.z * globals.viewport.w;
    // The clip-z row of view_proj runs along the view axis, towards the
    // camera, in both projections, depth being reversed (the nearer the
    // greater, `Camera::projection_matrix`; the eye can be behind an
    // orthographic scene point, so the way to the eye would not do).
    let m = globals.view_proj;
    let towards = normalize(vec3<f32>(m[0][2], m[1][2], m[2][2]));
    let pulled = m * vec4<f32>(world.xyz + towards * pull, 1.0);
    var z = pulled.z / pulled.w * base.w;
    // The sketch grid sits at the far plane (0, depth reversed), so it
    // draws only where no face is, in front of its plane or behind it.
    if ((in.background & 1u) == 1u) {
        z = 0.0;
    }
    // A body's edge is tested against the faces at its centre line too
    // (`hidden_at_centre`): its end's place on the screen, its depth and
    // how far its body's mesh strays, varying straight along it, as the
    // quad's depth does.
    out.tight = vec3<f32>(-1.0);
    out.centre = vec2<f32>(0.0);
    // (1024: an extension's surfaces are drawn over the faces, the depth
    // test alone then)
    if (in.pull >= 0.0 && (object.flags.x & 1056u) == 32u && base.w > 0.0) {
        let ndc = base.xy / base.w;
        out.centre = vec2<f32>(ndc.x + 1.0, 1.0 - ndc.y) * half_px;
        let held = m * vec4<f32>(world.xyz + towards * in.pull, 1.0);
        if (held.w > 0.0) {
            let depth = base.z / base.w;
            let across = length(vec3<f32>(m[0][0], m[1][0], m[2][0])) * half_px.x / base.w;
            out.tight = vec3<f32>(depth, held.z / held.w - depth, in.pull * across);
        }
    }
    out.clip = vec4<f32>(base.xy + offset, z, base.w);
    out.color = in.color;
    out.pick_id = with_slot(id);
    out.across = side * reach;
    out.half_width = half_width;
    out.world = world.xyz;
    out.tube = (in.background >> 1u) & 1u;
    return out;
}

// Lines behind a clear body, before it; the rest after it; lines drawn
// over everything (`fs_line`) take no notice of it.
@fragment
fn fs_line_under(in: LineOut) -> @location(0) vec4<f32> {
    if (!behind_clear(in.clip) || hidden_at_centre(in)) {
        discard;
    }
    return line_color(in);
}

// Wireframe's hidden edges, before the rest: a body's
// edges just where `fs_line_over` leaves them out, a face in front of the
// pixel or of the centre line, faint.
@fragment
fn fs_line_hidden(in: LineOut) -> @location(0) vec4<f32> {
    if ((object.flags.x & 32u) == 0u) {
        discard;
    }
    // reversed depth: behind it is the lesser
    let behind = in.clip.z < textureLoad(face_depth, vec2<i32>(in.clip.xy), 0);
    if (!behind && !hidden_at_centre(in)) {
        discard;
    }
    let color = line_color(in);
    return vec4<f32>(color.rgb, color.a * WIRE_HIDDEN);
}

// An edge lit through what is in front of it (`lit_through`): just where
// `fs_line_over` leaves it out. Not the edges of an object lit whole, whose
// faces show its shape: a small one's cover it.
@fragment
fn fs_line_through(in: LineOut) -> @location(0) vec4<f32> {
    if (!lit_through(in.pick_id) || ((object.flags.x & 256u) != 0u && !is_selected(in.pick_id))) {
        discard;
    }
    let behind = in.clip.z < textureLoad(face_depth, vec2<i32>(in.clip.xy), 0);
    if (!behind && !hidden_at_centre(in)) {
        discard;
    }
    return line_color(in);
}

@fragment
fn fs_line_over(in: LineOut) -> @location(0) vec4<f32> {
    if (behind_clear(in.clip) || hidden_at_centre(in)) {
        discard;
    }
    return line_color(in);
}

// Whether a face lies in front of a body's edge at its centre line, by more
// than the meshes can disagree there (`LineSet::pulls`) and the face's slope
// changes round it: then the whole width of the edge there is hidden. The
// depth test alone compares each pixel of the width with the face under it,
// so it pulls the edge a few pixels' worth towards the eye to keep it over
// the faces it bounds when they are seen aslant; whatever lay that close
// behind a face showed through it, centimetres on a big model seen whole
// (a hull's frames through its skin). So what shows no longer changes with
// the zoom. How far the meshes stray is square to the face, and seen aslant
// that much is deeper along the view: taken along it, the line where two
// bodies meet broke up round a corner.
fn hidden_at_centre(in: LineOut) -> bool {
    if (in.tight.y < 0.0) {
        return false;
    }
    let most = vec2<i32>(textureDimensions(face_depth)) - vec2<i32>(1);
    let c = clamp(vec2<i32>(floor(in.centre)), vec2<i32>(0), most);
    let z = textureLoad(face_depth, c, 0);
    let x0 = textureLoad(face_depth, max(c - vec2<i32>(1, 0), vec2<i32>(0)), 0);
    let x1 = textureLoad(face_depth, min(c + vec2<i32>(1, 0), most), 0);
    let y0 = textureLoad(face_depth, max(c - vec2<i32>(0, 1), vec2<i32>(0)), 0);
    let y1 = textureLoad(face_depth, min(c + vec2<i32>(0, 1), most), 0);
    // the face's depth carried from its pixel's centre to the line's along
    // its slope on that side: seen whole, a pixel of a big model is
    // centimetres, and a face seen aslant changes that much in depth across
    // half of one
    let f = in.centre - (vec2<f32>(c) + vec2<f32>(0.5));
    let gx = select(z - x0, x1 - z, f.x > 0.0);
    let gy = select(z - y0, y1 - z, f.y > 0.0);
    let there = z + gx * f.x + gy * f.y;
    // as much as the slope changes round it: nothing on a flat face, a
    // crease's turn (the edge's own, between its faces), and large where
    // another face's edge is beside it (the background, another body),
    // where the depth test alone decides
    let bend = max(abs(x1 + x0 - 2.0 * z), abs(y1 + y0 - 2.0 * z));
    // along the view, what strays square to a face sloping so
    let stray = length(vec2<f32>(in.tight.y, in.tight.z * length(vec2<f32>(gx, gy))));
    // reversed depth: the nearer the greater; and a hair for rounding
    return in.tight.x + stray < there - bend - 1e-6;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return line_color(in);
}

fn line_color(in: LineOut) -> vec4<f32> {
    let coverage = clamp(in.half_width + 0.5 - abs(in.across), 0.0, 1.0);
    if (coverage <= 0.0) {
        discard;
    }
    // Edges off: a body's edges show only hovered or picked
    if (globals.modes.y == 0u && (object.flags.x & 32u) != 0u && !line_lit(in.pick_id)) {
        discard;
    }
    // a body's edges beyond a section's plane go with its faces
    if ((object.flags.x & 32u) != 0u && cut_away(in.world)) {
        discard;
    }
    var color = line_highlight(in.color, in.pick_id);
    // wireframe: a body's edges in a colour that reads on the ground, no
    // face behind them
    if (globals.modes.y == 2u && (object.flags.x & 32u) != 0u && !line_lit(in.pick_id)) {
        color = vec4<f32>(globals.wire_color.rgb, color.a);
    }
    // a ghost's edges that are not to stand out (`Highlight::Aside`)
    if ((object.flags.x & 512u) != 0u && !line_lit(in.pick_id)) {
        color.a = color.a * ASIDE_EDGES;
    }
    if (in.tube == 1u) {
        // a tube lit from the eye: its colour along the middle, darker
        // to its sides, so crossing lines stay apart and a light one shows
        // on a light ground (no highlight: it would wash the colour out)
        let x = clamp(in.across / max(in.half_width, 0.5), -1.0, 1.0);
        let facing = sqrt(1.0 - x * x);
        color = vec4<f32>(color.rgb * (0.45 + 0.55 * facing), color.a);
    }
    return vec4<f32>(color.rgb, color.a * coverage);
}

@fragment
fn fs_line_id(in: LineOut) -> @location(0) u32 {
    // up to two pixels wider than drawn, so thin lines are easy to hit
    if (abs(in.across) > in.half_width + 2.0 || ((object.flags.x & 32u) != 0u && cut_away(in.world))) {
        discard;
    }
    // an edge hidden as drawn picks nothing either
    if (hidden_at_centre(in)) {
        discard;
    }
    return in.pick_id;
}
