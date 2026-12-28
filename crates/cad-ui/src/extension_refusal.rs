//! Where an extension's refusal shows. GPUI-free.
//!
//! When the extension cannot do what a request asked (Play on a flight
//! mode whose stability could not be worked out, Run with a hinge not
//! picked), its answer carries a `Refusal`: a title, the reason, what to
//! do. The host shows it on the control that asked: the control turns to
//! its warning look and a popover beside it says why. A click anywhere or
//! Esc closes it, as the app's other popovers.
//!
//! - **The control pressed.** A click on a control of the tab (a panel's
//!   button, a row's Play, the bar's, a tree row's Run) records a
//!   [`Press`] just before its command runs; the request that command
//!   sends carries it, and its answer's refusal stands by it.
//! - **Another control named.** A refusal names what it answers
//!   (`Refusal::on`); when that is not the control pressed but another
//!   that shows (the extension knows better what needs seeing to), it
//!   stands by that one, in the pressed one's place first.
//! - **Nothing pressed** (the palette, a key, a script's command): beside
//!   the selection's settings (a plot's tool pane), at its warning row
//!   when it has one; with no settings, at the top of the view.
//!
//! A refusal showing goes when what it stands by does: the control is no
//! longer drawn, or the settings it is beside are another node's.

use crate::extension_state::{ExtTab, TreeRow};
use cad_extension::protocol::{Asked, BarTab, Item, Refusal, View};
use serde_json::json;

/// Where a control a refusal can stand by is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The selection's settings, floating over the view (a plot's tool
    /// pane): the popover goes right of the control.
    Settings,
    /// The right pane (a report): left of the control.
    Pane,
    /// The command bar: under the control.
    Bar,
    /// The tree (a row's Run): right of the control.
    Tree,
}

impl Place {
    /// Its number fields' form, for Tab (`tab_order`).
    pub fn form(self) -> &'static str {
        match self {
            Place::Settings => "settings",
            Place::Pane => "pane",
            Place::Bar => "bar",
            Place::Tree => "tree",
        }
    }
}

/// A control by where it is drawn and what it asks.
#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    pub place: Place,
    pub asked: Asked,
}

impl Press {
    pub fn new(place: Place, asked: Asked) -> Self {
        Self { place, asked }
    }

    /// A New or Add button of the bar, as a refusal names it (`new` or `add`, args `{kind}`).
    pub fn kind(verb: &str, kind: &str) -> Self {
        Self::new(
            Place::Bar,
            Asked::action(None, verb, &json!({ "kind": kind })),
        )
    }
}

/// A refusal showing, and what it stands by: a control (`at`), or the
/// selection's settings (`at` none: `beside` is their node, none when
/// there were none: the top of the view).
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub refusal: Refusal,
    pub at: Option<Press>,
    pub beside: Option<String>,
}

/// Every control drawn that a refusal can stand by: the settings' at the
/// level showing, the right pane's, the bar tab's showing (its New and
/// Add too), and the Run (or Stop) of each tree row showing.
pub fn pressables(
    view: &View,
    advanced: bool,
    rows: &[TreeRow<'_>],
    bar: Option<&BarTab>,
) -> Vec<Press> {
    let mut out = Vec::new();
    if let Some(p) = &view.settings {
        out.extend(
            p.asked(advanced)
                .into_iter()
                .map(|a| Press::new(Place::Settings, a)),
        );
    }
    if let Some(p) = &view.pane {
        out.extend(
            p.asked(false)
                .into_iter()
                .map(|a| Press::new(Place::Pane, a)),
        );
    }
    if let Some(b) = bar {
        out.extend(b.new.iter().map(|k| Press::kind("new", &k.kind)));
        out.extend(b.add.iter().map(|k| Press::kind("add", &k.kind)));
        for item in &b.items {
            if let Item::Button(b) = item {
                out.push(Press::new(
                    Place::Bar,
                    Asked::action(None, &b.action, &b.args),
                ));
            }
        }
    }
    // a row's Run, or its Stop while it runs or waits
    for r in rows.iter().filter(|r| r.node.run.is_some()) {
        out.push(Press::new(Place::Tree, Asked::row(&r.node.id)));
    }
    out
}

/// Where a refusal answering a request stands: by the control pressed
/// for it, or by another the refusal names that shows; none (the
/// settings) when nothing was pressed or what was is gone.
pub fn anchor(drawn: &[Press], refusal: &Refusal, pressed: Option<Press>) -> Option<Press> {
    let pressed = pressed?;
    if let Some(on) = &refusal.on
        && !on.names(&pressed.asked)
        && let Some(d) = drawn
            .iter()
            .filter(|d| on.names(&d.asked))
            .min_by_key(|d| d.place != pressed.place)
    {
        return Some(d.clone());
    }
    drawn.contains(&pressed).then_some(pressed)
}

impl ExtTab {
    /// The controls drawn now that a refusal can stand by.
    pub fn pressables(&self) -> Vec<Press> {
        let bar = (!self.view_tab).then(|| self.bar_tab()).flatten();
        pressables(&self.view, self.advanced, &self.rows(), bar)
    }

    /// The refusal standing by this control, if one does.
    pub fn refused_at(&self, press: &Press) -> Option<&Refusal> {
        self.refused
            .as_ref()
            .filter(|r| r.at.as_ref() == Some(press))
            .map(|r| &r.refusal)
    }

    /// The refusal beside the settings (nothing was pressed for it).
    pub fn refused_beside_settings(&self) -> Option<&Refusal> {
        let r = self.refused.as_ref().filter(|r| r.at.is_none())?;
        let node = self.view.settings.as_ref().map(|p| p.node.as_str());
        (r.beside.is_some() && r.beside.as_deref() == node).then_some(&r.refusal)
    }

    /// The refusal at the top of the view (nothing pressed, no settings).
    pub fn refused_in_view(&self) -> Option<&Refusal> {
        self.refused
            .as_ref()
            .filter(|r| r.at.is_none() && r.beside.is_none())
            .map(|r| &r.refusal)
    }

    /// Shows a refusal that answered a request, by the control pressed for
    /// it (`pressed`), else beside the settings.
    pub(crate) fn refuse(&mut self, refusal: Refusal, pressed: Option<Press>) {
        let at = anchor(&self.pressables(), &refusal, pressed);
        let beside = self.view.settings.as_ref().map(|p| p.node.clone());
        self.refused = Some(Refused {
            refusal,
            at,
            beside,
        });
    }

    /// A new view: the refusal goes when what it stands by did.
    pub(crate) fn follow_refusal(&mut self) {
        let Some(r) = &self.refused else { return };
        let stays = match &r.at {
            Some(at) => self.pressables().contains(at),
            None => r.beside == self.view.settings.as_ref().map(|p| p.node.clone()),
        };
        if !stays {
            self.refused = None;
        }
    }
}

impl crate::app_state::AppState {
    /// A click pressed a control of the extension's tab: the request its
    /// command sends carries it (`ExtTab::press`).
    pub fn ext_press(&mut self, press: Press) {
        if let Some(t) = self.ext_tab_mut() {
            t.press = Some(press);
        }
    }

    /// The press's command has run: a press it did not send a request
    /// for goes, so the next command (a key) does not take it.
    pub fn ext_press_done(&mut self) {
        if let Some(t) = self.ext_tab_mut() {
            t.press = None;
        }
    }

    /// Closes the refusal showing (a click anywhere, Esc, its ×); false
    /// when none showed.
    pub fn close_ext_refusal(&mut self) -> bool {
        self.ext_tab_mut()
            .is_some_and(|t| t.refused.take().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension_state::tree_rows;
    use serde_json::{Value, json};
    use std::collections::BTreeSet;

    fn view() -> View {
        serde_json::from_value(json!({
            "tree": {"nodes": [{"id": "a1", "label": "Flight Analysis",
                "run": {"state": "idle"}, "children": [
                {"id": "r1", "kind": "report", "label": "Report", "children": [
                    {"id": "r1/flight_modes", "kind": "plot", "label": "Flight Modes"}]}]}]},
            "selected": "r1/flight_modes",
            "settings": {"node": "r1/flight_modes", "title": "Flight Modes", "sections": [
                {"controls": [{"type": "list", "rows": [
                    {"label": "Short period", "button": {"action": "play_mode",
                     "args": {"mode": "short_period"}, "label": "Play"}},
                    {"label": "Phugoid", "button": {"action": "play_mode",
                     "args": {"mode": "phugoid"}, "label": "Play"}}]},
                    {"type": "switch", "id": "markers", "label": "CG", "value": true}]}]},
            "pane": {"node": "r1", "title": "Report", "actions": [
                {"action": "compare", "label": "Compare…"}], "sections": [
                {"controls": [{"type": "verdicts", "rows": [{"label": "Phugoid",
                    "button": {"action": "play_mode", "args": {"mode": "phugoid"},
                               "label": "Play"}}]}]}]},
            "bar": {"tab": "flight", "tabs": [{"id": "flight", "label": "Flight",
                "new": {"kind": "flight", "label": "New Simulation"},
                "add": [{"kind": "flight_analysis", "label": "Flight Analysis"}],
                "items": [{"action": "run", "label": "Run"}, {"separator": true}]}]}
        }))
        .unwrap()
    }

    fn drawn(v: &View) -> Vec<Press> {
        let rows = tree_rows(v, &BTreeSet::new());
        pressables(v, false, &rows, v.bar_tab("flight"))
    }

    fn play(place: Place, node: &str, mode: &str) -> Press {
        Press::new(
            place,
            Asked::action(Some(node), "play_mode", &json!({ "mode": mode })),
        )
    }

    fn refusal(on: Option<Asked>) -> Refusal {
        Refusal {
            title: "Can't play the phugoid".into(),
            reason: "Why".into(),
            todo: None,
            on,
        }
    }

    #[test]
    fn every_control_that_asks_is_drawn_once_where_it_is() {
        let v = view();
        let d = drawn(&v);
        assert!(d.contains(&play(Place::Settings, "r1/flight_modes", "phugoid")));
        assert!(d.contains(&play(Place::Pane, "r1", "phugoid")));
        assert!(d.contains(&Press::new(
            Place::Pane,
            Asked::action(Some("r1"), "compare", &Value::Null)
        )));
        assert!(d.contains(&Press::new(
            Place::Settings,
            Asked::input(Some("r1/flight_modes"), "markers")
        )));
        assert!(d.contains(&Press::new(
            Place::Bar,
            Asked::action(None, "run", &Value::Null)
        )));
        assert!(d.contains(&Press::kind("add", "flight_analysis")));
        assert!(d.contains(&Press::kind("new", "flight")));
        assert!(d.contains(&Press::new(Place::Tree, Asked::row("a1"))));
        assert!(
            !d.iter()
                .any(|p| p.place == Place::Tree && p.asked.node.as_deref() == Some("r1")),
            "a row without Run has none"
        );
    }

    /// The control pressed shows the refusal; the one in the report that
    /// asks the same does not.
    #[test]
    fn it_stands_by_the_control_pressed() {
        let v = view();
        let d = drawn(&v);
        let on = Asked::action(
            Some("r1/flight_modes"),
            "play_mode",
            &json!({"mode": "phugoid"}),
        );
        let pressed = play(Place::Settings, "r1/flight_modes", "phugoid");
        assert_eq!(
            anchor(&d, &refusal(Some(on.clone())), Some(pressed.clone())),
            Some(pressed.clone())
        );
        // without `on`, the control pressed too
        assert_eq!(
            anchor(&d, &refusal(None), Some(pressed.clone())),
            Some(pressed)
        );
        let in_pane = play(Place::Pane, "r1", "phugoid");
        let on_pane = Asked::action(Some("r1"), "play_mode", &json!({"mode": "phugoid"}));
        assert_eq!(
            anchor(&d, &refusal(Some(on_pane)), Some(in_pane.clone())),
            Some(in_pane)
        );
    }

    /// Nothing pressed (the palette, a key): beside the settings.
    #[test]
    fn with_nothing_pressed_it_goes_beside_the_settings() {
        let v = view();
        let d = drawn(&v);
        let on = Asked::action(
            Some("r1/flight_modes"),
            "play_mode",
            &json!({"mode": "phugoid"}),
        );
        assert_eq!(anchor(&d, &refusal(Some(on)), None), None);
    }

    /// A refusal naming another control that shows stands by it (Run
    /// pressed, the field to fill named), in the pressed one's place first.
    #[test]
    fn a_refusal_naming_another_control_stands_by_that_one() {
        let v = view();
        let d = drawn(&v);
        let run = Press::new(Place::Bar, Asked::action(None, "run", &Value::Null));
        let field = Asked::input(Some("r1/flight_modes"), "markers");
        assert_eq!(
            anchor(&d, &refusal(Some(field.clone())), Some(run.clone())),
            Some(Press::new(Place::Settings, field))
        );
        // naming something not drawn: the control pressed
        let gone = Asked::input(Some("r1/flight_modes"), "nothing");
        assert_eq!(
            anchor(&d, &refusal(Some(gone)), Some(run.clone())),
            Some(run)
        );
        // the phugoid's Play named, pressed in the report: the report's
        let any = Asked::action(None, "x", &Value::Null);
        let pressed = Press::new(Place::Pane, any);
        let on = Asked::action(Some("r1"), "play_mode", &Value::Null);
        assert_eq!(
            anchor(&d, &refusal(Some(on)), Some(pressed)).map(|p| p.place),
            Some(Place::Pane)
        );
    }

    /// A control pressed that is no longer drawn when the answer comes:
    /// beside the settings.
    #[test]
    fn a_control_gone_leaves_it_beside_the_settings() {
        let v = view();
        let d = drawn(&v);
        let gone = play(Place::Settings, "r9/flight_modes", "phugoid");
        assert_eq!(anchor(&d, &refusal(None), Some(gone)), None);
    }
}
