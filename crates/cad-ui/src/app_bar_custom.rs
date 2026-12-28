//! Customise Command Bar… in the app. The arrangement the bar is drawn
//! from, the tab it shows, and every change to it as a command
//! (`command_bar.*`): a drag, a menu and the palette run the same code.
//! GPUI-free; `bar_custom_views` draws it.
//!
//! Customising is a mode with OK and Cancel: each change shows at once in
//! the layout showing, OK keeps it (Settings saved), Cancel puts the
//! arrangement back as it was when customising began.

use crate::app_state::{AppState, CommandTab, FINISH_FIRST};
use crate::bar_custom::{
    self as bc, Ask, BarArrangement, Carried, Drag, Naming, OwnTab, Row, Session, TabLayout, Target,
};
use crate::bar_layout::{BarTab, Size};
use crate::drawing_panels::DrawingTab;
use cad_words::ui::app_bar_custom as words;
use serde_json::{Value, json};

/// The Commands list's height under the bar: least, default, most.
pub const LIST: (f32, f32, f32) = (150.0, 222.0, 420.0);

/// How long a dragged button is held over a tab's name before it opens.
pub const HOLD: std::time::Duration = std::time::Duration::from_millis(550);

impl AppState {
    /// The command bar as the layout showing has it.
    pub fn bar_arrangement(&self) -> &BarArrangement {
        self.settings.layouts.bar()
    }

    pub fn customising_bar(&self) -> bool {
        self.bar_session().is_some()
    }

    /// Customising, in the window showing: the others draw their bars at
    /// rest and leave its drags alone.
    pub fn bar_session(&self) -> Option<&Session> {
        self.bar_custom
            .as_ref()
            .filter(|s| s.win.is_none_or(|w| w == self.windows.current()))
    }

    /// The row of tabs the bar shows now: a part's, an assembly's, a
    /// drawing's or a sheet template's; none on the start page or an
    /// extension's tab.
    pub fn bar_row(&self) -> Option<Row> {
        if self.start_page || self.ext_tab().is_some() {
            return None;
        }
        if let Some(e) = self.drawing() {
            return Some(if e.is_template_doc() {
                Row::Template
            } else {
                Row::Drawing
            });
        }
        let d = self.active()?;
        Some(if d.assembly.is_some() {
            Row::Assembly
        } else if d.state.algo.is_some() {
            Row::Algo
        } else {
            Row::Part
        })
    }

    /// Volastra's tabs of `row` that show here now: sheet metal where the
    /// engine has it, neither it nor Sketch in
    /// Freeform.
    pub fn row_available(&self, row: Row) -> Vec<BarTab> {
        let free = self.active().is_some_and(|d| d.is_free());
        row.stock()
            .iter()
            .copied()
            .filter(|t| *t != BarTab::SheetMetal || self.kernel_sheet_metal)
            .filter(|t| !(free && matches!(t, BarTab::SheetMetal | BarTab::Sketch)))
            .collect()
    }

    /// The tabs the bar's row shows, in the user's order, hidden ones left
    /// out (while customising they are listed at its end).
    pub fn bar_row_tabs(&self) -> Vec<BarTab> {
        let Some(row) = self.bar_row() else {
            return Vec::new();
        };
        self.bar_arrangement()
            .shown_tabs(row, &self.row_available(row))
    }

    /// The row's hidden tabs.
    pub fn bar_hidden_tabs(&self) -> Vec<BarTab> {
        let Some(row) = self.bar_row() else {
            return Vec::new();
        };
        let bar = self.bar_arrangement();
        bar.row_tabs(row, &self.row_available(row))
            .into_iter()
            .filter(|t| bar.is_hidden(row, *t))
            .collect()
    }

    pub fn bar_tab_name(&self, tab: BarTab) -> String {
        self.bar_arrangement().name(tab)
    }

    /// The tab the user's own tab overrides, if one of theirs shows: it
    /// stays when a sketch opens.
    pub(crate) fn own_bar_tab(&self) -> Option<BarTab> {
        let n = self.bar_own_tab?;
        let row = self.bar_row()?;
        let t = self.bar_arrangement().own_tab(n)?;
        (t.row == row && !self.bar_arrangement().is_hidden(row, BarTab::Own(n)))
            .then_some(BarTab::Own(n))
    }

    /// The tab's layout: the user's, else Volastra's with the sizes picked
    /// before customising existed.
    pub fn tab_layout(&self, tab: BarTab) -> TabLayout {
        let bar = self.bar_arrangement();
        match tab {
            BarTab::Own(n) => bar.own_tab(n).map(|t| t.layout.clone()).unwrap_or_default(),
            t => bar.tabs.get(&*t.id()).cloned().unwrap_or_else(|| {
                TabLayout::from_entries(&crate::bar_layout::layout(t, &self.settings.command_bar))
            }),
        }
    }

    /// The tab as customising shows it and changes it: its layout, what the
    /// tab offers that the layout does not know (new in a release) in a
    /// group of its own at its end, as the bar shows them at rest.
    pub fn custom_layout(&self, tab: BarTab) -> TabLayout {
        let mut l = self.tab_layout(tab);
        if matches!(tab, BarTab::Own(_)) {
            return l;
        }
        let strays: Vec<bc::Button> = crate::command_bar::offered_all(self, tab)
            .into_iter()
            .filter_map(|(i, _)| i.command())
            .map(slot)
            .filter(|c| !l.has(c) && !l.removed.contains(*c))
            .map(|c| bc::Button {
                command: c.to_owned(),
                size: Size::Large,
            })
            .collect();
        if !strays.is_empty() {
            l.groups.push(bc::Group {
                heading: None,
                buttons: strays,
            });
        }
        l
    }

    pub(crate) fn put_tab_layout(&mut self, tab: BarTab, l: TabLayout) {
        self.set_tab_layout(tab, l);
    }

    fn set_tab_layout(&mut self, tab: BarTab, l: TabLayout) {
        self.settings.layouts.change_bar(|b| match tab {
            BarTab::Own(n) => {
                if let Some(t) = b.own_tab_mut(n) {
                    t.layout = l;
                }
            }
            t => {
                b.tabs.insert(t.id().into_owned(), l);
            }
        });
        self.bar_changed();
    }

    fn change_bar(&mut self, f: impl FnOnce(&mut BarArrangement)) {
        self.settings.layouts.change_bar(f);
        self.bar_changed();
    }

    /// After a change: drawn again; saved at once outside customising, at
    /// OK while it runs.
    fn bar_changed(&mut self) {
        self.pane_gen += 1;
        if self.bar_custom.is_none() {
            self.save_settings();
        }
    }

    /// The tab a command's `tab` names, else the one showing.
    fn custom_tab_of(&self, args: &Value) -> Result<BarTab, cad_words::Text> {
        match args.get("tab").and_then(Value::as_str) {
            Some(id) => BarTab::from_id(id).ok_or_else(|| words::no_command_bar_tab_id(&id)),
            None => self
                .bar_tab()
                .ok_or_else(|| words::NO_COMMAND_BAR_SHOWS_JUST_NOW.into()),
        }
    }

    /// Whether something open takes Enter, Esc and a right-click (a tool, a
    /// sketch): customising waits for it.
    fn bar_busy(&self) -> bool {
        self.active().is_some_and(|d| {
            d.session().is_some()
                || d.feature_tool.is_some()
                || d.assembly
                    .as_ref()
                    .is_some_and(|v| v.mate.is_some() || v.pattern.is_some())
        }) || self
            .drawing()
            .is_some_and(|e| e.tool.is_some() || e.sketch_tool.is_some())
    }

    /// `command_bar.*` of customising; `None` when `id` is not one.
    pub(crate) fn bar_custom_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "command_bar.customise" => (|| {
                if self.bar_custom.is_some() {
                    return Ok(());
                }
                if self.bar_busy() {
                    return Err(FINISH_FIRST.into());
                }
                self.menu = None;
                self.bar_pick = None;
                self.bar_custom = Some(Session {
                    before: self.bar_arrangement().clone(),
                    layout: self.settings.layouts.current.clone(),
                    sizes: self.settings.command_bar.clone(),
                    win: Some(self.windows.current()),
                    ..Default::default()
                });
                self.pane_gen += 1;
                Ok(())
            })(),
            "command_bar.done" => {
                self.commit_bar_naming();
                if self.bar_custom.take().is_some() {
                    self.menu = None;
                    self.save_settings();
                    self.pane_gen += 1;
                }
                Ok(())
            }
            "command_bar.cancel" => {
                if let Some(s) = self.bar_custom.take() {
                    self.menu = None;
                    self.settings.layouts.put_bar(s.layout.as_deref(), s.before);
                    self.settings.command_bar = s.sizes;
                    self.save_settings();
                    self.pane_gen += 1;
                }
                Ok(())
            }
            "command_bar.drag" => {
                self.bar_drag_command(args);
                Ok(())
            }
            "command_bar.drop" => self.bar_drop(),
            "command_bar.place" => (|| {
                let tab = self.custom_tab_of(args)?;
                let command = args
                    .get("command")
                    .and_then(Value::as_str)
                    .ok_or(cad_words::Text::from(words::WHICH_COMMAND))?
                    .to_owned();
                let size = args.get("size").and_then(Value::as_str).map(|s| {
                    if s == "small" {
                        Size::Small
                    } else {
                        Size::Large
                    }
                });
                let target = if let Some(at) = args.get("new_group").and_then(Value::as_u64) {
                    Some(Target::NewGroup { at: at as usize })
                } else {
                    match (
                        args.get("group").and_then(Value::as_u64),
                        args.get("index").and_then(Value::as_u64),
                    ) {
                        (Some(g), Some(i)) => Some(Target::Insert {
                            group: g as usize,
                            index: i as usize,
                        }),
                        _ => None,
                    }
                };
                let from = args
                    .get("from")
                    .and_then(Value::as_str)
                    .and_then(BarTab::from_id);
                let copy = args.get("copy").and_then(Value::as_bool) == Some(true);
                self.bar_place(tab, &command, size, target, from, copy)
            })(),
            "command_bar.remove" => (|| {
                let tab = self.custom_tab_of(args)?;
                let command = args
                    .get("command")
                    .and_then(Value::as_str)
                    .ok_or(cad_words::Text::from(words::WHICH_COMMAND))?;
                self.bar_remove(tab, command)
            })(),
            "command_bar.split_group" | "command_bar.join_groups" | "command_bar.move_group" => {
                (|| {
                    let tab = self.custom_tab_of(args)?;
                    let n = |k: &str| args.get(k).and_then(Value::as_u64).map(|v| v as usize);
                    let group = n("group").ok_or(cad_words::Text::from(words::WHICH_GROUP))?;
                    let (c, t) = match id {
                        "command_bar.split_group" => (
                            Carried::Divider,
                            Target::Split {
                                group,
                                index: n("index").ok_or(cad_words::Text::from(
                                    words::SPLIT_BEFORE_WHICH_BUTTON,
                                ))?,
                            },
                        ),
                        "command_bar.join_groups" => {
                            (Carried::Handle { after: group }, Target::Join)
                        }
                        _ => (
                            Carried::Heading { group },
                            Target::MoveGroup {
                                to: n("to")
                                    .ok_or(cad_words::Text::from(words::MOVE_THE_GROUP_WHERE))?,
                            },
                        ),
                    };
                    let l = bc::apply(&self.custom_layout(tab), &c, t)
                        .ok_or(cad_words::Text::from(words::THE_GROUP_CANNOT_GO_THERE))?;
                    self.set_tab_layout(tab, l);
                    Ok(())
                })()
            }
            // {"tab", "group", "text"}; without text, the heading typed in place
            "command_bar.set_heading" => (|| {
                let tab = self.custom_tab_of(args)?;
                let group = args
                    .get("group")
                    .and_then(Value::as_u64)
                    .ok_or(cad_words::Text::from(words::WHICH_GROUP))?
                    as usize;
                match args.get("text").and_then(Value::as_str) {
                    Some(text) => {
                        let mut l = self.custom_layout(tab);
                        let g = l
                            .groups
                            .get_mut(group)
                            .ok_or(cad_words::Text::from(words::NO_SUCH_GROUP))?;
                        let text = text.trim();
                        g.heading = (!text.is_empty()).then(|| text.to_owned());
                        self.set_tab_layout(tab, l);
                        Ok(())
                    }
                    None => {
                        let now = self
                            .custom_layout(tab)
                            .groups
                            .get(group)
                            .and_then(|g| g.heading.clone());
                        self.bar_name(Naming::Heading(tab, group), now.unwrap_or_default());
                        Ok(())
                    }
                }
            })(),
            // {"name"}: a tab of the user's own in the row showing, which then
            // shows; without a name, named in place
            "command_bar.new_tab" => (|| {
                let row = self
                    .bar_row()
                    .ok_or(cad_words::Text::from(words::OPEN_A_PART_AN_ASSEMBLY_OR))?;
                let typed = args.get("name").and_then(Value::as_str).map(str::to_owned);
                let name =
                    unique_name(self, row, typed.as_deref().unwrap_or(words::NEW_TAB.text()));
                let id = self.bar_arrangement().next_own();
                self.change_bar(|b| {
                    b.own.push(OwnTab {
                        id,
                        name: name.clone(),
                        row,
                        layout: TabLayout::default(),
                    })
                });
                self.bar_own_tab = Some(id);
                if typed.is_none() && self.bar_custom.is_some() {
                    self.bar_name(Naming::Tab(BarTab::Own(id)), name);
                }
                Ok(())
            })(),
            "command_bar.rename_tab" => (|| {
                let tab = self.custom_tab_of(args)?;
                match args.get("name").and_then(Value::as_str) {
                    Some(name) => self.bar_rename(tab, name),
                    None => {
                        if self.bar_custom.is_none() {
                            self.run("command_bar.customise", Value::Null);
                        }
                        let now = self.bar_tab_name(tab);
                        self.bar_name(Naming::Tab(tab), now);
                        Ok(())
                    }
                }
            })(),
            "command_bar.duplicate_tab" => (|| {
                let tab = self.custom_tab_of(args)?;
                let row = self
                    .bar_row()
                    .ok_or(cad_words::Text::from(words::NO_COMMAND_BAR_SHOWS_JUST_NOW))?;
                let name = unique_name(self, row, &format!("{} Copy", self.bar_tab_name(tab)));
                let layout = self.custom_layout(tab);
                let id = self.bar_arrangement().next_own();
                let mut order: Vec<String> = self.row_order(row);
                let at = order
                    .iter()
                    .position(|t| *t == *tab.id())
                    .map_or(order.len(), |i| i + 1);
                order.insert(at, BarTab::Own(id).id().into_owned());
                self.change_bar(|b| {
                    b.own.push(OwnTab {
                        id,
                        name,
                        row,
                        layout,
                    });
                    b.order.insert(row, order);
                });
                self.bar_own_tab = Some(id);
                Ok(())
            })(),
            // {"tab", "index"}: before the index'th tab of the row, hidden
            // ones counted
            "command_bar.move_tab" => (|| {
                let tab = self.custom_tab_of(args)?;
                let index = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .ok_or(cad_words::Text::from(words::WHERE_TO))?
                    as usize;
                self.bar_move_tab(tab, index)
            })(),
            "command_bar.hide_tab" => (|| {
                let tab = self.custom_tab_of(args)?;
                if matches!(tab, BarTab::Own(_)) {
                    return Err(words::YOUR_OWN_TABS_ARE_DELETED_NOT.into());
                }
                let row = self
                    .bar_row()
                    .ok_or(cad_words::Text::from(words::NO_COMMAND_BAR_SHOWS_JUST_NOW))?;
                if self.bar_row_tabs().len() <= 1 {
                    return Err(words::ONE_TAB_AT_LEAST_STAYS_SHOWN.into());
                }
                let showing = self.bar_tab() == Some(tab);
                self.change_bar(|b| {
                    b.hidden
                        .entry(row)
                        .or_default()
                        .insert(tab.id().into_owned());
                });
                if showing && let Some(first) = self.bar_row_tabs().first().copied() {
                    self.show_bar_tab(first);
                }
                Ok(())
            })(),
            "command_bar.show_tab" => (|| {
                let tab = self.custom_tab_of(args)?;
                let row = self
                    .bar_row()
                    .ok_or(cad_words::Text::from(words::NO_COMMAND_BAR_SHOWS_JUST_NOW))?;
                self.change_bar(|b| {
                    if let Some(h) = b.hidden.get_mut(&row) {
                        h.remove(&*tab.id());
                        if h.is_empty() {
                            b.hidden.remove(&row);
                        }
                    }
                });
                self.show_bar_tab(tab);
                Ok(())
            })(),
            // {"tab"} asks; {"confirm": true} deletes; {"cancel": true} keeps
            "command_bar.delete_tab" => (|| {
                let tab = self.custom_tab_of(args)?;
                let BarTab::Own(n) = tab else {
                    return Err(words::VOLASTRAS_TABS_ARE_HIDDEN_NOT_DELETED.into());
                };
                if self.ask_bar(Ask::Delete(tab), args) {
                    return Ok(());
                }
                self.change_bar(|b| {
                    b.own.retain(|t| t.id != n);
                    for o in b.order.values_mut() {
                        o.retain(|t| *t != *tab.id());
                    }
                });
                if self.bar_own_tab == Some(n) {
                    self.bar_own_tab = None;
                }
                Ok(())
            })(),
            "command_bar.list_height" => {
                let h = args
                    .get("height")
                    .and_then(Value::as_f64)
                    .map_or(LIST.1, |h| (h as f32).clamp(LIST.0, LIST.2));
                if self.settings.command_bar_list != h {
                    self.settings.command_bar_list = h;
                    self.pane_gen += 1;
                    self.save_settings();
                }
                Ok(())
            }
            // {"tab"}: the Commands list shows that tab's commands
            "command_bar.category" => {
                if let Some(s) = &mut self.bar_custom {
                    s.category = args.get("tab").and_then(Value::as_str).map(str::to_owned);
                    if matches!(s.naming, Some((Naming::Search, _))) {
                        s.naming = None;
                    }
                    s.search.clear();
                }
                Ok(())
            }
            // {"open": bool}: the list's search typed in, or not
            "command_bar.search" => {
                let open = args.get("open").and_then(Value::as_bool) != Some(false);
                if open {
                    let text = self
                        .bar_custom
                        .as_ref()
                        .map(|s| s.search.clone())
                        .unwrap_or_default();
                    self.bar_name(Naming::Search, text);
                } else if let Some(s) = &mut self.bar_custom
                    && matches!(s.naming, Some((Naming::Search, _)))
                {
                    s.naming = None;
                }
                Ok(())
            }
            _ => return None,
        };
        Some(r)
    }

    /// Reset and Delete ask first: whether this call only asked (or put the
    /// question away).
    fn ask_bar(&mut self, ask: Ask, args: &Value) -> bool {
        if args.get("cancel").and_then(Value::as_bool) == Some(true) {
            if let Some(s) = &mut self.bar_custom {
                s.ask = None;
            }
            self.bar_ask_outside = None;
            return true;
        }
        if args.get("confirm").and_then(Value::as_bool) == Some(true) {
            if let Some(s) = &mut self.bar_custom {
                s.ask = None;
            }
            self.bar_ask_outside = None;
            return false;
        }
        self.menu = None;
        match &mut self.bar_custom {
            Some(s) => s.ask = Some(ask),
            None => self.bar_ask_outside = Some(ask),
        }
        true
    }

    /// The question showing, customising or not.
    pub fn bar_ask(&self) -> Option<Ask> {
        self.bar_custom
            .as_ref()
            .and_then(|s| s.ask)
            .or(self.bar_ask_outside)
    }

    /// Reset Tab Layout…: asks, then the tab as Volastra lays it out.
    pub(crate) fn bar_reset_tab(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let tab = self.custom_tab_of(args)?;
        if matches!(tab, BarTab::Own(_)) {
            return Err(words::YOUR_OWN_TABS_HAVE_NO_LAYOUT.into());
        }
        if self.ask_bar(Ask::Reset(tab), args) {
            return Ok(());
        }
        self.bar_pick = None;
        self.settings.command_bar.remove(&*tab.id());
        // saved at once at rest, at OK while customising (`bar_changed`)
        self.change_bar(|b| {
            b.tabs.remove(&*tab.id());
            b.names.remove(&*tab.id());
        });
        Ok(())
    }

    /// The row's tabs' ids in order, hidden ones too.
    fn row_order(&self, row: Row) -> Vec<String> {
        self.bar_arrangement()
            .row_tabs(row, &self.row_available(row))
            .into_iter()
            .map(|t| t.id().into_owned())
            .collect()
    }

    fn bar_move_tab(&mut self, tab: BarTab, index: usize) -> Result<(), cad_words::Text> {
        let row = self
            .bar_row()
            .ok_or(cad_words::Text::from(words::NO_COMMAND_BAR_SHOWS_JUST_NOW))?;
        let mut order = self.row_order(row);
        let id = tab.id().into_owned();
        let from = order
            .iter()
            .position(|t| *t == id)
            .ok_or(cad_words::Text::from(words::THAT_TAB_IS_NOT_IN_THIS))?;
        order.remove(from);
        let at = if index > from { index - 1 } else { index };
        order.insert(at.min(order.len()), id);
        self.change_bar(|b| {
            b.order.insert(row, order);
        });
        Ok(())
    }

    fn bar_rename(&mut self, tab: BarTab, name: &str) -> Result<(), cad_words::Text> {
        let name = name.trim();
        if name.is_empty() {
            return Err(words::NAME_THE_TAB.into());
        }
        self.change_bar(|b| match tab {
            BarTab::Own(n) => {
                if let Some(t) = b.own_tab_mut(n) {
                    t.name = name.to_owned();
                }
            }
            t if t.name() == name => {
                b.names.remove(&*t.id());
            }
            t => {
                b.names.insert(t.id().into_owned(), name.to_owned());
            }
        });
        Ok(())
    }

    /// Shows `tab` (a command, as a click on it is).
    fn show_bar_tab(&mut self, tab: BarTab) {
        self.run("command_bar.tab", json!({ "tab": tab.id() }));
    }

    /// `command` onto `tab` at `target` (the tab's end when none), from
    /// `from`, which loses it unless `copy`.
    fn bar_place(
        &mut self,
        tab: BarTab,
        command: &str,
        size: Option<Size>,
        target: Option<Target>,
        from: Option<BarTab>,
        copy: bool,
    ) -> Result<(), cad_words::Text> {
        // Exit Isolate is Isolate's place
        let command = slot(command);
        let l = self.custom_layout(tab);
        let size = size
            .or_else(|| l.size_of(command))
            .or_else(|| from.and_then(|f| self.custom_layout(f).size_of(command)))
            .unwrap_or(Size::Large);
        let carried = Carried::Button {
            command: command.to_owned(),
            size,
            from,
        };
        let target = target.unwrap_or_else(|| {
            let b = bc::base(&l, &carried);
            match b.groups.len() {
                0 => Target::NewGroup { at: 0 },
                n => Target::Insert {
                    group: n - 1,
                    index: b.groups[n - 1].buttons.len(),
                },
            }
        });
        let after = bc::apply(&l, &carried, target)
            .ok_or(cad_words::Text::from(words::IT_CANNOT_GO_THERE))?;
        self.set_tab_layout(tab, after);
        if let Some(f) = from
            && f != tab
            && !copy
        {
            self.bar_remove(f, command)?;
        }
        Ok(())
    }

    /// `command` off `tab`; Volastra's own stays off when a release adds to
    /// the tab.
    fn bar_remove(&mut self, tab: BarTab, command: &str) -> Result<(), cad_words::Text> {
        let command = slot(command);
        let l = self.custom_layout(tab);
        let carried = Carried::Button {
            command: command.to_owned(),
            size: Size::Large,
            from: Some(tab),
        };
        let mut after = bc::apply(&l, &carried, Target::Remove)
            .ok_or_else(|| words::command_is_not_on_the_tab(&command, &self.bar_tab_name(tab)))?;
        if !matches!(tab, BarTab::Own(_)) {
            after.removed.insert(command.to_owned());
        }
        self.set_tab_layout(tab, after);
        Ok(())
    }

    /// `command_bar.drag`: `{"what": …}` starts one, `{"to": …, "copy":
    /// bool}` says where a release lands now, `{}` ends it.
    fn bar_drag_command(&mut self, args: &Value) {
        let Some(s) = self.bar_custom.as_mut() else {
            return;
        };
        if let Some(what) = args.get("what") {
            if let Some(carried) = carried_of(what) {
                s.drag = Some(Drag {
                    carried,
                    target: None,
                    copy: false,
                    over_tab: None,
                    cancelled: false,
                });
                s.hover = None;
            }
        } else if args.get("to").is_some() {
            if let Some(d) = s.drag.as_mut().filter(|d| !d.cancelled) {
                d.target = args.get("to").and_then(target_of);
                d.copy = args.get("copy").and_then(Value::as_bool) == Some(true);
            }
        } else {
            s.drag = None;
        }
        self.pane_gen += 1;
    }

    /// A release: what the drag's target says.
    fn bar_drop(&mut self) -> Result<(), cad_words::Text> {
        let Some(d) = self.bar_custom.as_mut().and_then(|s| s.drag.take()) else {
            return Ok(());
        };
        self.pane_gen += 1;
        if d.cancelled {
            return Ok(());
        }
        let Some(target) = d.target else {
            return Ok(());
        };
        let showing = self
            .bar_tab()
            .ok_or(cad_words::Text::from(words::NO_COMMAND_BAR_SHOWS_JUST_NOW))?;
        match (&d.carried, target) {
            (
                Carried::Button {
                    command,
                    size,
                    from,
                },
                Target::Insert { .. } | Target::NewGroup { .. },
            ) => self.bar_place(showing, command, Some(*size), Some(target), *from, d.copy),
            (
                Carried::Button {
                    command,
                    size,
                    from,
                },
                Target::OnTab(t),
            ) => {
                if Some(t) == *from {
                    return Ok(());
                }
                self.bar_place(t, command, Some(*size), None, *from, d.copy)
            }
            (
                Carried::Button {
                    command,
                    from: Some(f),
                    ..
                },
                Target::Remove,
            ) => self.bar_remove(*f, command),
            (Carried::Tab(t), Target::TabAt(i)) => self.bar_move_tab(*t, i),
            (c, t) => {
                let l = bc::apply(&self.custom_layout(showing), c, t)
                    .ok_or(cad_words::Text::from(words::IT_CANNOT_GO_THERE))?;
                self.set_tab_layout(showing, l);
                Ok(())
            }
        }
    }

    /// A drag gpui ended where nothing took it: released off the bar.
    pub fn bar_drag_ended(&mut self) {
        if self.bar_custom.as_ref().is_some_and(|s| s.drag.is_some()) {
            self.run("command_bar.drop", Value::Null);
        }
    }

    /// The pointer over a tab's name while a button is carried (none: over
    /// no name). Whether it changed.
    pub fn bar_drag_over_tab(&mut self, tab: Option<BarTab>) -> bool {
        let Some(d) = self.bar_custom.as_mut().and_then(|s| s.drag.as_mut()) else {
            return false;
        };
        if d.over_tab.map(|(t, _)| t) == tab {
            return false;
        }
        d.over_tab = tab.map(|t| (t, crate::clock::now()));
        true
    }

    /// A carried button held over a tab's name long enough: that tab
    /// opens, and the drag goes on there. Whether it opened.
    pub fn bar_drag_hold(&mut self) -> bool {
        let Some((t, since)) = self
            .bar_session()
            .and_then(|s| s.drag.as_ref())
            .filter(|d| !d.cancelled && matches!(d.carried, Carried::Button { .. }))
            .and_then(|d| d.over_tab)
        else {
            return false;
        };
        if since.elapsed() < HOLD || self.bar_tab() == Some(t) {
            return false;
        }
        self.show_bar_tab(t);
        if let Some(d) = self.bar_custom.as_mut().and_then(|s| s.drag.as_mut()) {
            d.target = None;
        }
        true
    }

    /// A field typed while customising, `text` in it, selected.
    fn bar_name(&mut self, what: Naming, text: String) {
        self.commit_bar_naming();
        if let Some(s) = &mut self.bar_custom {
            let select = !matches!(what, Naming::Search);
            s.naming = Some((what, crate::text_field::TextField::new(text, select)));
        }
    }

    /// The heading or tab name typed, kept; the search stays as typed.
    pub(crate) fn commit_bar_naming(&mut self) -> bool {
        let Some((what, f)) = self.bar_custom.as_mut().and_then(|s| s.naming.take()) else {
            return false;
        };
        let text = f.text.clone();
        let r = match what {
            Naming::Heading(tab, group) => self.bar_custom_command(
                "command_bar.set_heading",
                &json!({ "tab": tab.id(), "group": group, "text": text }),
            ),
            Naming::Tab(tab) => Some(self.bar_rename(tab, &text)),
            Naming::Search => {
                if let Some(s) = &mut self.bar_custom {
                    s.search = text;
                }
                None
            }
        };
        if let Some(Err(e)) = r {
            self.say(e, true);
        }
        true
    }

    /// A press while customising, before it reaches what is under it: a
    /// press outside the typed field keeps what was typed. Whether the
    /// press was spent.
    pub(crate) fn bar_custom_press(&mut self, x: f32, y: f32) -> Option<bool> {
        let s = self.bar_session()?;
        let (what, _) = s.naming.as_ref()?;
        let inside = s
            .field_box
            .get()
            .is_some_and(|b| x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3]);
        if inside {
            return Some(false);
        }
        if matches!(what, Naming::Search) {
            // the search stays as typed; the field lets go of the keys
            if let Some((_, f)) = self.bar_custom.as_mut().and_then(|s| s.naming.take()) {
                if let Some(s) = &mut self.bar_custom {
                    s.search = f.text;
                }
            }
            return Some(false);
        }
        Some(self.commit_bar_naming())
    }

    /// Keys while customising: they take the keyboard, so nothing starts.
    /// Enter is OK and Esc Cancel; with a question asked they answer it,
    /// while a field is typed in they are its, and mid-drag Esc puts the
    /// carried thing back.
    pub(crate) fn bar_custom_key(
        &mut self,
        key: &str,
        ch: Option<char>,
        chord: &str,
    ) -> Option<bool> {
        if self.bar_session().is_none() {
            // Reset's question at rest
            let ask = self.bar_ask_outside?;
            let confirm = match key {
                "escape" => false,
                "enter" => true,
                _ => return Some(!chord.starts_with("cmd-")),
            };
            self.answer_bar_ask(ask, confirm);
            return Some(true);
        }
        // no bar shows (the start page): the keys are the page's
        self.bar_row()?;
        let s = self.bar_custom.as_mut()?;
        if let Some(ask) = s.ask {
            let confirm = match key {
                "escape" => false,
                "enter" => true,
                _ => return Some(!chord.starts_with("cmd-")),
            };
            self.answer_bar_ask(ask, confirm);
            return Some(true);
        }
        if key == "escape"
            && let Some(d) = s.drag.as_mut()
        {
            d.cancelled = true;
            d.target = None;
            self.pane_gen += 1;
            return Some(true);
        }
        if let Some((what, f)) = s.naming.as_mut() {
            match key {
                "enter" => {
                    self.commit_bar_naming();
                    return Some(true);
                }
                "escape" => {
                    let search = matches!(what, Naming::Search);
                    if search {
                        f.replace_all("", false);
                    }
                    let typed = s.naming.take().map(|(_, f)| f.text).unwrap_or_default();
                    if search {
                        s.search = typed;
                    }
                    self.pane_gen += 1;
                    return Some(true);
                }
                _ => {
                    let m = crate::text_field::KeyMods::from_chord(chord);
                    let used = f.key(key, ch, m);
                    if matches!(what, Naming::Search) {
                        s.search = f.text.clone();
                    }
                    if used || !m.cmd {
                        return Some(true);
                    }
                }
            }
        }
        match key {
            "enter" => {
                self.run("command_bar.done", Value::Null);
                Some(true)
            }
            "escape" => {
                self.run("command_bar.cancel", Value::Null);
                Some(true)
            }
            // Quit and Close still go; nothing else reaches the document
            _ => Some(
                self.overlay_cmd_key(chord, &[], |s| {
                    s.run("command_bar.done", Value::Null);
                }) || !chord.starts_with("cmd-"),
            ),
        }
    }

    fn answer_bar_ask(&mut self, ask: Ask, confirm: bool) {
        let (id, tab) = match ask {
            Ask::Reset(t) => ("command_bar.reset_tab", t),
            Ask::Delete(t) => ("command_bar.delete_tab", t),
        };
        let key = if confirm { "confirm" } else { "cancel" };
        self.run(id, json!({ "tab": tab.id(), key: true }));
    }

    /// A tab's ⋯ menu (and its right-click menu while customising): Rename
    /// Tab and Duplicate Tab; Reset Tab Layout… and Hide Tab for
    /// Volastra's, Delete Tab… for the user's own.
    pub fn open_bar_tab_menu(&mut self, tab: BarTab, at: (f32, f32)) {
        use crate::menus::{MenuEntry, MenuItem};
        let a = json!({ "tab": tab.id() });
        let mut entries: Vec<MenuEntry> = vec![
            MenuItem::new(
                words::RENAME_TAB.text(),
                "edit",
                "command_bar.rename_tab",
                a.clone(),
            )
            .into(),
            MenuItem::new(
                words::DUPLICATE_TAB.text(),
                "copy",
                "command_bar.duplicate_tab",
                a.clone(),
            )
            .into(),
            MenuEntry::Separator,
        ];
        if matches!(tab, BarTab::Own(_)) {
            entries.push(
                MenuItem::new(
                    words::DELETE_TAB.text(),
                    "trash",
                    "command_bar.delete_tab",
                    a,
                )
                .danger()
                .into(),
            );
        } else {
            entries.push(
                MenuItem::new(
                    words::RESET_TAB_LAYOUT.text(),
                    "undo",
                    "command_bar.reset_tab",
                    a.clone(),
                )
                .into(),
            );
            entries.push(
                MenuItem::new(words::HIDE_TAB.text(), "eye", "command_bar.hide_tab", a).into(),
            );
        }
        self.menu = Some(crate::menus::OpenMenu::new(at, entries));
    }

    /// The tab row's own right-click menu at rest: Customise Command Bar….
    pub fn open_bar_row_menu(&mut self, at: (f32, f32)) {
        use crate::menus::MenuItem;
        self.menu = Some(crate::menus::OpenMenu::new(
            at,
            vec![
                MenuItem::new(
                    words::CUSTOMISE_COMMAND_BAR.text(),
                    "edit",
                    "command_bar.customise",
                    Value::Null,
                )
                .into(),
            ],
        ));
    }
}

impl AppState {
    /// The tab showing as customising draws it: as a release where the
    /// pointer is would leave it.
    pub fn shown_layout(&self) -> Option<TabLayout> {
        let tab = self.bar_tab()?;
        let l = self.custom_layout(tab);
        let Some(d) = self
            .bar_custom
            .as_ref()
            .and_then(|s| s.drag.as_ref())
            .filter(|d| !d.cancelled)
        else {
            return Some(l);
        };
        Some(match (&d.carried, d.target) {
            (
                c,
                Some(
                    t @ (Target::Insert { .. }
                    | Target::NewGroup { .. }
                    | Target::Split { .. }
                    | Target::Join
                    | Target::MoveGroup { .. }),
                ),
            ) => bc::apply(&l, c, t).unwrap_or(l),
            // copied onto another tab (⌥): it stays here too
            (
                c @ Carried::Button { from: Some(f), .. },
                Some(Target::Remove | Target::OnTab(_)),
            ) if *f == tab && !(d.copy && matches!(d.target, Some(Target::OnTab(_)))) => {
                bc::base(&l, c)
            }
            _ => l,
        })
    }

    /// The tab showing's groups as the bar draws them.
    fn layout_items(
        &self,
        l: &TabLayout,
        cat: &[(crate::bar_layout::Item, bool)],
    ) -> Vec<Vec<crate::bar_layout::Item>> {
        l.groups
            .iter()
            .map(|g| {
                g.buttons
                    .iter()
                    .map(|b| crate::command_bar::item_for(self, cat, &b.command, b.size))
                    .collect()
            })
            .collect()
    }

    /// The pointer at `(x, y)` (window pixels) mid-drag, the tools drawn in
    /// `tools` (their box, window pixels): where a release would land now.
    /// Whether that changed.
    pub fn bar_plan_at(&mut self, x: f32, y: f32, tools: [f32; 4], alt: bool) -> bool {
        let Some(s) = self.bar_session() else {
            return false;
        };
        let Some(d) = s.drag.as_ref().filter(|d| !d.cancelled) else {
            return false;
        };
        let carried = d.carried.clone();
        let inside = |r: &[f32; 4], m: f32| {
            x >= r[0] - m && y >= r[1] - m && x <= r[0] + r[2] + m && y <= r[1] + r[3] + m
        };
        let over_tab = s
            .tab_boxes
            .borrow()
            .iter()
            .find(|(_, r)| inside(r, 0.0))
            .map(|(t, _)| *t);
        let in_row = s.row_box.get().is_some_and(|r| inside(&r, 4.0));
        let scroll = s.scroll;
        let target = if let Carried::Tab(_) = carried {
            in_row
                .then(|| self.tab_slot_at(x))
                .flatten()
                .map(Target::TabAt)
        } else if let Some(t) = over_tab.filter(|_| matches!(carried, Carried::Button { .. })) {
            // over the name of the tab it came from: it goes back
            match &carried {
                Carried::Button { from: Some(f), .. } if *f == t => None,
                _ => Some(Target::OnTab(t)),
            }
        } else if in_row {
            None
        } else if inside(&tools, 10.0) {
            let Some(tab) = self.bar_tab() else {
                return false;
            };
            let cat = crate::command_bar::catalogue(self);
            let l = self.custom_layout(tab);
            let m = crate::bar_layout::Metrics::current();
            let shown_l = self.shown_layout().unwrap_or_else(|| l.clone());
            let shown = bc::geom(&self.layout_items(&shown_l, &cat), &m);
            let shown_target = self
                .bar_custom
                .as_ref()
                .and_then(|s| s.drag.as_ref())
                .and_then(|d| d.target);
            let items = |l: &TabLayout| self.layout_items(l, &cat);
            bc::plan(
                &l,
                &carried,
                (x - tools[0] + scroll, y - tools[1]),
                &shown,
                shown_target,
                &items,
                &m,
            )
        } else {
            match carried {
                Carried::Button { from: Some(_), .. } => Some(Target::Remove),
                Carried::Handle { .. } => Some(Target::Join),
                _ => None,
            }
        };
        let over_changed = self.bar_drag_over_tab(match target {
            Some(Target::OnTab(t)) => Some(t),
            _ => None,
        });
        let Some(d) = self.bar_custom.as_ref().and_then(|s| s.drag.as_ref()) else {
            return false;
        };
        if d.target == target && d.copy == alt {
            return over_changed;
        }
        self.run(
            "command_bar.drag",
            json!({ "to": target_json(target), "copy": alt }),
        );
        true
    }

    /// The status bar while customising: what a release does now, else
    /// what can be done.
    pub(crate) fn bar_custom_hint(&self) -> Option<String> {
        let s = self.bar_custom.as_ref()?;
        if s.ask.is_some() {
            return Some(words::ENTER_CONFIRMS_ESC_CANCELS.text().into());
        }
        if let Some((n, _)) = &s.naming {
            return Some(match n {
                Naming::Search => words::TYPE_TO_SEARCH_THE_COMMANDS_ESC.text().into(),
                _ => words::TYPE_A_NAME_ENTER_KEEPS_IT.text().into(),
            });
        }
        let Some(d) = s.drag.as_ref() else {
            return Some(words::DRAG_BUTTONS_ALONG_THE_BAR_ONTO.text().into());
        };
        if d.cancelled {
            return Some(words::RELEASE_TO_PUT_IT_BACK.text().into());
        }
        let tab_name = |t: BarTab| self.bar_tab_name(t);
        Some(match (&d.carried, d.target) {
            (_, None) => words::RELEASE_HERE_TO_PUT_IT_BACK.text().into(),
            (Carried::Button { .. }, Some(Target::Insert { .. })) => {
                words::RELEASE_TO_PUT_IT_HERE.text().into()
            }
            (Carried::Button { .. }, Some(Target::NewGroup { .. })) => {
                words::RELEASE_TO_START_A_GROUP_WITH.text().into()
            }
            (Carried::Button { from, .. }, Some(Target::Remove)) => match from {
                Some(f) if Some(*f) != self.bar_tab() => {
                    words::release_to_remove_it_from_tab(&tab_name(*f)).to_string()
                }
                _ => words::RELEASE_TO_REMOVE_IT_FROM_THIS.text().into(),
            },
            (Carried::Button { .. }, Some(Target::OnTab(t))) => {
                if d.copy {
                    words::release_to_copy_it_to_the(&tab_name(t)).to_string()
                } else {
                    words::release_to_move_it_to_the(&tab_name(t)).to_string()
                }
            }
            (_, Some(Target::Split { .. })) => words::RELEASE_TO_SPLIT_THE_GROUP_HERE.text().into(),
            (_, Some(Target::Join)) => words::RELEASE_TO_JOIN_THE_TWO_GROUPS.text().into(),
            (_, Some(Target::MoveGroup { .. })) => {
                words::RELEASE_TO_MOVE_THE_GROUP_HERE.text().into()
            }
            (_, Some(Target::TabAt(_))) => words::RELEASE_TO_MOVE_THE_TAB_HERE.text().into(),
            _ => words::RELEASE_HERE_TO_PUT_IT_BACK.text().into(),
        })
    }

    /// Where a tab dragged along the row would go with the pointer at `x`:
    /// before the first shown tab whose middle is right of it, counted in
    /// the row's order with the hidden.
    fn tab_slot_at(&self, x: f32) -> Option<usize> {
        let row = self.bar_row()?;
        let order = self.row_order(row);
        let s = self.bar_custom.as_ref()?;
        let boxes = s.tab_boxes.borrow();
        let index_of = |t: BarTab| order.iter().position(|o| *o == *t.id());
        for (t, r) in boxes.iter() {
            if x < r[0] + r[2] / 2.0 {
                return index_of(*t);
            }
        }
        boxes.last().and_then(|(t, _)| index_of(*t)).map(|i| i + 1)
    }
}

/// `name`, or `name 2`, `name 3`… so no two of the row's tabs share one.
fn unique_name(s: &AppState, row: Row, name: &str) -> String {
    let bar = s.bar_arrangement();
    let taken: Vec<String> = bar
        .row_tabs(row, &s.row_available(row))
        .into_iter()
        .map(|t| bar.name(t))
        .collect();
    if !taken.iter().any(|t| t == name) {
        return name.to_owned();
    }
    (2..)
        .map(|k| format!("{name} {k}"))
        .find(|n| !taken.contains(n))
        .unwrap_or_else(|| name.to_owned())
}

/// The layout's name for a button whose command changes with the state
/// (`bar_layout::slot`'s).
pub(crate) fn slot(command: &str) -> &str {
    match command {
        "assembly.exit_isolate" => "assembly.isolate",
        c => c,
    }
}

/// A part's tab for one of Volastra's bar tabs.
pub(crate) fn command_tab_of(tab: BarTab) -> Option<CommandTab> {
    Some(match tab {
        BarTab::Solids => CommandTab::Solids,
        BarTab::Surfaces => CommandTab::Surfaces,
        BarTab::SheetMetal => CommandTab::SheetMetal,
        BarTab::Sketch => CommandTab::Sketch,
        BarTab::View => CommandTab::View,
        BarTab::Evaluate | BarTab::AssemblyEvaluate => CommandTab::Evaluate,
        BarTab::Assembly => CommandTab::Assembly,
        BarTab::Script => CommandTab::Script,
        _ => return None,
    })
}

/// A drawing's tab for one of Volastra's bar tabs.
pub(crate) fn drawing_tab_of(tab: BarTab) -> Option<DrawingTab> {
    Some(match tab {
        BarTab::DrawingViews => DrawingTab::Views,
        BarTab::DrawingAnnotate | BarTab::TemplateAnnotate => DrawingTab::Annotate,
        BarTab::DrawingSheet | BarTab::TemplateSheet => DrawingTab::Sheet,
        BarTab::DrawingView => DrawingTab::View,
        _ => return None,
    })
}

// ------------------------------------------------------------- arguments

pub fn carried_json(c: &Carried) -> Value {
    match c {
        Carried::Button {
            command,
            size,
            from,
        } => json!({
            "button": command,
            "size": if *size == Size::Small { "small" } else { "large" },
            "from": from.map(|t| t.id().into_owned()),
        }),
        Carried::Handle { after } => json!({ "handle": after }),
        Carried::Divider => json!({ "divider": true }),
        Carried::Heading { group } => json!({ "heading": group }),
        Carried::Tab(t) => json!({ "tab": t.id() }),
    }
}

fn carried_of(v: &Value) -> Option<Carried> {
    let n = |k: &str| v.get(k).and_then(Value::as_u64).map(|n| n as usize);
    if let Some(command) = v.get("button").and_then(Value::as_str) {
        return Some(Carried::Button {
            command: command.to_owned(),
            size: if v.get("size").and_then(Value::as_str) == Some("small") {
                Size::Small
            } else {
                Size::Large
            },
            from: v
                .get("from")
                .and_then(Value::as_str)
                .and_then(BarTab::from_id),
        });
    }
    if let Some(after) = n("handle") {
        return Some(Carried::Handle { after });
    }
    if v.get("divider").is_some() {
        return Some(Carried::Divider);
    }
    if let Some(group) = n("heading") {
        return Some(Carried::Heading { group });
    }
    v.get("tab")
        .and_then(Value::as_str)
        .and_then(BarTab::from_id)
        .map(Carried::Tab)
}

pub fn target_json(t: Option<Target>) -> Value {
    let Some(t) = t else {
        return Value::Null;
    };
    match t {
        Target::Insert { group, index } => json!({ "insert": [group, index] }),
        Target::NewGroup { at } => json!({ "new_group": at }),
        Target::Split { group, index } => json!({ "split": [group, index] }),
        Target::Join => json!({ "join": true }),
        Target::MoveGroup { to } => json!({ "move_group": to }),
        Target::Remove => json!({ "remove": true }),
        Target::OnTab(tab) => json!({ "on_tab": tab.id() }),
        Target::TabAt(i) => json!({ "tab_at": i }),
    }
}

fn target_of(v: &Value) -> Option<Target> {
    let pair = |k: &str| {
        let a = v.get(k)?.as_array()?;
        Some((a.first()?.as_u64()? as usize, a.get(1)?.as_u64()? as usize))
    };
    let n = |k: &str| v.get(k).and_then(Value::as_u64).map(|n| n as usize);
    if let Some((group, index)) = pair("insert") {
        return Some(Target::Insert { group, index });
    }
    if let Some((group, index)) = pair("split") {
        return Some(Target::Split { group, index });
    }
    if let Some(at) = n("new_group") {
        return Some(Target::NewGroup { at });
    }
    if let Some(to) = n("move_group") {
        return Some(Target::MoveGroup { to });
    }
    if let Some(i) = n("tab_at") {
        return Some(Target::TabAt(i));
    }
    if v.get("join").is_some() {
        return Some(Target::Join);
    }
    if v.get("remove").is_some() {
        return Some(Target::Remove);
    }
    v.get("on_tab")
        .and_then(Value::as_str)
        .and_then(BarTab::from_id)
        .map(Target::OnTab)
}
