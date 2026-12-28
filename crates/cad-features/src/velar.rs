//! Velar: a fill Velarium,
//! the app's surface solver (`crates/velarium`), solves: one
//! smooth surface across the edges given, meeting the faces beside them
//! as each is asked (contact, tangent, curvature), through its guides, and
//! trimmed by the edges themselves; free between edges that do not meet.
//! The kernel's `features.Velar` over `velarium.py`, ported: the boundary
//! sampled as the kernel samples it (the same round, the same points, the
//! same normals), Velarium called directly (never through the kernel's
//! library loading), the face made on its surface as the kernel makes it,
//! and a runaway sheet refused as the kernel refuses it.

use crate::bodies::{Bodies, Merge, add_tool, naming_failure, occt_failure};
use crate::resolve::Cx;
use crate::skinned::{self, Met, Skinning};
use crate::surface::{Contact, Fill, Given, Guide, failure, read_guides};
use cad_model::BuildError;
use cad_occt::fills::{self, EdgeFacts, Free, Net, SideAsk};
use cad_occt::{Cancel, OcctError, Shape};
use cad_topo::{NamedShape, name};
use cad_words::features::velar as words;
use glam::DVec3;

/// Each side's points at the least (`velarium.SAMPLES`).
const SAMPLES: u32 = 129;
/// Points over the whole loop, shared among its edges by length
/// (`velarium.DENSITY`).
const DENSITY: f64 = 1024.0;
/// A guide curve's points at the least (`velarium.GUIDE_SAMPLES`).
const GUIDE_SAMPLES: f64 = 33.0;
/// A preview's spans each way at most (`velarium.PREVIEW_SPANS`): the trimmed path starts at 32 and halves spans where
/// it misses, so a preview stops at its first solve.
pub const PREVIEW_SPANS: usize = 32;
/// How many times the size of what it was given a fill may reach before
/// it is refused as a runaway (`features.Velar.RUNAWAY`).
const RUNAWAY: f64 = 3.0;

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The edge a round starts at whatever order the edges come in
/// (`velarium._first`): the one whose middle comes first by x, then y,
/// then z, to a millionth of a millimetre.
fn first_of(facts: &[EdgeFacts]) -> usize {
    let key = |f: &EdgeFacts| {
        let p = f.along[4];
        [
            (p[0] * 1e6).round() as i64,
            (p[1] * 1e6).round() as i64,
            (p[2] * 1e6).round() as i64,
        ]
    };
    (0..facts.len())
        .min_by_key(|&k| key(&facts[k]))
        .unwrap_or(0)
}

/// The way round edges (`velarium.round_of`): each as (its index, whether
/// it runs against its own parameter), in order, the same whatever order
/// they come in. Edges that meet end to end are one chain; from the chain
/// of the first edge the others follow in turn, each entered at whichever
/// of its free ends is nearest where the last one ended, setting out from
/// either end and keeping the round that runs free the least;
/// anticlockwise about its own normal (Newell's, its largest part made
/// positive), starting at the first edge.
pub(crate) fn round_of(facts: &[EdgeFacts]) -> Vec<(usize, bool)> {
    let n = facts.len();
    if n == 0 {
        return vec![];
    }
    let ends: Vec<([f64; 3], [f64; 3])> = facts.iter().map(|f| (f.start, f.end)).collect();
    let longest = facts.iter().map(|f| f.length).fold(1.0f64, f64::max);
    let reach = 1e-3 * longest;
    let mut left: std::collections::BTreeSet<usize> = (0..n).collect();
    type Run = Vec<(usize, bool)>;
    let start = |run: &Run| {
        let (i, against) = run[0];
        if against { ends[i].1 } else { ends[i].0 }
    };
    let end = |run: &Run| {
        let (i, against) = run[run.len() - 1];
        if against { ends[i].0 } else { ends[i].1 }
    };
    // the edge left whose end is within reach of p, the nearest: (its
    // index, whether that end is its start)
    let meeting = |left: &std::collections::BTreeSet<usize>, p: [f64; 3]| {
        let mut best: Option<(f64, usize, bool)> = None;
        for &j in left {
            for (at_start, q) in [(true, ends[j].0), (false, ends[j].1)] {
                let d = dist(q, p);
                if d <= reach && best.is_none_or(|b| d < b.0) {
                    best = Some((d, j, at_start));
                }
            }
        }
        best.map(|(_, j, s)| (j, s))
    };
    let turned = |run: &Run| -> Run { run.iter().rev().map(|&(i, a)| (i, !a)).collect() };
    let mut chains: Vec<Run> = vec![];
    while let Some(&first) = left.iter().next() {
        left.remove(&first);
        let mut run: Run = vec![(first, false)];
        while let Some((j, at_start)) = meeting(&left, end(&run)) {
            left.remove(&j);
            run.push((j, !at_start));
        }
        while let Some((j, at_start)) = meeting(&left, start(&run)) {
            left.remove(&j);
            run.insert(0, (j, at_start));
        }
        chains.push(run);
    }
    let first = first_of(facts);
    let home = chains
        .iter()
        .position(|c| c.iter().any(|(i, _)| *i == first))
        .unwrap_or(0);
    let mut rounds: Vec<(f64, Run)> = vec![];
    for setting_out in [chains[home].clone(), turned(&chains[home])] {
        let mut out = setting_out;
        let mut rest: Vec<Run> = chains
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != home)
            .map(|(_, c)| c.clone())
            .collect();
        let mut free = 0.0;
        while !rest.is_empty() {
            let tail = end(&out);
            let last = rest.len() == 1;
            let mut best: Option<(f64, usize, Run)> = None;
            for (ci, c) in rest.iter().enumerate() {
                for run in [c.clone(), turned(c)] {
                    let mut cost = dist(start(&run), tail);
                    if last {
                        cost += dist(end(&run), start(&out));
                    }
                    if best.as_ref().is_none_or(|b| cost < b.0) {
                        best = Some((cost, ci, run));
                    }
                }
            }
            let (cost, ci, run) = best.expect("a chain is left");
            rest.remove(ci);
            out.extend(run);
            free += cost;
        }
        rounds.push((free, out));
    }
    let mut out = rounds
        .into_iter()
        .reduce(|a, b| if b.0 < a.0 { b } else { a })
        .map(|r| r.1)
        .unwrap_or_default();
    // anticlockwise about the round's own normal: Newell's, through points
    // along each edge the way the round runs it
    let mut points: Vec<[f64; 3]> = vec![];
    for &(i, against) in &out {
        for k in 0..8 {
            points.push(if against {
                facts[i].along[8 - k]
            } else {
                facts[i].along[k]
            });
        }
    }
    let mut normal = [0.0f64; 3];
    for (k, p) in points.iter().enumerate() {
        let q = points[(k + 1) % points.len()];
        normal[0] += (p[1] - q[1]) * (p[2] + q[2]);
        normal[1] += (p[2] - q[2]) * (p[0] + q[0]);
        normal[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    // the first of the largest parts, as Python's max(key=abs) takes it
    let mut big = normal[0];
    for c in &normal[1..] {
        if c.abs() > big.abs() {
            big = *c;
        }
    }
    if big < 0.0 {
        out = turned(&out);
    }
    let at = out.iter().position(|(i, _)| *i == first).unwrap_or(0);
    out.rotate_left(at);
    out
}

/// Degrees the chords of curves side by side may lie apart ([`side_by_side`]).
const SIDE_BY_SIDE: f64 = 25.0;
/// The share of the shorter of two neighbours side by side the other must lie
/// across, along their chords ([`side_by_side`]).
const ALONGSIDE: f64 = 0.5;

/// Three or more open curves that never meet, lying side by side as a loft's
/// sections do, in the order they lie: each one's chord,
/// from its start to its end, along the same line as every other's within
/// [`SIDE_BY_SIDE`] degrees, and each lying across its neighbour along that line
/// by [`ALONGSIDE`] of the shorter. A round through them ([`round_of`]) runs
/// along one and back along the next, each entered at the end nearest the last
/// one's end: a sheet folded on itself. None where they do not lie so, so a loop
/// whose corners do not quite meet stays one sheet across it.
///
/// They go from one end of the row to the other, nearest to nearest by their
/// middles, starting at the end that comes first by x, then y, then z, so the
/// same whatever order they were picked in; each keeps its own direction, the
/// skin turning each to run as the one before.
fn side_by_side(chains: &[skinned::Chain], facts: &[EdgeFacts]) -> Option<Vec<skinned::Chain>> {
    if chains.len() < 3 || chains.iter().any(|c| c.closed || c.rows.is_empty()) {
        return None;
    }
    let ends = |c: &skinned::Chain| {
        let (i, against) = c.rows[0];
        let start = if against {
            facts[i].end
        } else {
            facts[i].start
        };
        let (j, against) = c.rows[c.rows.len() - 1];
        let end = if against {
            facts[j].start
        } else {
            facts[j].end
        };
        (v3(start), v3(end))
    };
    // each one's chord, length and middle (its points weighted by its edges'
    // lengths)
    let mut chords = vec![];
    let mut middles = vec![];
    for c in chains {
        let (a, b) = ends(c);
        let length: f64 = c.rows.iter().map(|(i, _)| facts[*i].length).sum();
        // nearly closed: its chord says nothing of which way it lies
        if (b - a).length() < 0.1 * length {
            return None;
        }
        chords.push((a, b));
        let mut middle = DVec3::ZERO;
        for (i, _) in &c.rows {
            for p in &facts[*i].along {
                middle += v3(*p) * (facts[*i].length / 9.0);
            }
        }
        middles.push(middle / length.max(1e-12));
    }
    let longest = (0..chains.len())
        .max_by(|&a, &b| {
            let l = |k: usize| (chords[k].1 - chords[k].0).length();
            l(a).total_cmp(&l(b))
        })
        .unwrap_or(0);
    let line = (chords[longest].1 - chords[longest].0).normalize();
    let parallel = SIDE_BY_SIDE.to_radians().cos();
    if chords
        .iter()
        .any(|(a, b)| (*b - *a).normalize().dot(line).abs() < parallel)
    {
        return None;
    }
    // from the one farthest from the middle of them all, nearest to nearest
    let mean = middles.iter().copied().sum::<DVec3>() / middles.len() as f64;
    let first = (0..middles.len())
        .max_by(|&a, &b| {
            middles[a]
                .distance(mean)
                .total_cmp(&middles[b].distance(mean))
        })
        .unwrap_or(0);
    let mut order = vec![first];
    let mut left: Vec<usize> = (0..chains.len()).filter(|k| *k != first).collect();
    while !left.is_empty() {
        let at = middles[*order.last().unwrap_or(&first)];
        let (n, _) = left.iter().enumerate().min_by(|a, b| {
            middles[*a.1]
                .distance(at)
                .total_cmp(&middles[*b.1].distance(at))
        })?;
        order.push(left.remove(n));
    }
    // each lies across the next along their chords
    let span = |k: usize| {
        let (a, b) = (chords[k].0.dot(line), chords[k].1.dot(line));
        (a.min(b), a.max(b))
    };
    for w in order.windows(2) {
        let ((a0, a1), (b0, b1)) = (span(w[0]), span(w[1]));
        let across = a1.min(b1) - a0.max(b0);
        if across < ALONGSIDE * (a1 - a0).min(b1 - b0) {
            return None;
        }
    }
    let key = |k: usize| {
        let p = middles[k];
        [
            (p.x * 1e6).round() as i64,
            (p.y * 1e6).round() as i64,
            (p.z * 1e6).round() as i64,
        ]
    };
    if key(order[order.len() - 1]) < key(order[0]) {
        order.reverse();
    }
    Some(order.into_iter().map(|k| chains[k].clone()).collect())
}

/// What the kernel calls Velarium's failure (`builders.velar_failure`):
/// its words, the first letter capitalised, as the catalogue has them.
/// Velarium keeps its own words apart from the catalogue, for Details.
pub(crate) fn velarium_words(e: &velarium::Error) -> cad_words::Text {
    use velarium::Error as E;
    match *e {
        E::Sides => words::VELARIUM_SIDES.into(),
        E::Folds => words::VELARIUM_FOLDS.into(),
        E::FewPoints(side) => words::velarium_few_points(side),
        E::Normals(side, normals, points) => words::velarium_normals(normals, points, side),
        E::Params(side, parameters, points) => words::velarium_params(parameters, points, side),
        E::Beside(side, directions, points) => words::velarium_beside(directions, points, side),
        E::Curvature(side, curvatures, points) => {
            words::velarium_curvature(curvatures, points, side)
        }
        E::Open(first, second, gap) => words::velarium_open(first, gap, second),
        E::Degenerate(side) => words::velarium_degenerate(side),
        // a guide and a section numbered from 1, as the panel numbers its rows'
        // curves (Velarium counts from 0)
        E::GuidePoints(guide) => words::velarium_guide_points(guide + 1),
        E::Degree(degree) => words::velarium_degree(degree),
        E::Singular => words::VELARIUM_SINGULAR.into(),
        E::FewSections => words::VELARIUM_FEW_SECTIONS.into(),
        E::SectionEmpty(section) => words::velarium_section_empty(section),
        E::SectionsMixed => words::VELARIUM_SECTIONS_MIXED.into(),
        E::GuideOff(guide, section, off) => {
            words::velarium_guide_off(guide + 1, format!("{off:.3}"), section + 1)
        }
        E::GuideOrder(guide) => words::velarium_guide_order(guide + 1),
    }
}

fn v3(p: [f64; 3]) -> DVec3 {
    DVec3::new(p[0], p[1], p[2])
}

/// What a Velar's build gives besides its bodies: how near the fill came
/// to each of its guides, in the order its spec gives them (mm; none
/// where no point of a guide lies inside its edges, Velarium leaving it
/// out). A row of a guide of several rows has its guide's.
pub type Gaps = Vec<Option<f64>>;

/// A Velar's guides as the guides they make: rows that run on
/// from one another one guide ([`skinned::guide_runs`]), its edge all of theirs
/// and its run their order along it; a point a guide of its own. Which guide each
/// row is part of, and what each row came to, one a row.
fn guides_run_on(
    feature: u64,
    rows: Vec<Guide>,
    joined: &[Option<bool>],
) -> Result<(Vec<Guide>, Vec<usize>, Vec<Met>), BuildError> {
    let shapes: Vec<Option<&Shape>> = rows
        .iter()
        .map(|g| g.edge.as_ref().map(|e| &e.shape))
        .collect();
    let runs = skinned::guide_runs(&shapes, joined);
    let mets = skinned::guide_mets(rows.len(), &runs);
    let mut of_row = vec![0; rows.len()];
    for (g, run) in runs.iter().enumerate() {
        for &(i, _) in run {
            of_row[i] = g;
        }
    }
    let mut rows: Vec<Option<Guide>> = rows.into_iter().map(Some).collect();
    let mut out = vec![];
    for run in &runs {
        if let [(i, _)] = run.as_slice() {
            if let Some(g) = rows[*i].take() {
                out.push(g);
            }
            continue;
        }
        let edges: Vec<&NamedShape> = run
            .iter()
            .filter_map(|(i, _)| rows[*i].as_ref().and_then(|g| g.edge.as_ref()))
            .collect();
        let shapes: Vec<&Shape> = edges.iter().map(|e| &e.shape).collect();
        let made = cad_occt::compound_of(&shapes, &[])
            .map_err(|e| failure(e, words::THE_HOLE_DOES_NOT_FILL))?;
        let edge = name(feature, "velar.guide", &edges, made).map_err(naming_failure)?;
        let run_of: Vec<(Shape, bool)> = run
            .iter()
            .filter_map(|(i, against)| {
                let g = rows[*i].as_ref()?;
                Some((g.edge.as_ref()?.shape.clone(), *against))
            })
            .collect();
        out.push(Guide {
            edge: Some(edge),
            point: None,
            run: run_of,
        });
    }
    Ok((out, of_row, mets))
}

/// How a Velar's guide rows read, one a row, without building it: which guide each is part of, as its build reads them. The
/// engine says it of the rows while the build fails, so the box keeps the guides
/// the failure's message numbers; none where a guide cannot be read.
pub fn velar_guides_read(feature: u64, f: &Fill, cx: &Cx<'_>) -> Vec<Met> {
    let Ok(rows) = read_guides(feature, f, cx) else {
        return vec![];
    };
    let shapes: Vec<Option<&Shape>> = rows
        .iter()
        .map(|g| g.edge.as_ref().map(|e| &e.shape))
        .collect();
    skinned::guide_mets(rows.len(), &skinned::guide_runs(&shapes, &f.guide_joins))
}

/// What each row of a guide box came to of what each guide did: its guide's.
fn per_row(gaps: &[Option<f64>], of_row: &[usize]) -> Gaps {
    of_row
        .iter()
        .map(|g| gaps.get(*g).copied().flatten())
        .collect()
}

/// What each edge came to, then each guide row, as
/// `Built::met` lists every curve its call gives.
fn with_guides(mut met: Vec<Met>, edges: usize, guides: Vec<Met>) -> Vec<Met> {
    if guides.is_empty() {
        return met;
    }
    met.resize(edges, Met::default());
    met.extend(guides);
    met
}

/// A Velar's result: the bodies after it, its surface, what its picks found, how
/// near it came to each guide, what each edge came to.
pub type VelarBuilt = (Bodies, NamedShape, crate::Resolved, Gaps, Vec<Met>);

/// Builds a Velar as feature `feature` (`builders._build_velar`,
/// `features.Velar.execute`): across two chains of edges, a join, and through three or more open ones side by side, a loft; round one, a fill; several else, one sheet free between
/// them.
pub fn velar(
    feature: u64,
    f: &Fill,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<VelarBuilt, BuildError> {
    let before = cx.bodies;
    if f.edges.is_empty() {
        return Err(BuildError::new(
            words::NO_EDGES,
            words::PICK_THE_EDGES_AROUND_THE_HOLE,
        ));
    }
    let rows = crate::surface::with_rims(cx, &f.edges);
    let mut found = skinned::read_rows(feature, "velar.edge", "edges", cx, &rows)?;
    let (whole, picks) = (&rows.rows, &rows.pick);
    let (guides, of_row, guide_met) =
        guides_run_on(feature, read_guides(feature, f, cx)?, &f.guide_joins)?;
    let verdicts = cx.take_verdicts();
    let shapes: Vec<&Shape> = found.iter().map(|g| &g.edge.shape).collect();
    let facts = fills::edge_facts(&shapes)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::ITS_EDGES_CANNOT_BE_READ))?;
    // each read from `whole`, as `found` and `facts` are: a rim a seam splits
    // is more rows than it was picks (`with_rims`)
    let asks: Vec<(Contact, bool)> = whole.iter().map(|e| (e.contact, e.other_face)).collect();
    skinned::choose_faces(&mut found, &facts, &asks)?;
    let contact: Vec<Contact> = whole.iter().map(|e| e.contact).collect();
    let joined: Vec<Option<bool>> = whole.iter().map(|e| e.joined).collect();
    // two chains that do not meet: a join across them, a strip or a ring,
    // not one sheet over a loop with its ends free
    let chains = skinned::curves_of(&facts, &joined, &[]);
    let both_closed = chains.len() == 2 && chains.iter().all(|c| c.closed);
    let both_open = chains.len() == 2 && chains.iter().all(|c| !c.closed);
    // three or more side by side: a loft through them, in the order they lie, not a round folded along one and back along the next
    let sections = match both_closed || both_open {
        true => Some(chains),
        false => side_by_side(&chains, &facts),
    };
    if let Some(chains) = sections.filter(|_| guides.iter().all(|g| g.point.is_none())) {
        let mut rails = vec![];
        let mut rail_curves = vec![];
        for g in &guides {
            if !g.run.is_empty() {
                rails.push(velarium::Guide {
                    points: skinned::run_points(&g.run)?,
                });
                rail_curves.push(
                    g.run
                        .iter()
                        .flat_map(|(shape, _)| skinned::side_curves(shape))
                        .collect(),
                );
            } else if let Some(edge) = &g.edge {
                rails.push(velarium::Guide {
                    points: skinned::guide_points(&edge.shape)?,
                });
                rail_curves.push(skinned::side_curves(&edge.shape));
            }
        }
        let tried = skinned::build(
            &Skinning {
                feature,
                role: "velar",
                given: &found,
                facts: &facts,
                contact: &contact,
                joined: &joined,
                sections: &chains,
                guides: rails,
                guide_curves: rail_curves,
                opts: f.skin.unwrap_or_default(),
            },
            cancel,
        );
        match tried {
            Ok((tool, met, gaps)) => {
                held_in(&tool, &found, &guides)?;
                let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
                let gaps = if gaps.len() == guides.len() {
                    per_row(&gaps, &of_row)
                } else {
                    vec![None; f.guides.len()]
                };
                let met = skinned::per_pick(met, picks);
                let met = with_guides(met, f.edges.len(), guide_met);
                return Ok((bodies, tool, verdicts, gaps, met));
            }
            // a guide that crosses neither: the sheet takes it, free between
            Err(e) if both_open && !guides.is_empty() && skinned::blames_guides(&e.message) => {}
            Err(e) => return Err(e),
        }
    }
    let (tool, gaps, met) = fill_round(
        feature,
        "velar",
        f.preview,
        f.relax,
        &found,
        &facts,
        &contact,
        &joined,
        &guides,
        guides.len(),
        f.settled,
        cancel,
    )?;
    let bodies = add_tool(feature, &tool, before, Merge::Off, cancel)?;
    let met = with_guides(skinned::per_pick(met, picks), f.edges.len(), guide_met);
    Ok((bodies, tool, verdicts, per_row(&gaps, &of_row), met))
}

/// One sheet of Velarium's over the round of what was given, free between what
/// does not meet: each run of edges with no corner between them one side
/// (a side split by a seam is still a side, so four of them
/// make the square, not a trimmed fill), met as its first edge asks. Used by
/// Velar and a Boundary. The surface, how near it came to each guide, what each
/// edge came to. `relax`: its guides pull it near them, within so many mm
/// where they allow, rather than hold it to them.
/// `settled`: a face it stands square to does not say which way it faces
/// ([`crate::surface::Fill::settled`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_round(
    feature: u64,
    role: &str,
    preview: bool,
    relax: Option<f64>,
    found: &[Given],
    facts: &[EdgeFacts],
    contact: &[Contact],
    joined: &[Option<bool>],
    guides: &[crate::surface::Guide],
    guide_count: usize,
    settled: bool,
    cancel: &Cancel,
) -> Result<(NamedShape, Gaps, Vec<Met>), BuildError> {
    // the loop in the round's order (`round_order`), each with the face
    // beside it (a hint where it is met in contact) and
    // its order where it has one
    let round = round_of(facts);
    // `sides_of`: an edge collapsed to a point bounds nothing; the round
    // made again of the rest
    let live: Vec<usize> = round
        .iter()
        .map(|(i, _)| *i)
        .filter(|&i| facts[i].length > 1e-9)
        .collect();
    let live_facts: Vec<EdgeFacts> = live.iter().map(|&i| facts[i].clone()).collect();
    let mut way: Vec<(usize, bool)> = round_of(&live_facts)
        .into_iter()
        .map(|(k, against)| (live[k], against))
        .collect();
    // its sides: the runs of the round with no corner between their edges
    let tips = skinned::tips_of(found)?;
    let reach = 1e-3 * facts.iter().map(|x| x.length).fold(1.0f64, f64::max);
    let shut = {
        let (a, a_against) = way[way.len() - 1];
        let (b, b_against) = way[0];
        let p = if a_against {
            facts[a].start
        } else {
            facts[a].end
        };
        let q = if b_against {
            facts[b].end
        } else {
            facts[b].start
        };
        dist(p, q) <= reach
    };
    // each joint of the round: true where a side ends there, between way[k]
    // and the next
    let n = way.len();
    let mut corners: Vec<bool> = (0..n)
        .map(|k| {
            if n < 2 {
                return true;
            }
            let (a, a_against) = way[k];
            let (b, b_against) = way[(k + 1) % n];
            let p = if a_against {
                facts[a].start
            } else {
                facts[a].end
            };
            let q = if b_against {
                facts[b].end
            } else {
                facts[b].start
            };
            if dist(p, q) > reach {
                return true;
            }
            let chain = skinned::Chain {
                rows: vec![(a, a_against), (b, b_against)],
                closed: false,
            };
            let corner = skinned::joints_of(&chain, &tips, joined)
                .first()
                .is_none_or(|j| j.2);
            // read as one only where they ask the same of what is beside them
            // (a slot's sides tangent, its round ends only touching, are not)
            corner || (contact[a] != contact[b] && skinned::said_of(joined, a, b).is_none())
        })
        .collect();
    // no corner anywhere (a slot, a round rim in pieces): its edges stay sides,
    // unless one was said to run on: a side wants ends to be a side between
    if !corners.iter().any(|c| *c) && joined.iter().all(|j| j.is_none()) {
        corners.fill(true);
    }
    // start where a side starts; a loop with no corner at all is one side
    let rotate = (0..n).find(|k| (*k > 0 || shut) && corners[(k + n - 1) % n]);
    let rotated = rotate.is_some_and(|k| k > 0);
    if let Some(k) = rotate {
        way.rotate_left(k);
        corners.rotate_left(k);
    }
    let mut group_of = vec![0usize; n];
    let mut groups = 1;
    for k in 1..n {
        if corners[k - 1] {
            groups += 1;
        }
        group_of[k] = groups - 1;
    }
    // what the first edge of each side asks, the side's whole
    let mut head = vec![usize::MAX; groups];
    for (k, &(i, _)) in way.iter().enumerate() {
        if head[group_of[k]] == usize::MAX {
            head[group_of[k]] = i;
        }
    }
    let side_of = |i: usize| way.iter().position(|w| w.0 == i).map(|k| group_of[k]);
    let order_of = |i: usize| {
        let asked = side_of(i).map_or(contact[i], |g| contact[head[g]]);
        if found[i].face.is_some() {
            asked.order()
        } else {
            0
        }
    };
    let total: f64 = way.iter().map(|(i, _)| facts[*i].length).sum();
    let mut faces: Vec<Shape> = vec![];
    let mut asks = vec![];
    for &(i, against) in &way {
        let face = found[i].face.clone().map(|x| {
            faces.push(x);
            (faces.len() - 1) as u32
        });
        let count = (SAMPLES as f64).max((DENSITY * facts[i].length / total).ceil() + 1.0) as u32;
        asks.push(SideAsk {
            face,
            order: order_of(i),
            against,
            count,
        });
    }
    let side_shapes: Vec<&Shape> = way.iter().map(|(i, _)| &found[*i].edge.shape).collect();
    let face_refs: Vec<&Shape> = faces.iter().collect();
    let sampled = fills::velar_sides(&side_shapes, &face_refs, &asks)
        .map_err(|e| failure(e, words::THE_HOLE_DOES_NOT_FILL))?;
    let each: Vec<velarium::Side> = sampled
        .into_iter()
        .zip(&asks)
        .map(|(s, ask)| {
            let faced = ask.face.is_some();
            velarium::Side {
                points: s.points.iter().copied().map(v3).collect(),
                normals: faced.then(|| s.normals.iter().copied().map(v3).collect()),
                beside: faced.then(|| s.beside.iter().copied().map(v3).collect()),
                curvature: (faced && ask.order >= 2).then(|| s.forms.clone()),
                params: Some(s.params),
                knots: (s.degree > 0).then_some(s.knots),
                degree: (s.degree > 0).then_some(s.degree as usize),
                contact: faced && ask.order == 0,
            }
        })
        .collect();
    // each side's edges run together; a side of one edge stays as it is, its
    // own parameters and knots with it
    let mut sides: Vec<velarium::Side> = vec![];
    for g in 0..groups {
        let members: Vec<&velarium::Side> = each
            .iter()
            .enumerate()
            .filter(|(k, _)| group_of[*k] == g)
            .map(|(_, x)| x)
            .collect();
        if let [one] = members.as_slice() {
            sides.push((*one).clone());
            continue;
        }
        let all = |f: &dyn Fn(&velarium::Side) -> bool| members.iter().all(|m| f(m));
        // its parameter the length along it, and where its edges hand on a
        // knot given twice: tangent there at most, their curvature apart, so
        // the fill is no smoother there than C1 and its edge follows them
        // through (a run of lines and rounds round a body's
        // top was missed by half a millimetre)
        let mut params: Vec<f64> = vec![];
        let mut joints: Vec<f64> = vec![];
        let mut along = 0.0;
        let mut merged = velarium::Side {
            points: vec![],
            normals: all(&|m| m.normals.is_some()).then(Vec::new),
            beside: all(&|m| m.beside.is_some()).then(Vec::new),
            curvature: all(&|m| m.curvature.is_some()).then(Vec::new),
            params: None,
            knots: None,
            degree: None,
            contact: members.iter().any(|m| m.contact),
        };
        for (at, m) in members.iter().enumerate() {
            let skip = usize::from(at > 0);
            if at > 0 {
                joints.extend([along, along]);
            }
            for (j, q) in m.points.iter().enumerate().skip(skip) {
                if j > 0 {
                    along += q.distance(m.points[j - 1]);
                }
                params.push(along);
            }
            merged.points.extend_from_slice(&m.points[skip..]);
            if let (Some(o), Some(v)) = (&mut merged.normals, &m.normals) {
                o.extend_from_slice(&v[skip..]);
            }
            if let (Some(o), Some(v)) = (&mut merged.beside, &m.beside) {
                o.extend_from_slice(&v[skip..]);
            }
            if let (Some(o), Some(v)) = (&mut merged.curvature, &m.curvature) {
                o.extend_from_slice(&v[skip..]);
            }
        }
        merged.params = Some(params);
        merged.knots = Some(joints);
        sides.push(merged);
    }
    // its guides as the kernel gives them (`guides_of`): its curves, then
    // its points, each curve at the boundary's spacing and no fewer than
    // GUIDE_SAMPLES points
    let spacing = facts.iter().map(|x| x.length).sum::<f64>() / DENSITY;
    let mut sent: Vec<usize> = vec![];
    let mut asked: Vec<velarium::Guide> = vec![];
    for (k, g) in guides.iter().enumerate() {
        let Some(edge) = &g.edge else { continue };
        // rows run on as one guide, sampled along all of them
        // in their order
        if !g.run.is_empty() {
            let (_, length) = skinned::run_samples(&g.run, 2)?;
            if length <= 1e-9 {
                continue;
            }
            let n = GUIDE_SAMPLES.max((4.0 * DENSITY).min((length / spacing).ceil() + 1.0)) as u32;
            let (points, _) = skinned::run_samples(&g.run, n)?;
            asked.push(velarium::Guide { points });
            sent.push(k);
            continue;
        }
        // a joined curve is a guide of several edges end to end, sampled along all of them
        if edge.shape.count(cad_occt::Kind::Edge) > 1 {
            let (_, length) = skinned::chain_samples(&edge.shape, 2)?;
            if length <= 1e-9 {
                continue;
            }
            let n = GUIDE_SAMPLES.max((4.0 * DENSITY).min((length / spacing).ceil() + 1.0)) as u32;
            let (points, _) = skinned::chain_samples(&edge.shape, n)?;
            asked.push(velarium::Guide { points });
            sent.push(k);
            continue;
        }
        let length = fills::edge_facts(&[&edge.shape])
            .ok()
            .and_then(|v| v.first().map(|x| x.length))
            .unwrap_or(0.0);
        if length <= 1e-9 {
            continue;
        }
        let n = GUIDE_SAMPLES.max((4.0 * DENSITY).min((length / spacing).ceil() + 1.0)) as u32;
        let points = fills::edge_samples(&edge.shape, n)
            .map_err(|e| failure(e, words::THE_HOLE_DOES_NOT_FILL))?;
        asked.push(velarium::Guide {
            points: points.into_iter().map(v3).collect(),
        });
        sent.push(k);
    }
    for (k, g) in guides.iter().enumerate() {
        if let Some(p) = g.point {
            asked.push(velarium::Guide {
                points: vec![v3(p)],
            });
            sent.push(k);
        }
    }
    // a preview solves coarse, unrefitted, the commit in full
    // (`velarium.coarse`); one that meets an edge in
    // curvature ripples below the spans it takes, so it previews in full
    let coarse = preview && way.iter().all(|(i, _)| order_of(*i) < 2);
    let mut options = velarium::Options {
        open: true,
        relax_within: relax,
        ..velarium::Options::default()
    };
    if coarse {
        options.max_spans = PREVIEW_SPANS;
        options.across_spans = PREVIEW_SPANS;
        options.light = false;
    }
    if let Some(path) = std::env::var_os("CAD_VELAR_REQUEST") {
        // the request as the kernel's `velarium.fill` writes it, to hold
        // the two side by side
        let side = |s: &velarium::Side| {
            let mut v = serde_json::json!({
                "points": s.points.iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>(),
                "params": s.params,
            });
            if let Some(n) = &s.normals {
                v["normals"] =
                    serde_json::json!(n.iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>());
            }
            if let Some(n) = &s.beside {
                v["beside"] =
                    serde_json::json!(n.iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>());
            }
            if let Some(c) = &s.curvature {
                v["curvature"] = serde_json::json!(c);
            }
            if let Some(k) = &s.knots {
                v["knots"] = serde_json::json!(k);
                v["degree"] = serde_json::json!(s.degree);
            }
            if s.contact {
                v["contact"] = serde_json::json!(true);
            }
            v
        };
        let request = serde_json::json!({
            "sides": sides.iter().map(side).collect::<Vec<_>>(),
            "guides": asked.iter().map(|g| serde_json::json!({"points": g.points.iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        });
        let _ = std::fs::write(crate::request_file(path, "velar"), request.to_string());
    }
    let made = crate::apart(cancel, "Velarium's fill", move || {
        crate::solved::fill(&sides, &asked, &options)
    });
    let filled = match made.as_deref() {
        Some(Ok(x)) => x,
        Some(Err(e)) => {
            return Err(
                BuildError::new(words::DOES_NOT_BUILD, velarium_words(e)).detail(e.to_string())
            );
        }
        None if cancel.is_cancelled() => return Err(BuildError::cancelled()),
        None => {
            return Err(BuildError::new(
                words::DOES_NOT_BUILD,
                words::THE_HOLE_DOES_NOT_FILL,
            ));
        }
    };
    let s = &filled.surface;
    let poles: Vec<f64> = s.poles.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
    let net = Net {
        degree: s.degree as u32,
        nu: s.nu as u32,
        nv: s.nv as u32,
        poles: &poles,
        knots_u: &s.knots_u,
        knots_v: &s.knots_v,
    };
    // a side ran free after: the last edge of it, in the way's order
    let last_of_side =
        |g: usize| -> usize { (0..n).rev().find(|k| group_of[*k] == g).unwrap_or(0) };
    let free: Vec<Free> = filled
        .report
        .free
        .iter()
        .map(|g| Free {
            after: last_of_side(g.after),
            from: g.from,
            to: g.to,
        })
        .collect();
    // `face_on`: on copies of the edges in the round's order (where it
    // runs free, the edges that bound something, as the sides were sent)
    let bounding: Vec<usize> = if free.is_empty() && !rotated {
        round.iter().map(|(i, _)| *i).collect()
    } else {
        way.iter().map(|(i, _)| *i).collect()
    };
    let mut beside: Vec<Shape> = vec![];
    let mut face_of = vec![];
    for &i in &bounding {
        face_of.push(found[i].face.clone().map(|x| {
            beside.push(x);
            (beside.len() - 1) as u32
        }));
    }
    let inputs: Vec<&NamedShape> = bounding.iter().map(|&i| &found[i].edge).collect();
    let edge_shapes: Vec<&Shape> = inputs.iter().map(|e| &e.shape).collect();
    let beside_refs: Vec<&Shape> = beside.iter().collect();
    let made = fills::velar_face(&net, &edge_shapes, &free, &beside_refs, &face_of, settled)
        .map_err(|e| match e {
            OcctError::Cancelled => BuildError::cancelled(),
            e => failure(e, words::THE_FILL_MAKES_NO_FACE_WITHIN),
        })?;
    let tool = name(feature, role, &inputs, made).map_err(naming_failure)?;
    held_in(&tool, found, guides)?;
    // how near it came to each guide, in the spec's order
    let mut gaps: Gaps = vec![None; guide_count];
    for (r, k) in filled.report.guides.iter().zip(&sent) {
        if *k < gaps.len() {
            gaps[*k] = r.gap;
        }
    }
    // what each edge came to: its side's, its row joined where it runs on
    // from the row before it in that side
    let mut met = vec![Met::default(); found.len()];
    for (i, m) in met.iter_mut().enumerate() {
        m.asked = contact[i];
        m.no_face = contact[i] != Contact::Contact && found[i].face.is_none();
        m.section = side_of(i).map(|g| g as u32);
        if let Some(g) = side_of(i)
            && let Some(r) = filled.report.sides.get(g)
        {
            m.gap = r.gap;
            m.angle = r.angle;
            m.curvature = r.curvature;
            m.asked = contact[head[g]];
        }
    }
    for k in 1..n {
        if group_of[k] == group_of[k - 1] {
            let (a, b) = (way[k - 1].0, way[k].0);
            if a + 1 == b {
                met[b].joined = true;
            } else if b + 1 == a {
                met[a].joined = true;
            }
        }
    }
    // where it runs free, the edge it runs free from says how far: a side
    // missing, or a chain left open, was filled across with nothing said
    for f in &free {
        let (a, a_against) = way[f.after % n];
        let (b, b_against) = way[(f.after + 1) % n];
        let p = if a_against {
            facts[a].start
        } else {
            facts[a].end
        };
        let q = if b_against {
            facts[b].end
        } else {
            facts[b].start
        };
        met[a].free = Some(dist(p, q));
    }
    Ok((tool, gaps, met))
}

/// `features.Velar._held_in`: a fill reaching more than RUNAWAY times the
/// size of what it was given (its edges' and guides' box) ran away (two
/// circles apart and guides between them made a sheet metres across, too
/// many triangles to draw: the app ended), refused, saying
/// so; measured on its tight box.
fn held_in(
    face: &NamedShape,
    found: &[Given],
    guides: &[crate::surface::Guide],
) -> Result<(), BuildError> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut grow = |p: [f64; 3]| {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    };
    for s in found.iter().map(|g| &g.edge.shape).chain(
        guides
            .iter()
            .filter_map(|g| g.edge.as_ref().map(|e| &e.shape)),
    ) {
        if let Ok(Some((a, b))) = fills::shape_box(s, false) {
            grow(a);
            grow(b);
        }
    }
    for p in guides.iter().filter_map(|g| g.point) {
        grow(p);
    }
    let size = if lo[0].is_finite() { dist(lo, hi) } else { 0.0 };
    let reach = match fills::shape_box(&face.shape, true) {
        Ok(Some((a, b))) => dist(a, b),
        _ => 0.0,
    };
    if size > 0.0 && reach > RUNAWAY * size {
        return Err(BuildError::new(
            words::RUNS_AWAY,
            words::THE_FILL_RUNS_FAR_PAST_ITS,
        ));
    }
    Ok(())
}

/// Whether an edge of a fill is asked to meet its face in curvature
/// (a preview of such a fill is solved in full).
pub fn meets_in_curvature(f: &Fill) -> bool {
    f.edges.iter().any(|e| e.contact == Contact::Curvature)
}
