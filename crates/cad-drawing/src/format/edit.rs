//! What Edit Sheet Format does to a format:
//! marks added, moved, copied, changed and deleted, blocks made, moved,
//! held to another point and renamed, fields renamed. The editor works on
//! the sheet, so every edit takes sheet millimetres and the paper it is
//! made on, and the definition stores what that means for any paper: a
//! mark placed in the title block's corner stays in it on A0.
//!
//! Nothing here knows about drawings; [`crate::model::Drawing::edit_format`]
//! is how a drawing's copy is changed (copy on write) and how renaming a
//! field carries the sheets' values with it.

use super::def::*;
use super::resolve::{BlockXform, local_bounds};
use crate::RenameError;
use crate::geom::{self, Bounds, P2};
use cad_words::drawing::format_edit as words;

/// Why an edit was refused; the message is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("{}", cad_words::drawing::format_edit::value_cannot_be_a_fields_name(.0))]
    NotAName(String),
    #[error("{}", cad_words::drawing::format_edit::there_is_already_a_field_called(.0))]
    FieldTaken(String),
    #[error("{}", cad_words::drawing::format_edit::IT_IS_GONE)]
    Gone,
    #[error("{0}")]
    Shape(String),
}

impl EditError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::NotAName(what) => {
                cad_words::drawing::format_edit::value_cannot_be_a_fields_name(what)
            }
            Self::FieldTaken(what) => {
                cad_words::drawing::format_edit::there_is_already_a_field_called(what)
            }
            Self::Gone => cad_words::drawing::format_edit::IT_IS_GONE.into(),
            // worded otherwise: as it says itself
            Self::Shape(..) => cad_words::Text::verbatim(self.to_string()),
        }
    }
}

/// Every point of a mark through `f` (a box's corners kept in order).
fn map(kind: &mut MarkKind, f: impl Fn(P2) -> P2) {
    for p in kind.points_mut() {
        *p = f(*p);
    }
    let order = |min: &mut P2, max: &mut P2| {
        let b = Bounds::new(*min, *max);
        *min = b.min;
        *max = b.max;
    };
    match kind {
        MarkKind::Rect { min, max, .. }
        | MarkKind::Symbol { min, max }
        | MarkKind::Picture { min, max, .. } => order(min, max),
        MarkKind::Field(fd) => order(&mut fd.min, &mut fd.max),
        _ => {}
    }
}

impl FormatDef {
    /// Where a block's marks go on a paper of `size`.
    pub fn xform_of(&self, size: P2, block: MarkId) -> Option<BlockXform> {
        self.block(block).map(|b| self.xform(b, size))
    }

    /// A block's marks' extent on the sheet.
    pub fn block_bounds(&self, size: P2, block: MarkId) -> Bounds {
        let Some(b) = self.block(block) else {
            return Bounds::EMPTY;
        };
        let x = self.xform(b, size);
        let local = local_bounds(b);
        if local.is_empty() {
            return local;
        }
        Bounds::new(x.to_sheet(local.min), x.to_sheet(local.max))
    }

    /// The block a mark placed at sheet point `p` goes into: a block whose
    /// extent holds the point (one that keeps views clear, a title block,
    /// before others), else the loose block of the nearest of the
    /// border's nine points, made if there is none.
    pub fn block_for(&mut self, size: P2, p: P2) -> MarkId {
        let holding: Vec<(bool, MarkId)> = self
            .blocks
            .iter()
            .filter(|b| self.block_bounds(size, b.id).inflate(0.5).contains(p))
            .map(|b| (b.keep_clear, b.id))
            .collect();
        if let Some((_, id)) = holding.iter().find(|(k, _)| *k).or(holding.first()) {
            return *id;
        }
        let (frame, _) = self.frame(size);
        let anchor = Anchor::ALL
            .into_iter()
            .min_by(|a, b| geom::dist(a.on(&frame), p).total_cmp(&geom::dist(b.on(&frame), p)))
            .unwrap_or_default();
        if let Some(b) = self.blocks.iter().find(|b| {
            b.loose && b.anchor == anchor && b.frame == Frame::Border && b.offset == [0.0, 0.0]
        }) {
            return b.id;
        }
        self.add_block(anchor.label(), Frame::Border, anchor, true)
    }

    /// A new, empty block held to `anchor`.
    pub fn add_block(&mut self, name: &str, frame: Frame, anchor: Anchor, loose: bool) -> MarkId {
        let id = self.next();
        self.blocks.push(Block {
            id,
            name: self.free_block_name(name),
            frame,
            anchor,
            offset: [0.0, 0.0],
            keep_clear: false,
            fit_width: false,
            loose,
            marks: Vec::new(),
        });
        id
    }

    /// `stem`, or `stem 2`, ... : a block name no other block has.
    pub fn free_block_name(&self, stem: &str) -> String {
        let taken = |n: &str| self.blocks.iter().any(|b| b.name.eq_ignore_ascii_case(n));
        if !taken(stem) {
            return stem.into();
        }
        (2..)
            .map(|i| format!("{stem} {i}"))
            .find(|n| !taken(n))
            .unwrap_or_else(|| stem.into())
    }

    /// `stem`, or `stem_2`, ... : a field name no other field has.
    pub fn free_field_name(&self, stem: &str) -> String {
        let stem = if crate::vars::is_name(stem) {
            stem
        } else {
            "field"
        };
        if self.field(stem).is_none() {
            return stem.into();
        }
        (2..)
            .map(|i| format!("{stem}_{i}"))
            .find(|n| self.field(n).is_none())
            .unwrap_or_else(|| stem.into())
    }

    fn check_field(&self, f: &FieldDef, except: Option<MarkId>) -> Result<(), EditError> {
        if !crate::vars::is_name(&f.name) {
            return Err(EditError::NotAName(f.name.clone()));
        }
        let clash = self
            .blocks
            .iter()
            .flat_map(|b| &b.marks)
            .any(|m| Some(m.id) != except && m.kind.field().is_some_and(|o| o.name == f.name));
        if clash {
            return Err(EditError::FieldTaken(f.name.clone()));
        }
        Ok(())
    }

    fn check_shape(kind: &MarkKind) -> Result<(), EditError> {
        let shape = |m: &str| Err(EditError::Shape(m.into()));
        match kind {
            MarkKind::Circle { radius, .. } | MarkKind::Arc { radius, .. }
                if !(radius.is_finite() && *radius > 0.0) =>
            {
                shape(words::A_CIRCLE_NEEDS_A_RADIUS.text())
            }
            MarkKind::Polyline { points, .. } if points.len() < 2 => {
                shape(words::A_POLYLINE_NEEDS_TWO_POINTS.text())
            }
            MarkKind::Text { height, .. } if !(height.is_finite() && *height > 0.0) => {
                shape(words::TEXT_NEEDS_A_HEIGHT.text())
            }
            MarkKind::Text { text, .. } if text.trim().is_empty() => {
                shape(words::TEXT_NEEDS_WORDS.text())
            }
            MarkKind::Field(f)
                if !(f.height.is_finite() && f.height > 0.0)
                    || !(f.label_height.is_finite() && f.label_height > 0.0) =>
            {
                shape(words::A_FIELD_NEEDS_A_TEXT_HEIGHT.text())
            }
            k if !k
                .points()
                .iter()
                .all(|p| p[0].is_finite() && p[1].is_finite()) =>
            {
                shape(words::IT_NEEDS_A_PLACE.text())
            }
            _ => Ok(()),
        }
    }

    /// Adds a mark given as the sheet has it (sheet millimetres on a paper
    /// of `size`), into `block` or the one [`Self::block_for`] picks for
    /// its first point. A field given a name another has is given a free
    /// one.
    pub fn add(
        &mut self,
        size: P2,
        mut kind: MarkKind,
        block: Option<MarkId>,
    ) -> Result<MarkId, EditError> {
        Self::check_shape(&kind)?;
        if let MarkKind::Field(f) = &mut kind {
            if !crate::vars::is_name(&f.name) {
                return Err(EditError::NotAName(f.name.clone()));
            }
            f.name = self.free_field_name(&f.name);
        }
        let first = kind.points().first().copied().unwrap_or([0.0, 0.0]);
        let block = match block {
            Some(b) if self.block(b).is_some() => b,
            Some(_) => return Err(EditError::Gone),
            None => self.block_for(size, first),
        };
        let x = self.xform_of(size, block).ok_or(EditError::Gone)?;
        map(&mut kind, |p| x.to_block(p));
        let id = self.next();
        self.block_mut(block)
            .ok_or(EditError::Gone)?
            .marks
            .push(Mark { id, kind });
        Ok(id)
    }

    /// A mark as the sheet has it, on a paper of `size`: what its panel
    /// shows and a drag starts from.
    pub fn mark_on_sheet(&self, size: P2, id: MarkId) -> Option<MarkKind> {
        let (b, m) = self.mark(id)?;
        let x = self.xform(b, size);
        let mut kind = m.kind.clone();
        map(&mut kind, |p| x.to_sheet(p));
        Some(kind)
    }

    /// Changes a mark to `kind`, given as the sheet has it: its panel's
    /// edits, a handle dragged. A field renamed to a name another has, or
    /// to no name, is refused.
    pub fn set_mark_on_sheet(
        &mut self,
        size: P2,
        id: MarkId,
        mut kind: MarkKind,
    ) -> Result<(), EditError> {
        let (b, _) = self.mark(id).ok_or(EditError::Gone)?;
        let x = self.xform(b, size);
        map(&mut kind, |p| x.to_block(p));
        self.set_mark(id, kind)
    }

    /// Changes a mark to `kind`, given in its block's millimetres.
    pub fn set_mark(&mut self, id: MarkId, kind: MarkKind) -> Result<(), EditError> {
        Self::check_shape(&kind)?;
        if let MarkKind::Field(f) = &kind {
            self.check_field(f, Some(id))?;
        }
        self.mark_mut(id).ok_or(EditError::Gone)?.kind = kind;
        Ok(())
    }

    /// Moves marks by `d` on the sheet (a drag, a nudge).
    pub fn move_marks(&mut self, size: P2, ids: &[MarkId], d: P2) {
        for i in 0..self.blocks.len() {
            let x = self.xform(&self.blocks[i], size);
            let local = x.delta_to_block(d);
            for m in self.blocks[i]
                .marks
                .iter_mut()
                .filter(|m| ids.contains(&m.id))
            {
                for p in m.kind.points_mut() {
                    *p = geom::add(*p, local);
                }
            }
        }
    }

    /// Copies of marks, moved by `d` on the sheet, each in its original's
    /// block; fields are given free names. The copies' ids, in order.
    pub fn duplicate(&mut self, size: P2, ids: &[MarkId], d: P2) -> Vec<MarkId> {
        let mut out = Vec::new();
        for &id in ids {
            let Some((b, m)) = self.mark(id) else {
                continue;
            };
            let (block, mut kind) = (b.id, m.kind.clone());
            if let MarkKind::Field(f) = &mut kind {
                f.name = self.free_field_name(&f.name);
            }
            let x = self.xform(self.block(block).unwrap_or(b), size);
            let local = x.delta_to_block(d);
            for p in kind.points_mut() {
                *p = geom::add(*p, local);
            }
            let new = self.next();
            if let Some(b) = self.block_mut(block) {
                b.marks.push(Mark { id: new, kind });
                out.push(new);
            }
        }
        out
    }

    /// Deletes marks; a loose block left empty goes with its last. How many
    /// went.
    pub fn delete(&mut self, ids: &[MarkId]) -> usize {
        let mut n = 0;
        for b in &mut self.blocks {
            let before = b.marks.len();
            b.marks.retain(|m| !ids.contains(&m.id));
            n += before - b.marks.len();
        }
        self.blocks
            .retain(|b| !(b.loose && b.marks.is_empty()) && !ids.contains(&b.id));
        n
    }

    /// Deletes a block and its marks.
    pub fn delete_block(&mut self, id: MarkId) -> bool {
        let before = self.blocks.len();
        self.blocks.retain(|b| b.id != id);
        self.blocks.len() != before
    }

    /// Moves a whole block by `d` on the sheet.
    pub fn move_block(&mut self, id: MarkId, d: P2) {
        if let Some(b) = self.block_mut(id) {
            b.offset = geom::add(b.offset, d);
        }
    }

    /// Holds a block to another point, keeping it where it is on a paper
    /// of `size` (it then keeps to the new point on other papers).
    pub fn set_anchor(&mut self, size: P2, id: MarkId, frame: Frame, anchor: Anchor) {
        let Some(old) = self.xform_of(size, id) else {
            return;
        };
        let Some(b) = self.block_mut(id) else { return };
        b.frame = frame;
        b.anchor = anchor;
        b.offset = [0.0, 0.0];
        b.loose = false;
        let Some(new) = self.xform_of(size, id) else {
            return;
        };
        // the marks move so each lands where it was
        let (ok, nk) = (old.kx, new.kx);
        if let Some(b) = self.block_mut(id) {
            for m in &mut b.marks {
                map(&mut m.kind, |p| {
                    let s = [old.origin[0] + p[0] * ok, old.origin[1] + p[1]];
                    [(s[0] - new.origin[0]) / nk, s[1] - new.origin[1]]
                });
            }
        }
    }

    /// Moves marks into another block, each staying where it is on a paper
    /// of `size`.
    pub fn move_to_block(&mut self, size: P2, ids: &[MarkId], to: MarkId) {
        let Some(tx) = self.xform_of(size, to) else {
            return;
        };
        let mut taken = Vec::new();
        for i in 0..self.blocks.len() {
            if self.blocks[i].id == to {
                continue;
            }
            let x = self.xform(&self.blocks[i], size);
            let (keep, go): (Vec<Mark>, Vec<Mark>) = std::mem::take(&mut self.blocks[i].marks)
                .into_iter()
                .partition(|m| !ids.contains(&m.id));
            self.blocks[i].marks = keep;
            for mut m in go {
                map(&mut m.kind, |p| tx.to_block(x.to_sheet(p)));
                taken.push(m);
            }
        }
        if let Some(b) = self.block_mut(to) {
            b.marks.extend(taken);
        }
        self.blocks.retain(|b| !(b.loose && b.marks.is_empty()));
    }

    pub fn rename_block(&mut self, id: MarkId, name: &str) -> Result<(), RenameError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(RenameError::Blank("block"));
        }
        if self
            .blocks
            .iter()
            .any(|b| b.id != id && b.name.eq_ignore_ascii_case(name))
        {
            return Err(RenameError::Taken {
                kind: "block",
                name: name.into(),
            });
        }
        let b = self.block_mut(id).ok_or(RenameError::Gone)?;
        b.name = name.into();
        b.loose = false;
        Ok(())
    }

    /// Renames a field (the drawing carries its sheets' values over,
    /// [`crate::model::Drawing::rename_format_field`]).
    pub fn rename_field(&mut self, from: &str, to: &str) -> Result<(), RenameError> {
        let to = to.trim();
        if to.is_empty() {
            return Err(RenameError::Blank("field"));
        }
        if !crate::vars::is_name(to) {
            return Err(RenameError::Taken {
                kind: "field",
                name: words::to_a_name_is_a_letter(to).to_string(),
            });
        }
        if to != from && self.field(to).is_some() {
            return Err(RenameError::Taken {
                kind: "field",
                name: to.into(),
            });
        }
        let f = self.field_mut(from).ok_or(RenameError::Missing {
            kind: "field",
            name: from.into(),
        })?;
        f.name = to.into();
        Ok(())
    }

    /// Draws a mark over the others in its block (`front`) or under them.
    pub fn restack(&mut self, id: MarkId, front: bool) {
        for b in &mut self.blocks {
            if let Some(i) = b.marks.iter().position(|m| m.id == id) {
                let m = b.marks.remove(i);
                if front {
                    b.marks.push(m);
                } else {
                    b.marks.insert(0, m);
                }
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Part, builtin};
    use crate::standard::Projection;

    const A3: P2 = [420.0, 297.0];
    const A0: P2 = [1189.0, 841.0];

    fn text(at: P2, s: &str) -> MarkKind {
        MarkKind::Text {
            at,
            text: s.into(),
            height: 2.5,
            align: Align::default(),
            angle: 0.0,
        }
    }

    #[test]
    fn a_mark_placed_in_the_title_block_stays_in_its_corner_on_any_paper() {
        let mut def = builtin("iso").unwrap();
        let tb = def.blocks[0].id;
        // 10 mm left of and 5 mm above A3's bottom-right border corner
        let id = def.add(A3, text([400.0, 282.0], "LOGO"), None).unwrap();
        assert_eq!(def.mark(id).unwrap().0.id, tb);
        let on_a0 = def.resolve("iso", A0, Projection::First);
        let at = on_a0
            .pieces
            .iter()
            .find_map(|p| match (&p.part, &p.shape) {
                (Part::Mark(m), crate::format::Shape::Text { at, .. }) if *m == id => Some(*at),
                _ => None,
            })
            .unwrap();
        assert_eq!(at, [A0[0] - 10.0 - 10.0, A0[1] - 10.0 - 5.0]);
        // and reads back as placed
        assert_eq!(
            def.mark_on_sheet(A3, id),
            Some(text([400.0, 282.0], "LOGO"))
        );
    }

    #[test]
    fn a_mark_placed_elsewhere_goes_to_the_nearest_corner_and_its_block_goes_with_it() {
        let mut def = builtin("iso").unwrap();
        let n = def.blocks.len();
        // top left, inside the border
        let a = def.add(A3, text([30.0, 20.0], "A"), None).unwrap();
        let b = def.add(A3, text([40.0, 25.0], "B"), None).unwrap();
        assert_eq!(def.blocks.len(), n + 1);
        let block = def.mark(a).unwrap().0;
        assert_eq!((block.anchor, block.loose), (Anchor::TopLeft, true));
        assert_eq!(block.name, "Top left");
        assert_eq!(def.mark(b).unwrap().0.id, block.id);
        // on A0 they keep to the top-left corner
        assert_eq!(def.mark_on_sheet(A0, a), Some(text([30.0, 20.0], "A")));
        assert_eq!(def.delete(&[a, b]), 2);
        assert_eq!(
            def.blocks.len(),
            n,
            "the loose block went with its last mark"
        );
    }

    #[test]
    fn moving_copying_and_restacking_marks() {
        let mut def = FormatDef::blank("Mine");
        let l = def
            .add(
                A3,
                MarkKind::Line {
                    from: [300.0, 250.0],
                    to: [400.0, 250.0],
                    weight: Weight::Thick,
                },
                None,
            )
            .unwrap();
        def.move_marks(A3, &[l], [0.0, -10.0]);
        assert_eq!(
            def.mark_on_sheet(A3, l),
            Some(MarkKind::Line {
                from: [300.0, 240.0],
                to: [400.0, 240.0],
                weight: Weight::Thick
            })
        );
        let copies = def.duplicate(A3, &[l], [0.0, 5.0]);
        assert_eq!(copies.len(), 1);
        let c = def.mark_on_sheet(A3, copies[0]).unwrap();
        assert_eq!(c.points(), vec![[300.0, 245.0], [400.0, 245.0]]);
        def.restack(l, true);
        let b = def.mark(l).unwrap().0;
        assert_eq!(b.marks.last().unwrap().id, l);
        def.restack(l, false);
        assert_eq!(def.mark(l).unwrap().0.marks[0].id, l);
    }

    #[test]
    fn fields_keep_names_of_their_own() {
        let mut def = builtin("iso").unwrap();
        let cell = |name: &str| {
            MarkKind::Field(FieldDef {
                name: name.into(),
                label: "PROJECT".into(),
                default: String::new(),
                min: [300.0, 200.0],
                max: [350.0, 210.0],
                height: 2.5,
                label_height: 1.8,
                align: HAlign::Left,
                show_label: true,
            })
        };
        // added with a name another has: given a free one
        let id = def.add(A3, cell("title"), None).unwrap();
        assert_eq!(
            def.mark(id).unwrap().1.kind.field().unwrap().name,
            "title_2"
        );
        assert_eq!(
            def.add(A3, cell("2nd"), None),
            Err(EditError::NotAName("2nd".into()))
        );
        // changed to a name another has: refused
        let mut k = def.mark_on_sheet(A3, id).unwrap();
        if let MarkKind::Field(f) = &mut k {
            f.name = "part_number".into();
        }
        assert_eq!(
            def.set_mark_on_sheet(A3, id, k),
            Err(EditError::FieldTaken("part_number".into()))
        );
        assert!(def.rename_field("title_2", "project").is_ok());
        assert!(def.field("project").is_some());
        assert!(matches!(
            def.rename_field("project", "date"),
            Err(RenameError::Taken { .. })
        ));
        assert!(matches!(
            def.rename_field("nothing", "x"),
            Err(RenameError::Missing { .. })
        ));
        // copies too
        let copies = def.duplicate(A3, &[id], [0.0, 12.0]);
        assert_eq!(
            def.mark(copies[0]).unwrap().1.kind.field().unwrap().name,
            "project_2"
        );
        assert!(def.problems().is_empty(), "{:?}", def.problems());
    }

    #[test]
    fn a_block_held_to_another_point_stays_put_here_and_follows_it_elsewhere() {
        let mut def = builtin("iso").unwrap();
        let tb = def.blocks[0].id;
        let before = def.block_bounds(A3, tb);
        def.set_anchor(A3, tb, Frame::Border, Anchor::TopRight);
        let after = def.block_bounds(A3, tb);
        assert!(geom::dist(before.min, after.min) < 1e-9);
        assert!(geom::dist(before.max, after.max) < 1e-9);
        // on A0 it keeps its distance from the top-right corner, not the
        // bottom-right one
        let a0 = def.block_bounds(A0, tb);
        let (frame, _) = def.frame(A0);
        assert!((a0.max[0] - frame.max[0]).abs() < 1e-9);
        assert!((a0.min[1] - (frame.min[1] + (before.min[1] - 10.0))).abs() < 1e-9);
        // moved as a whole
        def.move_block(tb, [-5.0, 0.0]);
        assert!((def.block_bounds(A3, tb).max[0] - (after.max[0] - 5.0)).abs() < 1e-9);
        assert!(def.rename_block(tb, "  ").is_err());
        assert!(def.rename_block(tb, "Main").is_ok());
        assert_eq!(def.block(tb).unwrap().name, "Main");
    }

    #[test]
    fn marks_moved_into_another_block_stay_put() {
        let mut def = builtin("iso").unwrap();
        let tb = def.blocks[0].id;
        let a = def.add(A3, text([30.0, 20.0], "A"), None).unwrap();
        def.move_to_block(A3, &[a], tb);
        assert_eq!(def.mark(a).unwrap().0.id, tb);
        assert_eq!(def.mark_on_sheet(A3, a), Some(text([30.0, 20.0], "A")));
        // the loose block it left is gone
        assert_eq!(def.blocks.len(), 1);
    }

    #[test]
    fn shapes_that_cannot_be_drawn_are_refused() {
        let mut def = FormatDef::blank("Mine");
        assert!(def.add(A3, text([1.0, 1.0], "  "), None).is_err());
        assert!(
            def.add(
                A3,
                MarkKind::Circle {
                    centre: [1.0, 1.0],
                    radius: 0.0,
                    weight: Weight::Thin,
                    filled: false
                },
                None
            )
            .is_err()
        );
        assert!(
            def.add(
                A3,
                MarkKind::Line {
                    from: [f64::NAN, 1.0],
                    to: [1.0, 1.0],
                    weight: Weight::Thin
                },
                None
            )
            .is_err()
        );
        assert!(def.blocks.is_empty());
    }
}
