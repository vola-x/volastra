//! What a feature a script made came to where it built and is not what was
//! asked: a sweep whose path is off its profile, surfaces and bodies that
//! stayed apart, a row a surface does not meet as it was told to. The app's user sees these in the view and the panel; a
//! script is told.

use super::change::Ctx;
use super::*;
use cad_kernel::KernelClient;
use cad_protocol::methods::feature::{FeatureResult, GetParams, PlacedRef, ToolCall};
use cad_protocol::methods::shape::TessellateParams;
use serde_json::Map;

/// Puts in `o` what feature `made` of `call` came to, `tree` the part after.
pub(super) async fn say(
    k: &KernelClient,
    ctx: &Ctx,
    tree: &DocumentState,
    made: &FeatureResult,
    call: &ToolCall,
    o: &mut Map<String, Value>,
) {
    let rows = rows_of(ctx, &made.refs);
    if !rows.is_empty() {
        o.insert("came_to".into(), Value::Array(rows));
    }
    let mut notes: Vec<String> = vec![];
    if call.tool == cad_tools::SWEEP.id
        && let Some(off) = off_path(k, ctx, made, call).await
    {
        notes.push(format!(
            "The path is {} mm from the profile where they are nearest, and the sweep runs that far off the path: start the path on the profile",
            (off * 100.0).round() / 100.0
        ));
    }
    if let Some(note) = apart(&ctx.tree, tree, made, call) {
        notes.push(note);
    }
    if let Some(note) = no_piece(made, call) {
        notes.push(note);
    }
    if !notes.is_empty() {
        o.insert("note".into(), json!(notes.join(". ")));
    }
}

/// What a surface came to at each row that says, and what is wrong at one.
pub(super) fn rows_of(ctx: &Ctx, refs: &[PlacedRef]) -> Vec<Value> {
    refs.iter()
        .filter(|r| r.met.is_some() || r.problem.is_some())
        .map(|r| {
            let owner = ctx.called(&r.element.object);
            let mut row = Map::new();
            row.insert(
                "pick".into(),
                json!(match r.element.element.as_str() {
                    "" => owner,
                    e if ctx.names_whole(&r.element.object) => e.to_owned(),
                    e => format!("{owner}:{}", super::change::element_said(e)),
                }),
            );
            if let Some(m) = &r.met {
                row.insert("met".into(), json!(m));
            }
            if let Some(p) = &r.problem {
                row.insert("problem".into(), json!(p));
            }
            Value::Object(row)
        })
        .collect()
}

/// The points given for pieces a Cut was to delete that are on none.
fn no_piece(made: &FeatureResult, call: &ToolCall) -> Option<String> {
    if call.tool != cad_tools::CUT.id {
        return None;
    }
    let held = |at: &[f64; 3]| {
        // one with no object is a point no piece holds
        made.pieces.iter().filter(|p| p.object.is_some()).any(|p| {
            p.points
                .iter()
                .any(|q| (0..3).all(|i| (q[i] - at[i]).abs() < 1e-6))
        })
    };
    let off: Vec<String> = call
        .input("pieces")
        .iter()
        .filter_map(|p| p.at)
        .filter(|at| !held(at))
        .map(|[x, y, z]| format!("[{x}, {y}, {z}]"))
        .collect();
    (!off.is_empty()).then(|| {
        format!(
            "No piece is at {}: nothing is deleted there",
            off.join(" or ")
        )
    })
}

/// Bodies a Knit or a Combine left apart, where it was to make one, `tree`
/// the part after it and `was` before. Named as the answer names them: in
/// Freeform the Knit's own body (the piece with its id) is folded into the
/// Base under its first surface's name (`change::free_answer`), and the note
/// called it after the Knit, a body there was none of.
fn apart(
    was: &DocumentState,
    tree: &DocumentState,
    made: &FeatureResult,
    call: &ToolCall,
) -> Option<String> {
    let knit = call.tool == cad_tools::KNIT.id;
    let added = call.tool == cad_tools::COMBINE.id && {
        use cad_protocol::methods::feature::OptValue;
        !matches!(call.options.get("combine"), Some(OptValue::Choice(c)) if c != "add")
    };
    if !knit && !added {
        return None;
    }
    let free = tree
        .part
        .as_ref()
        .is_some_and(|p| p.mode == cad_core::document::PartMode::Free);
    let first = call.input("surfaces").first().and_then(|p| {
        was.part
            .iter()
            .flat_map(|q| &q.bodies)
            .find(|b| b.name == p.object || b.id == p.object)
    });
    let own: Vec<&str> = tree
        .part
        .iter()
        .flat_map(|p| &p.bodies)
        .filter(|b| {
            b.name == made.feature
                || b.name
                    .as_str()
                    .strip_prefix(made.feature.as_str())
                    .is_some_and(|rest| rest.starts_with(':'))
        })
        .map(|b| match first {
            Some(f) if knit && free && b.id == made.feature => f.label.as_str(),
            _ => b.label.as_str(),
        })
        .collect();
    (own.len() > 1).then(|| {
        format!(
            "{} are apart: {}",
            own.join(" and "),
            if knit {
                "their edges do not meet"
            } else {
                "they do not touch"
            }
        )
    })
}

/// How far a sweep's path is from its profile, where it misses it: the box
/// round the profile's sketch, which a path that goes through it meets.
async fn off_path(
    k: &KernelClient,
    ctx: &Ctx,
    made: &FeatureResult,
    call: &ToolCall,
) -> Option<f64> {
    let profile = call.inputs.get("profile")?.first()?;
    // a face's profile is where its body is: a path is drawn from it
    if !matches!(profile.element.as_str(), "") {
        return None;
    }
    let lines = async |object: &cad_core::ids::ObjectName| -> Option<Vec<Vec<[f64; 3]>>> {
        let shape = k
            .shape_tessellate(TessellateParams {
                fineness: ctx.mesh.fineness,
                fast: None,
                doc: ctx.doc,
                object: object.clone(),
                linear_deflection: ctx.mesh.linear,
                angular_deflection: TESSELLATION_DEG,
                part: Default::default(),
                have: None,
            })
            .await
            .ok()?;
        Some(
            shape
                .result
                .edges
                .iter()
                .map(|e| {
                    shape.edge_positions[e.start as usize..(e.start + e.count) as usize]
                        .iter()
                        .map(|p| p.map(f64::from))
                        .collect()
                })
                .collect(),
        )
    };
    let around = lines(&profile.object).await?;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in around.iter().flatten() {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let got = k
        .feature_get(GetParams {
            doc: ctx.doc,
            feature: made.feature.clone(),
        })
        .await
        .ok()?;
    let mut path: Vec<Vec<[f64; 3]>> = got
        .refs
        .iter()
        .filter(|r| r.points.len() > 1)
        .map(|r| r.points.clone())
        .collect();
    if path.is_empty() {
        path = lines(&call.inputs.get("path")?.first()?.object).await?;
    }
    let off = path
        .iter()
        .flat_map(|l| l.windows(2))
        .map(|s| to_box(s[0], s[1], lo, hi))
        .fold(f64::INFINITY, f64::min);
    // the lines are drawn through their curves' points
    (off.is_finite() && off > 0.1).then_some(off)
}

/// How far a segment is from a box: the distance along it is convex.
fn to_box(a: [f64; 3], b: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> f64 {
    let at = |t: f64| {
        (0..3)
            .map(|i| {
                let x = a[i] + (b[i] - a[i]) * t;
                let d = (lo[i] - x).max(0.0).max(x - hi[i]);
                d * d
            })
            .sum::<f64>()
            .sqrt()
    };
    let (mut l, mut h) = (0.0, 1.0);
    for _ in 0..48 {
        let (m, n) = (l + (h - l) / 3.0, h - (h - l) / 3.0);
        if at(m) < at(n) {
            h = n;
        } else {
            l = m;
        }
    }
    at(0.5 * (l + h))
}
