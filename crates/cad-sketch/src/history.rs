//! Undo and redo inside a sketch session. The kernel wraps a whole session
//! in one document transaction (so Discard can drop it), and FreeCAD's
//! transactions do not nest; so each step inside the session is a snapshot
//! of the sketch taken before it, and undo sends that snapshot back
//! (`SketchOp::Restore`). The view shows the snapshot at once: undo never
//! waits for the kernel.

use cad_core::ids::ObjectName;
use cad_protocol::sketch::SketchState;

/// A step: its label, the state on its other side, and what the steps before
/// it had brought in from other parts.
type Step = (String, SketchState, Vec<ObjectName>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SketchHistory {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The copies of other parts' items the steps done brought in: they go and come back with their step.
    brought: Vec<ObjectName>,
    /// Every one of the session's, those of undone steps too.
    ever: Vec<ObjectName>,
}

impl SketchHistory {
    /// Records a step: `before` is the state the step started from.
    pub fn record(&mut self, label: impl Into<String>, before: SketchState) {
        self.undo.push((label.into(), before, self.brought.clone()));
        self.redo.clear();
    }

    /// The last step brought in the copies `names`.
    pub fn bring(&mut self, names: impl IntoIterator<Item = ObjectName>) {
        for n in names {
            if !self.ever.contains(&n) {
                self.ever.push(n.clone());
            }
            if !self.brought.contains(&n) {
                self.brought.push(n);
            }
        }
    }

    /// The copies the part has of those the session brought in, once it is
    /// back at `state`: its steps' and any the state refers to (a step sent
    /// while the one before it brought a copy in knew of none); and those it
    /// has no more.
    pub fn copies_at(&mut self, state: &SketchState) -> (Vec<ObjectName>, Vec<ObjectName>) {
        let (has, not): (Vec<_>, Vec<_>) = self.ever.iter().cloned().partition(|n| {
            self.brought.contains(n) || state.external_links.iter().any(|l| &l.object == n)
        });
        self.brought = has.clone();
        (has, not)
    }

    /// Takes back the last step from `current`; returns its label and the
    /// state to go back to.
    pub fn undo(&mut self, current: SketchState) -> Option<(String, SketchState)> {
        let (label, before, brought) = self.undo.pop()?;
        let now = std::mem::replace(&mut self.brought, brought);
        self.redo.push((label.clone(), current, now));
        Some((label, before))
    }

    pub fn redo(&mut self, current: SketchState) -> Option<(String, SketchState)> {
        let (label, after, brought) = self.redo.pop()?;
        let now = std::mem::replace(&mut self.brought, brought);
        self.undo.push((label.clone(), current, now));
        Some((label, after))
    }

    /// Forgets the last step without redoing anything (it failed).
    pub fn drop_last(&mut self) -> Option<(String, SketchState)> {
        let (label, before, brought) = self.undo.pop()?;
        self.brought = brought;
        Some((label, before))
    }

    /// The last step's label and the state it started from.
    pub fn last(&self) -> Option<(&str, &SketchState)> {
        self.undo.last().map(|(l, s, _)| (l.as_str(), s))
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|(l, ..)| l.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|(l, ..)| l.as_str())
    }

    pub fn len(&self) -> usize {
        self.undo.len()
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::SolveReport;

    fn state(dof: i32) -> SketchState {
        SketchState {
            solve: SolveReport {
                dof,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn undo_redo_walks_the_snapshots() {
        let mut h = SketchHistory::default();
        h.record("Line", state(0));
        h.record("Rectangle", state(4));
        assert_eq!(h.undo_label(), Some("Rectangle"));
        let (label, back) = h.undo(state(12)).unwrap();
        assert_eq!((label.as_str(), back.solve.dof), ("Rectangle", 4));
        assert_eq!(h.redo_label(), Some("Rectangle"));
        let (_, fwd) = h.redo(back).unwrap();
        assert_eq!(fwd.solve.dof, 12);
        h.undo(fwd).unwrap();
        h.record("Horizontal", state(4));
        assert_eq!(h.redo_label(), None, "a new step drops the redo branch");
        assert_eq!(h.len(), 2);
    }
}
