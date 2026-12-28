//! The docks' commands and what the state keeps of them. The layouts themselves are Settings'
//! (`settings.layouts`, `docks::Layouts`); what each side shows, folds and
//! a drag are the window's (`AppState::docks`).
//!
//! A document still asks for a panel the way it asked for a tab: code that
//! sets a part's `left_tab` (F2 on a body, a material picked) has that
//! panel shown in whichever dock holds it ([`AppState::sync_docks`]), and
//! a click in a panel makes it the document's tab, so what ⌫ or F2 acts
//! on follows where the user works.
//! A child module of `app_state` (declared there).

use super::*;
use crate::docks::{Dragged, Drop, Entry, Key, Kind, Layout, Op, PanelId, Side};
use cad_words::ui::app_docks as words;
use serde_json::json;

impl AppState {
    /// The kind of document the docks arrange now: none on the start page
    /// or an extension's tab, which keep their panes as they were.
    /// The left dock's width now: an algorithmic part's is its own, every other document's the left pane's.
    pub fn left_width(&self) -> f32 {
        match self.dock_kind() {
            Some(Kind::Algo) => self.layout().sizes.algo_left,
            _ => self.settings.left_pane,
        }
    }

    /// The left dock's width as Volastra has it, which a double-click on
    /// its edge goes back to.
    pub fn left_default(&self) -> f32 {
        crate::docks::bounds_in(
            self.dock_kind().unwrap_or(Kind::Part),
            crate::docks::Side::Left,
        )
        .1
    }

    pub fn dock_kind(&self) -> Option<Kind> {
        if self.start_page || self.ext_tab().is_some() {
            return None;
        }
        if self.drawing().is_some() {
            return Some(Kind::Drawing);
        }
        let d = self.active()?;
        Some(if d.state.assembly.is_some() {
            Kind::Assembly
        } else if d.state.algo.is_some() {
            Kind::Algo
        } else {
            Kind::Part
        })
    }

    /// The layout showing.
    pub fn layout(&self) -> std::borrow::Cow<'_, Layout> {
        self.settings.layouts.current()
    }

    /// Whether a panel has anything to show now: the PDM's only while
    /// the PDM is on.
    pub fn panel_applies(&self, p: PanelId) -> bool {
        match p {
            PanelId::Pdm | PanelId::Browse => self.pdm.on(),
            PanelId::Terminal => cad_terminal::BUILT,
            // an algorithmic part's alone (its kind's panels)
            PanelId::Script | PanelId::Arguments => self.dock_kind() == Some(Kind::Algo),
            // Freeform keeps one configuration and says nothing of it, as a
            // part with one does
            PanelId::Configurations | PanelId::ConfigurationTable => {
                !self.active().is_some_and(|d| d.is_free())
            }
            _ => true,
        }
    }

    /// A side's icons or tabs as they show now: a panel with nothing to
    /// show left out, a group kept (its sections that apply show).
    pub fn dock_entries(&self, kind: Kind, side: Side) -> Vec<Entry> {
        self.layout()
            .arrangement(kind)
            .side(side)
            .iter()
            .filter(|e| match e {
                Entry::Panel(p) => self.panel_applies(*p),
                Entry::Group(_) => true,
            })
            .cloned()
            .collect()
    }

    /// The entry a side shows: the one it last showed, else its first.
    pub fn dock_open(&self, kind: Kind, side: Side) -> Option<Entry> {
        let entries = self.dock_entries(kind, side);
        let want = self.docks.open[side.index()];
        entries
            .iter()
            .find(|e| Some(e.key()) == want)
            .or(entries.first())
            .cloned()
    }

    /// Whether a side's dock shows: asked for and with something in it.
    /// The bottom one only with the panel it was opened for: a drawing come
    /// to while a part's Configuration table was open showed the Terminal in
    /// its place, and started a shell nobody asked for.
    pub fn dock_shown(&self, kind: Kind, side: Side) -> bool {
        let asked = match side {
            Side::Left => self.show_tree,
            Side::Right => self.show_properties,
            Side::Bottom => self.docks.show_bottom,
        };
        let entries = self.dock_entries(kind, side);
        asked
            && match self.docks.open[side.index()] {
                Some(want) if side == Side::Bottom => entries.iter().any(|e| e.key() == want),
                _ => !entries.is_empty(),
            }
    }

    fn set_dock_shown(&mut self, side: Side, on: bool) {
        match side {
            Side::Left => self.show_tree = on,
            Side::Right => self.show_properties = on,
            Side::Bottom => self.docks.show_bottom = on,
        }
    }

    /// The panel the document showing asks for: its tab, as its code sets
    /// it.
    pub(crate) fn asked_panel(&self) -> Option<PanelId> {
        use crate::drawing_edit::LeftTab;
        use crate::feature_tree::PartTab;
        match self.dock_kind()? {
            Kind::Drawing => Some(match self.drawing()?.left_tab {
                LeftTab::Outliner => PanelId::Outliner,
                LeftTab::Models => PanelId::Models,
                LeftTab::Styles => PanelId::Styles,
                LeftTab::Variables => PanelId::Variables,
            }),
            // its tree is its Outliner
            Kind::Assembly => Some(match self.active()?.left_tab {
                PartTab::Variables => PanelId::Variables,
                _ => PanelId::Outliner,
            }),
            Kind::Part => Some(match self.active()?.left_tab {
                PartTab::Features => PanelId::Features,
                PartTab::Outliner => PanelId::Outliner,
                // the Materials tab is either panel, as its kind says
                PartTab::Materials => match self.looks.section {
                    cad_core::materials::LookKind::Material => PanelId::Materials,
                    cad_core::materials::LookKind::Finish => PanelId::Finishes,
                },
                PartTab::Variables => PanelId::Variables,
            }),
            // no tabs of its own: its panels show as the layout has them
            Kind::Algo => None,
        }
    }

    /// Each frame, before the docks draw: a panel the document asked for
    /// since (its tab set by code or a command) shows in its dock.
    pub fn sync_docks(&mut self) {
        let Some(kind) = self.dock_kind() else {
            return;
        };
        let Some(p) = self.asked_panel() else {
            return;
        };
        let asked = (self.active_document, kind, p);
        if self.docks.asked == Some(asked) {
            return;
        }
        let first = self
            .docks
            .asked
            .is_none_or(|(doc, k, _)| doc != self.active_document || k != kind);
        self.docks.asked = Some(asked);
        // a document come to the front shows what it was on without
        // opening a dock the user closed
        self.show_panel(kind, p, !first);
    }

    /// Shows the entry holding `p` in its dock; `open` opens the dock too.
    fn show_panel(&mut self, kind: Kind, p: PanelId, open: bool) {
        let Some((side, key)) = self.layout().arrangement(kind).holder(p) else {
            return;
        };
        self.docks.open[side.index()] = Some(key);
        if open {
            self.set_dock_shown(side, true);
        }
        self.pane_gen += 1;
    }

    /// Shows panel `p` in its dock, the dock opened: what a command shows
    /// the user (a display state's name to type).
    pub(crate) fn dock_show(&mut self, p: PanelId) {
        if let Some(kind) = self.dock_kind() {
            self.show_panel(kind, p, true);
        }
    }

    /// Hides the dock showing panel `p`; whether one did.
    pub(crate) fn hide_panel(&mut self, p: PanelId) -> bool {
        let Some(kind) = self.dock_kind() else {
            return false;
        };
        let side = Side::ALL.into_iter().find(|side| {
            self.dock_shown(kind, *side)
                && self
                    .dock_open(kind, *side)
                    .is_some_and(|e| e.panels().contains(&p))
        });
        let Some(side) = side else { return false };
        self.set_dock_shown(side, false);
        self.pane_gen += 1;
        true
    }

    /// Makes `p` the document's tab where it is one: what ⌫, F2 and the
    /// rest act on follows the panel the user works in.
    pub(crate) fn ask_tab(&mut self, p: PanelId) {
        use crate::drawing_edit::LeftTab;
        use crate::feature_tree::PartTab;
        let Some(kind) = self.dock_kind() else {
            return;
        };
        // the PDM's two panels: what This Part and Browse each need
        // (Browse's list of the project) as the pane's switch did
        if matches!(p, PanelId::Pdm | PanelId::Browse) {
            let value = if p == PanelId::Browse {
                "browse"
            } else {
                "this"
            };
            self.run("pdm.ui", json!({ "what": "pane", "value": value }));
            return;
        }
        match kind {
            Kind::Drawing => {
                let tab = match p {
                    PanelId::Outliner => LeftTab::Outliner,
                    PanelId::Models => LeftTab::Models,
                    PanelId::Styles => LeftTab::Styles,
                    PanelId::Variables => LeftTab::Variables,
                    _ => return,
                };
                if let Some(e) = self.drawing_mut()
                    && e.left_tab != tab
                {
                    e.left_tab = tab;
                }
            }
            Kind::Part | Kind::Assembly => {
                let tab = match p {
                    PanelId::Features => PartTab::Features,
                    PanelId::Outliner if kind == Kind::Assembly => PartTab::Features,
                    PanelId::Outliner if kind == Kind::Part => PartTab::Outliner,
                    PanelId::Materials | PanelId::Finishes if kind == Kind::Part => {
                        self.looks.section = match p {
                            PanelId::Finishes => cad_core::materials::LookKind::Finish,
                            _ => cad_core::materials::LookKind::Material,
                        };
                        PartTab::Materials
                    }
                    PanelId::Variables => PartTab::Variables,
                    _ => return,
                };
                if let Some(d) = self.active_mut()
                    && d.left_tab != tab
                {
                    d.left_tab = tab;
                }
            }
            Kind::Algo => {}
        }
        // asked by the user, not by code: nothing to show again
        if let Some(asked) = self.asked_panel() {
            self.docks.asked = Some((self.active_document, kind, asked));
        }
    }

    /// Makes a change to the layout showing, the app's as any other.
    fn change_layout(&mut self, kind: Kind, op: Op, save: bool) -> Result<(), cad_words::Text> {
        self.settings.layouts.apply(kind, &op)?;
        self.layout_changed(save);
        Ok(())
    }

    /// After the layout showing changed or another shows: the panes as
    /// wide as it says, the docks drawn again, Settings saved.
    fn layout_changed(&mut self, save: bool) {
        let sizes = self.layout().sizes;
        self.settings.left_pane = sizes.left;
        self.settings.right_pane = sizes.right;
        self.pane_gen += 1;
        if save {
            self.save_settings();
        }
    }

    /// The kind the docks arrange now, or why a dock command can't run.
    fn dock_kind_or(&self) -> Result<Kind, cad_words::Text> {
        self.dock_kind()
            .ok_or_else(|| words::OPEN_A_PART_AN_ASSEMBLY_OR.into())
    }

    pub(crate) fn docks_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "dock.toggle" => self.dock_toggle(args),
            "dock.show" => (|| {
                let kind = self.dock_kind_or()?;
                let p = panel_arg(args, "panel")?;
                self.show_panel(kind, p, true);
                self.ask_tab(p);
                Ok(())
            })(),
            "window.toggle_bottom" => (|| {
                let kind = self.dock_kind_or()?;
                if self.dock_entries(kind, Side::Bottom).is_empty() {
                    return Err(words::NOTHING_IS_DOCKED_AT_THE_BOTTOM.into());
                }
                let show = !self.dock_shown(kind, Side::Bottom);
                if show {
                    self.docks.open[Side::Bottom.index()] =
                        self.dock_open(kind, Side::Bottom).map(|e| e.key());
                }
                self.docks.show_bottom = show;
                self.pane_gen += 1;
                Ok(())
            })(),
            "dock.move" => (|| {
                let kind = self.dock_kind_or()?;
                let what = dragged_arg(args)?;
                let to = drop_arg(args)?;
                self.docks.drag = None;
                self.docks.over = None;
                let before = self.layout().arrangement(kind).clone();
                self.change_layout(kind, Op::Move { what, to }, true)?;
                let after = self.layout().arrangement(kind).clone();
                // a side showing a stack or a panel that is no longer
                // there (a stack of one now a panel, a panel now in a
                // stack) shows what holds it now
                for side in Side::ALL {
                    if let Some(k) = self.docks.open[side.index()]
                        && after.entry(k).is_none()
                        && let Some(key) = k
                            .panels_in(&before)
                            .into_iter()
                            .filter_map(|p| after.holder(p))
                            .find_map(|(s, key)| (s == side).then_some(key))
                    {
                        self.docks.open[side.index()] = Some(key);
                    }
                }
                // a panel moved to another side, or into a group or a
                // stack, shows there; one reordered on its own bar does
                // not open
                let moved = match what {
                    Dragged::Entry(Key::Panel(p)) | Dragged::Section(p) => vec![p],
                    Dragged::Entry(k) => k.panels_in(&before),
                };
                if let Some(p) = moved.first()
                    && let Some((side, key)) = after.holder(*p)
                {
                    let was = before.holder(*p);
                    if was.map(|(s, _)| s) != Some(side) || was.map(|(_, k)| k) != Some(key) {
                        self.docks.open[side.index()] = Some(key);
                        self.set_dock_shown(side, true);
                    }
                }
                Ok(())
            })(),
            "dock.drag" => {
                if let Some(to) = args.get("to") {
                    self.docks.over = if to.is_null() { None } else { drop_of(to).ok() };
                } else if args.get("what").is_some() {
                    match dragged_arg(args) {
                        Ok(what) => {
                            self.docks.drag = Some(what);
                            self.docks.over = None;
                            self.docks.menu = false;
                            self.docks.popover = None;
                        }
                        Err(e) => return Some(Err(e.into())),
                    }
                } else {
                    self.docks.drag = None;
                    self.docks.over = None;
                }
                self.pane_gen += 1;
                Ok(())
            }
            "dock.new_group" => (|| {
                let side = args
                    .get("side")
                    .and_then(Value::as_str)
                    .and_then(Side::parse)
                    .unwrap_or(Side::Left);
                self.dock_kind_or()?;
                self.docks.menu = false;
                self.docks.naming = None;
                self.docks.popover = Some(crate::docks::Popover {
                    side,
                    editing: None,
                    icon: crate::docks::GROUP_ICONS[0].into(),
                    name: String::new(),
                });
                self.docks.field = Some(crate::text_field::TextField::new(String::new(), false));
                Ok(())
            })(),
            "dock.edit_group" => (|| {
                let kind = self.dock_kind_or()?;
                let g = group_arg(args)?;
                let layout = self.layout();
                let (side, e) = layout
                    .arrangement(kind)
                    .entry(Key::Group(g))
                    .ok_or(cad_words::Text::from(words::NO_SUCH_GROUP))?;
                let Entry::Group(group) = e else {
                    return Err(words::NO_SUCH_GROUP.into());
                };
                let pop = crate::docks::Popover {
                    side,
                    editing: Some(g),
                    icon: group.icon(),
                    name: group.title(kind),
                };
                drop(layout);
                self.docks.menu = false;
                self.docks.naming = None;
                self.docks.field = Some(crate::text_field::TextField::new(pop.name.clone(), true));
                self.docks.popover = Some(pop);
                Ok(())
            })(),
            "dock.group_popover" => self.group_popover(args),
            "dock.delete_group" => (|| {
                let kind = self.dock_kind_or()?;
                let g = group_arg(args)?;
                self.docks.popover = None;
                self.change_layout(kind, Op::DeleteGroup(g), true)
            })(),
            "dock.size" => (|| {
                // the sizes are the layout's, every kind's (an extension's
                // tab's left pane shares the left's too)
                let kind = self.dock_kind().unwrap_or(Kind::Part);
                let side = side_arg(args)?;
                let size = if args.get("reset").and_then(Value::as_bool) == Some(true) {
                    Some(crate::docks::bounds_in(kind, side).1)
                } else {
                    args.get("size").and_then(Value::as_f64).map(|v| v as f32)
                };
                let done = args.get("done").and_then(Value::as_bool) == Some(true)
                    || args.get("reset").and_then(Value::as_bool) == Some(true);
                if let Some(size) = size {
                    self.change_layout(kind, Op::Size(side, size), false)?;
                }
                if done {
                    self.docks.edge = None;
                    self.save_settings();
                }
                Ok(())
            })(),
            "dock.shares" => (|| {
                let kind = self.dock_kind_or()?;
                let a = panel_arg(args, "a")?;
                let b = panel_arg(args, "b")?;
                if args.get("even").and_then(Value::as_bool) == Some(true) {
                    self.docks.sash = None;
                    return self.change_layout(kind, Op::EvenShares(a, b), true);
                }
                let wa = args
                    .get("wa")
                    .and_then(Value::as_f64)
                    .ok_or(cad_words::Text::from(words::HOW_MUCH_FOR_A))?
                    as f32;
                let wb = args
                    .get("wb")
                    .and_then(Value::as_f64)
                    .ok_or(cad_words::Text::from(words::HOW_MUCH_FOR_B))?
                    as f32;
                let done = args.get("done").and_then(Value::as_bool) == Some(true);
                self.change_layout(kind, Op::Shares(vec![(a, wa), (b, wb)]), done)?;
                if done {
                    self.docks.sash = None;
                }
                Ok(())
            })(),
            "dock.fold" => (|| {
                let p = panel_arg(args, "panel")?;
                if !self.docks.folds.remove(&p) {
                    self.docks.folds.insert(p);
                }
                self.pane_gen += 1;
                Ok(())
            })(),
            "dock.group_islands" => {
                self.settings.one_island = args
                    .get("one")
                    .and_then(Value::as_bool)
                    .unwrap_or(!self.settings.one_island);
                self.pane_gen += 1;
                self.save_settings();
                Ok(())
            }
            "dock.toggle_icon_bars" => {
                let kind = self.dock_kind().unwrap_or(Kind::Part);
                let on = !self.layout().icon_bars;
                self.change_layout(kind, Op::IconBars(on), true)
            }
            "layout.menu" => {
                self.docks.menu = args
                    .get("open")
                    .and_then(Value::as_bool)
                    .unwrap_or(!self.docks.menu);
                self.docks.naming = None;
                self.docks.popover = None;
                self.docks.field = None;
                Ok(())
            }
            "layout.switch" => (|| {
                let name = args
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or(cad_words::Text::from(words::WHICH_LAYOUT))?;
                self.settings.layouts.switch(name)?;
                self.docks.menu = false;
                self.docks.naming = None;
                self.layout_changed(true);
                Ok(())
            })(),
            "layout.cad" => {
                self.settings.layouts.current = None;
                self.docks.menu = false;
                self.layout_changed(true);
                Ok(())
            }
            // {"confirm": true} puts the app's layout back as it comes,
            // {"cancel": true} closes the question; without, it asks
            "layout.reset" => (|| {
                if args.get("cancel").and_then(Value::as_bool) == Some(true) {
                    self.docks.resetting = false;
                    return Ok(());
                }
                if !self.settings.layouts.cad_changed() {
                    self.docks.resetting = false;
                    return Err(words::VOLASTRAS_LAYOUT_IS_AS_IT_COMES.into());
                }
                if args.get("confirm").and_then(Value::as_bool) != Some(true) {
                    self.docks.menu = false;
                    self.docks.naming = None;
                    self.docks.field = None;
                    self.docks.resetting = true;
                    return Ok(());
                }
                self.settings.layouts.reset_cad();
                self.docks.resetting = false;
                if self.settings.layouts.is_cad() {
                    self.layout_changed(true);
                } else {
                    self.save_settings();
                }
                self.say(words::VOLASTRAS_LAYOUT_IS_AS_IT_COMES_2, false);
                Ok(())
            })(),
            "layout.save_as" | "layout.rename" => (|| {
                let rename = id == "layout.rename";
                // from Reset's question: a copy kept first
                self.docks.resetting = false;
                if rename && self.settings.layouts.is_cad() {
                    return Err(words::VOLASTRAS_LAYOUT_CANNOT_BE_RENAMED_SAVE.into());
                }
                match args.get("name").and_then(Value::as_str) {
                    Some(name) => {
                        if rename {
                            let old = self.layout().name.clone();
                            let new = self.settings.layouts.rename(name)?;
                            self.layout_renamed(&old, Some(&new));
                        } else {
                            self.settings.layouts.save_as(name)?;
                        }
                        self.docks.naming = None;
                        self.docks.field = None;
                        self.layout_changed(true);
                    }
                    // the menu's field, to name it: a copy's name, or the
                    // layout's own, selected
                    None => {
                        self.docks.menu = true;
                        self.docks.popover = None;
                        self.docks.naming = Some(rename);
                        let text = if rename {
                            self.layout().name.clone()
                        } else {
                            self.settings.layouts.unique("My Layout", None)
                        };
                        self.docks.field = Some(crate::text_field::TextField::new(text, true));
                    }
                }
                Ok(())
            })(),
            "layout.delete" => (|| {
                let gone = self.settings.layouts.delete()?;
                self.layout_renamed(&gone, None);
                self.docks.naming = None;
                self.layout_changed(true);
                self.say(words::gone_deleted_volastras_layout_shows(&gone), false);
                Ok(())
            })(),
            _ => return None,
        };
        Some(r)
    }

    /// An icon or a tab clicked: its panel or group shows in its dock, or
    /// the dock hides if it showed it.
    fn dock_toggle(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let kind = self.dock_kind_or()?;
        let key = args
            .get("entry")
            .and_then(Value::as_str)
            .and_then(Key::parse)
            .ok_or(cad_words::Text::from(words::WHICH_PANEL_OR_GROUP))?;
        let (side, lead, panels) = {
            let layout = self.layout();
            let (side, e) = layout
                .arrangement(kind)
                .entry(key)
                .ok_or(cad_words::Text::from(words::IT_ISNT_DOCKED))?;
            (side, e.lead(), e.panels())
        };
        let showing =
            self.dock_shown(kind, side) && self.dock_open(kind, side).map(|e| e.key()) == Some(key);
        // a tab only shows its panel: hiding is the dock's own −
        let hide = showing && args.get("tab").and_then(Value::as_bool) != Some(true);
        if hide {
            self.set_dock_shown(side, false);
        } else {
            self.docks.open[side.index()] = Some(key);
            self.set_dock_shown(side, true);
            if let Some(p) = lead {
                self.ask_tab(p);
            } else if panels.contains(&PanelId::Browse) {
                // a group showing Browse: its project's list
                self.ask_tab(PanelId::Browse);
            }
        }
        self.pane_gen += 1;
        Ok(())
    }

    /// The group popover: an icon picked, Create or OK, or closed.
    fn group_popover(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(pop) = self.docks.popover.clone() else {
            return Ok(());
        };
        if args.get("close").and_then(Value::as_bool) == Some(true) {
            self.docks.popover = None;
            self.docks.field = None;
            return Ok(());
        }
        if let Some(icon) = args.get("icon").and_then(Value::as_str)
            && args.get("ok").is_none()
        {
            if let Some(p) = self.docks.popover.as_mut() {
                p.icon = icon.to_owned();
            }
            return Ok(());
        }
        let kind = self.dock_kind_or()?;
        // the name given, else the one typed
        let typed = args
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| self.docks.field.as_ref().map(|f| f.text.clone()))
            .unwrap_or_default()
            .trim()
            .to_owned();
        self.docks.field = None;
        let icon = args
            .get("icon")
            .and_then(Value::as_str)
            .map_or(pop.icon.clone(), str::to_owned);
        self.docks.popover = None;
        match pop.editing {
            Some(id) => self.change_layout(
                kind,
                Op::EditGroup {
                    id,
                    name: typed,
                    icon,
                },
                true,
            ),
            None => {
                let groups = Side::ALL
                    .iter()
                    .flat_map(|s| self.layout().arrangement(kind).side(*s).to_vec())
                    .filter(|e| matches!(e, Entry::Group(g) if !g.is_stack()))
                    .count();
                let name = if typed.is_empty() {
                    words::group_groups(&(groups + 1)).to_string()
                } else {
                    typed
                };
                self.change_layout(
                    kind,
                    Op::NewGroup {
                        side: pop.side,
                        name,
                        icon,
                    },
                    true,
                )?;
                // the new group shows, empty, saying how to fill it
                let made = self
                    .layout()
                    .arrangement(kind)
                    .side(pop.side)
                    .last()
                    .map(Entry::key);
                self.docks.open[pop.side.index()] = made;
                self.set_dock_shown(pop.side, true);
                Ok(())
            }
        }
    }
}

impl AppState {
    /// Keys while the group popover or the Layout menu is open: they take
    /// the keyboard. Typing goes into the name; Enter does what the
    /// popover's or the field's button does; Esc closes it.
    pub(crate) fn docks_key(&mut self, key: &str, ch: Option<char>, chord: &str) -> Option<bool> {
        // Reset's question: Enter resets, Esc keeps the layout as it is
        if self.docks.resetting {
            match key {
                "escape" => self.run("layout.reset", json!({ "cancel": true })),
                "enter" => self.run("layout.reset", json!({ "confirm": true })),
                _ => return Some(!chord.starts_with("cmd-")),
            }
            return Some(true);
        }
        let popover = self.docks.popover.is_some();
        if !popover && !self.docks.menu {
            return None;
        }
        match key {
            "escape" => {
                if popover {
                    self.run("dock.group_popover", json!({ "close": true }));
                } else if self.docks.naming.is_some() {
                    self.docks.naming = None;
                    self.docks.field = None;
                } else {
                    self.run("layout.menu", json!({ "open": false }));
                }
                return Some(true);
            }
            "enter" => {
                if popover {
                    self.run("dock.group_popover", json!({ "ok": true }));
                } else if let Some(rename) = self.docks.naming {
                    let name = self
                        .docks
                        .field
                        .as_ref()
                        .map(|f| f.text.clone())
                        .unwrap_or_default();
                    let id = if rename {
                        "layout.rename"
                    } else {
                        "layout.save_as"
                    };
                    self.run(id, json!({ "name": name }));
                }
                return Some(true);
            }
            _ => {}
        }
        if let Some(f) = self.docks.field.as_mut() {
            let m = crate::text_field::KeyMods::from_chord(chord);
            // ⌘ keys other than a field's own go to the keymap
            let used = f.key(key, ch, m);
            return Some(used || !m.cmd);
        }
        // the menu without a field: its keys are the keymap's
        None
    }
}

impl Key {
    /// The panels this entry holds in `a`.
    pub fn panels_in(self, a: &crate::docks::Arrangement) -> Vec<PanelId> {
        a.entry(self).map(|(_, e)| e.panels()).unwrap_or_default()
    }
}

fn panel_arg(args: &Value, name: &str) -> Result<PanelId, cad_words::Text> {
    let id = args
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| words::which_panel_name(&name))?;
    PanelId::parse(id).ok_or_else(|| words::no_panel_id(&id))
}

fn side_arg(args: &Value) -> Result<Side, cad_words::Text> {
    args.get("side")
        .and_then(Value::as_str)
        .and_then(Side::parse)
        .ok_or_else(|| words::WHICH_SIDE_LEFT_RIGHT_OR_BOTTOM.into())
}

fn group_arg(args: &Value) -> Result<u32, cad_words::Text> {
    args.get("id")
        .and_then(Value::as_u64)
        .map(|g| g as u32)
        .ok_or_else(|| words::WHICH_GROUP.into())
}

/// `"features"`, `"group:3"` or `"section:outliner"`.
fn dragged_arg(args: &Value) -> Result<Dragged, cad_words::Text> {
    let what = args
        .get("what")
        .and_then(Value::as_str)
        .ok_or(words::MOVE_WHAT)?;
    match what.strip_prefix("section:") {
        Some(p) => PanelId::parse(p)
            .map(Dragged::Section)
            .ok_or_else(|| words::no_panel_p(&p)),
        None => Key::parse(what)
            .map(Dragged::Entry)
            .ok_or_else(|| words::no_panel_or_group_what(&what)),
    }
}

fn drop_arg(args: &Value) -> Result<Drop, cad_words::Text> {
    drop_of(args.get("to").ok_or(words::MOVE_IT_WHERE)?)
}

/// `{"before": entry}`, `{"after": entry}`, `{"into": group}`,
/// `{"merge": panel}`, `{"before_section": panel}`,
/// `{"after_section": panel}`, `{"end": side}`.
pub(crate) fn drop_of(to: &Value) -> Result<Drop, cad_words::Text> {
    let key = |k: &str| {
        to.get(k)
            .and_then(Value::as_str)
            .and_then(Key::parse)
            .ok_or_else(|| words::no_panel_or_group_to_go(&k))
    };
    let panel = |k: &str| {
        to.get(k)
            .and_then(Value::as_str)
            .and_then(PanelId::parse)
            .ok_or_else(|| words::no_panel_to_go_k(&k))
    };
    if to.get("before").is_some() {
        return key("before").map(Drop::Before);
    }
    if to.get("after").is_some() {
        return key("after").map(Drop::After);
    }
    if let Some(g) = to.get("into").and_then(Value::as_u64) {
        return Ok(Drop::Into(g as u32));
    }
    if to.get("merge").is_some() {
        return panel("merge").map(Drop::Merge);
    }
    if to.get("before_section").is_some() {
        return panel("before_section").map(Drop::BeforeSection);
    }
    if to.get("after_section").is_some() {
        return panel("after_section").map(Drop::AfterSection);
    }
    if let Some(side) = to.get("end").and_then(Value::as_str).and_then(Side::parse) {
        return Ok(Drop::End(side));
    }
    Err(words::MOVE_IT_WHERE.into())
}

/// A drop as commands write it.
pub(crate) fn drop_json(to: Drop) -> Value {
    match to {
        Drop::Before(k) => json!({ "before": k.id() }),
        Drop::After(k) => json!({ "after": k.id() }),
        Drop::Into(g) => json!({ "into": g }),
        Drop::Merge(p) => json!({ "merge": p.id() }),
        Drop::BeforeSection(p) => json!({ "before_section": p.id() }),
        Drop::AfterSection(p) => json!({ "after_section": p.id() }),
        Drop::End(s) => json!({ "end": s.id() }),
    }
}

/// What is dragged as commands write it.
pub(crate) fn dragged_json(what: Dragged) -> String {
    match what {
        Dragged::Entry(k) => k.id(),
        Dragged::Section(p) => format!("section:{}", p.id()),
    }
}
