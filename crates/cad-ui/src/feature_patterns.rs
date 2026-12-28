//! Linear Pattern, Circular Pattern and Mirror while they run: what they copy (features, or bodies), the direction,
//! axis or plane, and their counts and spacings, as their specs are built
//! from them. GPUI-free; a modelling tool's op (`feature_ops::Op::Pattern`).
//! On their contracts: their picks, panel, clicks and
//! gizmos are the frame's (`tool_bind`), these fields what their specs are
//! built from, and the pattern's maths (where its copies are, a count's
//! dot round its axis).

use crate::feature_edit::FeatureTool;
use crate::feature_ops::{Field, OpKind};
use cad_core::ids::ObjectName;
use cad_protocol::methods::feature::ElementRef;
use cad_sketch::tools::FieldKind;
use cad_words::ui::feature_patterns as words;

/// What a pattern copies, while it runs: features, or bodies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copies {
    pub bodies: bool,
    pub features: Vec<ObjectName>,
    pub body_names: Vec<ObjectName>,
}

impl Copies {
    /// The list in use.
    pub fn list(&self) -> &[ObjectName] {
        if self.bodies {
            &self.body_names
        } else {
            &self.features
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list().is_empty()
    }
}

/// A pattern running. Its main value is a linear pattern's spacing (its
/// sign the way it goes) or a circular pattern's count.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub kind: OpKind,
    pub copies: Copies,
    /// Direction 1, a circular pattern's axis, a mirror's plane.
    pub first: Option<ElementRef>,
    /// Linear: instances along Direction 1.
    pub count: u32,
    /// Circular: the other way round.
    pub reversed: bool,
    /// Linear: Direction 2 is on, and its direction, spacing and count.
    pub second_on: bool,
    pub second: Option<ElementRef>,
    pub spacing2: f64,
    pub count2: u32,
    /// Circular: the angle shared out (`equal`), or between neighbours.
    pub angle: f64,
    pub equal: bool,
    /// The kernel has placed it once: the handle knows where to go.
    pub placed: bool,
    /// Circular: a point on the axis its handles turn about, as the
    /// kernel placed it.
    pub pivot: Option<glam::DVec3>,
    /// The instances left out, by their place along each direction: a
    /// linear pattern's `[i, j]`, a circular one's `[k, 0]` (`[0, 0]` the
    /// original, never left out).
    pub skip: Vec<[u32; 2]>,
}

impl Pattern {
    pub fn new(kind: OpKind) -> Self {
        Self {
            kind,
            copies: Copies::default(),
            first: None,
            count: 3,
            reversed: false,
            second_on: false,
            second: None,
            spacing2: 10.0,
            count2: 2,
            angle: 360.0,
            equal: true,
            placed: false,
            pivot: None,
            skip: vec![],
        }
    }

    /// A linear pattern going two ways: Direction 2 on and picked, as
    /// `spec` sends it.
    pub fn two_way(&self) -> bool {
        self.kind == OpKind::LinearPattern && self.second_on && self.second.is_some()
    }

    /// How many instances it has along each direction (the original one
    /// of them): a circular pattern's count along its only one.
    pub fn counts(&self, main: f64) -> [u32; 2] {
        match self.kind {
            OpKind::LinearPattern => [
                self.count.max(1),
                if self.two_way() {
                    self.count2.max(1)
                } else {
                    1
                },
            ],
            OpKind::CircularPattern => [main.round().max(2.0) as u32, 1],
            _ => [1, 1],
        }
    }

    /// The instances left out that it still has (fewer copies drop the
    /// ones past the end).
    pub fn skipped(&self, main: f64) -> Vec<[u32; 2]> {
        let [n1, n2] = self.counts(main);
        self.skip
            .iter()
            .copied()
            .filter(|&[i, j]| i < n1 && j < n2 && [i, j] != [0, 0])
            .collect()
    }
}

pub fn waiting(p: &Pattern) -> bool {
    p.copies.is_empty() || p.first.is_none() || second_waits(p)
}

/// A linear pattern with Direction 2 switched on and nothing picked for
/// it: it waits for one, rather than building one
/// way without a word.
fn second_waits(p: &Pattern) -> bool {
    p.kind == OpKind::LinearPattern && p.second_on && p.second.is_none()
}

pub fn result_name(p: &Pattern) -> &'static str {
    match p.kind {
        OpKind::LinearPattern => words::LINEAR_PATTERN.text(),
        OpKind::CircularPattern => words::CIRCULAR_PATTERN.text(),
        _ => words::MIRROR.text(),
    }
}

pub fn fields(tool: &FeatureTool, p: &Pattern) -> Vec<Field> {
    let count = |label, value: f64, path| Field {
        label,
        value,
        kind: FieldKind::Length,
        whole: true,
        path: Some(path),
    };
    match p.kind {
        OpKind::LinearPattern => {
            let mut out = vec![
                Field {
                    label: words::SPACING.text(),
                    value: tool.value,
                    kind: FieldKind::Length,
                    whole: false,
                    path: Some("spacing"),
                },
                count(words::INSTANCES.text(), p.count as f64, "count"),
            ];
            if p.second_on {
                out.push(Field {
                    label: words::SPACING_2.text(),
                    value: p.spacing2,
                    kind: FieldKind::Length,
                    whole: false,
                    path: Some("spacing2"),
                });
                out.push(count(words::INSTANCES_2.text(), p.count2 as f64, "count2"));
            }
            out
        }
        OpKind::CircularPattern => vec![
            count(words::INSTANCES.text(), tool.value, "count"),
            Field {
                label: words::ANGLE.text(),
                value: p.angle,
                kind: FieldKind::Angle,
                whole: false,
                path: Some("angle"),
            },
        ],
        _ => vec![],
    }
}

/// A count typed: a whole number, one at least.
fn whole(value: f64, least: f64) -> Result<f64, cad_words::Text> {
    let n = value.round();
    if n < least {
        return Err(words::least_at_least(&least));
    }
    Ok(n)
}

pub fn set_field(p: &mut Pattern, index: usize, value: f64) -> Result<(), cad_words::Text> {
    match (p.kind, index) {
        (OpKind::LinearPattern, 1) => p.count = whole(value, 1.0)? as u32,
        (OpKind::LinearPattern, 2) => p.spacing2 = value,
        (OpKind::LinearPattern, 3) => p.count2 = whole(value, 1.0)? as u32,
        (OpKind::CircularPattern, 1) => p.angle = value,
        _ => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
    Ok(())
}

/// The main value typed, its way settled (`feature_ops::minus`): a
/// circular pattern's count whole (two at least).
pub fn typed_main(p: &Pattern, value: f64) -> f64 {
    match p.kind {
        OpKind::CircularPattern => value.round().max(2.0),
        _ => value,
    }
}

/// A build came back (`feature_ops::built`): where its handles start,
/// once the kernel has placed it; a linear pattern's directions and a
/// circular pattern's axis.
#[allow(clippy::too_many_arguments)]
pub fn placed(
    tool_anchor: &mut glam::DVec3,
    tool_axis: &mut glam::DVec3,
    placed_refs: &mut Vec<cad_protocol::methods::feature::PlacedRef>,
    p: &mut Pattern,
    anchor: Option<[f64; 3]>,
    axis: Option<[f64; 3]>,
    pivot: Option<[f64; 3]>,
    refs: &[cad_protocol::methods::feature::PlacedRef],
) {
    if let (Some(anchor), Some(axis)) = (anchor, axis) {
        p.placed = true;
        *tool_anchor = glam::DVec3::from_array(anchor);
        *tool_axis = glam::DVec3::from_array(axis).normalize_or_zero();
    }
    p.pivot = pivot.map(glam::DVec3::from_array);
    if p.kind == OpKind::LinearPattern {
        *placed_refs = refs.to_vec();
    }
}

/// A circular pattern's count most a drag gives: past it the copies are
/// too close to tell apart, and too many to build at a drag's pace.
pub const MOST_COPIES: f64 = 72.0;

/// Where the copy a circular pattern's count moves sits, in degrees
/// round its axis: the first copy where the angle is shared out (more
/// copies, closer), the last where it is between neighbours (more copies,
/// further round).
pub fn count_angle(p: &Pattern, count: f64) -> f64 {
    let a = p.angle;
    if !p.equal {
        a * (count - 1.0)
    } else if (a.abs() - 360.0).abs() < 1e-9 {
        a / count
    } else {
        a / (count - 1.0).max(1.0)
    }
}

/// The count that puts the copy the count moves at `angle` (degrees):
/// whole, two at least, `MOST_COPIES` at most.
pub fn count_at(p: &Pattern, angle: f64) -> f64 {
    let a = p.angle;
    let n = if !p.equal {
        if a.abs() < 1e-9 { 2.0 } else { angle / a + 1.0 }
    } else if angle.abs() < 1e-6 || angle * a <= 0.0 {
        MOST_COPIES
    } else if (a.abs() - 360.0).abs() < 1e-9 {
        a / angle
    } else {
        a / angle + 1.0
    };
    n.round().clamp(2.0, MOST_COPIES)
}

/// The angle between neighbouring copies of a circular pattern of
/// `count`, as the engine turns them (the angle shared out, or itself).
fn circular_step(p: &Pattern, count: f64) -> f64 {
    if !p.equal {
        p.angle
    } else if (p.angle.abs() - 360.0).abs() < 1e-9 {
        p.angle / count
    } else {
        p.angle / (count - 1.0).max(1.0)
    }
}

/// Where each copy is, by its place (the original not among them), once
/// the engine has placed the pattern: the dots the Instances to Skip box
/// shows. A linear pattern's along its directions as
/// its handles go, a circular one's round the axis its handles turn about.
pub fn instances(tool: &FeatureTool, p: &Pattern) -> Vec<([u32; 2], glam::DVec3)> {
    use glam::DVec3;
    if !p.placed || tool.waiting() {
        return vec![];
    }
    let [n1, n2] = p.counts(tool.value);
    let mut out = vec![];
    match p.kind {
        OpKind::LinearPattern => {
            let a1 = tool.axis.normalize_or_zero();
            let a2 = p
                .second_on
                .then(|| tool.placed.get(1))
                .flatten()
                .and_then(|r| Some((r.points.first()?, r.points.get(1)?)))
                .map(|(a, b)| (DVec3::from_array(*b) - DVec3::from_array(*a)).normalize_or_zero())
                .unwrap_or(DVec3::ZERO);
            if a1 == DVec3::ZERO {
                return out;
            }
            for j in 0..n2 {
                for i in 0..n1 {
                    if [i, j] == [0, 0] {
                        continue;
                    }
                    let at = tool.anchor
                        + a1 * (tool.value * f64::from(i))
                        + a2 * (p.spacing2 * f64::from(j));
                    out.push(([i, j], at));
                }
            }
        }
        OpKind::CircularPattern => {
            let Some(pivot) = p.pivot else {
                return out;
            };
            let axis = tool.axis.normalize_or_zero();
            let centre = pivot + axis * (tool.anchor - pivot).dot(axis);
            let step = circular_step(p, f64::from(n1));
            for k in 1..n1 {
                let at = crate::feature_ops::turn(tool.anchor, centre, axis, step * f64::from(k));
                out.push(([k, 0], at));
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::{Request, Target};
    use cad_core::ids::ElementName;
    use cad_protocol::methods::feature::{PickRef, ToolCall};
    use cad_tools::{Element, FaceFacts, Pick as P};
    use glam::DVec3;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    /// A pattern on its contract, as the app starts it.
    fn start(kind: OpKind, value: f64) -> FeatureTool {
        let mut t = FeatureTool::start_op(
            kind,
            ObjectName::from("Part"),
            Target::Op,
            value,
            DVec3::ZERO,
            DVec3::X,
        );
        let contract = crate::tool_bind::contract_of(t.kind).unwrap();
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(contract, &o));
        t
    }

    fn pattern(t: &mut FeatureTool) -> &mut Pattern {
        match t.op.as_mut() {
            Some(crate::feature_ops::Op::Pattern(p)) => p,
            _ => panic!("not a pattern"),
        }
    }

    /// The calls it sent.
    fn calls(t: &mut FeatureTool) -> Vec<ToolCall> {
        t.take_requests()
            .into_iter()
            .filter_map(|q| match q {
                Request::Call { call, .. } => Some(call),
                _ => None,
            })
            .collect()
    }

    /// Input `id`'s picks as references.
    fn refs(c: &ToolCall, id: &str) -> Vec<ElementRef> {
        c.input(id)
            .iter()
            .map(|p| ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            })
            .collect()
    }

    fn objects<'a>(c: &'a ToolCall, id: &str) -> Vec<&'a str> {
        c.input(id).iter().map(|p| p.object.as_str()).collect()
    }

    /// A click routed as the app routes it (`AppState::contract_pick`):
    /// into the box ringed, or the one it takes clicks with; a face
    /// standing for its feature or body, that whole.
    fn click(t: &mut FeatureTool, pick: P) -> crate::tool_model::Toggled {
        let o = crate::tool_bind::options_of(t);
        let on = t.contract.as_mut().unwrap();
        let routed = on
            .tool
            .route(&o, on.active_now(&o).unwrap().id, &pick.element)
            .unwrap();
        let set = on.tool.input(&o, routed.input).unwrap().set;
        let pick = crate::tool_model::taken_whole(pick, set).unwrap();
        let done = on.toggle(&o, routed.input, pick);
        crate::tool_bind::sync(t);
        done
    }

    fn face_of(feature: &str) -> P {
        P::new(Element::Face(FaceFacts::found_flat(true)), "Part", "Face3")
            .on("Extrude")
            .made_by(feature)
    }

    fn edge(name: &str) -> P {
        P::new(Element::Edge(None), "Part", name).on("Extrude")
    }

    /// A face picks its feature, an edge the direction, whichever box is
    /// ringed; its spec is built from them; a face clicked once Direction
    /// 1's box is ringed is the direction (its normal).
    #[test]
    fn a_face_picks_its_feature_and_an_edge_the_direction() {
        let mut t = start(OpKind::LinearPattern, 10.0);
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the features to copy. Select a face of each.")
        );
        click(&mut t, face_of("Boss"));
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select an edge or a line for the direction")
        );
        click(&mut t, edge("Edge1"));
        t.rebuild();
        let built = calls(&mut t);
        let [c] = built.as_slice() else {
            panic!("{built:?}")
        };
        assert_eq!(
            (c.choice("of"), objects(c, "features")),
            (Some("features"), vec!["Boss"])
        );
        assert_eq!(
            (c.param("count"), c.param("spacing")),
            (Some(3.0), Some(10.0))
        );
        let o = crate::tool_bind::options_of(&t);
        t.contract.as_mut().unwrap().activate(&o, "direction");
        click(&mut t, face_of("Boss"));
        assert_eq!(pattern(&mut t).first, Some(r("Part", "Face3")));
        assert_eq!(pattern(&mut t).copies.features, [ObjectName::from("Boss")]);
    }

    /// Direction 2 switched on with nothing picked for it
    /// waits for it, saying so, rather than building one way; a copy's
    /// dot clicked is left out, by its place, and taken back.
    #[test]
    fn direction_2_switched_on_and_empty_waits_and_copies_skip() {
        let mut t = start(OpKind::LinearPattern, 10.0);
        click(&mut t, face_of("Boss"));
        click(&mut t, edge("Edge1"));
        assert!(!t.waiting());
        let on = crate::tool_bind::option(&mut t, &serde_json::json!({ "second": true }));
        assert_eq!(on, Some(Ok(())));
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select an edge or a line for Direction 2")
        );
        click(&mut t, edge("Edge7"));
        assert!(!t.waiting());
        assert_eq!(pattern(&mut t).second, Some(r("Part", "Edge7")));
        let skip = serde_json::json!({ "skip": [2, 1] });
        crate::tool_bind::option(&mut t, &skip);
        assert_eq!(pattern(&mut t).skip, [[2, 1]]);
        let on = t.contract.as_ref().unwrap();
        let p = &on.inputs.of("skip")[0];
        assert_eq!(
            crate::tool_bind::instance_label(&t, p).as_deref(),
            Some("Instance (3, 2)")
        );
        crate::tool_bind::option(&mut t, &skip);
        assert!(pattern(&mut t).skip.is_empty(), "taken back");
        t.rebuild();
        let built = calls(&mut t);
        let [c] = built.as_slice() else {
            panic!("{built:?}")
        };
        assert!(c.switch("second"));
        assert_eq!(refs(c, "direction2"), [r("Part", "Edge7")]);
    }

    /// Tab goes from value to value as the panel lists
    /// them once it has what it needs; past the last it keeps the value.
    #[test]
    fn tab_goes_on_to_the_next_value() {
        let mut t = start(OpKind::LinearPattern, 10.0);
        click(&mut t, face_of("Boss"));
        click(&mut t, edge("Edge1"));
        t.focus_entry();
        assert!(t.type_char('5'));
        assert!(t.tab_key());
        assert_eq!(t.value, 5.0);
        assert_eq!((t.field, t.entry.is_some()), (1, true), "on to Instances");
        assert!(t.type_char('4'));
        assert!(t.tab_key());
        assert_eq!(pattern(&mut t).count, 4);
    }

    #[test]
    fn counts_type_whole_and_a_circular_patterns_count_is_its_value() {
        let mut t = start(OpKind::CircularPattern, 4.0);
        click(&mut t, face_of("Hole"));
        click(&mut t, P::new(Element::Edge(None), "Part", "Edge1"));
        t.rebuild();
        let built = calls(&mut t);
        let [c] = built.as_slice() else {
            panic!("{built:?}")
        };
        assert_eq!(
            (c.param("count"), c.param("angle"), c.switch("equal")),
            (Some(4.0), Some(360.0), true)
        );
        assert!(set_field(pattern(&mut t), 1, 180.0).is_ok());
        let p = pattern(&mut t).clone();
        assert_eq!(typed_main(&p, 5.6), 6.0);
        let mut l = Pattern::new(OpKind::LinearPattern);
        assert!(set_field(&mut l, 1, 4.4).is_ok());
        assert_eq!(l.count, 4);
        assert!(set_field(&mut l, 1, 0.0).is_err());
        // its count's dot round the axis: where the copy it moves is, and
        // back
        let mut c = Pattern::new(OpKind::CircularPattern);
        assert_eq!(count_angle(&c, 4.0), 90.0);
        assert_eq!(count_at(&c, 90.0), 4.0);
        c.equal = false;
        c.angle = 30.0;
        assert_eq!(count_angle(&c, 3.0), 60.0);
        assert_eq!(count_at(&c, 90.0), 4.0);
    }

    /// With features selected before it starts, clicks go into its axis's
    /// box: a face clicked next is the axis.
    #[test]
    fn with_features_picked_before_a_face_clicked_next_is_the_axis() {
        let t = start(OpKind::CircularPattern, 4.0);
        let o = crate::tool_bind::options_of(&t);
        let (on, _) = crate::tool_model::OnContract::filled(
            t.contract.as_ref().unwrap().tool,
            &o,
            &[P::whole(Element::Feature, "Boss")],
        );
        assert_eq!(on.active, Some("axis"));
    }

    fn built(feature: &str) -> cad_protocol::methods::feature::FeatureResult {
        cad_protocol::methods::feature::FeatureResult {
            feature: feature.into(),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs: vec![],
            anchor: Some([10.0, 0.0, 0.0]),
            axis: Some([0.0, 0.0, 1.0]),
            pivot: Some([0.0, 0.0, -3.0]),
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        }
    }

    /// A ray straight down onto the point `p` (the view from above).
    fn down_at(p: DVec3) -> (DVec3, DVec3) {
        (p + DVec3::Z * 100.0, -DVec3::Z)
    }

    /// A circular pattern's two shared gizmos, round the
    /// axis the engine turns it about: its angle's dot on an arc outside
    /// the copies, its count's on the copy the count moves; the count's
    /// dragged to a sixth of a turn is six, the angle's back round to
    /// half a turn 180°; each drag makes its value a value again.
    #[test]
    fn a_circular_patterns_angle_and_count_turn_round_its_axis() {
        use crate::gizmos;
        use cad_tools::Handle;
        let mut t = start(OpKind::CircularPattern, 4.0);
        click(&mut t, face_of("Boss"));
        click(&mut t, edge("Edge1"));
        t.rebuild();
        t.built(&built("CircularPattern"));
        let gs = gizmos::of(&t);
        let angle = gs.iter().find(|g| g.param == "angle").unwrap();
        let count = gs.iter().find(|g| g.param == "count").unwrap();
        assert_eq!((angle.handle, count.handle), (Handle::Angle, Handle::Count));
        assert!(angle.tip().distance(DVec3::new(13.5, 0.0, 0.0)) < 1e-9);
        assert!(count.tip().distance(DVec3::new(0.0, 10.0, 0.0)) < 1e-9);
        assert_eq!(angle.label, "360\u{b0}");
        t.expressions.insert("count".into(), "=n".into());
        let at = |r: f64, deg: f64| {
            let a = deg.to_radians();
            down_at(DVec3::new(r * a.cos(), r * a.sin(), 0.0))
        };
        let (o, d) = at(10.0, 90.0);
        assert!(gizmos::begin(&mut t, "count", o, d));
        let (o, d) = at(10.0, 61.0);
        gizmos::drag_to(&mut t, o, d, 1.0);
        gizmos::end(&mut t);
        assert_eq!(t.value, 6.0);
        assert!(t.expressions.get("count").is_none(), "a value again");
        let (o, d) = at(13.5, 0.0);
        assert!(gizmos::begin(&mut t, "angle", o, d));
        for deg in [-30.0, -90.0, -179.6] {
            let (o, d) = at(13.5, deg);
            gizmos::drag_to(&mut t, o, d, 1.0);
        }
        gizmos::end(&mut t);
        assert_eq!(pattern(&mut t).angle, 180.0);
        let p = pattern(&mut t).clone();
        assert_eq!(count_angle(&p, 5.0), 45.0);
        assert_eq!(count_at(&p, 0.0), MOST_COPIES);
    }

    /// A mirror opened on bodies and a plane the part before it no longer
    /// has: each listed where it was given, missing; the
    /// first build leaves them out, and with its plane gone it waits for
    /// another, building nothing.
    #[test]
    fn a_mirror_shows_what_is_gone_until_a_build_drops_it() {
        use cad_protocol::methods::feature::{LOST_DELETED, LOST_MISSING, PlacedRef};
        let call = ToolCall::of(&cad_tools::MIRROR)
            .with_choice("of", "bodies")
            .with_picks("bodies", [PickRef::whole("Fin"), PickRef::whole("Wing")])
            .with_picks("plane", [PickRef::whole("Plane")])
            .with_switch("merge", false);
        let mut t = FeatureTool::edit_call(
            crate::feature_edit::ToolKind::Op(OpKind::Mirror),
            "Part".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Mirror".into(),
            "Mirror1".into(),
        );
        let lost = |o: &str, problem: &str, label: Option<&str>| PlacedRef {
            element: r(o, ""),
            points: vec![],
            problem: Some(cad_words::Text::verbatim(problem.to_owned())),
            label: label.map(Into::into),
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        };
        t.gone = vec![
            lost("Wing", LOST_DELETED, Some("Right Wing")),
            lost("Plane", LOST_MISSING, None),
        ];
        // on its contract, its inputs as its call has them
        let d = crate::app_state::OpenDocument::new(
            cad_core::ids::DocId(1),
            cad_core::document::DocumentState::default(),
        );
        crate::tool_bind::open_call(&d, &mut t, &call);
        assert!(t.take_requests().is_empty(), "looking changes nothing");
        assert_eq!(t.gone_object(&"Wing".into()).as_deref(), Some(LOST_DELETED));
        assert_eq!(t.gone_label(&"Wing".into()).as_deref(), Some("Right Wing"));
        assert_eq!(t.gone(&r("Plane", "")).as_deref(), Some(LOST_MISSING));
        t.rebuild();
        assert!(t.gone.is_empty(), "a build drops what is gone");
        assert_eq!(pattern(&mut t).copies.body_names, [ObjectName::from("Fin")]);
        assert_eq!(pattern(&mut t).first, None);
        assert!(calls(&mut t).is_empty(), "no plane: it waits for one");
        let o = crate::tool_bind::options_of(&t);
        let on = t.contract.as_mut().unwrap();
        assert_eq!(on.inputs.of("bodies").len(), 1, "out of its box too");
        on.toggle(&o, "plane", P::whole(Element::Plane, "XZ_Plane"));
        crate::tool_bind::sync(&mut t);
        t.rebuild();
        assert!(matches!(
            &calls(&mut t)[..],
            [c] if objects(c, "bodies") == ["Fin"] && refs(c, "plane") == [r("XZ_Plane", "")]
        ));
    }

    /// A mirror on its contract: Bodies chosen, a face of a body stands
    /// for it, a plane clicked goes to the plane's box whichever is
    /// ringed; the body clicked again goes out and it waits.
    #[test]
    fn a_mirror_takes_a_plane_and_bodies_by_their_faces() {
        let mut t = start(OpKind::Mirror, 0.0);
        let set = crate::tool_bind::option(&mut t, &serde_json::json!({ "of": "bodies" }));
        assert_eq!(set, Some(Ok(())));
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the bodies to mirror")
        );
        let face = P::new(Element::Face(FaceFacts::UNKNOWN), "Part", "Face2").on("Extrude");
        click(&mut t, face.clone());
        assert_eq!(
            pattern(&mut t).copies.body_names,
            [ObjectName::from("Extrude")]
        );
        click(&mut t, P::whole(Element::Plane, "YZ_Plane"));
        assert_eq!(pattern(&mut t).first, Some(r("YZ_Plane", "")));
        assert!(!t.waiting());
        let o = crate::tool_bind::options_of(&t);
        t.contract.as_mut().unwrap().activate(&o, "bodies");
        click(&mut t, face);
        assert!(t.waiting());
    }
}
