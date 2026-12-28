//! The conformance suite's frame: each check
//! runs over one contract, without the app, and lists what breaks a rule
//! ("tool: what"), empty when it conforms. `tests/conformance.rs` runs
//! every check over every contract in [`crate::ALL`], so a new tool is
//! covered once its contract is written; the engine's tests call the
//! same helpers ([`option_states`], [`examples`]) for the engine's half.
//!
//! **The engine's half (step 2)**: [`READS`] pairs each named set with
//! the engine's helper that reads a pick of it (`AXIS` with `axis_of`,
//! `cad-features`' `resolve`). The engine's conformance test fills
//! it and, for each pair, builds a generated part holding one of every
//! [`examples`] of the set and holds the helper to reading each, so the
//! view never offers what the engine cannot use; then an entry the build
//! cannot use comes back `Refused` with a reason (in the app's voice,
//! [`crate::voice::check`]), one an earlier edit took away `Lost`, an
//! ambiguous one `Ambiguous` with candidates. [`unread`] says which sets a
//! contract names that no helper reads yet.

use crate::contract::{Input, OptKind, Options, Rule, Tool, Value, When};
use crate::inputs::{Inputs, Pick};
use crate::messages;
use crate::picks::{EdgeKind, Element, FaceFacts, FaceKind, Picks, Refusal, Taken};
use crate::verdict::InputVerdict;
use crate::voice;
use std::collections::BTreeSet;

/// Each named set a contract names with the engine's helper its builds read a pick of it through
/// (`cad-features`; filled). `cad-features`' conformance tests read one of every kind and shape of
/// each set ([`examples`]) on a generated part with its helper, so the view never offers what the
/// engine cannot use. A set read by two helpers names both, the first the one most of its builds
/// call.
pub const READS: &[(&str, &str)] = &[
    ("PROFILE", "resolve::profile_shape"),
    (
        "PROFILE_CURVES",
        "resolve::profile_shape, surface_profile_shape, curves_profile::read",
    ),
    (
        "SURFACE_PROFILE",
        "resolve::profile_shape, surface_profile_shape, curves_profile::read",
    ),
    (
        "SECTIONS",
        "resolve::profile_shape, surface_profile_shape, surface::given_edge",
    ),
    ("SKETCHES", "resolve::profile_of"),
    ("PLANE", "resolve::plane_of"),
    ("PLACES", "resolve::flat_face, hole::hole_places"),
    ("AXIS", "resolve::axis_of"),
    ("DIRECTION", "resolve::direction_of"),
    ("POINT", "resolve::point_of"),
    ("END_AT", "resolve::cutter_of"),
    ("EDGES", "resolve::edges_of"),
    ("CURVES", "surface::given_edge"),
    ("PATH", "sweep::path_shape, resolve::path_of"),
    ("GUIDES", "surface::given_edge, resolve::point_of"),
    ("FACES", "resolve::faces_of_body"),
    ("FACE_EDGES", "resolve::edges_of, faces_of_body"),
    ("SHEET_EDGES", "resolve::edges_of"),
    ("SHEET_CORNERS", "resolve::edges_of, faces_of_body"),
    ("LINE", "datum::element_input, sketch_input, attach::check"),
    ("ROUND", "datum::element_input, attach::check"),
    ("ARCS", "datum::element_input, sketch_input, attach::check"),
    ("BODIES", "resolve::bodies_of"),
    ("FEATURES", "mirror::MirrorOf::Features"),
    ("INSTANCES", "pattern::linear_places"),
    ("CUTTER", "resolve::cutter_of, curves_profile::read"),
    ("PLANE_REFS", "datum::element_input, sketch_input, input_of"),
    // read by the engine's assembly, not a feature: held in cad-engine's
    // tests (assembly_mates)
    ("ASSEMBLY", "engine assembly::entity_of (assembly.entities)"),
];

/// The named sets `tool`'s inputs name that no helper in [`READS`]
/// reads yet: empty for every contract an engine says it supports.
pub fn unread(tool: &Tool) -> Vec<&'static str> {
    let named: BTreeSet<&'static str> = tool.inputs.iter().filter_map(|i| i.set.name()).collect();
    named
        .into_iter()
        .filter(|n| !READS.iter().any(|(set, _)| set == n))
        .collect()
}

/// Every state a tool's options can be in, as far as what exists goes:
/// each built choice of each option a condition reads (and undecided,
/// where it starts so), each such switch on and off (one not built, as
/// it starts); the options no condition reads stay at their start, as
/// they change nothing that exists (an extrude's thirteen options would
/// be millions of states). Options that exist only
/// under others are set all the same: they read as they would.
pub fn option_states(tool: &Tool) -> Vec<Options> {
    let read = conditions_read(tool);
    let mut states = vec![Options::new()];
    for o in tool.options.iter().filter(|o| read.contains(o.id)) {
        let values: Vec<Option<Value>> = match &o.kind {
            OptKind::OneOf {
                choices, default, ..
            } => {
                let mut v: Vec<Option<Value>> = choices
                    .iter()
                    .filter(|c| c.built)
                    .map(|c| Some(Value::Choice(c.id.to_owned())))
                    .collect();
                if default.is_none() {
                    v.push(None);
                }
                v
            }
            OptKind::Switch {
                default,
                built: false,
                ..
            } => vec![Some(Value::Switch(*default))],
            OptKind::Switch { .. } => {
                vec![Some(Value::Switch(false)), Some(Value::Switch(true))]
            }
            // words of the user's: no condition reads them
            OptKind::Text => vec![None],
        };
        states = states
            .into_iter()
            .flat_map(|s| {
                values.iter().map(move |v| {
                    let mut s = s.clone();
                    if let Some(v) = v {
                        s.set(o.id, v.clone());
                    }
                    s
                })
            })
            .collect();
    }
    states
}

/// The options some condition reads: of an input, a param, an option or a
/// section.
fn conditions_read(tool: &Tool) -> BTreeSet<&'static str> {
    let whens = tool
        .inputs
        .iter()
        .flat_map(|i| i.only)
        .chain(tool.params.iter().flat_map(|p| p.only))
        .chain(tool.options.iter().flat_map(|o| o.only))
        .chain(tool.sections.iter().flat_map(|s| s.only))
        .copied()
        .chain(
            tool.sections
                .iter()
                .filter_map(|s| s.retitled.map(|(w, _)| w)),
        );
    whens.map(|w| w.option()).collect()
}

/// One element of every kind and shape `set` takes, each known (a face's
/// kind as the engine sends it): what the engine's half builds a part of,
/// and what a selection made first is made of here. Elements that are
/// parts of something (a face, an edge, a region) come before whole ones
/// (a sketch, a plane, a row).
pub fn examples(set: Picks) -> Vec<Element> {
    let mut out = vec![];
    let face = |k| Element::Face(FaceFacts::kind(k));
    if set.faces {
        if set.flat_faces {
            out.push(face(FaceKind::Flat));
        }
        if set.round_faces {
            out.push(face(FaceKind::Round));
        }
        if !set.flat_faces && !set.round_faces {
            out.extend([
                face(FaceKind::Flat),
                face(FaceKind::Round),
                face(FaceKind::Other),
            ]);
        }
    } else if set.bodies || set.features {
        out.push(face(FaceKind::Other));
    }
    if set.places {
        out.push(Element::Place);
    }
    if set.instances {
        out.push(Element::Instance);
    }
    if set.components {
        out.push(Element::Component);
    }
    // the shapes a kind its set narrows takes: a line, a circle or an
    // arc, another
    let shapes = |straight: bool, round: bool| -> Vec<EdgeKind> {
        match (straight, round) {
            (false, false) => vec![EdgeKind::Straight, EdgeKind::Circular, EdgeKind::Other],
            (true, false) => vec![EdgeKind::Straight],
            (false, true) => vec![EdgeKind::Circular],
            (true, true) => vec![EdgeKind::Straight, EdgeKind::Circular],
        }
    };
    // a 3D sketch's curves alone, which the view takes as edges (Cut's
    // tool)
    if set.space_curves && !set.edges {
        for k in shapes(false, false) {
            out.push(Element::Edge(Some(k)));
        }
    }
    if set.edges && !set.own {
        for k in shapes(set.straight_edges, set.round_edges) {
            out.push(Element::Edge(Some(k)));
        }
    }
    // inside a sketch, the sketch's own where only its own is taken;
    // else anyone's (outside a sketch: whose is not asked)
    let curve = |k: EdgeKind, construction: bool| {
        if set.own {
            Element::sketch_curve(k, construction, true)
        } else {
            match k {
                EdgeKind::Straight => Element::curve(true, construction),
                EdgeKind::Circular => Element::Curve {
                    straight: Some(false),
                    round: Some(true),
                    construction,
                    own: None,
                },
                EdgeKind::Other => Element::Curve {
                    straight: Some(false),
                    round: Some(false),
                    construction,
                    own: None,
                },
            }
        }
    };
    if set.curves {
        for k in shapes(set.straight_curves, set.round_curves) {
            out.push(curve(k, false));
            if set.reference {
                out.push(curve(k, true));
            }
        }
    }
    if set.regions {
        out.push(Element::Region);
    }
    if set.vertices {
        let own = set.own.then_some(true);
        if !set.own {
            out.push(Element::Vertex);
        }
        out.push(Element::SketchPoint {
            construction: false,
            own,
        });
        if set.reference {
            out.push(Element::SketchPoint {
                construction: true,
                own,
            });
        }
    }
    for (takes, e) in [
        (set.sketches, Element::Sketch),
        (set.planes, Element::Plane),
        (set.axes, Element::Axis),
        (set.points, Element::Point),
        (set.bodies, Element::Body),
        (set.features, Element::Feature),
    ] {
        if takes {
            out.push(e);
        }
    }
    out
}

/// Elements of kinds `set` takes in shapes it does not, each with the
/// refusal it must give; and elements whose shape is not known, which it
/// must take (a qualifier stays open, but for what the app knows: a face
/// it found flat is not round).
pub fn qualified(set: Picks) -> (Vec<(Element, Refusal)>, Vec<Element>) {
    let mut refused = vec![];
    let mut open = vec![];
    let face = |k| Element::Face(FaceFacts::kind(k));
    if set.faces {
        match (set.flat_faces, set.round_faces) {
            (true, true) => refused.push((face(FaceKind::Other), Refusal::NotFlatOrRound)),
            (true, false) => {
                refused.push((face(FaceKind::Round), Refusal::NotFlat));
                refused.push((face(FaceKind::Other), Refusal::NotFlat));
                refused.push((
                    Element::Face(FaceFacts::found_flat(false)),
                    Refusal::NotFlat,
                ));
                open.push(Element::Face(FaceFacts::UNKNOWN));
            }
            (false, true) => {
                refused.push((face(FaceKind::Flat), Refusal::NotRound));
                refused.push((face(FaceKind::Other), Refusal::NotRound));
                refused.push((
                    Element::Face(FaceFacts::found_flat(true)),
                    Refusal::NotRound,
                ));
                open.push(Element::Face(FaceFacts::UNKNOWN));
                open.push(Element::Face(FaceFacts::found_flat(false)));
            }
            (false, false) => {}
        }
    }
    if set.edges && !set.own {
        let not = |straight: bool, round: bool| match (straight, round) {
            (true, false) => Some(Refusal::EdgeNotStraight),
            (false, true) => Some(Refusal::EdgeNotRound),
            (true, true) => Some(Refusal::EdgeNotStraightOrRound),
            (false, false) => None,
        };
        if let Some(why) = not(set.straight_edges, set.round_edges) {
            refused.push((Element::Edge(Some(EdgeKind::Other)), why));
            if !set.round_edges {
                refused.push((Element::Edge(Some(EdgeKind::Circular)), why));
            }
            if !set.straight_edges {
                refused.push((Element::Edge(Some(EdgeKind::Straight)), why));
            }
            open.push(Element::Edge(None));
        }
    }
    if set.curves {
        let own = set.own.then_some(true);
        let why = match (set.straight_curves, set.round_curves) {
            (true, false) => Some(Refusal::CurveNotStraight),
            (false, true) => Some(Refusal::CurveNotRound),
            (true, true) => Some(Refusal::CurveNotStraightOrRound),
            (false, false) => None,
        };
        if let Some(why) = why {
            let shaped = |straight, round| Element::Curve {
                straight: Some(straight),
                round: Some(round),
                construction: false,
                own,
            };
            refused.push((shaped(false, false), why));
            if !set.round_curves {
                refused.push((shaped(false, true), why));
            }
            if !set.straight_curves {
                refused.push((shaped(true, false), why));
            }
            open.push(Element::Curve {
                straight: None,
                round: None,
                construction: false,
                own,
            });
        }
        if !set.reference {
            refused.push((
                Element::curve(true, true),
                Refusal::Construction { point: false },
            ));
        }
        if set.own {
            refused.push((
                Element::sketch_curve(EdgeKind::Straight, false, false),
                Refusal::NotOwn,
            ));
        }
    }
    if set.vertices && !set.reference {
        refused.push((
            Element::SketchPoint {
                construction: true,
                own: None,
            },
            Refusal::Construction { point: true },
        ));
    }
    if set.vertices && set.own {
        refused.push((Element::sketch_point(false, false), Refusal::NotOwn));
        refused.push((Element::Vertex, Refusal::NotOwn));
    }
    (refused, open)
}

/// Every declaration of an input, with the states it exists in.
fn inputs_in(tool: &Tool) -> Vec<(&Input, Vec<Options>)> {
    let states = option_states(tool);
    tool.inputs
        .iter()
        .map(|i| {
            let under = states
                .iter()
                .filter(|s| tool.all_hold(s, i.only))
                .cloned()
                .collect();
            (i, under)
        })
        .collect()
}

/// The example picks of `input`, `n` of them, each a thing of its own:
/// parts of one body or one sketch where its set takes parts, each its
/// own body where a face stands for its body. `tag` keeps them apart
/// from other inputs' picks.
pub fn picks_for(input: &Input, n: usize, tag: &str) -> Vec<Pick> {
    picks_like(input, examples(input.set).into_iter().next(), n, tag)
}

/// `picks_for`, each of the example `e` (the first, `None` for none).
fn picks_like(input: &Input, e: Option<Element>, n: usize, tag: &str) -> Vec<Pick> {
    let Some(e) = e else {
        return vec![];
    };
    (0..n)
        .map(|i| {
            let name = format!("{tag}{i}");
            match (e, input.set.check(&e)) {
                (Element::Face(_), Ok(Taken::Body)) => {
                    Pick::new(e, "Part", name.clone()).on(format!("Body{name}").as_str())
                }
                (Element::Face(_), Ok(Taken::Feature)) => Pick::new(e, "Part", name.clone())
                    .on("Body")
                    .made_by(format!("Feature{name}").as_str()),
                (Element::Face(_) | Element::Edge(_) | Element::Vertex, _) => {
                    Pick::new(e, "Part", name).on("Body")
                }
                (Element::Region | Element::Curve { .. } | Element::SketchPoint { .. }, _) => {
                    Pick::new(e, "Sketch", name).on("Sketch")
                }
                _ => Pick::whole(e, name.as_str()),
            }
        })
        .collect()
}

/// Every input names a named set (never `NONE`) and has a prompt.
pub fn inputs_name_sets(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    for i in tool.inputs {
        match i.set.name() {
            None => out.push(format!("{}: its set is none of Picks::NAMED", i.id)),
            Some("NONE") => out.push(format!("{}: it takes nothing", i.id)),
            Some(_) => {}
        }
        if i.prompt.is_empty() {
            out.push(format!("{}: no prompt", i.id));
        }
    }
    out
}

/// Ids, conditions and partners hold together: ids unique among what
/// exists in any state; each condition about an option the tool has, of
/// its kind, naming its choices; every input, param and option exists in
/// some state; two declarations of one input take the same set;
/// partners exist and take clicks together both ways; options can be read
/// each after those its conditions read ([`read_in_order`]).
pub fn ids(tool: &Tool) -> Vec<String> {
    let mut out = read_in_order(tool);
    let states = option_states(tool);
    for s in &states {
        let mut seen = BTreeSet::new();
        for i in tool.inputs_now(s) {
            if !seen.insert(i.id) {
                out.push(format!("input {} twice under {s:?}", i.id));
            }
        }
        let mut seen = BTreeSet::new();
        for p in tool.params_now(s) {
            if !seen.insert(p.id) {
                out.push(format!("param {} twice under {s:?}", p.id));
            }
        }
        for i in tool.inputs_now(s) {
            for partner in i.together {
                if let Some(p) = tool.input(s, partner)
                    && !p.together.contains(&i.id)
                {
                    out.push(format!("{} takes clicks with {partner}, not back", i.id));
                }
            }
        }
    }
    let mut seen = BTreeSet::new();
    for o in tool.options {
        if !seen.insert(o.id) {
            out.push(format!("option {} twice", o.id));
        }
    }
    let whens = tool
        .inputs
        .iter()
        .flat_map(|i| i.only)
        .chain(tool.params.iter().flat_map(|p| p.only))
        .chain(tool.options.iter().flat_map(|o| o.only));
    for w in whens {
        let Some(o) = tool.options.iter().find(|o| o.id == w.option()) else {
            out.push(format!("a condition on {}, no option of it", w.option()));
            continue;
        };
        match (w, &o.kind) {
            (When::Is(_, names) | When::IsNot(_, names), OptKind::OneOf { choices, .. }) => {
                for n in names.iter() {
                    if !choices.iter().any(|c| c.id == *n) {
                        out.push(format!("{} has no choice {n}", o.id));
                    }
                }
            }
            (When::On(_) | When::Off(_), OptKind::Switch { .. }) => {}
            _ => out.push(format!("a condition on {} of the other kind", o.id)),
        }
    }
    for (i, under) in inputs_in(tool) {
        if under.is_empty() {
            out.push(format!("input {} exists in no state", i.id));
        }
        for partner in i.together {
            if !tool.inputs.iter().any(|p| p.id == *partner) {
                out.push(format!("{} takes clicks with {partner}, no input", i.id));
            }
        }
        // one input may take more under one option than another, its picks
        // kept (a surface's profile takes curves alone), but
        // never two sets at once
        let other = |o: &&Input| o.id == i.id && o.set != i.set;
        if (tool.inputs.iter().filter(other))
            .any(|o| under.iter().any(|s| tool.all_hold(s, o.only)))
        {
            out.push(format!("input {} takes two sets", i.id));
        }
    }
    // a param that comes with a choice not built yet (a chamfer's second
    // distance, which the engine builds and a call carries) exists once it
    // is built, as the choice does
    let to_come = |only: &[When]| {
        only.iter().any(|w| match w {
            When::Is(opt, names) => tool.options.iter().any(|o| {
                o.id == *opt
                    && matches!(&o.kind, OptKind::OneOf { choices, .. }
                        if names.iter().all(|n| choices.iter().any(|c| c.id == *n && !c.built)))
            }),
            _ => false,
        })
    };
    for p in tool.params {
        if !states.iter().any(|s| tool.all_hold(s, p.only)) && !to_come(p.only) {
            out.push(format!("param {} exists in no state", p.id));
        }
    }
    for o in tool.options {
        if !states.iter().any(|s| tool.all_hold(s, o.only)) {
            out.push(format!("option {} exists in no state", o.id));
        }
    }
    out
}

/// A call's options can be read in an order where each comes after every
/// option its conditions read (`Tool::options_read_order`), as the app reads
/// an edit's call (`tool_bind`'s `options_in_order`): no options whose
/// conditions read each other. Read in its map's order, an Extrude's
/// Direction 2 end came before Direction 2 and was lost.
pub fn read_in_order(tool: &Tool) -> Vec<String> {
    let order = tool.options_read_order();
    let mut out = vec![];
    for (k, o) in order.iter().enumerate() {
        for w in o.only {
            let after = order[k + 1..].iter().any(|later| later.id == w.option());
            if w.option() != o.id && after {
                out.push(format!(
                    "option {} exists under {}, whose conditions read it in turn",
                    o.id,
                    w.option()
                ));
            }
        }
    }
    out
}

/// Every text in the app's voice: the title in title case, headings in
/// sentence case, choices' labels in title case, prompts, tips and notes
/// as sentences.
pub fn voice(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    let mut held = |what: String, said: Result<(), voice::Fault>| {
        if let Err(fault) = said {
            out.push(format!("{what}: {fault}"));
        }
    };
    held(
        format!("title {:?}", tool.title.english()),
        voice::title_case(tool.title.english()),
    );
    for i in tool.inputs {
        held(
            format!("{} label", i.id),
            voice::sentence_case(i.label.english()),
        );
        held(format!("{} prompt", i.id), voice::check(i.prompt.english()));
        if !i.none.is_empty() {
            held(format!("{} none", i.id), voice::check(i.none.english()));
        }
    }
    for p in tool.params {
        held(
            format!("param {}", p.id),
            voice::sentence_case(p.label.english()),
        );
    }
    for o in tool.options {
        held(
            format!("option {}", o.id),
            voice::sentence_case(o.label.english()),
        );
        match &o.kind {
            OptKind::OneOf {
                choices, undecided, ..
            } => {
                if !undecided.is_empty() {
                    held(
                        format!("{} undecided", o.id),
                        voice::check(undecided.english()),
                    );
                }
                for c in choices.iter() {
                    held(
                        format!("{}.{}", o.id, c.id),
                        voice::title_case(c.label.english()),
                    );
                    if !c.tip.is_empty() {
                        held(
                            format!("{}.{} tip", o.id, c.id),
                            voice::check(c.tip.english()),
                        );
                    }
                }
            }
            OptKind::Switch { tip, .. } => {
                if !tip.is_empty() {
                    held(format!("{} tip", o.id), voice::check(tip.english()));
                }
            }
            OptKind::Text => {}
        }
    }
    out
}

/// Counts give `NeedsMore` and `TooMany` with their sentences: none
/// picked wants the least (an optional input is fine), one short wants
/// one, the least is enough, one past the most is too many.
pub fn counts(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    for (i, under) in inputs_in(tool) {
        if under.is_empty() {
            continue;
        }
        let least = i.count.least();
        if least == 0 || i.count.most().is_some_and(|m| m < least) {
            out.push(format!("{}: a count of {:?} takes nothing", i.id, i.count));
            continue;
        }
        let status = |n: u32| i.status(&picks_for(i, n as usize, i.id));
        let mut expect = |n: u32, verdict: InputVerdict, message: Option<cad_words::Text>| {
            let s = status(n);
            if (s.verdict, s.rule, s.message.clone()) != (verdict, None, message.clone()) {
                out.push(format!(
                    "{} with {n}: {:?} {:?}, not {verdict:?} {message:?}",
                    i.id, s.verdict, s.message
                ));
            }
        };
        if i.optional {
            expect(0, InputVerdict::Ok, None);
        } else {
            expect(
                0,
                InputVerdict::NeedsMore(least),
                Some(messages::needs_more(least)),
            );
        }
        if least > 1 {
            expect(
                least - 1,
                InputVerdict::NeedsMore(1),
                Some(messages::needs_more(1)),
            );
        }
        expect(least, InputVerdict::Ok, None);
        if let Some(most) = i.count.most() {
            expect(most, InputVerdict::Ok, None);
            expect(
                most + 1,
                InputVerdict::TooMany,
                Some(messages::too_many(most, most + 1)),
            );
        }
    }
    out
}

/// Each rule an input declares, broken, gives its verdict and sentence;
/// a rule that can never be broken where it is (on an input of one, or
/// of a set without what it is about) is said.
pub fn rules(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    for (i, under) in inputs_in(tool) {
        if under.is_empty() {
            continue;
        }
        for rule in i.rules {
            match breaking(i, *rule) {
                Err(why) => out.push(format!("{} {rule:?}: {why}", i.id)),
                Ok(cases) => {
                    for (picks, verdict) in cases {
                        let s = i.status(&picks);
                        let want: Option<cad_words::Text> =
                            Some(messages::rule(*rule, verdict).into());
                        if (s.verdict, s.rule, &s.message) != (verdict, Some(*rule), &want) {
                            out.push(format!(
                                "{} {rule:?}, {} picks: {:?} {:?} {:?}",
                                i.id,
                                picks.len(),
                                s.verdict,
                                s.rule,
                                s.message
                            ));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Picks breaking `rule` in `input`, with the verdict each must give.
fn breaking(input: &Input, rule: Rule) -> Result<Vec<(Vec<Pick>, InputVerdict)>, &'static str> {
    let fits = |n: u32| n >= input.count.least() && input.count.most().is_none_or(|m| n <= m);
    let set = input.set;
    let has = |e: &Element| set.check(e).is_ok();
    let line = |name: &str, a: [f64; 3], b: [f64; 3]| -> Option<Pick> {
        let e = [
            Element::Edge(Some(EdgeKind::Straight)),
            Element::curve(true, false),
        ]
        .into_iter()
        .find(|e| has(e))?;
        Some(Pick::new(e, "Part", name).on("Body").ends(a, b))
    };
    let (o, x, xy) = ([0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
    match rule {
        Rule::Distinct => {
            if !fits(2) {
                return Err("an input of one cannot pick a thing twice");
            }
            let p = picks_for(input, 1, "Twice").remove(0);
            Ok(vec![(vec![p.clone(), p], InputVerdict::TooMany)])
        }
        Rule::SameBody | Rule::SameSketch => {
            if !fits(2) {
                return Err("an input of one is always of one owner");
            }
            let part = |e: &Element| {
                if rule == Rule::SameBody {
                    matches!(e, Element::Face(_) | Element::Edge(_) | Element::Vertex)
                } else {
                    matches!(
                        e,
                        Element::Region | Element::Curve { .. } | Element::SketchPoint { .. }
                    )
                }
            };
            let e = examples(set)
                .into_iter()
                .find(part)
                .ok_or("its set takes nothing the rule is about")?;
            let a = Pick::new(e, "Part", "A").on("One");
            let b = Pick::new(e, "Part", "B").on("Other");
            Ok(vec![(vec![a, b], InputVerdict::TooMany)])
        }
        Rule::EndToEnd | Rule::Closed => {
            let a = line("A", o, x).ok_or("its set takes no edges or curves")?;
            let mut cases = vec![];
            if fits(2) {
                // a gap; for Closed, an open pair is not closed either
                let gap = line("B", [20.0, 0.0, 0.0], [30.0, 0.0, 0.0]).ok_or("no curve")?;
                cases.push((vec![a.clone(), gap], InputVerdict::NeedsMore(1)));
            }
            if fits(3) {
                let b = line("B", x, xy).ok_or("no curve")?;
                let c = line("C", x, [10.0, -10.0, 0.0]).ok_or("no curve")?;
                cases.push((vec![a, b, c], InputVerdict::TooMany));
            }
            if cases.is_empty() {
                return Err("an input of one is always end to end");
            }
            Ok(cases)
        }
        Rule::Coplanar => {
            if !fits(2) {
                return Err("an input of one is always in one plane");
            }
            let e = examples(set)
                .into_iter()
                .find(|e| matches!(e, Element::Face(_) | Element::Plane))
                .ok_or("its set takes no faces or planes")?;
            let up = [0.0, 0.0, 1.0];
            let a = Pick::new(e, "Part", "A").on("Body").in_plane(o, up);
            let b = Pick::new(e, "Part", "B")
                .on("Body")
                .in_plane([0.0, 0.0, 5.0], up);
            Ok(vec![(vec![a, b], InputVerdict::TooMany)])
        }
    }
}

/// A selection made first fills the inputs in order: the least of each
/// required input's examples, input after input, lands each in its own
/// input, none earlier taking it; and every element landed is one its
/// input's set takes.
pub fn fill_order(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    for s in option_states(tool) {
        let mut selection = vec![];
        let mut want = Inputs::new();
        let required: Vec<&Input> = tool
            .inputs_now(&s)
            .filter(|i| !i.optional && !i.after)
            .collect();
        for (k, i) in required.iter().enumerate() {
            // an example an earlier input of no most takes is that one's
            // by the contract's order (a face is a mirror's feature before
            // its plane): its own is the first no such input takes
            let swallowed = |e: &Element| {
                required[..k]
                    .iter()
                    .any(|x| x.count.most().is_none() && x.set.check(e).is_ok())
            };
            let own = examples(i.set)
                .into_iter()
                .find(|e| !swallowed(e))
                .or_else(|| examples(i.set).into_iter().next());
            for p in picks_like(i, own, i.count.least() as usize, i.id) {
                want.put(i.id, p.clone());
                selection.push(p);
            }
        }
        let filled = tool.fill(&s, &selection);
        for i in tool.inputs_now(&s) {
            if filled.inputs.of(i.id) != want.of(i.id) {
                out.push(format!(
                    "under {s:?} {} got {} of the selection, not its own {}",
                    i.id,
                    filled.inputs.of(i.id).len(),
                    want.of(i.id).len()
                ));
            }
        }
        for i in tool.inputs_now(&s) {
            for p in filled.inputs.of(i.id) {
                if i.set.check(&p.element).is_err() {
                    out.push(format!("under {s:?} {} got what it does not take", i.id));
                }
            }
        }
    }
    out
}

/// Tab follows the inputs that exist, in order, round from the last to
/// the first.
pub fn tab_order(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    for s in option_states(tool) {
        let order: Vec<&str> = tool.inputs_now(&s).map(|i| i.id).collect();
        if tool.tab_order(&s) != order {
            out.push(format!("under {s:?} Tab goes {:?}", tool.tab_order(&s)));
        }
        let Some(first) = order.first() else {
            continue;
        };
        let mut at = *first;
        let mut visited = vec![];
        for _ in 0..order.len() {
            visited.push(at);
            match tool.next_input(&s, at) {
                Some(next) => at = next,
                None => break,
            }
        }
        if visited != order || at != *first {
            out.push(format!(
                "under {s:?} Tab visits {visited:?} and comes to {at}"
            ));
        }
    }
    out
}

/// The prompt shown is the first input's still wanting picks, or the
/// box clicks go into while it wants them; none once all have enough.
pub fn prompts(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    for s in option_states(tool) {
        let empty = Inputs::new();
        let first = tool.inputs_now(&s).find(|i| !i.optional).map(|i| i.prompt);
        if tool.prompt(&s, None, &empty) != first {
            out.push(format!(
                "under {s:?} with nothing picked the prompt is not the first input's"
            ));
        }
        for i in tool.inputs_now(&s).filter(|i| !i.optional) {
            if tool.prompt(&s, Some(i.id), &empty) != Some(i.prompt) {
                out.push(format!(
                    "under {s:?} {} ringed, its prompt does not show",
                    i.id
                ));
            }
        }
        let mut full = Inputs::new();
        for i in tool.inputs_now(&s) {
            for p in picks_for(i, i.count.least() as usize, i.id) {
                full.put(i.id, p);
            }
        }
        if let Some(p) = tool.prompt(&s, None, &full) {
            out.push(format!(
                "under {s:?} every input has enough, yet {p:?} shows"
            ));
        }
    }
    out
}

/// Each qualifier refuses what it narrows away, with its sentence, a
/// shape refused stopping the click (construction, and in a sketch what is
/// not its own, looked past); what is not known stays open.
pub fn qualifiers(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    let sets: BTreeSet<&str> = tool.inputs.iter().filter_map(|i| i.set.name()).collect();
    for (name, set) in Picks::NAMED.iter().filter(|(n, _)| sets.contains(n)) {
        let (refused, open) = qualified(*set);
        for (e, want) in refused {
            match set.check(&e) {
                Err(r) if r == want => {
                    match r.sentence().map(|m| voice::check(m.english())) {
                        Some(Ok(())) => {}
                        Some(Err(f)) => out.push(format!("{name}: {r:?} says it badly: {f}")),
                        None => out.push(format!("{name}: {r:?} says nothing")),
                    }
                    let past = matches!(r, Refusal::Construction { .. } | Refusal::NotOwn);
                    if r.looks_past() != past {
                        out.push(format!("{name}: {r:?} should stop the click"));
                    }
                }
                got => out.push(format!("{name}: {e:?} gives {got:?}, not {want:?}")),
            }
        }
        for e in open {
            if set.check(&e).is_err() {
                out.push(format!(
                    "{name}: {e:?} is refused, though its shape is not known"
                ));
            }
        }
        for e in examples(*set) {
            if set.check(&e).is_err() {
                out.push(format!("{name}: its own example {e:?} is refused"));
            }
        }
    }
    out
}

/// Each option is of its kind: a choice of two or more (never on and
/// off: a switch), its ids its own, starting at a built choice or
/// undecided; a switch on or off.
pub fn options(tool: &Tool) -> Vec<String> {
    let mut out = vec![];
    for o in tool.options {
        match &o.kind {
            OptKind::OneOf {
                choices,
                default,
                undecided,
                ..
            } => {
                if choices.len() < 2 {
                    out.push(format!("{}: one choice is no choice: a switch", o.id));
                }
                let ids: BTreeSet<&str> = choices.iter().map(|c| c.id).collect();
                if ids.len() != choices.len() {
                    out.push(format!("{}: a choice twice", o.id));
                }
                let on_off = ["on", "off", "yes", "no", "true", "false"];
                if choices.len() == 2 && choices.iter().all(|c| on_off.contains(&c.id)) {
                    out.push(format!("{}: on or off is a switch", o.id));
                }
                match default {
                    Some(d) if !choices.iter().any(|c| c.id == *d && c.built) => {
                        out.push(format!("{}: starts at {d}, no built choice", o.id))
                    }
                    Some(_) if !undecided.is_empty() => out.push(format!(
                        "{}: a note for an undecided start it has not",
                        o.id
                    )),
                    _ => {}
                }
            }
            OptKind::Switch { .. } | OptKind::Text => {}
        }
    }
    out
}

/// Params start in their range, a range its least first, a count whole,
/// a handle of their kind.
pub fn params(tool: &Tool) -> Vec<String> {
    use crate::contract::{Handle, ParamKind};
    let mut out = vec![];
    for p in tool.params {
        if let Some((least, most)) = p.range {
            if least > most {
                out.push(format!("{}: a range from {least} down to {most}", p.id));
            }
            if p.default.abs() < least || p.default.abs() > most {
                out.push(format!(
                    "{}: starts at {}, outside {least}..={most}",
                    p.id, p.default
                ));
            }
        }
        for c in p.presets {
            match c.id.parse::<f64>() {
                Ok(v) if p.held(v) == v => {}
                _ => out.push(format!("{}: its preset {} is no value of it", p.id, c.id)),
            }
        }
        if p.kind == ParamKind::Count && (p.default.fract() != 0.0 || p.default < 0.0) {
            out.push(format!("{}: a count starting at {}", p.id, p.default));
        }
        let fits = match p.handle {
            None => true,
            Some(Handle::Angle) => matches!(p.kind, ParamKind::Angle | ParamKind::Count),
            Some(Handle::Arrow | Handle::Radius) => {
                matches!(p.kind, ParamKind::Length | ParamKind::Count)
            }
            // moves, turns and scales: its params lengths, angles and
            // factors (Scale's)
            Some(Handle::Transform) => matches!(
                p.kind,
                ParamKind::Length | ParamKind::Angle | ParamKind::Factor
            ),
            Some(Handle::Count) => p.kind == ParamKind::Count,
            Some(Handle::Tension) => p.kind == ParamKind::Factor,
        };
        if !fits {
            out.push(format!(
                "{}: a {:?} handle on a {:?}",
                p.id, p.handle, p.kind
            ));
        }
    }
    out
}

/// A gizmo sits where its place says: on an input the contract has, or
/// against a param with a gizmo of its own.
pub fn gizmos(tool: &Tool) -> Vec<String> {
    use crate::contract::Place;
    let mut out = vec![];
    for p in tool.params {
        if let Place::Pick(input) = p.place
            && !tool.inputs.iter().any(|i| i.id == input)
        {
            out.push(format!("{}: sits on {input}, no input", p.id));
        }
        if p.handle.is_none() && (p.place != Place::Preview || p.against.is_some()) {
            out.push(format!("{}: placed, with no gizmo", p.id));
        }
        if let Some(other) = p.against
            && !tool
                .params
                .iter()
                .any(|q| q.id == other && q.handle.is_some())
        {
            out.push(format!("{}: against {other}, no param with a gizmo", p.id));
        }
    }
    out
}

/// A panel laid out by its sections holds everything once: each input,
/// param and option in one section, every item naming one the contract
/// has, a section's heading in sentence case and an action's tip a
/// sentence (`Tool::sections`; none declared, the panel is not drawn from
/// the contract yet).
pub fn sections(tool: &Tool) -> Vec<String> {
    use crate::contract::Item;
    let mut out = vec![];
    if tool.sections.is_empty() {
        return out;
    }
    let mut placed: Vec<(&str, &str)> = vec![];
    for s in tool.sections {
        if !s.title.is_empty()
            && let Err(fault) = voice::sentence_case(s.title.english())
        {
            out.push(format!("section {}: {fault}", s.id));
        }
        if let Some((_, title)) = s.retitled
            && let Err(fault) = voice::sentence_case(title.english())
        {
            out.push(format!("section {}: {fault}", s.id));
        }
        for item in s.items {
            let (what, id, there) = match item {
                Item::Input(id) => ("input", *id, tool.inputs.iter().any(|i| i.id == *id)),
                Item::Param(id) => ("param", *id, tool.params.iter().any(|p| p.id == *id)),
                Item::Opt(id) => ("option", *id, tool.options.iter().any(|o| o.id == *id)),
                Item::Note(text) => {
                    if let Err(fault) = voice::check(text.english()) {
                        out.push(format!("section {}: {fault}", s.id));
                    }
                    continue;
                }
                Item::Action(a) => {
                    if let Err(fault) = voice::check(a.tip.english()) {
                        out.push(format!("action {}: {fault}", a.label));
                    }
                    if let Err(fault) = voice::title_case(a.label.english()) {
                        out.push(format!("action {}: {fault}", a.label));
                    }
                    continue;
                }
            };
            if !there {
                out.push(format!("section {}: {what} {id} is not the tool's", s.id));
            }
            if placed.contains(&(what, id)) {
                out.push(format!("{what} {id} in two sections"));
            }
            placed.push((what, id));
        }
        // a switch in its header (Direction 2's) is placed there; a summary
        // says an option's choice, which must be one of several
        if let Some(id) = s.switch {
            match tool.options.iter().find(|o| o.id == id).map(|o| &o.kind) {
                Some(crate::OptKind::Switch { .. }) => {}
                _ => out.push(format!(
                    "section {}: its switch {id} is no switch of the tool's",
                    s.id
                )),
            }
            if placed.contains(&("option", id)) {
                out.push(format!("option {id} in two sections"));
            }
            placed.push(("option", id));
        }
        if let Some(id) = s.summary
            && !matches!(
                tool.options.iter().find(|o| o.id == id).map(|o| &o.kind),
                Some(crate::OptKind::OneOf { .. })
            )
        {
            out.push(format!(
                "section {}: its summary {id} is no choice of the tool's",
                s.id
            ));
        }
    }
    // the main value is the panel's top row, unless a section lists it
    // with the values it goes with (Scale's factor, X's with Y's and Z's:
    // the app's `feature_ops::main_in_sections`), so it needs none
    let missing = tool
        .inputs
        .iter()
        .map(|i| ("input", i.id))
        .chain(
            tool.params
                .iter()
                .filter(|p| !p.main)
                .map(|p| ("param", p.id)),
        )
        .chain(tool.options.iter().map(|o| ("option", o.id)));
    for (what, id) in missing {
        if !placed.contains(&(what, id)) {
            out.push(format!("{what} {id} in no section"));
            placed.push((what, id));
        }
    }
    out
}

/// Every check, over one contract.
pub fn all(tool: &Tool) -> Vec<String> {
    [
        inputs_name_sets,
        ids,
        voice,
        counts,
        rules,
        fill_order,
        tab_order,
        prompts,
        qualifiers,
        options,
        params,
        gizmos,
        sections,
    ]
    .iter()
    .flat_map(|check| check(tool))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{Choice, Count, Handle, Opt, Param};

    /// `check` over `tool` names what `says`.
    #[track_caller]
    fn caught(check: fn(&Tool) -> Vec<String>, tool: &Tool, says: &str) {
        let found = check(tool);
        assert!(
            found.iter().any(|f| f.contains(says)),
            "{says:?} not caught: {found:#?}"
        );
    }

    const fn tool(inputs: &'static [Input], options: &'static [Opt]) -> Tool {
        Tool {
            id: "feature.broken",
            version: 1,
            title: cad_words::Msg::typed("Broken"),
            inputs,
            params: &[],
            options,
            sections: &[],
        }
    }

    const MODE: &[Opt] = &[Opt::one_of(
        "mode",
        cad_words::Msg::typed("Mode"),
        &[
            Choice::new("one", cad_words::Msg::typed("One")),
            Choice::new("two", cad_words::Msg::typed("Two")),
        ],
    )];

    /// The frame is worth only what it catches: a contract breaking each
    /// rule, caught by its check with words that say what is wrong.
    #[test]
    fn each_check_catches_the_contract_that_breaks_it() {
        // a set of its own, no prompt
        const INLINE: Tool = tool(
            &[Input::new(
                "own",
                cad_words::Msg::typed("Own"),
                Picks {
                    edges: true,
                    vertices: true,
                    ..Picks::NONE
                },
                Count::One,
            )],
            &[],
        );
        caught(
            inputs_name_sets,
            &INLINE,
            "own: its set is none of Picks::NAMED",
        );
        caught(inputs_name_sets, &INLINE, "own: no prompt");

        const IDS: Tool = tool(
            &[
                Input::new("a", cad_words::Msg::typed("A"), Picks::FACES, Count::One)
                    .prompt(cad_words::Msg::typed("Click a face"))
                    .together(&["b"]),
                Input::new("b", cad_words::Msg::typed("B"), Picks::EDGES, Count::One)
                    .prompt(cad_words::Msg::typed("Click an edge")),
                Input::new("b", cad_words::Msg::typed("B"), Picks::FACES, Count::One)
                    .prompt(cad_words::Msg::typed("Click a face")),
                Input::new("c", cad_words::Msg::typed("C"), Picks::FACES, Count::One)
                    .prompt(cad_words::Msg::typed("Click a face"))
                    .only(&[When::On("mode")]),
                Input::new("d", cad_words::Msg::typed("D"), Picks::FACES, Count::One)
                    .prompt(cad_words::Msg::typed("Click a face"))
                    .only(&[When::Is("nothing", &["x"])]),
                Input::new("e", cad_words::Msg::typed("E"), Picks::FACES, Count::One)
                    .prompt(cad_words::Msg::typed("Click a face"))
                    .only(&[When::Is("mode", &["neither"])]),
            ],
            MODE,
        );
        caught(ids, &IDS, "a takes clicks with b, not back");
        caught(ids, &IDS, "input b twice");
        caught(ids, &IDS, "input b takes two sets");
        caught(ids, &IDS, "a condition on mode of the other kind");
        caught(ids, &IDS, "input c exists in no state");
        caught(ids, &IDS, "a condition on nothing, no option of it");
        caught(ids, &IDS, "mode has no choice neither");

        const VOICE: Tool = Tool {
            title: cad_words::Msg::typed("Broken tool"),
            inputs: &[Input::new(
                "a",
                cad_words::Msg::typed("Bodies To Cut"),
                Picks::FACES,
                Count::One,
            )
            .prompt(cad_words::Msg::typed("click a face"))],
            options: &[Opt::one_of(
                "mode",
                cad_words::Msg::typed("Mode"),
                &[
                    Choice::new("one", cad_words::Msg::typed("Mid plane")),
                    Choice::new("two", cad_words::Msg::typed("Two"))
                        .tip(cad_words::Msg::typed("Built by FreeCAD")),
                ],
            )],
            ..tool(&[], &[])
        };
        caught(
            voice,
            &VOICE,
            "title \"Broken tool\": tool wants a capital in a title",
        );
        caught(voice, &VOICE, "a label: To wants no capital in a heading");
        caught(voice, &VOICE, "a prompt: it starts in lower case");
        caught(voice, &VOICE, "mode.one: plane wants a capital in a title");
        caught(voice, &VOICE, "mode.two tip: it names the engine (FreeCAD)");

        // a range from three down to two: the count the check must refuse
        #[allow(clippy::reversed_empty_ranges)]
        const COUNTS: Tool = tool(
            &[
                Input::new(
                    "none",
                    cad_words::Msg::typed("None"),
                    Picks::FACES,
                    Count::AtLeast(0),
                )
                .prompt(cad_words::Msg::typed("Click")),
                Input::new(
                    "back",
                    cad_words::Msg::typed("Back"),
                    Picks::FACES,
                    Count::Range(3..=2),
                )
                .prompt(cad_words::Msg::typed("Click")),
            ],
            &[],
        );
        caught(counts, &COUNTS, "none: a count of AtLeast(0) takes nothing");
        caught(
            counts,
            &COUNTS,
            "back: a count of Range(3..=2) takes nothing",
        );

        const RULES: Tool = tool(
            &[
                Input::new(
                    "one",
                    cad_words::Msg::typed("One"),
                    Picks::FACES,
                    Count::One,
                )
                .rules(&[Rule::Distinct])
                .prompt(cad_words::Msg::typed("Click")),
                Input::new(
                    "edges",
                    cad_words::Msg::typed("Edges"),
                    Picks::EDGES,
                    Count::AtLeast(1),
                )
                .rules(&[Rule::SameSketch, Rule::Coplanar])
                .prompt(cad_words::Msg::typed("Click")),
                Input::new(
                    "faces",
                    cad_words::Msg::typed("Faces"),
                    Picks::FACES,
                    Count::AtLeast(1),
                )
                .rules(&[Rule::EndToEnd])
                .prompt(cad_words::Msg::typed("Click")),
            ],
            &[],
        );
        caught(
            rules,
            &RULES,
            "one Distinct: an input of one cannot pick a thing twice",
        );
        caught(
            rules,
            &RULES,
            "edges SameSketch: its set takes nothing the rule is about",
        );
        caught(
            rules,
            &RULES,
            "edges Coplanar: its set takes no faces or planes",
        );
        caught(
            rules,
            &RULES,
            "faces EndToEnd: its set takes no edges or curves",
        );

        // any face first, unbounded: a face of its own never reaches the
        // next (a plane would: a mirror's features before its plane)
        const ORDER: Tool = tool(
            &[
                Input::new(
                    "faces",
                    cad_words::Msg::typed("Faces"),
                    Picks::FACES,
                    Count::AtLeast(1),
                )
                .prompt(cad_words::Msg::typed("Click")),
                Input::new(
                    "face",
                    cad_words::Msg::typed("Face"),
                    Picks::FACES,
                    Count::One,
                )
                .prompt(cad_words::Msg::typed("Click")),
            ],
            &[],
        );
        caught(
            fill_order,
            &ORDER,
            "face got 0 of the selection, not its own 1",
        );
        caught(
            fill_order,
            &ORDER,
            "faces got 2 of the selection, not its own 1",
        );

        const OPTIONS: Tool = tool(
            &[],
            &[
                Opt::one_of(
                    "alone",
                    cad_words::Msg::typed("Alone"),
                    &[Choice::new("only", cad_words::Msg::typed("Only"))],
                ),
                Opt::one_of(
                    "flag",
                    cad_words::Msg::typed("Flag"),
                    &[
                        Choice::new("on", cad_words::Msg::typed("On")),
                        Choice::new("off", cad_words::Msg::typed("Off")),
                    ],
                ),
                Opt::one_of(
                    "later",
                    cad_words::Msg::typed("Later"),
                    &[
                        Choice::new("a", cad_words::Msg::typed("A")).not_built(),
                        Choice::new("b", cad_words::Msg::typed("B")),
                    ],
                ),
            ],
        );
        caught(
            options,
            &OPTIONS,
            "alone: one choice is no choice: a switch",
        );
        caught(options, &OPTIONS, "flag: on or off is a switch");
        caught(options, &OPTIONS, "later: starts at a, no built choice");

        const PARAMS: Tool = Tool {
            params: &[
                Param::angle("turn", cad_words::Msg::typed("Turn"), 400.0).range(0.0, 360.0),
                Param::length("depth", cad_words::Msg::typed("Depth"), 5.0).handle(Handle::Angle),
                Param::count("copies", cad_words::Msg::typed("Copies"), 2.5),
                Param::length("wall", cad_words::Msg::typed("Wall"), 1.0).range(10.0, 0.0),
            ],
            ..tool(&[], &[])
        };
        caught(params, &PARAMS, "turn: starts at 400, outside 0..=360");
        caught(params, &PARAMS, "depth: a Some(Angle) handle on a Length");
        caught(params, &PARAMS, "copies: a count starting at 2.5");
        caught(params, &PARAMS, "wall: a range from 10 down to 0");
    }

    /// Revolve's option states: every built choice, undecided where it
    /// starts so, each switch both ways; a switch not built only as it
    /// starts.
    #[test]
    fn option_states_cover_every_choice_and_switch() {
        let revolve = option_states(&crate::REVOLVE);
        // result 3, operation 2 and undecided, merge 2 (the bodies it may
        // merge into), end 3: the conditions read them; the wall's side
        // changes nothing that exists
        assert_eq!(revolve.len(), 3 * 3 * 2 * 3);
        assert!(
            revolve
                .iter()
                .any(|s| crate::REVOLVE.chosen(s, "operation").is_none())
        );
        // Fillet: Face Fillet and the chamfer types not built are not
        // states; nor is Multiple radii on
        let fillet = option_states(&crate::FILLET);
        assert_eq!(fillet.len(), 2);
        // an extrude: result 3, operation 3, merge, its end 8, draft,
        // Direction 2, its end 7 and its draft, where it starts 3, not the product of all of them
        assert_eq!(
            option_states(&crate::EXTRUDE).len(),
            3 * 3 * 2 * 8 * 2 * 2 * 7 * 2 * 3
        );
        assert!(
            fillet
                .iter()
                .all(|s| !crate::FILLET.is_on(s, "multiple_radii"))
        );
    }
}
