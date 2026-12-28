//! The rules across an input's picks ([`Rule`]), checked on what is known
//! of them. A rule needing facts a pick has not got (an edge's ends the
//! app does not know) stays open: the side that knows (the engine)
//! decides, with the same words.
//!
//! Each runs in time linear in the picks: a fillet of thousands of edges
//! is checked on every change of its box (every click answers at once).

use crate::contract::Rule;
use crate::inputs::Pick;
use crate::picks::{Element, Picks};
use crate::verdict::InputVerdict;
use std::collections::{HashMap, HashSet};

/// Ends this close meet, mm. The app's ends come from meshes of `f32`
/// (about a ten-thousandth of a millimetre off on a part a metre
/// across); the engine's are exact.
pub const MEET: f64 = 1e-3;

/// How `rule` is broken by `picks` of an input taking `set`, if it is.
pub(crate) fn broken(rule: Rule, set: Picks, picks: &[Pick]) -> Option<InputVerdict> {
    match rule {
        Rule::Distinct => distinct(set, picks),
        Rule::SameBody => one_owner(picks, of_model),
        Rule::SameSketch => one_owner(picks, of_sketch),
        Rule::EndToEnd => chain(picks, false),
        Rule::Closed => chain(picks, true),
        Rule::Coplanar => coplanar(picks),
    }
}

fn distinct(set: Picks, picks: &[Pick]) -> Option<InputVerdict> {
    let mut seen = HashSet::with_capacity(picks.len());
    let twice = picks.iter().any(|p| !seen.insert(p.stands_for(set)));
    twice.then_some(InputVerdict::TooMany)
}

fn of_model(e: &Element) -> bool {
    matches!(
        e,
        Element::Face(_) | Element::Edge(_) | Element::Vertex | Element::Body
    )
}

fn of_sketch(e: &Element) -> bool {
    matches!(
        e,
        Element::Sketch | Element::Region | Element::Curve { .. } | Element::SketchPoint { .. }
    )
}

/// Every pick of the kinds `of` whose owner is known has the same one.
fn one_owner(picks: &[Pick], of: fn(&Element) -> bool) -> Option<InputVerdict> {
    let mut owners = picks
        .iter()
        .filter(|p| of(&p.element))
        .filter_map(|p| p.owner.as_ref());
    let first = owners.next()?;
    owners.any(|o| o != first).then_some(InputVerdict::TooMany)
}

/// The ends as nodes, ends within `MEET` one node: a grid of `MEET`
/// cells, each end looked for in its cell and the cells round it.
struct Nodes {
    cells: HashMap<[i64; 3], Vec<usize>>,
    at: Vec<[f64; 3]>,
}

impl Nodes {
    fn node(&mut self, p: [f64; 3]) -> usize {
        let cell = p.map(|c| (c / MEET).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let near = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                    if let Some(found) = self
                        .cells
                        .get(&near)
                        .and_then(|ns| ns.iter().find(|&&n| distance(self.at[n], p) <= MEET))
                    {
                        return *found;
                    }
                }
            }
        }
        let n = self.at.len();
        self.at.push(p);
        self.cells.entry(cell).or_default().push(n);
        n
    }
}

/// End to end, in any order: one chain, open or (`closed`) a loop. A
/// gap needs more; a branch, or a loop beside other pieces, is too many.
fn chain(picks: &[Pick], closed: bool) -> Option<InputVerdict> {
    if picks.is_empty() {
        return None;
    }
    // every pick's ends known, or the rule stays open
    let ends: Vec<[[f64; 3]; 2]> = picks.iter().map(|p| p.ends).collect::<Option<_>>()?;
    let mut nodes = Nodes {
        cells: HashMap::new(),
        at: Vec::new(),
    };
    let links: Vec<[usize; 2]> = ends
        .iter()
        .map(|[a, b]| [nodes.node(*a), nodes.node(*b)])
        .collect();
    let mut degree = vec![0u32; nodes.at.len()];
    let mut root: Vec<usize> = (0..nodes.at.len()).collect();
    fn find(root: &mut [usize], mut n: usize) -> usize {
        while root[n] != n {
            root[n] = root[root[n]];
            n = root[n];
        }
        n
    }
    for &[a, b] in &links {
        degree[a] += 1;
        degree[b] += 1;
        let (ra, rb) = (find(&mut root, a), find(&mut root, b));
        root[ra] = rb;
    }
    if degree.iter().any(|&d| d > 2) {
        return Some(InputVerdict::TooMany);
    }
    // each piece a path (two loose ends) or a loop (none)
    let mut loose: HashMap<usize, u32> = HashMap::new();
    for (n, d) in degree.iter().enumerate() {
        let r = find(&mut root, n);
        *loose.entry(r).or_default() += u32::from(*d == 1);
    }
    let loops = loose.values().filter(|&&l| l == 0).count();
    match loose.len() {
        1 if closed && loops == 0 => Some(InputVerdict::NeedsMore(1)),
        1 => None,
        _ if loops > 0 => Some(InputVerdict::TooMany),
        _ => Some(InputVerdict::NeedsMore(1)),
    }
}

/// In the plane of the first pick that knows its plane: every other
/// plane the same, every end on it. Open while no pick knows its plane.
fn coplanar(picks: &[Pick]) -> Option<InputVerdict> {
    let [o, n] = picks.iter().find_map(|p| p.plane)?;
    let n = unit(n)?;
    let on = |p: [f64; 3]| dot(sub(p, o), n).abs() <= MEET;
    let fits = picks.iter().all(|p| {
        let plane = p
            .plane
            .is_none_or(|[q, m]| unit(m).is_some_and(|m| length(cross(m, n)) <= 1e-6) && on(q));
        plane && p.ends.is_none_or(|[a, b]| on(a) && on(b))
    });
    (!fits).then_some(InputVerdict::TooMany)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    length(sub(a, b))
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = length(a);
    (l > 1e-12).then(|| a.map(|c| c / l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{Count, Input};
    use crate::messages;
    use crate::picks::{EdgeKind, FaceFacts, FaceKind};

    fn edge(name: &str, a: [f64; 3], b: [f64; 3]) -> Pick {
        Pick::new(Element::Edge(Some(EdgeKind::Straight)), "Part", name)
            .on("Body")
            .ends(a, b)
    }

    /// An input of two or three edges that run end to end, distinct: the
    /// count speaks before any rule; then each rule in its order, with
    /// its sentence; order and direction of the edges never matter; what
    /// is not known leaves the rule open.
    #[test]
    fn counts_and_rules_say_what_is_wrong_in_order() {
        const PATH: Input = Input::new(
            "path",
            cad_words::Msg::typed("Path"),
            Picks::EDGES,
            Count::Range(2..=3),
        )
        .rules(&[Rule::Distinct, Rule::SameBody, Rule::EndToEnd])
        .prompt(cad_words::Msg::typed(
            "Click the edges of the path, end to end",
        ));
        let (o, x, xy, y) = (
            [0.0; 3],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
        );
        let a = edge("Edge1", o, x);
        let b = edge("Edge2", x, xy);
        let c = edge("Edge3", xy, y);
        // one short: the count says, though one edge is a fine chain
        let s = PATH.status(std::slice::from_ref(&a));
        assert_eq!(s.verdict, InputVerdict::NeedsMore(1));
        assert_eq!(
            (s.rule, s.message.as_ref().map(|m| m.english()).as_deref()),
            (None, Some("Select one more"))
        );
        // three in any order and either way round: fine
        let b_back = edge("Edge2", xy, x);
        assert!(PATH.status(&[c.clone(), a.clone(), b_back]).is_ok());
        // four: the count, before the branch the fourth makes
        let d = edge("Edge4", x, [10.0, -10.0, 0.0]);
        let s = PATH.status(&[a.clone(), b.clone(), c.clone(), d.clone()]);
        assert_eq!((s.verdict, s.rule), (InputVerdict::TooMany, None));
        assert_eq!(
            s.message.as_ref().map(|m| m.english()).as_deref(),
            Some("Only three items fit here. Remove one.")
        );
        // the same edge twice: Distinct, the first rule
        let s = PATH.status(&[a.clone(), a.clone()]);
        assert_eq!(
            (s.verdict, s.rule),
            (InputVerdict::TooMany, Some(Rule::Distinct))
        );
        // an edge of another body, though it meets: SameBody
        let other = edge("Edge9", xy, y).on("Other");
        let s = PATH.status(&[a.clone(), b.clone(), other]);
        assert_eq!(
            (s.verdict, s.rule),
            (InputVerdict::TooMany, Some(Rule::SameBody))
        );
        assert_eq!(
            s.message.as_ref().map(|m| m.english()).as_deref(),
            Some(messages::SAME_BODY.text())
        );
        // a gap: needs more, the edges between
        let s = PATH.status(&[a.clone(), c.clone()]);
        assert_eq!(
            (s.verdict, s.rule),
            (InputVerdict::NeedsMore(1), Some(Rule::EndToEnd))
        );
        assert_eq!(
            s.message.as_ref().map(|m| m.english()).as_deref(),
            Some(messages::GAP.text())
        );
        assert!(s.wants_more());
        // a branch: too many
        let s = PATH.status(&[a.clone(), b.clone(), d]);
        assert_eq!(
            (s.verdict, s.rule),
            (InputVerdict::TooMany, Some(Rule::EndToEnd))
        );
        assert_eq!(
            s.message.as_ref().map(|m| m.english()).as_deref(),
            Some(messages::BRANCH.text())
        );
        // ends within MEET meet; ends not known leave it open
        let near = edge("Edge5", [10.0 + MEET / 2.0, 0.0, 0.0], xy);
        assert!(PATH.status(&[a.clone(), near]).is_ok());
        let unknown = Pick::new(Element::Edge(None), "Part", "Edge6").on("Body");
        assert!(PATH.status(&[a.clone(), unknown]).is_ok());
        // closed: a square closes, three of its sides do not; a loop
        // beside another piece is too many
        let d = edge("Edge4", y, o);
        assert_eq!(
            chain(&[a.clone(), b.clone(), c.clone(), d.clone()], true),
            None
        );
        assert_eq!(
            chain(&[a.clone(), b.clone(), c.clone()], true),
            Some(InputVerdict::NeedsMore(1))
        );
        let far = edge("Edge7", [50.0, 0.0, 0.0], [60.0, 0.0, 0.0]);
        assert_eq!(
            chain(&[a, b, c, d, far], false),
            Some(InputVerdict::TooMany)
        );
        // a circle is a loop of one: its ends meet
        let circle = edge("Edge8", x, x);
        assert_eq!(chain(&[circle], true), None);
    }

    #[test]
    fn a_face_standing_for_its_body_is_that_body_twice() {
        let face = |n: &str, body: &str| {
            Pick::new(Element::Face(FaceFacts::kind(FaceKind::Flat)), "Part", n).on(body)
        };
        let row = Pick::whole(Element::Body, "BodyA");
        assert_eq!(
            distinct(Picks::BODIES, &[face("Face1", "BodyA"), row.clone()]),
            Some(InputVerdict::TooMany)
        );
        assert_eq!(
            distinct(
                Picks::BODIES,
                &[face("Face1", "BodyA"), face("Face2", "BodyB")]
            ),
            None
        );
        // as faces they are two
        assert_eq!(
            distinct(
                Picks::FACES,
                &[face("Face1", "BodyA"), face("Face2", "BodyA")]
            ),
            None
        );
        // regions of two sketches; a face beside them is no sketch's
        let region = |s: &str| Pick::new(Element::Region, s, "Region1").on(s);
        assert_eq!(
            one_owner(&[region("Sketch"), region("Sketch001")], of_sketch),
            Some(InputVerdict::TooMany)
        );
        assert_eq!(
            one_owner(&[region("Sketch"), face("Face1", "BodyA")], of_sketch),
            None
        );
    }

    #[test]
    fn coplanar_holds_planes_and_ends_to_the_first_plane() {
        let up = [0.0, 0.0, 1.0];
        let face = |z: f64| {
            Pick::new(
                Element::Face(FaceFacts::kind(FaceKind::Flat)),
                "Part",
                "Face1",
            )
            .in_plane([0.0, 0.0, z], up)
        };
        assert_eq!(coplanar(&[face(0.0), face(0.0)]), None);
        assert_eq!(
            coplanar(&[face(0.0), face(5.0)]),
            Some(InputVerdict::TooMany)
        );
        let flipped = face(0.0).in_plane([3.0, 4.0, 0.0], [0.0, 0.0, -2.0]);
        assert_eq!(coplanar(&[face(0.0), flipped]), None);
        let off = edge("Edge1", [0.0; 3], [0.0, 0.0, 1.0]);
        assert_eq!(coplanar(&[face(0.0), off]), Some(InputVerdict::TooMany));
        // no plane known: open
        assert_eq!(coplanar(&[edge("Edge1", [0.0; 3], [0.0, 0.0, 1.0])]), None);
    }
}
