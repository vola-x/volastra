//! The Text pane's font list: the fonts on this computer, each drawn in its
//! own letters, those this part's texts use first, narrowed by a search that
//! takes the keys while it is open (the Text tool's words do not). Pointing at
//! one shows the Text tool's letters in it once its file is read; a click
//! picks it (`sketch.tool_option` "font", the tool's or the selected text's,
//! one command for both). The listing is `cad_drawing::fonts`'.

use crate::app_state::AppState;
use crate::sketch_edit::SearchOf;
use cad_protocol::sketch::EntitySource;
use cad_words::ui::app_font_list as words;
use serde_json::{Value, json};

/// The list, open.
#[derive(Clone, Debug, Default)]
pub struct FontList {
    /// The family pointed at, its letters shown in the tool's.
    pub hover: Option<String>,
}

/// A row of the list: a group's heading, or a family.
#[derive(Clone, Debug, PartialEq)]
pub enum FontRow {
    Group(&'static str),
    Font(String),
}

impl AppState {
    /// `sketch.font_list` ({"open"?: bool}, else it flips) and
    /// `sketch.font_search` ({"text"?}: set, else typed in); Esc while it is
    /// open closes it. None for any other command.
    pub(crate) fn font_list_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "sketch.font_list" => {
                let open = args
                    .get("open")
                    .and_then(Value::as_bool)
                    .unwrap_or(self.font_list.is_none());
                if !open {
                    self.close_font_list();
                    return Some(Ok(()));
                }
                let has_font = self
                    .pane_sketch_editor()
                    .and_then(|e| e.pane())
                    .is_some_and(|p| p.choices.iter().any(|c| c.id == "font"));
                if !has_font {
                    return Some(Err(words::START_TEXT_OR_SELECT_A_TEXT.into()));
                }
                cad_drawing::fonts::list_in_background();
                self.font_list = Some(FontList::default());
                self.font_search_begin();
                Some(Ok(()))
            }
            // the search is the sketch editor's, a part's or a drawing's
            "sketch.font_search" => {
                match args.get("text").and_then(Value::as_str) {
                    Some(text) => {
                        let e = self.sketch_editor_mut()?;
                        if e.searching(SearchOf::Font) {
                            e.search = None;
                        }
                        e.font_search = text.to_owned();
                    }
                    None => self.font_search_begin(),
                }
                Some(Ok(()))
            }
            "sketch.cancel" | "selection.clear" if self.font_list.is_some() => {
                self.close_font_list();
                Some(Ok(()))
            }
            _ => None,
        }
    }

    /// The search typed in, going on from what it holds.
    pub(crate) fn font_search_begin(&mut self) {
        self.commit_part_typing();
        if let Some(e) = self.sketch_editor_mut() {
            e.begin_search(SearchOf::Font);
        }
    }

    /// Esc while the font list is open: its search
    /// emptied, then the list closed. Whether it was open.
    pub(crate) fn font_list_escape(&mut self) -> bool {
        if self.font_list.is_none() {
            return false;
        }
        match self.sketch_editor_mut() {
            Some(e) if !e.font_search.is_empty() => {
                e.font_search.clear();
                e.begin_search(SearchOf::Font);
            }
            _ => self.close_font_list(),
        }
        true
    }

    /// The list closed: its search no longer typed in, the tool's letters
    /// back in its own font.
    pub(crate) fn close_font_list(&mut self) {
        self.font_list = None;
        if let Some(e) = self.sketch_editor_mut()
            && e.search
                .as_ref()
                .is_some_and(|(of, _)| *of == SearchOf::Font)
        {
            e.search = None;
        }
        self.preview_font(None);
    }

    /// A family pointed at in the list, or none: the Text tool's letters
    /// shown in it once its file is read (a pointer move asks again).
    /// Whether anything changed, to draw again.
    pub fn font_hover(&mut self, family: Option<String>) -> bool {
        let Some(list) = &mut self.font_list else {
            return false;
        };
        let changed = list.hover != family;
        list.hover = family.clone();
        let shown = self.preview_font(family);
        changed || shown
    }

    /// The Text tool's letters shown in `family`, if it is loaded (else it
    /// is read on a thread of its own), or in its own font again.
    fn preview_font(&mut self, family: Option<String>) -> bool {
        let ready = family
            .as_deref()
            .filter(|f| cad_drawing::fonts::loaded(f, "").is_some())
            .unwrap_or("")
            .to_owned();
        let Some(e) = self.sketch_editor_mut() else {
            return false;
        };
        if e.tool.is_none() {
            return false;
        }
        e.tool_option("preview", &ready).is_ok()
    }

    /// What the search holds now: what is typed in it, else what it kept.
    pub fn font_query(&self) -> String {
        self.pane_sketch_editor()
            .map(|e| e.font_search.clone())
            .unwrap_or_default()
    }

    /// The list's rows: the fonts this part's texts use, then every font on
    /// this computer, those the search names; a sentence while they are
    /// being listed.
    pub fn font_rows(&self) -> Vec<FontRow> {
        let Some(faces) = cad_drawing::fonts::listed() else {
            return vec![FontRow::Group(
                words::LISTING_THE_FONTS_ON_THIS_COMPUTER.text(),
            )];
        };
        let query = self.font_query().to_lowercase();
        let wanted = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
        let mut used: Vec<String> = vec![];
        if let Some(d) = self.active() {
            let states = d
                .sketches
                .values()
                .map(|(s, _)| s)
                .chain(d.editor.as_ref().map(|e| &*e.model.state));
            for s in states {
                for e in &s.entities {
                    if let EntitySource::Text { font, .. } = &e.source
                        && !used.contains(font)
                        && wanted(font)
                    {
                        used.push(font.clone());
                    }
                }
            }
        }
        used.sort_by_key(|f| f.to_lowercase());
        let all: Vec<String> = cad_drawing::fonts::families(faces)
            .into_iter()
            .map(|f| f.name)
            .filter(|n| wanted(n))
            .collect();
        let mut rows = vec![];
        if !used.is_empty() {
            rows.push(FontRow::Group(words::IN_THIS_PART.text()));
            rows.extend(used.into_iter().map(FontRow::Font));
        }
        rows.push(FontRow::Group(words::ON_THIS_COMPUTER.text()));
        if all.is_empty() {
            rows.push(FontRow::Group(words::NO_FONT_HAS_THAT_NAME.text()));
        }
        rows.extend(all.into_iter().map(FontRow::Font));
        rows
    }

    /// The styles of the font the pane shows, for its Style menu, each a
    /// command picking it.
    pub fn style_menu(&self, family: &str, style: &str) -> Vec<crate::menus::MenuEntry> {
        let Some(faces) = cad_drawing::fonts::listed() else {
            return vec![];
        };
        let current = match style {
            "" => cad_drawing::fonts::default_style(faces, family).unwrap_or(""),
            s => s,
        };
        cad_drawing::fonts::families(faces)
            .into_iter()
            .find(|f| f.name == family)
            .map(|f| {
                f.styles
                    .into_iter()
                    .map(|s| {
                        let on = s == current;
                        crate::menus::MenuItem::new(
                            s.clone(),
                            if on { "check" } else { "" },
                            "sketch.tool_option",
                            json!({ "name": "style", "value": s }),
                        )
                        .into()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}
