//! The Script panel's editor: gpui-ce's own
//! gpui-component code editor, in Volastra's colours and beside its keys.
//!
//! The control is the kit's (`gpui_component::input::Editor`): the text as a rope,
//! cursors and selections, undo, indentation, scrolling, Ruby's colours by
//! tree-sitter, marks and the list of completions. What is Volastra's is here: the
//! kit's theme set from Volastra's tokens (`sync_theme`), the keys the editor
//! keeps while it has the focus (`AppState::script_has_keys`), the functions it
//! lists (the engine's `algo.functions`). A mark is the kit's: its squiggle, and
//! its sentence in a popover under the pointer.
//!
//! One editor per algorithmic part in each window, made as
//! the part's Script panel first draws there: its text, cursor and undo are
//! that part's. What the app keeps of a part's script beside the engine's
//! (typed and not run, sent, running) is the part's own
//! (`app_script_run::ScriptDoc`), so a window that draws it later starts
//! from it.

use cad_words::ui::script_editor as words;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, RwLock};

use cad_protocol::methods::algo::Function;
use cad_theme::Theme;
use gpui::{
    App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Subscription, Task, Window, div, px,
};
use gpui_component::highlighter::{Diagnostic, DiagnosticSeverity};
use gpui_component::input::language_config::LanguageConfig;
use gpui_component::input::{
    CompletionProvider, Editor, EditorState, IndentationRules, InputEvent, Position,
    RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, Rope, RopeExt, TabSize,
    TextDecoration, TextDecorationCollection,
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    Documentation, Range as LspRange, TextEdit,
};
use regex::Regex;

use crate::app_state::AppState;
use crate::kit::c;
use crate::windows::WinId;
use cad_core::ids::DocId;

/// How many spaces a block's lines are in from the line that opens it.
const TAB: usize = 2;

/// A mark on a line: a refused call or a syntax error, its sentence shown
/// under the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// The line, from 0.
    pub line: u32,
    /// The columns marked on it, in characters.
    pub from: u32,
    pub to: u32,
    pub text: String,
}

/// What a part's script editor is to take when it next draws: set without
/// a window (a command, a reply), taken by its editor once.
#[derive(Clone, Debug, Default)]
pub struct Pending {
    pub serial: u64,
    pub text: Option<String>,
    pub marks: Vec<Mark>,
    /// Where the cursor goes, line and column from 0.
    pub cursor: Option<(u32, u32)>,
    /// Whether the editor takes the focus, to be typed in.
    pub focus: bool,
    /// Text put in over a range of the script's bytes (empty: at a place),
    /// one step of the editor's Undo: a query a click wrote.
    pub insert: Option<(std::ops::Range<usize>, String)>,
}

impl Pending {
    /// A new take for the editor: its marks as they are, a text or an
    /// insert it has not taken yet kept (it empties them as it takes them),
    /// the cursor and the focus left where they are.
    pub fn next(&mut self) {
        self.serial += 1;
        self.cursor = None;
        self.focus = false;
    }
}

/// What the app keeps of its script editors: a view per window, as the
/// Terminal's are, holding an editor per part.
#[derive(Default)]
pub struct Scripts {
    pub views: HashMap<WinId, Entity<ScriptView>>,
    /// The window whose editor has the focus.
    pub focused: Option<WinId>,
    /// The script's functions as the engine lists them, shared with each
    /// editor's completions.
    pub functions: Arc<RwLock<Vec<Function>>>,
    pub asked_functions: bool,
    /// The editor is to give up the focus: a command it let through opens
    /// what is typed in next (`ScriptKey::AppLeaving`).
    pub leaving: bool,
}

/// The theme the kit was last set from: its name and the two tokens that
/// tell a variant apart.
static THEMED: std::sync::Mutex<Option<(String, [u32; 3])>> = std::sync::Mutex::new(None);

fn hex(rgba: cad_theme::Rgba) -> String {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        c(rgba.r),
        c(rgba.g),
        c(rgba.b),
        c(rgba.a)
    )
}

fn stamp(t: &Theme) -> (String, [u32; 3]) {
    let key = |r: cad_theme::Rgba| {
        u32::from_be_bytes([
            (r.r * 255.0) as u8,
            (r.g * 255.0) as u8,
            (r.b * 255.0) as u8,
            (r.a * 255.0) as u8,
        ])
    };
    (
        t.name.clone(),
        [key(t.ui.bg_base), key(t.code.keyword), key(t.ui.accent)],
    )
}

/// The kit's highlight theme from Volastra's tokens: the colours of a
/// script's words, in the editor and wherever a script is shown (the
/// compare of two versions). None where the theme's
/// code colours do not read.
pub fn highlight_theme(t: &Theme) -> Option<gpui_component::highlighter::HighlightTheme> {
    let dark = matches!(t.variant, cad_theme::Variant::Dark);
    let k = &t.code;
    let u = &t.ui;
    let style = |color: cad_theme::Rgba| serde_json::json!({ "color": hex(color) });
    let opaque = |tint: cad_theme::Rgba| u.bg_elevated.mix(tint.with_alpha(1.0), tint.a);
    let highlight = serde_json::json!({
        "name": t.name,
        "appearance": if dark { "dark" } else { "light" },
        "style": {
            "editor.background": hex(u.bg_base),
            "editor.foreground": hex(k.text),
            "editor.active_line.background": hex(k.current_line),
            "editor.line_number": hex(k.line_number),
            "editor.active_line_number": hex(k.line_number_current),
            "editor.invisible": hex(k.line_number),
            "editor.gutter.background": hex(u.bg_base),
            "syntax": {
                "keyword": style(k.keyword),
                "boolean": style(k.keyword),
                "string": style(k.string),
                "string_special": style(k.string),
                "string_escape": style(k.symbol),
                "string_regex": style(k.string),
                "string_special_symbol": style(k.symbol),
                "number": style(k.number),
                "comment": { "color": hex(k.comment), "font_style": "italic" },
                "comment_doc": { "color": hex(k.comment), "font_style": "italic" },
                "function": style(k.function),
                "constructor": style(k.constant),
                "constant": style(k.constant),
                "type": style(k.constant),
                "property": style(k.named),
                "label": style(k.named),
                "variable": style(k.text),
                "variable_special": style(k.keyword),
                "operator": style(k.text),
                "punctuation": style(k.text),
                "punctuation_bracket": style(k.text),
                "punctuation_delimiter": style(k.text),
                "punctuation_special": style(k.symbol),
                "embedded": style(k.text),
            },
        },
    });
    // a mark's squiggle, and its sentence in the popover the pointer brings
    // up: the tint laid over the popover's ground, so the code under it does
    // not show through. The kit reads these beside the editor's colours.
    let mut highlight = highlight;
    if let Some(style) = highlight["style"].as_object_mut() {
        for (key, colour) in [
            ("error", u.error),
            ("error.background", opaque(u.error_bg)),
            ("error.border", u.error),
            ("warning", u.warning),
            ("warning.background", opaque(u.warning_bg)),
            ("warning.border", u.warning),
            ("info", u.info),
            ("info.background", u.bg_elevated),
            ("info.border", u.border),
            ("hint", u.text_muted),
            ("hint.background", u.bg_elevated),
            ("hint.border", u.border),
        ] {
            style.insert(key.into(), hex(colour).into());
        }
    }
    match serde_json::from_value(highlight) {
        Ok(h) => Some(h),
        Err(e) => {
            log::warn!("script editor: the theme's code colours: {e}");
            None
        }
    }
}

/// Sets the kit's theme from Volastra's, when it changed: the editor's
/// colours are Theme tokens, the kit's own never shown.
pub fn sync_theme(state: &Entity<AppState>, cx: &mut App) {
    let now = stamp(&state.read(cx).theme);
    {
        let mut themed = THEMED.lock().unwrap_or_else(|e| e.into_inner());
        if themed.as_ref() == Some(&now) {
            return;
        }
        *themed = Some(now);
    }
    let t = state.read(cx).theme.clone();
    let t = &t;
    let Some(highlight) = highlight_theme(t) else {
        return;
    };
    let u = &t.ui;
    let theme = gpui_component::theme::Theme::global_mut(cx);
    theme.highlight_theme = Arc::new(highlight);
    // the two of the kit's older tokens its editor reads: the lit row of
    // the completions, and their popover
    theme.tokens.accent = c(u.bg_selected).into();
    theme.tokens.popover = c(u.bg_elevated).into();
    theme.mono_font_family = crate::assets::MONO.into();
    theme.mono_font_size = px(12.5);
    let col = &mut theme.colors;
    col.background = c(u.bg_base);
    col.foreground = c(u.text);
    col.border = c(u.border);
    col.input = c(u.border);
    col.ring = c(u.border_focus);
    col.caret = c(u.accent);
    col.selection = c(u.accent_bg);
    col.muted = c(u.bg_surface);
    col.muted_foreground = c(u.text_muted);
    col.accent = c(u.bg_hover);
    col.accent_foreground = c(u.text_strong);
    col.popover = c(u.bg_elevated);
    col.popover_foreground = c(u.text);
    col.list = c(u.bg_elevated);
    col.list_active = c(u.bg_selected);
    col.list_active_border = c(u.border_focus);
    col.list_hover = c(u.bg_hover);
    col.scrollbar = c(u.bg_base);
    col.scrollbar_thumb = c(u.scroll_thumb);
    col.scrollbar_thumb_hover = c(u.text_faint);
    col.danger = c(u.error);
    col.red = c(u.error);
    col.warning = c(u.warning);
    col.yellow = c(u.warning);
    col.info = c(u.info);
    col.blue = c(u.info);
    col.success = c(u.success);
    col.green = c(u.success);
    col.primary = c(u.accent);
    col.primary_foreground = c(u.accent_fg);
    col.link = c(u.accent);
    col.window_border = c(u.border);
    col.overlay = c(u.shadow);
    gpui_component::theme::Theme::sync_base(cx);
    cx.refresh_windows();
}

/// Notes whether window `win`'s editor has the focus, as a key comes: the
/// keys are then its own (`AppState::script_has_keys`).
pub fn note_focus(state: &Entity<AppState>, win: WinId, window: &Window, cx: &mut App) {
    let handle = state
        .read(cx)
        .scripts
        .views
        .get(&win)
        .and_then(|v| v.read(cx).showing().map(|e| e.focus_handle(cx)));
    let focused = handle.is_some_and(|h| h.contains_focused(window, cx));
    state.update(cx, |s, _| {
        if focused {
            s.scripts.focused = Some(win);
        } else if s.scripts.focused == Some(win) {
            s.scripts.focused = None;
        }
    });
}

/// Whose a key is while the editor has the keys (`AppState::script_key`).
pub(crate) enum ScriptKey {
    /// Typed into the script.
    Editor,
    /// The keymap's, the caret staying in the script.
    App,
    /// The keymap's, the editor giving up the keys: what the command opens
    /// (the palette) takes what is typed next.
    AppLeaving,
}

/// One part's editor in a window.
struct DocEditor {
    editor: Entity<EditorState>,
    /// The part's `Pending` serial taken.
    seen: u64,
    _subscription: Subscription,
    /// Where its cursor is, told to the part as it moves.
    _observer: Subscription,
    /// The lines after Build to Here's, faint.
    faint: Option<TextDecorationCollection>,
    /// The line a face pointed at in the view made, and the query a click
    /// wrote, lit.
    lit: Option<RangeDecorationCollection>,
    /// What the decorations were last made for.
    decorated: Option<Decorated>,
}

/// What a part's editor is decorated with: the line Build to Here built to
/// (from 1), the line a pointed face's maker is on (from 1), the bytes of
/// a query a click wrote, and the text they are of.
#[derive(Clone, Debug, PartialEq)]
pub struct Decorated {
    pub here: Option<u32>,
    pub pointed: Option<u32>,
    pub written: Option<std::ops::Range<usize>>,
    pub text_len: usize,
}

/// The bytes of line `line` (from 0) of `text`, its end of line left out.
fn line_bytes(text: &str, line: u32) -> Option<std::ops::Range<usize>> {
    let mut start = 0;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i as u32 == line {
            let body = l.trim_end_matches(['\n', '\r']);
            return Some(start..start + body.len());
        }
        start += l.len();
    }
    None
}

/// The first byte of line `line` (from 0) of `text`; its end past the last.
fn line_start(text: &str, line: u32) -> usize {
    text.split_inclusive('\n')
        .take(line as usize)
        .map(str::len)
        .sum()
}

/// The Script panel's editors in one window: one per algorithmic part, the
/// one of the part showing drawn.
pub struct ScriptView {
    state: Entity<AppState>,
    win: WinId,
    editors: HashMap<DocId, DocEditor>,
    /// The part whose editor drew last.
    shown: Option<DocId>,
}

impl ScriptView {
    pub fn new(
        state: Entity<AppState>,
        win: WinId,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // the kit is set up as the app starts (`run`); a window made where
        // it was not still has its theme
        if !cx.has_global::<gpui_component::theme::Theme>() {
            gpui_component::init(cx);
        }
        sync_theme(&state, cx);
        Self {
            state,
            win,
            editors: HashMap::new(),
            shown: None,
        }
    }

    /// The editor of the part showing, once it has drawn.
    pub fn showing(&self) -> Option<&Entity<EditorState>> {
        self.editors.get(&self.shown?).map(|e| &e.editor)
    }

    /// A new editor for part `doc`, holding `text` and its marks.
    fn make(
        &mut self,
        doc: DocId,
        text: String,
        marks: &[Mark],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DocEditor {
        let functions = self.state.read(cx).scripts.functions.clone();
        let (opens, closes) = ruby_indents().clone();
        gpui_component::input::set_language_config(
            "ruby",
            LanguageConfig::default().indentation_rules(IndentationRules::new(opens, closes)),
            cx,
        );
        let editor = cx.new(|cx| {
            let mut e = EditorState::new(window, cx)
                .language("ruby")
                .line_number(true)
                .soft_wrap(false)
                .indent_guides(true)
                .tab_size(TabSize {
                    tab_size: TAB,
                    hard_tabs: false,
                });
            e.lsp_mut().completion_provider = Some(Rc::new(Functions { functions }));
            e.set_value(text, window, cx);
            put_marks(&mut e, marks, cx);
            e
        });
        let watched = self.state.clone();
        let win = self.win;
        let subscription = cx.subscribe_in(
            &editor,
            window,
            move |_, editor, event: &InputEvent, window, cx| match event {
                InputEvent::Focus => watched.update(cx, |s, cx| {
                    s.scripts.focused = Some(win);
                    if let Some(d) = s.doc_mut(doc) {
                        d.script.in_editor = true;
                    }
                    cx.notify();
                }),
                InputEvent::Blur => watched.update(cx, |s, cx| {
                    if s.scripts.focused == Some(win) {
                        s.scripts.focused = None;
                    }
                    if let Some(d) = s.doc_mut(doc) {
                        d.script.in_editor = false;
                    }
                    cx.notify();
                }),
                // what is typed is kept by the part, not run: a copy of the
                // text, which is at most 256 KB (`cad_algo::SCRIPT_MAX`)
                InputEvent::Change => {
                    let (text, at) = {
                        let e = editor.read(cx);
                        (e.value().to_string(), e.cursor())
                    };
                    // one letter typed, and it ends a block: the line goes
                    // back to where the block began (a change of its own,
                    // told in its turn)
                    let was = watched
                        .read(cx)
                        .doc(doc)
                        .map(|d| d.script.text_now(&d.state).len());
                    let back = (was.map(|n| n + 1) == Some(text.len()))
                        .then(|| outdent(&text, at))
                        .flatten();
                    watched.update(cx, |s, cx| {
                        s.script_typed(doc, text);
                        cx.notify();
                    });
                    editor.update(cx, |e, cx| {
                        // what a mark said is over the lines being typed
                        e.clear_diagnostic_popover(cx);
                        if let Some(spaces) = back {
                            let at = at - spaces.len();
                            e.set_selected_range(spaces, cx);
                            e.replace("", window, cx);
                            e.set_selected_range(at..at, cx);
                        }
                    });
                }
                InputEvent::PressEnter { .. } => {}
            },
        );
        // the cursor's line lights what it made, and a click writes its
        // query where the cursor is: told only as it moves
        let told = self.state.clone();
        let observer = cx.observe_in(&editor, window, move |_, editor, _, cx| {
            let e = editor.read(cx);
            let at = crate::app_script_view::ScriptCursor {
                line: e.cursor_position().line,
                offset: e.cursor(),
            };
            told.update(cx, |s, cx| {
                if let Some(d) = s.doc_mut(doc)
                    && d.script.cursor != Some(at)
                {
                    d.script.cursor = Some(at);
                    cx.notify();
                }
            });
        });
        DocEditor {
            editor,
            seen: 0,
            _subscription: subscription,
            _observer: observer,
            faint: None,
            lit: None,
            decorated: None,
        }
    }

    /// Takes what waits for part `doc`'s editor, once.
    fn take_pending(&mut self, doc: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self
            .state
            .read(cx)
            .doc(doc)
            .map(|d| d.script.pending.clone())
        else {
            return;
        };
        let Some(e) = self.editors.get_mut(&doc) else {
            return;
        };
        if pending.serial == e.seen {
            return;
        }
        e.seen = pending.serial;
        // taken once: a later take does not put them in again
        if pending.text.is_some() || pending.insert.is_some() {
            self.state.update(cx, |s, _| {
                if let Some(d) = s.doc_mut(doc) {
                    d.script.pending.text = None;
                    d.script.pending.insert = None;
                }
            });
        }
        e.editor.update(cx, |e, cx| {
            if let Some(text) = pending.text {
                e.set_value(text, window, cx);
            }
            // a query a click wrote, over what it replaces: one step of Undo
            if let Some((range, text)) = pending.insert {
                e.set_selected_range(range, cx);
                e.replace(text, window, cx);
            }
            put_marks(e, &pending.marks, cx);
            if let Some((line, col)) = pending.cursor {
                e.set_cursor_position(Position::new(line, col), window, cx);
            }
            if pending.focus {
                e.focus(window, cx);
            }
            cx.notify();
        });
    }
}

impl ScriptView {
    /// Puts on part `doc`'s editor what the view and the part say of its
    /// lines: those after Build to Here's faint, the line
    /// a face pointed at was made by and a query a click wrote lit. Made
    /// again only where what they are of changed.
    fn decorate(&mut self, doc: DocId, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let Some(d) = s.doc(doc) else { return };
        let text = d.script.text_now(&d.state);
        let want = Decorated {
            here: d
                .state
                .algo
                .as_ref()
                .and_then(|a| a.here)
                .filter(|_| d.script.typed.is_none()),
            pointed: crate::app_script_view::pointed_line(d),
            written: crate::app_script_view::written_range(d, &text),
            text_len: text.len(),
        };
        let accent = s.theme.ui.accent;
        let Some(e) = self.editors.get_mut(&doc) else {
            return;
        };
        if e.decorated.as_ref() == Some(&want) {
            return;
        }
        let faint: Vec<TextDecoration> = want
            .here
            .map(|here| {
                let start = line_start(&text, here);
                let style = gpui::HighlightStyle {
                    fade_out: Some(0.6),
                    ..Default::default()
                };
                (start < text.len())
                    .then(|| TextDecoration::new(start..text.len(), style))
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        let mut lit = vec![];
        if let Some(r) = want
            .pointed
            .and_then(|l| line_bytes(&text, l.checked_sub(1)?))
        {
            lit.push(
                RangeDecoration::new(r)
                    .with_style(RangeDecorationStyle::Fill)
                    .with_color(c(accent.with_alpha(accent.a * 0.14))),
            );
        }
        if let Some(r) = want.written.clone() {
            lit.push(
                RangeDecoration::new(r)
                    .with_style(RangeDecorationStyle::Fill)
                    .with_color(c(accent.with_alpha(accent.a * 0.24))),
            );
        }
        let editor = e.editor.clone();
        match &e.faint {
            Some(f) => f.set(faint, cx),
            None => {
                e.faint =
                    Some(editor.update(cx, |ed, cx| ed.create_decorations_collection(faint, cx)))
            }
        }
        match &e.lit {
            Some(l) => l.set(lit, cx),
            None => {
                e.lit = Some(
                    editor.update(cx, |ed, cx| ed.create_range_decorations_collection(lit, cx)),
                )
            }
        }
        e.decorated = Some(want);
    }
}

/// How Ruby's blocks indent, as the editor takes it: a line that opens one
/// (`do |s|`, an open bracket, `if`, `else`), unless it closes it too, and what
/// closes one.
fn ruby_indents() -> &'static (Regex, Regex) {
    static RULES: LazyLock<(Regex, Regex)> = LazyLock::new(|| {
        let opens = concat!(
            r"(^|\s)do(\s*\|[^|]*\|)?$",
            r"|[\{\(\[](\s*\|[^|]*\|)?$",
            r"|^\s*(else|begin|ensure|rescue\b.*)$",
            r"|^\s*(if|elsif|unless|while|until|case|when|for|def|class|module)\b",
            // not one that ends it on the same line
            r".*([^d]|[^n]d|[^e]nd)$",
        );
        let closes = r"^\s*(end\b|[\}\)\]])";
        (
            Regex::new(opens).expect("a pattern of our own"),
            Regex::new(closes).expect("a pattern of our own"),
        )
    });
    &RULES
}

/// The spaces to take from the front of the line the cursor is on, its word
/// that ends a block (`end`, `else`) just typed at `cursor`: the block's own
/// indent goes, as an editor for code does. None: it is where it belongs.
fn outdent(text: &str, cursor: usize) -> Option<std::ops::Range<usize>> {
    const BACK: &[&str] = &["end", "else", "elsif", "when", "ensure", "rescue"];
    let start = text.get(..cursor)?.rfind('\n').map_or(0, |n| n + 1);
    let indent = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let line = &text[start..cursor];
    let after = text[cursor..].lines().next().unwrap_or_default();
    if !BACK.contains(&line.trim_start_matches(' ')) || !after.trim().is_empty() {
        return None;
    }
    let before = text[..start].lines().rev().find(|l| !l.trim().is_empty())?;
    let inside = match ruby_indents().0.is_match(before.trim_end()) {
        true => indent(before),
        false => indent(before).saturating_sub(TAB),
    };
    let excess = indent(line).checked_sub(inside).filter(|n| *n > 0)?;
    Some(start..start + excess)
}

/// Puts `marks` on an editor, in place of its last, whose popover goes with
/// them.
fn put_marks(e: &mut EditorState, marks: &[Mark], cx: &mut Context<EditorState>) {
    e.clear_diagnostic_popover(cx);
    if let Some(d) = e.diagnostics_mut() {
        d.clear();
        for m in marks {
            d.push(
                Diagnostic::new(
                    Position::new(m.line, m.from)..Position::new(m.line, m.to),
                    m.text.clone(),
                )
                .with_severity(DiagnosticSeverity::Error),
            );
        }
    }
}

impl Render for ScriptView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_theme(&self.state, cx);
        let s = self.state.read(cx);
        // an editor goes with its part
        let open: HashSet<DocId> = s.documents.iter().map(|d| d.id).collect();
        self.editors.retain(|id, _| open.contains(id));
        let showing = s.active().filter(|d| d.state.algo.is_some()).map(|d| {
            (
                d.id,
                d.script.text_now(&d.state),
                d.script.pending.serial,
                d.script.pending.marks.clone(),
                s.script_read_only(d.id),
            )
        });
        let Some((doc, text, serial, marks, read_only)) = showing else {
            self.shown = None;
            return div().id("script-editor").size_full();
        };
        if !self.editors.contains_key(&doc) {
            let mut made = self.make(doc, text, &marks, window, cx);
            made.seen = serial;
            self.editors.insert(doc, made);
            // made from the text as it stands, which holds what waited for
            // it: a replace the command line sent to a part not showing is
            // not put in again
            self.state.update(cx, |s, _| {
                if let Some(d) = s.doc_mut(doc) {
                    d.script.pending.text = None;
                    d.script.pending.insert = None;
                }
            });
        }
        self.shown = Some(doc);
        self.take_pending(doc, window, cx);
        // whether the editor has the focus, asked of it as it draws (a
        // window draws again as the focus moves): its cursor's line lights
        // what it made, and a click in the view writes a query
        let focused = self
            .editors
            .get(&doc)
            .is_some_and(|e| e.editor.focus_handle(cx).contains_focused(window, cx));
        self.state.update(cx, |s, cx| {
            if let Some(d) = s.doc_mut(doc)
                && d.script.in_editor != focused
            {
                d.script.in_editor = focused;
                cx.notify();
            }
        });
        self.decorate(doc, cx);
        let editor = &self.editors[&doc].editor;
        let left = editor.clone();
        div()
            .id("script-editor")
            // the kit keeps a mark's popover once the pointer is off the
            // editor altogether
            .on_hover(move |over, _, cx| {
                if !over {
                    left.update(cx, |e, cx| e.clear_diagnostic_popover(cx));
                }
            })
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                Editor::new(editor)
                    .appearance(false)
                    .bordered(false)
                    .readonly(read_only)
                    .h_full(),
            )
    }
}

/// The script's functions as a name is typed: each the engine lists, its
/// call and title, its help under it.
struct Functions {
    functions: Arc<RwLock<Vec<Function>>>,
}

impl CompletionProvider for Functions {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        // the word typed so far: letters, digits and _ back from the cursor
        let line = text.offset_to_position(offset);
        let start_of_line = text.line_start_offset(line.line as usize);
        let typed: String = text.slice(start_of_line..offset).to_string();
        let word: String = typed
            .chars()
            .rev()
            .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        // after `s.` a sketch's shapes, elsewhere the rest
        let before = &typed[..typed.len() - word.len()];
        let on_sketch = before.ends_with('.');
        let from = Position::new(line.line, line.character - word.chars().count() as u32);
        let functions = self.functions.read().map(|f| f.clone()).unwrap_or_default();
        // the script's own first: its arguments and what it has set
        let given = cad_tools::script_names::given(&text.to_string());
        let own = given
            .into_iter()
            .filter(|_| !on_sketch && !word.is_empty())
            .filter(|g| g.name.starts_with(word.as_str()) && g.name != word)
            .map(|g| CompletionItem {
                label: g.name.clone(),
                kind: Some(CompletionItemKind::VARIABLE),
                detail: g.argument.then(|| words::ARGUMENT.text().to_owned()),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                    range: LspRange::new(from, line),
                    new_text: g.name,
                })),
                ..Default::default()
            });
        let listed = functions
            .iter()
            .filter(|f| f.call.starts_with("s.") == on_sketch)
            .filter(|f| {
                let name = f.name.rsplit('.').next().unwrap_or(&f.name);
                !word.is_empty() && name.starts_with(word.as_str())
            })
            .map(|f| {
                let name = f.name.rsplit('.').next().unwrap_or(&f.name).to_owned();
                CompletionItem {
                    label: name.clone(),
                    kind: Some(CompletionItemKind::FUNCTION),
                    detail: Some(format!("{} — {}", f.call, f.title)),
                    // each argument a line of its own
                    documentation: (!f.help.is_empty()).then(|| {
                        Documentation::String(
                            f.help
                                .lines()
                                .map(|l| format!("- {l}"))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    }),
                    text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                        range: LspRange::new(from, line),
                        new_text: name,
                    })),
                    ..Default::default()
                }
            });
        let items: Vec<CompletionItem> = own.chain(listed).collect();
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        new_text
            .chars()
            .last()
            .is_some_and(|ch| ch.is_alphanumeric() || ch == '_' || ch == '.')
    }
}

impl AppState {
    /// Whether the keys are the Script panel's editor's: it was clicked in
    /// this window and shows. The app keeps Save and Quit, as it does over
    /// the Terminal (`terminal_key`).
    pub(crate) fn script_has_keys(&self) -> bool {
        self.scripts.focused == Some(self.windows.current())
            && self.panel_showing(crate::docks::PanelId::Script)
    }

    /// Whose a key pressed while the editor has the keys is. One with ⌘ or
    /// Ctrl is the keymap's (the palette, closing a tab, the next tab): the
    /// kit's own chords (⌘Z, ⌘C, ⌘F) ran as its bindings before the app
    /// saw the key. Every other key is the editor's.
    pub(crate) fn script_key(&self, chord: &str) -> ScriptKey {
        let mut rest = chord;
        let mut chorded = false;
        loop {
            let cut = ["cmd-", "ctrl-", "alt-", "shift-"]
                .into_iter()
                .find_map(|p| {
                    rest.strip_prefix(p)
                        .filter(|r| !r.is_empty())
                        .map(|r| (p, r))
                });
            let Some((p, r)) = cut else { break };
            chorded |= matches!(p, "cmd-" | "ctrl-");
            rest = r;
        }
        // Esc stops the script running
        if !chorded {
            return match self.key_command(chord).as_deref() {
                Some("algo.stop") => ScriptKey::App,
                _ => ScriptKey::Editor,
            };
        }
        match self.key_command(chord).as_deref() {
            // Save and Run Script keep the caret where it was; a chord with
            // no command does nothing
            Some("file.save" | "algo.run") | None => ScriptKey::App,
            // anything else may open what is typed in next (the palette)
            Some(_) => ScriptKey::AppLeaving,
        }
    }

    /// `debug.script_editor` (harness and debug builds): puts in the editor
    /// of the algorithmic part showing `{"text"}` or the file at `{"file"}`,
    /// as typed and not run; `{"marks": [{"line", "from", "to", "text"}]}`
    /// (lines and columns from 1), `{"cursor": [line, column]}`, `{"focus":
    /// true}` to type in it; `{"out": path}` writes the text the editor
    /// holds.
    pub(crate) fn debug_script_editor(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        use serde_json::Value;
        let doc = self
            .active()
            .filter(|d| d.state.algo.is_some())
            .map(|d| d.id)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        if let Some(out) = args.get("out").and_then(Value::as_str) {
            let d = self
                .doc(doc)
                .ok_or(cad_words::Text::from(words::NO_SUCH_PART))?;
            let text = d.script.text_now(&d.state);
            return std::fs::write(out, text)
                .map_err(|e| cad_kernel::written::why_not_written(std::path::Path::new(out), &e));
        }
        let text = match (args.get("text"), args.get("file")) {
            (Some(Value::String(t)), _) => Some(t.clone()),
            // a saved script's uid line is its file's, never the script's
            (_, Some(Value::String(f))) => {
                let t = std::fs::read_to_string(f)
                    .map_err(|e| cad_words::Text::verbatim(format!("{f}: {e}")))?;
                Some(cad_files::script_uid(&t).1.to_owned())
            }
            _ => None,
        };
        let at = |v: &Value, k: &str| {
            v.get(k)
                .and_then(Value::as_u64)
                .map(|n| n.saturating_sub(1) as u32)
                .unwrap_or(0)
        };
        let marks: Option<Vec<Mark>> = args.get("marks").and_then(Value::as_array).map(|marks| {
            marks
                .iter()
                .map(|m| Mark {
                    line: at(m, "line"),
                    from: at(m, "from"),
                    to: at(m, "to"),
                    text: m
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                })
                .collect()
        });
        let cursor = args.get("cursor").and_then(Value::as_array).and_then(|c| {
            let n = |i: usize| {
                c.get(i)
                    .and_then(Value::as_u64)
                    .map(|v| v.saturating_sub(1) as u32)
            };
            Some((n(0)?, n(1)?))
        });
        let focus = args.get("focus").and_then(Value::as_bool) == Some(true);
        if let Some(text) = &text {
            self.script_typed(doc, text.clone());
        }
        let d = self
            .doc_mut(doc)
            .ok_or(cad_words::Text::from(words::NO_SUCH_PART))?;
        let p = &mut d.script.pending;
        p.serial += 1;
        p.text = text;
        if let Some(marks) = marks {
            p.marks = marks;
        }
        p.cursor = cursor;
        p.focus = focus;
        self.dock_show(crate::docks::PanelId::Script);
        self.ask_script_functions();
        Ok(())
    }

    /// Asks the engine once for the functions a script can call: the
    /// completions, and the stub a code editor reads.
    pub(crate) fn ask_script_functions(&mut self) {
        if !self.scripts.asked_functions {
            self.scripts.asked_functions = true;
            self.worker.submit_as(crate::busy::Task::Background, |k| {
                let asked = crate::app_state::block(k.call(
                    cad_protocol::methods::algo::FUNCTIONS,
                    serde_json::json!({}),
                ));
                match asked.and_then(|r| r.parse::<cad_protocol::methods::algo::FunctionsResult>())
                {
                    Ok(r) => crate::app_state::KernelReply::ScriptFunctions(r.functions),
                    Err(e) => {
                        log::warn!("script editor: the engine's functions: {e}");
                        crate::app_state::KernelReply::ScriptFunctions(Vec::new())
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block's lines indent as Enter ends the one that opens it.
    #[test]
    fn a_line_that_opens_a_block_indents_the_next() {
        let opens = |l: &str| ruby_indents().0.is_match(l);
        for l in [
            "ring = sketch(:xy, name: \"Ring\") do |s|",
            "holes.times do |i|",
            "  loop do",
            "[1, 2].each { |x|",
            "points = [",
            "if holes > 3",
            "  else",
            "def wall(x, y)",
        ] {
            assert!(opens(l), "{l}");
        }
        for l in [
            "extrude ring, height",
            "end",
            "s.circle([0, 0], radius: 2)",
            "if a then b end",
            "x = 3 if holes > 3",
            "redo_it = undo",
        ] {
            assert!(!opens(l), "{l}");
        }
    }

    /// `end` typed in a block goes back to where the block began.
    #[test]
    fn the_word_that_ends_a_block_goes_back() {
        let typed = |text: &str| {
            outdent(text, text.len()).map(|r| format!("{}{}", &text[..r.start], &text[r.end..]))
        };
        assert_eq!(
            typed("a do |s|\n  s.x\n  end").as_deref(),
            Some("a do |s|\n  s.x\nend")
        );
        // a block in a block, and one with nothing in it
        assert_eq!(
            typed("a do\n  b do\n    c\n    end").as_deref(),
            Some("a do\n  b do\n    c\n  end")
        );
        assert_eq!(typed("a do\n  end").as_deref(), Some("a do\nend"));
        assert_eq!(
            typed("if a\n  b\n  else").as_deref(),
            Some("if a\n  b\nelse")
        );
        // already back, or no word that ends one, or more on its line
        assert_eq!(typed("a do |s|\n  s.x\nend"), None);
        assert_eq!(typed("a do\n  extend"), None);
        assert_eq!(outdent("a do\n  end x", 10), None);
    }

    /// A line's bytes leave its end of line out, CR LF too; the last line
    /// needs none; a line past the end has none.
    #[test]
    fn a_lines_bytes_leave_its_end_out() {
        let text = "ab\r\ncd\néf";
        assert_eq!(line_bytes(text, 0), Some(0..2));
        assert_eq!(line_bytes(text, 1), Some(4..6));
        assert_eq!(line_bytes(text, 2), Some(7..10));
        assert_eq!(line_bytes(text, 3), None);
        assert_eq!(line_start(text, 0), 0);
        assert_eq!(line_start(text, 1), 4);
        assert_eq!(line_start(text, 2), 7);
        assert_eq!(line_start(text, 9), text.len(), "past the last, its end");
    }
}
