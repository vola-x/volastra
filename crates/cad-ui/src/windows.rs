//! Windows: a tab pulled out of
//! the strip is a window of its own, with its own feature tree, command
//! bar and view, as a browser's tabs are; dropped on another window's strip
//! it joins that window there, and along its own strip it moves between
//! the others. The first window is the primary: it opens with the app,
//! closing it quits, and it shows the Start page when it has no tab left.
//! Another window closes with its tabs, as a browser's does, asking first
//! about what is unsaved, and closes by itself once its last tab leaves.
//!
//! One state serves every window. Each window keeps which of its tabs
//! shows and its own chrome (the status line, a menu or the palette open,
//! a dialog of its own, a pane's edge being dragged): a [`WindowView`].
//! The window whose event or frame is under way is the current one, and
//! its view *is* the state's own fields (`active_document`, `status`,
//! `menu`, …), so the code reading them (`AppState::active` and a thousand
//! more) needs nothing of windows: entering another window
//! ([`AppState::enter_window`]) puts the current one's view away and takes
//! the other's out. A window enters as it draws and before anything inside
//! it hears an event (`shell`), and a kernel reply is taken in the window
//! its job was asked from, or the one its part is in now
//! (`app_state::KernelWorker`).
//!
//! A tab is in exactly one window. A part's camera, selection and tool are
//! the part's, so they go where it goes.
//!
//! No GPUI here: what a window does on screen (open, close, come to the
//! front, follow a tab dragged out, fade over a strip it would join) is a
//! [`WinRequest`] the shell carries out.

use crate::app_state::{AppState, CommandTab, PageTab};
use crate::drawing_edit::DrawingId;
use cad_core::ids::DocId;
use cad_words::ui::windows as words;
use serde_json::Value;
use std::time::Instant;

/// A window, by the number it was opened with; the primary is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WinId(pub u32);

impl WinId {
    pub const PRIMARY: WinId = WinId(0);

    pub fn is_primary(self) -> bool {
        self == Self::PRIMARY
    }
}

/// A tab in a window's strip, by what it shows. The Start page is no tab
/// of these: any window may show it, its tab there only while it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabKey {
    Part(DocId),
    Drawing(DrawingId),
    /// An extension's tab, by its session.
    Ext(u64),
    /// The PDM's tab and the organisation's.
    Pdm,
    Org,
    /// The Library's, with the PDM off.
    Library,
}

impl TabKey {
    /// As a command names it: `part:3`, `drawing:1`, `ext:2`, `pdm`,
    /// `org` (the part's and the drawing's by id, never by place).
    pub fn word(self) -> String {
        match self {
            TabKey::Part(d) => format!("part:{}", d.0),
            TabKey::Drawing(d) => format!("drawing:{}", d.0),
            TabKey::Ext(s) => format!("ext:{s}"),
            TabKey::Pdm => "pdm".into(),
            TabKey::Org => "org".into(),
            TabKey::Library => "library".into(),
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "pdm" => return Some(TabKey::Pdm),
            "org" => return Some(TabKey::Org),
            "library" => return Some(TabKey::Library),
            _ => {}
        }
        let (kind, n) = word.split_once(':')?;
        match kind {
            "part" => n.parse().ok().map(|n| TabKey::Part(DocId(n))),
            "drawing" => n.parse().ok().map(|n| TabKey::Drawing(DrawingId(n))),
            "ext" => n.parse().ok().map(TabKey::Ext),
            _ => None,
        }
    }

    /// The PDM's tabs and the Library's, which new parts' tabs go
    /// before.
    fn page(self) -> bool {
        matches!(self, TabKey::Pdm | TabKey::Org | TabKey::Library)
    }
}

/// What was said where nobody sees it ([`AppState::apart`]).
#[derive(Debug, Default)]
pub(crate) struct Apart {
    /// The status line's message, and whether it is an error.
    pub said: Option<(cad_words::Text, bool)>,
    /// The engine's own words behind it.
    pub detail: Option<String>,
    /// A question was raised, which nobody was there to answer.
    pub asked: bool,
}

/// What a window keeps of its own while another is current: the state's
/// fields of the same names, which tab shows by id rather than by place
/// (parts and drawings close meanwhile).
#[derive(Default)]
pub(crate) struct WindowView {
    doc: Option<DocId>,
    drawing: Option<DrawingId>,
    ext: Option<u64>,
    start_page: bool,
    page_tab: PageTab,
    status: Option<(cad_words::Text, bool)>,
    status_detail: Option<(cad_words::Text, String)>,
    status_details_open: bool,
    status_until: Option<Instant>,
    sticky_status: bool,
    show_tree: bool,
    show_properties: bool,
    show_report: bool,
    pane_drag: Option<(f32, f32)>,
    panel_drag: Option<(crate::settings::ToolPanel, f32, f32)>,
    right_drag: Option<(f32, f32)>,
    report_drag: Option<(f32, f32)>,
    merge_drag: Option<(f32, f32)>,
    look_drag: Option<(f32, f32)>,
    list_drag: Option<(f32, f32)>,
    right_click_spent: bool,
    menu: Option<crate::menus::OpenMenu>,
    bar_pick: Option<crate::bar_layout::Size>,
    command_tab: Option<CommandTab>,
    /// The user's own command bar tab showing.
    bar_own_tab: Option<u16>,
    delete_question: Option<crate::app_state::delete::DeleteQuestion>,
    discard_question: Option<DocId>,
    convert_question: Option<DocId>,
    new_drawing: Option<crate::drawing_state::NewDrawing>,
    look_question: Option<crate::part_state::LookDeleteQuestion>,
    palette: Option<crate::palette::Palette>,
    /// Choose Theme…'s list, in the window it opened in.
    theme_picker: Option<crate::theme_picker::ThemePicker>,
    settings_view: Option<crate::settings::SettingsView>,
    canvas_size: (f64, f64),
    dock_hover: Option<gpui::SharedString>,
    drawing_tab: Option<crate::drawing_panels::DrawingTab>,
    tool_clock_shown: (Option<u64>, bool, bool),
    /// Its docks (what each side shows, folds, the bottom dock shown) and
    /// the layout it shows, by name (`settings.layouts.current`'s while it
    /// is current): each window shows a layout of its own. Settings keep the one last chosen.
    docks: crate::docks::View,
    layout: Option<String>,
}

/// One window.
pub struct Win {
    pub id: WinId,
    /// Its tabs, in the strip's order (the Start page's after them while
    /// it shows).
    pub tabs: Vec<TabKey>,
    /// Its view while another window is current; `None` while it is the
    /// current one, whose view is the state's own fields.
    view: Option<Box<WindowView>>,
    /// The tab it showed when last settled and where it stood in `tabs`:
    /// what shows next when that one goes is the tab now in its place.
    shown: Option<(TabKey, usize)>,
    /// Closing (`window.close`): its tabs close one after another, each
    /// unsaved one asking first; a question cancelled stops it.
    pub closing: bool,
    /// Its tabs most recently shown first: the order Ctrl+Tab goes
    /// through them ([`TabCycle`]).
    recent: Vec<TabKey>,
}

/// Ctrl+Tab's walk through a window's tabs, most recently shown first: the first Tab goes to the tab shown
/// before, and with Ctrl held each Tab after it goes on to the one shown
/// before that, Shift going back; releasing Ctrl ends the walk on the tab
/// showing. The first step is a toggle, so the tab it goes to is the one
/// shown before whichever the walk ends on: from B (A shown before it,
/// then C, D), Ctrl+Tab Tab Tab shows A, C, then D, and Ctrl+Tab from D
/// goes back to A.
#[derive(Clone, Debug)]
pub struct TabCycle {
    win: WinId,
    /// The window's tabs as the walk began, most recently shown first:
    /// the one it began on (if one of them showed), then the one shown
    /// before it, and so on.
    order: Vec<TabKey>,
    /// Where in `order` the walk is.
    at: usize,
}

/// What the shell is asked to do with a window on screen.
#[derive(Clone, Debug, PartialEq)]
pub enum WinRequest {
    /// A new window, `at` its top left on the screen (points), else
    /// beside the one it came from; `size` as that one's.
    Open {
        id: WinId,
        at: Option<(f32, f32)>,
        size: Option<(f32, f32)>,
    },
    Close(WinId),
    /// To the front, taking the keyboard.
    Activate(WinId),
    /// To the front with the token the desktop gave another start of the app
    /// to come forward with (`single_instance`; Wayland lets a window raise
    /// itself only so).
    ActivateWith {
        id: WinId,
        token: String,
    },
    /// Its top left to `at` on the screen (a tab dragged out carries its
    /// window).
    MoveTo {
        id: WinId,
        at: (f32, f32),
    },
    /// How opaque it is: faint while the tab it carries would drop into
    /// another window's strip.
    Fade {
        id: WinId,
        alpha: f32,
    },
}

/// Every window, which one is current, and what the shell is to do.
pub struct Windows {
    /// In the order they opened; the first is the primary.
    pub list: Vec<Win>,
    current: WinId,
    next: u32,
    /// The window last used (a click or a key in it): where an app-wide
    /// dialog and the toasts show.
    pub front: WinId,
    pub requests: Vec<WinRequest>,
    /// A tab being dragged (`tab_drag`), from press to release.
    pub drag: Option<crate::tab_drag::TabDrag>,
    /// Each window's strip as it last drew it (`shell`): where its tabs
    /// are, for a drag.
    pub strips: std::cell::RefCell<std::collections::HashMap<WinId, crate::tab_drag::Strip>>,
    /// The windows front to back as last used: which is over which, for
    /// a dragged tab.
    pub z: Vec<WinId>,
    /// Each window's size as it last drew (points): a window a tab is
    /// pulled out into is as large as the one it came from.
    pub sizes: std::cell::RefCell<std::collections::HashMap<WinId, (f32, f32)>>,
    /// The window the app-wide dialogs show in while one is open (the
    /// one last used when it opened); `None` while none is.
    pub dialogs_in: std::cell::Cell<Option<WinId>>,
    /// Ctrl+Tab's walk, while Ctrl is held.
    pub cycle: Option<TabCycle>,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            list: vec![Win {
                id: WinId::PRIMARY,
                tabs: vec![],
                view: None,
                shown: None,
                closing: false,
                recent: vec![],
            }],
            current: WinId::PRIMARY,
            next: 1,
            front: WinId::PRIMARY,
            requests: vec![],
            drag: None,
            strips: Default::default(),
            z: vec![WinId::PRIMARY],
            sizes: Default::default(),
            dialogs_in: Default::default(),
            cycle: None,
        }
    }
}

impl Windows {
    /// The window whose event or frame is under way.
    pub fn current(&self) -> WinId {
        self.current
    }

    pub fn get(&self, id: WinId) -> Option<&Win> {
        self.list.iter().find(|w| w.id == id)
    }

    fn get_mut(&mut self, id: WinId) -> Option<&mut Win> {
        self.list.iter_mut().find(|w| w.id == id)
    }

    pub fn ids(&self) -> Vec<WinId> {
        self.list.iter().map(|w| w.id).collect()
    }

    /// More than the primary is open.
    pub fn many(&self) -> bool {
        self.list.len() > 1
    }

    /// A question about a tab answered Cancel: no window goes on
    /// closing, or the next tick would ask it again.
    pub fn stop_closing(&mut self) {
        for w in &mut self.list {
            w.closing = false;
        }
    }

    /// The window a tab is in.
    pub fn of(&self, tab: TabKey) -> Option<WinId> {
        self.list
            .iter()
            .find(|w| w.tabs.contains(&tab))
            .map(|w| w.id)
    }

    /// A window's tabs in its strip's order.
    pub fn tabs(&self, id: WinId) -> &[TabKey] {
        self.get(id).map_or(&[], |w| &w.tabs)
    }

    /// Its number as a person reads it: "Window 2".
    pub fn title(&self, id: WinId) -> String {
        let n = self.list.iter().position(|w| w.id == id).unwrap_or(0) + 1;
        words::window_n(&n).to_string()
    }

    /// Parts' ids changed (`recovery`, a part moved to another engine):
    /// their tabs and the windows showing them follow.
    pub fn remap(&mut self, to: &dyn Fn(DocId) -> DocId) {
        for w in &mut self.list {
            for t in &mut w.tabs {
                if let TabKey::Part(d) = t {
                    *d = to(*d);
                }
            }
            if let Some((TabKey::Part(d), _)) = &mut w.shown {
                *d = to(*d);
            }
            if let Some(v) = &mut w.view {
                v.doc = v.doc.map(to);
            }
            for t in &mut w.recent {
                if let TabKey::Part(d) = t {
                    *d = to(*d);
                }
            }
        }
        for t in self.cycle.iter_mut().flat_map(|c| c.order.iter_mut()) {
            if let TabKey::Part(d) = t {
                *d = to(*d);
            }
        }
    }

    /// Takes `tab` out of whichever strip has it.
    fn take(&mut self, tab: TabKey) {
        for w in &mut self.list {
            w.tabs.retain(|t| *t != tab);
        }
    }

    /// Puts `tab` into `to`'s strip at `index` (its end past the last),
    /// out of wherever it was.
    fn put(&mut self, tab: TabKey, to: WinId, index: usize) {
        self.take(tab);
        if let Some(w) = self.get_mut(to) {
            let i = index.min(w.tabs.len());
            w.tabs.insert(i, tab);
        }
    }
}

/// A tab in an argument: `{"tab": "part:3"}`.
/// A window's tabs for Ctrl+Tab's walk, most recently shown first: the
/// one showing (if one of `tabs` does), those shown before it as `recent`
/// has them, then the rest in the strip's order from the one showing on.
fn recent_order(recent: &[TabKey], tabs: &[TabKey], shows: Option<TabKey>) -> Vec<TabKey> {
    let mut order: Vec<TabKey> = shows.into_iter().collect();
    for t in recent {
        if tabs.contains(t) && !order.contains(t) {
            order.push(*t);
        }
    }
    let from = shows
        .and_then(|s| tabs.iter().position(|t| *t == s))
        .map_or(0, |i| i + 1);
    for i in 0..tabs.len() {
        let t = tabs[(from + i) % tabs.len()];
        if !order.contains(&t) {
            order.push(t);
        }
    }
    order
}

pub fn tab_arg(args: &Value) -> Option<TabKey> {
    args.get("tab")
        .and_then(Value::as_str)
        .and_then(TabKey::parse)
}

fn win_arg(args: &Value) -> Option<WinId> {
    args.get("window")
        .and_then(Value::as_u64)
        .map(|n| WinId(n as u32))
}

impl AppState {
    /// Makes `id` the current window: its view the state's fields, the one
    /// current until now put away. Nothing for the current window or one
    /// that is not open.
    pub fn enter_window(&mut self, id: WinId) {
        if id == self.windows.current || self.windows.get(id).is_none() {
            return;
        }
        let mut away = Box::<WindowView>::default();
        self.swap_view(&mut away);
        let current = self.windows.current;
        if let Some(w) = self.windows.get_mut(current) {
            w.view = Some(away);
        }
        let mut back = self
            .windows
            .get_mut(id)
            .and_then(|w| w.view.take())
            .unwrap_or_else(|| Box::new(self.fresh_view()));
        self.windows.current = id;
        self.worker.window = id;
        self.swap_view(&mut back);
        // what is asked now is the entered window's, on its part's lane
        self.worker.lane = self.hold_lane();
    }

    /// Enters `id` for a click or a key in it: it is also the one last used.
    pub fn enter_used(&mut self, id: WinId) {
        self.enter_window(id);
        if self.windows.get(id).is_some() {
            self.windows.front = id;
            self.windows.z.retain(|w| *w != id);
            self.windows.z.insert(0, id);
        }
    }

    /// Swaps the state's view with `v`: the current window's goes into
    /// `v`, `v`'s comes out (which tab shows, from ids to places).
    fn swap_view(&mut self, v: &mut WindowView) {
        macro_rules! swap {
            ($($f:ident),* $(,)?) => { $( std::mem::swap(&mut self.$f, &mut v.$f); )* };
        }
        swap!(
            start_page,
            page_tab,
            status,
            status_detail,
            status_details_open,
            status_until,
            sticky_status,
            show_tree,
            show_properties,
            show_report,
            pane_drag,
            panel_drag,
            right_drag,
            report_drag,
            merge_drag,
            look_drag,
            list_drag,
            right_click_spent,
            menu,
            bar_pick,
            delete_question,
            discard_question,
            convert_question,
            new_drawing,
            look_question,
            palette,
            theme_picker,
            settings_view,
            canvas_size,
            dock_hover,
            tool_clock_shown,
            docks,
        );
        std::mem::swap(&mut self.settings.layouts.current, &mut v.layout);
        // the panes as wide as the layout it shows says
        let sizes = self.layout().sizes;
        self.settings.left_pane = sizes.left;
        self.settings.right_pane = sizes.right;
        // what has no default goes as an option
        let tab = v.command_tab.replace(self.command_tab);
        if let Some(tab) = tab {
            self.command_tab = tab;
        }
        std::mem::swap(&mut self.bar_own_tab, &mut v.bar_own_tab);
        let tab = v.drawing_tab.replace(self.drawing_tab);
        if let Some(tab) = tab {
            self.drawing_tab = tab;
        }
        let doc = self
            .active_document
            .and_then(|i| self.documents.get(i))
            .map(|d| d.id);
        let drawing = self
            .active_drawing
            .and_then(|j| self.drawings.get(j))
            .map(|d| d.id);
        let ext = self
            .active_ext
            .and_then(|j| self.extensions.tabs.get(j))
            .map(|t| t.session);
        self.active_document = v
            .doc
            .and_then(|id| self.documents.iter().position(|d| d.id == id));
        self.active_drawing = v
            .drawing
            .and_then(|id| self.drawings.iter().position(|d| d.id == id));
        self.active_ext = v
            .ext
            .and_then(|s| self.extensions.tabs.iter().position(|t| t.session == s));
        (v.doc, v.drawing, v.ext) = (doc, drawing, ext);
    }

    /// A new window's view: nothing open in it, its panes as the current
    /// window has them.
    fn fresh_view(&self) -> WindowView {
        WindowView {
            sticky_status: self.sticky_status,
            show_tree: self.show_tree,
            show_properties: self.show_properties,
            show_report: self.show_report,
            command_tab: Some(self.command_tab),
            bar_own_tab: self.bar_own_tab,
            canvas_size: self.canvas_size,
            drawing_tab: Some(self.drawing_tab),
            docks: crate::docks::View {
                open: self.docks.open,
                show_bottom: self.docks.show_bottom,
                folds: self.docks.folds.clone(),
                ..Default::default()
            },
            layout: self.settings.layouts.current.clone(),
            ..WindowView::default()
        }
    }

    /// A layout renamed (`None`: deleted): the windows away showing it
    /// show it by its new name, or the app's.
    pub(crate) fn layout_renamed(&mut self, old: &str, new: Option<&str>) {
        for w in &mut self.windows.list {
            if let Some(v) = w.view.as_mut()
                && v.layout.as_deref() == Some(old)
            {
                v.layout = new.map(str::to_owned);
            }
        }
    }

    /// The tab the current window shows; `None` for the Start page or
    /// nothing.
    /// The tab a window shows.
    pub fn tab_of_window(&self, win: WinId) -> Option<TabKey> {
        if win == self.windows.current() {
            return self.shown_tab();
        }
        self.windows.get(win)?.shown.map(|(tab, _)| tab)
    }

    pub fn shown_tab(&self) -> Option<TabKey> {
        if self.start_page {
            return match self.page_tab {
                PageTab::Start => None,
                PageTab::Pdm => Some(TabKey::Pdm),
                PageTab::Org => Some(TabKey::Org),
                PageTab::Library => Some(TabKey::Library),
            };
        }
        if let Some(t) = self.active_ext.and_then(|j| self.extensions.tabs.get(j)) {
            return Some(TabKey::Ext(t.session));
        }
        if let Some(d) = self.active_drawing.and_then(|j| self.drawings.get(j)) {
            return Some(TabKey::Drawing(d.id));
        }
        self.active_document
            .and_then(|i| self.documents.get(i))
            .map(|d| TabKey::Part(d.id))
    }

    /// Shows `tab` in the current window (whichever window has it).
    pub fn show_key(&mut self, tab: TabKey) {
        match tab {
            TabKey::Part(id) => {
                if let Some(i) = self.documents.iter().position(|d| d.id == id) {
                    self.show_part(i);
                }
            }
            TabKey::Drawing(id) => {
                if let Some(j) = self.drawings.iter().position(|d| d.id == id) {
                    self.show_drawing(j);
                }
            }
            TabKey::Ext(s) => {
                if let Some(j) = self.extensions.tabs.iter().position(|t| t.session == s) {
                    self.show_ext(j);
                }
            }
            TabKey::Pdm => {
                self.start_page = true;
                self.page_tab = PageTab::Pdm;
            }
            TabKey::Org => {
                self.start_page = true;
                self.page_tab = PageTab::Org;
            }
            TabKey::Library => {
                self.start_page = true;
                self.page_tab = PageTab::Library;
            }
        }
    }

    /// Every tab open, in the order the strip had them before windows: a
    /// part, its drawings, its extensions' tabs; drawings whose part
    /// closed; the PDM's.
    fn open_tabs(&self) -> Vec<TabKey> {
        let mut tabs = vec![];
        // one opened out of sight has no tab
        for d in self.documents.iter().filter(|d| !d.background) {
            tabs.push(TabKey::Part(d.id));
            tabs.extend(
                self.drawings_of(d.id)
                    .into_iter()
                    .map(|j| TabKey::Drawing(self.drawings[j].id)),
            );
            tabs.extend(
                self.ext_tabs_of(d.id)
                    .into_iter()
                    .map(|j| TabKey::Ext(self.extensions.tabs[j].session)),
            );
        }
        for d in &self.drawings {
            if !tabs.contains(&TabKey::Drawing(d.id)) {
                tabs.push(TabKey::Drawing(d.id));
            }
        }
        // shown while not connected too: its three ways in
        if self.pdm.view.tab_open {
            tabs.push(TabKey::Pdm);
        }
        if self.pdm.on() && self.pdm.view.org_open {
            tabs.push(TabKey::Org);
        }
        if self.library_view.tab_open {
            tabs.push(TabKey::Library);
        }
        tabs
    }

    /// The strips made to agree with what is open: a tab closed leaves its
    /// strip, a tab opened joins the current window's (a part's drawing
    /// or extension tab after the part's others there, a part before
    /// the PDM's tabs); then the current window shows one of its own.
    /// After every command and tick, and before a window draws.
    pub fn sync_tabs(&mut self) {
        let open = self.open_tabs();
        for w in &mut self.windows.list {
            w.tabs.retain(|t| open.contains(t));
        }
        let current = self.windows.current;
        for tab in open {
            if self.windows.of(tab).is_some() {
                continue;
            }
            let part = match tab {
                TabKey::Drawing(id) => self
                    .drawings
                    .iter()
                    .find(|d| d.id == id)
                    .and_then(|d| d.models.values().next().map(|m| m.doc)),
                TabKey::Ext(s) => self
                    .extensions
                    .tabs
                    .iter()
                    .find(|t| t.session == s)
                    .map(|t| t.part),
                _ => None,
            };
            let index = {
                let tabs = self.windows.tabs(current);
                match (tab, part) {
                    // after the part's tab and its others in this strip
                    (_, Some(p)) if tabs.contains(&TabKey::Part(p)) => {
                        let at = tabs.iter().position(|t| *t == TabKey::Part(p)).unwrap_or(0);
                        let mut end = at + 1;
                        while end < tabs.len() && self.tab_part(tabs[end]) == Some(p) {
                            end += 1;
                        }
                        end
                    }
                    (TabKey::Pdm | TabKey::Org | TabKey::Library, _) => tabs.len(),
                    _ => tabs.iter().position(|t| t.page()).unwrap_or(tabs.len()),
                }
            };
            self.windows.put(tab, current, index);
        }
        self.settle_showing();
    }

    /// The part a tab belongs to: its own, a drawing's model, an
    /// extension tab's part.
    fn tab_part(&self, tab: TabKey) -> Option<DocId> {
        match tab {
            TabKey::Part(p) => Some(p),
            TabKey::Drawing(id) => self
                .drawings
                .iter()
                .find(|d| d.id == id)
                .and_then(|d| d.models.values().next().map(|m| m.doc)),
            TabKey::Ext(s) => self
                .extensions
                .tabs
                .iter()
                .find(|t| t.session == s)
                .map(|t| t.part),
            TabKey::Pdm | TabKey::Org | TabKey::Library => None,
        }
    }

    /// The current window shows a tab of its own. Asked to show another
    /// window's tab (a part opened again from the PDM, a Show Tab), that
    /// window shows it and comes to the front, this one keeping its own;
    /// its tab gone (closed, dragged away), the one now in its place shows,
    /// else the one before; with none left, the primary shows the Start
    /// page and another window closes.
    fn settle_showing(&mut self) {
        let current = self.windows.current;
        let Some(win) = self.windows.get(current) else {
            return;
        };
        let tabs = win.tabs.clone();
        let before = win.shown;
        let shows = self.shown_tab();
        let start = self.start_page && self.page_tab == PageTab::Start;
        if let Some(tab) = shows.filter(|t| !tabs.contains(t))
            && !start
        {
            let elsewhere = self.windows.of(tab);
            let kept = before.filter(|(t, _)| tabs.contains(t));
            match (elsewhere, kept) {
                (Some(there), Some((mine, _))) => {
                    // asked for another window's tab: it shows there
                    self.show_key(mine);
                    let part = self.tab_part(tab);
                    if let Some(w) = self.windows.get_mut(there) {
                        let v = w.view.get_or_insert_with(Box::default);
                        v.start_page = tab.page();
                        v.page_tab = match tab {
                            TabKey::Pdm => PageTab::Pdm,
                            TabKey::Org => PageTab::Org,
                            TabKey::Library => PageTab::Library,
                            _ => PageTab::Start,
                        };
                        v.doc = match tab {
                            TabKey::Part(d) => Some(d),
                            _ => part.or(v.doc),
                        };
                        v.drawing = match tab {
                            TabKey::Drawing(d) => Some(d),
                            _ => None,
                        };
                        v.ext = match tab {
                            TabKey::Ext(s) => Some(s),
                            _ => None,
                        };
                    }
                    self.windows.requests.push(WinRequest::Activate(there));
                }
                _ => {
                    // its own tab went: the one in its place, else before
                    match before.map(|(_, i)| i.min(tabs.len().saturating_sub(1))) {
                        Some(i) if !tabs.is_empty() => self.show_key(tabs[i]),
                        _ => match tabs.first() {
                            Some(&t) => self.show_key(t),
                            None => {
                                self.start_page = true;
                                self.page_tab = PageTab::Start;
                            }
                        },
                    }
                }
            }
        }
        // a window left with nothing: the primary shows the Start page,
        // another closes (not while its tab is being dragged out of it)
        if tabs.is_empty() && !(self.start_page && self.page_tab == PageTab::Start) {
            self.start_page = true;
            self.page_tab = PageTab::Start;
        }
        if tabs.is_empty()
            && !current.is_primary()
            && !self.windows.requests.contains(&WinRequest::Close(current))
            && self.windows.drag.as_ref().is_none_or(|d| d.from != current)
        {
            self.windows.requests.push(WinRequest::Close(current));
        }
        let shows = self.shown_tab();
        let place = shows.and_then(|t| tabs.iter().position(|x| *x == t));
        // the tab showing is the one most recently shown, but while
        // Ctrl+Tab walks past it
        let walking = self
            .windows
            .cycle
            .as_ref()
            .is_some_and(|c| c.win == current);
        if let Some(w) = self.windows.get_mut(current) {
            w.shown = shows.zip(place);
            w.recent.retain(|t| w.tabs.contains(t));
            if let Some(t) = shows.filter(|_| place.is_some() && !walking) {
                w.recent.retain(|x| *x != t);
                w.recent.insert(0, t);
            }
        }
    }

    /// Ctrl+Tab (`window.next_tab`) and Ctrl+Shift+Tab
    /// (`window.previous_tab`): the current window shows the next tab of
    /// its walk ([`TabCycle`]), starting one if none runs there.
    pub(crate) fn step_tab(&mut self, back: bool) {
        let win = self.windows.current;
        let Some((tabs, recent)) = self
            .windows
            .get(win)
            .map(|w| (w.tabs.clone(), w.recent.clone()))
        else {
            return;
        };
        if tabs.len() < 2 {
            return;
        }
        let shows = self.shown_tab().filter(|t| tabs.contains(t));
        let walk = self.windows.cycle.take().filter(|c| c.win == win);
        let cycle = match walk {
            Some(mut c) => {
                // a tab closed meanwhile is passed by
                c.order.retain(|t| tabs.contains(t));
                let n = c.order.len();
                c.at = match n {
                    0 => 0,
                    _ if back => (c.at.min(n) + n - 1) % n,
                    _ => (c.at + 1) % n,
                };
                c
            }
            None => {
                let order = recent_order(&recent, &tabs, shows);
                let first = usize::from(shows.is_some());
                let at = if back { order.len() - 1 } else { first };
                // the first step is the toggle: the tab it goes to, then
                // the one it began on, are the ones shown before whichever
                // the walk ends on (`end_tab_cycle` puts that one first)
                if let (Some(&to), Some(w)) = (order.get(at), self.windows.get_mut(win)) {
                    w.recent.retain(|t| Some(*t) != shows && *t != to);
                    w.recent.splice(0..0, std::iter::once(to).chain(shows));
                }
                TabCycle { win, order, at }
            }
        };
        let to = cycle.order.get(cycle.at).copied();
        self.windows.cycle = Some(cycle);
        if let Some(tab) = to {
            self.show_key(tab);
        }
    }

    /// Ctrl let go (`window.end_tab_cycle`): Ctrl+Tab's walk ends on the
    /// tab showing, now the one most recently shown.
    pub(crate) fn end_tab_cycle(&mut self) {
        let Some(c) = self.windows.cycle.take() else {
            return;
        };
        let shows = self.tab_of_window(c.win);
        if let (Some(t), Some(w)) = (shows, self.windows.get_mut(c.win))
            && w.tabs.contains(&t)
        {
            w.recent.retain(|x| *x != t);
            w.recent.insert(0, t);
        }
    }

    /// Runs `f` with `doc` showing as it would in a window of its own, the
    /// user's windows as they were after it: what a script
    /// asks of a document is asked of it whichever tab shows, and the tab, the
    /// status line, the menus, dialogs and docks the user has stay theirs. `f`
    /// runs in the window holding the document's tab, so a new tab lands there.
    pub(crate) fn apart<R>(
        &mut self,
        doc: Option<DocId>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> (R, Apart) {
        let (home, lane) = (self.windows.current, self.worker.lane);
        // a drawing's, which shows no part or assembly
        let drawing = doc.and_then(crate::pdm_docs::as_drawing);
        let tab = match drawing {
            Some(d) => Some(TabKey::Drawing(d)),
            None => doc.map(TabKey::Part),
        };
        if let Some(w) = tab.and_then(|t| self.windows.of(t)) {
            self.enter_window(w);
        }
        let mut view = self.fresh_view();
        view.doc = doc.filter(|_| drawing.is_none());
        view.drawing = drawing;
        self.swap_view(&mut view);
        self.worker.lane = self.hold_lane();
        let r = f(self);
        self.swap_view(&mut view);
        self.enter_window(home);
        self.worker.lane = lane;
        self.sync_tabs();
        let asked = view.delete_question.is_some()
            || view.discard_question.is_some()
            || view.convert_question.is_some()
            || view.look_question.is_some();
        let apart = Apart {
            detail: view
                .status_detail
                .filter(|(m, _)| view.status.as_ref().is_some_and(|(s, _)| s == m))
                .map(|(_, d)| d),
            said: view.status,
            asked,
        };
        (r, apart)
    }

    /// Opens a new window holding `tab`, its top left at `at` on the
    /// screen (else beside this one), and enters it. Its id.
    pub fn open_window(&mut self, tab: Option<TabKey>, at: Option<(f32, f32)>) -> WinId {
        let id = WinId(self.windows.next);
        self.windows.next += 1;
        let view = self.fresh_view();
        self.windows.list.push(Win {
            id,
            tabs: vec![],
            view: Some(Box::new(view)),
            shown: None,
            closing: false,
            recent: vec![],
        });
        // as large as the window it comes from
        let size = self
            .windows
            .sizes
            .borrow()
            .get(&self.windows.current)
            .copied();
        self.windows
            .requests
            .push(WinRequest::Open { id, at, size });
        if let Some(tab) = tab {
            self.windows.put(tab, id, 0);
        }
        // the window it came from shows what is now in its tab's place
        self.sync_tabs();
        self.enter_window(id);
        if let Some(tab) = tab {
            self.show_key(tab);
        }
        self.windows.front = id;
        self.windows.z.insert(0, id);
        self.sync_tabs();
        id
    }

    /// A window closed on screen (or about to be): its tabs went with it
    /// (`window.close`), anything left goes to the primary.
    pub fn window_gone(&mut self, id: WinId) {
        if id.is_primary() || self.windows.get(id).is_none() {
            return;
        }
        if self.windows.current == id {
            self.enter_window(WinId::PRIMARY);
        }
        let left: Vec<TabKey> = self.windows.tabs(id).to_vec();
        for tab in left {
            let end = self.windows.tabs(WinId::PRIMARY).len();
            self.windows.put(tab, WinId::PRIMARY, end);
        }
        self.windows.list.retain(|w| w.id != id);
        self.windows.z.retain(|w| *w != id);
        self.terminals.window_gone(id);
        self.look_previews.remove(&id);
        if self.windows.dialogs_in.get() == Some(id) {
            self.windows.dialogs_in.set(None);
        }
        if self.windows.front == id {
            self.windows.front = WinId::PRIMARY;
        }
        self.windows.requests.retain(|r| match r {
            WinRequest::Open { id: w, .. }
            | WinRequest::Activate(w)
            | WinRequest::ActivateWith { id: w, .. }
            | WinRequest::MoveTo { id: w, .. }
            | WinRequest::Fade { id: w, .. } => *w != id,
            WinRequest::Close(_) => true,
        });
    }

    /// The requests for the shell, taken.
    pub fn take_window_requests(&mut self) -> Vec<WinRequest> {
        std::mem::take(&mut self.windows.requests)
    }

    /// `window.*`'s commands for windows and their tabs; `None` for
    /// another command.
    pub(crate) fn window_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            // {"tab", "window"?, "index"?}: the tab into `window`'s strip
            // (the current one's) at `index` (its end)
            "window.move_tab" => self.move_tab(args),
            // {"tab"?, "at"?: [x, y]}: the tab (the one showing) into a
            // window of its own, its top left at `at` on the screen
            "window.new_window" => self.tab_to_new_window(args),
            // {"window"?}: closes the window (the current one) with its
            // tabs; the primary's is Quit
            "window.close" => self.close_window(args),
            // Ctrl+Tab's walk through the tabs, most recently shown first
            "window.next_tab" => {
                self.step_tab(false);
                Ok(())
            }
            "window.previous_tab" => {
                self.step_tab(true);
                Ok(())
            }
            // Ctrl let go: the walk ends on the tab showing
            "window.end_tab_cycle" => {
                self.end_tab_cycle();
                Ok(())
            }
            // {"window"}: brings it to the front
            "window.focus" => {
                let Some(w) = win_arg(args).filter(|w| self.windows.get(*w).is_some()) else {
                    return Some(Err(words::NO_SUCH_WINDOW.into()));
                };
                self.windows.requests.push(WinRequest::Activate(w));
                Ok(())
            }
            _ => return None,
        })
    }

    fn move_tab(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let tab = tab_arg(args)
            .or_else(|| self.shown_tab())
            .ok_or(cad_words::Text::from(words::WHICH_TAB))?;
        let from = self
            .windows
            .of(tab)
            .ok_or(cad_words::Text::from(words::THAT_TAB_IS_NOT_OPEN))?;
        let to = win_arg(args).unwrap_or(self.windows.current);
        if self.windows.get(to).is_none() {
            return Err(words::NO_SUCH_WINDOW.into());
        }
        let index = args
            .get("index")
            .and_then(Value::as_u64)
            .map_or(usize::MAX, |i| i as usize);
        let place = self.windows.tabs(from).iter().position(|t| *t == tab);
        // along its own strip: the index counts the strip without it
        self.windows.put(tab, to, index);
        if from == to {
            // a tab dragged shows, as a browser's does
            self.show_key(tab);
        } else {
            // the window it left shows what is now in its place
            self.enter_window(from);
            if let (Some(i), Some(w)) = (place, self.windows.get_mut(from)) {
                w.shown = w.shown.map(|(t, _)| (t, i));
            }
            self.sync_tabs();
            self.enter_window(to);
            self.show_key(tab);
            self.windows.front = to;
            self.windows.requests.push(WinRequest::Activate(to));
        }
        self.sync_tabs();
        Ok(())
    }

    fn tab_to_new_window(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let tab = tab_arg(args)
            .or_else(|| self.shown_tab())
            .ok_or(cad_words::Text::from(words::OPEN_A_TAB_TO_MOVE_TO))?;
        let from = self
            .windows
            .of(tab)
            .ok_or(cad_words::Text::from(words::THAT_TAB_IS_NOT_OPEN))?;
        let at = args
            .get("at")
            .and_then(Value::as_array)
            .and_then(|a| Some((a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32)));
        if self.windows.tabs(from).len() == 1 && !from.is_primary() {
            // the window's only tab: the window itself goes there
            if let Some(at) = at {
                self.windows
                    .requests
                    .push(WinRequest::MoveTo { id: from, at });
            }
            return Ok(());
        }
        let place = self.windows.tabs(from).iter().position(|t| *t == tab);
        self.enter_window(from);
        if let (Some(i), Some(w)) = (place, self.windows.get_mut(from)) {
            w.shown = w.shown.map(|(t, _)| (t, i));
        }
        self.open_window(Some(tab), at);
        Ok(())
    }

    fn close_window(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let id = win_arg(args).unwrap_or(self.windows.current);
        if self.windows.get(id).is_none() {
            return Err(words::NO_SUCH_WINDOW.into());
        }
        if id.is_primary() {
            // the primary's close is quitting, asked as Quit asks
            self.run("file.quit", Value::Null);
            return Ok(());
        }
        if let Some(w) = self.windows.get_mut(id) {
            w.closing = true;
        }
        self.enter_window(id);
        self.continue_closing();
        Ok(())
    }

    /// A window closing closes its next tab, unless a question about one
    /// is up; a question answered Cancel stops the closing.
    pub(crate) fn continue_closing(&mut self) {
        let Some(id) = self.windows.list.iter().find(|w| w.closing).map(|w| w.id) else {
            return;
        };
        if self.confirm_close.is_some()
            || self.confirm_close_drawing.is_some()
            || self.extensions.confirm_close.is_some()
        {
            return;
        }
        let back = self.windows.current;
        self.enter_window(id);
        // each tab once: one still there after its close asked, and the
        // question was cancelled
        let tabs = self.windows.tabs(id).to_vec();
        for tab in tabs {
            self.show_key(tab);
            let r = match tab {
                TabKey::Part(d) => Some(json_close("doc", d.0 as u64)),
                TabKey::Drawing(d) => self
                    .drawings
                    .iter()
                    .position(|x| x.id == d)
                    .map(|j| json_close("drawing", j as u64)),
                TabKey::Ext(s) => self
                    .extensions
                    .tabs
                    .iter()
                    .position(|t| t.session == s)
                    .map(|j| json_close("ext", j as u64)),
                TabKey::Pdm => Some(serde_json::json!({ "page": "pdm" })),
                TabKey::Org => Some(serde_json::json!({ "page": "org" })),
                TabKey::Library => Some(serde_json::json!({ "page": "library" })),
            };
            if let Some(args) = r {
                let cmd = if tab.page() {
                    "window.close_start"
                } else {
                    "file.close"
                };
                self.run(cmd, args);
            }
            self.sync_tabs();
            if self.confirm_close.is_some()
                || self.confirm_close_drawing.is_some()
                || self.extensions.confirm_close.is_some()
            {
                // asked: the closing goes on once it is answered
                return;
            }
        }
        if self.windows.tabs(id).is_empty() {
            if let Some(w) = self.windows.get_mut(id) {
                w.closing = false;
            }
            if !self.windows.requests.contains(&WinRequest::Close(id)) {
                self.windows.requests.push(WinRequest::Close(id));
            }
        } else if let Some(w) = self.windows.get_mut(id) {
            // a question cancelled: the window stays
            w.closing = false;
        }
        self.enter_window(back);
    }

    /// The windows a tab could go to from its menu: every other, by name.
    pub fn other_windows(&self) -> Vec<(WinId, String)> {
        let current = self.windows.current;
        self.windows
            .ids()
            .into_iter()
            .filter(|w| *w != current)
            .map(|w| (w, self.windows.title(w)))
            .collect()
    }
}

impl AppState {
    /// A press on a tab of `window` at `at` (its pixels): a drag may start.
    pub fn tab_pressed(&mut self, tab: TabKey, window: WinId, at: (f32, f32)) {
        let slot = self
            .windows
            .strips
            .borrow()
            .get(&window)
            .and_then(|s| s.tabs.iter().find(|t| t.0 == tab).map(|t| t.1));
        let grab = slot.map_or((12.0, 14.0), |r| (at.0 - r.x, at.1 - r.y));
        self.windows.drag = Some(crate::tab_drag::TabDrag::new(tab, window, at, grab));
    }

    /// The pointer moved while a tab is pressed: `at` in the pressed
    /// window's pixels, `screen` on the screen. Whether anything changed.
    pub fn tab_drag_moved(
        &mut self,
        at: (f32, f32),
        screen: (f32, f32),
        layout: &crate::tab_drag::Layout,
    ) -> bool {
        let Some(mut drag) = self.windows.drag.take() else {
            return false;
        };
        let alone = !drag.from.is_primary() && self.windows.tabs(drag.from).len() == 1;
        let was = drag.phase.clone();
        let effects = drag.moved(at, screen, layout, alone);
        let changed = !effects.is_empty() || drag.phase != was;
        self.windows.drag = Some(drag);
        self.drag_effects(effects);
        changed
    }

    /// Let go of a dragged tab. Whether it had been dragged (a press and
    /// release is the tab's click).
    pub fn tab_drag_released(&mut self) -> bool {
        let Some(drag) = self.windows.drag.take() else {
            return false;
        };
        let dragged = drag.dragging();
        self.drag_effects(drag.released());
        dragged
    }

    fn drag_effects(&mut self, effects: Vec<crate::tab_drag::Effect>) {
        use crate::tab_drag::Effect;
        for e in effects {
            match e {
                Effect::Move { tab, window, index } => {
                    let back = self.windows.current;
                    self.run(
                        "window.move_tab",
                        serde_json::json!({ "tab": tab.word(), "window": window.0, "index": index }),
                    );
                    // a move along the strip stays in its window
                    if window == back {
                        self.enter_window(back);
                    }
                }
                Effect::Out { tab, at } => {
                    self.run(
                        "window.new_window",
                        serde_json::json!({ "tab": tab.word(), "at": [at.0, at.1] }),
                    );
                    let made = self.windows.current;
                    if let Some(d) = &mut self.windows.drag {
                        d.carried_by(made);
                    }
                    // the window made does not take the keyboard while it
                    // is carried
                    self.windows
                        .requests
                        .retain(|r| *r != WinRequest::Activate(made));
                }
                Effect::Carry { window, at } => {
                    self.windows
                        .requests
                        .push(WinRequest::MoveTo { id: window, at });
                }
                Effect::Fade { window, alpha } => {
                    self.windows
                        .requests
                        .push(WinRequest::Fade { id: window, alpha });
                }
                Effect::Raise(window) => {
                    self.windows.requests.push(WinRequest::Activate(window));
                }
            }
        }
    }
}

impl AppState {
    /// A tab's right-click menu at `at` (window pixels): Move Tab to New
    /// Window, Move Tab to Window ▸ each other one, Close, as Chrome's.
    pub fn open_tab_menu(&mut self, tab: TabKey, at: (f32, f32)) {
        use crate::menus::{MenuEntry, MenuItem, OpenMenu};
        let word = tab.word();
        let mut entries: Vec<MenuEntry> = vec![
            MenuItem::new(
                words::MOVE_TAB_TO_NEW_WINDOW.text(),
                "window-out",
                "window.new_window",
                serde_json::json!({ "tab": word }),
            )
            .into(),
        ];
        let others: Vec<MenuEntry> = self
            .other_windows()
            .into_iter()
            .map(|(w, title)| {
                MenuItem::new(
                    title,
                    "window",
                    "window.move_tab",
                    serde_json::json!({ "tab": word, "window": w.0 }),
                )
                .into()
            })
            .collect();
        if !others.is_empty() {
            entries
                .push(MenuItem::submenu(words::MOVE_TAB_TO_WINDOW.text(), "window", others).into());
        }
        let close = match tab {
            TabKey::Part(d) => Some(("file.close", json_close("doc", d.0 as u64))),
            TabKey::Drawing(d) => self
                .drawings
                .iter()
                .position(|x| x.id == d)
                .map(|j| ("file.close", json_close("drawing", j as u64))),
            TabKey::Ext(s) => self
                .extensions
                .tabs
                .iter()
                .position(|t| t.session == s)
                .map(|j| ("file.close", json_close("ext", j as u64))),
            TabKey::Pdm => Some(("window.close_start", serde_json::json!({ "page": "pdm" }))),
            TabKey::Org => Some(("window.close_start", serde_json::json!({ "page": "org" }))),
            TabKey::Library => Some((
                "window.close_start",
                serde_json::json!({ "page": "library" }),
            )),
        };
        if let Some((id, args)) = close {
            entries.push(MenuEntry::Separator);
            let mut item = MenuItem::new(words::CLOSE_TAB.text(), "x", id, args);
            // ⌘W closes the tab showing: its key only on that one
            if self.shown_tab() != Some(tab) {
                item.key_for = None;
            } else {
                item.key_for = Some("file.close");
            }
            entries.push(item.into());
        }
        self.menu = Some(OpenMenu::new(at, entries));
    }
}

fn json_close(key: &str, n: u64) -> Value {
    serde_json::json!({ key: n })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::state;
    use serde_json::json;

    fn run(s: &mut AppState, id: &str, args: Value) {
        crate::files::tests::run(s, id, args).unwrap();
    }

    /// The state with `n` parts open (it starts with one).
    fn with_parts(n: usize) -> AppState {
        let mut s = state();
        while s.documents.len() < n {
            run(&mut s, "file.new", Value::Null);
        }
        s
    }

    fn parts(s: &AppState, w: WinId) -> Vec<String> {
        s.windows.tabs(w).iter().map(|t| t.word()).collect()
    }

    #[test]
    fn tab_words_read_back() {
        for t in [
            TabKey::Part(DocId(3)),
            TabKey::Drawing(DrawingId(1)),
            TabKey::Ext(7),
            TabKey::Pdm,
            TabKey::Org,
            TabKey::Library,
        ] {
            assert_eq!(TabKey::parse(&t.word()), Some(t));
        }
        assert_eq!(TabKey::parse("part:x"), None);
        assert_eq!(TabKey::parse("sheet:1"), None);
    }

    #[test]
    fn a_tab_moved_to_a_new_window_shows_there_and_its_old_window_shows_the_next() {
        let mut s = with_parts(3);
        let ids: Vec<DocId> = s.documents.iter().map(|d| d.id).collect();
        assert_eq!(s.windows.tabs(WinId::PRIMARY).len(), 3);
        // the second shows, then goes into a window of its own
        run(&mut s, "window.show_tab", json!({ "part": 1 }));
        run(
            &mut s,
            "window.new_window",
            json!({ "tab": TabKey::Part(ids[1]).word() }),
        );
        let w = WinId(1);
        assert_eq!(s.windows.current(), w);
        assert_eq!(parts(&s, w), vec![TabKey::Part(ids[1]).word()]);
        assert_eq!(s.active().map(|d| d.id), Some(ids[1]));
        assert!(
            s.windows
                .requests
                .iter()
                .any(|r| matches!(r, WinRequest::Open { id, .. } if *id == w))
        );
        // the primary shows the tab now in its place: the third
        s.enter_window(WinId::PRIMARY);
        assert_eq!(s.active().map(|d| d.id), Some(ids[2]));
        assert_eq!(
            parts(&s, WinId::PRIMARY),
            vec![TabKey::Part(ids[0]).word(), TabKey::Part(ids[2]).word()]
        );
        // each window keeps its own: back in the new one, its part
        s.enter_window(w);
        assert_eq!(s.active().map(|d| d.id), Some(ids[1]));
    }

    #[test]
    fn a_closing_windows_question_cancelled_keeps_the_window_and_asks_no_more() {
        let mut s = with_parts(2);
        let ids: Vec<DocId> = s.documents.iter().map(|d| d.id).collect();
        run(
            &mut s,
            "window.new_window",
            json!({ "tab": TabKey::Part(ids[1]).word() }),
        );
        let w = s.windows.current();
        s.files.dirty.insert(ids[1]);
        run(&mut s, "window.close", Value::Null);
        assert_eq!(s.confirm_close, Some(ids[1]), "asked about its part");
        run(
            &mut s,
            "file.close",
            json!({ "doc": ids[1].0, "cancel": true }),
        );
        s.continue_closing();
        assert_eq!(s.confirm_close, None, "not asked again");
        assert!(s.windows.get(w).is_some_and(|x| !x.closing));
        assert!(!s.windows.requests.contains(&WinRequest::Close(w)));
    }

    #[test]
    fn a_part_made_in_a_second_window_opens_in_its_strip() {
        use cad_commands::CommandHandler;
        let mut s = with_parts(2);
        let ids: Vec<DocId> = s.documents.iter().map(|d| d.id).collect();
        run(
            &mut s,
            "window.new_window",
            json!({ "tab": TabKey::Part(ids[1]).word() }),
        );
        let w = s.windows.current();
        // asked there; the reply comes in a tick begun in the primary
        let spec = s.commands.get("file.new").unwrap().id;
        s.execute(spec, Value::Null).unwrap();
        s.enter_window(WinId::PRIMARY);
        crate::files::tests::settle(&mut s);
        let made = s
            .documents
            .iter()
            .map(|d| d.id)
            .find(|d| !ids.contains(d))
            .expect("a part made");
        assert_eq!(s.windows.of(TabKey::Part(made)), Some(w));
        assert_eq!(parts(&s, WinId::PRIMARY), vec![TabKey::Part(ids[0]).word()]);
    }

    #[test]
    fn each_window_keeps_its_own_status_and_panes() {
        let mut s = with_parts(2);
        run(&mut s, "window.new_window", Value::Null);
        let w = s.windows.current();
        s.say_status(cad_words::Text::verbatim("in the new one"), false);
        s.show_tree = false;
        s.enter_window(WinId::PRIMARY);
        assert!(s.show_tree);
        assert_ne!(
            s.status_text().as_ref().map(|m| m.0.as_str()),
            Some("in the new one")
        );
        s.enter_window(w);
        assert!(!s.show_tree);
        assert_eq!(
            s.status_text().as_ref().map(|m| m.0.as_str()),
            Some("in the new one")
        );
    }

    #[test]
    fn a_tab_dropped_on_another_strip_joins_it_where_dropped_and_an_emptied_window_closes() {
        let mut s = with_parts(3);
        let ids: Vec<DocId> = s.documents.iter().map(|d| d.id).collect();
        run(
            &mut s,
            "window.new_window",
            json!({ "tab": TabKey::Part(ids[2]).word() }),
        );
        let w = s.windows.current();
        s.windows.requests.clear();
        // back to the primary, first in its strip
        run(
            &mut s,
            "window.move_tab",
            json!({ "tab": TabKey::Part(ids[2]).word(), "window": 0, "index": 0 }),
        );
        assert_eq!(
            parts(&s, WinId::PRIMARY),
            [ids[2], ids[0], ids[1]]
                .iter()
                .map(|d| TabKey::Part(*d).word())
                .collect::<Vec<_>>()
        );
        assert!(s.windows.requests.contains(&WinRequest::Close(w)));
        assert_eq!(s.windows.current(), WinId::PRIMARY);
        assert_eq!(s.active().map(|d| d.id), Some(ids[2]));
        s.window_gone(w);
        assert!(!s.windows.many());
    }

    #[test]
    fn along_its_own_strip_a_tab_moves_between_the_others() {
        let mut s = with_parts(3);
        let ids: Vec<DocId> = s.documents.iter().map(|d| d.id).collect();
        run(
            &mut s,
            "window.move_tab",
            json!({ "tab": TabKey::Part(ids[0]).word(), "index": 2 }),
        );
        assert_eq!(
            parts(&s, WinId::PRIMARY),
            [ids[1], ids[2], ids[0]]
                .iter()
                .map(|d| TabKey::Part(*d).word())
                .collect::<Vec<_>>()
        );
        assert_eq!(s.windows.ids(), vec![WinId::PRIMARY], "no window opened");
    }

    #[test]
    fn showing_another_windows_part_brings_that_window_forward_and_keeps_this_ones() {
        let mut s = with_parts(2);
        let ids: Vec<DocId> = s.documents.iter().map(|d| d.id).collect();
        run(
            &mut s,
            "window.new_window",
            json!({ "tab": TabKey::Part(ids[1]).word() }),
        );
        let w = s.windows.current();
        s.enter_window(WinId::PRIMARY);
        s.windows.requests.clear();
        // asked from the primary to show the other window's part (by
        // place, as the PDM's Open shows a part already open)
        run(&mut s, "window.show_tab", json!({ "part": 1 }));
        assert_eq!(
            s.active().map(|d| d.id),
            Some(ids[0]),
            "the primary keeps its own"
        );
        assert!(s.windows.requests.contains(&WinRequest::Activate(w)));
        s.enter_window(w);
        assert_eq!(s.active().map(|d| d.id), Some(ids[1]));
    }

    #[test]
    fn closing_a_window_closes_its_tabs_and_the_window() {
        let mut s = with_parts(2);
        let ids: Vec<DocId> = s.documents.iter().map(|d| d.id).collect();
        run(
            &mut s,
            "window.new_window",
            json!({ "tab": TabKey::Part(ids[1]).word() }),
        );
        let w = s.windows.current();
        run(&mut s, "window.close", Value::Null);
        assert_eq!(s.documents.len(), 1, "its part closed (nothing unsaved)");
        assert!(s.windows.requests.contains(&WinRequest::Close(w)));
    }
}
