//! An algorithmic part's branches merged: its script is all
//! its file holds, so the three scripts are merged line by line, as code is,
//! and what comes out is run as an edit of it is. What only one branch changed
//! is taken; lines both changed, with no line the same in all three between
//! them, are a conflict, answered with one branch's, the other's or both.
//!
//! Its features' ids come from their keys in the script, so the same feature
//! has one id in every branch and none are given again.

use super::{MERGES, Note, notes};
use crate::algo::{self, script_in, values_of};
use crate::doc::Doc;
use crate::{Answer, Engine, refuse};
use cad_core::algo::Run;
use cad_core::lines::{self, Made, lines_of};
use cad_occt::Cancel;
use cad_protocol::envelope::RpcError;
use cad_protocol::merge::{self as pm, Answer as Pick, Change, Conflict, Lines, Row, Side, What};

/// `merge.set` of an algorithmic part.
pub(super) fn set(
    cancel: &Cancel,
    d: &mut Doc,
    p: &pm::SetParams,
) -> Result<pm::SetResult, RpcError> {
    let (base, theirs) = (algo::script_at(&p.base)?, algo::script_at(&p.theirs)?);
    // each answer from the part as it was
    d.model.restart();
    let ours = script_in(&d.model.doc);
    let (text, mut rows) = merged([&base.text, &ours, &theirs.text], &p.answers);
    if text.len() > cad_algo::SCRIPT_MAX {
        return Err(refuse(
            cad_words::engine::algo::THE_SCRIPT_IS_LONGER_THAN_256,
        ));
    }
    let mut all = notes(&d.model.doc);
    all.push(Note {
        merged: p.version.clone(),
        ids: Default::default(),
        labels: Default::default(),
    });
    d.model.set_attr(MERGES, serde_json::to_value(all).ok());
    let values = values_of(d);
    algo::run_as(d, cancel, &text, &values);
    if cancel.is_cancelled() {
        d.model.restart();
        d.rebuild(&Cancel::default());
        return Err(crate::fail(
            cad_protocol::envelope::ErrorCode::Stopped,
            cad_words::engine::lib::STOPPED,
        ));
    }
    let tree = crate::tree::tree(d);
    if let Some(Run::Failed {
        line: Some(at),
        message,
        ..
    }) = tree.algo.as_ref().map(|a| &a.run)
    {
        let there = |r: &&mut Row| matches!(&r.what, What::Lines { merged, .. } if merged.has(*at));
        if let Some(r) = rows.iter_mut().find(there) {
            r.fails = Some(message.clone());
        }
    }
    let open = |r: &&Row| r.conflict.as_ref().is_some_and(|c| !c.answered);
    Ok(pm::SetResult {
        left: rows.iter().filter(open).count(),
        rows,
        others: vec![],
        looks: Default::default(),
        not_merged: vec![],
        configurations: vec![],
        showing: None,
        scripts: Some(pm::Scripts {
            base: base.text,
            ours,
            theirs: theirs.text,
        }),
        tree,
    })
}

/// The scripts' merge as answered, and its runs of lines. A conflict not
/// answered is as the branch merged into has it.
fn merged(
    [base, ours, theirs]: [&str; 3],
    answers: &std::collections::BTreeMap<String, Pick>,
) -> (String, Vec<Row>) {
    let end = if ours.contains("\r\n") { "\r\n" } else { "\n" };
    let (b, o, t) = (lines_of(base), lines_of(ours), lines_of(theirs));
    let mut out: Vec<&str> = vec![];
    let mut rows = vec![];
    for (n, run) in lines::merge(&b, &o, &t).into_iter().enumerate() {
        let (x, y, z) = (
            &b[run.base.clone()],
            &o[run.ours.clone()],
            &t[run.theirs.clone()],
        );
        // the same for the same three scripts, whatever is answered
        let key = format!("lines:{n}");
        let change = |of: &[&str]| match (x.is_empty(), of.is_empty()) {
            (true, _) => Change::Added,
            (_, true) => Change::Deleted,
            _ => Change::Changed,
        };
        let mut row = Row {
            key: key.clone(),
            what: What::Order,
            label: String::new(),
            from: None,
            change: None,
            conflict: None,
            values: None,
            units: vec![],
            follows: vec![],
            suppressed: None,
            called: None,
            gone_in: None,
            dropped: false,
            same: None,
            fails: None,
        };
        let kept = match run.made {
            Made::Same | Made::Alike => y.to_vec(),
            Made::Ours => {
                (row.from, row.change) = (Some(Side::Ours), Some(change(y)));
                y.to_vec()
            }
            Made::Theirs => {
                (row.from, row.change) = (Some(Side::Theirs), Some(change(z)));
                z.to_vec()
            }
            Made::Apart => {
                let both = !y.is_empty() && !z.is_empty();
                let answer = answers
                    .get(&key)
                    .filter(|a| both || matches!(a, Pick::One(_)))
                    .cloned();
                let kept = match &answer {
                    None | Some(Pick::One(Side::Ours)) => y.to_vec(),
                    Some(Pick::One(Side::Theirs)) => z.to_vec(),
                    Some(Pick::Both(_)) => lines::both(x, y, z),
                };
                row.conflict = Some(Conflict {
                    ours: change(y),
                    theirs: change(z),
                    both,
                    units: vec![],
                    values: None,
                    answered: answer.is_some(),
                    answer,
                });
                kept
            }
        };
        let at = |r: &std::ops::Range<usize>| Lines {
            first: r.start as u32 + 1,
            count: r.len() as u32,
        };
        row.what = What::Lines {
            base: at(&run.base),
            ours: at(&run.ours),
            theirs: at(&run.theirs),
            merged: at(&(out.len()..out.len() + kept.len())),
        };
        out.extend(kept);
        rows.push(row);
    }
    let mut text = out.join(end);
    // a last line ends as the branches' do
    if !text.is_empty() && (ours.ends_with('\n') || theirs.ends_with('\n')) {
        text.push_str(end);
    }
    (text, rows)
}

/// `merge.look` of an algorithmic part: a version's script run, with the
/// arguments this part shows where it takes them.
pub(super) fn look(e: &mut Engine, p: pm::LookParams) -> Answer {
    let cancel = e.cancel.clone();
    let here = e.doc(p.doc)?;
    let (values, pool) = (values_of(here), here.pool.clone());
    let file = algo::script_at(&p.file)?;
    let mut version = algo::script_doc(Some(&p.file), &file.text);
    version.pool = pool;
    let mark = version.model.begin_outside();
    algo::run_as(&mut version, &cancel, &file.text, &values);
    version.model.end_outside(mark);
    version.rebuild(&cancel);
    crate::configurations::mesh_apart(e, &version, p.linear_deflection, p.fineness)
}
