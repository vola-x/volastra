//! Context menus: what a right-click offers, as data. Each row runs a
//! command (every action is one), with an icon, the command's key as a
//! hint, and rows of its own to open beside it; separators group them.
//! Built here without GPUI so what each thing offers is tested;
//! `context_menu` draws it.

use crate::app_state::{BarSlot, OpenDocument};
use cad_core::document::FeatureKind;
use cad_core::ids::ObjectName;
use cad_core::materials::{Library, LookKind};
use cad_words::ui::menus as words;
use serde_json::{Value, json};

/// A menu's row or a line between rows. An item is large beside a
/// separator, but a menu is a handful of rows made as it opens: boxing each
/// would buy nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum MenuEntry {
    Item(MenuItem),
    Separator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub icon: Option<&'static str>,
    /// What a click runs; none for a row that only opens `children`.
    pub command: Option<(&'static str, Value)>,
    /// The command whose key the row shows as a hint (`⌫`, `S`): its
    /// own, unless another's key does what it does. Read from the keymap
    /// as the menu draws (`AppState::key_label`).
    pub key_for: Option<&'static str>,
    /// Text in the hint's place instead (a count), when it is no key.
    pub keys: Option<String>,
    pub enabled: bool,
    /// Why it is greyed, in its tooltip (every greyed control says why it
    /// waits); on a row not greyed, what it does, behind a (?) after its
    /// label (Freeform's Edit Loft…).
    pub note: Option<String>,
    /// Destroys something: drawn in the error colour.
    pub danger: bool,
    /// Which of several it is now (a button's size): a check beside it.
    pub checked: bool,
    /// Rows that open beside this one on hover.
    pub children: Vec<MenuEntry>,
    /// Acts on every row selected when the menu is opened on one of several: kept there, where every other item is hidden
    /// (`for_several`). A submenu kept keeps only its rows that say so too.
    pub many: bool,
    /// What it is called where it opens something only to look at, in a
    /// version that cannot be changed here (View Feature for Edit Feature).
    pub views: Option<String>,
}

impl MenuItem {
    /// Called `label` where it opens something only to look at.
    pub fn views(mut self, label: impl Into<String>) -> Self {
        self.views = Some(label.into());
        self
    }

    pub fn new(
        label: impl Into<String>,
        icon: &'static str,
        id: &'static str,
        args: Value,
    ) -> Self {
        Self {
            label: label.into(),
            icon: Some(icon),
            key_for: Some(id),
            keys: None,
            command: Some((id, args)),
            enabled: true,
            note: None,
            danger: false,
            checked: false,
            children: vec![],
            many: false,
            views: None,
        }
    }

    pub fn submenu(label: impl Into<String>, icon: &'static str, children: Vec<MenuEntry>) -> Self {
        Self {
            label: label.into(),
            icon: Some(icon),
            command: None,
            key_for: None,
            keys: None,
            enabled: !children.is_empty(),
            note: None,
            danger: false,
            checked: false,
            children,
            many: false,
            views: None,
        }
    }

    pub(crate) fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub(crate) fn no_keys(mut self) -> Self {
        self.key_for = None;
        self.keys = None;
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }

    /// It acts on every row selected: kept in a menu opened
    /// on one of several.
    pub fn many(mut self) -> Self {
        self.many = true;
        self
    }
}

/// A menu opened on one of several rows selected (what makes sense for several
/// acts on each, the rest is hidden): only the items that act on every one of
/// them (`MenuItem::many`), a submenu only with such rows of its own, and no
/// rule left at either end or beside another.
pub fn for_several(entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    let kept = entries.into_iter().filter_map(|e| match e {
        MenuEntry::Item(mut i) if i.many => {
            if i.children.is_empty() {
                return Some(MenuEntry::Item(i));
            }
            i.children = for_several(std::mem::take(&mut i.children));
            (!i.children.is_empty()).then_some(MenuEntry::Item(i))
        }
        MenuEntry::Item(_) => None,
        MenuEntry::Separator => Some(MenuEntry::Separator),
    });
    tidy(kept)
}

/// `entries` with no rule first, last or after another.
fn tidy(entries: impl IntoIterator<Item = MenuEntry>) -> Vec<MenuEntry> {
    let mut out: Vec<MenuEntry> = Vec::new();
    for e in entries {
        if matches!(e, MenuEntry::Separator)
            && matches!(out.last(), None | Some(MenuEntry::Separator))
        {
            continue;
        }
        out.push(e);
    }
    if matches!(out.last(), Some(MenuEntry::Separator)) {
        out.pop();
    }
    out
}

/// Whether a menu of the part or assembly is opened on one of several
/// things selected: what it offers is then for all of them.
fn several(d: &OpenDocument) -> bool {
    d.selected_count() > 1
}

/// Hide or Show on everything selected, as H has it: Show
/// only where every one of them is hidden already, the same rule as the key
/// (`OpenDocument::hide_shows`), so the row never says the opposite of what
/// it does. `hide`: its label where it hides ("Hide Bodies" on faces).
fn hide_selection(d: &OpenDocument, hide: &str) -> MenuEntry {
    let t = d.hide_targets(None);
    let mut item = if d.hide_shows(&t) {
        MenuItem::new(words::SHOW.text(), "eye", "selection.show", Value::Null)
    } else {
        MenuItem::new(hide, "hide", "selection.hide", Value::Null)
    };
    // H does both
    item.key_for = Some("selection.hide");
    item.many().into()
}

impl From<MenuItem> for MenuEntry {
    fn from(item: MenuItem) -> Self {
        MenuEntry::Item(item)
    }
}

/// A menu open on screen: where (window pixels) and which submenus are
/// open, as row indices one level after another.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenMenu {
    pub at: (f32, f32),
    pub entries: Vec<MenuEntry>,
    pub path: Vec<usize>,
}

/// `entries` as a version that cannot be changed here has them: what would
/// change it greyed, saying why, its submenus' rows too, and what opens
/// something of it named for looking.
fn for_looking(
    entries: &[MenuEntry],
    ro: &crate::app_state::read_only::ReadOnly,
) -> Vec<MenuEntry> {
    entries
        .iter()
        .cloned()
        .map(|entry| {
            let MenuEntry::Item(mut item) = entry else {
                return entry;
            };
            if let Some(label) = item.views.take() {
                item.label = label;
            }
            if let Some(why) = item.command.as_ref().and_then(|(id, _)| ro.refuses(id)) {
                item.enabled = false;
                item.note = Some(why.to_string());
            }
            if !item.children.is_empty() {
                item.children = for_looking(&item.children, ro);
                // a submenu with nothing left to do does not open
                let mut rows = item.children.iter().filter_map(|e| match e {
                    MenuEntry::Item(i) => Some(i),
                    _ => None,
                });
                if rows.clone().all(|i| !i.enabled) {
                    item.note = rows.find_map(|i| i.note.clone()).or(item.note);
                    item.enabled = false;
                }
            }
            MenuEntry::Item(item)
        })
        .collect()
}

impl OpenMenu {
    /// The menu as the document showing has it: as it is where that can be
    /// changed, else with what would change it greyed.
    pub fn as_allowed(&self, state: &crate::app_state::AppState) -> std::borrow::Cow<'_, OpenMenu> {
        let ro = state.read_only();
        if !ro.on() {
            return std::borrow::Cow::Borrowed(self);
        }
        std::borrow::Cow::Owned(OpenMenu {
            entries: for_looking(&self.entries, &ro),
            ..self.clone()
        })
    }

    pub fn new(at: (f32, f32), entries: Vec<MenuEntry>) -> Self {
        Self {
            at,
            entries,
            path: vec![],
        }
    }

    /// The entries shown at `level` (0 the menu itself, 1 the open
    /// submenu, ...), if that level is open.
    pub fn level(&self, level: usize) -> Option<&[MenuEntry]> {
        let mut entries = self.entries.as_slice();
        for &i in self.path.iter().take(level) {
            match entries.get(i) {
                Some(MenuEntry::Item(item)) if !item.children.is_empty() => {
                    entries = &item.children;
                }
                _ => return None,
            }
        }
        (level <= self.path.len()).then_some(entries)
    }

    /// The pointer is over row `index` at `level`: its submenu opens, and
    /// any other one at that level or deeper closes. `true` if that changed
    /// what shows.
    pub fn hover(&mut self, level: usize, index: usize) -> bool {
        let opens = matches!(
            self.level(level).and_then(|e| e.get(index)),
            Some(MenuEntry::Item(item)) if !item.children.is_empty() && item.enabled
        );
        let mut path: Vec<usize> = self.path.iter().take(level).copied().collect();
        if opens {
            path.push(index);
        }
        let changed = path != self.path;
        self.path = path;
        changed
    }
}

/// A plane or sketch shows or hides on its own, and a feature with the
/// bodies it made or changed: the menu offers whichever it is not, by
/// the same rule as H (`OpenDocument::hide_targets`).
fn visibility(d: &OpenDocument, object: &ObjectName) -> MenuEntry {
    // one of several selected: every one of them, as H
    if several(d) && d.selection.items.iter().any(|i| &i.object == object) {
        return hide_selection(d, words::HIDE.text());
    }
    let name = object.to_string();
    if d.hide_shows(&d.hide_targets(Some(&name))) {
        MenuItem::new(
            words::SHOW.text(),
            "eye",
            "selection.show",
            json!({ "object": name }),
        )
        .into()
    } else {
        MenuItem::new(
            words::HIDE.text(),
            "hide",
            "selection.hide",
            json!({ "object": name }),
        )
        .into()
    }
}

/// Isolate: `object` alone shows, or everything selected
/// where it is one of several, as "." has it.
fn isolate_item(d: &OpenDocument, object: &ObjectName) -> MenuEntry {
    // (a body is selected by its faces)
    let all = several(d)
        && (d.selection.items.iter().any(|i| &i.object == object)
            || d.selected_body_rows().iter().any(|b| &b.id == object));
    let args = if all {
        Value::Null
    } else {
        json!({ "object": object.to_string() })
    };
    let mut item = MenuItem::new(words::ISOLATE.text(), "isolate", "selection.isolate", args);
    item.key_for = Some("selection.isolate");
    if all { item.many().into() } else { item.into() }
}

/// What right-clicking a row of the feature tree offers while a sketch is
/// open: the other sketches and the planes show and hide, so a sketch a
/// feature absorbed can be shown to pick from.
pub fn tree_row_in_sketch(d: &OpenDocument, object: &ObjectName) -> Vec<MenuEntry> {
    let open = d.session().and_then(|s| s.sketch.as_ref());
    if !d.hides(object) || open == Some(object) {
        return vec![];
    }
    // H is the model's key: in a sketch it is not offered.
    match visibility(d, object) {
        MenuEntry::Item(item) => vec![item.no_keys().into()],
        separator => vec![separator],
    }
}

/// What right-clicking a row of the feature tree offers.
/// A row inside a component: what applies to it alone, a mate, Fix or Move taking
/// whole components.
pub fn inner_row(
    d: &OpenDocument,
    row: &crate::assembly_panels::InnerRow,
    hidden: bool,
    opens_assembly: bool,
) -> Vec<MenuEntry> {
    let mut out: Vec<MenuEntry> = vec![
        MenuItem::new(
            if opens_assembly {
                words::OPEN_ASSEMBLY.text()
            } else {
                words::OPEN_PART.text()
            },
            "edit",
            "assembly.open_part",
            json!({ "inner": row.part }),
        )
        .into(),
    ];
    // the part or sub-assembly with the whole assembly drawn around it
    if !row.part.missing {
        out.push(
            MenuItem::new(
                words::EDIT_IN_CONTEXT.text(),
                "start-assembly",
                "assembly.edit_in_context",
                json!({ "component": row.top.as_str(), "inner": row.item.path }),
            )
            .into(),
        );
    }
    // several rows inside components selected: every one of them, as H
    // (`assembly.hide` on the picks)
    let picks = d.assembly.as_ref().map_or(&[][..], |v| &v.inner_picks);
    if picks.len() > 1
        && let Some(a) = d.state.assembly.as_ref()
    {
        let (hide, items) = crate::assembly_edit::inner_toggle(a, picks);
        if !items.is_empty() {
            out.push(MenuEntry::Separator);
            out.push(
                MenuItem::new(
                    if hide {
                        words::HIDE.text()
                    } else {
                        words::SHOW.text()
                    },
                    if hide { "hide" } else { "eye" },
                    "assembly.hide",
                    Value::Null,
                )
                .many()
                .into(),
            );
        }
    // nothing to do while what it is inside is hidden, as its row has no eye
    } else if !hidden || row.hidden_itself {
        out.push(MenuEntry::Separator);
        out.push(
            MenuItem::new(
                if hidden {
                    words::SHOW.text()
                } else {
                    words::HIDE.text()
                },
                if hidden { "eye" } else { "hide" },
                "assembly.toggle_inner",
                json!({ "component": row.top.as_str(), "item": row.item }),
            )
            .no_keys()
            .into(),
        );
    }
    if !hidden {
        out.push(zoom_item());
    }
    // a body of the component's own part: its finish in this assembly
    // (prkn.3)
    if let (true, Some(body)) = (row.item.path.is_empty(), row.item.body.as_ref()) {
        let now = d
            .state_showing()
            .body_finishes
            .get(&row.top)
            .and_then(|m| m.get(body))
            .cloned()
            .flatten();
        let (top, id) = (row.top.to_string(), body.to_string());
        let list = look_list(
            d,
            LookKind::Finish,
            now.as_deref(),
            |n| json!({ "kind": "finish", "name": n, "component": top, "bodies": [id] }),
        );
        out.push(MenuEntry::Separator);
        out.push(MenuItem::submenu(words::FINISH.text(), "dock-finishes", list).into());
    }
    out
}

/// A component's face right-clicked in the view (prkn.3, B2's in an
/// assembly): a finish for the face itself, its body and the component, each
/// this assembly's; Remove Face Finish where it has its own.
fn component_face_looks(
    d: &OpenDocument,
    object: &ObjectName,
    element: &cad_core::ids::ElementName,
) -> Vec<MenuEntry> {
    let Some(c) = d
        .state
        .assembly
        .as_ref()
        .and_then(|a| a.component(object))
        .filter(|c| c.sub.is_none() && !c.part.missing)
    else {
        return vec![];
    };
    let showing = d.state_showing();
    let own = showing.faces.iter().find(|f| {
        &f.body == object
            && d.face_finishes
                .at
                .get(&f.face)
                .is_some_and(|at| at.contains(element))
    });
    let (name, e) = (object.to_string(), element.0.clone());
    let face = look_list(
        d,
        LookKind::Finish,
        own.map(|f| f.finish.as_str()),
        |n| json!({ "kind": "finish", "name": n, "component": name, "faces": [e] }),
    );
    let mut out: Vec<MenuEntry> =
        vec![MenuItem::submenu(words::FINISH_OF_THIS_FACE.text(), "select-faces", face).into()];
    let body =
        crate::app_state::face_finishes::faces_bodies(d, object, std::slice::from_ref(element))
            .into_iter()
            .next();
    if let Some(body) = body {
        let label = c
            .own_bodies
            .iter()
            .find(|b| b.name == body)
            .map(|b| b.label.clone())
            .unwrap_or_else(|| body.to_string());
        let now = showing
            .body_finishes
            .get(object)
            .and_then(|m| m.get(&body))
            .cloned()
            .flatten();
        let id = body.to_string();
        let list = look_list(
            d,
            LookKind::Finish,
            now.as_deref(),
            |n| json!({ "kind": "finish", "name": n, "component": name, "bodies": [id] }),
        );
        out.push(
            MenuItem::submenu(
                words::finish_of_label(&label).to_string(),
                "select-bodies",
                list,
            )
            .into(),
        );
    }
    if let Some(f) = own {
        out.push(
            MenuItem::new(
                words::REMOVE_FACE_FINISH.text(),
                "x",
                "look.remove_face_finish",
                json!({ "face": f.face }),
            )
            .no_keys()
            .into(),
        );
    }
    out
}

/// A component's or a mate's row in an assembly: the
/// component menu (Open Part, Fix or Float, Hide or Show, Isolate) and a
/// mate's (Edit Mate, Suppress).
/// A drawing's item right-clicked, in its outliner row or on the canvas: what can be done to it, every row a command the
/// bar, the keys or its panel also run. The item is selected first, so
/// the commands that act on the selection act on it.
pub fn drawing_item(
    e: &crate::drawing_edit::DrawingEditor,
    it: crate::drawing_edit::Node,
) -> Vec<MenuEntry> {
    use crate::drawing_edit::Node;
    use cad_drawing::model::{AnnKind, HiddenLines, TangentEdges};
    let d = &e.drawing;
    let args = match it {
        Node::Sheet(s) => json!({ "sheet": s.0 }),
        Node::View(v) => json!({ "view": v.0 }),
        Node::Ann(a) => json!({ "ann": a.0 }),
    };
    let rename = MenuItem::new(
        words::RENAME.text(),
        "rename",
        "drawing.rename",
        Value::Null,
    );
    // one of several rows selected: Hide and Lock on every one of them,
    // Show and Unlock only when each is hidden or locked
    let rows = e.selected_rows();
    let several = rows.len() > 1;
    let (hidden, locked, args) = if several {
        (
            cad_core::rows::shows(rows.iter().map(|n| d.own_hidden(*n))),
            cad_core::rows::shows(rows.iter().map(|n| d.own_locked(*n))),
            Value::Null,
        )
    } else {
        (d.own_hidden(it), d.own_locked(it), args)
    };
    let hide = MenuItem::new(
        if hidden {
            words::SHOW.text()
        } else {
            words::HIDE.text()
        },
        if hidden { "eye" } else { "hide" },
        "outline.hide",
        args.clone(),
    )
    .no_keys()
    .many();
    let lock = MenuItem::new(
        if locked {
            words::UNLOCK.text()
        } else {
            words::LOCK.text()
        },
        if locked { "lock-open" } else { "lock" },
        "outline.lock",
        args,
    )
    .no_keys()
    .many();
    let delete = MenuItem::new(words::DELETE.text(), "trash", "edit.delete", Value::Null)
        .danger()
        .many();
    // another of it, a sheet with all that is on it: the keys' commands
    let again = || -> [MenuEntry; 3] {
        [
            MenuEntry::Separator,
            MenuItem::new(words::COPY.text(), "copy", "edit.copy", Value::Null)
                .many()
                .into(),
            MenuItem::new(
                words::DUPLICATE.text(),
                "copy",
                "edit.duplicate",
                Value::Null,
            )
            .many()
            .into(),
        ]
    };
    let mut out: Vec<MenuEntry> = Vec::new();
    match it {
        Node::Sheet(s) => {
            out.push(rename.into());
            out.push(
                MenuItem::new(
                    words::SHEET_PROPERTIES.text(),
                    "d-props",
                    "drawing.select",
                    json!({ "sheet": s.0 }),
                )
                .into(),
            );
            // its sheet template; a template's own sheet
            // has none
            if d.sheet(s).is_some_and(|x| x.own.is_none()) {
                out.push(
                    MenuItem::new(
                        words::SHEET_TEMPLATE.text(),
                        "d-format",
                        "sheet.template",
                        json!({ "sheet": s.0 }),
                    )
                    .into(),
                );
            }
            out.extend(again());
            out.push(MenuEntry::Separator);
            let mut delete = delete;
            // the last sheet stays
            if d.sheets.len() < 2 {
                // the reason where its key would be
                delete = delete.no_keys();
                delete.enabled = false;
                delete.note = Some(words::ONLY_SHEET.text().to_owned());
            }
            out.push(delete.into());
        }
        Node::View(v) => {
            let Some(view) = d.view(v) else {
                return vec![];
            };
            // the part or assembly it shows, in its tab
            out.push(
                MenuItem::new(
                    words::OPEN.text(),
                    "open",
                    "drawing.open_model",
                    json!({ "view": v.0 }),
                )
                .no_keys()
                .into(),
            );
            out.push(MenuEntry::Separator);
            out.push(
                MenuItem::new(
                    words::MOVE.text(),
                    "move-bodies",
                    "drawing.grab",
                    Value::Null,
                )
                .many()
                .into(),
            );
            out.push(rename.into());
            out.push(MenuEntry::Separator);
            // a flat pattern hides nothing and has no smooth edges
            let flat = matches!(view.kind, cad_drawing::model::ViewKind::Flat { .. });
            // several views: Show where any of them has them removed, as the
            // command does to them all
            let views: Vec<&cad_drawing::model::View> = if several {
                rows.iter()
                    .filter_map(|n| match n {
                        Node::View(v) => d.view(*v),
                        _ => None,
                    })
                    .collect()
            } else {
                vec![view]
            };
            let lines_removed = views.iter().any(|v| v.hidden_lines == HiddenLines::Removed);
            let tangent_removed = views.iter().any(|v| v.tangent == TangentEdges::Removed);
            if !flat {
                out.push(
                    MenuItem::new(
                        if lines_removed {
                            words::SHOW_HIDDEN_LINES.text()
                        } else {
                            words::REMOVE_HIDDEN_LINES.text()
                        },
                        "d-hidden",
                        "drawing.toggle_hidden_lines",
                        Value::Null,
                    )
                    .many()
                    .into(),
                );
                out.push(
                    MenuItem::new(
                        if tangent_removed {
                            words::SHOW_TANGENT_EDGES.text()
                        } else {
                            words::REMOVE_TANGENT_EDGES.text()
                        },
                        "d-tangent",
                        "drawing.toggle_tangent_edges",
                        Value::Null,
                    )
                    .many()
                    .into(),
                );
            }
            // which configuration of its part it shows
            if let Some(link) = d.model(view.model) {
                let part_open = e.models.get(&view.model).is_some_and(|m| !m.missing);
                let children = drawing_configurations(link, part_open, json!({ "view": v.0 }));
                if !children.is_empty() {
                    let mut item = MenuItem::submenu(
                        words::CONFIGURATION.text(),
                        "dock-configurations",
                        children,
                    );
                    item.keys = link.configuration_used().map(|c| c.name.clone());
                    out.push(item.into());
                }
            }
            // and which of its display states
            if let Some(choices) = crate::drawing_panels::state_choices(d, view) {
                let mut shows = None;
                let children = choices
                    .into_iter()
                    .map(|(name, id, on)| {
                        if on {
                            shows = Some(name.clone());
                        }
                        let mut item = MenuItem::new(
                            name,
                            "dock-states",
                            "drawing.set",
                            json!({ "target": "view", "view": v.0, "prop": "display_state",
                                    "value": id }),
                        )
                        .no_keys();
                        item.checked = on;
                        item.into()
                    })
                    .collect();
                let mut item =
                    MenuItem::submenu(words::DISPLAY_STATE.text(), "dock-states", children);
                item.keys = shows;
                out.push(item.into());
            }
            // and which of its exploded views
            if let Some(choices) = crate::drawing_panels::exploded_choices(d, view) {
                let mut shows = None;
                let children = choices
                    .into_iter()
                    .map(|(name, id, on)| {
                        if on {
                            shows = Some(name.clone());
                        }
                        let mut item = MenuItem::new(
                            name,
                            "exploded-view",
                            "drawing.set",
                            json!({ "target": "view", "view": v.0, "prop": "exploded",
                                    "value": id }),
                        )
                        .no_keys();
                        item.checked = on;
                        item.into()
                    })
                    .collect();
                let mut item = MenuItem::submenu(
                    cad_words::ui::drawing_panels::EXPLODED_VIEW.text(),
                    "exploded-view",
                    children,
                );
                item.keys = shows;
                out.push(item.into());
            }
            if view.aligned && view.kind.parent().is_some() {
                out.push(
                    MenuItem::new(
                        words::BREAK_ALIGNMENT.text(),
                        "snap-align",
                        "drawing.break_alignment",
                        Value::Null,
                    )
                    .many()
                    .into(),
                );
            }
            out.push(MenuEntry::Separator);
            out.push(hide.into());
            out.push(lock.into());
            out.extend(again());
            out.push(MenuEntry::Separator);
            out.push(delete.into());
        }
        Node::Ann(a) => {
            let Some(ann) = d.annotation(a) else {
                return vec![];
            };
            out.push(rename.into());
            if matches!(ann.kind, AnnKind::Dimension(_)) && !ann.anchors().is_empty() {
                out.push(
                    MenuItem::new(
                        words::RE_ATTACH_2.text(),
                        "d-reattach",
                        "annotate.reattach",
                        Value::Null,
                    )
                    .into(),
                );
            }
            if let AnnKind::Symbol(s) = &ann.kind {
                use cad_words::ui::drawing_symbols as symbol_words;
                out.push(
                    MenuItem::new(
                        symbol_words::ATTACH_TO.text(),
                        "d-reattach",
                        crate::drawing_symbols::command_of(&s.what),
                        json!({ "attach": a.0 }),
                    )
                    .no_keys()
                    .into(),
                );
                if e.takes_leaders(a) {
                    out.push(
                        MenuItem::new(
                            symbol_words::ADD_LEADER.text(),
                            "d-note",
                            "note.add_leader",
                            Value::Null,
                        )
                        .into(),
                    );
                }
            }
            out.push(MenuEntry::Separator);
            out.push(hide.into());
            out.push(lock.into());
            out.extend(again());
            out.push(MenuEntry::Separator);
            out.push(delete.into());
        }
    }
    out
}

/// The labels of a menu's items, in order (tests and the harness).
pub fn labels(menu: &[MenuEntry]) -> Vec<String> {
    menu.iter()
        .filter_map(|e| match e {
            MenuEntry::Item(i) => Some(i.label.clone()),
            MenuEntry::Separator => None,
        })
        .collect()
}

pub fn assembly_row(d: &OpenDocument, object: &ObjectName) -> Vec<MenuEntry> {
    let Some(a) = &d.state.assembly else {
        return vec![];
    };
    let name = object.to_string();
    // a component pattern: edited, renamed, deleted with its copies
    if a.patterns.iter().any(|p| &p.name == object) {
        // what shows is its copies', as H has it
        let hidden = cad_core::rows::shows(
            crate::assembly_state::pattern_copies(d, object).map(|c| !c.visible),
        );
        return vec![
            MenuItem::new(
                words::EDIT_PATTERN.text(),
                "edit",
                "assembly.edit_pattern",
                json!({ "pattern": name }),
            )
            .views(words::VIEW_PATTERN.text())
            .into(),
            MenuEntry::Separator,
            MenuItem::new(
                if hidden {
                    words::SHOW.text()
                } else {
                    words::HIDE.text()
                },
                if hidden { "eye" } else { "hide" },
                "assembly.hide",
                Value::Null,
            )
            .many()
            .into(),
            MenuItem::new(
                words::ISOLATE.text(),
                "isolate",
                "assembly.isolate",
                Value::Null,
            )
            .many()
            .into(),
            zoom_item(),
            MenuEntry::Separator,
            MenuItem::new(
                words::RENAME.text(),
                "rename",
                "assembly.rename",
                json!({ "object": name }),
            )
            .into(),
            MenuEntry::Separator,
            MenuItem::new(words::DELETE.text(), "trash", "edit.delete", Value::Null)
                .danger()
                .many()
                .into(),
        ];
    }
    if let Some(c) = a.component(object) {
        // one of several selected: what acts on each of them is said for
        // them all, by the same rule as its key
        let many = several(d);
        let comps = crate::assembly_state::selected_components(d);
        let all = |f: &dyn Fn(&cad_core::assembly::Component) -> bool| {
            cad_core::rows::shows(comps.iter().filter_map(|n| a.component(n)).map(|c| f(c)))
        };
        // a pattern's copy: its pattern places it, uses what its seed uses
        // and goes with it
        let copy = c.pattern.as_ref();
        // a part not found is located first
        let mut out: Vec<MenuEntry> = vec![if c.part.missing {
            MenuItem::new(
                words::LOCATE.text(),
                "folder",
                "assembly.locate_part",
                json!({ "component": name }),
            )
            .into()
        } else {
            MenuItem::new(
                if c.sub.is_some() {
                    words::OPEN_ASSEMBLY.text()
                } else {
                    words::OPEN_PART.text()
                },
                "edit",
                "assembly.open_part",
                json!({ "component": name }),
            )
            .into()
        }];
        // the part in Part mode, or the sub-assembly in its tab, the
        // assembly drawn around it
        if !c.part.missing {
            out.push(
                MenuItem::new(
                    words::EDIT_IN_CONTEXT.text(),
                    "start-assembly",
                    "assembly.edit_in_context",
                    json!({ "component": name }),
                )
                .into(),
            );
        }
        out.push(MenuEntry::Separator);
        if let Some(x) = copy {
            out.push(
                MenuItem::new(
                    words::EDIT_PATTERN.text(),
                    "edit",
                    "assembly.edit_pattern",
                    json!({ "pattern": x.pattern.to_string() }),
                )
                .views(words::VIEW_PATTERN.text())
                .into(),
            );
            // left out, by its place
            out.push(
                MenuItem::new(
                    words::SKIP_INSTANCE.text(),
                    "hide",
                    "assembly.skip_instance",
                    json!({ "component": name }),
                )
                .into(),
            );
        } else {
            // Float only when every one selected is fixed
            let fixed = if many { all(&|c| c.fixed) } else { c.fixed };
            out.push(if fixed {
                MenuItem::new(words::FLOAT.text(), "float", "assembly.float", Value::Null)
                    .many()
                    .into()
            } else {
                MenuItem::new(words::FIX.text(), "fix", "assembly.fix", Value::Null)
                    .many()
                    .into()
            });
            // a sub-assembly something moves in; one flexible already goes back
            // to rigid whatever moves in it now
            let every = |f: &dyn Fn(&cad_core::assembly::Component) -> bool| match many {
                true => all(f),
                false => f(c),
            };
            let flexible = |c: &cad_core::assembly::Component| c.part.flexible.is_some();
            let moves = |c: &cad_core::assembly::Component| {
                let part = a.parts.get(&c.part.key());
                c.sub.is_some() && !flexible(c) && part.is_some_and(|p| p.moves)
            };
            if every(&flexible) {
                out.push(
                    MenuItem::new(
                        words::MAKE_RIGID.text(),
                        "rigid",
                        "assembly.make_rigid",
                        Value::Null,
                    )
                    .many()
                    .into(),
                );
            } else if every(&moves) {
                out.push(
                    MenuItem::new(
                        words::MAKE_FLEXIBLE.text(),
                        "flexible",
                        "assembly.make_flexible",
                        Value::Null,
                    )
                    .many()
                    .into(),
                );
            }
        }
        // several: every one of them, as H, Show only when each is hidden
        if many {
            let show = all(&|c| !c.visible);
            out.push(
                MenuItem::new(
                    if show {
                        words::SHOW.text()
                    } else {
                        words::HIDE.text()
                    },
                    if show { "eye" } else { "hide" },
                    "assembly.hide",
                    Value::Null,
                )
                .many()
                .into(),
            );
        } else {
            let mut hide = MenuItem::new(
                if c.visible {
                    words::HIDE.text()
                } else {
                    words::SHOW.text()
                },
                if c.visible { "hide" } else { "eye" },
                "assembly.toggle_visible",
                json!({ "component": name }),
            );
            // a right-click selects it, so H does the same
            hide.key_for = Some("assembly.hide");
            out.push(hide.into());
        }
        out.push(
            MenuItem::new(
                words::ISOLATE.text(),
                "isolate",
                "assembly.isolate",
                Value::Null,
            )
            .many()
            .into(),
        );
        out.push(zoom_item());
        // for modelling: clicks go through it; Make Opaque
        // only when every one selected is see-through, as the command has it
        let see_through = d.assembly.as_ref().is_some_and(|v| {
            if many {
                cad_core::rows::shows(comps.iter().map(|c| v.transparent.contains(c)))
            } else {
                v.transparent.contains(object)
            }
        });
        out.push(
            MenuItem::new(
                if see_through {
                    words::MAKE_OPAQUE.text()
                } else {
                    words::MAKE_TRANSPARENT.text()
                },
                "transparent",
                "assembly.transparent",
                Value::Null,
            )
            .many()
            .into(),
        );
        // the state of its part it shows, and a finish over its part's,
        // both the state showing's. Several selected: Configuration › and
        // Display State › when every one uses this one's part, as their
        // lists are its; Finish › for any; Material › when every one is a
        // part.
        if !c.part.missing {
            // this one first, then the others selected
            let mut sel = vec![c];
            if many {
                sel.extend(
                    comps
                        .iter()
                        .filter(|n| **n != c.name)
                        .filter_map(|n| a.component(n)),
                );
            }
            let found = sel.iter().all(|x| !x.part.missing);
            let same_part = found && sel.iter().all(|x| same_model(&x.part, &c.part));
            let mut looks: Vec<MenuEntry> = vec![];
            if same_part && sel.iter().all(|x| x.pattern.is_none()) {
                looks.extend(component_configuration(d, c, &sel));
            }
            if same_part {
                looks.extend(component_state(d, c, &sel));
            }
            if found {
                looks.push(component_finish(d, &sel).into());
            }
            // the part's material, set in the part
            if found && sel.iter().all(|x| x.sub.is_none()) {
                looks.push(component_material(d, &sel));
            }
            out.extend(if many { all_many(looks) } else { looks });
            out.push(component_mesh(d, c));
        }
        // the assembly's own components alone: a row inside
        // a sub-assembly has a menu of its own, and a pattern's copy goes
        // with its seed; in the configuration showing, as Suppress always is
        if copy.is_none() {
            // several: each of them that is no pattern's copy, Unsuppress
            // only when every one is suppressed
            let (out_now, names): (bool, Vec<String>) = if many {
                let own: Vec<&cad_core::assembly::Component> = comps
                    .iter()
                    .filter_map(|n| a.component(n))
                    .filter(|c| c.pattern.is_none())
                    .collect();
                (
                    cad_core::rows::shows(own.iter().map(|c| c.out())),
                    own.iter().map(|c| c.name.to_string()).collect(),
                )
            } else {
                (c.out(), vec![name.clone()])
            };
            out.push(
                MenuItem::new(
                    if out_now {
                        words::UNSUPPRESS.text()
                    } else {
                        words::SUPPRESS.text()
                    },
                    "ban",
                    "assembly.suppress_component",
                    json!({ "components": names }),
                )
                .many()
                .into(),
            );
        }
        if copy.is_none() {
            out.push(
                MenuItem::new(words::MATE.text(), "mate", "assembly.mate", Value::Null).into(),
            );
        }
        // a whole part of two or more solid bodies: each
        // body a part of its own; no pattern's seed or copy
        let seed = a.patterns.iter().any(|p| p.seeds.contains(object));
        if copy.is_none()
            && !seed
            && c.body.is_none()
            && c.sub.is_none()
            && !c.part.missing
            && c.own_bodies.iter().filter(|b| !b.surface).count() >= 2
        {
            let mut split = MenuItem::new(
                words::SPLIT_PART.text(),
                "cut-bodies",
                "assembly.split_part",
                json!({ "component": name }),
            );
            // only a body that is its own part is split off
            if !c.own_bodies.iter().any(|b| b.own) {
                split.enabled = false;
                // (a sentence: in its tooltip, or its name is cut off)
                split.note = Some(words::NO_BODY_IS_ITS_OWN_PART.text().into());
            }
            out.push(split.into());
        }
        // kept in this assembly's file, or in one of its own; an algorithmic part's file is its script
        {
            use cad_words::ui::virtual_docs as virtual_words;
            let algo = c
                .part
                .path
                .as_deref()
                .is_some_and(|p| p.extension().is_some_and(|x| x == cad_brand::ALGO_EXT));
            if c.part.inside {
                out.push(
                    MenuItem::new(
                        virtual_words::SAVE_TO_ITS_OWN_FILE.text(),
                        "file",
                        "assembly.save_out",
                        json!({ "component": name }),
                    )
                    .into(),
                );
            } else if copy.is_none() && !c.part.missing && !algo {
                let mut make = MenuItem::new(
                    virtual_words::MAKE_VIRTUAL.text(),
                    "part",
                    "assembly.make_virtual",
                    json!({ "component": name }),
                );
                make.note = Some(virtual_words::MAKE_VIRTUAL_TIP.text().into());
                out.push(make.into());
            }
        }
        // what is selected, or this one
        out.push(
            MenuItem::new(
                crate::sub_assembly::MAKE.text(),
                "make-sub-assembly",
                "assembly.make_sub_assembly",
                Value::Null,
            )
            .many()
            .into(),
        );
        if c.sub.is_some() && copy.is_none() && !seed && !c.part.missing {
            out.push(
                MenuItem::new(
                    crate::sub_assembly::DISSOLVE.text(),
                    "dissolve-sub-assembly",
                    "assembly.dissolve_sub_assembly",
                    json!({ "component": name }),
                )
                .into(),
            );
        }
        out.push(
            MenuItem::new(
                words::RENAME.text(),
                "rename",
                "assembly.rename",
                json!({ "object": name }),
            )
            .into(),
        );
        // another of it, following the pointer; a part not
        // found has nothing to copy
        if !c.part.missing {
            out.push(MenuEntry::Separator);
            out.push(
                MenuItem::new(words::COPY.text(), "copy", "edit.copy", Value::Null)
                    .many()
                    .into(),
            );
            out.push(
                MenuItem::new(
                    words::DUPLICATE.text(),
                    "copy",
                    "edit.duplicate",
                    Value::Null,
                )
                .many()
                .into(),
            );
        }
        // a copy goes with a smaller count, its seed or its pattern
        if copy.is_none() {
            out.push(MenuEntry::Separator);
            out.push(
                MenuItem::new(words::DELETE.text(), "trash", "edit.delete", Value::Null)
                    .danger()
                    .many()
                    .into(),
            );
        }
        return out;
    }
    if let Some(m) = a.mate(object) {
        // what it mates is gone: the same tool, picking what takes its place
        let broken = matches!(m.status, cad_core::assembly::MateStatus::Broken { .. });
        // waiting on a component suppressed: its own
        // Suppress cannot bring it back, the component's Unsuppress does
        let waits_on = [&m.first, &m.second]
            .into_iter()
            .filter_map(|r| a.component(&r.component))
            .find(|c| c.out())
            .map(|c| c.display_name());
        // several: each mate selected, Unsuppress only when every one is
        // suppressed, as the command has it
        let off = if several(d) {
            cad_core::rows::shows(
                d.selection
                    .items
                    .iter()
                    .filter_map(|i| a.mate(&i.object))
                    .map(|m| m.suppressed),
            )
        } else {
            m.suppressed
        };
        let mut suppress = MenuItem::new(
            if off {
                words::UNSUPPRESS.text()
            } else {
                words::SUPPRESS.text()
            },
            "ban",
            "assembly.suppress_mate",
            Value::Null,
        )
        .many();
        if let Some(c) = waits_on {
            suppress.enabled = false;
            suppress.note = Some(words::it_waits_for_c_which_is(&c).to_string());
        }
        let out = vec![
            MenuItem::new(
                if broken {
                    words::RE_ATTACH_2.text()
                } else {
                    words::EDIT_MATE.text()
                },
                if broken { "d-reattach" } else { "edit" },
                "assembly.edit_mate",
                json!({ "mate": name }),
            )
            .views(words::VIEW_MATE.text())
            .into(),
            suppress.into(),
            zoom_item(),
            MenuItem::new(
                words::RENAME.text(),
                "rename",
                "assembly.rename",
                json!({ "object": name }),
            )
            .into(),
            MenuEntry::Separator,
            MenuItem::new(words::DELETE.text(), "trash", "edit.delete", Value::Null)
                .danger()
                .many()
                .into(),
        ];
        return out;
    }
    vec![]
}

/// The rows of a component's configuration choice: whose they are and
/// where the choice is kept, The Part's Default saying which that is,
/// then each of the part's configurations, the one this use is ticked.
/// `id`: the assembly's configuration the choice is for (none: the one
/// showing). Empty where its part has one configuration.
pub fn component_use(
    d: &OpenDocument,
    component: &ObjectName,
    id: Option<cad_core::ids::ConfigurationId>,
) -> Vec<MenuEntry> {
    let Some(a) = &d.state.assembly else {
        return vec![];
    };
    let Some(c) = a.component(component) else {
        return vec![];
    };
    // one its part no longer has is picked again from here, though the part
    // is down to one configuration
    let lost = c.missing_configuration.as_ref();
    let Some(l) = d
        .use_of(c)
        .filter(|l| !l.configurations.is_empty() || lost.is_some())
    else {
        return vec![];
    };
    // what it names in that configuration of the assembly: the table's
    // cell for one that is not showing
    let showing = d.configuration_showing().map(|x| x.id);
    let named = match id.filter(|i| Some(*i) != showing) {
        Some(i) => d
            .pane
            .configuration_table
            .as_ref()
            .and_then(|t| {
                let col = t.configurations.iter().position(|x| *x == i)?;
                let row = t.uses.iter().find(|r| &r.component == component)?;
                row.cells.get(col).copied()
            })
            .unwrap_or(c.part.configuration),
        None => c.part.configuration,
    };
    // names one the part lacks: nothing is ticked, the default standing in
    let stands_in = named.is_some_and(|n| !l.configurations.iter().any(|x| x.id == n));
    let named = named.filter(|n| l.configurations.iter().any(|x| x.id == *n));
    let of = id
        .and_then(|i| d.configurations().iter().find(|x| x.id == i))
        .or(d.configuration_showing())
        .map(|x| x.name.clone());
    let whose = match of {
        Some(of) => {
            words::display_name_label_s_in_of(&c.display_name(), &c.part.label, &of).to_string()
        }
        None => words::display_name_label_s(&c.display_name(), &c.part.label).to_string(),
    };
    let item = |label: String, icon: &'static str, to: Option<u64>, keys: Option<String>| {
        let mut args = json!({ "components": [component.to_string()], "configuration": to });
        if let Some(i) = id {
            args["id"] = json!(i.0);
        }
        let mut item = MenuItem::new(label, icon, "configuration.use", args).no_keys();
        item.keys = keys;
        item.checked = !stands_in && named.map(|n| n.0) == to;
        MenuEntry::from(item)
    };
    let default = l.configurations.iter().find(|x| x.default);
    let mut out = vec![heading_item(whose)];
    if stands_in {
        out.push(heading_item(match lost.filter(|n| !n.is_empty()) {
            Some(name) if id.is_none() => words::the_part_no_longer_has_name(&name).to_string(),
            _ => words::THE_PART_NO_LONGER_HAS_THE.text().to_owned(),
        }));
    }
    out.extend([
        MenuEntry::Separator,
        item(
            words::THE_PARTS_DEFAULT.text().into(),
            "star-fill",
            None,
            default.map(|x| x.name.clone()),
        ),
        MenuEntry::Separator,
    ]);
    // a display-only one only in the assembly's own display-only ones
    let display_here = d.display_only(id);
    for x in &l.configurations {
        let mut entry = item(
            x.name.clone(),
            "dock-configurations",
            Some(x.id.0),
            x.display_only
                .then(|| words::DISPLAY_ONLY_NOTE.text().to_owned()),
        );
        if x.display_only
            && !display_here
            && let MenuEntry::Item(i) = &mut entry
        {
            i.enabled = false;
        }
        out.push(entry);
    }
    out
}

/// A component's Configuration ›: [`component_use`] beside its row, the
/// one it uses said on the row. Several of one part (`sel`, `c` among
/// them): the choice goes to them all, ticked and said
/// only where every one uses the same.
fn component_configuration(
    d: &OpenDocument,
    c: &cad_core::assembly::Component,
    sel: &[&cad_core::assembly::Component],
) -> Option<MenuEntry> {
    let mut children = component_use(d, &c.name, None);
    if children.is_empty() {
        return None;
    }
    let alike = sel.iter().all(|x| {
        x.part.configuration == c.part.configuration
            && x.missing_configuration == c.missing_configuration
    });
    if sel.len() > 1 {
        let names: Vec<String> = sel.iter().map(|x| x.name.to_string()).collect();
        // whose they are, the first heading, for them all; what this one
        // uses, a heading after it, only where every one uses the same
        let mut headings = 0;
        children.retain_mut(|e| {
            let MenuEntry::Item(i) = e else { return true };
            match &mut i.command {
                Some(("configuration.use", args)) => {
                    args["components"] = json!(names);
                    i.checked &= alike;
                    true
                }
                None if i.children.is_empty() => {
                    headings += 1;
                    if headings == 1 {
                        let them = words::count_components(&sel.len()).to_string();
                        i.label = i.label.replacen(&c.display_name(), &them, 1);
                    }
                    headings == 1 || alike
                }
                _ => true,
            }
        });
    }
    let mut item = MenuItem::submenu(words::CONFIGURATION.text(), "dock-configurations", children);
    item.keys = d
        .use_of(c)
        .and_then(|l| l.configuration_name())
        .filter(|_| alike)
        .map(str::to_owned);
    Some(item.into())
}

/// The configurations of its part a drawing's model shows, to pick from, as a component's in an assembly ([`component_use`]):
/// The Part's Default first. `target` names what picks: `{"view": n}` (it
/// and the views hanging from it) or `{"model": n}` (every view of it).
pub fn drawing_configurations(
    link: &cad_drawing::model::ModelLink,
    part_open: bool,
    target: Value,
) -> Vec<MenuEntry> {
    let lost = link.configuration_missing(part_open);
    if link.configurations.len() < 2 && !lost {
        return vec![];
    }
    // the message's choice
    let what = if link.assembly { "assembly" } else { "part" };
    let named = link
        .configuration
        .filter(|id| link.configurations.iter().any(|c| c.id == *id));
    let item = |label: String, icon: &'static str, to: Option<u64>, keys: Option<String>| {
        let mut args = target.clone();
        args["configuration"] = json!(to);
        let mut item = MenuItem::new(label, icon, "drawing.view_configuration", args).no_keys();
        item.keys = keys;
        item.checked = !lost && named.map(|n| n.0) == to;
        MenuEntry::from(item)
    };
    let default = link.configurations.iter().find(|c| c.default);
    let mut out = vec![heading_item(words::label_s(&link.label).to_string())];
    if lost {
        out.push(heading_item(
            match link.configuration_name.as_deref().filter(|n| !n.is_empty()) {
                Some(name) => words::the_what_no_longer_has_name(&name, &what).to_string(),
                None => words::the_what_no_longer_has_the(&what).to_string(),
            },
        ));
    }
    out.extend([
        MenuEntry::Separator,
        item(
            if link.assembly {
                words::THE_ASSEMBLYS_DEFAULT.text().into()
            } else {
                words::THE_PARTS_DEFAULT.text().into()
            },
            "star-fill",
            None,
            default.map(|c| c.name.clone()),
        ),
        MenuEntry::Separator,
    ]);
    for c in &link.configurations {
        out.push(item(
            c.name.clone(),
            "dock-configurations",
            Some(c.id.0),
            None,
        ));
    }
    out
}

/// A row of a menu that only says what the rows under it are about.
pub(crate) fn heading_item(label: String) -> MenuEntry {
    MenuItem {
        label,
        icon: None,
        command: None,
        key_for: None,
        keys: None,
        enabled: false,
        note: None,
        danger: false,
        checked: false,
        children: vec![],
        many: false,
        views: None,
    }
    .into()
}

/// A component's Mesh Quality ›: Normal or Fast for the
/// components selected, its own ticked, and where its part is used more than
/// once, either for every use of it at once.
/// Whether two components use the same part or sub-assembly, whichever
/// configuration each uses: the same file, or one never saved by its name.
pub(crate) fn same_model(
    a: &cad_core::assembly::PartLink,
    b: &cad_core::assembly::PartLink,
) -> bool {
    match (
        a.path.is_some() || a.uid.is_some(),
        b.path.is_some() || b.uid.is_some(),
    ) {
        (true, true) => crate::assembly_state::is_linked(&a.path, &a.uid, b),
        (false, false) => a.label == b.label,
        _ => false,
    }
}

/// The Material › of components that are parts (`sel`): a material set in
/// each one's part, each part once, as a step of its own Undo. Ticked
/// where every body of them has the same.
fn component_material(d: &OpenDocument, sel: &[&cad_core::assembly::Component]) -> MenuEntry {
    let mut parts: Vec<&cad_core::assembly::PartLink> = vec![];
    for x in sel {
        if !parts.iter().any(|p| same_model(&x.part, p)) {
            parts.push(&x.part);
        }
    }
    let mut bodies = sel
        .iter()
        .filter_map(|x| d.assembly.as_ref()?.linked.get(&x.part.key()))
        .flat_map(|l| l.bodies.iter());
    let now = bodies
        .next()
        .and_then(|first| {
            let m = first.material.clone();
            bodies.all(|b| b.material == m).then_some(m)
        })
        .flatten();
    let comps: Vec<String> = sel.iter().map(|x| x.name.to_string()).collect();
    let material = look_list(d, LookKind::Material, now.as_deref(), |n| {
        match comps.as_slice() {
            [one] => json!({ "kind": "material", "name": n, "component": one }),
            all => json!({ "kind": "material", "name": n, "components": all }),
        }
    });
    let label = match parts.as_slice() {
        [one] => words::material_of_label(&one.label).to_string(),
        all => words::material_of_count_parts(&all.len()).to_string(),
    };
    MenuItem::submenu(label, "dock-materials", material).into()
}

fn component_mesh(d: &OpenDocument, c: &cad_core::assembly::Component) -> MenuEntry {
    use cad_core::assembly::MeshLevel;
    let mut children = vec![];
    for level in MeshLevel::ALL {
        let mut item = MenuItem::new(
            level.name(),
            "performance",
            "assembly.mesh_level",
            json!({ "level": level.name() }),
        )
        .no_keys()
        .many();
        item.checked = c.mesh == level;
        children.push(MenuEntry::from(item));
    }
    let uses = d
        .state
        .assembly
        .as_ref()
        .map_or(0, |a| a.instances(&c.part).count());
    if uses > 1 {
        children.push(MenuEntry::Separator);
        for level in MeshLevel::ALL {
            children.push(
                MenuItem::new(
                    words::name_for_all_uses_label(&c.part.label, &level.name(), &uses).to_string(),
                    "performance",
                    "assembly.mesh_level",
                    json!({ "level": level.name(), "every_use_of": c.name.to_string() }),
                )
                .no_keys()
                .into(),
            );
        }
    }
    let mut out = MenuItem::submenu(words::MESH_QUALITY.text(), "performance", children).many();
    out.keys = Some(c.mesh.name().to_owned());
    out.into()
}

/// A row of an assembly's Part Performance right-clicked:
/// Normal or Fast for its components, the level they have ticked, and where
/// its part is used beyond them (at the other level), either for every use.
pub fn performance_use(d: &OpenDocument, r: &crate::evaluate::UseRow) -> Vec<MenuEntry> {
    use cad_core::assembly::MeshLevel;
    let Some(a) = d.state.assembly.as_ref() else {
        return vec![];
    };
    let Some(c) = r.components.first().and_then(|n| a.component(n)) else {
        return vec![];
    };
    let these: Vec<String> = r.components.iter().map(|n| n.to_string()).collect();
    let mut out = vec![
        heading_item(match these.len() {
            1 => words::mesh_quality_of_display_name(&c.display_name()).to_string(),
            n => words::mesh_quality_of_n_label(&r.label, &n).to_string(),
        }),
        MenuEntry::Separator,
    ];
    for level in MeshLevel::ALL {
        out.push(
            MenuItem::new(
                level.name(),
                "performance",
                "assembly.mesh_level",
                json!({ "level": level.name(), "components": these }),
            )
            .no_keys()
            .checked(r.level == level)
            .into(),
        );
    }
    let uses = a.instances(&c.part).count();
    if uses > these.len() {
        out.push(MenuEntry::Separator);
        for level in MeshLevel::ALL {
            out.push(
                MenuItem::new(
                    words::name_for_all_uses_label(&c.part.label, &level.name(), &uses).to_string(),
                    "performance",
                    "assembly.mesh_level",
                    json!({ "level": level.name(), "every_use_of": c.name.to_string() }),
                )
                .no_keys()
                .into(),
            );
        }
    }
    out
}

/// A component's Display State ›: its part's states, or a sub-assembly's, the one it shows in the assembly's state showing
/// checked; none where it has none to say. Several of
/// one part (`sel`, `c` among them): the state goes to
/// them all, ticked and said only where every one shows the same.
fn component_state(
    d: &OpenDocument,
    c: &cad_core::assembly::Component,
    sel: &[&cad_core::assembly::Component],
) -> Option<MenuEntry> {
    let l = d.linked_of(c)?;
    let states = l.states.as_ref()?;
    let shown = l.state(d.shows_of(&c.name))?;
    let alike = sel
        .iter()
        .all(|x| d.part_state_of(x).map(|s| s.id) == Some(shown.id));
    let names: Vec<String> = sel.iter().map(|x| x.name.to_string()).collect();
    let target = |state: cad_core::display_states::StateId| match names.as_slice() {
        [one] => json!({ "component": one, "state": state }),
        all => json!({ "components": all, "state": state }),
    };
    let mut children = vec![
        heading_item(
            words::label_s_states_in_name(&c.part.label, &d.state_showing().name).to_string(),
        ),
        MenuEntry::Separator,
    ];
    for s in &states.states {
        // the part's default starred, as in its Display states panel
        let icon = if states.is_default(s.id) {
            "star-fill"
        } else {
            "dock-states"
        };
        children.push(
            MenuItem::new(
                s.name.clone(),
                icon,
                "assembly.component_state",
                target(s.id),
            )
            .no_keys()
            .checked(alike && s.id == shown.id)
            .into(),
        );
    }
    let mut item = MenuItem::submenu(words::DISPLAY_STATE.text(), "dock-states", children);
    item.keys = alike.then(|| shown.name.clone());
    Some(item.into())
}

/// A component's Finish ›: as its part has them, Raw, or a finish over
/// them, in the assembly's state showing. Several
/// (`sel`): the finish goes to them all, ticked and said
/// only where every one has the same.
fn component_finish(d: &OpenDocument, sel: &[&cad_core::assembly::Component]) -> MenuItem {
    use cad_core::materials::LookKind;
    /// Past this many the menu lists those this assembly sets only.
    const ALL_UP_TO: usize = 16;
    let c = sel[0];
    let showing = d.state_showing();
    let of = |x: &cad_core::assembly::Component| showing.finish_over(&x.name, x.seed());
    let now = of(c);
    let alike = sel.iter().all(|x| of(x) == now);
    // by id, each with its label
    let lib = d.library();
    let names = d.look_choices(LookKind::Finish);
    let many = names.len() > ALL_UP_TO;
    let is = |a: Option<&str>, b: Option<&str>| match (a, b) {
        (Some(a), Some(b)) => lib.same(LookKind::Finish, a, b),
        (a, b) => a == b,
    };
    let comps: Vec<String> = sel.iter().map(|x| x.name.to_string()).collect();
    let target = || match comps.as_slice() {
        [one] => json!({ "component": one }),
        all => json!({ "components": all }),
    };
    let item = |label: &str, finish: Option<&str>| -> MenuEntry {
        let mut args = target();
        args["finish"] = json!(finish);
        MenuItem::new(label, "circle", "assembly.component_finish", args)
            .no_keys()
            .checked(alike && now.is_some_and(|f| is(f.as_deref(), finish)))
            .into()
    };
    let whose = match sel {
        [one] => {
            words::display_name_s_finish_in_name(&one.display_name(), &showing.name).to_string()
        }
        all => words::count_components_finish_in_name(&all.len(), &showing.name).to_string(),
    };
    // Reset Finish: the finish set here taken out, each one then as its
    // part's, or a sub-assembly's own state, has it; greyed where none is
    // set
    let mut reset_args = target();
    reset_args["part"] = json!(true);
    let mut reset = MenuItem::new(
        words::RESET_FINISH.text(),
        "undo",
        "assembly.component_finish",
        reset_args,
    )
    .no_keys();
    if !sel.iter().any(|x| showing.finishes.contains_key(&x.name)) {
        reset.enabled = false;
        reset.note = Some(words::no_finish_is_set_in_name(&showing.name).to_string());
    }
    let mut children = vec![
        heading_item(whose),
        MenuEntry::Separator,
        reset.into(),
        item(words::RAW.text(), None),
    ];
    let used = |n: &str| {
        d.display
            .states
            .iter()
            .any(|s| s.finishes.values().any(|f| is(f.as_deref(), Some(n))))
    };
    for (id, label) in &names {
        if !many || used(id) {
            children.push(item(label, Some(id)));
        }
    }
    children.push(MenuEntry::Separator);
    children.push(
        MenuItem::new(
            words::ALL_FINISHES.text(),
            "dock-finishes",
            "dock.show",
            json!({ "panel": "finishes" }),
        )
        .no_keys()
        .into(),
    );
    let mut out = MenuItem::submenu(words::FINISH.text(), "dock-finishes", children);
    // what is set, said beside it; nothing where none is
    out.keys = match now {
        Some(Some(f)) if alike => Some(d.look_name(LookKind::Finish, f)),
        Some(None) if alike => Some(words::RAW.text().to_owned()),
        _ => None,
    };
    out
}

/// Edit Sketch Plane: on a
/// sketch's row, and wherever Edit Sketch is offered for one.
fn edit_sketch_plane(sketch: &ObjectName) -> MenuEntry {
    MenuItem::new(
        words::EDIT_SKETCH_PLANE.text(),
        "plane",
        "sketch.edit_plane",
        json!({ "sketch": sketch.to_string() }),
    )
    .into()
}

/// A row's menu in the part's tree, as the part's mode has it.
pub fn tree_row(d: &OpenDocument, object: &ObjectName) -> Vec<MenuEntry> {
    let mut out = in_mode(d, tree_row_any(d, object));
    if d.state.algo.is_some() {
        with_line(d, object, None, &mut out);
    } else if !out.is_empty() {
        folder_rows(d, object, &mut out);
    }
    out
}

/// A row's folder rows: Add to New Folder, greyed with why
/// where the selection is not rows next to each other, and Remove from
/// Folder where it is in one.
fn folder_rows(d: &OpenDocument, object: &ObjectName, out: &mut Vec<MenuEntry>) {
    if !d.has_folders() {
        return;
    }
    let row = match &d.state.assembly {
        Some(_) => Some(object.clone()),
        None => d.top_row(object),
    };
    let Some(row) = row.filter(|r| d.folder_tree_of(r).is_some()) else {
        return;
    };
    let mut rows: Vec<MenuEntry> = vec![new_folder_item(d).many().into()];
    if d.folder_holding(&row).is_some() {
        rows.push(
            MenuItem::new(
                words::REMOVE_FROM_FOLDER.text(),
                "folder",
                "tree.remove_from_folder",
                Value::Null,
            )
            .many()
            .into(),
        );
    }
    // over Delete, which ends every menu
    match out
        .iter()
        .position(|e| matches!(e, MenuEntry::Item(i) if i.danger))
    {
        Some(at) => {
            rows.push(MenuEntry::Separator);
            out.splice(at..at, rows);
        }
        None => {
            out.push(MenuEntry::Separator);
            out.extend(rows);
        }
    }
}

/// Add to New Folder on what is selected: greyed, saying why,
/// where it would be refused.
pub fn new_folder_item(d: &OpenDocument) -> MenuItem {
    let mut item = MenuItem::new(
        words::ADD_TO_NEW_FOLDER.text(),
        "folder-plus",
        "tree.new_folder",
        Value::Null,
    );
    let why = match d.folder_rows_selected() {
        None => Some(cad_core::folders::FolderError::Nothing.to_string()),
        Some((tree, rows)) => d
            .folders
            .clone()
            .make(tree, &d.folder_order(tree), &rows)
            .err()
            .map(|e| e.to_string()),
    };
    if let Some(why) = why {
        item.enabled = false;
        item.note = Some(why);
    }
    item
}

/// A folder's row right-clicked: select what it holds, name it, or delete it, keeping what it holds.
pub fn folder_menu(id: cad_core::folders::FolderId) -> Vec<MenuEntry> {
    vec![
        MenuItem::new(
            words::SELECT_ALL.text(),
            "select-groups",
            "tree.select_in_folder",
            json!({ "folder": id }),
        )
        .into(),
        MenuEntry::Separator,
        MenuItem::new(
            words::RENAME_FOLDER.text(),
            "edit",
            "tree.rename_folder",
            json!({ "folder": id }),
        )
        .into(),
        MenuItem {
            note: Some(words::WHAT_IT_HOLDS_STAYS_IN_THE.text().into()),
            ..MenuItem::new(
                words::DELETE_FOLDER.text(),
                "trash",
                "tree.delete_folder",
                json!({ "folder": id }),
            )
        }
        .into(),
    ]
}

/// The menu of one of the part's own templates.
pub fn template_menu(uid: &str, sketching: bool) -> Vec<MenuEntry> {
    use cad_words::ui::app_part_templates as own;
    let args = || json!({ "uid": uid });
    let mut out = vec![
        MenuItem::new(
            own::EDIT_TEMPLATE.text(),
            "sketch",
            "part_template.edit",
            args(),
        )
        .into(),
    ];
    if sketching {
        out.push(
            MenuItem::new(
                own::INSERT_IN_THIS_SKETCH.text(),
                "sketch-entity",
                "part_template.insert",
                args(),
            )
            .into(),
        );
    }
    let mut rename = MenuItem::new(own::RENAME.text(), "edit", "part_template.rename", args());
    rename.key_for = Some("part.rename");
    out.push(rename.into());
    out.push(
        MenuItem::new(
            own::SAVE_TO_MY_TEMPLATES.text(),
            "folder",
            "part_template.write",
            args(),
        )
        .into(),
    );
    out.push(MenuEntry::Separator);
    let mut delete = MenuItem::new(own::DELETE.text(), "trash", "part_template.delete", args());
    delete.key_for = Some("edit.delete");
    out.push(delete.into());
    out
}

fn tree_row_any(d: &OpenDocument, object: &ObjectName) -> Vec<MenuEntry> {
    if d.state.assembly.is_some() {
        return assembly_row(d, object);
    }
    let name = object.to_string();
    let visibility = || visibility(d, object);
    let plane = d.plane_of(object);
    if plane.is_some_and(|p| p.standard.is_some()) {
        return vec![
            MenuItem::new(words::SKETCH.text(), "sketch", "sketch.new", Value::Null).into(),
            MenuEntry::Separator,
            view_menu().into(),
            visibility(),
            isolate_item(d, object),
        ];
    }
    // the part's own origin and X, Y and Z Axis: shown until hidden
    if crate::refgeom_view::is_origin(d, object) || crate::refgeom_view::is_standard_axis(d, object)
    {
        return vec![visibility()];
    }
    let body = d.state.part.as_ref();
    let features = body.map(|b| b.features.as_slice()).unwrap_or_default();
    let top = features.iter().position(|f| &f.name == object);
    let owner = features.iter().find(|f| f.children.contains(object));
    let sketch = d.is_sketch(object);
    if top.is_none() && owner.is_none() {
        return vec![];
    }
    let mut out: Vec<MenuEntry> = vec![];
    // suppressed, it is not there to edit, sketch on or show: put back
    // first
    let suppressed = d.suppressed(object);
    // (a file another program made has nothing to edit; nor has the Base, whose
    // bodies keep no history: it is not renamed or deleted either, its bodies
    // are)
    let base = features
        .iter()
        .any(|f| &f.name == object && f.kind == FeatureKind::Base);
    let foreign = base
        || features
            .iter()
            .any(|f| &f.name == object && f.kind == FeatureKind::Foreign);
    // the Curves in Freeform: what holds the part's curves, kept
    let curves = d.is_free() && d.free_curves() == Some(object);
    // A made plane is a plane like the standard ones, and a feature.
    if plane.is_some() && !suppressed {
        out.push(MenuItem::new(words::SKETCH.text(), "sketch", "sketch.new", Value::Null).into());
    }
    // a copy of another part's is changed there
    let copy = crate::app_state::interface::copy_of(d, object).is_some();
    if copy {
        out.extend(crate::app_state::interface::menu(d, object));
    } else if sketch && !suppressed {
        out.push(
            MenuItem::new(
                words::EDIT_SKETCH.text(),
                "edit-sketch",
                "sketch.edit",
                json!({ "sketch": name }),
            )
            .views(words::VIEW_SKETCH.text())
            .into(),
        );
        out.push(edit_sketch_plane(object));
    } else if !sketch && !suppressed && !foreign {
        out.push(
            MenuItem::new(
                words::EDIT_FEATURE.text(),
                "edit",
                "feature.edit",
                json!({ "feature": name }),
            )
            .views(words::VIEW_FEATURE.text())
            .into(),
        );
        // an Import: its file read again
        if features
            .iter()
            .any(|f| &f.name == object && f.kind == FeatureKind::Import)
        {
            out.push(
                MenuItem::new(
                    words::UPDATE_FROM_FILE.text(),
                    "rebuild",
                    "import.update_from_file",
                    json!({ "feature": name }),
                )
                .into(),
            );
        }
        let absorbed = features
            .iter()
            .find(|f| &f.name == object)
            .and_then(|f| f.children.iter().find(|c| d.is_sketch(c)));
        if let Some(s) = absorbed {
            out.push(
                MenuItem::new(
                    words::EDIT_SKETCH.text(),
                    "edit-sketch",
                    "sketch.edit",
                    json!({ "sketch": s.to_string() }),
                )
                .views(words::VIEW_SKETCH.text())
                .into(),
            );
            out.push(edit_sketch_plane(s));
        }
    }
    if !base && !curves {
        out.push(
            MenuItem::new(
                words::RENAME.text(),
                "rename",
                "part.rename",
                json!({ "feature": name }),
            )
            .into(),
        );
    }
    out.extend(rollback_items(d, object));
    out.extend(suppress_item(d, object));
    if !copy && !suppressed {
        out.extend(crate::app_state::interface::menu(d, object));
    }
    out.push(MenuEntry::Separator);
    out.push(view_menu().into());
    // a feature hides its bodies
    let has_bodies = || !d.feature_bodies(object).is_empty();
    if (plane.is_some() || sketch || d.is_curve(object) || has_bodies()) && !suppressed {
        out.push(visibility());
        out.push(isolate_item(d, object));
    }
    out.push(MenuEntry::Separator);
    // the row with the others selected with it: Delete takes them all; a row outside the selection, itself
    let selected: Vec<String> = d
        .selection
        .items
        .iter()
        .filter(|i| i.element.is_none())
        .map(|i| i.object.to_string())
        .collect();
    let targets = if selected.contains(&name) {
        selected
    } else {
        vec![name.clone()]
    };
    let alone = targets.len() == 1;
    if base || curves {
        if matches!(out.last(), Some(MenuEntry::Separator)) {
            out.pop();
        }
        return out;
    }
    out.push(
        MenuItem::new(
            words::DELETE.text(),
            "trash",
            "edit.delete",
            json!({ "objects": targets }),
        )
        .danger()
        .many()
        .into(),
    );
    let with_sketch = features
        .iter()
        .find(|f| &f.name == object && !matches!(f.kind, FeatureKind::Sketch))
        .map(|f| {
            f.children
                .iter()
                .filter(|c| d.is_sketch(c))
                .collect::<Vec<_>>()
        })
        .filter(|s| alone && !s.is_empty());
    if let Some(sketches) = with_sketch {
        let mut objects = vec![name.clone()];
        objects.extend(sketches.iter().map(|s| s.to_string()));
        // a Loft's or a Sweep's are several
        let label = words::delete_with_its_sketches(&sketches.len()).to_string();
        out.push(
            MenuItem::new(label, "trash", "edit.delete", json!({ "objects": objects }))
                .danger()
                .no_keys()
                .into(),
        );
    }
    out
}

/// Suppress, or Unsuppress on what is suppressed,
/// on a row of the part's features: it, or every row
/// selected when it is one of them, as Delete takes them. A sketch a
/// feature absorbed goes with its feature: it has none of its own.
///
/// Suppress and Unsuppress always apply to the configuration showing: the engine leaves
/// the feature out of it, or puts it back there, once there are two.
pub fn suppress_item(d: &OpenDocument, object: &ObjectName) -> Vec<MenuEntry> {
    let Some(part) = d.state.part.as_ref() else {
        return vec![];
    };
    let features = part.features.as_slice();
    if !features.iter().any(|f| &f.name == object) {
        return vec![];
    }
    let off = d.suppressed(object);
    let selected: Vec<String> = d
        .selection
        .items
        .iter()
        .filter(|i| i.element.is_none())
        .filter(|i| features.iter().any(|f| f.name == i.object))
        .filter(|i| d.suppressed(&i.object) == off)
        .map(|i| i.object.to_string())
        .collect();
    let name = object.to_string();
    let targets = if selected.contains(&name) {
        selected
    } else {
        vec![name]
    };
    vec![if off {
        MenuItem::new(
            words::UNSUPPRESS.text(),
            "check-circle",
            "feature.unsuppress",
            json!({ "features": targets }),
        )
        .many()
        .into()
    } else {
        MenuItem::new(
            words::SUPPRESS.text(),
            "ban",
            "feature.suppress",
            json!({ "features": targets }),
        )
        .many()
        .into()
    }]
}

/// Roll Back, and Roll Forward on what is rolled back: one meaning each,
/// in the tree, the view, the failure card, the properties pane and the
/// palette. Roll Back is Rollback: the
/// bar goes just above the row, the part as it was before it; a sketch a
/// feature absorbed, just above it there, between the feature and it,
/// the sketch built and the feature not. Roll Forward, on
/// a feature or sketch below the bar: the bar just below it, it built.
pub fn rollback_items(d: &OpenDocument, object: &ObjectName) -> Vec<MenuEntry> {
    let features = d
        .state
        .part
        .as_ref()
        .map(|b| b.features.as_slice())
        .unwrap_or_default();
    let item = |label: &str, slot: BarSlot| -> MenuEntry {
        MenuItem::new(label, "grip", "feature.rollback_to", slot.args()).into()
    };
    if let Some(at) = features.iter().position(|f| &f.name == object) {
        let mut out = vec![item(words::ROLL_BACK.text(), BarSlot::from(at))];
        if at >= d.bar_slot().count {
            out.push(item(words::ROLL_FORWARD.text(), BarSlot::from(at + 1)));
        }
        return out;
    }
    features
        .iter()
        .position(|f| f.children.contains(object))
        .filter(|_| d.is_sketch(object))
        .map(|at| vec![item(words::ROLL_BACK.text(), BarSlot::sketches_of(at))])
        .unwrap_or_default()
}

/// What a right-click in the view offers for what is under the pointer, selected first so the commands that take the
/// selection take it: a plane, a sketch (or a curve of it), an axis or a
/// point, as its tree row does; a face of the model, what can be done on
/// it (Sketch on a flat one) and with the feature that made it (Edit,
/// Edit Sketch, Roll Back, Delete), View and Hide Body; an
/// edge, Fillet and Chamfer, View and Hide Body (the view knows which
/// feature made a face, not an edge).
/// What is under the pointer's menu in the view, as the part's mode has it.
pub fn view_pick(d: &OpenDocument, pick: &crate::app_state::ModelPick) -> Vec<MenuEntry> {
    let mut out = view_pick_any(d, pick);
    // a part's: Group, and out of a group
    if d.state.assembly.is_none() {
        with_grouping(d, &mut out);
    }
    let mut out = in_mode(d, out);
    if d.state.algo.is_some() {
        use crate::app_state::ModelPick;
        match pick {
            ModelPick::Object(o) => with_line(d, o, None, &mut out),
            ModelPick::Element(o, e) => with_line(d, o, Some(e), &mut out),
        }
    }
    // an edge, a vertex, a sketch's curve or region picked: the right-click
    // selected it, which Zoom to Selection does not take
    if let crate::app_state::ModelPick::Element(object, element) = pick
        && !crate::app_state::zooms_to(&cad_core::selection::SelectionItem {
            object: object.clone(),
            element: Some(element.clone()),
        })
    {
        without_zoom(&mut out);
    }
    out
}

/// `menu` without Zoom to Selection, in View's submenu or anywhere else.
fn without_zoom(menu: &mut Vec<MenuEntry>) {
    menu.retain(|e| {
        !matches!(e, MenuEntry::Item(i)
            if i.command.as_ref().is_some_and(|c| c.0 == "view.fit_selection"))
    });
    for e in menu {
        if let MenuEntry::Item(i) = e {
            without_zoom(&mut i.children);
        }
    }
}

/// Group, and Remove from Group where something selected is in one, at
/// the end of `menu` after a rule: what a body's, a curve's
/// and what the view's right-click offer.
pub fn with_grouping(d: &OpenDocument, menu: &mut Vec<MenuEntry>) {
    let has = |m: &[MenuEntry]| {
        m.iter().any(|e| {
            matches!(e, MenuEntry::Item(i) if i.command.as_ref().is_some_and(|c| c.0 == "group.make"))
        })
    };
    if d.selection.items.is_empty() || d.state.part.is_none() || has(menu) {
        return;
    }
    let grouped = d
        .selection
        .items
        .iter()
        .any(|i| d.group_of_item(i).is_some());
    if !menu.is_empty() {
        menu.push(MenuEntry::Separator);
    }
    menu.push(
        MenuItem::new(words::GROUP.text(), "group", "group.make", Value::Null)
            .many()
            .into(),
    );
    if grouped {
        menu.push(
            MenuItem::new(
                words::REMOVE_FROM_GROUP.text(),
                "minus",
                "group.remove",
                Value::Null,
            )
            .many()
            .into(),
        );
    }
}

/// What right-clicking a group's row offers: Select All
/// (what it holds), Rename, Group (it into a new one, with
/// what else is selected) and Ungroup.
pub fn group_row(d: &OpenDocument, group: cad_core::groups::GroupId) -> Vec<MenuEntry> {
    if d.groups.get(group).is_none() {
        return vec![];
    }
    let g = json!({ "group": group });
    vec![
        MenuItem::new(
            words::SELECT_ALL.text(),
            "select-groups",
            "group.select",
            g.clone(),
        )
        .no_keys()
        .into(),
        MenuItem::new(words::RENAME.text(), "rename", "group.rename", g.clone()).into(),
        MenuEntry::Separator,
        MenuItem::new(words::GROUP.text(), "group", "group.make", Value::Null)
            .many()
            .into(),
        // several groups selected: each of them (`group.ungroup` with none
        // named ungroups the groups selected)
        if several(d) {
            MenuItem::new(words::UNGROUP.text(), "group", "group.ungroup", Value::Null)
                .many()
                .into()
        } else {
            MenuItem::new(words::UNGROUP.text(), "group", "group.ungroup", g).into()
        },
    ]
}

fn view_pick_any(d: &OpenDocument, pick: &crate::app_state::ModelPick) -> Vec<MenuEntry> {
    use crate::app_state::ModelPick;
    let (object, element) = match pick {
        ModelPick::Object(o) => (o, None),
        ModelPick::Element(o, e) => (o, Some(e)),
    };
    if d.state.assembly.is_some() {
        // a face's finishes first, the component's named beside them (prkn.3)
        let face =
            element.filter(|e| matches!(e.parse(), Some((cad_core::ids::ElementKind::Face, _))));
        let mut out = face
            .map(|e| component_face_looks(d, object, e))
            .unwrap_or_default();
        let mut rest = assembly_row(d, object);
        if !out.is_empty() {
            let label = d
                .state
                .assembly
                .as_ref()
                .and_then(|a| a.component(object))
                .map(|c| c.display_name())
                .unwrap_or_default();
            for m in &mut rest {
                if let MenuEntry::Item(i) = m
                    && i.label == words::FINISH.text()
                {
                    i.label = words::finish_of_label(&label).to_string();
                }
            }
            out.push(MenuEntry::Separator);
        }
        // the one part or body under the pointer, which a click in the view
        // does not take
        if let Some((pick, label)) =
            element.and_then(|e| crate::assembly_state::inner_under(d, object, e))
        {
            let select = MenuItem::new(
                words::select_label(&label).to_string(),
                "select-bodies",
                "assembly.pick_inner",
                json!({ "component": pick.component, "item": pick.item, "show": true }),
            );
            out.push(select.into());
            out.push(MenuEntry::Separator);
        }
        out.extend(rest);
        return out;
    }
    // a curve of Freeform's Curves: its own menu
    if element.is_some() && d.is_free() && d.free_curves() == Some(object) {
        return curve_menu(d);
    }
    // a sketch's curve or region: the sketch's own menu
    let Some(element) = element.filter(|_| !d.is_sketch(object)) else {
        return tree_row(d, object);
    };
    let Some((kind, _)) = element.parse() else {
        return vec![];
    };
    let mut out: Vec<MenuEntry> = vec![];
    // a face's finishes and its body's material first;
    // several selected, every face's and body's of them
    if kind == cad_core::ids::ElementKind::Face {
        if several(d) {
            out.extend(selection_looks(d));
        } else {
            out.extend(face_looks(d, object, element));
        }
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
    }
    match kind {
        cad_core::ids::ElementKind::Face if d.face_frame(object, element).is_ok() => {
            out.push(
                MenuItem::new(words::SKETCH.text(), "sketch", "sketch.new", Value::Null).into(),
            );
        }
        // on every edge selected
        cad_core::ids::ElementKind::Edge => {
            out.push(
                MenuItem::new(
                    words::FILLET.text(),
                    "fillet",
                    "feature.fillet",
                    Value::Null,
                )
                .many()
                .into(),
            );
            out.push(
                MenuItem::new(
                    words::CHAMFER.text(),
                    "sketch-chamfer",
                    "feature.chamfer",
                    Value::Null,
                )
                .many()
                .into(),
            );
        }
        _ => {}
    }
    // the feature that made the face; in Freeform the Base keeps it, which
    // has no Edit or Delete: its body's note is Edit there
    let made = d.feature_made(object, element).cloned();
    let features = d
        .state
        .part
        .as_ref()
        .map(|p| p.features.as_slice())
        .unwrap_or_default();
    let at = made
        .as_ref()
        .and_then(|f| features.iter().position(|x| &x.name == f))
        .filter(|at| !(d.is_free() && features[*at].kind == FeatureKind::Base));
    let noted = d
        .body_of_element(object, element)
        .and_then(|b| d.bodies().iter().find(|x| &x.name == b))
        .and_then(|b| crate::app_state::edit_note::edit_item(d, b));
    if let Some(edit) = noted {
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        out.push(edit.into());
    }
    if let (Some(feature), Some(at)) = (&made, at) {
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        let label = &features[at].label;
        let name = feature.to_string();
        // what a double-click opens, then each feature that copied the face; a file another program made has nothing to edit,
        // as its row says
        let copiers = d.face_opens(object, element).map_or(0, |(_, by)| by.len());
        for copier in std::iter::once(None).chain((0..copiers).map(Some)) {
            let Some(args) = d.face_edit(object, element, copier) else {
                continue;
            };
            let of = args.get("feature").and_then(Value::as_str);
            let Some(f) = features.iter().find(|f| Some(f.name.as_str()) == of) else {
                continue;
            };
            if f.kind != FeatureKind::Foreign {
                out.push(
                    MenuItem::new(
                        words::edit_label(&f.label).to_string(),
                        "edit",
                        "feature.edit",
                        args,
                    )
                    .views(words::view_label(&f.label).to_string())
                    .no_keys()
                    .into(),
                );
            }
        }
        if let Some(s) = features[at].children.iter().find(|c| d.is_sketch(c)) {
            out.push(
                MenuItem::new(
                    words::EDIT_SKETCH.text(),
                    "edit-sketch",
                    "sketch.edit",
                    json!({ "sketch": s.to_string() }),
                )
                .views(words::VIEW_SKETCH.text())
                .into(),
            );
            out.push(edit_sketch_plane(s));
        }
        out.extend(rollback_items(d, &features[at].name));
        // the feature that made the face, suppressed in the
        // configuration showing, as its row offers it;
        // named, as a face does not say whose it is
        for entry in suppress_item(d, &features[at].name) {
            out.push(match entry {
                MenuEntry::Item(i)
                    if i.command
                        .as_ref()
                        .is_some_and(|c| c.0 == "feature.suppress") =>
                {
                    MenuItem::new(
                        words::suppress_label(&label).to_string(),
                        "ban",
                        "feature.suppress",
                        json!({ "features": [name.clone()] }),
                    )
                    .no_keys()
                    .into()
                }
                other => other,
            });
        }
    }
    if !out.is_empty() {
        out.push(MenuEntry::Separator);
    }
    out.push(view_menu().into());
    let body = d
        .body_of_element(object, element)
        .and_then(|b| d.bodies().iter().find(|x| &x.name == b));
    // several selected: every body of them, as H
    if body.is_some() && several(d) {
        out.push(hide_selection(d, words::HIDE_BODIES.text()));
    } else if let Some(body) = body {
        out.push(
            MenuItem::new(
                words::HIDE_BODY.text(),
                "hide",
                "body.toggle_visible",
                json!({ "body": body.id.to_string() }),
            )
            .no_keys()
            .into(),
        );
    }
    if let Some(body) = body {
        out.push(isolate_item(d, &body.id));
    }
    if let (Some(feature), Some(at)) = (&made, at) {
        out.push(MenuEntry::Separator);
        out.push(
            MenuItem::new(
                words::delete_label(&(features[at].label)).to_string(),
                "trash",
                "edit.delete",
                json!({ "objects": [feature.to_string()] }),
            )
            .danger()
            .no_keys()
            .into(),
        );
    }
    out
}

/// What right-clicking a body in the Outliner offers.
pub fn body_row(d: &OpenDocument, id: &ObjectName) -> Vec<MenuEntry> {
    let Some(b) = d.body_by_id(id) else {
        return vec![];
    };
    let body = json!({ "body": id.to_string() });
    let hidden = d.hidden.contains(&crate::part_state::body_key(id));
    // Freeform's Edit of how a tool made it, first
    let mut out: Vec<MenuEntry> = crate::app_state::edit_note::edit_item(d, b)
        .into_iter()
        .flat_map(|edit| [edit.into(), MenuEntry::Separator])
        .collect();
    out.extend([
        MenuItem::new(words::RENAME.text(), "rename", "part.rename", body.clone()).into(),
        MenuEntry::Separator,
        view_menu().into(),
        // one of several selected: every one of them, as H
        if several(d) {
            hide_selection(d, words::HIDE.text())
        } else if hidden {
            MenuItem::new(words::SHOW.text(), "eye", "body.toggle_visible", body).into()
        } else {
            MenuItem::new(words::HIDE.text(), "hide", "body.toggle_visible", body).into()
        },
        isolate_item(d, id),
    ]);
    out.extend(vary_material_item(d, id));
    out.extend(body_role_menu(d, b));
    // a surface other parts may use, or a copy of theirs
    out.extend(crate::app_state::interface::menu(d, id));
    // into a group, and out of one
    with_grouping(d, &mut out);
    out.push(MenuEntry::Separator);
    out.push(delete_body(d, id).into());
    if d.state.algo.is_some() {
        return script_part_only(out);
    }
    out
}

/// What right-clicking a display state's row offers (the
/// Details board): Show, Make the Default, Rename, Duplicate, Delete. The
/// default is never deleted: its Delete is greyed and says why.
/// A material's cell of the Configuration table: the
/// materials to give that body in that configuration, the one it has
/// ticked; No Material first.
pub fn configuration_material(
    d: &OpenDocument,
    id: cad_core::ids::ConfigurationId,
    body: &ObjectName,
) -> Vec<MenuEntry> {
    use cad_core::materials::LookKind;
    let Some(table) = d.pane.configuration_table.as_ref() else {
        return vec![];
    };
    let now = table
        .configurations
        .iter()
        .position(|c| *c == id)
        .and_then(|col| {
            let row = table.materials.iter().find(|r| &r.body == body)?;
            row.cells.get(col).cloned()
        })
        .flatten();
    let item = |label: &str, name: Option<&str>| -> MenuEntry {
        MenuItem::new(
            label,
            "circle",
            "configuration.set_material",
            json!({ "id": id.0, "body": body.to_string(), "material": name }),
        )
        .no_keys()
        .checked(match (now.as_deref(), name) {
            (Some(a), Some(b)) => d.library().same(LookKind::Material, a, b),
            (a, b) => a == b,
        })
        .into()
    };
    let mut out = vec![item(words::NO_MATERIAL.text(), None), MenuEntry::Separator];
    for (id, label) in d.look_choices(LookKind::Material) {
        out.push(item(&label, Some(&id)));
    }
    out
}

/// What a body is: a piece of its part, its own part, or
/// a modelling helper, the one it is ticked; every body selected with it.
/// Its own part waits for a solid of a part of several.
fn body_role_menu(d: &OpenDocument, b: &cad_core::Body) -> Option<MenuEntry> {
    use cad_core::properties::BodyRole;
    let part = d.state.part.as_ref()?;
    let selected = d.selected_body_rows();
    let of = if selected.iter().any(|x| x.id == b.id) {
        selected
    } else {
        vec![b]
    };
    let bodies: Vec<String> = of.iter().map(|x| x.id.to_string()).collect();
    let solids = part
        .bodies
        .iter()
        .filter(|x| x.kind == cad_core::BodyKind::Solid)
        .count();
    let items = BodyRole::ALL
        .iter()
        .map(|role| {
            let icon = match role {
                BodyRole::Part => "solid",
                BodyRole::Own => "tag",
                BodyRole::Helper => "construction",
            };
            let mut item = MenuItem::new(
                role.label().text(),
                icon,
                "property.set_body_role",
                json!({ "bodies": bodies, "role": role }),
            )
            .checked(of.iter().all(|x| x.role == *role))
            .no_keys()
            .many();
            if *role == BodyRole::Own && of.iter().any(|x| x.kind != cad_core::BodyKind::Solid) {
                item.enabled = false;
                item.keys = Some(words::A_SURFACE.text().into());
            } else if *role == BodyRole::Own && solids < 2 {
                item.enabled = false;
                item.keys = Some(words::ONE_SOLID.text().into());
            }
            item.into()
        })
        .collect();
    Some(
        MenuItem::submenu(words::ROLE.text(), "tag", items)
            .many()
            .into(),
    )
}

/// A body's material said per configuration, or once again: in its row's
/// menu once there is a second configuration.
fn vary_material_item(d: &OpenDocument, id: &ObjectName) -> Option<MenuEntry> {
    if !d.many_configurations() {
        return None;
    }
    let varies = d
        .pane
        .configuration_table
        .as_ref()
        .is_some_and(|t| t.materials.iter().any(|r| &r.body == id));
    Some(
        MenuItem::new(
            if varies {
                words::SAME_MATERIAL_IN_EVERY_CONFIGURATION.text()
            } else {
                words::VARY_MATERIAL_BY_CONFIGURATION.text()
            },
            "dock-configurations",
            "configuration.vary_material",
            json!({ "body": id.to_string(), "varies": !varies }),
        )
        .no_keys()
        .into(),
    )
}

/// A running tool's value field: Vary by Configuration;
/// for one that follows a variable, Show Variable and Unlink.
pub fn tool_field(d: &OpenDocument, field: usize) -> Vec<MenuEntry> {
    let Some(t) = d.feature_tool.as_ref() else {
        return vec![];
    };
    let follows = t.bound_at(field).and_then(crate::value_field::follows);
    let varies = follows
        .as_ref()
        .is_some_and(|n| d.state.variables().iter().any(|v| &v.name == n && v.varies));
    let args = json!({ "field": field });
    let mut out: Vec<MenuEntry> = vec![];
    let mut vary = MenuItem::new(
        words::VARY_BY_CONFIGURATION.text(),
        "dock-configurations",
        "configuration.vary_field",
        args.clone(),
    )
    .no_keys();
    if varies {
        vary.enabled = false;
        vary.keys = Some(words::IT_VARIES.text().into());
    }
    out.push(vary.into());
    if let Some(name) = follows {
        out.push(
            MenuItem::new(
                words::SHOW_VARIABLE.text(),
                "dock-variables",
                "variable.show_bound",
                json!({ "name": name }),
            )
            .no_keys()
            .into(),
        );
        out.push(MenuEntry::Separator);
        out.push(
            MenuItem::new(
                words::unlink_from_name(&name).to_string(),
                "link",
                "variable.unlink_field",
                args,
            )
            .no_keys()
            .into(),
        );
    }
    out
}

/// A component's argument field in its popover, as a
/// component pattern's value: Vary by Configuration; for one that follows a
/// variable, Show Variable and Unlink. Nothing for an argument not a number.
pub fn component_argument(
    d: &OpenDocument,
    component: &cad_core::ids::ObjectName,
    name: &str,
) -> Vec<MenuEntry> {
    let numeric = crate::app_component_args::set_of(d, component)
        .and_then(|set| set.declared.iter().find(|x| x.name == name))
        .is_some_and(|x| x.kind.numeric());
    if !numeric {
        return vec![];
    }
    let follows = crate::app_component_args::expression_of(d, component, name)
        .as_deref()
        .and_then(crate::value_field::follows);
    let varies = follows
        .as_ref()
        .is_some_and(|n| d.state.variables().iter().any(|v| &v.name == n && v.varies));
    let args = json!({ "component": component.0, "name": name });
    let mut vary = MenuItem::new(
        words::VARY_BY_CONFIGURATION.text(),
        "dock-configurations",
        "configuration.vary_argument",
        args.clone(),
    )
    .no_keys();
    if varies {
        vary.enabled = false;
        vary.keys = Some(words::IT_VARIES.text().into());
    }
    let mut out: Vec<MenuEntry> = vec![vary.into()];
    if let Some(variable) = follows {
        out.push(
            MenuItem::new(
                words::SHOW_VARIABLE.text(),
                "dock-variables",
                "variable.show_bound",
                json!({ "name": variable }),
            )
            .no_keys()
            .into(),
        );
        out.push(MenuEntry::Separator);
        out.push(
            MenuItem::new(
                words::unlink_from_variable(&variable).to_string(),
                "link",
                "assembly.unlink_argument",
                args,
            )
            .no_keys()
            .into(),
        );
    }
    out
}

/// A component pattern tool's value field, as a feature
/// tool's: Vary by Configuration; for one that follows a variable, Show
/// Variable and Unlink.
pub fn pattern_field(
    d: &OpenDocument,
    t: &crate::assembly_edit::PatternTool,
    field: crate::assembly_edit::PatternField,
) -> Vec<MenuEntry> {
    let follows = t.expression(field).and_then(crate::value_field::follows);
    let varies = follows
        .as_ref()
        .is_some_and(|n| d.state.variables().iter().any(|v| &v.name == n && v.varies));
    let args = json!({ "pattern_field": field.name() });
    let mut vary = MenuItem::new(
        words::VARY_BY_CONFIGURATION.text(),
        "dock-configurations",
        "configuration.vary_pattern",
        json!({ "field": field.name() }),
    )
    .no_keys();
    if varies {
        vary.enabled = false;
        vary.keys = Some(words::IT_VARIES.text().into());
    }
    let mut out: Vec<MenuEntry> = vec![vary.into()];
    if let Some(name) = follows {
        out.push(
            MenuItem::new(
                words::SHOW_VARIABLE.text(),
                "dock-variables",
                "variable.show_bound",
                json!({ "name": name }),
            )
            .no_keys()
            .into(),
        );
        out.push(MenuEntry::Separator);
        out.push(
            MenuItem::new(
                words::unlink_from_name(&name).to_string(),
                "link",
                "variable.unlink_field",
                args,
            )
            .no_keys()
            .into(),
        );
    }
    out
}

/// A variable's row: Rename, its description, whether it varies by
/// configuration, Delete; `users` is what uses it, drawings with the rest.
pub fn variable_row(d: &OpenDocument, name: &str, users: &[String]) -> Vec<MenuEntry> {
    let Some(v) = d.state.variables().iter().find(|v| v.name == name) else {
        return vec![];
    };
    let edit = |label: &'static str, icon, field: &str| {
        MenuItem::new(
            label,
            icon,
            "variable.edit",
            json!({ "name": name, "field": field }),
        )
        .no_keys()
    };
    let mut rename = edit(words::RENAME.text(), "rename", "name");
    rename.key_for = Some(match d.state.assembly {
        Some(_) => "assembly.rename",
        None => "part.rename",
    });
    let describe = match v.comment.is_empty() {
        true => words::ADD_DESCRIPTION,
        false => words::EDIT_DESCRIPTION,
    };
    let vary = MenuItem::new(
        match v.varies {
            true => words::SAME_IN_EVERY_CONFIGURATION.text(),
            false => words::VARY_BY_CONFIGURATION.text(),
        },
        if v.varies {
            "rel-equal"
        } else {
            "dock-configurations"
        },
        "configuration.vary",
        json!({ "variable": name, "varies": !v.varies }),
    )
    .no_keys();
    let mut delete = MenuItem::new(
        words::DELETE.text(),
        "trash",
        "variable.delete",
        json!({ "name": name }),
    )
    .danger()
    .no_keys();
    delete.key_for = Some("edit.delete");
    if !users.is_empty() {
        let users = users.join(cad_words::app::LIST_SEPARATOR.text());
        delete.enabled = false;
        delete.note = Some(
            cad_words::ui::part_variables::name_is_used_by_users_change(&name, &users).to_string(),
        );
    }
    let mut items = [
        rename,
        edit(describe.text(), "edit", "comment"),
        vary,
        delete,
    ];
    if let Some(why) = crate::part_variables::variables_wait(d) {
        for i in items.iter_mut().filter(|i| i.enabled) {
            i.enabled = false;
            i.note = Some(why.text().into());
        }
    }
    let [rename, describe, vary, delete] = items;
    vec![
        rename.into(),
        describe.into(),
        vary.into(),
        MenuEntry::Separator,
        delete.into(),
    ]
}

/// How many configurations the status bar's list names before it sends
/// the user to the panel, which scrolls and (later) searches.
const LISTED: usize = 24;

/// Whether `command` works on a timeline (`When::FeaturesPart`): never
/// offered in Freeform, read once from the vocabulary.
pub fn features_only(command: &str) -> bool {
    static ONLY: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
        std::sync::LazyLock::new(|| {
            cad_commands::builtin::all()
                .into_iter()
                .filter(|c| c.when == cad_commands::When::FeaturesPart)
                .map(|c| c.id.0)
                .collect()
        });
    ONLY.contains(command)
}

/// A part's menu as its mode has it: in Freeform, what works on a timeline
/// left out (New Sketch, Edit Sketch, Roll Back, Suppress); in an
/// algorithmic part, only what looks ([`script_part_only`]); and the
/// separators tidied after.
pub fn in_mode(d: &OpenDocument, entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    if d.state.algo.is_some() {
        return script_part_only(entries);
    }
    if !d.is_free() {
        return entries;
    }
    keep(entries, &|c| !features_only(c))
}

/// An algorithmic part's menu: its script makes
/// every sketch, feature and body, so nothing that edits them (Edit, Roll
/// Back, Suppress, Rename, Delete, Group, Sketch, Fillet) is offered; what
/// changes how it is looked at stays (View, Hide and Show, Section View),
/// and Go to Line, put first by [`with_line`].
pub fn script_part_only(entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    keep(entries, &|c| {
        ["view.", "evaluate.", "algo."]
            .iter()
            .any(|p| c.starts_with(p))
            || matches!(
                c,
                "body.toggle_visible" | "selection.hide" | "selection.show"
            )
    })
}

/// Go to Line first in an algorithmic part's menu, on what the script made
/// `object` (and `element`, a face, an edge or a vertex of it) on, when a
/// line made it.
fn with_line(
    d: &OpenDocument,
    object: &ObjectName,
    element: Option<&cad_core::ids::ElementName>,
    menu: &mut Vec<MenuEntry>,
) {
    // the view's menu of a sketch or a plane is its tree row's, which has it
    let has = menu.iter().any(|e| {
        matches!(e, MenuEntry::Item(i) if i.command.as_ref().is_some_and(|c| c.0 == "algo.go_to_line"))
    });
    let Some(line) = crate::app_script_view::line_of(d, object, element).filter(|_| !has) else {
        return;
    };
    let args = match element {
        Some(e) => json!({ "object": object.to_string(), "element": e.as_str() }),
        None => json!({ "object": object.to_string() }),
    };
    let mut head: Vec<MenuEntry> = vec![
        MenuItem::new(
            words::go_to_line_line(&line).to_string(),
            "dock-script",
            "algo.go_to_line",
            args,
        )
        .into(),
    ];
    if !menu.is_empty() {
        head.push(MenuEntry::Separator);
    }
    menu.splice(0..0, head);
}

/// `entries` with only the commands `keeps` takes, a submenu left with none
/// gone too, and no separator first, last or next to another.
fn keep(entries: Vec<MenuEntry>, keeps: &dyn Fn(&str) -> bool) -> Vec<MenuEntry> {
    {
        let kept: Vec<MenuEntry> = entries
            .into_iter()
            .filter_map(|e| match e {
                MenuEntry::Item(mut i) => {
                    if i.command.as_ref().is_some_and(|(c, _)| !keeps(c)) {
                        return None;
                    }
                    if !i.children.is_empty() {
                        i.children = keep(std::mem::take(&mut i.children), keeps);
                        if i.children.is_empty() && i.command.is_none() {
                            return None;
                        }
                    }
                    Some(MenuEntry::Item(i))
                }
                MenuEntry::Separator => Some(MenuEntry::Separator),
            })
            .collect();
        // no separator first, last or next to another
        let mut out: Vec<MenuEntry> = vec![];
        for e in kept {
            if matches!(e, MenuEntry::Separator)
                && out.last().is_none_or(|l| matches!(l, MenuEntry::Separator))
            {
                continue;
            }
            out.push(e);
        }
        if matches!(out.last(), Some(MenuEntry::Separator)) {
            out.pop();
        }
        out
    }
}

/// The Features panel's ⋯ (more options): Convert to Freeform…, semi-hidden
/// there since only Undo takes it back, or in Freeform Convert to Features;
/// greyed while something is under way, saying so.
pub fn features_more(d: &OpenDocument, follows: bool) -> Vec<MenuEntry> {
    let mut item = if d.is_free() {
        MenuItem::new(
            words::CONVERT_TO_FEATURES.text(),
            "history",
            "part.convert_features",
            Value::Null,
        )
    } else {
        MenuItem::new(
            words::CONVERT_TO_FREEFORM.text(),
            "spline",
            "part.convert_free",
            Value::Null,
        )
    };
    if d.busy_for_convert() {
        item.enabled = false;
        item.note = Some(crate::app_state::FINISH_FIRST.text().into());
    }
    let mut out: Vec<MenuEntry> = vec![];
    // the tree following clicks on the model: Features
    // mode's, which has a tree of features to scroll
    if !d.is_free() {
        // folders: the rows selected in one
        out.push(
            MenuItem {
                label: words::NEW_FOLDER.text().into(),
                ..new_folder_item(d)
            }
            .into(),
        );
        let mut follow = MenuItem::new(
            words::SCROLL_TO_CLICKED_FEATURE.text(),
            "follow",
            "tree.follow_view",
            Value::Null,
        );
        follow.checked = follows;
        out.push(follow.into());
        out.push(MenuEntry::Separator);
    }
    out.push(item.into());
    out
}

/// How many recent files the app menu's Open Recent lists; the rest are on
/// the Start page.
const APP_MENU_RECENT: usize = 10;

/// The app menu, the app's mark at the far left of the title bar: what a
/// File menu holds (New, Open, Save, Export, Close, Settings, Quit), for
/// those who look for one; every row a command the palette and keys run
/// too. A row that does not apply now is greyed, saying why.
pub fn app_menu(s: &crate::app_state::AppState) -> Vec<MenuEntry> {
    let ctx = s.command_context();
    let runs = |id: &str| {
        s.commands.get(id).is_some_and(|spec| spec.when.holds(&ctx)) && s.engine_builds(id)
    };
    let row = |label: &str, icon: &'static str, id: &'static str, why: &str| {
        let mut item = MenuItem::new(label, icon, id, Value::Null);
        if !runs(id) {
            item.enabled = false;
            item.note = (!why.is_empty()).then(|| why.to_owned());
        }
        MenuEntry::from(item)
    };
    const NOTHING_OPEN: cad_words::Msg = words::OPEN_A_PART_AN_ASSEMBLY_OR;
    let mut out = vec![
        row(words::NEW_PART.text(), "start-part", "file.new", ""),
        row(
            words::NEW_ASSEMBLY.text(),
            "start-assembly",
            "file.new_assembly",
            "",
        ),
        row(
            words::NEW_DRAWING.text(),
            "start-drawing",
            "drawing.new",
            "",
        ),
    ];
    // only where the engine has them
    if s.engine_builds("file.new_algo") {
        out.push(row(
            words::NEW_ALGORITHMIC_PART.text(),
            "algo-part",
            "file.new_algo",
            "",
        ));
    }
    out.extend([
        MenuEntry::Separator,
        row(words::OPEN_2.text(), "open", "file.open", ""),
    ]);
    let recent: Vec<MenuEntry> = s
        .recent_files()
        .take(APP_MENU_RECENT)
        .map(|r| {
            let path = std::path::Path::new(&r.path);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| r.path.clone());
            MenuItem::new(name, "file", "file.open_recent", json!({ "path": r.path }))
                .no_keys()
                .into()
        })
        .collect();
    let mut recent_row = MenuItem::submenu(words::OPEN_RECENT.text(), "clock", recent);
    if !recent_row.enabled {
        recent_row.note = Some(words::NO_FILES_OPENED_YET.text().into());
    }
    out.push(recent_row.into());
    out.push(MenuEntry::Separator);
    out.push(row(
        words::SAVE.text(),
        "download",
        "file.save",
        NOTHING_OPEN.text(),
    ));
    out.push(row(
        words::SAVE_AS.text(),
        "file",
        "file.save_as",
        NOTHING_OPEN.text(),
    ));
    // the one Export for what shows: a drawing's, an assembly's or a part's
    let export = [
        "file.export_drawing",
        "file.export_assembly",
        "file.export_part",
    ]
    .into_iter()
    .find(|id| runs(id))
    .unwrap_or("file.export_part");
    let label = match export {
        "file.export_drawing" => words::EXPORT_DRAWING.text(),
        "file.export_assembly" => words::EXPORT_ASSEMBLY.text(),
        _ => words::EXPORT_PART.text(),
    };
    out.push(row(label, "d-export-i", export, NOTHING_OPEN.text()));
    if runs("file.print") {
        out.push(row(words::PRINT.text(), "d-print", "file.print", ""));
    }
    out.push(MenuEntry::Separator);
    out.push(row(words::CLOSE_TAB.text(), "x", "file.close", ""));
    // the main window's Close Window is Quit, listed below
    let win = s.windows.current();
    if !win.is_primary() {
        out.push(row(
            words::CLOSE_WINDOW.text(),
            "window-close",
            "window.close",
            "",
        ));
    }
    out.push(MenuEntry::Separator);
    out.push(row(words::SETTINGS.text(), "gear", "window.settings", ""));
    let update = match s.updates.stage {
        crate::app_update::Stage::Ready { .. } => {
            row(words::RESTART_TO_UPDATE.text(), "refresh", "app.update", "")
        }
        _ => {
            let why = s.update_refused();
            let mut item = MenuItem::new(
                words::CHECK_FOR_UPDATES.text(),
                "refresh",
                "app.check_updates",
                Value::Null,
            );
            item.enabled = why.is_none();
            item.note = why.map(|w| w.text().into());
            item.into()
        }
    };
    out.push(update);
    out.push(row(words::WHATS_NEW.text(), "info", "app.whats_new", ""));
    out.push(MenuEntry::Separator);
    let quit = if cfg!(target_os = "windows") {
        words::EXIT.text()
    } else {
        words::QUIT_VOLASTRA.text()
    };
    let mut quit = MenuItem::new(quit, "window-close", "file.quit", Value::Null);
    quit.icon = None;
    out.push(quit.into());
    out
}

/// The status bar's list of configurations: a click shows
/// one, the one showing ticked; then the table.
pub fn configurations_list(d: &OpenDocument) -> Vec<MenuEntry> {
    let all = d.configurations();
    let mut out: Vec<MenuEntry> = all
        .iter()
        .take(LISTED)
        .map(|c| {
            let mut item = MenuItem::new(
                c.name.clone(),
                if c.default {
                    "star-fill"
                } else {
                    "dock-configurations"
                },
                "configuration.show",
                json!({ "id": c.id.0 }),
            )
            .no_keys();
            item.checked = c.showing;
            item.into()
        })
        .collect();
    if all.len() > LISTED {
        let mut more = MenuItem::new(
            words::count_more_in_configurations(&(all.len() - LISTED)).to_string(),
            "dock-configurations",
            "dock.show",
            json!({ "panel": "configurations" }),
        )
        .no_keys();
        more.key_for = None;
        out.push(more.into());
    }
    out.push(MenuEntry::Separator);
    out.push(
        MenuItem::new(
            words::CONFIGURATION_TABLE.text(),
            "dock-table",
            "configuration.table",
            Value::Null,
        )
        .no_keys()
        .into(),
    );
    out
}

/// A configuration's row: Show, Make the Default, the
/// table, Rename, Delete (never the default).
pub fn configuration_row(d: &OpenDocument, id: cad_core::ids::ConfigurationId) -> Vec<MenuEntry> {
    configuration_menu(d, id, true)
}

/// A configuration's heading in the table right-clicked: showing it and
/// making it the default. Renaming and deleting one are the Configurations
/// panel's alone (one path to the list).
pub fn configuration_head(d: &OpenDocument, id: cad_core::ids::ConfigurationId) -> Vec<MenuEntry> {
    configuration_menu(d, id, false)
}

fn configuration_menu(
    d: &OpenDocument,
    id: cad_core::ids::ConfigurationId,
    list: bool,
) -> Vec<MenuEntry> {
    let Some(cfg) = d.configurations().iter().find(|c| c.id == id) else {
        return vec![];
    };
    let args = json!({ "id": id.0 });
    let mut show = MenuItem::new(
        words::show_name(&cfg.name).to_string(),
        "eye",
        "configuration.show",
        args.clone(),
    )
    .no_keys();
    show.enabled = !cfg.showing;
    let mut make_default = MenuItem::new(
        words::MAKE_THE_DEFAULT.text(),
        "star",
        "configuration.make_default",
        args.clone(),
    )
    .no_keys();
    make_default.enabled = !cfg.default && !cfg.display_only;
    if cfg.display_only {
        make_default.keys = Some(words::DISPLAY_ONLY_NOTE.text().into());
    }
    // made to show something, not a product: no part
    // number of its own; the default never is
    let mut display_only = MenuItem::new(
        words::DISPLAY_ONLY.text(),
        "image",
        "configuration.set_display_only",
        json!({ "id": id.0, "display_only": !cfg.display_only }),
    )
    .checked(cfg.display_only)
    .no_keys();
    if cfg.default {
        display_only.enabled = false;
        display_only.keys = Some(words::THE_DEFAULT_CANNOT_BE_DISPLAY_ONLY.text().into());
    }
    let mut delete = MenuItem::new(
        words::DELETE.text(),
        "trash",
        "configuration.delete",
        args.clone(),
    )
    .danger()
    .no_keys();
    if cfg.default {
        delete.enabled = false;
        delete.keys = Some(words::THE_DEFAULT_STAYS.text().into());
    }
    if !list {
        return vec![show.into(), make_default.into(), display_only.into()];
    }
    vec![
        show.into(),
        make_default.into(),
        display_only.into(),
        MenuEntry::Separator,
        MenuItem::new(
            words::CONFIGURATION_TABLE.text(),
            "dock-table",
            "configuration.table",
            Value::Null,
        )
        .no_keys()
        .into(),
        MenuItem::new(words::RENAME.text(), "rename", "configuration.rename", args)
            .no_keys()
            .into(),
        MenuEntry::Separator,
        delete.into(),
    ]
}

pub fn display_state_row(
    d: &OpenDocument,
    id: cad_core::display_states::StateId,
) -> Vec<MenuEntry> {
    let Some(state) = d.display.state(id) else {
        return vec![];
    };
    let args = json!({ "state": id });
    let default = d.display.is_default(id);
    let showing = d.state_showing().id == id;
    let mut show = MenuItem::new(
        words::show_name(&state.name).to_string(),
        "eye",
        "display_state.show",
        args.clone(),
    )
    .no_keys();
    show.enabled = !showing || d.state_changes() > 0;
    let mut make_default = MenuItem::new(
        words::MAKE_THE_DEFAULT.text(),
        "star",
        "display_state.make_default",
        args.clone(),
    )
    .no_keys();
    make_default.enabled = !default;
    let mut delete = MenuItem::new(
        words::DELETE.text(),
        "trash",
        "display_state.delete",
        args.clone(),
    )
    .danger()
    .no_keys();
    if default {
        delete.enabled = false;
        delete.keys = Some(words::THE_DEFAULT_STAYS.text().into());
    }
    vec![
        show.into(),
        make_default.into(),
        MenuEntry::Separator,
        MenuItem::new(
            words::RENAME.text(),
            "rename",
            "display_state.rename",
            args.clone(),
        )
        .no_keys()
        .into(),
        MenuItem::new(
            words::DUPLICATE.text(),
            "copy",
            "display_state.duplicate",
            args,
        )
        .no_keys()
        .into(),
        MenuEntry::Separator,
        delete.into(),
    ]
}

/// A click on a body's chip in the Outliner (the Details
/// board): its finish in the display state showing, picked without the
/// Materials tab. The first row says whose finish in which state; Raw and
/// the finishes follow (all of them, or those the part uses where there are
/// many), then the way to the rest.
pub fn body_finish(d: &OpenDocument, id: &ObjectName) -> Vec<MenuEntry> {
    use cad_core::materials::LookKind;
    /// Past this many the menu lists the finishes the part uses only.
    const ALL_UP_TO: usize = 16;
    let Some(b) = d.body_by_id(id) else {
        return vec![];
    };
    let now = d.finish_of(b).map(str::to_owned);
    let lib = d.library();
    let names = d.look_choices(LookKind::Finish);
    let many = names.len() > ALL_UP_TO;
    let is = |a: Option<&str>, b: Option<&str>| match (a, b) {
        (Some(a), Some(b)) => lib.same(LookKind::Finish, a, b),
        (a, b) => a == b,
    };
    let item = |label: &str, name: Option<&str>| -> MenuEntry {
        MenuItem::new(
            label,
            "circle",
            "look.apply",
            json!({ "kind": "finish", "name": name, "bodies": [id.to_string()] }),
        )
        .no_keys()
        .checked(is(now.as_deref(), name))
        .into()
    };
    let mut out = vec![
        MenuItem {
            label: words::label_s_finish_in_name(&b.label, &d.state_showing().name).to_string(),
            icon: None,
            command: None,
            key_for: None,
            keys: None,
            enabled: false,
            note: None,
            danger: false,
            checked: false,
            children: vec![],
            many: false,
            views: None,
        }
        .into(),
        MenuEntry::Separator,
        item(words::RAW.text(), None),
    ];
    for (n, label) in &names {
        if !many || is(now.as_deref(), Some(n)) || d.finish_in_use(n) {
            out.push(item(label, Some(n)));
        }
    }
    out.push(MenuEntry::Separator);
    out.push(
        // the Finishes panel, as a component's Finish › has it (Materials
        // and Finishes are two panels)
        MenuItem::new(
            words::ALL_FINISHES.text(),
            "dock-finishes",
            "dock.show",
            json!({ "panel": "finishes" }),
        )
        .no_keys()
        .into(),
    );
    out
}

/// A face's looks: a finish for the face itself, its body and the part,
/// each a list; Remove Face Finish where it has its own; its body's
/// material. What a face's menu starts with.
fn face_looks(
    d: &OpenDocument,
    object: &ObjectName,
    element: &cad_core::ids::ElementName,
) -> Vec<MenuEntry> {
    use cad_core::materials::LookKind;
    let Some(part) = d.state.part.as_ref().filter(|p| &p.name == object) else {
        return vec![];
    };
    let Some(body) = d
        .body_of_face(object, element)
        .and_then(|b| d.body_by_name(b))
    else {
        return vec![];
    };
    let showing = d.state_showing();
    let own = showing.faces.iter().find(|f| {
        d.face_finishes
            .at
            .get(&f.face)
            .is_some_and(|at| at.contains(element))
    });
    let e = element.0.clone();
    let face = look_list(
        d,
        LookKind::Finish,
        own.map(|f| f.finish.as_str()),
        |n| json!({ "kind": "finish", "name": n, "faces": [e] }),
    );
    let body_id = body.id.to_string();
    let of_body = look_list(
        d,
        LookKind::Finish,
        d.finish_of(body),
        |n| json!({ "kind": "finish", "name": n, "bodies": [body_id] }),
    );
    let of_part = look_list(
        d,
        LookKind::Finish,
        showing.part_finish.as_deref(),
        |n| json!({ "kind": "finish", "name": n, "part": true }),
    );
    let body_id = body.id.to_string();
    let material = look_list(
        d,
        LookKind::Material,
        body.material.as_deref(),
        |n| json!({ "kind": "material", "name": n, "bodies": [body_id] }),
    );
    let mut out: Vec<MenuEntry> = vec![
        MenuItem::submenu(words::FINISH_OF_THIS_FACE.text(), "select-faces", face).into(),
        MenuItem::submenu(
            words::finish_of_label(&body.label).to_string(),
            "select-bodies",
            of_body,
        )
        .into(),
        MenuItem::submenu(
            words::finish_of_label(&part.label).to_string(),
            "part",
            of_part,
        )
        .into(),
    ];
    if let Some(f) = own {
        out.push(
            MenuItem::new(
                words::REMOVE_FACE_FINISH.text(),
                "x",
                "look.remove_face_finish",
                json!({ "face": f.face }),
            )
            .no_keys()
            .into(),
        );
    }
    out.push(MenuEntry::Separator);
    out.push(
        MenuItem::submenu(
            words::material_of_label(&body.label).to_string(),
            "dock-materials",
            material,
        )
        .into(),
    );
    out
}

/// The looks of everything selected in the view, for a face's menu opened
/// on one of several: a finish for every face selected, for
/// every body they are on and for the part, and those bodies' material,
/// each list acting on all of them. One ticked where all of them have it.
fn selection_looks(d: &OpenDocument) -> Vec<MenuEntry> {
    use cad_core::ids::ElementKind;
    use cad_core::materials::LookKind;
    let Some(part) = d.state.part.as_ref() else {
        return vec![];
    };
    let faces: Vec<&cad_core::ids::ElementName> = d
        .selection
        .items
        .iter()
        .filter(|i| i.object == part.name)
        .filter_map(|i| i.element.as_ref())
        .filter(|e| matches!(e.parse(), Some((ElementKind::Face, _))))
        .collect();
    let picked = d.picked_bodies();
    let bodies: Vec<&cad_core::document::Body> = d
        .bodies()
        .iter()
        .filter(|b| picked.contains(&b.name))
        .collect();
    if faces.is_empty() || bodies.is_empty() {
        return vec![];
    }
    // what they all have, else nothing ticked ("" is no look's name)
    fn common<'a>(mut it: impl Iterator<Item = Option<&'a str>>) -> Option<&'a str> {
        let first = it.next().flatten();
        if it.all(|x| x == first) {
            first
        } else {
            Some("")
        }
    }
    let showing = d.state_showing();
    let own_of = |e: &cad_core::ids::ElementName| {
        showing
            .faces
            .iter()
            .find(|f| {
                d.face_finishes
                    .at
                    .get(&f.face)
                    .is_some_and(|at| at.contains(e))
            })
            .map(|f| f.finish.as_str())
    };
    let face_ids: Vec<String> = faces.iter().map(|e| e.0.clone()).collect();
    let face = look_list(
        d,
        LookKind::Finish,
        common(faces.iter().map(|e| own_of(e))),
        |n| json!({ "kind": "finish", "name": n, "faces": face_ids }),
    );
    let ids: Vec<String> = bodies.iter().map(|b| b.id.to_string()).collect();
    let of_bodies = look_list(
        d,
        LookKind::Finish,
        common(bodies.iter().map(|b| d.finish_of(b))),
        |n| json!({ "kind": "finish", "name": n, "bodies": ids }),
    );
    let of_part = look_list(
        d,
        LookKind::Finish,
        showing.part_finish.as_deref(),
        |n| json!({ "kind": "finish", "name": n, "part": true }),
    );
    let material = look_list(
        d,
        LookKind::Material,
        common(bodies.iter().map(|b| b.material.as_deref())),
        |n| json!({ "kind": "material", "name": n, "bodies": ids }),
    );
    let whose = match bodies.as_slice() {
        [b] => b.label.clone(),
        many => words::count_bodies(&many.len()).to_string(),
    };
    let faces_label = words::finish_of_n_faces(&faces.len()).to_string();
    let sub = |label: String, icon: &'static str, rows: Vec<MenuEntry>| -> MenuEntry {
        MenuItem::submenu(label, icon, all_many(rows)).many().into()
    };
    vec![
        sub(faces_label, "select-faces", face),
        sub(
            words::finish_of_whose(&whose).to_string(),
            "select-bodies",
            of_bodies,
        ),
        sub(
            words::finish_of_label(&part.label).to_string(),
            "part",
            of_part,
        ),
        MenuEntry::Separator,
        sub(
            words::material_of_whose(&whose).to_string(),
            "dock-materials",
            material,
        ),
    ]
}

/// `entries`, every item and every row of its submenus said to act on
/// all that is selected (`MenuItem::many`): a list built for several.
fn all_many(entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    entries
        .into_iter()
        .map(|e| match e {
            MenuEntry::Item(mut i) => {
                i.children = all_many(std::mem::take(&mut i.children));
                MenuEntry::Item(i.many())
            }
            sep => sep,
        })
        .collect()
}

/// A material's or finish's list for a submenu: None or Raw, then the
/// library's (past 16, those the part uses and `now`), `now` ticked, then
/// the panel. `args` for each name (`None`: None or Raw).
fn look_list(
    d: &OpenDocument,
    kind: cad_core::materials::LookKind,
    now: Option<&str>,
    args: impl Fn(Option<&str>) -> Value,
) -> Vec<MenuEntry> {
    use cad_core::materials::LookKind;
    const ALL_UP_TO: usize = 16;
    // by id, each with its label
    let lib = d.library();
    let names = d.look_choices(kind);
    let many = names.len() > ALL_UP_TO;
    let is = |a: Option<&str>, b: Option<&str>| match (a, b) {
        (Some(a), Some(b)) => lib.same(kind, a, b),
        (a, b) => a == b,
    };
    let item = |label: &str, name: Option<&str>| -> MenuEntry {
        MenuItem::new(label, "circle", "look.apply", args(name))
            .no_keys()
            .checked(is(now, name))
            .into()
    };
    let mut out = vec![item(cad_core::materials::fixed_row_shown(kind), None)];
    for (n, label) in &names {
        let used = match kind {
            LookKind::Finish => d.finish_in_use(n),
            LookKind::Material => d
                .bodies()
                .iter()
                .any(|b| is(b.material.as_deref(), Some(n))),
        };
        // every material: a menu of them is how one is chosen here
        if kind == LookKind::Material || !many || is(now, Some(n)) || used {
            out.push(item(label, Some(n)));
        }
    }
    out.push(MenuEntry::Separator);
    let (label, icon, panel) = match kind {
        LookKind::Finish => (words::ALL_FINISHES.text(), "dock-finishes", "finishes"),
        LookKind::Material => (words::ALL_MATERIALS.text(), "dock-materials", "materials"),
    };
    out.push(
        MenuItem::new(label, icon, "dock.show", json!({ "panel": panel }))
            .no_keys()
            .into(),
    );
    out
}

/// The part's row in the Outliner: its material and its finish in
/// the display state showing, and its material said per
/// configuration once there is a second.
pub fn part_row(d: &OpenDocument) -> Vec<MenuEntry> {
    let Some(part) = d.state.part.as_ref() else {
        return vec![];
    };
    let material = look_list(
        d,
        LookKind::Material,
        part.material.as_deref(),
        |n| json!({ "kind": "material", "name": n, "part": true }),
    );
    let finish = look_list(
        d,
        LookKind::Finish,
        d.state_showing().part_finish.as_deref(),
        |n| json!({ "kind": "finish", "name": n, "part": true }),
    );
    let mut out: Vec<MenuEntry> = vec![
        MenuItem::submenu(words::MATERIAL.text(), "dock-materials", material).into(),
        MenuItem::submenu(words::FINISH.text(), "dock-finishes", finish).into(),
    ];
    // the part's object, by its name in the protocol
    if let Some(vary) = vary_material_item(d, &ObjectName::from("Part")) {
        out.push(MenuEntry::Separator);
        out.push(vary);
    }
    out
}

/// A face finish's row in the Outliner: a lost one's
/// Re-attach, the next face clicked taking its finish; Remove.
pub fn face_finish_row(d: &OpenDocument, face: &str) -> Vec<MenuEntry> {
    use crate::app_state::face_finishes as ff;
    if d.state_showing().face_finish(face).is_none() {
        return vec![];
    }
    let lost = !ff::bar_up(d) && d.face_finishes.lost(face);
    let mut out: Vec<MenuEntry> = vec![];
    if lost {
        out.push(
            MenuItem::new(
                words::RE_ATTACH.text(),
                "select-faces",
                "look.reattach",
                json!({ "face": face }),
            )
            .no_keys()
            .into(),
        );
    }
    out.push(
        MenuItem::new(
            words::REMOVE_FACE_FINISH.text(),
            "x",
            "look.remove_face_finish",
            json!({ "face": face }),
        )
        .no_keys()
        .into(),
    );
    out
}

/// Delete Body on a body's row: it, or every body selected
/// when it is one of them, in one Delete Body. X does it in the Outliner
/// (through Delete, X everywhere), so X is its key here.
fn delete_body(d: &OpenDocument, id: &ObjectName) -> MenuItem {
    let rows = d.selected_body_rows();
    let ids: Vec<String> = if rows.iter().any(|b| &b.id == id) {
        rows.iter().map(|b| b.id.to_string()).collect()
    } else {
        vec![id.to_string()]
    };
    let label = words::delete_n_bodies(&ids.len()).to_string();
    let mut item = MenuItem::new(
        label,
        "delete-body",
        "feature.delete_body",
        json!({ "bodies": ids }),
    )
    .danger()
    .many();
    item.key_for = Some("edit.delete");
    item
}

/// What right-clicking a material or finish in the Materials tab offers: Apply and Duplicate; one of the part's own (in `own`) Rename too, and Delete, or Revert to Library when it
/// stands in for one of the library's (`app`). The library's are not
/// renamed, deleted or put in categories here.
pub fn look_entry(
    app: &Library,
    own: &Library,
    kind: LookKind,
    name: &str,
    to: &[crate::look_library::Choice],
) -> Vec<MenuEntry> {
    let mine = own.has(kind, name);
    if !mine && !app.has(kind, name) {
        return vec![];
    }
    let k = kind.arg();
    let args = json!({ "kind": k, "name": name });
    let mut out: Vec<MenuEntry> =
        vec![MenuItem::new(words::APPLY.text(), "check", "look.apply", args.clone()).into()];
    if mine {
        out.push(MenuItem::new(words::RENAME.text(), "rename", "part.rename", args.clone()).into());
    }
    out.push(
        MenuItem::new(
            words::DUPLICATE.text(),
            "copy",
            "look.duplicate",
            json!({ "kind": k }),
        )
        .into(),
    );
    // the library's own page of it, where versions of it are made
    let there = match mine {
        true => own.reverts_to(app, kind, name),
        false => app.id_of(kind, name).map(str::to_owned),
    };
    // into the user's library or the organisation's
    if !to.is_empty() || there.is_some() {
        out.push(MenuEntry::Separator);
    }
    if let Some(there) = there {
        let label = cad_words::ui::look_library::OPEN_IN_LIBRARY.text();
        let args = json!({ "kind": "material", "key": format!("{k}:{there}") });
        out.push(MenuItem::new(label, "open", "library.show", args).into());
    }
    for c in to {
        let icon = match c.to {
            cad_core::materials::Shelf::Mine => "library",
            cad_core::materials::Shelf::Organisation => "upload",
        };
        let args = c.args(kind, name);
        out.push(MenuItem::new(&c.label, icon, "look.save_to_library", args).into());
    }
    if mine {
        out.push(MenuEntry::Separator);
        let behind = crate::look_library::behind(app, own, kind, name).is_some();
        // a copy of a library entry goes back to it
        out.push(match own.reverts_to(app, kind, name).is_some() {
            true => {
                let label = match behind {
                    true => cad_words::ui::look_library::UPDATE,
                    false => words::REVERT_TO_LIBRARY,
                };
                MenuItem::new(label.text(), "undo", "look.delete", args).into()
            }
            false => MenuItem::new(words::DELETE.text(), "trash", "look.delete", args)
                .danger()
                .into(),
        });
    }
    out
}

/// What right-clicking a command bar button offers: its
/// size, the one it has checked, and the tab back as the app lays it out;
/// Customise Command Bar…. While customising: its size and
/// Remove from Tab.
pub fn bar_button(
    tab: crate::bar_layout::BarTab,
    command: &str,
    size: crate::bar_layout::Size,
    customising: bool,
) -> Vec<MenuEntry> {
    use crate::bar_layout::Size;
    let args = json!({ "tab": tab.id(), "command": command });
    let mut out: Vec<MenuEntry> = [Size::Large, Size::Small]
        .into_iter()
        .map(|s| {
            MenuItem::new(s.title(), s.icon(), s.command(), args.clone())
                .checked(s == size)
                .into()
        })
        .collect();
    out.push(MenuEntry::Separator);
    if customising {
        out.push(
            MenuItem::new(
                words::REMOVE_FROM_TAB.text(),
                "x",
                "command_bar.remove",
                args,
            )
            .into(),
        );
        return out;
    }
    if !matches!(tab, crate::bar_layout::BarTab::Own(_)) {
        out.push(
            MenuItem::new(
                words::RESET_TAB_LAYOUT.text(),
                "undo",
                "command_bar.reset_tab",
                json!({ "tab": tab.id() }),
            )
            .into(),
        );
    }
    out.push(
        MenuItem::new(
            words::CUSTOMISE_COMMAND_BAR.text(),
            "edit",
            "command_bar.customise",
            Value::Null,
        )
        .into(),
    );
    out
}

/// Standard Views ▸: Isometric, then the six square to the part's planes.
fn standard_views() -> MenuEntry {
    let view = |label: &'static str, icon: &'static str, id: &'static str| -> MenuEntry {
        MenuItem::new(label, icon, id, Value::Null).into()
    };
    MenuItem::submenu(
        words::STANDARD_VIEWS.text(),
        "view-front",
        vec![
            view(words::ISOMETRIC.text(), "part", "view.isometric"),
            MenuEntry::Separator,
            view(words::FRONT.text(), "view-front", "view.front"),
            view(words::BACK.text(), "view-front", "view.back"),
            view(words::LEFT.text(), "view-right", "view.left"),
            view(words::RIGHT.text(), "view-right", "view.right"),
            view(words::TOP.text(), "view-top", "view.top"),
            view(words::BOTTOM.text(), "view-top", "view.bottom"),
        ],
    )
    .into()
}

/// A right-click on empty space in the model's view: how
/// the view looks. Zoom to Fit, the standard views, a part's Section View,
/// and what shows (a part's planes, edges, perspective, materials), each
/// ticked while on. The selection stays as it was.
pub fn view_space(d: &OpenDocument) -> Vec<MenuEntry> {
    let part = d.state.assembly.is_none();
    let view = |label: &'static str, icon: &'static str, id: &'static str| -> MenuEntry {
        MenuItem::new(label, icon, id, Value::Null).into()
    };
    let mut out: Vec<MenuEntry> = vec![
        view(words::ZOOM_TO_FIT.text(), "fit", "view.fit"),
        standard_views(),
    ];
    if part {
        out.push(MenuEntry::Separator);
        out.push(
            MenuItem::new(
                words::SECTION_VIEW.text(),
                "section-view",
                "evaluate.section_view",
                Value::Null,
            )
            .into(),
        );
        out.push(
            MenuItem::new(
                words::DRAFT_ANALYSIS.text(),
                "draft-analysis",
                "evaluate.draft_analysis",
                Value::Null,
            )
            .checked(d.evaluate.draft.is_some())
            .into(),
        );
    }
    out.push(MenuEntry::Separator);
    let toggle = |label: &'static str, icon: &'static str, id: &'static str, on: bool| {
        MenuEntry::from(MenuItem::new(label, icon, id, Value::Null).checked(on))
    };
    // every plane, sketch, axis, point and curve
    out.push(toggle(
        words::REFERENCE_GEOMETRY.text(),
        "references",
        "view.toggle_references",
        d.references,
    ));
    if part {
        out.push(toggle(
            words::PLANES.text(),
            "plane",
            "view.toggle_planes",
            d.planes,
        ));
    }
    out.push(toggle(
        words::EDGES.text(),
        "edges",
        "view.toggle_edges",
        d.edges,
    ));
    // Freeform's alone
    if part && d.is_free() {
        out.push(toggle(
            words::SKETCHES.text(),
            "sketch",
            "view.toggle_sketches",
            d.sketch_switch,
        ));
    }
    out.push(toggle(
        words::PERSPECTIVE.text(),
        "perspective",
        "view.toggle_perspective",
        matches!(
            d.camera.projection,
            cad_render::Projection::Perspective { .. }
        ),
    ));
    out.push(toggle(
        words::RENDER_MATERIALS.text(),
        "render",
        "view.toggle_render",
        d.render,
    ));
    out.push(toggle(
        words::SHADOWS.text(),
        "shadows",
        "view.toggle_shadows",
        d.shadows,
    ));
    out.push(toggle(
        words::AMBIENT_OCCLUSION.text(),
        "occlusion",
        "view.toggle_occlusion",
        d.occlusion,
    ));
    out
}

/// A right-click on what is selected in a sketch, with nothing armed: what the selection's bar
/// offers (`Editor::selection_actions`), the relations first, Delete last
/// and apart.
pub fn sketch_selection(a: &crate::sketch_edit::SelectionActions) -> Vec<MenuEntry> {
    let row = |a: &crate::sketch_edit::SelectionAction| {
        MenuItem::new(a.title.clone(), a.icon, a.command, Value::Null)
    };
    let mut out: Vec<MenuEntry> = a.relations.iter().map(|r| row(r).into()).collect();
    let (delete, rest): (Vec<_>, Vec<_>) = a.rest.iter().partition(|r| r.command == "edit.delete");
    if !out.is_empty() && !rest.is_empty() {
        out.push(MenuEntry::Separator);
    }
    out.extend(rest.into_iter().map(|r| MenuEntry::from(row(r))));
    for d in delete {
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        out.push(row(d).danger().into());
    }
    out
}

/// A right-click on empty space in a sketch, with nothing armed: Exit Sketch, which a right-click
/// there used to do, then looking at the sketch: Normal To, Zoom to Fit
/// and the standard views. The selection stays as it was. A template's
/// sketch, which stays open (`exits` false), has no Exit Sketch.
pub fn sketch_space(exits: bool) -> Vec<MenuEntry> {
    let view = |label: &'static str, icon: &'static str, id: &'static str| -> MenuEntry {
        MenuItem::new(label, icon, id, Value::Null).into()
    };
    let mut out = vec![];
    if exits {
        out.push(view(words::EXIT_SKETCH.text(), "check", "sketch.exit"));
        out.push(MenuEntry::Separator);
    }
    out.extend([
        view(words::NORMAL_TO.text(), "normal", "view.normal_to"),
        view(words::ZOOM_TO_FIT.text(), "fit", "view.fit"),
        standard_views(),
    ]);
    out
}

/// View ▸: looking at what is selected (a right-click selects first). What a
/// curve of Freeform's Curves offers right-clicked, its row or in the view, the
/// curves selected with it too: Hide (Show where they are hidden), Fit Curve and
/// Delete, each on them alone, never the Curves whole (a curve's row hid and
/// selected them all).
pub fn curve_menu(d: &OpenDocument) -> Vec<MenuEntry> {
    let picked = d.selected_curves();
    if picked.is_empty() {
        return vec![];
    }
    let hidden = picked.iter().all(|g| d.curve_hidden(*g));
    let shows = if hidden {
        MenuItem::new(words::SHOW.text(), "eye", "selection.show", Value::Null)
    } else {
        MenuItem::new(words::HIDE.text(), "hide", "selection.hide", Value::Null)
    }
    .many();
    // Join with two or more selected, Unjoin where one of them is joined
    let mut menu: Vec<MenuEntry> = vec![shows.into()];
    if picked.len() > 1 {
        menu.push(
            MenuItem::new(
                words::JOIN_CURVES.text(),
                "link",
                "curves.join",
                Value::Null,
            )
            .many()
            .into(),
        );
    }
    if picked.iter().any(|g| d.curve_joined(*g)) {
        menu.push(
            MenuItem::new(
                words::UNJOIN_CURVES.text(),
                "link",
                "curves.unjoin",
                Value::Null,
            )
            .many()
            .into(),
        );
    }
    menu.push(
        MenuItem::new(words::FIT_CURVE.text(), "bezier", "curves.fit", Value::Null)
            .many()
            .into(),
    );
    // into a group, and out of one
    with_grouping(d, &mut menu);
    menu.extend([
        MenuEntry::Separator,
        MenuItem::new(words::DELETE.text(), "trash", "edit.delete", Value::Null)
            .danger()
            .many()
            .into(),
    ]);
    menu
}

/// Zoom to Selection as a row of its own, where Normal To has nothing to
/// face: a component, a mate.
fn zoom_item() -> MenuEntry {
    MenuItem::new(
        words::ZOOM_TO_SELECTION.text(),
        "fit",
        "view.fit_selection",
        Value::Null,
    )
    .many()
    .into()
}

/// View ›: Normal To what is selected, one thing; Zoom to Selection, any
/// number.
fn view_menu() -> MenuItem {
    MenuItem::submenu(
        words::VIEW.text(),
        "view-front",
        vec![
            MenuItem::new(
                words::NORMAL_TO.text(),
                "normal",
                "view.normal_to",
                Value::Null,
            )
            .into(),
            MenuItem::new(
                words::ZOOM_TO_SELECTION.text(),
                "fit",
                "view.fit_selection",
                Value::Null,
            )
            .many()
            .into(),
        ],
    )
    .many()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(e: &MenuEntry) -> &MenuItem {
        match e {
            MenuEntry::Item(i) => i,
            MenuEntry::Separator => panic!("a separator"),
        }
    }

    fn menu() -> OpenMenu {
        OpenMenu::new(
            (10.0, 10.0),
            vec![
                MenuItem::new("Edit", "edit", "feature.edit", Value::Null).into(),
                MenuEntry::Separator,
                view_menu().into(),
            ],
        )
    }

    #[test]
    fn submenus_open_on_hover_and_close_when_leaving() {
        let mut m = menu();
        assert_eq!(m.level(1), None);
        assert!(m.hover(0, 2));
        assert_eq!(m.path, vec![2]);
        let sub = m.level(1).unwrap();
        assert_eq!(item(&sub[0]).label, "Normal To");
        assert!(!m.hover(1, 0), "a plain row keeps its own level open");
        assert!(m.hover(0, 0));
        assert_eq!(m.level(1), None);
        assert!(!m.hover(0, 1), "a separator opens nothing");
    }

    #[test]
    fn rows_carry_their_command_key() {
        let delete = MenuItem::new("Delete", "trash", "edit.delete", Value::Null);
        assert_eq!(delete.key_for, Some("edit.delete"));
        assert_eq!(delete.command.as_ref().map(|c| c.0), Some("edit.delete"));
        let view = view_menu();
        assert!(view.command.is_none() && view.enabled && view.children.len() == 2);
    }

    /// The Materials tab's menu: the library's entries are
    /// applied or copied; the part's own renamed and deleted, a copy of
    /// the library's reverted.
    #[test]
    fn material_rows_offer_what_they_can() {
        let lib = Library::builtin();
        let labels = |m: &[MenuEntry]| {
            m.iter()
                .filter_map(|e| match e {
                    MenuEntry::Item(i) => Some(i.label.clone()),
                    MenuEntry::Separator => None,
                })
                .collect::<Vec<_>>()
        };
        // the library's: applied or copied, not changed
        let none = Library::default();
        let balsa = look_entry(&lib, &none, LookKind::Material, "Balsa", &[]);
        // its versions are made on its page in the Library
        assert_eq!(labels(&balsa), ["Apply", "Duplicate", "Open in Library"]);
        assert!(look_entry(&lib, &none, LookKind::Material, "Unobtainium", &[]).is_empty());
        // the part's own: renamed and deleted, a copy reverted
        let mut own = Library::default();
        let m = own.add(LookKind::Material, None);
        own.take_copy(&lib, LookKind::Material, "Balsa");
        let l = labels(&look_entry(&lib, &own, LookKind::Material, &m, &[]));
        assert_eq!(l, ["Apply", "Rename", "Duplicate", "Delete"]);
        let l = labels(&look_entry(&lib, &own, LookKind::Material, "Balsa", &[]));
        let copy = ["Apply", "Rename", "Duplicate", "Open in Library"];
        assert_eq!(l, [&copy[..], &["Revert to Library"]].concat());
    }
}

/// A model property's row right-clicked: Rename,
/// Required, Kind ›, Move Up, Move Down, Delete for the model's own; a core
/// or template one only says whether it is required.
pub fn property_row(d: &OpenDocument, key: &str) -> Vec<MenuEntry> {
    use cad_core::properties::{Group, Kind};
    let props = d.properties();
    let Some(p) = props.iter().find(|p| p.property.key == key) else {
        return vec![];
    };
    let q = &p.property;
    let args = json!({ "key": key });
    let required = MenuItem::new(
        words::REQUIRED.text(),
        "check",
        "property.required",
        json!({ "key": key, "required": !q.required }),
    )
    .no_keys()
    .checked(q.required);
    if q.group != Group::Model {
        return vec![required.into()];
    }
    let kind = |label: &str, icon: &'static str, name: &str, on: bool| -> MenuEntry {
        MenuItem::new(
            label,
            icon,
            "property.kind",
            json!({ "key": key, "kind": name }),
        )
        .no_keys()
        .checked(on)
        .into()
    };
    let own: Vec<&str> = props
        .iter()
        .filter(|p| p.property.group == Group::Model)
        .map(|p| p.property.key.as_str())
        .collect();
    let at = own.iter().position(|k| *k == key).unwrap_or(0);
    let mut up = MenuItem::new(
        words::MOVE_UP.text(),
        "chevron-up",
        "property.move",
        json!({ "key": key, "by": -1 }),
    )
    .no_keys();
    up.enabled = at > 0;
    let mut down = MenuItem::new(
        words::MOVE_DOWN.text(),
        "chevron-down",
        "property.move",
        json!({ "key": key, "by": 1 }),
    )
    .no_keys();
    down.enabled = at + 1 < own.len();
    vec![
        MenuItem::new(
            words::RENAME.text(),
            "rename",
            "property.rename",
            args.clone(),
        )
        .no_keys()
        .into(),
        required.into(),
        MenuItem::submenu(
            words::KIND.text(),
            "sliders",
            vec![
                kind(words::TEXT.text(), "label", "text", q.kind == Kind::Text),
                kind(
                    words::NUMBER.text(),
                    "dimension",
                    "number",
                    matches!(q.kind, Kind::Number { .. }),
                ),
                kind(
                    words::CHOICE.text(),
                    "chevron-down",
                    "choice",
                    matches!(q.kind, Kind::Choice { .. }),
                ),
                kind(
                    words::YES_OR_NO.text(),
                    "checkbox",
                    "yes_no",
                    q.kind == Kind::YesNo,
                ),
            ],
        )
        .into(),
        MenuEntry::Separator,
        up.into(),
        down.into(),
        MenuEntry::Separator,
        MenuItem::new(words::DELETE.text(), "trash", "property.delete", args)
            .danger()
            .no_keys()
            .into(),
    ]
}

/// A Choice's value clicked: Not Set, then its choices, the one it is
/// checked.
pub fn property_choices(d: &OpenDocument, key: &str) -> Vec<MenuEntry> {
    use cad_core::properties::Kind;
    let Some(p) = d.properties().iter().find(|p| p.property.key == key) else {
        return vec![];
    };
    let Kind::Choice { choices } = &p.property.kind else {
        return vec![];
    };
    let item = |label: &str, value: &str| -> MenuEntry {
        MenuItem::new(
            label,
            "circle",
            "property.set",
            json!({ "key": key, "value": value }),
        )
        .no_keys()
        .checked(p.property.value == value)
        .into()
    };
    let mut out = vec![item(words::NOT_SET.text(), ""), MenuEntry::Separator];
    out.extend(choices.iter().map(|c| item(c, c)));
    out
}

/// A Choice's cell of the Configuration table clicked:
/// the model's value (the configuration none of its own), then the choices,
/// the configuration's own checked.
pub fn configuration_property_choices(
    d: &OpenDocument,
    id: cad_core::ids::ConfigurationId,
    key: &str,
) -> Vec<MenuEntry> {
    use cad_core::properties::Kind;
    let Some(p) = d.properties().iter().find(|p| p.property.key == key) else {
        return vec![];
    };
    let Kind::Choice { choices } = &p.property.kind else {
        return vec![];
    };
    let own = d
        .configurations()
        .iter()
        .find(|c| c.id == id)
        .and_then(|c| c.properties.get(key).cloned())
        .unwrap_or_default();
    let item = |label: String, value: &str| -> MenuEntry {
        MenuItem::new(
            label,
            "circle",
            "configuration.set_property",
            json!({ "id": id.0, "property": key, "value": value }),
        )
        .no_keys()
        .checked(own == value)
        .into()
    };
    let model = if p.property.value.is_empty() {
        words::THE_MODELS_NOT_SET.text().to_owned()
    } else {
        words::the_models_value(&p.property.value).to_string()
    };
    let mut out = vec![item(model, ""), MenuEntry::Separator];
    out.extend(choices.iter().map(|c| item(c.clone(), c)));
    out
}

/// A property's cell right-clicked: its value the model's again, where the
/// configuration has its own.
pub fn configuration_property_cell(
    d: &OpenDocument,
    id: cad_core::ids::ConfigurationId,
    key: &str,
) -> Vec<MenuEntry> {
    let own = d
        .configurations()
        .iter()
        .find(|c| c.id == id)
        .is_some_and(|c| c.properties.get(key).is_some_and(|v| !v.is_empty()));
    let mut back = MenuItem::new(
        words::USE_THE_MODELS_VALUE.text(),
        "undo",
        "configuration.set_property",
        json!({ "id": id.0, "property": key, "value": "" }),
    )
    .no_keys();
    back.enabled = own;
    if !own {
        back.keys = Some(words::IT_IS_THE_MODELS.text().into());
    }
    vec![
        back.into(),
        MenuItem::new(
            words::SHOW_IN_PROPERTIES.text(),
            "tag",
            "property.show",
            serde_json::Value::Null,
        )
        .no_keys()
        .into(),
    ]
}

/// The Template properties section's menu: with a
/// template, Change Template ›, Update (the library's has moved on),
/// Remove Template; without, Use <each of My templates>; Property
/// Templates… either way.
pub fn property_template(
    d: &OpenDocument,
    lib: &Library,
    shared: &[pdm_protocol::SharedPropertyTemplate],
    update: bool,
) -> Vec<MenuEntry> {
    use cad_core::materials::template_id;
    let used = d
        .property_template()
        .and_then(crate::app_state::property_templates::template_key);
    // the organisation's first, then My templates
    let mut mine: Vec<MenuEntry> = shared
        .iter()
        .map(|t| {
            let id = t.id.0.to_string();
            MenuItem::new(
                words::name_rev_revision(&t.body.name, &t.revision).to_string(),
                "tag",
                "property.use_template",
                json!({ "shared": id }),
            )
            .no_keys()
            .checked(used == Some(id.as_str()))
            .into()
        })
        .collect();
    if !mine.is_empty() && !lib.property_templates.is_empty() {
        mine.push(MenuEntry::Separator);
    }
    mine.extend(lib.property_templates.iter().filter_map(|t| {
        let id = template_id(t)?;
        Some(
            MenuItem::new(
                t.name.clone(),
                "tag",
                "property.use_template",
                json!({ "id": id }),
            )
            .no_keys()
            .checked(used == Some(id))
            .into(),
        )
    }));
    let dialog = MenuItem::new(
        words::PROPERTY_TEMPLATES.text(),
        "sliders",
        "property.templates",
        Value::Null,
    )
    .no_keys();
    if d.property_template().is_none() {
        let mut out = mine;
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        out.push(dialog.into());
        return out;
    }
    let mut refresh = MenuItem::new(
        words::UPDATE.text(),
        "rebuild",
        "property.update_template",
        Value::Null,
    )
    .no_keys();
    refresh.enabled = update;
    if !update {
        refresh.keys = Some(words::IT_IS_THE_LATEST.text().into());
    }
    vec![
        MenuItem::submenu(words::CHANGE_TEMPLATE.text(), "tag", mine).into(),
        refresh.into(),
        MenuItem::new(
            words::REMOVE_TEMPLATE.text(),
            "trash",
            "property.remove_template",
            Value::Null,
        )
        .no_keys()
        .into(),
        MenuEntry::Separator,
        dialog.into(),
    ]
}

/// The ⋯ beside a template's name in Property Templates:
/// Duplicate and Delete Template; one of the organisation's read only here,
/// Duplicate to My templates alone.
pub fn template_more(read_only: bool) -> Vec<MenuEntry> {
    if read_only {
        return vec![
            MenuItem::new(
                words::DUPLICATE_TO_MY_TEMPLATES.text(),
                "copy",
                "property_template.duplicate",
                Value::Null,
            )
            .no_keys()
            .into(),
        ];
    }
    vec![
        MenuItem::new(
            words::DUPLICATE_TEMPLATE.text(),
            "copy",
            "property_template.duplicate",
            Value::Null,
        )
        .no_keys()
        .into(),
        MenuEntry::Separator,
        MenuItem::new(
            words::DELETE_TEMPLATE.text(),
            "trash",
            "property_template.delete",
            Value::Null,
        )
        .danger()
        .no_keys()
        .into(),
    ]
}

/// What a template's Choice starts as, in Property Templates: Not set or
/// one of its list, the one it is checked.
pub fn template_starts(index: usize, choices: &[String], starts: &str) -> Vec<MenuEntry> {
    std::iter::once("")
        .chain(
            choices
                .iter()
                .map(String::as_str)
                .filter(|c| !c.trim().is_empty()),
        )
        .map(|value| {
            let mut m = MenuItem::new(
                if value.is_empty() {
                    words::NOT_SET_2.text()
                } else {
                    value
                },
                "label",
                "property_template.starts",
                json!({ "index": index, "value": value }),
            )
            .no_keys()
            .checked(value == starts);
            m.icon = None;
            m.into()
        })
        .collect()
}
