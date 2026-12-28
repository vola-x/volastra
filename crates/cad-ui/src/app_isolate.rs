//! Isolate in a part: what is selected shows
//! alone, bodies, sketches, planes, axes, points and curves alike, as an
//! assembly's Isolate shows its components alone (`assembly_state`), and
//! on the same key. It is how the view is looked at, never a change: Hide
//! and Show, the display state showing, Undo and the file know nothing of
//! it, and Exit Isolate puts back what showed. Each level keeps what it
//! left out, not what it kept, so what is made while isolated (a body an
//! Extrude makes on the one isolated) shows. A child module of `app_state`
//! (declared there).

use super::*;
use cad_words::ui::app_isolate as words;

/// One level of Isolate: what it leaves out of the view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Isolated {
    /// Bodies by lasting id (`Body::id`).
    pub bodies: BTreeSet<ObjectName>,
    /// Planes, sketches, axes, points and curves, by name.
    pub objects: BTreeSet<ObjectName>,
}

impl OpenDocument {
    /// Whether Isolate leaves `name` (a plane, sketch, axis, point or curve)
    /// out of the view: drawn as hidden, Hide and Show untouched.
    pub fn isolated_out(&self, name: &ObjectName) -> bool {
        self.isolated.iter().any(|l| l.objects.contains(name))
    }

    /// Whether Isolate leaves the body of lasting id `id` out of the view.
    pub fn body_isolated_out(&self, id: &ObjectName) -> bool {
        self.isolated.iter().any(|l| l.bodies.contains(id))
    }

    /// Everything of the part Isolate can leave out but `keep`: each body,
    /// and each plane, sketch, axis, point and curve.
    fn isolate_all_but(&self, keep: &crate::part_state::HideTargets) -> Isolated {
        let bodies = self
            .bodies()
            .iter()
            .map(|b| b.id.clone())
            .filter(|id| !keep.bodies.contains(id))
            .collect();
        let part = self.state.part.as_ref();
        let objects = self
            .state
            .objects
            .keys()
            .chain(
                part.into_iter()
                    .flat_map(|p| p.planes.iter().map(|x| &x.name)),
            )
            .chain(
                part.into_iter()
                    .flat_map(|p| p.axes.iter().map(|x| &x.name)),
            )
            .chain(
                part.into_iter()
                    .flat_map(|p| p.points.iter().map(|x| &x.name)),
            )
            .chain(
                part.into_iter()
                    .flat_map(|p| p.curves.iter().map(|x| &x.name)),
            )
            .chain(
                part.into_iter()
                    .filter_map(|p| p.origin.as_ref().map(|o| &o.point)),
            )
            .filter(|o| self.hides(o) && !keep.objects.contains(o))
            .cloned()
            .collect();
        Isolated { bodies, objects }
    }
}

impl AppState {
    /// `selection.isolate`: only what is selected shows, another level
    /// inside what is isolated already, and the selection goes, so the
    /// same key with nothing selected goes out that level again. Args:
    /// {"object"} (a menu's row: a body by id, a plane, sketch or feature),
    /// as Hide takes it, else the selection.
    pub(crate) fn isolate_part(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let named = args.get("object").and_then(Value::as_str);
        let d = self.active().ok_or(cad_words::Text::from(
            cad_words::ui::app_state::OPEN_A_PART_FIRST,
        ))?;
        // a tool's picks are the selection: Isolate would take them
        if d.feature_tool.is_some() {
            return Err(FINISH_FIRST.into());
        }
        let mut keep = d.hide_targets(named);
        if keep.is_empty() && named.is_none() && !d.isolated.is_empty() {
            self.exit_part_isolate();
            return Ok(());
        }
        if keep.is_empty() {
            return Err(words::SELECT_WHAT_TO_ISOLATE.into());
        }
        // inside the level before: what it leaves out stays out
        keep.bodies.retain(|b| !d.body_isolated_out(b));
        keep.objects.retain(|o| !d.isolated_out(o));
        if keep.bodies.is_empty() && keep.objects.is_empty() {
            return Err(words::SELECT_WHAT_SHOWS_TO_ISOLATE_IT.into());
        }
        let level = d.isolate_all_but(&keep);
        let levels = d.isolated.len() + 1;
        if let Some(d) = self.active_mut() {
            d.selection.clear();
            d.hover = None;
            d.isolated.push(level);
        }
        let said = match self.key_label("selection.isolate") {
            // (the arguments in their names' order: `k`, then `levels`)
            Some(k) => words::levels_only_the_selection_shows_press(
                &k,
                crate::assembly_state::isolated_text(levels),
            ),
            None => {
                words::levels_only_the_selection_shows(crate::assembly_state::isolated_text(levels))
            }
        };
        self.say_status(said, false);
        Ok(())
    }

    /// `selection.exit_isolate`, and Isolate with nothing selected: one
    /// level of Isolate out, what showed before it showing again.
    pub(crate) fn exit_part_isolate(&mut self) {
        let Some(d) = self.active_mut() else {
            return;
        };
        if d.isolated.pop().is_none() {
            return;
        }
        let left = d.isolated.len();
        self.say_status(
            match left {
                0 => words::ISOLATE_IS_OFF.into(),
                n => crate::assembly_state::isolated_text(n),
            },
            false,
        );
    }
}
