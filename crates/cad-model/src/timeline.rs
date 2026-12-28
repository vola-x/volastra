//! The timeline and its rollback bar: the
//! order the document's features build in, and the bar below which
//! nothing is built. A new object goes in at the bar; a move keeps the
//! bar under as many objects as before; the bar can sit between any two.

use crate::history::{HistoryError, Model};
use crate::object::{Data, ObjectId};
use cad_words::model::timeline as words;

impl<D: Data> Model<D> {
    /// The tip that puts the bar under the first `count` objects of the
    /// timeline (none: before the first).
    pub fn tip_for(&self, count: usize) -> Option<ObjectId> {
        count
            .checked_sub(1)
            .and_then(|i| self.doc.order().get(i))
            .copied()
    }

    /// Moves `group` (objects of the timeline, kept in their order: a
    /// feature and the sketches it absorbed) to just after `after` (none:
    /// first); the bar stays under as many objects as before. Whether it
    /// moved. What may move where (what uses what, the bar) is the caller's
    /// to check first: this only refuses what is not in the timeline.
    pub fn move_objects(
        &mut self,
        group: &[ObjectId],
        after: Option<ObjectId>,
    ) -> Result<bool, HistoryError> {
        let order = self.doc.order().to_vec();
        if group.is_empty() || group.iter().any(|g| !order.contains(g)) {
            return Err(HistoryError::Refused(
                words::ONLY_WHAT_IS_IN_THE_TIMELINE.into(),
            ));
        }
        if after.is_some_and(|a| group.contains(&a) || !order.contains(&a)) {
            return Err(HistoryError::Refused(
                words::IT_GOES_AFTER_SOMETHING_ELSE_OF.into(),
            ));
        }
        let built = self.doc.rollback_index();
        let moving: Vec<ObjectId> = order
            .iter()
            .copied()
            .filter(|o| group.contains(o))
            .collect();
        let mut rest: Vec<ObjectId> = order
            .iter()
            .copied()
            .filter(|o| !group.contains(o))
            .collect();
        let at = match after {
            None => 0,
            Some(a) => rest
                .iter()
                .position(|&o| o == a)
                .map_or(rest.len(), |i| i + 1),
        };
        for (k, id) in moving.into_iter().enumerate() {
            rest.insert(at + k, id);
        }
        if rest == order {
            return Ok(false);
        }
        self.set_order(rest);
        let tip = self.tip_for(built);
        self.set_tip(tip);
        Ok(true)
    }
}
