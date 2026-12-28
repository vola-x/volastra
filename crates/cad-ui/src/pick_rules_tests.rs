//! The basic picking rules every tool on the one panel holds, whatever
//! the tool: generated over
//! `cad_tools::ON_PANEL`, every input of every tool, in a new feature
//! and in one opened for editing. The frame holds them, so no tool has a
//! test of its own here:
//!
//! - hover lights exactly what a click would take, in the box that takes
//!   clicks, and nothing where a click takes nothing;
//! - a click adds it once; a click on a held pick takes it out;
//! - a pick is never held twice, in one box or across boxes;
//! - something taken out can be picked again, by the view, the tree or
//!   the Outliner, a sketch or curve taken out staying drawn and
//!   clickable;
//! - the view's picking keeps working whatever the view shows: a build
//!   that numbers the part afresh, a pick the engine named again.
//!
//! GPUI-free, through the mock kernel, which builds none of these: the
//! part's mesh is generated and put in the scene as a kernel's would be,
//! and what a build shows is put there as its reply would.

use crate::app_state::{AppState, Clicked, KernelReply, ModelPick, OpenDocument};
use crate::files::tests::state;
use cad_core::document::{
    Body, BodyKind, Feature, FeatureKind, ObjectStatus, ObjectSummary, RefAxis, RefPoint,
};
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::shape::{BodyElements, EdgeRange, FaceRange};
use cad_protocol::sketch::{GeoId, Geometry, GeometryItem, SketchState};
use cad_tools::{Pick, Tool};
use glam::DVec3;
use serde_json::{Value, json};

const W: f64 = 1200.0;
const H: f64 = 900.0;

/// The two sketches: one square each, on the top plane and over it.
const S1: &str = "Sketch1";
const S2: &str = "Sketch2";

/// The solid, the surface, and what made each.
const PAD: &str = "Pad";
const SKIN: &str = "Skin";

/// Runs a command as a click or a key does, the kernel's replies left
/// waiting: the mock knows none of the fixture, and its answers would
/// take it away (the frame's rules need none of them).
fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
    use cad_commands::CommandHandler;
    let spec = s
        .commands
        .get(id)
        .ok_or(cad_words::Text::verbatim("no such command"))?
        .id;
    s.execute(spec, args)
}

/// The name a body's faces show it by, its state as the part stands:
/// not its lasting id (its own name), which a feature's spec names it by,
/// as the engines name them.
fn shown(body: &str) -> ObjectName {
    ObjectName(format!("{body}#1"))
}

/// A quad's two triangles, `a b c d` round it.
fn quad(s: &mut TessellatedShape, corners: [[f32; 3]; 4], normal: [f32; 3]) -> (u32, u32) {
    let at = s.positions.len() as u32;
    s.positions.extend(corners);
    s.normals.extend([normal; 4]);
    let start = s.indices.len() as u32;
    s.indices.extend([at, at + 1, at + 2, at, at + 2, at + 3]);
    (start, 6)
}

/// The part as the kernel would mesh it: a 10 mm box (`Pad`, a solid of
/// six faces, twelve edges, eight vertices) and beside it a flat surface
/// (`Skin`, one face, four edges and vertices). `shift` numbers its
/// elements on from that: the same places, as a build that made
/// something before them would name them.
fn part_shape(shift: u32) -> TessellatedShape {
    let mut s = TessellatedShape::default();
    let (mut faces, mut edges) = (vec![], vec![]);
    let mut vertices: Vec<[f32; 3]> = vec![];
    let mut face = |s: &mut TessellatedShape, c: [[f32; 3]; 4], n: [f32; 3], body: &str| {
        let (start, count) = quad(s, c, n);
        faces.push(FaceRange {
            element: ElementName::default(),
            start,
            count,
            made_by: Some(body.into()),
            opens: None,
            body: Some(shown(body)),
            kind: None,
        });
    };
    let p = |x: f32, y: f32, z: f32| [x, y, z];
    // the box, 0..10 each way
    let box_corner = |i: usize| {
        p(
            (i & 1) as f32 * 10.0,
            (i >> 1 & 1) as f32 * 10.0,
            (i >> 2 & 1) as f32 * 10.0,
        )
    };
    for (c, n) in [
        ([0, 1, 3, 2], [0.0, 0.0, -1.0]),
        ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
        ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
        ([2, 3, 7, 6], [0.0, 1.0, 0.0]),
        ([0, 2, 6, 4], [-1.0, 0.0, 0.0]),
        ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
    ] {
        face(&mut s, c.map(box_corner), n, PAD);
    }
    let box_edges = [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in box_edges {
        edges.push([box_corner(a), box_corner(b)]);
    }
    vertices.extend((0..8).map(box_corner));
    // the surface, flat at z = 5, x 20..30
    let skin = [
        p(20.0, 0.0, 5.0),
        p(30.0, 0.0, 5.0),
        p(30.0, 10.0, 5.0),
        p(20.0, 10.0, 5.0),
    ];
    face(&mut s, skin, [0.0, 0.0, 1.0], SKIN);
    for i in 0..4 {
        edges.push([skin[i], skin[(i + 1) % 4]]);
    }
    vertices.extend(skin);
    // named, `shift` on: the box's first, as a kernel numbers bodies in
    // turn; shifted, the surface's come first, then the box's
    let n = |i: usize, count: usize| -> u32 {
        let skin_first = shift > 0;
        let (box_n, skin_n) = match count {
            7 => (6, 1),
            16 => (12, 4),
            _ => (8, 4),
        };
        let i = if skin_first {
            if i >= box_n { i - box_n } else { i + skin_n }
        } else {
            i
        };
        i as u32 + 1
    };
    let face_count = faces.len();
    for (i, f) in faces.iter_mut().enumerate() {
        f.element = ElementName(format!("Face{}", n(i, face_count)));
    }
    faces.sort_by_key(|f| f.element.index());
    s.result.faces = faces;
    let edge_count = edges.len();
    let mut named: Vec<(u32, [[f32; 3]; 2])> = edges
        .into_iter()
        .enumerate()
        .map(|(i, e)| (n(i, edge_count), e))
        .collect();
    named.sort_by_key(|(k, _)| *k);
    for (k, e) in named {
        let start = s.edge_positions.len() as u32;
        s.edge_positions.extend(e);
        s.result.edges.push(EdgeRange {
            element: ElementName(format!("Edge{k}")),
            start,
            count: 2,
            made_by: None,
            kind: None,
        });
    }
    let vertex_count = vertices.len();
    let mut placed: Vec<(u32, [f32; 3])> = vertices
        .into_iter()
        .enumerate()
        .map(|(i, v)| (n(i, vertex_count), v))
        .collect();
    placed.sort_by_key(|(k, _)| *k);
    s.vertex_positions = placed.into_iter().map(|(_, v)| v).collect();
    let (box_body, skin_body) = (
        BodyElements {
            body: Some(shown(PAD)),
            faces: 6,
            edges: 12,
            vertices: 8,
        },
        BodyElements {
            body: Some(shown(SKIN)),
            faces: 1,
            edges: 4,
            vertices: 4,
        },
    );
    s.result.bodies = if shift > 0 {
        vec![skin_body, box_body]
    } else {
        vec![box_body, skin_body]
    };
    s.result.vertex_count = s.vertex_positions.len() as u32;
    s.result.bbox = [[0.0, 0.0, 0.0], [30.0, 10.0, 10.0]];
    s
}

/// A square of four lines, `x0..x0+10` by `0..10`, in its sketch's plane.
fn square(x0: f64) -> SketchState {
    let c = [[x0, 0.0], [x0 + 10.0, 0.0], [x0 + 10.0, 10.0], [x0, 10.0]];
    SketchState {
        geometry: (0..4)
            .map(|i| GeometryItem {
                id: GeoId(i as i32),
                geometry: Geometry::Line {
                    start: c[i],
                    end: c[(i + 1) % 4],
                },
                construction: false,
            })
            .collect(),
        ..Default::default()
    }
}

fn row(name: &str, kind: FeatureKind) -> Feature {
    Feature {
        uses: vec![],
        name: name.into(),
        label: name.into(),
        kind,
        status: ObjectStatus::Ok,
        suppressed: false,
        visible: true,
        children: vec![],
        bodies: vec![],
    }
}

/// A part to pick from, as the kernel would show it: the box and the
/// surface, two sketches standing alone (shown), the standard planes, an
/// axis and a point; the view framed on it.
pub(crate) fn fixture() -> AppState {
    let mut s = state();
    furnish(&mut s);
    s
}

/// What [`fixture`] has, put into the part open in `s`, a sketch open in it
/// or not.
pub(crate) fn furnish(s: &mut AppState) {
    s.kernel_solids = true;
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    for (name, kind, visible) in [
        (PAD, FeatureKind::Extrude, true),
        (SKIN, FeatureKind::Other("Surface".into()), true),
        (S1, FeatureKind::Sketch, true),
        (S2, FeatureKind::Sketch, true),
    ] {
        d.state.objects.insert(
            name.into(),
            ObjectSummary {
                name: name.into(),
                label: name.into(),
                kind,
                visible,
                status: ObjectStatus::Ok,
                feature: Some(name.into()),
                shape: true,
            },
        );
    }
    let p = d.state.part.as_mut().unwrap();
    p.features = vec![
        row(PAD, FeatureKind::Extrude),
        row(SKIN, FeatureKind::Other("Surface".into())),
        row(S1, FeatureKind::Sketch),
        row(S2, FeatureKind::Sketch),
    ];
    p.tip = Some(S2.into());
    p.bodies = [(PAD, BodyKind::Solid), (SKIN, BodyKind::Surface)]
        .into_iter()
        .map(|(name, kind)| Body {
            role: Default::default(),
            name: shown(name),
            id: name.into(),
            label: name.into(),
            kind,
            visible: true,
            material: None,
            finish: None,
            mass: None,
            // a sheet too, or the sheet metal tools would not start
            sheet: (kind == BodyKind::Solid).then(|| cad_core::sheet_metal::SheetFacts {
                thickness: 2.0,
                rule: cad_core::sheet_metal::BendRule::K(0.4),
                radius: 2.0,
                bends: 0,
            }),
            from: None,
            made: None,
        })
        .collect();
    p.axes.push(RefAxis {
        name: "Axis1".into(),
        kept_label: "Axis1".into(),
        origin: [60.0, 0.0, 0.0],
        direction: [0.0, 0.0, 1.0],
        standard: false,
    });
    p.points.push(RefPoint {
        name: "Point1".into(),
        kept_label: "Point1".into(),
        at: [60.0, 10.0, 0.0],
        standard: false,
    });
    d.show_shape(&part, &part_shape(0));
    let top = cad_render::overlays::frame_of(cad_core::document::OriginPlane::Top);
    let mut over = top;
    over[0] += DVec3::Z * 20.0;
    for (name, frame) in [(S1, top), (S2, over)] {
        let sketch = square(40.0);
        d.regions
            .insert(name.into(), cad_sketch::regions::Regions::find(&sketch));
        d.sketches.insert(name.into(), (sketch, frame));
    }
    d.camera
        .fit(DVec3::new(-5.0, -5.0, -5.0), DVec3::new(65.0, 15.0, 25.0));
}

/// What can be clicked in the fixture, each as the view's hover gives it
/// and as its click sends it (a face with where it was clicked).
#[derive(Clone, Debug)]
struct Candidate {
    hover: ModelPick,
    args: Value,
    /// Where it is on screen, for those the view finds by a ray (a
    /// sketch's curve): picked again there once taken out.
    pixel: Option<(f64, f64)>,
}

fn candidates(d: &OpenDocument) -> Vec<Candidate> {
    let part = d.state.part.as_ref().unwrap().name.clone();
    let shape = d.scene.source(&part).unwrap().clone();
    let mut out = vec![];
    let element = |o: &ObjectName, e: &str, at: Option<[f64; 3]>| {
        let mut args = json!({ "object": o.as_str(), "element": e });
        if let Some(at) = at {
            args["at"] = json!(at);
        }
        Candidate {
            hover: ModelPick::Element(o.clone(), ElementName(e.into())),
            args,
            pixel: None,
        }
    };
    for f in &shape.result.faces {
        let tris = &shape.indices[f.start as usize..(f.start + f.count) as usize];
        let mut c = [0.0; 3];
        for i in tris {
            let p = shape.positions[*i as usize];
            for k in 0..3 {
                c[k] += p[k] as f64 / tris.len() as f64;
            }
        }
        out.push(element(&part, f.element.as_str(), Some(c)));
    }
    for e in &shape.result.edges {
        out.push(element(&part, e.element.as_str(), None));
    }
    for v in 1..=shape.vertex_positions.len() {
        out.push(element(&part, &format!("Vertex{v}"), None));
    }
    for sketch in [S1, S2] {
        let name = ObjectName::from(sketch);
        let (state, frame) = &d.sketches[&name];
        let at = |p: [f64; 2]| frame[0] + frame[1] * p[0] + frame[2] * p[1];
        for g in &state.geometry {
            let Geometry::Line { start, end } = g.geometry else {
                continue;
            };
            let mid = at([(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0]);
            let mut c = element(&name, &format!("Geo{}", g.id.0), None);
            c.pixel = d.camera.project(mid, W, H);
            out.push(c);
            for (r, _) in crate::app_state::sketch_points(g) {
                if let Some(e) = r.element() {
                    out.push(element(&name, e.as_str(), None));
                }
            }
        }
        out.push(element(&name, "Region1", None));
        out.push(Candidate {
            hover: ModelPick::Object(name.clone()),
            args: json!({ "object": sketch }),
            pixel: None,
        });
    }
    for plane in d.all_planes() {
        out.push(Candidate {
            hover: ModelPick::Object(plane.name.clone()),
            args: json!({ "object": plane.name.as_str() }),
            pixel: None,
        });
    }
    for o in ["Axis1", "Point1"] {
        out.push(Candidate {
            hover: ModelPick::Object(o.into()),
            args: json!({ "object": o }),
            pixel: None,
        });
    }
    out
}

/// The picks a tool holds now, by input, as the panel lists them.
fn held(s: &AppState) -> Vec<(&'static str, Pick)> {
    let t = s.active().unwrap().feature_tool.as_ref().unwrap();
    let on = t.contract.as_ref().unwrap();
    let o = crate::tool_bind::options_of(t);
    on.tool
        .inputs_now(&o)
        .flat_map(|i| on.inputs.of(i.id).iter().map(move |p| (i.id, p.clone())))
        .collect()
}

/// Every pick the tool holds, by input, to say what it holds.
fn listed(s: &AppState) -> String {
    held(s)
        .iter()
        .map(|(i, p)| format!("{i}:{}/{}", p.at.object, p.at.element.as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// How many of `input`'s picks stand for `pick`'s place.
fn holding(s: &AppState, input: &str, pick: &Pick) -> usize {
    held(s)
        .iter()
        .filter(|(i, p)| *i == input && same(s, p, pick))
        .count()
}

/// Whether two picks are one thing: the same name, or a body by any of
/// its names (its lasting id, the name its faces show it by).
fn same(s: &AppState, a: &Pick, b: &Pick) -> bool {
    if a.at == b.at {
        return true;
    }
    let d = s.active().unwrap();
    let id = |p: &Pick| crate::app_state::ops::body_id(d, &p.at.object);
    a.element == cad_tools::Element::Body && b.element == cad_tools::Element::Body && id(a) == id(b)
}

/// Whether the view lights `c` under the pointer, as it lights a hover:
/// a face, edge or vertex of a shape by the shader's pre-selection (and a
/// body or a feature taken whole by its faces), a sketch's curve, point
/// or region, a sketch, a plane, an axis or a point by the hover the
/// view draws them by.
fn lit(d: &OpenDocument, c: &Candidate) -> bool {
    match &c.hover {
        ModelPick::Element(o, e) => match d.scene.slot_of(o) {
            Some(slot) => {
                let id = e
                    .parse()
                    .map(|(kind, index)| cad_render::PickId::element(slot, kind, index).encode());
                let whole = d.tool_hover.as_ref().is_some_and(|p| {
                    matches!(
                        p.element,
                        cad_tools::Element::Body | cad_tools::Element::Feature
                    )
                });
                d.scene.preselected.is_some()
                    && d.scene.preselected == id
                    && (!whole || d.hover_lit.fill.is_some())
            }
            None => d.hover_element.as_ref() == Some(&(o.clone(), e.clone())) && d.sketch_shown(o),
        },
        ModelPick::Object(o) => d.hover.as_ref() == Some(o),
    }
}

/// Nothing lit under the pointer.
fn nothing_lit(d: &OpenDocument) -> bool {
    d.scene.preselected.is_none() && d.hover_element.is_none() && d.hover.is_none()
}

/// The pointer over `c`, and the frame the view would draw.
fn hover(s: &mut AppState, c: &Candidate) {
    let at = c.args.get("at").and_then(|a| {
        let a = a.as_array()?;
        Some(DVec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?))
    });
    s.set_hover_pick_at(Some(c.hover.clone()), at);
    let theme = s.theme.clone();
    crate::viewport_scene::sync_frame(s.active_mut().unwrap(), &theme, W, H);
}

fn click(s: &mut AppState, c: &Candidate) {
    run(s, "selection.set", c.args.clone()).unwrap();
}

/// Clicks go into `input`.
fn activate(s: &mut AppState, input: &str) {
    run(s, "feature.pick_box", json!({ "input": input })).unwrap();
}

/// What a click on `c` would put in `input`, if it would: the pick as the
/// input would hold it.
fn takes_into(s: &mut AppState, c: &Candidate, input: &str) -> Option<Pick> {
    match s.click_would(&c.args) {
        Clicked::Toggled {
            input: i,
            toggled: crate::tool_model::Toggled::In,
            pick,
        } if i == input => Some(pick),
        _ => None,
    }
}

/// Whether `input` takes any number of picks, a sketch's row giving it
/// all its curves.
fn takes_many(s: &AppState, input: &str) -> bool {
    let t = s.active().unwrap().feature_tool.as_ref().unwrap();
    let o = crate::tool_bind::options_of(t);
    let on = t.contract.as_ref().unwrap();
    on.tool.input(&o, input).is_some_and(|i| {
        i.count.most().is_none()
            && on
                .tool
                .view_takes(&o, i.id)
                .looks_for(cad_tools::Kind::Curve)
    })
}

/// The tool's inputs as they exist now.
fn inputs_now(s: &AppState) -> Vec<&'static str> {
    let t = s.active().unwrap().feature_tool.as_ref().unwrap();
    let on = t.contract.as_ref().unwrap();
    let o = crate::tool_bind::options_of(t);
    on.tool.inputs_now(&o).map(|i| i.id).collect()
}

/// `tool` started on the fixture with nothing selected, waiting; editing,
/// its feature opened for editing as the engine would answer: the spec it
/// would build from `picks` (one per input it takes them for), the part
/// before it.
fn start(tool: &'static Tool, edited: bool) -> Result<AppState, cad_words::Text> {
    let mut s = fixture();
    run(&mut s, "selection.clear", Value::Null)?;
    run(&mut s, tool.id, Value::Null)?;
    if s.active().unwrap().feature_tool.is_none() {
        return Err(cad_words::Text::verbatim("it did not start"));
    }
    if !edited {
        return Ok(s);
    }
    // what a new one holds once given something in every box it can be,
    // and as much more as it wants to build
    for round in 0..4 {
        for input in inputs_now(&s) {
            let wants = {
                let t = s.active().unwrap().feature_tool.as_ref().unwrap();
                let o = crate::tool_bind::options_of(t);
                let on = t.contract.as_ref().unwrap();
                on.statuses(&o)
                    .iter()
                    .any(|(i, st)| *i == input && (st.wants_more() || round == 0))
            };
            if !wants {
                continue;
            }
            activate(&mut s, input);
            let cands = candidates(s.active().unwrap());
            if let Some(c) = cands
                .iter()
                .find(|c| takes_into(&mut s, c, input).is_some())
            {
                click(&mut s, c);
            }
        }
    }
    let t = s.active().unwrap().feature_tool.as_ref().unwrap();
    if t.waiting() {
        return Err(cad_words::Text::verbatim(
            "the fixture gives it too little to build",
        ));
    }
    // its bodies by their lasting ids, as an engine's spec or call names
    // them; its call, once its tool is moved
    let call = t.build().ok_or(cad_words::Text::verbatim(
        "it says it can build and has nothing to send",
    ))?;
    let (key, built) = ("call", serde_json::to_string(&call));
    let built = built.map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    let built = [PAD, SKIN].iter().fold(built, |built, b| {
        built.replace(&format!("\"{}\"", shown(b)), &format!("\"{b}\""))
    });
    let spec: Value =
        serde_json::from_str(&built).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    s.feature_cancel();
    let d = s.active_mut().unwrap();
    let doc = d.id;
    let part = d.state.part.as_ref().unwrap().name.clone();
    let p = d.state.part.as_mut().unwrap();
    p.features.push(row(
        "Edited",
        FeatureKind::Other(tool.title.english().into()),
    ));
    p.tip = Some("Edited".into());
    let got: cad_protocol::methods::feature::GetResult = serde_json::from_value(json!({
        "feature": "Edited",
        "label": "Edited1",
        key: spec,
        "anchor": [0.0, 0.0, 0.0],
        "axis": [0.0, 0.0, 1.0],
    }))
    .map_err(|e| cad_words::Text::verbatim(format!("its spec reads back: {e}")))?;
    s.apply_reply(KernelReply::FeatureLoaded {
        doc,
        got: Box::new(got),
    });
    if s.active().unwrap().feature_tool.is_none() {
        return Err(cad_words::Text::verbatim(format!(
            "no edit opens on its spec {spec}"
        )));
    }
    // the part before it, as the engine sends it for every edit
    s.apply_reply(KernelReply::EditBefore {
        doc,
        body: part,
        feature: "Edited".into(),
        shape: part_shape(0),
        show: false,
    });
    Ok(s)
}

/// The view shows what a build of the tool shows, the part's elements
/// numbered afresh (as a preview, a body before them, or an edit's part
/// as it was built), the tool's picks still named on the part before it.
fn renumbered(s: &mut AppState) {
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    if d.before_tool.is_none() {
        let kept = d.scene.source_shared(&part);
        d.before_tool = Some((part.clone(), kept));
    }
    d.tool_shown = true;
    d.show_shape(&part, &part_shape(1));
}

/// The engine names `input`'s picks of the part again, on the feature the
/// part was built through (a fillet's, a boundary's, a fill's names on
/// what it builds on).
fn renamed(s: &mut AppState, input: &'static str) {
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    let t = d.feature_tool.as_mut().unwrap();
    let on = t.contract.as_mut().unwrap();
    let names: Vec<_> = on
        .inputs
        .of(input)
        .iter()
        .map(|p| {
            let mut r = p.at.clone();
            if r.object == part {
                r.object = PAD.into();
            }
            r
        })
        .collect();
    on.rename(input, names);
}

/// `c` named as the renumbered view shows it.
fn as_renumbered(d: &OpenDocument, c: &Candidate) -> Candidate {
    let part = d.state.part.as_ref().unwrap().name.clone();
    let ModelPick::Element(o, e) = &c.hover else {
        return c.clone();
    };
    let Some((kind, index)) = e.parse() else {
        return c.clone();
    };
    if *o != part {
        return c.clone();
    }
    let (box_n, skin_n) = match kind {
        cad_core::ids::ElementKind::Face => (6, 1),
        cad_core::ids::ElementKind::Edge => (12, 4),
        cad_core::ids::ElementKind::Vertex => (8, 4),
    };
    let i = index as usize - 1;
    let k = if i >= box_n { i - box_n } else { i + skin_n } + 1;
    let name = ElementName(format!(
        "{}{k}",
        e.as_str().trim_end_matches(|ch: char| ch.is_ascii_digit())
    ));
    let mut args = c.args.clone();
    args["element"] = json!(name.as_str());
    Candidate {
        hover: ModelPick::Element(o.clone(), name),
        args,
        pixel: None,
    }
}

/// What kind of thing a candidate is, to check each kind an input takes
/// (a model's face, edge or vertex; a sketch's curve, point or region; a
/// sketch, plane, axis or point by its row).
fn kind_of(d: &OpenDocument, c: &Candidate) -> String {
    match &c.hover {
        ModelPick::Element(o, e) => {
            let what = e.as_str().trim_end_matches(|ch: char| ch.is_ascii_digit());
            if d.is_sketch(o) {
                format!("sketch {what}")
            } else {
                what.to_owned()
            }
        }
        ModelPick::Object(o) if d.is_sketch(o) => "sketch".into(),
        ModelPick::Object(o) if d.plane_of(o).is_some() => "plane".into(),
        ModelPick::Object(o) => o.to_string(),
    }
}

/// What a click on `c` does to `input` (in, or out of it), and the pick
/// as `input` holds it: none where it does nothing there.
fn toggles(
    s: &mut AppState,
    c: &Candidate,
    input: &str,
) -> Option<(crate::tool_model::Toggled, Pick)> {
    use crate::tool_model::Toggled;
    match s.click_would(&c.args) {
        Clicked::Toggled {
            input: i,
            toggled: t @ (Toggled::In | Toggled::Out),
            pick,
        } if i == input => Some((t, pick)),
        _ => None,
    }
}

/// The kinds of thing `input` takes in the fixture as the tool starts
/// (or opens), each with the first candidate of it.
fn kinds(s: &mut AppState, input: &str) -> Vec<(String, Candidate)> {
    activate(s, input);
    let mut out: Vec<(String, Candidate)> = vec![];
    for c in candidates(s.active().unwrap()) {
        let kind = kind_of(s.active().unwrap(), &c);
        if out.iter().any(|(k, _)| *k == kind) {
            continue;
        }
        match toggles(s, &c, input) {
            // a sketch's curve standing for its sketch in this box (a
            // profile's): the view gives the sketch
            // there, the sketch's own candidate
            Some((_, p))
                if matches!(c.hover, ModelPick::Element(..))
                    && p.element == cad_tools::Element::Sketch => {}
            Some(_) => out.push((kind, c)),
            None => {}
        }
    }
    out
}

/// The rules for one input of a running tool, on `c`: every way it is
/// broken, said.
fn check_input(
    s: &mut AppState,
    tool: &str,
    input: &'static str,
    c: &Candidate,
    out: &mut Vec<String>,
) {
    let mut fail = |what: String| out.push(format!("{tool} › {input}: {what}"));
    activate(s, input);
    let cands = candidates(s.active().unwrap());
    let Some((toggled, pick)) = toggles(s, c, input) else {
        fail(format!("{:?} no longer goes in or out", c.hover));
        return;
    };
    // hover lights what a click would take
    hover(s, c);
    if !lit(s.active().unwrap(), c) {
        fail(format!(
            "{:?} hovered does not light, yet a click takes it",
            c.hover
        ));
    }
    // and nothing where a click takes nothing
    if let Some(refused) = cands.iter().find(|r| !s.click_would(&r.args).takes()) {
        hover(s, refused);
        if !nothing_lit(s.active().unwrap()) {
            fail(format!(
                "{:?} hovered lights, yet a click takes nothing",
                refused.hover
            ));
        }
    }
    // held already (an edit's): a click on it takes it out
    let mut pick = pick;
    if toggled == crate::tool_model::Toggled::Out {
        let before = holding(s, input, &pick);
        click(s, c);
        if holding(s, input, &pick) + 1 != before {
            fail(format!("a click on {:?} held did not take it out", c.hover));
            return;
        }
        // (held in another box as itself too, a click takes it out of that
        // box next, not into this one: no box holds what another does)
        // what a click adds now (a body by the name its faces show it by,
        // where the edit held it by its id)
        match toggles(s, c, input) {
            Some((_, p)) => pick = p,
            None => return,
        }
    }
    // a click adds it once
    let before = holding(s, input, &pick);
    click(s, c);
    if holding(s, input, &pick) != before + 1 {
        fail(format!(
            "a click on {:?} did not add it once as {}/{}: {}",
            c.hover,
            pick.at.object,
            pick.at.element.as_str(),
            listed(s)
        ));
        return;
    }
    // hovered, held, it lights too (a click takes it out), its box taking
    // clicks (it may have moved them on, once it had what it needs)
    activate(s, input);
    hover(s, c);
    if !lit(s.active().unwrap(), c) {
        fail(format!("{:?} held and hovered does not light", c.hover));
    }
    // a click on it takes it out
    click(s, c);
    if holding(s, input, &pick) != before {
        fail(format!("a click on {:?} held did not take it out", c.hover));
        return;
    }
    let c = &c.clone();
    // never held twice across boxes: clicked with each other box taking
    // clicks, it goes nowhere else (out of its own, where that box takes
    // clicks together with it)
    click(s, &c);
    for other in inputs_now(s).into_iter().filter(|i| *i != input) {
        activate(s, other);
        click(s, &c);
        // (a face is the feature that made it in a pattern's or a Mirror's
        // Features and its body in their Bodies to change: two things, though
        // the body is named as the feature)
        let apart = |i: &str, p: &Pick| {
            use cad_tools::Element::{Body, Feature};
            let kinds = [p.element, pick.element];
            (i == "only" || input == "only")
                && (kinds == [Feature, Body] || kinds == [Body, Feature])
        };
        let all = held(s)
            .iter()
            .filter(|(i, p)| same(s, p, &pick) && !apart(i, p))
            .count();
        if all > 1 {
            fail(format!(
                "{:?} clicked with {other} taking clicks is held {all} times",
                c.hover
            ));
        }
        // back as it was: in `input` alone (and out of a box that took the
        // sketch a curve stands for there)
        let stood =
            |p: &Pick| p.element == cad_tools::Element::Sketch && p.at.object == pick.at.object;
        let holders: Vec<&'static str> = held(s)
            .into_iter()
            .filter(|(i, p)| same(s, p, &pick) || (*i != input && stood(p)))
            .map(|(i, _)| i)
            .collect();
        for i in holders {
            let index = held(s)
                .iter()
                .filter(|(j, _)| *j == i)
                .position(|(_, p)| same(s, p, &pick) || (i != input && stood(p)));
            if let Some(index) = index {
                run(
                    s,
                    "feature.remove_pick",
                    json!({ "input": i, "index": index }),
                )
                .unwrap();
            }
        }
        activate(s, input);
        click(s, &c);
    }
    activate(s, input);
    // taken out by its ×, picked again by the view
    let index = held(s)
        .iter()
        .filter(|(i, _)| *i == input)
        .position(|(_, p)| same(s, p, &pick));
    if let Some(index) = index {
        run(
            s,
            "feature.remove_pick",
            json!({ "input": input, "index": index }),
        )
        .unwrap();
        if holding(s, input, &pick) != 0 {
            fail("its × did not take it out".into());
        }
        // a sketch the engine hid as the feature took it stays drawn and
        // clickable where it is
        if let ModelPick::Element(o, _) = &c.hover
            && s.active().unwrap().is_sketch(o)
        {
            let d = s.active_mut().unwrap();
            if let Some(obj) = d.state.objects.get_mut(o) {
                obj.visible = false;
            }
            if !d.sketch_shown(o) {
                fail(format!("{o} taken out is not drawn"));
            }
            if let Some((x, y)) = c.pixel
                && s.model_pick(x, y, W, H) != Some(c.hover.clone())
            {
                fail(format!(
                    "{:?} taken out is not under the pointer where it is drawn: {:?}",
                    c.hover,
                    s.model_pick(x, y, W, H)
                ));
            }
        }
        activate(s, input);
        click(s, &c);
        if holding(s, input, &pick) != 1 {
            fail(format!(
                "{:?} taken out by its × is not picked again",
                c.hover
            ));
            return;
        }
    }
    // by the tree or the Outliner: a body's row, a sketch's, a plane's,
    // an axis's or a point's; a sketch's row gives its curves where they
    // are taken (as one selected first does)
    let row = match (&c.hover, pick.element) {
        // the Outliner's row: the body as it lists it
        (_, cad_tools::Element::Body) => {
            let d = s.active().unwrap();
            let id = crate::app_state::ops::body_id(d, &pick.at.object);
            let listed = d
                .bodies()
                .iter()
                .find(|b| b.id == id)
                .map(|b| b.name.to_string())
                .unwrap_or_else(|| pick.at.object.to_string());
            Some(("selection.body", json!({ "body": listed })))
        }
        (ModelPick::Object(o), _) => Some(("selection.set", json!({ "object": o.as_str() }))),
        // where many curves are taken (a boundary's, a fill's)
        (ModelPick::Element(o, _), cad_tools::Element::Curve { .. })
            if s.active().unwrap().is_sketch(o) && takes_many(s, input) =>
        {
            Some(("selection.set", json!({ "object": o.as_str() })))
        }
        _ => None,
    };
    if let Some((command, args)) = row {
        activate(s, input);
        click(s, &c);
        if holding(s, input, &pick) != 0 {
            fail(format!("{:?} clicked again is still held", c.hover));
        }
        run(s, command, args.clone()).unwrap();
        // (a sketch's row picks it whole where that is taken)
        let whole = |s: &AppState| match &c.hover {
            ModelPick::Element(o, _) => held(s)
                .iter()
                .any(|(i, p)| *i == input && p.at.object == *o && p.at.element.as_str().is_empty()),
            _ => false,
        };
        if holding(s, input, &pick) != 1 && !whole(s) {
            fail(format!(
                "{command} {args} does not pick {:?} again: {}",
                c.hover,
                listed(s)
            ));
        }
    }
    // whatever the view shows: numbered afresh, a click on it where it
    // shows takes it out, and a click on what the view now names as it
    // was named takes nothing of it; the pick named again by the engine,
    // the same
    if matches!(
        pick.element,
        cad_tools::Element::Face(_) | cad_tools::Element::Edge(_) | cad_tools::Element::Vertex
    ) && holding(s, input, &pick) == 1
    {
        activate(s, input);
        renumbered(s);
        let shown = as_renumbered(s.active().unwrap(), &c);
        let out = |s: &mut AppState, c: &Candidate| {
            matches!(
                s.click_would(&c.args),
                Clicked::Toggled {
                    toggled: crate::tool_model::Toggled::Out,
                    pick: p,
                    ..
                } if p.at == pick.at
            )
        };
        if !out(s, &shown) {
            fail(format!(
                "{:?} as the view shows it now would not take it out: {:?}",
                shown.hover,
                s.click_would(&shown.args)
            ));
        }
        if out(s, &c) {
            fail(format!(
                "{:?}, another place as the view shows it now, would take out what was {:?}",
                c.hover, c.hover
            ));
        }
        renamed(s, input);
        hover(s, &shown);
        if !lit(s.active().unwrap(), &shown) {
            fail(format!(
                "{:?} as the view shows it now does not light under the pointer",
                shown.hover
            ));
        }
        let count = held(s).len();
        click(s, &shown);
        if held(s).len() != count - 1 {
            fail(format!(
                "{:?} as the view shows it now, held by another name, was not taken out: {}",
                shown.hover,
                listed(s)
            ));
        }
    }
}

/// Every tool on the one panel, new and edited,
/// holds the basic picking rules in every input it has as it starts.
/// What starts a tool and is no contract's own id: the same tool another
/// way round. Extruded Cut's was how a tool first stopped the app.
const STARTED_ANOTHER_WAY: &[&str] = &[
    "feature.cut",
    "feature.chamfer",
    "feature.surface_extrude",
    "feature.cut_loft",
    "feature.surface_loft",
    "feature.cut_revolve",
    "feature.surface_revolve",
    "feature.cut_sweep",
    "feature.surface_sweep",
    "feature.cut_bodies",
];

/// Every value an option can be set to, as `feature.option` takes it.
fn values(opt: &cad_tools::Opt) -> Vec<Value> {
    match &opt.kind {
        cad_tools::OptKind::OneOf { choices, .. } => {
            choices.iter().map(|c| json!({ opt.id: c.id })).collect()
        }
        cad_tools::OptKind::Switch { .. } => {
            vec![json!({ opt.id: true }), json!({ opt.id: false })]
        }
        // words of the user's: no `feature.option` sets them
        cad_tools::OptKind::Text => vec![],
    }
}

/// A tool has what it says it has: not waiting and not held, it has a call
/// or a spec to build, or `send` builds nothing and the tool stalls.
fn holds_up(s: &AppState, name: &str, failures: &mut Vec<String>) {
    let Some(t) = s.active().and_then(|d| d.feature_tool.as_ref()) else {
        return;
    };
    if !t.waiting() && !t.held() && t.build().is_none() {
        failures.push(format!("{name}: not waiting, and nothing to build from"));
    }
}

/// Every tool, however it is started, on whatever is selected as it starts
/// (nothing, each kind of thing the fixture has, each two kinds), then each
/// of its options, stops nothing: a panic on the UI thread takes the app with
/// it, with no word. The frame above starts every tool with
/// nothing selected, so Extruded Cut's first build, asked for before its
/// target had followed its selection, got past it.
#[test]
fn every_tool_starts_on_any_selection_and_takes_any_option() {
    let base = fixture();
    let d = base.active().unwrap();
    let mut each: Vec<(String, Candidate)> = vec![];
    for c in candidates(d) {
        let kind = kind_of(d, &c);
        if !each.iter().any(|(k, _)| *k == kind) {
            each.push((kind, c));
        }
    }
    let mut selections: Vec<Vec<&(String, Candidate)>> = vec![vec![]];
    for (i, a) in each.iter().enumerate() {
        selections.push(vec![a]);
        for b in &each[i + 1..] {
            selections.push(vec![a, b]);
        }
    }
    let on_panel = cad_tools::ON_PANEL.iter().map(|t| (t.id, Some(*t)));
    let another_way = STARTED_ANOTHER_WAY.iter().map(|id| (*id, None));
    let mut failures = vec![];
    let mut opened = 0;
    for (id, tool) in on_panel.chain(another_way) {
        // one app a tool, not a selection: each starts kernel threads that stay,
        // and a process runs out of them
        let mut s = fixture();
        for selection in &selections {
            let kinds: Vec<&str> = selection.iter().map(|(k, _)| k.as_str()).collect();
            let name = format!("{id} on {kinds:?}");
            // said first: a panic ends the test with this the last line
            eprintln!("{name}");
            run(&mut s, "selection.clear", Value::Null).unwrap();
            for (i, (_, c)) in selection.iter().enumerate() {
                let mut args = c.args.clone();
                if i > 0 {
                    args["extend"] = json!(true);
                }
                // what the selection will not take is no selection to try
                let _ = run(&mut s, "selection.set", args);
            }
            // refused, it says why and starts nothing
            if run(&mut s, id, Value::Null).is_err() {
                continue;
            }
            // Delete Body on a body acts at once, its reply left waiting: a
            // fresh part for the next
            if s.active().unwrap().feature_tool.is_none() {
                s = fixture();
                continue;
            }
            opened += 1;
            holds_up(&s, &name, &mut failures);
            let tool = tool.or_else(|| {
                let t = s.active().unwrap().feature_tool.as_ref()?;
                t.contract.as_ref().map(|on| on.tool)
            });
            for opt in tool.map_or(&[][..], |t| t.options) {
                for value in values(opt) {
                    // refused where it does not apply: that is not a stop
                    let _ = run(&mut s, "feature.option", value.clone());
                    holds_up(&s, &format!("{name}, {value}"), &mut failures);
                }
            }
            // gone whatever a cancel would wait for: no reply comes here
            let _ = run(&mut s, "feature.cancel", Value::Null);
            s.active_mut().unwrap().feature_tool = None;
        }
    }
    eprintln!("{opened} tools opened");
    // refused every time, this would pass and hold nothing
    assert!(opened > 200, "only {opened} tools opened");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn every_tool_on_the_panel_holds_the_picking_rules() {
    let mut failures = vec![];
    let mut skipped = vec![];
    for tool in cad_tools::ON_PANEL {
        for edited in [false, true] {
            let name = format!("{}{}", tool.title, if edited { " (edited)" } else { "" });
            let inputs = match start(tool, edited) {
                Ok(s) => inputs_now(&s),
                Err(why) if edited => {
                    skipped.push(format!("{name}: {why}"));
                    continue;
                }
                Err(why) => {
                    failures.push(format!("{name}: {why}"));
                    continue;
                }
            };
            // each input on the tool as it starts (or opens), each kind
            // of thing it takes there
            for input in inputs {
                let Ok(mut s) = start(tool, edited) else {
                    continue;
                };
                let kinds = kinds(&mut s, input);
                if kinds.is_empty() {
                    eprintln!("{name} › {input}: nothing in the fixture it takes");
                }
                for (kind, c) in kinds {
                    eprintln!("{name} › {input}: {kind} ({:?})", c.hover);
                    let Ok(mut s) = start(tool, edited) else {
                        continue;
                    };
                    check_input(&mut s, &name, input, &c, &mut failures);
                }
            }
        }
    }
    for s in &skipped {
        eprintln!("not checked: {s}");
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// A body shows by the name of the feature that last changed
/// it, so that feature's row in the tree names both. A pattern and a Mirror of
/// features take it as the feature, selected first or clicked while they run
/// (a Cut or a Combine is picked no other way); of bodies, and a tool that takes
/// bodies, as the body.
#[test]
fn the_row_of_a_feature_a_body_shows_by_is_the_feature_where_features_are_taken() {
    use cad_tools::Element;
    let named = || {
        let mut s = fixture();
        let part = s.active_mut().unwrap().state.part.as_mut().unwrap();
        part.bodies[0].name = PAD.into();
        run(&mut s, "selection.clear", Value::Null).unwrap();
        s
    };
    let of = |s: &AppState, input: &str| -> Vec<(Element, String)> {
        held(s)
            .into_iter()
            .filter(|(i, _)| *i == input)
            .map(|(_, p)| (p.element, p.at.object.to_string()))
            .collect()
    };
    let row = |s: &mut AppState| run(s, "selection.set", json!({ "object": PAD })).unwrap();
    // Mirror starts on Bodies: this is of its
    // Features box, as the patterns'
    let start = |s: &mut AppState, tool: &str| {
        run(s, tool, Value::Null).unwrap();
        if tool == "feature.mirror" {
            run(s, "feature.option", json!({ "of": "features" })).unwrap();
        }
    };
    let feature = vec![(Element::Feature, PAD.to_owned())];
    let body = vec![(Element::Body, PAD.to_owned())];
    for tool in [
        "feature.linear_pattern",
        "feature.circular_pattern",
        "feature.mirror",
    ] {
        // selected first
        let mut s = named();
        row(&mut s);
        start(&mut s, tool);
        assert_eq!(of(&s, "features"), feature, "{tool}, selected first");
        // clicked while it runs: in, out, in
        let mut s = named();
        start(&mut s, tool);
        for want in [&feature, &vec![], &feature] {
            row(&mut s);
            assert_eq!(&of(&s, "features"), want, "{tool}, clicked");
        }
        // of bodies
        run(&mut s, "feature.option", json!({ "bodies": true })).unwrap();
        row(&mut s);
        assert_eq!(of(&s, "bodies"), body, "{tool}, of bodies");
    }
    let mut s = named();
    row(&mut s);
    run(&mut s, "feature.combine", Value::Null).unwrap();
    assert_eq!(of(&s, "main"), body, "Combine");
}

/// Mirror starts copying bodies, a pattern
/// features; what is selected first goes into the other box too, as that
/// box takes it, and each box keeps what it holds while the other is
/// shown, so switching between Features and Bodies, either way and back,
/// keeps it. A feature's row selected in the tree starts Mirror on
/// Features, even the
/// row of the feature a body shows by (the fixture's Pad, as the last
/// fillet's): a body's face starts it on Bodies.
#[test]
fn mirror_starts_on_bodies_and_switching_keeps_what_was_selected() {
    use cad_tools::Element;
    let named = || {
        let mut s = fixture();
        let part = s.active_mut().unwrap().state.part.as_mut().unwrap();
        part.bodies[0].name = PAD.into();
        run(&mut s, "selection.clear", Value::Null).unwrap();
        s
    };
    let of = |s: &AppState, input: &str| -> Vec<(Element, String)> {
        held(s)
            .into_iter()
            .filter(|(i, _)| *i == input)
            .map(|(_, p)| (p.element, p.at.object.to_string()))
            .collect()
    };
    let copies = |s: &AppState| {
        let t = s.active().unwrap().feature_tool.as_ref().unwrap();
        let on = t.contract.as_ref().unwrap();
        on.tool
            .chosen(&crate::tool_bind::options_of(t), "of")
            .map(str::to_owned)
    };
    let select = |s: &mut AppState, object: &str| {
        run(s, "selection.set", json!({ "object": object })).unwrap();
    };
    let feature = vec![(Element::Feature, PAD.to_owned())];
    let body = vec![(Element::Body, PAD.to_owned())];

    let mut s = named();
    run(&mut s, "feature.mirror", Value::Null).unwrap();
    assert_eq!(copies(&s).as_deref(), Some("bodies"), "nothing selected");

    // a feature's row, the one the body shows by: its feature, and its
    // body once switched
    let mut s = named();
    select(&mut s, PAD);
    run(&mut s, "feature.mirror", Value::Null).unwrap();
    assert_eq!(copies(&s).as_deref(), Some("features"), "a feature's row");
    assert_eq!(of(&s, "features"), feature, "its feature");
    run(&mut s, "feature.option", json!({ "of": "bodies" })).unwrap();
    assert_eq!(of(&s, "bodies"), body, "switched, its body");
    run(&mut s, "feature.option", json!({ "of": "features" })).unwrap();
    assert_eq!(of(&s, "features"), feature, "switched back, its feature");

    // a face of the body: its body, and its feature once switched
    let mut s = named();
    let (part, face) = {
        let d = s.active().unwrap();
        let part = d.state.part.as_ref().unwrap().name.clone();
        let shape = d.scene.source(&part).unwrap();
        let face = shape
            .result
            .faces
            .iter()
            .find(|f| d.face_bodies.get(&(part.clone(), f.element.clone())) == Some(&shown(PAD)))
            .map(|f| f.element.to_string())
            .unwrap();
        (part, face)
    };
    run(
        &mut s,
        "selection.set",
        json!({ "object": part.as_str(), "element": face }),
    )
    .unwrap();
    run(&mut s, "feature.mirror", Value::Null).unwrap();
    assert_eq!(copies(&s).as_deref(), Some("bodies"), "a face");
    // each box taking the face for what it takes: its body, its feature
    let its_body = vec![(Element::Body, shown(PAD).as_str().to_owned())];
    assert_eq!(of(&s, "bodies"), its_body, "its body");
    run(&mut s, "feature.option", json!({ "of": "features" })).unwrap();
    assert_eq!(of(&s, "features"), feature, "switched, its feature");
    run(&mut s, "feature.option", json!({ "of": "bodies" })).unwrap();
    assert_eq!(of(&s, "bodies"), its_body, "switched back, its body");

    // a pick added after the switch stays in its own box: each box keeps
    // what it holds
    let mut s = named();
    select(&mut s, PAD);
    run(&mut s, "feature.mirror", Value::Null).unwrap();
    run(&mut s, "feature.option", json!({ "of": "bodies" })).unwrap();
    {
        let d = s.active_mut().unwrap();
        let on = d.feature_tool.as_mut().unwrap().contract.as_mut().unwrap();
        on.inputs.set("bodies", vec![]);
    }
    run(&mut s, "feature.option", json!({ "of": "features" })).unwrap();
    assert_eq!(of(&s, "features"), feature, "the features box kept");
    run(&mut s, "feature.option", json!({ "of": "bodies" })).unwrap();
    assert_eq!(of(&s, "bodies"), vec![], "the bodies box as it was left");

    for tool in ["feature.linear_pattern", "feature.circular_pattern"] {
        let mut s = named();
        select(&mut s, PAD);
        run(&mut s, tool, Value::Null).unwrap();
        assert_eq!(copies(&s).as_deref(), Some("features"), "{tool}");
        assert_eq!(of(&s, "features"), feature, "{tool}, its feature");
        run(&mut s, "feature.option", json!({ "of": "bodies" })).unwrap();
        assert_eq!(of(&s, "bodies"), body, "{tool}, switched, its body");
    }
}

/// The fixture's renumbering names the same places afresh: what the
/// rules' last check stands on.
#[test]
fn the_fixture_numbers_the_same_places_afresh() {
    let (a, b) = (part_shape(0), part_shape(1));
    let edge = |s: &TessellatedShape, name: &str| {
        let e = s
            .result
            .edges
            .iter()
            .find(|e| e.element.as_str() == name)
            .unwrap();
        s.edge_positions[e.start as usize..(e.start + e.count) as usize].to_vec()
    };
    assert_eq!(edge(&a, "Edge1"), edge(&b, "Edge5"));
    assert_eq!(edge(&a, "Edge13"), edge(&b, "Edge1"));
    assert_eq!(a.vertex_positions[0], b.vertex_positions[4]);
    let s = fixture();
    let d = s.active().unwrap();
    let c = Candidate {
        hover: ModelPick::Element(
            d.state.part.as_ref().unwrap().name.clone(),
            ElementName("Edge1".into()),
        ),
        args: Value::Null,
        pixel: None,
    };
    assert_eq!(
        as_renumbered(d, &c).hover,
        ModelPick::Element(
            d.state.part.as_ref().unwrap().name.clone(),
            ElementName("Edge5".into())
        )
    );
}

/// A part of `n` square faces in a row, one body, each face's four edges
/// its own, `shift` naming each on from that (the same places).
fn grid(n: usize, shift: usize) -> TessellatedShape {
    let mut s = TessellatedShape::default();
    for i in 0..n {
        let x = i as f32 * 2.0;
        let (start, count) = quad(
            &mut s,
            [
                [x, 0.0, 0.0],
                [x + 1.0, 0.0, 0.0],
                [x + 1.0, 1.0, 0.0],
                [x, 1.0, 0.0],
            ],
            [0.0, 0.0, 1.0],
        );
        s.result.faces.push(FaceRange {
            element: ElementName(format!("Face{}", (i + shift) % n + 1)),
            start,
            count,
            made_by: Some(PAD.into()),
            opens: None,
            body: Some(PAD.into()),
            kind: None,
        });
    }
    s.result.faces.sort_by_key(|f| f.element.index());
    s.result.bodies = vec![BodyElements {
        body: Some(PAD.into()),
        faces: n as u32,
        edges: 0,
        vertices: 0,
    }];
    s
}

/// The hover asks the click's question on every pointer move: on a big part, a tool holding thousands of its
/// faces by names the view no longer shows them by (the engine named
/// them on the part before the feature, the build numbered them afresh),
/// a move over a face it holds, found by its place, and over one it does
/// not hold stay well within a frame.
#[test]
fn the_hover_on_a_big_part_keeps_to_a_frame() {
    const N: usize = 3000;
    let mut s = fixture();
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    d.show_shape(&part, &grid(N, 0));
    run(&mut s, "feature.delete_face", Value::Null).unwrap();
    let d = s.active_mut().unwrap();
    // every face but the last held, as the part before names them
    let held: Vec<Pick> = (1..N)
        .map(|i| {
            Pick::new(
                cad_tools::Element::Face(cad_tools::FaceFacts::found_flat(true)),
                part.clone(),
                format!("Face{i}"),
            )
            .on(PAD)
        })
        .collect();
    let t = d.feature_tool.as_mut().unwrap();
    t.contract.as_mut().unwrap().inputs.set("faces", held);
    // the view shows them numbered afresh
    let kept = d.scene.source_shared(&part);
    d.before_tool = Some((part.clone(), kept));
    d.tool_shown = true;
    d.show_shape(&part, &grid(N, 1));
    let face = |k: usize| ModelPick::Element(part.clone(), ElementName(format!("Face{k}")));
    let at = |i: usize| Some(DVec3::new(i as f64 * 2.0 + 0.5, 0.5, 0.0));
    // the first face held, shown as Face2; the last, held by none, shown
    // as Face1
    for (pick, at, holds) in [(face(2), at(0), true), (face(1), at(N - 1), false)] {
        s.set_hover_pick_at(None, None);
        let t = std::time::Instant::now();
        s.set_hover_pick_at(Some(pick.clone()), at);
        let took = t.elapsed();
        eprintln!("hover over {pick:?}: {took:?}");
        let d = s.active().unwrap();
        assert_eq!(d.hover_element.is_some(), true, "{pick:?} lights");
        let out = d
            .tool_hover
            .as_ref()
            .map(|p| p.at.element.as_str().to_owned());
        if holds {
            assert_eq!(out.as_deref(), Some("Face1"), "found by its place");
        }
        assert!(
            took < std::time::Duration::from_millis(16),
            "{pick:?}: {took:?}"
        );
    }
}

/// A Move (Copy off) shows its bodies moved and hides them where they
/// were: what it holds
/// lights where the view shows it, not as a ghost where it was; the
/// pointer over the body drawn moved lights it, and a click there takes
/// it out, as a click on it where it was would.
#[test]
fn a_moved_body_lights_and_clicks_where_it_shows() {
    let mut s = fixture();
    let theme = s.theme.clone();
    run(&mut s, "selection.clear", Value::Null).unwrap();
    run(&mut s, "feature.move_bodies", Value::Null).unwrap();
    let pad = candidates(s.active().unwrap())
        .into_iter()
        .find(|c| c.args["element"] == "Face1")
        .unwrap();
    click(&mut s, &pad);
    assert_eq!(
        listed(&s),
        "bodies:Pad#1/",
        "the box picked into holds the body"
    );
    // moved 30 along: drawn there, hidden where it was
    let d = s.active_mut().unwrap();
    d.feature_tool.as_mut().unwrap().value = 30.0;
    crate::viewport_scene::sync_frame(d, &theme, W, H);
    assert_eq!(crate::move_preview::hidden(d), vec![shown(PAD)]);
    assert!(
        d.tool_lit.fills.is_empty() && d.scene.kept_fills.is_empty(),
        "no lit ghost where it was"
    );
    let moved = d
        .scene
        .objects
        .iter()
        .find(|o| crate::move_preview::body_shown(d, &o.name).is_some())
        .expect("drawn moved");
    assert_eq!(
        moved.color,
        Some(theme.cad.face.mix(
            theme.cad.face_selected.with_alpha(1.0),
            theme.cad.face_selected.a * 0.45
        )),
        "lit as the tool lights its picks"
    );
    let name = moved.name.clone();
    // the pointer over it where it shows: what the view finds there, lit
    // whole
    let m = glam::Mat4::from_cols_array_2d(&moved.transform).as_dmat4();
    let at = m.transform_point3(DVec3::new(5.0, 0.0, 5.0));
    let (x, y) = d.camera.project(at, W, H).unwrap();
    let under = s.model_pick(x, y, W, H);
    assert_eq!(
        under,
        Some(ModelPick::Element(
            name.clone(),
            ElementName("Face1".into())
        )),
        "the body drawn moved is under the pointer"
    );
    s.set_hover_pick_at(under.clone(), None);
    let d = s.active_mut().unwrap();
    crate::viewport_scene::sync_frame(d, &theme, W, H);
    let o = d.scene.objects.iter().find(|o| o.name == name).unwrap();
    assert_eq!(
        o.highlight,
        cad_render::scene::Highlight::Preselected,
        "lit whole under the pointer"
    );
    // a click there takes it out
    let ModelPick::Element(object, element) = under.unwrap() else {
        unreachable!()
    };
    run(
        &mut s,
        "selection.set",
        json!({ "object": object.as_str(), "element": element.as_str() }),
    )
    .unwrap();
    assert_eq!(listed(&s), "", "taken out where it shows");
}

/// A slab in front of the whole part and both sketches.
fn slab_over_all() -> TessellatedShape {
    let mut slab = TessellatedShape::default();
    let (start, count) = quad(
        &mut slab,
        [
            [-50.0, -50.0, 40.0],
            [100.0, -50.0, 40.0],
            [100.0, 50.0, 40.0],
            [-50.0, 50.0, 40.0],
        ],
        [0.0, 0.0, 1.0],
    );
    slab.result.faces.push(FaceRange {
        element: ElementName("Face1".into()),
        start,
        count,
        made_by: None,
        opens: None,
        body: None,
        kind: None,
    });
    slab
}

/// What a running tool adds, see-through, is no element of the part: a click
/// on it goes to what shows through it, in a new feature and an edited one,
/// the basics holding there (it took the click as a face of its
/// own, which the engine refuses, and the tool stuck).
#[test]
fn a_click_goes_through_what_the_tool_adds() {
    for edited in [false, true] {
        let mut s = start(&cad_tools::EXTRUDE, edited).unwrap();
        // clicks into its profile: edited, it opens on the last box holding
        // picks, the direction the fixture gave it
        activate(&mut s, "profile");
        let theme = s.theme.clone();
        // what it adds, over the whole part and both sketches
        let adds = slab_over_all();
        let d = s.active_mut().unwrap();
        d.show_preview(Some(&adds), &theme);
        let part = d.state.part.as_ref().unwrap().name.clone();

        // a sketch's region under it: hover lights it, a click adds it, a
        // click on it takes it out, and it can be picked again
        let at = |d: &OpenDocument, p: DVec3| d.camera.project(p, W, H).unwrap();
        let (x, y) = at(d, DVec3::new(45.0, 5.0, 20.0));
        let under = s.model_pick(x, y, W, H);
        let region = ModelPick::Element(S2.into(), ElementName("Region1".into()));
        assert_eq!(under, Some(region.clone()), "edited {edited}: its region");
        s.set_hover_pick_at(under, None);
        crate::viewport_scene::sync_frame(s.active_mut().unwrap(), &theme, W, H);
        let c = Candidate {
            hover: region,
            args: json!({ "object": S2, "element": "Region1" }),
            pixel: None,
        };
        assert!(
            lit(s.active().unwrap(), &c),
            "edited {edited}: lit under it"
        );
        let taken = format!("{S2}/Region1");
        click(&mut s, &c);
        assert!(
            listed(&s).contains(&taken),
            "edited {edited}: {}",
            listed(&s)
        );
        click(&mut s, &c);
        assert!(
            !listed(&s).contains(&taken),
            "edited {edited}: {}",
            listed(&s)
        );
        click(&mut s, &c);
        assert!(
            listed(&s).contains(&taken),
            "edited {edited}: {}",
            listed(&s)
        );
        assert!(
            !listed(&s).contains(crate::app_state::PREVIEW_OBJECT),
            "edited {edited}: {}",
            listed(&s)
        );

        // a face of the part under it, and the point a click on it means
        let d = s.active().unwrap();
        let (x, y) = at(d, DVec3::new(5.0, 5.0, 10.0));
        let under = s.model_pick(x, y, W, H);
        assert!(
            matches!(&under, Some(ModelPick::Element(o, _)) if *o == part),
            "edited {edited}: the part's face, not {under:?}"
        );
        let point = s.pick_point(x, y, W, H).unwrap();
        assert!(point.z < 20.0, "edited {edited}: on the part, not {point}");
    }
}

/// The preview's name holds what a tool adds, which takes no click, or what
/// it leaves out faint, which is there to click back: a Cut's pieces, a Delete
/// Body's bodies (the guard took those too, and a deleted piece could
/// not come back).
#[test]
fn what_a_tool_leaves_out_faint_still_takes_a_click() {
    let mut s = start(&cad_tools::EXTRUDE, false).unwrap();
    let theme = s.theme.clone();
    let shape = slab_over_all();
    let pick = || {
        Pick::whole(
            cad_tools::Element::Body,
            ObjectName::from(crate::app_state::PREVIEW_OBJECT),
        )
    };
    let taken = |s: &AppState| {
        let d = s.active().unwrap();
        let t = d.feature_tool.as_ref().unwrap();
        crate::tool_bind::taken(d, t, "profile", pick(), None).is_ok()
    };
    let d = s.active_mut().unwrap();
    d.show_preview(Some(&shape), &theme);
    assert!(!d.ghost_shown());
    assert!(!taken(&s), "what it adds takes no click");
    let d = s.active_mut().unwrap();
    d.show_ghost(Some(&shape));
    assert!(d.ghost_shown());
    assert!(taken(&s), "what it leaves out does");
    // and the view finds it there, where it finds nothing of what it adds
    let (x, y) = s
        .active()
        .unwrap()
        .camera
        .project(DVec3::new(5.0, 5.0, 10.0), W, H)
        .unwrap();
    let under = s.model_pick(x, y, W, H);
    assert!(
        matches!(&under, Some(ModelPick::Element(o, _)) if o.as_str() == crate::app_state::PREVIEW_OBJECT),
        "{under:?}"
    );
}

/// The fixture with its box's top face bent, no longer flat (one corner
/// raised): a curved face, as most of a real part's are.
fn bent() -> AppState {
    let mut s = fixture();
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    let mut shape = d.scene.source(&part).unwrap().clone();
    let top = shape
        .result
        .faces
        .iter()
        .find(|f| f.element.as_str() == "Face2")
        .unwrap()
        .clone();
    let corner = shape.indices[top.start as usize + 2] as usize;
    shape.positions[corner][2] += 1.0;
    d.show_shape(&part, &shape);
    assert!(d.face_frame(&part, &top.element).is_err(), "still flat");
    s
}

/// A body's face that is not flat, beside a box taking flat faces (a
/// mirror's plane, a pattern's direction): the view picks it at its
/// place on screen wherever a click takes it, hovered there it lights,
/// in every tool on the panel, copying features or bodies
/// (in Mirror of Bodies no curved face lit or went
/// in, the view looking only for the plane's flat faces).
#[test]
fn a_curved_face_is_picked_wherever_a_click_takes_it() {
    let mut failures = vec![];
    let mut checked = 0;
    for tool in cad_tools::ON_PANEL {
        for bodies in [false, true] {
            let mut s = bent();
            if run(&mut s, "selection.clear", Value::Null).is_err()
                || run(&mut s, tool.id, Value::Null).is_err()
                || s.active().unwrap().feature_tool.is_none()
            {
                continue;
            }
            if bodies && run(&mut s, "feature.option", json!({ "bodies": true })).is_err() {
                continue;
            }
            let name = format!("{}{}", tool.title, if bodies { " (bodies)" } else { "" });
            let d = s.active().unwrap();
            let part = d.state.part.as_ref().unwrap().name.clone();
            let face = candidates(d)
                .into_iter()
                .find(|c| c.hover == ModelPick::Element(part.clone(), ElementName("Face2".into())))
                .unwrap();
            let centre = face.args["at"].as_array().unwrap();
            let at = DVec3::new(
                centre[0].as_f64().unwrap(),
                centre[1].as_f64().unwrap(),
                centre[2].as_f64().unwrap(),
            );
            let (px, py) = d.camera.project(at, W, H).unwrap();
            for input in inputs_now(&s) {
                activate(&mut s, input);
                if takes_into(&mut s, &face, input).is_none() {
                    continue;
                }
                checked += 1;
                let picked = s.model_pick(px, py, W, H);
                if picked.as_ref() != Some(&face.hover) {
                    failures.push(format!(
                        "{name} › {input}: the view picks {picked:?} on the bent face, yet a click takes it"
                    ));
                    continue;
                }
                let at = Candidate {
                    pixel: Some((px, py)),
                    ..face.clone()
                };
                hover(&mut s, &at);
                if !lit(s.active().unwrap(), &at) {
                    failures.push(format!(
                        "{name} › {input}: the bent face hovered does not light"
                    ));
                }
            }
        }
    }
    eprintln!("{checked} boxes taking the bent face checked");
    assert!(checked > 0, "no box took the bent face");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The fixture as the app's engine sends it: every face and edge with its
/// kind, one side of the box said to
/// be round and one of its edges a circle, whatever their triangles show.
fn with_kinds() -> AppState {
    let mut s = fixture();
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    let mut shape = d.scene.source(&part).unwrap().clone();
    for f in &mut shape.result.faces {
        f.kind = Some(if f.element.as_str() == "Face5" {
            cad_tools::FaceKind::Round
        } else {
            cad_tools::FaceKind::Flat
        });
    }
    for e in &mut shape.result.edges {
        e.kind = Some(if e.element.as_str() == "Edge1" {
            cad_tools::EdgeKind::Circular
        } else {
            cad_tools::EdgeKind::Straight
        });
    }
    d.show_shape(&part, &shape);
    s
}

/// With the engine's kinds, every box takes only the shapes its set takes:
/// a face or an edge its set refuses for its shape (a circle where a line
/// is wanted, a flat face where a round one is) never goes into it, and one
/// it takes does, in every tool on the panel and every option; a round face
/// gives an axis, a circle no line.
#[test]
fn every_box_takes_only_the_shapes_its_set_takes() {
    let mut failures = vec![];
    let (mut refused, mut taken) = (0, 0);
    for tool in cad_tools::ON_PANEL {
        let mut s = with_kinds();
        if run(&mut s, "selection.clear", Value::Null).is_err()
            || run(&mut s, tool.id, Value::Null).is_err()
            || s.active().unwrap().feature_tool.is_none()
        {
            continue;
        }
        let d = s.active().unwrap();
        let part = d.state.part.as_ref().unwrap().name.clone();
        let model: Vec<(Candidate, cad_tools::Element)> = candidates(d)
            .into_iter()
            .filter_map(|c| {
                let ModelPick::Element(o, e) = &c.hover else {
                    return None;
                };
                (o == &part && !e.as_str().starts_with("Vertex"))
                    .then(|| d.model_element(o, e).map(|el| (c.clone(), el)))
                    .flatten()
            })
            .collect();
        for input in inputs_now(&s) {
            activate(&mut s, input);
            let t = s.active().unwrap().feature_tool.as_ref().unwrap();
            let o = crate::tool_bind::options_of(t);
            let set = t
                .contract
                .as_ref()
                .unwrap()
                .tool
                .input(&o, input)
                .unwrap()
                .set;
            for (c, el) in &model {
                let into = takes_into(&mut s, c, input).is_some();
                match set.check(el) {
                    Err(r) if !r.looks_past() => {
                        refused += 1;
                        if into {
                            failures.push(format!(
                                "{} › {input}: takes {:?} ({el:?}), which it refuses: {r:?}",
                                tool.title, c.hover
                            ));
                        }
                    }
                    Ok(_) if into => taken += 1,
                    _ => {}
                }
            }
        }
    }
    eprintln!("{refused} shapes refused, {taken} taken");
    assert!(refused > 0 && taken > 0, "nothing checked");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    // Revolve's axis: the round side, a line and a circle in (its axis), a flat side out, and the view picks nothing on
    // the flat side
    let mut s = with_kinds();
    run(&mut s, "selection.clear", Value::Null).unwrap();
    run(&mut s, cad_tools::REVOLVE.id, Value::Null).unwrap();
    activate(&mut s, "axis");
    let d = s.active().unwrap();
    let by = |e: &str| {
        candidates(d)
            .into_iter()
            .find(|c| matches!(&c.hover, ModelPick::Element(_, n) if n.as_str() == e))
            .unwrap()
    };
    let (round, flat, circle, line) = (by("Face5"), by("Face6"), by("Edge1"), by("Edge2"));
    assert!(
        takes_into(&mut s, &round, "axis").is_some(),
        "the round side gives an axis"
    );
    assert!(
        takes_into(&mut s, &line, "axis").is_some(),
        "a line is an axis"
    );
    assert!(
        takes_into(&mut s, &circle, "axis").is_some(),
        "a circle gives its axis"
    );
    assert!(
        takes_into(&mut s, &flat, "axis").is_none(),
        "a flat side has no axis"
    );
}

/// The selection filter (the selection modes),
/// its keys the keymap's: 1 Points only, Shift with a number one more kind,
/// 5 every kind; Freeform's alone, Features mode taking every kind and its
/// keys nothing there. Over the box with every kind, a face is taken; with
/// Edges alone, no face, the edge beside it; with Points alone, a corner;
/// with Bodies alone, the face stands for the box, lit whole under the
/// pointer and selected whole as its Outliner row selects it. A box of the
/// view takes whole bodies with Bodies alone, edges with Edges alone.
#[test]
fn the_selection_filter_takes_only_the_kinds_it_lets_through() {
    use cad_tools::{Filter, FilterKind};
    let mut s = fixture();
    let theme = s.theme.clone();
    let kind_at = |s: &AppState, p: DVec3| {
        let (x, y) = s.active().unwrap().camera.project(p, W, H)?;
        match s.model_pick(x, y, W, H)? {
            ModelPick::Element(o, e) => Some((o, e)),
            ModelPick::Object(_) => None,
        }
    };
    let starts = |hit: &Option<(ObjectName, ElementName)>, kind: &str| {
        hit.as_ref()
            .is_some_and(|(_, e)| e.as_str().starts_with(kind))
    };
    // a face of the box the view shows, by its middle; an edge, by its
    // middle; a corner
    let mids = [
        DVec3::new(5.0, 5.0, 10.0),
        DVec3::new(5.0, 0.0, 5.0),
        DVec3::new(10.0, 5.0, 5.0),
        DVec3::new(0.0, 5.0, 5.0),
        DVec3::new(5.0, 10.0, 5.0),
    ];
    let face = mids
        .into_iter()
        .find(|p| starts(&kind_at(&s, *p), "Face"))
        .expect("a face of the box in sight");
    // in Features mode as in Freeform: every
    // kind at first, the face taken; 2 is Edges only
    assert_eq!(s.active().unwrap().filter_in_effect(), Filter::ALL);
    assert!(starts(&kind_at(&s, face), "Face"));
    assert!(s.press("2"), "2 is Edges only");
    assert_eq!(
        s.active().unwrap().select_filter,
        Filter::only(FilterKind::Edges)
    );
    assert_eq!(kind_at(&s, face), None, "no face with Edges alone");
    let edge = (0..8)
        .flat_map(|a| (0..8).map(move |b| (a, b)))
        .map(|(a, b): (u32, u32)| {
            let c = |i: u32| {
                DVec3::new(
                    (i & 1) as f64 * 10.0,
                    (i >> 1 & 1) as f64 * 10.0,
                    (i >> 2 & 1) as f64 * 10.0,
                )
            };
            (c(a) + c(b)) / 2.0
        })
        .find(|p| starts(&kind_at(&s, *p), "Edge"));
    assert!(edge.is_some(), "an edge of the box with Edges alone");
    assert!(s.press("1"), "1 is Points only");
    let corner = (0..8u32)
        .map(|i| {
            DVec3::new(
                (i & 1) as f64 * 10.0,
                (i >> 1 & 1) as f64 * 10.0,
                (i >> 2 & 1) as f64 * 10.0,
            )
        })
        .find(|p| starts(&kind_at(&s, *p), "Vertex"));
    assert!(corner.is_some(), "a corner of the box with Points alone");
    assert_eq!(kind_at(&s, face), None, "no face with Points alone");
    // Shift with a number: one more kind; the last one on stays on
    assert!(s.press("shift-2"));
    assert_eq!(
        s.active().unwrap().select_filter,
        Filter {
            points: true,
            edges: true,
            faces: false,
            bodies: false,
            groups: false,
        }
    );
    // Bodies alone: the face stands for the box, lit whole, selected whole
    assert!(s.press("4"));
    let (object, element) = kind_at(&s, face).expect("the face, for its body");
    let d = s.active().unwrap();
    assert_eq!(d.face_stands_for_body(&object, &element), Some(shown(PAD)));
    s.set_hover_pick_at(
        Some(ModelPick::Element(object.clone(), element.clone())),
        None,
    );
    let d = s.active_mut().unwrap();
    crate::viewport_scene::sync_frame(d, &theme, W, H);
    assert!(
        d.tool_hover.is_some() && d.hover_lit.fill.is_some() && !d.scene.kept_fills.is_empty(),
        "the box lit whole under the pointer"
    );
    run(
        &mut s,
        "selection.set",
        json!({ "object": object.as_str(), "element": element.as_str() }),
    )
    .unwrap();
    let d = s.active().unwrap();
    assert_eq!(
        d.selection.items.len(),
        d.faces_of_body(&shown(PAD)).count()
    );
    assert!(
        d.body_rows_selected().contains(&shown(PAD)),
        "the box whole"
    );
    // a box over everything: whole bodies with Bodies alone
    let items = s.box_items((1.0, 1.0), (W - 1.0, H - 1.0), W, H);
    let d = s.active().unwrap();
    let mut bodies: Vec<ObjectName> = items
        .iter()
        .filter_map(|i| d.body_of_face(&i.object, i.element.as_ref()?).cloned())
        .collect();
    bodies.dedup();
    assert_eq!(bodies, vec![shown(PAD), shown(SKIN)], "{items:?}");
    let faces = d.faces_of_body(&shown(PAD)).count() + d.faces_of_body(&shown(SKIN)).count();
    assert_eq!(items.len(), faces, "every face of each");
    // with Edges alone, edges
    assert!(s.press("2"));
    let items = s.box_items((1.0, 1.0), (W - 1.0, H - 1.0), W, H);
    assert!(
        !items.is_empty()
            && items.iter().all(|i| i
                .element
                .as_ref()
                .is_some_and(|e| e.as_str().starts_with("Edge"))),
        "{items:?}"
    );
    // 5: every kind again, the face itself (it was Tab)
    assert!(s.press("5"));
    assert_eq!(s.active().unwrap().select_filter, Filter::ALL);
    assert!(starts(&kind_at(&s, face), "Face"));
    assert_eq!(
        s.active().unwrap().face_stands_for_body(&object, &element),
        None
    );
}

/// Move, Rotate and Duplicate on what is selected: G on the box selected whole starts Move/Copy Bodies
/// on it at once, translating; Rotate turns, the same tool; with nothing
/// selected it waits for bodies, Duplicate too with Copy on (with bodies it
/// copies them in place at once); a face alone is moved on
/// its body, the tool's Faces on.
#[test]
fn move_rotate_and_duplicate_start_on_the_bodies_selected() {
    let mut s = fixture();
    let how = |s: &AppState| {
        let t = s.active().unwrap().feature_tool.as_ref().unwrap();
        let o = crate::tool_bind::options_of(t);
        let on = t.contract.as_ref().unwrap();
        (
            on.tool.id,
            on.tool.chosen(&o, "how").unwrap_or_default().to_owned(),
            on.tool.is_on(&o, "copy"),
        )
    };
    for (key, id, want) in [
        (Some("g"), "transform.move", ("translate", false)),
        (None, "transform.rotate", ("rotate", false)),
    ] {
        run(&mut s, "selection.clear", Value::Null).unwrap();
        run(
            &mut s,
            "selection.body",
            json!({ "body": shown(PAD).as_str() }),
        )
        .unwrap();
        match key {
            Some(k) => assert!(s.press(k), "{k} is {id}'s"),
            None => run(&mut s, id, Value::Null).unwrap(),
        }
        assert_eq!(
            how(&s),
            ("feature.move_bodies", want.0.to_owned(), want.1),
            "{id}"
        );
        assert_eq!(listed(&s), "bodies:Pad#1/", "{id} took the box");
        run(&mut s, "feature.cancel", Value::Null).unwrap();
    }
    // nothing selected: it waits for bodies
    run(&mut s, "selection.clear", Value::Null).unwrap();
    run(&mut s, "transform.move", Value::Null).unwrap();
    assert!(s.active().unwrap().feature_tool.as_ref().unwrap().waiting());
    run(&mut s, "feature.cancel", Value::Null).unwrap();
    run(&mut s, "transform.duplicate", Value::Null).unwrap();
    assert!(s.active().unwrap().feature_tool.as_ref().unwrap().waiting());
    assert_eq!(
        how(&s),
        ("feature.move_bodies", "translate".to_owned(), true)
    );
    run(&mut s, "feature.cancel", Value::Null).unwrap();
    // a face alone: not the body whole, the face on it
    let face = candidates(s.active().unwrap())
        .into_iter()
        .find(|c| c.args["element"] == "Face1")
        .unwrap();
    click(&mut s, &face);
    run(&mut s, "transform.move", Value::Null).unwrap();
    let t = s.active().unwrap().feature_tool.as_ref().unwrap();
    let on = t.contract.as_ref().unwrap();
    assert!(
        on.tool
            .is_on(&crate::tool_bind::options_of(t), "move_faces")
    );
    assert!(listed(&s).starts_with("faces:"), "{}", listed(&s));
    run(&mut s, "feature.cancel", Value::Null).unwrap();
}

/// Orientation and Pivot on bodies: while
/// Move/Copy Bodies or Scale runs, W, V and Alt+V are its own; W turns
/// Orientation to Plane and back, the next pivot goes round Rotate's, V
/// sends clicks to the point it turns through, Alt+V says when there is
/// none; Scale's pivots are its Scale about, V its Point.
#[test]
fn w_v_and_alt_v_are_moves_and_scales_own() {
    let mut s = fixture();
    let chosen = |s: &AppState, id: &str| {
        let t = s.active().unwrap().feature_tool.as_ref().unwrap();
        let o = crate::tool_bind::options_of(t);
        let on = t.contract.as_ref().unwrap();
        on.tool.chosen(&o, id).unwrap_or_default().to_owned()
    };
    let active = |s: &AppState| {
        let t = s.active().unwrap().feature_tool.as_ref().unwrap();
        let o = crate::tool_bind::options_of(t);
        t.contract.as_ref().unwrap().active_now(&o).map(|i| i.id)
    };
    run(
        &mut s,
        "selection.body",
        json!({ "body": shown(PAD).as_str() }),
    )
    .unwrap();
    run(&mut s, "transform.rotate", Value::Null).unwrap();
    assert_eq!(s.key_context(), cad_commands::TRANSFORM_TOOL);
    for (k, id) in [
        ("w", "transform.orientation"),
        ("v", "transform.place_pivot"),
        ("alt-v", "transform.clear_pivot"),
        ("enter", "feature.accept"),
    ] {
        assert_eq!(s.key_command(k).as_deref(), Some(id), "{k}");
    }
    // a new Rotate turns about the bodies' box's middle, along the part's axes
    assert_eq!(chosen(&s, "pivot"), "bbox");
    assert_eq!(chosen(&s, "orientation"), "world");
    run(&mut s, "transform.orientation", Value::Null).unwrap();
    assert_eq!(chosen(&s, "orientation"), "plane");
    run(&mut s, "transform.orientation", Value::Null).unwrap();
    assert_eq!(chosen(&s, "orientation"), "world");
    run(&mut s, "transform.pivot", Value::Null).unwrap();
    assert_eq!(chosen(&s, "pivot"), "median");
    run(&mut s, "transform.pivot", json!({ "to": "origin" })).unwrap();
    assert_eq!(chosen(&s, "pivot"), "origin");
    assert!(run(&mut s, "transform.clear_pivot", Value::Null).is_err());
    run(&mut s, "transform.place_pivot", Value::Null).unwrap();
    assert_eq!(active(&s), Some("centre"));
    run(&mut s, "feature.cancel", Value::Null).unwrap();
    // Scale: its pivots are what it scales about; Orientation once uneven
    run(
        &mut s,
        "selection.body",
        json!({ "body": shown(PAD).as_str() }),
    )
    .unwrap();
    run(&mut s, "feature.scale", Value::Null).unwrap();
    assert_eq!(s.key_context(), cad_commands::TRANSFORM_TOOL);
    assert_eq!(chosen(&s, "scale_about"), "bbox");
    assert!(run(&mut s, "transform.orientation", Value::Null).is_err());
    run(&mut s, "feature.option", json!({ "uniform": false })).unwrap();
    run(&mut s, "transform.orientation", Value::Null).unwrap();
    assert_eq!(chosen(&s, "orientation"), "plane");
    run(&mut s, "transform.place_pivot", Value::Null).unwrap();
    assert_eq!(
        (chosen(&s, "scale_about"), active(&s)),
        ("point".to_owned(), Some("point"))
    );
    run(&mut s, "transform.clear_pivot", Value::Null).unwrap();
    assert_eq!(chosen(&s, "scale_about"), "bbox");
    run(&mut s, "feature.cancel", Value::Null).unwrap();
}

/// X, Y, Z, Shift and one, G and S: the
/// pointer drives Move/Copy's and Scale's gizmo with no button held, from
/// its next move; a click leaves it there with the tool open, Esc puts it
/// back, another key takes it over from where it began.
#[test]
fn keys_drive_the_bodies_gizmo_with_the_pointer() {
    let mut s = fixture();
    let theme = s.theme.clone();
    let frame = |s: &mut AppState| {
        crate::move_preview::sync(s.active_mut().unwrap(), &theme);
    };
    let px = |s: &AppState, p: DVec3| s.active().unwrap().camera.project(p, W, H).unwrap();
    let tool = |s: &AppState| s.active().unwrap().feature_tool.clone().unwrap();
    let drive = |s: &mut AppState, from: DVec3, to: DVec3| {
        let (x, y) = px(s, from);
        s.gizmo_drive_to(x, y, W, H, false);
        let (x, y) = px(s, to);
        s.gizmo_drive_to(x, y, W, H, false);
    };
    run(
        &mut s,
        "selection.body",
        json!({ "body": shown(PAD).as_str() }),
    )
    .unwrap();
    run(&mut s, "transform.move", Value::Null).unwrap();
    frame(&mut s);
    for (k, id) in [
        ("x", "transform.drive_x"),
        ("shift-y", "transform.drive_xz"),
        ("g", "transform.drive_free"),
        ("s", "transform.drive_uniform"),
    ] {
        assert_eq!(s.key_command(k).as_deref(), Some(id), "{k}");
    }
    let (_, g) = crate::gizmo_use::current(s.active().unwrap()).expect("Move's gizmo");
    let c = g.centre;
    // Y: along Y alone, as far as the pointer goes along it
    run(&mut s, "transform.drive_y", Value::Null).unwrap();
    assert!(s.gizmo_driving());
    drive(&mut s, c + DVec3::Y * 2.0, c + DVec3::Y * 9.0);
    let deltas = |t: &crate::feature_edit::FeatureTool| {
        let m = &t.op.as_ref().unwrap().bodies().unwrap().moving;
        [t.value, m.delta[1], m.delta[2]]
    };
    let d = deltas(&tool(&s));
    assert!(
        d[0].abs() < 1e-6 && (d[1] - 7.0).abs() < 1e-6 && d[2].abs() < 1e-6,
        "{d:?}"
    );
    // Esc: back where the drive began, the tool open
    run(&mut s, "feature.cancel", Value::Null).unwrap();
    assert!(!s.gizmo_driving());
    assert_eq!(deltas(&tool(&s)), [0.0; 3]);
    // Shift and Z: in the XY plane; then a click leaves it there
    run(&mut s, "transform.drive_xy", Value::Null).unwrap();
    drive(&mut s, c, c + DVec3::new(3.0, 4.0, 0.0));
    let d = deltas(&tool(&s));
    assert!(
        (d[0] - 3.0).abs() < 1e-6 && (d[1] - 4.0).abs() < 1e-6 && d[2].abs() < 1e-6,
        "{d:?}"
    );
    assert!(s.gizmo_drive_click());
    let (x, y) = px(&s, c);
    s.gizmo_drive_to(x, y, W, H, false);
    assert_eq!(deltas(&tool(&s)), d, "set there");
    // S is Scale's
    assert!(run(&mut s, "transform.drive_uniform", Value::Null).is_err());
    run(&mut s, "feature.cancel", Value::Null).unwrap();
    assert!(s.active().unwrap().feature_tool.is_none());

    // Scale: its circle at the pivot; X scales along X alone, Uniform off
    run(
        &mut s,
        "selection.body",
        json!({ "body": shown(PAD).as_str() }),
    )
    .unwrap();
    run(&mut s, "feature.scale", Value::Null).unwrap();
    frame(&mut s);
    let (_, g) = crate::gizmo_use::current(s.active().unwrap()).expect("Scale's gizmo");
    assert!(g.scale && !g.arrows.iter().any(|a| *a));
    let c = g.centre;
    let factors = |s: &AppState| crate::feature_bodyops::factors(&tool(s)).unwrap();
    assert_eq!(tool(&s).value, 2.0);
    run(&mut s, "transform.drive_x", Value::Null).unwrap();
    assert!(
        !tool(&s)
            .op
            .as_ref()
            .unwrap()
            .bodies()
            .unwrap()
            .scaling
            .uniform,
        "X, Y and Z apart"
    );
    drive(&mut s, c + DVec3::X * 2.0, c + DVec3::X * 6.0);
    let k = factors(&s);
    assert!(
        (k[0] - 6.0).abs() < 1e-6 && k[1] == 2.0 && k[2] == 2.0,
        "{k:?}"
    );
    // S takes it over from where X began: every way alike
    run(&mut s, "transform.drive_uniform", Value::Null).unwrap();
    let (x, y) = px(&s, c + DVec3::X * 6.0);
    s.gizmo_drive_to(x, y, W, H, false);
    let k = factors(&s);
    assert!(k[0] > 2.5 && k[0] == k[1] && k[1] == k[2], "{k:?}");
    run(&mut s, "feature.cancel", Value::Null).unwrap();
    assert_eq!(factors(&s), [2.0; 3]);
    run(&mut s, "feature.cancel", Value::Null).unwrap();
}

/// What each tool of Freeform's Solids and Surfaces tabs takes selected as
/// its key starts it (every tool takes its input selected
/// before it starts; Loft, ↵, then Thicken's key acts on the loft): a face, an
/// edge, a whole solid, a surface and a curve, each alone. Said as a table
/// (`--nocapture`); held: (Thicken a surface, Fillet an
/// edge, Offset Surface a face, Move a body, Loft a curve).
#[test]
fn what_each_freeform_tool_takes_selected() {
    let base = fixture();
    let d = base.active().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    let shape = d.scene.source(&part).unwrap().clone();
    let face_of = |body: &str| {
        shape
            .result
            .faces
            .iter()
            .find(|f| d.face_bodies.get(&(part.clone(), f.element.clone())) == Some(&shown(body)))
            .map(|f| f.element.to_string())
            .unwrap()
    };
    let pad_face = face_of(PAD);
    let edge = shape.result.edges[0].element.to_string();
    let kinds: [(&str, Value); 5] = [
        (
            "face",
            json!({ "object": part.as_str(), "element": pad_face }),
        ),
        ("edge", json!({ "object": part.as_str(), "element": edge })),
        ("solid", json!({ "body": shown(PAD).as_str() })),
        ("surface", json!({ "body": shown(SKIN).as_str() })),
        ("curve", json!({ "object": S1, "element": "Geo0" })),
    ];
    let tools: Vec<&str> = [
        crate::bar_layout::BarTab::Solids,
        crate::bar_layout::BarTab::Surfaces,
    ]
    .into_iter()
    .flat_map(crate::bar_layout::default_layout)
    .filter_map(|e| match e {
        crate::bar_layout::Entry::Button { command, .. } => Some(command),
        _ => None,
    })
    .filter(|c| c.starts_with("feature.") && !crate::menus::features_only(c))
    .fold(vec![], |mut v, c| {
        if !v.contains(&c) {
            v.push(c);
        }
        v
    });
    let mut table: Vec<(String, Vec<&str>)> = vec![];
    for id in &tools {
        let mut took = vec![];
        // one app a tool, as above: each starts kernel threads that stay
        let mut s = fixture();
        for (kind, args) in &kinds {
            run(&mut s, "selection.clear", Value::Null).unwrap();
            let set = if args.get("body").is_some() {
                run(&mut s, "selection.body", args.clone())
            } else {
                run(&mut s, "selection.set", args.clone())
            };
            if set.is_err() || run(&mut s, id, Value::Null).is_err() {
                continue;
            }
            let holds = s
                .active()
                .unwrap()
                .feature_tool
                .as_ref()
                .filter(|t| t.contract.is_some())
                .is_some_and(|_| !held(&s).is_empty());
            if holds {
                took.push(*kind);
            }
            // gone whatever a cancel would wait for: no reply comes here
            let _ = run(&mut s, "feature.cancel", Value::Null);
            s.active_mut().unwrap().feature_tool = None;
        }
        table.push((id.to_string(), took));
    }
    for (id, took) in &table {
        eprintln!("{id:32} {took:?}");
    }
    let took = |id: &str| table.iter().find(|(t, _)| t == id).unwrap().1.clone();
    assert!(
        took("feature.thicken").contains(&"surface"),
        "{:?}",
        took("feature.thicken")
    );
    assert!(took("feature.fillet").contains(&"edge"));
    assert!(took("feature.offset_surface").contains(&"face"));
    assert!(took("feature.move_bodies").contains(&"solid"));
    assert!(
        took("feature.loft").contains(&"curve"),
        "{:?}",
        took("feature.loft")
    );
    // a tool that takes nothing selected takes a file (Import)
    let none: Vec<&str> = table
        .iter()
        .filter(|(_, t)| t.is_empty())
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(none, ["feature.import"]);
}
