//! The mock kernel's part variables, as FreeCAD's adapter keeps them:
//! named values and expressions in the part, dimensions bound to them
//! that follow, renames that follow every use and are remembered
//! (`Variable::former`, for a drawing closed meanwhile), deletes refused
//! while something uses one. Evaluated with `cad_core::expr`, the
//! language the app types.

use cad_core::document::{Part, Variable};
use cad_core::expr::{self, ExprError};
use cad_core::ids::ObjectName;
use cad_protocol::sketch::{ConstraintId, ConstraintKind, SketchState};
use cad_words::kernel::mock_variables as words;
use std::collections::BTreeMap;

/// A refusal, in the words the app shows.
pub type Refusal = cad_words::Text;

pub(crate) fn source<'a>(vars: &'a [Variable]) -> impl Fn(&str) -> Option<String> + 'a {
    move |n: &str| {
        vars.iter()
            .find(|v| v.name == n)
            .map(|v| v.expression.clone())
    }
}

/// What `text` comes to among `vars`, refusing names that are not there and
/// a variable `me` that would use itself.
pub(crate) fn check(vars: &[Variable], me: Option<&str>, text: &str) -> Result<f64, Refusal> {
    let e = expr::parse(text).map_err(|e| e.text())?;
    if let Some(me) = me {
        let mut with = vars.to_vec();
        match with.iter_mut().find(|v| v.name == me) {
            Some(v) => v.expression = text.to_owned(),
            None => with.push(Variable {
                name: me.to_owned(),
                expression: text.to_owned(),
                ..Default::default()
            }),
        }
        return expr::eval_variable(me, &source(&with)).map_err(|e| match e {
            ExprError::Cycle(_) => words::me_cannot_use_itself_even_through(me),
            e => e.text(),
        });
    }
    let src = source(vars);
    e.eval(&|n| expr::eval_variable(n, &src).ok())
        .map_err(|e| e.text())
}

/// `variable.set`: makes or changes one. The undo step's name.
pub fn set(
    part: &mut Part,
    sketches: &mut BTreeMap<ObjectName, SketchState>,
    labels: &BTreeMap<ObjectName, String>,
    name: &str,
    expression: Option<&str>,
    comment: Option<&str>,
) -> Result<&'static str, Refusal> {
    let exists = part.variables.iter().any(|v| v.name == name);
    if !exists && let Some(why) = expr::name_problem(name) {
        return Err(why);
    }
    let text = match (expression, exists) {
        (Some(t), _) => t.trim().to_owned(),
        (None, true) => part
            .variables
            .iter()
            .find(|v| v.name == name)
            .map(|v| v.expression.clone())
            .unwrap_or_default(),
        (None, false) => return Err(words::name_needs_a_value(name)),
    };
    check(&part.variables, Some(name), &text)?;
    match part.variables.iter_mut().find(|v| v.name == name) {
        Some(v) => {
            v.expression = text;
            if let Some(c) = comment {
                v.comment = c.to_owned();
            }
        }
        None => {
            // a name another had before is this one's now
            for v in &mut part.variables {
                v.former.retain(|f| f != name);
            }
            part.variables.push(Variable {
                name: name.to_owned(),
                expression: text,
                comment: comment.unwrap_or_default().to_owned(),
                ..Default::default()
            })
        }
    }
    refresh(part, sketches, labels);
    Ok(if exists {
        "Edit Variable"
    } else {
        "Add Variable"
    })
}

/// `variable.rename`: the variable and every use of it.
pub fn rename(
    part: &mut Part,
    sketches: &mut BTreeMap<ObjectName, SketchState>,
    labels: &BTreeMap<ObjectName, String>,
    from: &str,
    to: &str,
) -> Result<(), Refusal> {
    if !part.variables.iter().any(|v| v.name == from) {
        return Err(words::no_variable_is_called_from(from));
    }
    if from == to {
        return Ok(());
    }
    if let Some(why) = expr::name_problem(to) {
        return Err(why);
    }
    if part.variables.iter().any(|v| v.name == to) {
        return Err(words::to_is_taken_by_another_variable(to));
    }
    for v in &mut part.variables {
        if v.name == from {
            v.name = to.to_owned();
            if !v.former.iter().any(|f| f == from) {
                v.former.push(from.to_owned());
            }
        }
        // `to` is a name now, no longer a former one
        v.former.retain(|f| f != to);
        v.expression = expr::rename(&v.expression, from, to);
    }
    for state in sketches.values_mut() {
        for c in &mut state.constraints {
            if let Some(e) = &mut c.expression {
                *e = expr::rename(e, from, to);
            }
        }
    }
    refresh(part, sketches, labels);
    Ok(())
}

/// `variable.delete`: refused while anything uses it.
pub fn delete(
    part: &mut Part,
    sketches: &mut BTreeMap<ObjectName, SketchState>,
    labels: &BTreeMap<ObjectName, String>,
    name: &str,
) -> Result<(), Refusal> {
    refresh(part, sketches, labels);
    let Some(v) = part.variables.iter().find(|v| v.name == name) else {
        return Err(words::no_variable_is_called_name(name));
    };
    if !v.used_by.is_empty() {
        return Err(words::name_is_used_by_used_by(
            name,
            cad_words::and_list_text(&v.used_by),
        ));
    }
    part.variables.retain(|v| v.name != name);
    refresh(part, sketches, labels);
    Ok(())
}

/// What uses each variable, read again (a dimension bound since).
pub fn refresh_uses(
    part: &mut Part,
    sketches: &BTreeMap<ObjectName, SketchState>,
    labels: &BTreeMap<ObjectName, String>,
) {
    let snapshot = part.variables.clone();
    for v in &mut part.variables {
        v.used_by = snapshot
            .iter()
            .filter(|o| o.name != v.name && expr::uses(&o.expression, &v.name))
            .map(|o| o.name.clone())
            .collect();
        for (sketch, state) in sketches {
            let used = state
                .constraints
                .iter()
                .filter_map(|c| c.expression.as_deref())
                .any(|t| expr::uses(t, &v.name));
            let label = labels
                .get(sketch)
                .cloned()
                .unwrap_or_else(|| sketch.to_string());
            if used && !v.used_by.contains(&label) {
                v.used_by.push(label);
            }
        }
    }
}

/// Every variable's value and uses again, and every bound dimension's value
/// from its expression (each sketch with one is solved again by the
/// caller's next solve: [`refresh`] solves those it changed).
pub fn refresh(
    part: &mut Part,
    sketches: &mut BTreeMap<ObjectName, SketchState>,
    labels: &BTreeMap<ObjectName, String>,
) {
    let snapshot = part.variables.clone();
    let src = source(&snapshot);
    for v in &mut part.variables {
        match expr::eval_variable(&v.name, &src) {
            Ok(x) => {
                v.value = x;
                v.error = None;
            }
            Err(e) => v.error = Some(e.text()),
        }
        v.used_by = snapshot
            .iter()
            .filter(|o| o.name != v.name && expr::uses(&o.expression, &v.name))
            .map(|o| o.name.clone())
            .collect();
    }
    let lookup = |n: &str| expr::eval_variable(n, &src).ok();
    for (sketch, state) in sketches.iter_mut() {
        let mut changed = false;
        for c in &mut state.constraints {
            let Some(text) = &c.expression else { continue };
            for v in part.variables.iter_mut() {
                let label = labels
                    .get(sketch)
                    .cloned()
                    .unwrap_or_else(|| sketch.to_string());
                if expr::uses(text, &v.name) && !v.used_by.contains(&label) {
                    v.used_by.push(label);
                }
            }
            if let Ok(x) = expr::parse(text).and_then(|e| e.eval(&lookup)) {
                let x = kept_side(c, datum(c.kind, x));
                if c.value != Some(x) {
                    c.value = Some(x);
                    changed = true;
                }
            }
        }
        if changed {
            // solved again, as the Rust engine's features solve a sketch
            // whose dimension follows a variable (`cad-features`)
            cad_gcs::solve(state);
        }
    }
}

/// An offset's tie keeps its side, the sign it has.
fn kept_side(c: &cad_protocol::sketch::Constraint, v: f64) -> f64 {
    match c.kind {
        ConstraintKind::Offset => c.value.unwrap_or(1.0).signum() * v.abs(),
        _ => v,
    }
}

/// A dimension's value as the solver keeps it: lengths are not negative.
fn datum(kind: ConstraintKind, v: f64) -> f64 {
    match kind {
        ConstraintKind::Distance | ConstraintKind::Radius | ConstraintKind::Diameter => v.abs(),
        _ => v,
    }
}

/// `set_expression` in a sketch: binds a dimension (`Some`) or unbinds it,
/// `vars` the part's variables (none for a drawing's sketch).
pub fn set_expression(
    state: &mut SketchState,
    constraint: ConstraintId,
    expression: Option<String>,
    vars: &[Variable],
) -> Result<(), Refusal> {
    let Some(c) = state.constraints.iter_mut().find(|c| c.id == constraint) else {
        return Err(words::no_constraint_constraint(constraint.0));
    };
    if !c.kind.is_dimensional() {
        return Err(words::ONLY_A_DIMENSION_TAKES_AN_EXPRESSION.into());
    }
    match expression {
        None => c.expression = None,
        Some(text) => {
            let src = source(vars);
            let e = expr::parse(&text).map_err(|e| e.text())?;
            let v = e
                .eval(&|n| expr::eval_variable(n, &src).ok())
                .map_err(|e| e.text())?;
            c.value = Some(kept_side(c, datum(c.kind, v)));
            c.expression = e.is_bound().then_some(text);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, GeoId, GeoRef, PointPos};

    fn sketch_with_length() -> BTreeMap<ObjectName, SketchState> {
        let mut s = SketchState::default();
        s.constraints.push(Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Distance,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(10.0),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        [("Sketch".into(), s)].into_iter().collect()
    }

    #[test]
    fn variables_bind_rename_and_refuse_deletes_while_used() {
        let mut part = Part::default();
        let mut sk = sketch_with_length();
        let labels: BTreeMap<ObjectName, String> =
            [("Sketch".into(), "Sketch1".into())].into_iter().collect();
        assert_eq!(
            set(
                &mut part,
                &mut sk,
                &labels,
                "width",
                Some("40"),
                Some("plate")
            ),
            Ok("Add Variable")
        );
        set(&mut part, &mut sk, &labels, "half", Some("=width/2"), None).unwrap();
        assert_eq!(part.variables[1].value, 20.0);
        assert!(set(&mut part, &mut sk, &labels, "in", Some("1"), None).is_err());
        assert!(set(&mut part, &mut sk, &labels, "x", Some("=nope"), None).is_err());
        assert!(
            set(&mut part, &mut sk, &labels, "width", Some("=half*2"), None).is_err(),
            "a cycle"
        );
        let state = sk.get_mut(&ObjectName::from("Sketch")).unwrap();
        set_expression(
            state,
            ConstraintId(0),
            Some("=half".into()),
            &part.variables,
        )
        .unwrap();
        assert_eq!(state.constraints[0].value, Some(20.0));
        set(&mut part, &mut sk, &labels, "width", Some("60"), None).unwrap();
        assert_eq!(
            sk[&ObjectName::from("Sketch")].constraints[0].value,
            Some(30.0)
        );
        assert_eq!(part.variables[1].used_by, vec!["Sketch1".to_owned()]);
        assert_eq!(part.variables[0].used_by, vec!["half".to_owned()]);
        let refused = delete(&mut part, &mut sk, &labels, "half").unwrap_err();
        assert!(refused.contains("Sketch1"), "{refused}");
        rename(&mut part, &mut sk, &labels, "half", "middle").unwrap();
        assert_eq!(
            sk[&ObjectName::from("Sketch")].constraints[0]
                .expression
                .as_deref(),
            Some("=middle")
        );
        assert!(rename(&mut part, &mut sk, &labels, "middle", "width").is_err());
        // what it was called is kept for drawings closed meanwhile, and
        // given up to a variable made with that name
        assert_eq!(part.variables[1].former, vec!["half".to_owned()]);
        rename(&mut part, &mut sk, &labels, "middle", "mid").unwrap();
        assert_eq!(part.variables[1].former, ["half", "middle"]);
        rename(&mut part, &mut sk, &labels, "mid", "middle").unwrap();
        assert_eq!(part.variables[1].former, ["half", "mid"]);
        set(&mut part, &mut sk, &labels, "half", Some("1"), None).unwrap();
        assert_eq!(part.variables[1].former, ["mid"]);
        delete(&mut part, &mut sk, &labels, "half").unwrap();
        // plain arithmetic is a value, not bound
        let state = sk.get_mut(&ObjectName::from("Sketch")).unwrap();
        set_expression(
            state,
            ConstraintId(0),
            Some("=40/2".into()),
            &part.variables,
        )
        .unwrap();
        assert_eq!(state.constraints[0].expression, None);
        delete(&mut part, &mut sk, &labels, "middle").unwrap();
        assert_eq!(part.variables.len(), 1);
    }
}
