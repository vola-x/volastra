//! A sheet template in a tab of its own: opened as a drawing is, its sheets
//! side by side on one canvas, each drawn for a paper and a place (first or
//! following sheets). Its lines are each sheet's sketch, its fixed words
//! notes; its fields, pictures and projection symbol are the sheet's own,
//! placed with tools of their own on the Annotate tab. Save writes its file
//! (or the organisation's next revision); every drawing using it then says
//! a newer version is available. New Sheet Template… and Save as Sheet
//! Template… make one. GPUI-free; the views are `template_views.rs`.

use crate::app_state::AppState;
use crate::drawing_edit::{DrawingEditor, DrawingId, Sel, Tool};
use cad_brand::pdm;
use cad_drawing::format::{FieldDef, HAlign, MarkId, MarkKind, ZoneStart};
use cad_drawing::geom::P2;
use cad_drawing::library::{Source, TemplateEntry};
use cad_drawing::model::SheetId;
use cad_drawing::standard::{Orientation, Paper};
use cad_drawing::template::{DrawingTemplate, Fit, SheetFrom, SheetRole, Start};
use cad_words::ui::template_docs as words;
use serde_json::{Value, json};
use std::path::PathBuf;

/// A template's own document: where it is saved.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateDoc {
    /// Its file; none for the organisation's, saved to the PDM.
    pub path: Option<PathBuf>,
    /// The organisation's: its id and the revision it was opened at.
    pub pdm: Option<(String, u32)>,
    /// What the library lists it as (`file:Acme`, `pdm:<id>`).
    pub key: String,
}

/// What a template mark tool places (Annotate tab of a template's tab).
#[derive(Clone, Debug, PartialEq)]
pub enum MarkTool {
    Field,
    Picture(cad_drawing::picture::Picture),
    Symbol,
}

impl MarkTool {
    pub fn title(&self) -> &'static str {
        match self {
            MarkTool::Field => words::FIELD.text(),
            MarkTool::Picture(_) => words::PICTURE.text(),
            MarkTool::Symbol => words::PROJECTION_SYMBOL.text(),
        }
    }

    pub fn command(&self) -> &'static str {
        match self {
            MarkTool::Field => "template.field",
            MarkTool::Picture(_) => "template.picture",
            MarkTool::Symbol => "template.symbol",
        }
    }
}

/// New Sheet in a template: a paper, way up and place, started from
/// another of its sheets or nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct NewSheetChoice {
    pub paper: Paper,
    pub orientation: Orientation,
    pub role: SheetRole,
    /// A copy of one of its sheets, the app's own, or a border alone.
    pub from: SheetFrom,
}

/// New Sheet Template… and Save as Sheet Template….
#[derive(Clone, Debug, PartialEq)]
pub struct NewTemplateChoice {
    /// Save as Sheet Template…: the drawing it is made from, each sheet's
    /// place, and whether its typed values stay.
    pub from_drawing: Option<DrawingId>,
    pub roles: Vec<(SheetId, SheetRole)>,
    pub keep_values: bool,
    /// What it starts from: `iso`, `ansi`, `border`, or a template's key.
    pub start: String,
    /// Its first sheets' papers, each landscape or portrait.
    pub papers: Vec<(Paper, Orientation)>,
    pub following: bool,
    /// The organisation's (the PDM), else the user's folder.
    pub org: bool,
    /// Save as: what it leaves out, worked out as the choice changes, not
    /// as the dialog draws.
    pub left: cad_drawing::template::LeftOut,
    /// Save As of a template's own tab: a copy of it as it is there.
    pub copy_of: Option<DrawingId>,
}

/// The key of New Sheet Template…'s name field (`pdm.edit`'s fields).
pub const NAME_KEY: &str = "template.name";
/// Save as Sheet Template…'s description field.
pub const DESCRIPTION_KEY: &str = "template.description";

/// The papers New Sheet Template… offers to start with.
pub const START_PAPERS: [(Paper, Orientation); 6] = [
    (Paper::A4, Orientation::Portrait),
    (Paper::A3, Orientation::Landscape),
    (Paper::A2, Orientation::Landscape),
    (Paper::A1, Orientation::Landscape),
    (Paper::A0, Orientation::Landscape),
    (Paper::Tabloid, Orientation::Landscape),
];

fn str_arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(Value::as_str)
}

fn u32_arg(args: &Value, k: &str) -> Option<u32> {
    args.get(k).and_then(Value::as_u64).map(|n| n as u32)
}

fn sheet_arg(args: &Value) -> Option<SheetId> {
    u32_arg(args, "sheet").map(SheetId)
}

/// A picture's box on a sheet from two corners, sheet mm.
fn corners(a: P2, b: P2) -> (P2, P2) {
    (
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    )
}

impl DrawingEditor {
    /// Whether this tab is a sheet template's own.
    pub fn is_template_doc(&self) -> bool {
        self.template.is_some()
    }

    /// A template mark tool's second click: the mark in its box, selected.
    pub(crate) fn place_template_mark(&mut self, kind: &MarkTool, sheet: SheetId, a: P2, b: P2) {
        let (min, max) = corners(a, b);
        if max[0] - min[0] < 1.0 || max[1] - min[1] < 1.0 {
            self.say(words::TOO_SMALL_CLICK_ITS_BOXS_TWO, true);
            return;
        }
        let mark = match kind {
            MarkTool::Field => MarkKind::Field(FieldDef {
                name: "field".into(),
                // kept in the template, a document: English, as a name in
                // a document is
                label: words::FIELD_2.english().into(),
                default: String::new(),
                min,
                max,
                height: (((max[1] - min[1]) * 0.3).clamp(1.8, 5.0) * 10.0).round() / 10.0,
                label_height: 1.8,
                align: HAlign::Left,
                show_label: true,
            }),
            MarkTool::Picture(p) => MarkKind::Picture {
                min,
                max,
                picture: p.clone(),
                keep_aspect: true,
            },
            MarkTool::Symbol => MarkKind::Symbol { min, max },
        };
        let mut made = None;
        let label = match kind {
            MarkTool::Field => words::ADD_FIELD.text(),
            MarkTool::Picture(_) => words::ADD_PICTURE.text(),
            MarkTool::Symbol => words::ADD_PROJECTION_SYMBOL.text(),
        };
        self.change(label, |d| {
            let Some(sh) = d.sheet_mut(sheet) else { return };
            let size = sh.size();
            let def = sh.own.get_or_insert_with(|| {
                Box::new(cad_drawing::format::FormatDef::blank(words::SHEET.text()))
            });
            made = cad_drawing::template::place_mark(def, size, mark).ok();
        });
        self.tool = None;
        if let Some(m) = made {
            self.selection = vec![Sel::Mark(sheet, m.0)];
        }
    }

    /// Where a template mark tool's click lands: on a corner of the
    /// sheet's sketch, or its border's, when one is near.
    pub(crate) fn template_snap(&self, sheet: SheetId, p: P2) -> P2 {
        let Some(sh) = self.drawing.sheet(sheet) else {
            return p;
        };
        let tol = 8.0 / self.camera.px_per_mm.max(1e-6);
        let mut points: Vec<P2> = Vec::new();
        if let Some(sk) = &sh.sketch {
            for g in &sk.state.geometry {
                if let cad_protocol::sketch::Geometry::Line { start, end } = g.geometry {
                    // sheet mm, y up from the top-left corner
                    points.push([start[0], -start[1]]);
                    points.push([end[0], -end[1]]);
                }
            }
        }
        if let Some(f) = self.drawing.sheet_format(sheet) {
            for piece in &f.pieces {
                if let cad_drawing::format::Shape::Stroke { points: ps, .. } = &piece.shape {
                    points.extend(ps.iter().copied());
                }
            }
        }
        points
            .into_iter()
            .map(|q| (cad_drawing::geom::dist(q, p), q))
            .filter(|(d, _)| *d < tol)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, q)| q)
            .unwrap_or(p)
    }
}

impl AppState {
    /// The template open in the tab showing, if it is one.
    fn template_editor(&mut self) -> Result<&mut DrawingEditor, cad_words::Text> {
        self.drawing_mut()
            .filter(|e| e.is_template_doc())
            .ok_or_else(|| words::OPEN_A_SHEET_TEMPLATE_FIRST.into())
    }

    /// `template.*` commands; `None` when `id` is not one.
    pub(crate) fn template_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "template.new" => self.open_new_template(None),
            "template.save_as_new" => {
                let Some(e) = self.drawing() else {
                    return Some(Err(words::OPEN_A_DRAWING_TO_MAKE_A.into()));
                };
                if e.is_template_doc() {
                    return Some(Err(words::THIS_IS_A_TEMPLATE_ALREADY_NEW.into()));
                }
                let id = e.id;
                self.open_new_template(Some(id))
            }
            "template.new_dialog" => self.set_new_template(args),
            "template.create" => {
                self.create_template(args.get("replace").and_then(Value::as_bool) == Some(true))
            }
            "template.open" => self.open_template(args),
            "template.add_sheet" => self.open_new_sheet(),
            "template.new_sheet_dialog" => self.set_new_sheet(args),
            "template.new_sheet_ok" => self.add_template_sheet(),
            "template.set_sheet" => self.set_template_sheet(args),
            "template.set" => self.set_template_mark(args),
            "template.field" => self.start_mark_tool(MarkTool::Field),
            "template.symbol" => self.start_mark_tool(MarkTool::Symbol),
            "template.picture" => match str_arg(args, "path") {
                Some(path) => {
                    match std::fs::read(path)
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| {
                            cad_drawing::picture::Picture::from_png(bytes)
                                .map_err(|e| e.to_string())
                        }) {
                        Ok(p) => match (u32_arg(args, "mark"), sheet_arg(args)) {
                            // Replace…: the picture selected takes the new one
                            (Some(m), Some(s)) => self.replace_picture(s, m, p),
                            _ => self.start_mark_tool(MarkTool::Picture(p)),
                        },
                        Err(e) => Err(words::that_picture_could_not_be_read(&e)),
                    }
                }
                None => {
                    if let Err(e) = self.template_editor() {
                        return Some(Err(e.into()));
                    }
                    self.files.dialogs.push(crate::files::FileDialog::Pick {
                        prompt: words::CHOOSE_PICTURE.text(),
                        command: "template.picture",
                        args: args.clone(),
                    });
                    Ok(())
                }
            },
            "template.properties" => match self.template_editor() {
                Ok(e) => {
                    e.dialog = Some(crate::drawing_edit::Dialog::TemplateProperties);
                    Ok(())
                }
                Err(e) => Err(e.into()),
            },
            // off the UI thread, a big folder or a slow disk holding no
            // click; a script's at once, so what it captures is the folder's
            "templates.read" => {
                if self.settings_persist {
                    self.read_templates();
                    self.say_status(words::READING_THE_SHEET_TEMPLATES_FOLDER, false);
                } else {
                    self.read_templates_now();
                }
                Ok(())
            }
            "templates.show_folder" => {
                let dir = PathBuf::from(&self.settings.templates_dir);
                let _ = std::fs::create_dir_all(&dir);
                self.files
                    .dialogs
                    .push(crate::files::FileDialog::Reveal { path: dir });
                Ok(())
            }
            "template.reveal" => self.reveal_template(args),
            "template.copy_to_mine" => self.copy_template_to_mine(args),
            "template.share_ok" => self.share_template_ok(),
            "template.delete_shared" => {
                let Some(key) = str_arg(args, "key").map(str::to_owned) else {
                    return Some(Err(words::WHICH_TEMPLATE.into()));
                };
                let Some(e) = self.template_entry(&key) else {
                    return Some(Err(words::no_sheet_template_key(&key)));
                };
                let Source::Pdm { id, .. } = &e.source else {
                    return Some(Err(words::ONLY_THE_ORGANISATIONS_ARE_DELETED_HERE.into()));
                };
                if !self.pdm.org_admin() {
                    return Some(Err(words::ONLY_AN_ADMIN_DELETES_THE_ORGANISATIONS.into()));
                }
                self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(
                    crate::pdm_admin::AdminDialog::DeleteTemplate {
                        id: id.clone(),
                        title: e.title.clone(),
                    },
                ));
                Ok(())
            }
            _ => return None,
        })
    }

    // ------------------------------------------------------ New Sheet

    fn open_new_sheet(&mut self) -> Result<(), cad_words::Text> {
        let e = self.template_editor()?;
        let cur = e.current_sheet().and_then(|s| e.drawing.sheet(s));
        let fit = e.drawing.free_fit(cur.map(|s| s.id));
        let from = cur
            .map(|s| SheetFrom::Sheet(s.id))
            .unwrap_or(SheetFrom::Border);
        e.new_sheet = Some(NewSheetChoice {
            paper: fit.paper,
            orientation: fit.orientation,
            role: fit.role,
            from,
        });
        Ok(())
    }

    /// `template.new_sheet_dialog`: `paper`, `orientation`, `role`
    /// (`first`, `following`), `from` (a sheet id, `iso`, `ansi`, or 0 or
    /// `border` for a border alone), `cancel`.
    fn set_new_sheet(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let e = self.template_editor()?;
        if args.get("cancel").and_then(Value::as_bool) == Some(true) {
            e.new_sheet = None;
            return Ok(());
        }
        let Some(c) = e.new_sheet.as_mut() else {
            return Ok(());
        };
        if let Some(p) = str_arg(args, "paper").and_then(crate::sheet_templates::paper_named) {
            c.paper = p;
        }
        match str_arg(args, "orientation") {
            Some("portrait") => c.orientation = Orientation::Portrait,
            Some("landscape") => c.orientation = Orientation::Landscape,
            _ => {}
        }
        match str_arg(args, "role") {
            Some("following") => c.role = SheetRole::Following,
            Some("first") => c.role = SheetRole::First,
            _ => {}
        }
        if let Some(f) = u32_arg(args, "from") {
            c.from = if f > 0 {
                SheetFrom::Sheet(SheetId(f))
            } else {
                SheetFrom::Border
            };
        } else if let Some(f) = str_arg(args, "from") {
            c.from = match f {
                "iso" | "ansi" => SheetFrom::Builtin(f.to_owned()),
                _ => SheetFrom::Border,
            };
        }
        Ok(())
    }

    /// New Sheet's OK: the sheet made (or the one there is for that paper
    /// and place, shown), one undo step.
    fn add_template_sheet(&mut self) -> Result<(), cad_words::Text> {
        let e = self.template_editor()?;
        let Some(c) = e.new_sheet.take() else {
            return Ok(());
        };
        let fit = Fit::new(c.paper, c.orientation, c.role);
        let mut made = None;
        e.change(words::NEW_SHEET.text(), |d| {
            let mut t = DrawingTemplate {
                title: d.name.clone(),
                description: d.description.clone(),
                drawing: d.clone(),
            };
            made = Some(t.add_sheet(fit, &c.from));
            *d = t.drawing;
        });
        // the one there is for that paper and place is selected and shown,
        // nothing said: the dialog said it exists
        if let Some(id) = made {
            e.selection = vec![Sel::Sheet(id)];
            // every sheet in view, the new one too
            e.fit_pending = true;
        }
        Ok(())
    }

    // ------------------------------------------- a template sheet's own

    /// `template.set_sheet {"sheet", "prop", "value"}`: a template sheet's
    /// `role`, `paper`, `orientation`, `centring` (marks), `zones` (on or
    /// off), `zone_start` (`top_left`, `bottom_right`). One undo step.
    fn set_template_sheet(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let sheet = sheet_arg(args).ok_or(cad_words::Text::from(words::WHICH_SHEET))?;
        let prop = str_arg(args, "prop")
            .ok_or(cad_words::Text::from(words::WHICH_SETTING))?
            .to_owned();
        let value = args.get("value").cloned().unwrap_or(Value::Null);
        let e = self.template_editor()?;
        let d = &e.drawing;
        let sh = d
            .sheet(sheet)
            .ok_or(cad_words::Text::from(words::THAT_SHEET_IS_GONE))?;
        let mut fit = Fit::of(sh, sh.role.unwrap_or_default());
        match prop.as_str() {
            "role" => {
                fit.role = if value.as_str() == Some("following") {
                    SheetRole::Following
                } else {
                    SheetRole::First
                }
            }
            "paper" => {
                fit.paper = value
                    .as_str()
                    .and_then(crate::sheet_templates::paper_named)
                    .ok_or(cad_words::Text::from(words::WHICH_PAPER))?
            }
            "orientation" => {
                fit.orientation = if value.as_str() == Some("portrait") {
                    Orientation::Portrait
                } else {
                    Orientation::Landscape
                }
            }
            _ => {}
        }
        // a paper and place another sheet has already
        if matches!(prop.as_str(), "role" | "paper" | "orientation")
            && d.sheets
                .iter()
                .any(|o| o.id != sheet && Fit::of(o, o.role.unwrap_or_default()).same(&fit))
        {
            let name = cad_drawing::template::fit_name(&fit);
            return Err(words::there_is_fit_sheet_already(&name));
        }
        e.change(words::SHEET_PROPERTIES.text(), |d| {
            let Some(sh) = d.sheet_mut(sheet) else { return };
            match prop.as_str() {
                "role" | "paper" | "orientation" => {
                    let old = sh.size();
                    sh.role = Some(fit.role);
                    sh.paper = fit.paper;
                    sh.orientation = fit.orientation;
                    sh.name = cad_drawing::template::fit_name(&fit);
                    // its lines, words and marks keep to their corners, as
                    // New Sheet's copy does
                    cad_drawing::template::keep_sheet_to_corners(d, sheet, old);
                }
                _ => {
                    let Some(def) = sh.own.as_mut() else { return };
                    match prop.as_str() {
                        "centring" => {
                            if let Some(b) = def.border.as_mut() {
                                b.centring_marks = value.as_bool().unwrap_or(false);
                            }
                        }
                        "zones" => {
                            def.zones = value
                                .as_bool()
                                .unwrap_or(false)
                                .then(|| def.zones.clone().unwrap_or_default());
                        }
                        "zone_start" => {
                            if let Some(z) = def.zones.as_mut() {
                                z.start = if value.as_str() == Some("bottom_right") {
                                    ZoneStart::BottomRight
                                } else {
                                    ZoneStart::TopLeft
                                };
                            }
                        }
                        _ => {}
                    }
                }
            }
        });
        Ok(())
    }

    /// `template.set {"sheet", "mark", "prop", "value"}`: a template mark's
    /// `align` (`left`, `centre`, `right`), `show_label`, `keep_aspect`.
    fn set_template_mark(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let sheet = sheet_arg(args).ok_or(cad_words::Text::from(words::WHICH_SHEET))?;
        let mark = MarkId(u32_arg(args, "mark").ok_or(cad_words::Text::from(words::WHICH_MARK))?);
        let prop = str_arg(args, "prop")
            .ok_or(cad_words::Text::from(words::WHICH_SETTING))?
            .to_owned();
        let value = args.get("value").cloned().unwrap_or(Value::Null);
        let e = self.template_editor()?;
        e.change(words::EDIT_SHEET_TEMPLATE.text(), |d| {
            let Some(m) = d
                .sheet_mut(sheet)
                .and_then(|s| s.own.as_mut())
                .and_then(|def| def.mark_mut(mark))
            else {
                return;
            };
            match (&mut m.kind, prop.as_str()) {
                (MarkKind::Field(f), "align") => {
                    f.align = match value.as_str() {
                        Some("centre") => HAlign::Centre,
                        Some("right") => HAlign::Right,
                        _ => HAlign::Left,
                    }
                }
                (MarkKind::Field(f), "show_label") => {
                    f.show_label = value.as_bool().unwrap_or(true)
                }
                (MarkKind::Picture { keep_aspect, .. }, "keep_aspect") => {
                    *keep_aspect = value.as_bool().unwrap_or(true)
                }
                _ => {}
            }
        });
        Ok(())
    }

    fn start_mark_tool(&mut self, kind: MarkTool) -> Result<(), cad_words::Text> {
        let e = self.template_editor()?;
        e.start(Tool::TemplateMark { kind, first: None });
        Ok(())
    }

    fn replace_picture(
        &mut self,
        sheet: SheetId,
        mark: u32,
        picture: cad_drawing::picture::Picture,
    ) -> Result<(), cad_words::Text> {
        let e = self.template_editor()?;
        e.change(words::REPLACE_PICTURE.text(), |d| {
            if let Some(MarkKind::Picture { picture: p, .. }) = d
                .sheet_mut(sheet)
                .and_then(|s| s.own.as_mut())
                .and_then(|def| def.mark_mut(MarkId(mark)))
                .map(|m| &mut m.kind)
            {
                *p = picture;
            }
        });
        Ok(())
    }

    // ------------------------------------------------- open and save

    /// `template.open {"key"}` (a library's), `{"path"}` (a file), or
    /// `{"sheet"}` (the showing drawing's sheet's template): the template
    /// in a tab of its own; one open already shows.
    fn open_template(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let entry: TemplateEntry = if let Some(path) = str_arg(args, "path") {
            let text = std::fs::read_to_string(path)
                .map_err(|e| cad_words::Text::verbatim(format!("{path}: {e}")))?;
            let t = cad_drawing::template::read_template(&text).map_err(|e| e.text())?;
            let dir = PathBuf::from(&self.settings.templates_dir);
            let name = cad_drawing::library::name_in(&dir, std::path::Path::new(path))
                .unwrap_or_else(|| t.title.clone());
            TemplateEntry::new(
                t,
                Source::File {
                    path: path.into(),
                    name,
                },
            )
        } else {
            let key = match (str_arg(args, "key"), sheet_arg(args)) {
                (Some(k), _) => k.to_owned(),
                (None, Some(s)) => {
                    let e = self
                        .drawing()
                        .ok_or(cad_words::Text::from(words::OPEN_A_DRAWING_FIRST))?;
                    let sh = e
                        .drawing
                        .sheet(s)
                        .ok_or(cad_words::Text::from(words::THAT_SHEET_IS_GONE))?;
                    let key = sh
                        .template
                        .clone()
                        .ok_or(cad_words::Text::from(words::THIS_SHEET_HAS_NO_TEMPLATE))?;
                    match e.drawing.templates.get(&key) {
                        Some(c) => self
                            .templates
                            .library
                            .find(&c.source)
                            .map(|x| x.key.clone())
                            .ok_or_else(|| words::title_is_not_found_locate_it(&c.title))?,
                        None => key,
                    }
                }
                _ => return Err(words::WHICH_TEMPLATE.into()),
            };
            self.template_entry(&key)
                .ok_or_else(|| words::no_sheet_template_key(&key))?
        };
        let Some(t) = entry.template.clone() else {
            // the app's own: a template of the user's started from it
            return self.open_new_template_from(&entry.key);
        };
        // one open already shows
        let doc = TemplateDoc {
            path: match &entry.source {
                Source::File { path, .. } => Some(PathBuf::from(path)),
                _ => None,
            },
            pdm: match &entry.source {
                Source::Pdm { id, revision, .. } => Some((id.clone(), *revision)),
                _ => None,
            },
            key: entry.key.clone(),
        };
        if let Some(i) = self
            .drawings
            .iter()
            .position(|d| d.template.as_ref().is_some_and(|x| x.key == doc.key))
        {
            self.active_drawing = Some(i);
            self.active_ext = None;
            self.start_page = false;
            return Ok(());
        }
        self.open_template_tab(t, doc);
        Ok(())
    }

    /// A template in a new tab, showing.
    pub(crate) fn open_template_tab(&mut self, t: DrawingTemplate, doc: TemplateDoc) {
        self.next_drawing += 1;
        let n = self.next_drawing;
        let mut drawing = t.drawing;
        drawing.name = t.title;
        drawing.description = t.description;
        drawing.key = format!("template-{n}-{}", std::process::id());
        let system = self.clock(
            &doc.path
                .as_deref()
                .map(crate::files::file_name)
                .unwrap_or_default(),
        );
        let mut editor = DrawingEditor::new(DrawingId(n), drawing, Default::default(), system);
        editor.path = None;
        editor.template = Some(doc);
        editor.undo.clear();
        editor.mark_saved();
        editor.sketch_look = self.settings.sketch_look;
        self.drawings.push(editor);
        self.active_drawing = Some(self.drawings.len() - 1);
        self.active_ext = None;
        self.start_page = false;
        self.drawing_tab = crate::drawing_panels::DrawingTab::Annotate;
    }

    /// Save of a template's tab: its file written whole, or the
    /// organisation's next revision sent; the library takes it, and every
    /// drawing using it then says a newer version is available.
    pub(crate) fn save_template_doc(
        &mut self,
        id: DrawingId,
        then: crate::files::Then,
    ) -> Result<(), cad_words::Text> {
        let Some(e) = self.drawings.iter().find(|d| d.id == id) else {
            return Err(words::THAT_TEMPLATE_IS_NOT_OPEN.into());
        };
        let Some(doc) = e.template.clone() else {
            return Err(words::THAT_IS_NOT_A_TEMPLATE.into());
        };
        let t = DrawingTemplate {
            title: e.drawing.name.clone(),
            description: e.drawing.description.clone(),
            drawing: e.drawing.clone(),
        };
        if doc.pdm.is_some() {
            // a revision for everyone: asked first (`template.share_ok`)
            if let Some(e) = self.drawings.iter_mut().find(|d| d.id == id) {
                e.dialog = Some(crate::drawing_edit::Dialog::ShareTemplate { then });
            }
            return Ok(());
        }
        let path = doc
            .path
            .clone()
            .ok_or(cad_words::Text::from(words::IT_HAS_NO_FILE))?;
        cad_drawing::library::save_template_to(&path, &t).map_err(|e| e.text())?;
        let title = t.title.clone();
        let entry = TemplateEntry::new(
            t,
            Source::File {
                path: path.to_string_lossy().into_owned(),
                name: match self.templates.library.template(&doc.key).map(|x| &x.source) {
                    Some(Source::File { name, .. }) => name.clone(),
                    _ => title.clone(),
                },
            },
        );
        self.template_saved(id, entry, then);
        Ok(())
    }

    /// `template.share_ok`: Save Revision: the organisation's template in
    /// the tab showing sent as its next revision.
    fn share_template_ok(&mut self) -> Result<(), cad_words::Text> {
        let Some(e) = self.drawing_mut() else {
            return Err(words::OPEN_THE_TEMPLATE_FIRST.into());
        };
        let Some(crate::drawing_edit::Dialog::ShareTemplate { then }) = e.dialog.take() else {
            return Ok(());
        };
        let id = e.id;
        let Some(doc) = e.template.clone() else {
            return Err(words::THAT_IS_NOT_A_TEMPLATE.into());
        };
        let Some((pid, revision)) = doc.pdm else {
            return Err(words::THAT_TEMPLATE_IS_NOT_THE_ORGANISATIONS.into());
        };
        let t = DrawingTemplate {
            title: e.drawing.name.clone(),
            description: e.drawing.description.clone(),
            drawing: e.drawing.clone(),
        };
        self.share_template(t, Some((pid, revision)), Some(id), then)
    }

    /// A template written: the library has it as it is now, the tab is
    /// saved, and what waited on the save goes on.
    fn template_saved(&mut self, id: DrawingId, entry: TemplateEntry, then: crate::files::Then) {
        let title = entry.title.clone();
        let key = entry.key.clone();
        match self
            .templates
            .library_mut()
            .templates
            .iter_mut()
            .find(|x| x.key == key)
        {
            Some(x) => *x = entry,
            None => self.templates.library_mut().templates.push(entry),
        }
        if let Some(e) = self.drawings.iter_mut().find(|d| d.id == id) {
            if let Some(doc) = e.template.as_mut() {
                doc.key = key;
            }
            e.mark_saved();
        }
        self.refresh_pickers();
        self.say_status(words::saved_title(&title), false);
        match then {
            crate::files::Then::Nothing => {}
            crate::files::Then::Close => {
                if let Some(i) = self.drawings.iter().position(|d| d.id == id) {
                    self.confirm_close_drawing = None;
                    if let Err(e) = self.run_close(json!({ "drawing": i, "force": true })) {
                        self.say_status(e, true);
                    }
                }
            }
            crate::files::Then::Quit => self.continue_quit(),
        }
    }

    /// The organisation's template saved as its next revision (or a new
    /// one): refused by the server, saying whose save it was, when someone
    /// saved since; only an admin's goes.
    fn share_template(
        &mut self,
        t: DrawingTemplate,
        based_on: Option<(String, u32)>,
        tab: Option<DrawingId>,
        then: crate::files::Then,
    ) -> Result<(), cad_words::Text> {
        use pdm_protocol::{
            SaveSheetLibraryEntry, SheetLibraryBody, SheetLibraryId, SheetLibraryKind,
        };
        let (id, revision) = match &based_on {
            Some((id, r)) => (
                SheetLibraryId(
                    uuid::Uuid::parse_str(id)
                        .map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
                ),
                Some(*r),
            ),
            None => (SheetLibraryId::new(), None),
        };
        let params = SaveSheetLibraryEntry {
            id,
            based_on: revision,
            body: SheetLibraryBody {
                kind: SheetLibraryKind::Template,
                name: t.title.clone(),
                description: t.description.clone(),
                content: t.text(),
            },
        };
        params.body.check().map_err(crate::pdm_state::imbrex_said)?;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(words::SIGN_IN_TO_IMBREX_TO_SAVE.into());
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::SaveSheetLibraryMethod>(&params)
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(saved) => {
                            match s.templates.pdm.iter_mut().find(|x| x.id == saved.id) {
                                Some(x) => *x = saved.clone(),
                                None => s.templates.pdm.push(saved.clone()),
                            }
                            match TemplateEntry::from_pdm(
                                &saved.id.0.to_string(),
                                saved.revision,
                                &saved.body.name,
                                &saved.body.content,
                            ) {
                                Ok(entry) => {
                                    let org = s.pdm.org_name().unwrap_or(pdm!()).to_owned();
                                    let msg = words::title_is_revision_revision_in_org(
                                        &org,
                                        &saved.revision,
                                        &entry.title,
                                    );
                                    match tab {
                                        Some(id) => {
                                            if let Some(e) =
                                                s.drawings.iter_mut().find(|d| d.id == id)
                                                && let Some(doc) = e.template.as_mut()
                                            {
                                                doc.pdm =
                                                    Some((saved.id.0.to_string(), saved.revision));
                                            }
                                            s.template_saved(id, entry, then);
                                        }
                                        None => {
                                            let key = entry.key.clone();
                                            s.templates
                                                .library_mut()
                                                .templates
                                                .retain(|x| x.key != key);
                                            s.templates.library_mut().templates.push(entry);
                                            s.refresh_pickers();
                                        }
                                    }
                                    s.say_status(msg, false);
                                }
                                Err(e) => s.say_status(e.text(), true),
                            }
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }

    /// `template.reveal {"sheet"}` or `{"key"}`: a template's file shown in
    /// the Finder.
    fn reveal_template(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let key = match (str_arg(args, "key"), sheet_arg(args)) {
            (Some(k), _) => k.to_owned(),
            (None, Some(s)) => self
                .drawing()
                .and_then(|e| e.drawing.sheet(s))
                .and_then(|sh| sh.template.clone())
                .ok_or(cad_words::Text::from(words::THIS_SHEET_HAS_NO_TEMPLATE))?,
            _ => match self.drawing().and_then(|e| e.template.as_ref()) {
                Some(doc) => doc.key.clone(),
                None => return Err(words::WHICH_TEMPLATE.into()),
            },
        };
        let source = self
            .drawing()
            .and_then(|e| e.drawing.templates.get(&key).map(|c| c.source.clone()))
            .or_else(|| self.template_entry(&key).map(|x| x.source));
        let path = match source
            .as_ref()
            .and_then(|s| self.templates.library.find(s))
            .map(|x| &x.source)
        {
            Some(Source::File { path, .. }) => PathBuf::from(path),
            _ => return Err(words::THIS_TEMPLATE_IS_NOT_A_FILE.into()),
        };
        self.files
            .dialogs
            .push(crate::files::FileDialog::Reveal { path });
        Ok(())
    }

    /// Save a Copy to Your Library: one of the organisation's written into the
    /// user's folder under its title (a number after it when taken).
    fn copy_template_to_mine(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let key = str_arg(args, "key").ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
        let e = self
            .template_entry(key)
            .ok_or_else(|| words::no_sheet_template_key(&key))?;
        let t = e.template.clone().ok_or(cad_words::Text::from(
            words::BUILT_IN_TEMPLATES_ARE_ON_EVERY,
        ))?;
        let dir = PathBuf::from(&self.settings.templates_dir);
        let mut name = t.title.clone();
        let mut n = 2;
        let entry = loop {
            match cad_drawing::library::save_template(&dir, &name, &t, false) {
                Ok(entry) => break entry,
                Err(cad_drawing::library::LibraryError::Taken(_)) if n < 100 => {
                    name = format!("{} {n}", t.title);
                    n += 1;
                }
                Err(e) => return Err(e.text()),
            }
        };
        self.templates.library_mut().templates.push(entry);
        self.refresh_pickers();
        self.say_status(words::name_is_in_your_sheet_templates(&name), false);
        Ok(())
    }

    /// The organisation's template off its list (`sheet_library.delete`);
    /// its revisions are kept, and drawings keep their copies.
    pub(crate) fn delete_shared_template_now(&mut self, id: &str) -> Result<(), cad_words::Text> {
        let entry = pdm_protocol::SheetLibraryId(
            uuid::Uuid::parse_str(id).map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
        );
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(words::SIGN_IN_TO_IMBREX_FIRST.into());
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::DeleteSheetLibraryEntry>(
                            &pdm_protocol::OnSheetLibraryEntry { entry },
                        )
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(_) => s.pdm_load_templates(),
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
        Ok(())
    }

    // -------------------- New Sheet Template…, Save as Sheet Template…

    fn open_new_template(&mut self, from: Option<DrawingId>) -> Result<(), cad_words::Text> {
        let (roles, name) = match from.and_then(|id| self.drawings.iter().find(|d| d.id == id)) {
            Some(e) => (
                e.drawing
                    .sheets
                    .iter()
                    .map(|s| (s.id, e.drawing.role_of(s.id)))
                    .collect(),
                e.drawing
                    .models
                    .first()
                    .map(|m| m.label.clone())
                    .unwrap_or_default(),
            ),
            None => (Vec::new(), String::new()),
        };
        self.pdm.view.texts.insert(NAME_KEY.into(), name);
        self.pdm
            .view
            .texts
            .insert(DESCRIPTION_KEY.into(), String::new());
        self.new_template = Some(NewTemplateChoice {
            from_drawing: from,
            roles,
            keep_values: false,
            start: cad_drawing::format::default_for(self.drawing_defaults.standard).into(),
            papers: vec![(Paper::A3, Orientation::Landscape)],
            following: true,
            org: false,
            left: Default::default(),
            copy_of: None,
        });
        self.new_template_left();
        Ok(())
    }

    /// Save As of a template's tab: New Sheet Template's dialog, to name a
    /// copy of it as it is in the tab (the tab staying as it is).
    pub(crate) fn open_template_save_as(&mut self, id: DrawingId) -> Result<(), cad_words::Text> {
        let name = self
            .drawings
            .iter()
            .find(|d| d.id == id && d.template.is_some())
            .map(|d| d.drawing.name.clone())
            .ok_or(cad_words::Text::from(words::THAT_IS_NOT_A_TEMPLATES_TAB))?;
        self.open_new_template(None)?;
        self.pdm
            .view
            .texts
            .insert(NAME_KEY.into(), format!("{name} copy"));
        if let Some(c) = self.new_template.as_mut() {
            c.copy_of = Some(id);
        }
        Ok(())
    }

    /// Save as Sheet Template…'s left-out count for the choice as it is.
    fn new_template_left(&mut self) {
        let Some(c) = &self.new_template else { return };
        let left = c
            .from_drawing
            .and_then(|id| self.drawings.iter().find(|d| d.id == id))
            .map(|e| DrawingTemplate::from_drawing(&e.drawing, "", &c.roles, c.keep_values).1)
            .unwrap_or_default();
        if let Some(c) = self.new_template.as_mut() {
            c.left = left;
        }
    }

    /// Why Create Template (or Save and Open) waits, said in the dialog
    /// beside it: no name, a name the folder has, no paper, not an admin.
    pub(crate) fn new_template_waits(&self) -> Option<String> {
        let c = self.new_template.as_ref()?;
        let name = self.pdm.view.text(NAME_KEY).trim().to_owned();
        if let Err(e) = cad_drawing::library::check_name(&name) {
            return Some(e.to_string());
        }
        if c.org {
            if !self.pdm.org_admin() {
                return Some(words::ONLY_AN_ADMIN_SAVES_THE_ORGANISATIONS.text().into());
            }
        } else if self
            .templates
            .library
            .template(&format!("file:{name}"))
            .is_some()
        {
            return Some(words::there_is_one_called_name_already(&name).to_string());
        }
        let copying = !matches!(c.start.as_str(), "iso" | "ansi" | "border");
        if c.from_drawing.is_none() && c.copy_of.is_none() && !copying && c.papers.is_empty() {
            return Some(words::PICK_A_PAPER_TO_BEGIN_WITH.text().into());
        }
        None
    }

    fn open_new_template_from(&mut self, key: &str) -> Result<(), cad_words::Text> {
        self.open_new_template(None)?;
        if let Some(c) = self.new_template.as_mut() {
            c.start = key.to_owned();
        }
        Ok(())
    }

    /// `template.new_dialog`: `start` (a key, or `border`), `paper` with
    /// `orientation` (turned on or off), `following`, `org`, a sheet's
    /// `role` (`{"sheet", "role"}`), `keep_values`, `cancel`.
    fn set_new_template(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(c) = self.new_template.as_mut() else {
            return Ok(());
        };
        if args.get("cancel").and_then(Value::as_bool) == Some(true) {
            self.new_template = None;
            return Ok(());
        }
        if let Some(s) = str_arg(args, "start") {
            c.start = s.to_owned();
        }
        // a script's name and description, as typed into their fields
        if let Some(n) = str_arg(args, "name") {
            self.pdm.view.texts.insert(NAME_KEY.into(), n.to_owned());
        }
        if let Some(n) = str_arg(args, "description") {
            self.pdm
                .view
                .texts
                .insert(DESCRIPTION_KEY.into(), n.to_owned());
        }
        let Some(c) = self.new_template.as_mut() else {
            return Ok(());
        };
        if let Some(p) = str_arg(args, "paper").and_then(crate::sheet_templates::paper_named) {
            let o = if str_arg(args, "orientation") == Some("portrait") {
                Orientation::Portrait
            } else {
                Orientation::Landscape
            };
            match c.papers.iter().position(|x| *x == (p, o)) {
                Some(i) => {
                    c.papers.remove(i);
                }
                None => c.papers.push((p, o)),
            }
        }
        if let Some(b) = args.get("following").and_then(Value::as_bool) {
            c.following = b;
        }
        if let Some(b) = args.get("org").and_then(Value::as_bool) {
            c.org = b;
        }
        if let Some(b) = args.get("keep_values").and_then(Value::as_bool) {
            c.keep_values = b;
        }
        if let (Some(s), Some(r)) = (sheet_arg(args), str_arg(args, "role"))
            && let Some(x) = c.roles.iter_mut().find(|(id, _)| *id == s)
        {
            x.1 = if r == "following" {
                SheetRole::Following
            } else {
                SheetRole::First
            };
        }
        self.new_template_left();
        Ok(())
    }

    /// What New Sheet Template… or Save as Sheet Template… would make, and
    /// what Save as left out.
    pub(crate) fn new_template_made(
        &self,
    ) -> Result<(DrawingTemplate, cad_drawing::template::LeftOut), cad_words::Text> {
        let c = self.new_template.as_ref().ok_or(words::NOTHING_TO_MAKE)?;
        let name = self.pdm.view.text(NAME_KEY).trim().to_owned();
        if name.is_empty() {
            return Err(words::IT_NEEDS_A_NAME.into());
        }
        let description = self.pdm.view.text(DESCRIPTION_KEY).trim().to_owned();
        if let Some(id) = c.copy_of {
            let e = self
                .drawings
                .iter()
                .find(|d| d.id == id)
                .ok_or(words::THAT_TEMPLATE_IS_CLOSED)?;
            let mut drawing = e.drawing.clone();
            drawing.name = name.clone();
            return Ok((
                DrawingTemplate {
                    title: name,
                    description,
                    drawing,
                },
                Default::default(),
            ));
        }
        let (mut t, left) = match c.from_drawing {
            Some(id) => {
                let e = self
                    .drawings
                    .iter()
                    .find(|d| d.id == id)
                    .ok_or(words::THAT_DRAWING_IS_CLOSED)?;
                DrawingTemplate::from_drawing(&e.drawing, &name, &c.roles, c.keep_values)
            }
            None => {
                let start = match c.start.as_str() {
                    "border" => Start::Border,
                    k if cad_drawing::format::is_builtin(k) => Start::Builtin(
                        cad_drawing::format::BUILTIN
                            .iter()
                            .find(|(i, _)| *i == k)
                            .map(|(i, _)| *i)
                            .unwrap_or("iso"),
                    ),
                    _ => {
                        let other = self
                            .templates
                            .library
                            .template(&c.start)
                            .and_then(|e| e.template.as_ref())
                            .ok_or(words::THAT_TEMPLATE_IS_GONE)?;
                        return Ok((
                            {
                                let mut t = DrawingTemplate::start(
                                    &name,
                                    Start::Template(other),
                                    &[],
                                    false,
                                );
                                t.description = description;
                                t
                            },
                            Default::default(),
                        ));
                    }
                };
                if c.papers.is_empty() {
                    return Err(words::PICK_A_PAPER_TO_BEGIN_WITH.into());
                }
                (
                    DrawingTemplate::start(&name, start, &c.papers, c.following),
                    Default::default(),
                )
            }
        };
        t.description = description;
        Ok((t, left))
    }

    /// Create Template, Save and Open: the template written to the folder
    /// (or sent to the organisation) and opened in its tab.
    /// `replace` (a script's): written over one of that name.
    fn create_template(&mut self, replace: bool) -> Result<(), cad_words::Text> {
        let (t, left) = self.new_template_made()?;
        let org = self.new_template.as_ref().is_some_and(|c| c.org);
        if org {
            self.share_template(t, None, None, crate::files::Then::Nothing)?;
            self.new_template = None;
            return Ok(());
        }
        let dir = PathBuf::from(&self.settings.templates_dir);
        let entry = cad_drawing::library::save_template(&dir, &t.title, &t, replace)
            .map_err(|e| e.text())?;
        let key = entry.key.clone();
        let path = match &entry.source {
            Source::File { path, .. } => Some(PathBuf::from(path)),
            _ => None,
        };
        self.templates
            .library_mut()
            .templates
            .retain(|x| x.key != key);
        self.templates.library_mut().templates.push(entry);
        self.new_template = None;
        self.open_template_tab(
            t,
            TemplateDoc {
                path,
                pdm: None,
                key,
            },
        );
        if !left.is_empty() {
            self.say_status(words::left_out_as_they_name_a(&left.said()), false);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::AppState;

    fn state_with_folder(name: &str) -> (AppState, PathBuf) {
        let dir = std::env::temp_dir()
            .join("cad-ui-template-docs")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings.templates_dir = dir.display().to_string();
        (s, dir)
    }

    #[test]
    fn a_new_template_is_written_opened_and_drawn_by_a_new_drawing() {
        let (mut s, dir) = state_with_folder("new");
        s.run("template.new", Value::Null);
        s.pdm.view.texts.insert(NAME_KEY.into(), "Acme".into());
        s.run(
            "template.new_dialog",
            json!({ "paper": "A2", "orientation": "landscape" }),
        );
        s.run("template.create", Value::Null);
        assert!(dir.join("Acme.vola-template").exists(), "written");
        let e = s.drawing().unwrap();
        assert!(e.is_template_doc());
        // A3 and A2, each first and following
        assert_eq!(e.drawing.sheets.len(), 4);
        // a field drawn on the A3 first sheet, by two clicks
        let s1 = e.drawing.sheets[0].id;
        s.run("template.field", Value::Null);
        let o = s.drawing().unwrap().drawing.sheet_origin(s1);
        let e = s.drawing_mut().unwrap();
        e.click([o[0] + 30.0, o[1] + 30.0], false, 1);
        e.click([o[0] + 90.0, o[1] + 44.0], false, 1);
        let Some(Sel::Mark(_, m)) = e.selection.first().copied() else {
            panic!("the field is selected: {:?}", e.selection);
        };
        // named through its panel's field
        e.begin_edit(
            crate::drawing_edit::Field::TemplateField(
                s1,
                "field".into(),
                crate::drawing_edit::TemplateProp::Name,
            ),
            "field".into(),
        );
        e.editing.as_mut().unwrap().text = "project".into();
        assert!(e.commit_editing());
        assert!(
            e.drawing.sheets[0]
                .own
                .as_ref()
                .unwrap()
                .field("project")
                .is_some()
        );
        let _ = m;
        // saved: the library has it as it is now
        s.run("file.save", Value::Null);
        assert!(!s.drawing().unwrap().modified);
        let entry = s.templates.library.template("file:Acme").unwrap();
        let fit = Fit::new(Paper::A3, Orientation::Landscape, SheetRole::First);
        assert!(entry.sheet_def(&fit).unwrap().field("project").is_some());
        // and the file reads back so
        let text = std::fs::read_to_string(dir.join("Acme.vola-template")).unwrap();
        let back = cad_drawing::template::read_template(&text).unwrap();
        assert_eq!(back.title, "Acme");
        assert_eq!(back.drawing.sheets.len(), 4);
    }

    #[test]
    fn new_sheet_in_a_template_adds_a_paper_and_refuses_one_it_has() {
        let (mut s, _dir) = state_with_folder("sheet");
        s.run("template.new", Value::Null);
        s.pdm.view.texts.insert(NAME_KEY.into(), "T".into());
        s.run("template.create", Value::Null);
        assert_eq!(s.drawing().unwrap().drawing.sheets.len(), 2);
        s.run("template.add_sheet", Value::Null);
        // offered the first paper and place it lacks: it has A3
        // landscape's first and following sheets
        let c = s.drawing().unwrap().new_sheet.clone().unwrap();
        assert_eq!(
            (c.paper, c.orientation, c.role),
            (Paper::A3, Orientation::Portrait, SheetRole::First)
        );
        s.run(
            "template.new_sheet_dialog",
            json!({ "paper": "A1", "orientation": "landscape" }),
        );
        s.run("template.new_sheet_ok", Value::Null);
        let e = s.drawing().unwrap();
        assert_eq!(e.drawing.sheets.len(), 3);
        assert_eq!(e.drawing.sheets[2].name, "A1 landscape · First");
        // turning the A1 into the A3 first sheet's paper is refused
        let a1 = e.drawing.sheets[2].id;
        let r = s.template_command(
            "template.set_sheet",
            &json!({ "sheet": a1.0, "prop": "paper", "value": "A3" }),
        );
        assert!(matches!(r, Some(Err(_))), "{r:?}");
    }

    #[test]
    fn save_as_of_a_template_writes_a_copy_and_leaves_it_as_it_was() {
        let (mut s, dir) = state_with_folder("save-as");
        s.run("template.new", Value::Null);
        s.pdm.view.texts.insert(NAME_KEY.into(), "Acme".into());
        s.run("template.create", Value::Null);
        let id = s.drawing().unwrap().id;
        // Save As asks for the copy's name, as New Sheet Template does
        s.run("file.save_as", Value::Null);
        let c = s.new_template.clone().expect("the dialog opens");
        assert_eq!(c.copy_of, Some(id));
        assert_eq!(s.pdm.view.text(NAME_KEY), "Acme copy");
        // a name the folder has waits, saying so
        s.pdm.view.texts.insert(NAME_KEY.into(), "Acme".into());
        assert!(
            s.new_template_waits()
                .is_some_and(|w| w.contains("already"))
        );
        s.pdm.view.texts.insert(NAME_KEY.into(), "Acme 2".into());
        assert_eq!(s.new_template_waits(), None);
        s.run("template.create", Value::Null);
        assert!(
            dir.join("Acme 2.vola-template").exists(),
            "the copy written"
        );
        assert!(dir.join("Acme.vola-template").exists(), "the first kept");
        let e = s.drawing().unwrap();
        assert_eq!(
            e.drawing.name, "Acme 2",
            "the copy open in a tab of its own"
        );
        assert_eq!(e.drawing.sheets.len(), 2);
    }
}
