//! Sheet templates in the app: the library of templates there are to choose from (the app's
//! own, the Settings folder's, the organisation's in the PDM), read off the UI thread; the
//! picker New Drawing and Sheet Template… share (papers and their way up on the left, the
//! templates drawn for them, the one chosen drawn large); and what a drawing's sheet does with
//! its template (use, Reload, Locate). GPUI-free; the views are `template_views.rs`, a
//! template's own document `template_docs.rs`.

use crate::app_state::AppState;
use cad_core::units::LengthUnit;
use cad_drawing::display::SheetDisplay;
use cad_drawing::library::{Library, Source, TemplateEntry};
use cad_drawing::model::{Drawing, SheetId, Variable};
use cad_drawing::standard::{Orientation, Paper, Projection, Standard};
use cad_drawing::template::{Fit, SheetRole};
use cad_words::ui::sheet_templates as words;
use std::path::PathBuf;
use std::sync::Arc;

/// The library and its reading.
pub struct Templates {
    /// Shared: the pickers and commands hold it while the state changes,
    /// and a copy is a count (changed through [`Templates::library_mut`]).
    pub library: Arc<Library>,
    tx: std::sync::mpsc::Sender<Library>,
    rx: std::sync::mpsc::Receiver<Library>,
    /// Folder reads started and not taken back yet.
    pub reading: usize,
    /// The organisation's, as the PDM last listed them.
    pub pdm: Vec<pdm_protocol::SharedSheetLibraryEntry>,
}

impl Templates {
    /// The library to change: the one copy, made so if a picker holds it.
    pub fn library_mut(&mut self) -> &mut Library {
        Arc::make_mut(&mut self.library)
    }
}

impl Default for Templates {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Templates {
            library: Arc::new(Library::builtin()),
            tx,
            rx,
            reading: 0,
            pdm: Vec::new(),
        }
    }
}

/// The papers the pickers list down their left, in order; `None` a gap.
pub const PAPERS: [Option<Paper>; 13] = [
    Some(Paper::A4),
    Some(Paper::A3),
    Some(Paper::A2),
    Some(Paper::A1),
    Some(Paper::A0),
    None,
    Some(Paper::Letter),
    Some(Paper::Tabloid),
    Some(Paper::AnsiC),
    Some(Paper::AnsiD),
    Some(Paper::AnsiE),
    None,
    Some(Paper::Custom),
];

/// The custom paper sizes the library's templates have sheets for,
/// landscape, each once: the picker lists them under Custom.
pub fn custom_sizes(lib: &Library) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    for s in lib.templates.iter().flat_map(|e| &e.sheets) {
        if s.paper != Paper::Custom {
            continue;
        }
        let Some(c) = s.custom else { continue };
        let l = [c[0].max(c[1]), c[0].min(c[1])];
        if !out
            .iter()
            .any(|o| (o[0] - l[0]).abs() < 0.01 && (o[1] - l[1]).abs() < 0.01)
        {
            out.push(l);
        }
    }
    out
}

/// A paper's size as the picker writes it beside its name.
pub fn paper_size_said(p: Paper) -> String {
    let l = p.landscape();
    // ISO's in millimetres, the rest in inches, as each standard sizes them
    let length = cad_core::units::Quantity::Length;
    let inches = cad_core::units::Units::of(cad_core::units::LengthUnit::In);
    if p.is_iso() {
        let mm = crate::drawing_edit::PAPER;
        format!("{} × {}", mm.number(l[0], length), mm.number(l[1], length))
    } else if p == Paper::Custom {
        String::new()
    } else {
        format!(
            "{} × {}",
            inches.number(l[0], length),
            inches.show(l[1], length)
        )
    }
}

/// A paper by its name in a command (`"A3"`, `"ANSI B"`, `"letter"`).
pub fn paper_named(s: &str) -> Option<Paper> {
    Paper::ALL.into_iter().find(|p| {
        p.label().eq_ignore_ascii_case(s)
            || p.short().eq_ignore_ascii_case(s)
            || format!("{p:?}").eq_ignore_ascii_case(s)
    })
}

/// The pickers' search field (`pdm_marks::input`'s key).
pub const SEARCH_KEY: &str = "template.search";

/// One of a picker's groups: its heading and the templates under it.
pub struct Group<'a> {
    pub heading: &'static str,
    /// Said after the heading, faint ("Sheet templates folder").
    pub note: &'static str,
    pub entries: Vec<&'a TemplateEntry>,
    /// The organisation's, in its colour.
    pub org: bool,
}

/// A template's sheets drawn on the paper picked, for the picker's large
/// preview: the first sheet and, when it has its own, the following one.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub key: String,
    pub first: SheetDisplay,
    pub following: Option<SheetDisplay>,
}

/// One of the app's own templates as New Drawing lists it: named by the
/// drafting Settings › Drawings makes of its standard (ISO's at third
/// angle is AS 1100's), saying what it sets and drawn at the angle the
/// drawing will have.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltinShown {
    pub standard: Standard,
    pub name: &'static str,
    pub description: String,
    pub projection: Projection,
}

/// The app's own templates as New Drawing lists them, from `s`.
pub fn builtins_shown(s: &crate::settings::Settings) -> Vec<BuiltinShown> {
    use crate::settings::Drafting;
    [Standard::Iso, Standard::Ansi]
        .into_iter()
        .map(|standard| {
            let (projection, units) = builtin_settings(s, standard);
            let drafting = Drafting::of(standard, projection);
            let units = units.in_words();
            let description = match drafting {
                Drafting::Iso => words::iso_5457_and_7200_units_first(&units).to_string(),
                Drafting::As1100 => words::iso_5457_and_7200_sheets_units(&units).to_string(),
                Drafting::Ansi => {
                    words::asme_y14_1_units_projection(&angle_said(projection), &units).to_string()
                }
            };
            BuiltinShown {
                standard,
                name: drafting.name(),
                description,
                projection,
            }
        })
        .collect()
}

/// "first angle", "third angle".
fn angle_said(p: Projection) -> &'static str {
    match p {
        Projection::First => words::FIRST_ANGLE.text(),
        Projection::Third => words::THIRD_ANGLE.text(),
    }
}

/// What New Drawing and Sheet Template… pick with.
#[derive(Clone, Debug, PartialEq)]
pub struct Picker {
    pub paper: Paper,
    pub orientation: Orientation,
    /// A custom paper's size, landscape (none: the app's own size for
    /// Custom, set in the sheet's panel after).
    pub custom: Option<[f64; 2]>,
    /// The template chosen, by key.
    pub chosen: String,
    pub search: String,
    /// The template used last, listed first under Recent.
    pub recent: Option<String>,
    /// The words a preview fills its title with (the part's name).
    pub title: String,
    /// The date a preview's `{{date}}` reads ([`AppState::clock`]).
    pub date: String,
    pub preview: Option<Preview>,
    /// Each listed template's first sheet on the paper picked, small.
    pub thumbs: Vec<(String, SheetDisplay)>,
    /// Sheet Template…: the drawing's own copies of templates the library
    /// has not (a file moved, the PDM signed out), listed In this drawing
    /// so the one a sheet uses is always there to keep or go back to.
    pub own: Vec<TemplateEntry>,
    /// Sheet Template…: the template the sheet uses now, said in its row.
    pub current: Option<String>,
    /// New Drawing: the app's own as Settings › Drawings makes them
    /// ([`builtins_shown`]). Empty for Sheet Template…, which keeps the
    /// drawing's settings and takes only a border and title block, ISO's
    /// or ANSI's.
    pub builtins: Vec<BuiltinShown>,
    /// What the thumbnails and the preview were drawn for: each drawn
    /// again only when it changes, not on every click.
    thumbs_for: Vec<String>,
    preview_for: String,
}

impl Picker {
    pub fn new(paper: Paper, orientation: Orientation, chosen: &str, title: &str) -> Picker {
        Picker {
            paper,
            orientation,
            custom: None,
            chosen: chosen.into(),
            search: String::new(),
            recent: None,
            title: title.into(),
            date: String::new(),
            preview: None,
            thumbs: Vec::new(),
            own: Vec::new(),
            current: None,
            builtins: Vec::new(),
            thumbs_for: Vec::new(),
            preview_for: String::new(),
        }
    }

    /// How New Drawing shows one of the app's own, if `e` is one.
    fn shown(&self, e: &TemplateEntry) -> Option<&BuiltinShown> {
        if !e.is_builtin() {
            return None;
        }
        self.builtins.iter().find(|b| b.standard == e.standard)
    }

    /// A template's name as the picker lists it.
    pub fn title_of<'a>(&'a self, e: &'a TemplateEntry) -> &'a str {
        self.shown(e).map_or(e.title.as_str(), |b| b.name)
    }

    /// What a template says it is for, as the picker shows it.
    pub fn description_of<'a>(&'a self, e: &'a TemplateEntry) -> &'a str {
        self.shown(e)
            .map_or(e.description.as_str(), |b| b.description.as_str())
    }

    /// A template listed, by key: the library's, else the drawing's own.
    pub fn entry<'a>(&'a self, lib: &'a Library, key: &str) -> Option<&'a TemplateEntry> {
        lib.template(key)
            .or_else(|| self.own.iter().find(|e| e.key == key))
    }

    /// The paper picked, as a first sheet asks for it.
    pub fn fit(&self) -> Fit {
        Fit {
            custom: (self.paper == Paper::Custom)
                .then_some(self.custom)
                .flatten(),
            ..Fit::new(self.paper, self.orientation, SheetRole::First)
        }
    }

    fn matches(&self, e: &TemplateEntry) -> bool {
        let q = self.search.trim().to_lowercase();
        q.is_empty()
            || self.title_of(e).to_lowercase().contains(&q)
            || self.description_of(e).to_lowercase().contains(&q)
            || e.folder
                .as_deref()
                .is_some_and(|f| f.to_lowercase().contains(&q))
    }

    /// The templates drawn for the paper picked that match the search, in
    /// groups: Recent, the app, Yours, Your organisation.
    pub fn groups<'a>(&'a self, lib: &'a Library) -> Vec<Group<'a>> {
        let fit = self.fit();
        let listed: Vec<&TemplateEntry> = lib
            .templates
            .iter()
            .filter(|e| e.fits(&fit) && self.matches(e))
            .collect();
        let recent: Vec<&TemplateEntry> = listed
            .iter()
            .copied()
            .filter(|e| self.recent.as_deref() == Some(e.key.as_str()))
            .collect();
        let of = |f: &dyn Fn(&Source) -> bool| -> Vec<&'a TemplateEntry> {
            listed
                .iter()
                .copied()
                .filter(|e| f(&e.source) && self.recent.as_deref() != Some(e.key.as_str()))
                .collect()
        };
        let mut yours = of(&|s| matches!(s, Source::File { .. }));
        yours.sort_by_key(|e| match &e.source {
            Source::File { name, .. } => name.to_lowercase(),
            _ => String::new(),
        });
        let mut org = of(&|s| matches!(s, Source::Pdm { .. }));
        org.sort_by_key(|e| e.title.to_lowercase());
        let own: Vec<&TemplateEntry> = self
            .own
            .iter()
            .filter(|e| e.fits(&fit) && self.matches(e))
            .collect();
        [
            Group {
                heading: words::IN_THIS_DRAWING.text(),
                note: "",
                entries: own,
                org: false,
            },
            Group {
                heading: words::RECENT.text(),
                note: "",
                entries: recent,
                org: false,
            },
            Group {
                heading: words::BUILT_IN.text(),
                note: "",
                entries: of(&|s| matches!(s, Source::Builtin { .. })),
                org: false,
            },
            Group {
                heading: words::YOURS.text(),
                note: "",
                entries: yours,
                org: false,
            },
            Group {
                heading: words::ORGANISATION.text(),
                note: "",
                entries: org,
                org: true,
            },
        ]
        .into_iter()
        .filter(|g| !g.entries.is_empty())
        .collect()
    }

    /// The templates with no sheet for the paper picked (the list's foot
    /// names them, so none goes missing without a word).
    pub fn not_drawn_for<'a>(&'a self, lib: &'a Library) -> Vec<&'a TemplateEntry> {
        let fit = self.fit();
        lib.templates
            .iter()
            .chain(&self.own)
            .filter(|e| !e.fits(&fit) && self.matches(e))
            .collect()
    }

    /// The thumbnails and preview drawn again where what they show changed
    /// (the paper, the search, the library, the one chosen), and a
    /// template chosen that is listed: the one chosen if it still is, else
    /// the first listed.
    pub fn refresh(&mut self, lib: &Library, role: SheetRole) {
        let listed: Vec<(String, String)> = self
            .groups(lib)
            .into_iter()
            .flat_map(|g| g.entries)
            .map(|e| (e.key.clone(), e.fingerprint.clone()))
            .collect();
        if !listed.iter().any(|(k, _)| *k == self.chosen)
            && let Some((first, _)) = listed.first()
        {
            self.chosen = first.clone();
        }
        let fit = self.fit();
        let angles: Vec<Projection> = self.builtins.iter().map(|b| b.projection).collect();
        let at = format!(
            "{:?} {:?} {:?} {} {angles:?}",
            fit.paper, fit.orientation, fit.custom, self.title
        );
        let thumbs_for: Vec<String> = std::iter::once(at.clone())
            .chain(listed.iter().map(|(k, f)| format!("{k} {f}")))
            .collect();
        if thumbs_for != self.thumbs_for {
            let thumbs: Vec<(String, SheetDisplay)> = listed
                .iter()
                .filter_map(|(k, _)| {
                    let e = self.entry(lib, k)?;
                    let angle = self.shown(e).map(|b| b.projection);
                    Some((
                        k.clone(),
                        drawn(e, &fit, None, angle, &self.title, &self.date)?.0,
                    ))
                })
                .collect();
            self.thumbs = thumbs;
            self.thumbs_for = thumbs_for;
        }
        // Some: drawn again; None: as it was
        let redrawn: Option<(String, Option<Preview>)> = {
            let chosen = self.entry(lib, &self.chosen);
            let preview_for = chosen
                .map(|e| format!("{at} {role:?} {} {}", e.key, e.fingerprint))
                .unwrap_or_default();
            (preview_for != self.preview_for).then(|| {
                let p = chosen.and_then(|e| {
                    let angle = self.shown(e).map(|b| b.projection);
                    let (first, following) =
                        drawn(e, &fit, Some(role), angle, &self.title, &self.date)?;
                    Some(Preview {
                        key: e.key.clone(),
                        first,
                        following,
                    })
                });
                (preview_for, p)
            })
        };
        if let Some((preview_for, p)) = redrawn {
            self.preview = p;
            self.preview_for = preview_for;
        }
    }
}

/// A template's sheet for `fit`, laid out as a drawing would draw it (its
/// title filled with `title`), and, when `role` is asked for, the sheet
/// for that place after it: for New Drawing the first and the following
/// sheet, for Sheet Template… the sheet the drawing's sheet would take.
/// `angle`, when given, is the projection its symbol shows (the app's
/// own at the angle New Drawing will give the drawing).
fn drawn(
    e: &TemplateEntry,
    fit: &Fit,
    role: Option<SheetRole>,
    angle: Option<Projection>,
    title: &str,
    date: &str,
) -> Option<(SheetDisplay, Option<SheetDisplay>)> {
    if !e.fits(fit) {
        return None;
    }
    let mut d = e.make_for(words::PREVIEW.text(), "preview", fit);
    if let Some(p) = angle {
        d.settings.projection = p;
    }
    d.variables.push(Variable {
        name: "title".into(),
        value: title.into(),
        description: String::new(),
    });
    let first_id = d.sheets.first()?.id;
    let second = d.add_sheet(fit.paper, fit.orientation, Some(e.key.clone()));
    if let Some(x) = d.sheet_mut(second) {
        x.custom = fit.custom;
    }
    let l = cad_drawing::layout::layout(&cad_drawing::layout::Input {
        drawing: &d,
        projections: &std::collections::BTreeMap::new(),
        ghosts: &Default::default(),
        refs: &Default::default(),
        system: cad_drawing::layout::System {
            date: date.into(),
            time: String::new(),
            file_name: String::new(),
        },
    });
    let find = |id: SheetId| l.sheets.iter().find(|s| s.sheet == id).cloned();
    let first = find(first_id)?;
    let after = match role {
        Some(SheetRole::First) => None,
        Some(SheetRole::Following) => {
            let want = Fit {
                role: SheetRole::Following,
                ..*fit
            };
            // the app's own draw every sheet alike: no second to show
            (!e.is_builtin() && e.has_role(&want))
                .then(|| find(second))
                .flatten()
        }
        None => None,
    };
    Some((first, after))
}

/// Settings › Drawings' defaults for the app's own templates: what New
/// Drawing made before there were templates.
pub fn builtin_settings(
    s: &crate::settings::Settings,
    standard: Standard,
) -> (Projection, LengthUnit) {
    if standard == s.standard {
        (s.projection, s.units)
    } else {
        match standard {
            Standard::Iso => (Projection::First, LengthUnit::Mm),
            Standard::Ansi => (Projection::Third, LengthUnit::In),
        }
    }
}

/// What a template sets, as the pickers list it: (what, how), in order.
/// The units a template's drawings are in: its own, else the built-in's
/// as Settings sets them.
pub fn units_of(e: &TemplateEntry, s: &crate::settings::Settings) -> LengthUnit {
    match &e.template {
        Some(t) => t.drawing.settings.units,
        None => builtin_settings(s, e.standard).1,
    }
}

pub fn settings_said(
    e: &TemplateEntry,
    s: &crate::settings::Settings,
) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let (standard, projection, units, precision, dim, styles, vars): (
        Standard,
        Projection,
        LengthUnit,
        u8,
        String,
        usize,
        Vec<String>,
    ) = match &e.template {
        Some(t) => {
            let d: &Drawing = &t.drawing;
            (
                d.settings.standard,
                d.settings.projection,
                d.settings.units,
                d.settings.precision,
                d.settings.linear_text.clone(),
                d.styles.count(),
                d.variables.iter().map(|v| v.name.clone()).collect(),
            )
        }
        None => {
            let (p, units) = builtin_settings(s, e.standard);
            let precision = if units == s.units {
                s.precision
            } else {
                units.precision()
            };
            let d = Drawing::new("", "", e.standard);
            (
                e.standard,
                p,
                units,
                precision,
                s.linear_text.clone(),
                d.styles.count(),
                Vec::new(),
            )
        }
    };
    out.push((
        words::STANDARD.text(),
        format!("{}, {}", standard.label(), angle_said(projection)),
    ));
    let decimals = if precision == 0 {
        words::WHOLE_NUMBERS.text().to_owned()
    } else {
        format!("0.{}1", "0".repeat(precision as usize - 1))
    };
    out.push((
        words::UNITS.text(),
        words::label_to_decimals(&decimals, &units.label()).to_string(),
    ));
    out.push((words::DIMENSION_TEXT.text(), dim));
    out.push((
        words::STYLES.text(),
        words::styles_for_lines_text_and_dimensions(&styles).to_string(),
    ));
    if !vars.is_empty() {
        out.push((
            words::VARIABLES.text(),
            vars.join(cad_words::app::CLAUSE_SEPARATOR.text()),
        ));
    }
    out.push((
        words::SHEETS_IN_IT.text(),
        cad_words::app::label_value(&capitalise(&e.papers_said()), &e.roles_said()).to_string(),
    ));
    out
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

impl AppState {
    /// The Settings folder's templates read again, off the UI thread; the
    /// pickers take them when they come (`take_templates`).
    pub(crate) fn read_templates(&mut self) {
        let dir = PathBuf::from(&self.settings.templates_dir);
        let tx = self.templates.tx.clone();
        let started = std::thread::Builder::new()
            .name(words::SHEET_TEMPLATES.text().into())
            .spawn(move || {
                let _ = tx.send(Library::read(&dir));
            });
        if started.is_ok() {
            self.templates.reading += 1;
        }
    }

    /// The folder read on this thread, for scripts and tests: what a
    /// screenshot shows is what the folder holds.
    pub(crate) fn read_templates_now(&mut self) {
        let lib = Library::read(std::path::Path::new(&self.settings.templates_dir));
        self.set_templates(lib);
    }

    /// Folder reads finished since the last tick. Whether any came.
    pub(crate) fn take_templates(&mut self) -> bool {
        let mut last = None;
        while let Ok(lib) = self.templates.rx.try_recv() {
            self.templates.reading = self.templates.reading.saturating_sub(1);
            last = Some(lib);
        }
        match last {
            Some(lib) => {
                self.set_templates(lib);
                true
            }
            None => false,
        }
    }

    fn set_templates(&mut self, mut lib: Library) {
        // the folder read again: the organisation's as they were listed
        if self.templates.library.pdm_listed {
            lib.set_pdm(self.pdm_template_entries());
        }
        self.templates.library = Arc::new(lib);
        self.refresh_pickers();
    }

    /// The organisation's templates as entries, those that read.
    fn pdm_template_entries(&self) -> Vec<TemplateEntry> {
        self.templates
            .pdm
            .iter()
            .filter_map(|p| {
                TemplateEntry::from_pdm(
                    &p.id.0.to_string(),
                    p.revision,
                    &p.body.name,
                    &p.body.content,
                )
                .ok()
            })
            .collect()
    }

    /// The organisation's list from the PDM (`sheet_library.list`).
    pub(crate) fn pdm_load_templates(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::ListSheetLibrary>(
                            &pdm_protocol::methods::NoParams {},
                        )
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => {
                            s.templates.pdm = list;
                            let entries = s.pdm_template_entries();
                            s.templates.library_mut().set_pdm(entries);
                            s.refresh_pickers();
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |_| {},
        );
    }

    /// The pickers' search typed: the list found as it is typed.
    pub(crate) fn template_search_typed(&mut self) {
        let q = self.pdm.view.text(SEARCH_KEY).to_owned();
        let lib = self.templates.library.clone();
        if let Some(nd) = &mut self.new_drawing {
            nd.picker.search = q.clone();
            nd.picker.refresh(&lib, SheetRole::Following);
        }
        if let Some(e) = self.drawing_mut() {
            let role = match &e.dialog {
                Some(crate::drawing_edit::Dialog::SheetTemplate(c)) => e.drawing.role_of(c.sheet),
                _ => return,
            };
            if let Some(crate::drawing_edit::Dialog::SheetTemplate(c)) = &mut e.dialog {
                c.picker.search = q;
                c.picker.refresh(&lib, role);
            }
        }
    }

    /// Signed out of the PDM: the organisation's templates leave the
    /// pickers, and drawings using one say it is not checked, not missing.
    pub(crate) fn pdm_templates_off(&mut self) {
        self.templates.pdm.clear();
        self.templates.library_mut().clear_pdm();
        self.refresh_pickers();
    }

    /// The open pickers drawn again from the library as it is now.
    pub(crate) fn refresh_pickers(&mut self) {
        let lib = &self.templates.library;
        if let Some(nd) = &mut self.new_drawing {
            nd.picker.refresh(lib, SheetRole::Following);
        }
        for d in &mut self.drawings {
            if let Some(crate::drawing_edit::Dialog::SheetTemplate(c)) = &mut d.dialog {
                let role = d.drawing.role_of(c.sheet);
                c.picker.refresh(lib, role);
            }
        }
    }

    /// The template chosen in a picker, from the library.
    pub(crate) fn template_entry(&self, key: &str) -> Option<TemplateEntry> {
        self.templates.library.template(key).cloned()
    }
}

/// A picker's paper, way up, template and search from a command's
/// arguments (`paper`, `orientation`, `template`, `search`).
pub fn pick(p: &mut Picker, args: &serde_json::Value) {
    let str_of = |k: &str| args.get(k).and_then(serde_json::Value::as_str);
    if let Some(paper) = str_of("paper").and_then(paper_named) {
        p.paper = paper;
        if paper != Paper::Custom {
            p.custom = None;
        }
    }
    // `custom`: [w, h] (a template's custom size), or null (any size)
    if let Some(c) = args.get("custom") {
        p.paper = Paper::Custom;
        p.custom = c
            .as_array()
            .and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?]));
    }
    match str_of("orientation") {
        Some("portrait") => p.orientation = Orientation::Portrait,
        Some("landscape") => p.orientation = Orientation::Landscape,
        _ => {}
    }
    if let Some(k) = str_of("template") {
        p.chosen = k.to_owned();
    }
    if let Some(q) = str_of("search") {
        p.search = q.to_owned();
    }
}

impl AppState {
    /// Sheet Template… for a sheet: the picker at its paper, its template
    /// chosen.
    pub(crate) fn open_sheet_template(
        &mut self,
        sheet: Option<SheetId>,
    ) -> Result<(), cad_words::Text> {
        let lib = self.templates.library.clone();
        let date = self.clock("").date;
        let title = self
            .drawing()
            .and_then(|e| e.drawing.models.first().map(|m| m.label.clone()))
            .unwrap_or_else(|| words::DRAWING.text().into());
        let Some(e) = self.drawing_mut() else {
            return Err(words::OPEN_A_DRAWING_FIRST.into());
        };
        let Some(sheet) = sheet else {
            return Err(words::NO_SHEET.into());
        };
        let Some(sh) = e.drawing.sheet(sheet) else {
            return Err(words::NO_SHEET.into());
        };
        let chosen = sh.template.clone().unwrap_or_else(|| {
            cad_drawing::format::default_for(e.drawing.settings.standard).into()
        });
        let mut picker = Picker::new(sh.paper, sh.orientation, &chosen, &title);
        picker.current = sh.template.clone();
        // the drawing's copies the library has not: the one this sheet
        // uses is there to keep, never swapped for ISO unasked
        picker.own = e
            .drawing
            .templates
            .iter()
            .filter(|(_, c)| lib.find(&c.source).is_none())
            .map(|(k, c)| TemplateEntry::from_copy(k, c, &e.drawing))
            .collect();
        picker.date = date;
        picker.refresh(&lib, e.drawing.role_of(sheet));
        e.dialog = Some(crate::drawing_edit::Dialog::SheetTemplate(Box::new(
            crate::drawing_edit::SheetTemplateChoice {
                sheet,
                every: false,
                picker,
            },
        )));
        // its search empty, as it opens
        self.pdm.view.texts.remove(SEARCH_KEY);
        Ok(())
    }

    /// `sheet.template_dialog`: the picker's paper, way up, template and
    /// search; `every` (true or false); `cancel`.
    pub(crate) fn set_sheet_template(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        let lib = self.templates.library.clone();
        let Some(e) = self.drawing_mut() else {
            return Ok(());
        };
        if args.get("cancel").and_then(serde_json::Value::as_bool) == Some(true) {
            e.dialog = None;
            return Ok(());
        }
        let role_of = |sheet| e.drawing.role_of(sheet);
        let Some(crate::drawing_edit::Dialog::SheetTemplate(c)) = &mut e.dialog else {
            return Ok(());
        };
        if let Some(b) = args.get("every").and_then(serde_json::Value::as_bool) {
            c.every = b;
        }
        pick(&mut c.picker, args);
        let role = role_of(c.sheet);
        c.picker.refresh(&lib, role);
        Ok(())
    }

    /// `sheet.use_template`: Use Template: the sheet (or every sheet) uses
    /// the template chosen; this sheet takes the paper picked too. One
    /// undo step.
    pub(crate) fn use_sheet_template(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        if args.get("template").is_some() || args.get("paper").is_some() {
            self.set_sheet_template(args)?;
        }
        let Some(crate::drawing_edit::Dialog::SheetTemplate(c)) =
            self.drawing().and_then(|e| e.dialog.clone())
        else {
            return Err(words::SHEET_TEMPLATE_IS_NOT_OPEN.into());
        };
        let lib = self.templates.library.clone();
        let Some(entry) = c.picker.entry(&lib, &c.picker.chosen).cloned() else {
            return Err(words::THAT_SHEET_TEMPLATE_IS_NO_LONGER.into());
        };
        let Some(e) = self.drawing_mut() else {
            return Ok(());
        };
        let mut left = Vec::new();
        let paper = (c.picker.paper, c.picker.orientation);
        e.change(words::SHEET_TEMPLATE.text(), |d| {
            if c.every {
                left = d.use_template_everywhere(&entry);
            } else {
                if let Some(sh) = d.sheet_mut(c.sheet) {
                    sh.paper = paper.0;
                    sh.orientation = paper.1;
                }
                if !d.use_template(c.sheet, &entry) {
                    left.push(c.sheet);
                }
            }
        });
        e.dialog = None;
        if !left.is_empty() {
            let names: Vec<String> = left
                .iter()
                .filter_map(|s| e.drawing.sheet(*s).map(|x| x.name.clone()))
                .collect();
            let msg = words::title_has_no_sheet_for_the(
                &names.join(cad_words::app::LIST_SEPARATOR.text()),
                names.len(),
                &entry.title,
            );
            self.say_status(msg, true);
        }
        Ok(())
    }

    /// `sheet.reload_template {"sheet"}`: Reload: every sheet using the
    /// template takes it as it is now. One undo step.
    pub(crate) fn reload_sheet_template(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        let lib = self.templates.library.clone();
        let Some(e) = self.drawing_mut() else {
            return Err(words::OPEN_A_DRAWING_FIRST.into());
        };
        let sheet = args
            .get("sheet")
            .and_then(serde_json::Value::as_u64)
            .map(|n| SheetId(n as u32))
            .or_else(|| e.current_sheet())
            .ok_or(cad_words::Text::from(words::NO_SHEET))?;
        let key = e
            .drawing
            .sheet(sheet)
            .and_then(|s| s.template.clone())
            .ok_or(cad_words::Text::from(words::THIS_SHEET_HAS_NO_TEMPLATE))?;
        let Some(copy) = e.drawing.templates.get(&key) else {
            return Err(words::BUILT_IN_TEMPLATES_HAVE_NOTHING_TO.into());
        };
        let Some(entry) = lib.find(&copy.source).cloned() else {
            return Err(words::title_is_not_found_locate_it(&copy.title));
        };
        let title = entry.title.clone();
        e.change(words::RELOAD_TEMPLATE.text(), |d| {
            d.reload_template(&key, &entry);
        });
        self.say_status(words::title_reloaded(&title), false);
        Ok(())
    }

    /// `sheet.locate_template {"sheet", "path"?}`: a template not found,
    /// found again: a file the user points at (the file panel when no
    /// `path`), which the sheets using it then use. One undo step.
    pub(crate) fn locate_sheet_template(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        let Some(path) = args.get("path").and_then(serde_json::Value::as_str) else {
            let sheet = args
                .get("sheet")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            self.files.dialogs.push(crate::files::FileDialog::Pick {
                prompt: words::LOCATE.text(),
                command: "sheet.locate_template",
                args: serde_json::json!({ "sheet": sheet }),
            });
            return Ok(());
        };
        if !path.ends_with(&format!(
            ".{}",
            cad_drawing::format::file::TEMPLATE_EXTENSION
        )) {
            return Err(words::pick_a_sheet_template_a_ext_file(
                cad_brand::template_ext!(),
            ));
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| cad_words::Text::verbatim(format!("{path}: {e}")))?;
        let t = cad_drawing::template::read_template(&text).map_err(|e| e.text())?;
        let dir = PathBuf::from(&self.settings.templates_dir);
        // a file outside the folder is copied into it, so the library finds
        // it next time too; one there already the same is that one
        let mut copied = None;
        let entry = match cad_drawing::library::name_in(&dir, std::path::Path::new(path)) {
            Some(name) => TemplateEntry::new(
                t,
                Source::File {
                    path: path.into(),
                    name,
                },
            ),
            None => {
                let stem = std::path::Path::new(path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| t.title.clone());
                let fingerprint = t.fingerprint();
                let mut n = 1;
                loop {
                    let name = if n == 1 {
                        stem.clone()
                    } else {
                        format!("{stem} {n}")
                    };
                    let same = self
                        .templates
                        .library
                        .template(&format!("file:{name}"))
                        .filter(|e| e.fingerprint == fingerprint)
                        .cloned();
                    if let Some(e) = same {
                        break e;
                    }
                    match cad_drawing::library::save_template(&dir, &name, &t, false) {
                        Ok(e) => {
                            copied = Some(name);
                            break e;
                        }
                        Err(cad_drawing::library::LibraryError::Taken(_)) if n < 50 => n += 1,
                        Err(e) => return Err(e.text()),
                    }
                }
            }
        };
        let Some(e) = self.drawing_mut() else {
            return Err(words::OPEN_A_DRAWING_FIRST.into());
        };
        let sheet = args
            .get("sheet")
            .and_then(serde_json::Value::as_u64)
            .map(|n| SheetId(n as u32))
            .or_else(|| e.current_sheet())
            .ok_or(cad_words::Text::from(words::NO_SHEET))?;
        let key = e
            .drawing
            .sheet(sheet)
            .and_then(|s| s.template.clone())
            .ok_or(cad_words::Text::from(words::THIS_SHEET_HAS_NO_TEMPLATE))?;
        // the sheets using the copy use the file now, under its key
        e.change(words::LOCATE_TEMPLATE.text(), |d| {
            d.reload_template(&key, &entry);
        });
        if let Some(name) = copied {
            self.say_status(words::copied_into_your_sheet_templates_folder(&name), false);
        }
        if self.templates.library.template(&entry.key).is_none() {
            self.templates.library_mut().templates.push(entry);
        }
        Ok(())
    }

    /// The ⋯ beside a sheet's Template row: Change, Open, Reload, Show in
    /// Finder.
    pub(crate) fn open_sheet_template_menu(&mut self, sheet: SheetId, at: (f32, f32)) {
        use crate::menus::{MenuEntry, MenuItem, OpenMenu};
        let Some(e) = self.drawing() else { return };
        let Some(sh) = e.drawing.sheet(sheet) else {
            return;
        };
        let copy = sh
            .template
            .as_deref()
            .and_then(|k| e.drawing.templates.get(k));
        let found = copy.and_then(|c| self.templates.library.find(&c.source));
        let mut entries: Vec<MenuEntry> = vec![
            MenuItem::new(
                words::CHANGE_SHEET_TEMPLATE.text(),
                "d-format",
                "sheet.template",
                serde_json::json!({ "sheet": sheet.0 }),
            )
            .into(),
        ];
        match (copy, found) {
            (Some(_), Some(f)) => {
                entries.push(
                    MenuItem::new(
                        words::OPEN_TEMPLATE.text(),
                        "open",
                        "template.open",
                        serde_json::json!({ "sheet": sheet.0 }),
                    )
                    .into(),
                );
                entries.push(
                    MenuItem::new(
                        words::RELOAD.text(),
                        "rotate",
                        "sheet.reload_template",
                        serde_json::json!({ "sheet": sheet.0 }),
                    )
                    .into(),
                );
                if matches!(f.source, Source::File { .. }) {
                    entries.push(MenuEntry::Separator);
                    entries.push(
                        MenuItem::new(
                            words::SHOW_IN_FINDER.text(),
                            "folder",
                            "template.reveal",
                            serde_json::json!({ "sheet": sheet.0 }),
                        )
                        .into(),
                    );
                }
            }
            (Some(_), None) => {
                entries.push(
                    MenuItem::new(
                        words::LOCATE_2.text(),
                        "folder",
                        "sheet.locate_template",
                        serde_json::json!({ "sheet": sheet.0 }),
                    )
                    .into(),
                );
            }
            // the app's own: one of the user's started from it
            (None, _) if sh.template.is_some() => {
                entries.push(
                    MenuItem::new(
                        words::NEW_SHEET_TEMPLATE_FROM_THIS.text(),
                        "d-format",
                        "template.open",
                        serde_json::json!({ "key": sh.template.clone().unwrap_or_default() }),
                    )
                    .into(),
                );
            }
            _ => {}
        }
        self.menu = Some(OpenMenu::new(at, entries));
    }

    /// `drawing.set {"target": "sheet", "prop": "template", "value": key}`:
    /// a sheet uses a template (`none`: no border or title block).
    pub(crate) fn set_sheet_template_prop(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        let sheet = args
            .get("sheet")
            .and_then(serde_json::Value::as_u64)
            .map(|n| SheetId(n as u32))
            .ok_or(cad_words::Text::from(words::WHICH_SHEET))?;
        let key = args
            .get("value")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("none")
            .to_owned();
        let entry = self.template_entry(&key);
        let Some(e) = self.drawing_mut() else {
            return Ok(());
        };
        if key == "none" || key.is_empty() {
            e.change(words::SHEET_TEMPLATE.text(), |d| {
                if let Some(sh) = d.sheet_mut(sheet) {
                    sh.template = None;
                }
                d.prune_templates();
            });
            return Ok(());
        }
        let entry = entry.ok_or_else(|| words::no_sheet_template_key(&key))?;
        let mut used = false;
        e.change(words::SHEET_TEMPLATE.text(), |d| {
            used = d.use_template(sheet, &entry)
        });
        if used {
            Ok(())
        } else {
            Err(words::title_has_no_sheet_for_this(&entry.title))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_drawing::template::{DrawingTemplate, Start};

    fn lib_with_acme() -> Library {
        let mut lib = Library::builtin();
        let t = DrawingTemplate::start(
            "Acme",
            Start::Builtin("iso"),
            &[(Paper::A3, Orientation::Landscape)],
            true,
        );
        lib.templates.push(TemplateEntry::new(
            t,
            Source::File {
                path: "/x/Acme.vola-template".into(),
                name: "Acme".into(),
            },
        ));
        lib
    }

    #[test]
    fn the_picker_lists_what_is_drawn_for_the_paper_and_says_what_is_not() {
        let lib = lib_with_acme();
        let mut p = Picker::new(Paper::A3, Orientation::Landscape, "file:Acme", "Bracket");
        p.refresh(&lib, SheetRole::Following);
        let heads: Vec<&str> = p.groups(&lib).iter().map(|g| g.heading).collect();
        assert_eq!(heads, ["Built in", "Yours"]);
        assert_eq!(p.chosen, "file:Acme");
        let pv = p.preview.as_ref().unwrap();
        assert!(pv.following.is_some(), "Acme has following sheets");
        assert_eq!(p.thumbs.len(), 3);
        // A2: Acme has none, named at the foot; the choice moves on
        p.paper = Paper::A2;
        p.refresh(&lib, SheetRole::Following);
        assert_eq!(p.not_drawn_for(&lib).len(), 1);
        assert_eq!(p.chosen, "iso");
        assert!(
            p.preview.as_ref().unwrap().following.is_none(),
            "ISO's are its own, every paper"
        );
        // the one used last, first
        p.paper = Paper::A3;
        p.recent = Some("file:Acme".into());
        p.refresh(&lib, SheetRole::First);
        assert_eq!(p.groups(&lib)[0].heading, "Recent");
        // a search narrows it
        p.search = "acm".into();
        let n: usize = p.groups(&lib).iter().map(|g| g.entries.len()).sum();
        assert_eq!(n, 1);
    }

    #[test]
    fn what_a_template_sets_is_said_in_words() {
        let lib = lib_with_acme();
        let s = crate::settings::Settings::default();
        let said = settings_said(lib.template("file:Acme").unwrap(), &s);
        assert_eq!(said[0], ("Standard", "ISO, first angle".to_owned()));
        assert_eq!(
            said.last().unwrap().1,
            "A3 landscape: first and following sheets"
        );
        let iso = settings_said(lib.template("iso").unwrap(), &s);
        assert_eq!(
            iso.last().unwrap().1,
            "Every paper: first and following sheets"
        );
        assert_eq!(paper_named("ansi b"), Some(Paper::Tabloid));
        assert_eq!(paper_size_said(Paper::Letter), "11 × 8.5 in");
    }
}
