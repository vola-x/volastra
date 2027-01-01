//! The command bar's layout: which tools a
//! tab shows, in what order and at what size, and where each sits on the
//! bar's grid. No GPUI: `command_bar` draws a part's bar and
//! `drawing_panels` a drawing's from what this decides.
//!
//! **The model.** Each tab ([`BarTab`]) has a layout: an ordered list of
//! [`Entry`], a button (a command at a [`Size`]), a separator between
//! groups, or the heading of the group it starts (under
//! the group on the bar, `command_bar::grouped_grid`). [`default_layout`]
//! is the app's; the sizes the user picks, per
//! tab and per command, are kept in Settings (`Settings::command_bar`,
//! [`Sizes`]) and laid over it by [`layout`]. What the moment offers, and
//! whether each button is lit or greyed, is the bars' own business
//! (`command_bar::items`, `drawing_panels::tab_items`); [`arrange`] puts
//! what they offer in the layout's order at its sizes. Arranging tabs by
//! hand (later) saves a tab's own ordered list in place of the default;
//! nothing downstream changes.
//!
//! **The grid.** A tab's tools sit on a grid two cells high: a large
//! button (icon over label) takes 2x2 cells, three columns when its label
//! needs them; a small one (icon only, its name in the tooltip) takes one,
//! two to a column, so four fit where a large one goes. Separators are
//! dividers between columns. [`columns`] places the buttons; [`fitting`]
//! says how many fit the bar, the rest going under More.
//!
//! **Switching** is three commands (`command_bar.large_button`,
//! `command_bar.small_button`, `command_bar.reset_tab`), run from a
//! button's right-click menu (`menus::bar_button`) or the palette; from
//! the palette, with no button named, the bar waits for a click on one
//! (`AppState::bar_pick`), as a tool waits for its input.

use crate::app_state::{AppState, CommandTab};
use crate::drawing_panels::DrawingTab;
use cad_words::ui::bar_layout as words;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A button's size on the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    /// Icon over label, 2x2 cells.
    #[default]
    Large,
    /// Icon only, one cell.
    Small,
}

/// Leniently: a size this app does not know reads as Large, so a
/// settings file from a later one still loads.
impl<'de> Deserialize<'de> for Size {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(if s == "small" {
            Size::Small
        } else {
            Size::Large
        })
    }
}

impl Size {
    /// The command that gives a button this size.
    pub fn command(self) -> &'static str {
        match self {
            Size::Large => "command_bar.large_button",
            Size::Small => "command_bar.small_button",
        }
    }

    /// As the right-click menu and the palette name it.
    pub fn title(self) -> &'static str {
        match self {
            Size::Large => words::LARGE_BUTTON.text(),
            Size::Small => words::SMALL_BUTTON.text(),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Size::Large => "button-large",
            Size::Small => "button-small",
        }
    }
}

/// A command bar tab with tools: a part's (an assembly's Assembly tab
/// among them) and a drawing's. Part and drawing tabs of one name are
/// different tabs (View).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BarTab {
    Solids,
    Surfaces,
    SheetMetal,
    Sketch,
    View,
    Evaluate,
    Assembly,
    /// An assembly's Evaluate tab: what of a part's works on one.
    AssemblyEvaluate,
    DrawingViews,
    DrawingAnnotate,
    DrawingSheet,
    DrawingView,
    /// A sheet template's own tab: its Annotate tab
    /// (fields, notes, pictures, the projection symbol) and Sheet tab.
    TemplateAnnotate,
    TemplateSheet,
    /// An algorithmic part's own tab: Run Script and Stop.
    Script,
    /// A tab of the user's own (`bar_custom::OwnTab`).
    Own(u16),
}

impl BarTab {
    pub const ALL: [BarTab; 15] = [
        BarTab::Solids,
        BarTab::Surfaces,
        BarTab::SheetMetal,
        BarTab::Sketch,
        BarTab::View,
        BarTab::Evaluate,
        BarTab::Assembly,
        BarTab::AssemblyEvaluate,
        BarTab::DrawingViews,
        BarTab::DrawingAnnotate,
        BarTab::DrawingSheet,
        BarTab::DrawingView,
        BarTab::TemplateAnnotate,
        BarTab::TemplateSheet,
        BarTab::Script,
    ];

    /// Stable: the key in Settings and in commands' arguments.
    pub fn id(self) -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed(match self {
            BarTab::Own(n) => return std::borrow::Cow::Owned(format!("own.{n}")),
            BarTab::Solids => "solids",
            BarTab::Surfaces => "surfaces",
            BarTab::SheetMetal => "sheet_metal",
            BarTab::Sketch => "sketch",
            BarTab::View => "view",
            BarTab::Evaluate => "evaluate",
            BarTab::Assembly => "assembly",
            BarTab::AssemblyEvaluate => "assembly.evaluate",
            BarTab::DrawingViews => "drawing.views",
            BarTab::DrawingAnnotate => "drawing.annotate",
            BarTab::DrawingSheet => "drawing.sheet",
            BarTab::DrawingView => "drawing.view",
            BarTab::TemplateAnnotate => "template.annotate",
            BarTab::TemplateSheet => "template.sheet",
            BarTab::Script => "script",
        })
    }

    pub fn from_id(id: &str) -> Option<BarTab> {
        if let Some(n) = id.strip_prefix("own.") {
            return n.parse().ok().map(BarTab::Own);
        }
        BarTab::ALL.into_iter().find(|t| t.id() == id)
    }

    /// As the tab row shows it.
    pub fn name(self) -> &'static str {
        match self {
            BarTab::Solids => words::SOLIDS.text(),
            BarTab::Surfaces => words::SURFACES.text(),
            BarTab::SheetMetal => words::SHEET_METAL.text(),
            BarTab::Sketch => words::SKETCH.text(),
            BarTab::View | BarTab::DrawingView => words::VIEW.text(),
            BarTab::Evaluate | BarTab::AssemblyEvaluate => words::EVALUATE.text(),
            BarTab::Assembly => words::ASSEMBLY.text(),
            BarTab::DrawingViews => words::VIEWS.text(),
            BarTab::DrawingAnnotate | BarTab::TemplateAnnotate => words::ANNOTATE.text(),
            BarTab::DrawingSheet | BarTab::TemplateSheet => words::SHEET.text(),
            BarTab::Script => words::SCRIPT.text(),
            // the user named it: `BarArrangement::name`
            BarTab::Own(_) => "",
        }
    }

    pub fn of_drawing(tab: DrawingTab) -> BarTab {
        match tab {
            DrawingTab::Views => BarTab::DrawingViews,
            DrawingTab::Annotate => BarTab::DrawingAnnotate,
            DrawingTab::Sheet => BarTab::DrawingSheet,
            DrawingTab::View => BarTab::DrawingView,
        }
    }

    /// A sheet template's own tab's: no Views (it has no model).
    pub fn of_template(tab: DrawingTab) -> BarTab {
        match tab {
            DrawingTab::Views | DrawingTab::Annotate => BarTab::TemplateAnnotate,
            DrawingTab::Sheet => BarTab::TemplateSheet,
            DrawingTab::View => BarTab::DrawingView,
        }
    }
}

/// One place in a tab's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Button {
        command: &'static str,
        size: Size,
    },
    Separator,
    /// The name of the group it starts: first in the layout, or straight
    /// after a separator. Shown under the group's buttons.
    Heading(&'static str),
}

/// The sizes the user picked: tab id, then command, then size. Kept in
/// Settings; a tab without an entry is as the app lays it out.
pub type Sizes = BTreeMap<String, BTreeMap<String, Size>>;

/// The app's layout of each tab: the frequently used tools large, the rest small, in groups each
/// named under it. The part's groups follow this order: what makes a body, what changes its edges
/// and faces, patterns, what works on whole bodies, reference geometry (the words are the app's).
/// Every tab has headings, so the bar keeps its height from tab to tab (72 with them, 58 without).
/// A heading stays 10 px at every density while cells scale, so it fits its group at Compact: a
/// group of one column of small buttons (25 px there) has a word of four letters at most. The
/// Sketch tab lists what it offers in a sketch and outside one; each shows what applies.
pub fn default_layout(tab: BarTab) -> Vec<Entry> {
    use Size::{Large as L, Small as S};
    let b = |command, size| Entry::Button { command, size };
    let sep = Entry::Separator;
    let h = Entry::Heading;
    match tab {
        BarTab::Script => vec![
            h(words::RUN.text()),
            b("algo.run", L),
            b("algo.stop", L),
            sep,
            h(words::BUILD.text()),
            b("algo.build_to_here", L),
            b("algo.build_all", L),
            sep,
            h(words::FILE.text()),
            b("algo.reload_file", S),
        ],
        BarTab::Solids => vec![
            h(words::CREATE.text()),
            b("feature.extrude", L),
            b("feature.cut", L),
            b("feature.revolve", L),
            b("feature.sweep", S),
            b("feature.loft", S),
            sep,
            h(words::MODIFY.text()),
            b("feature.fillet", L),
            b("feature.shell", S),
            b("feature.draft", S),
            b("feature.hole", L),
            sep,
            h(words::PATTERN.text()),
            b("feature.linear_pattern", L),
            b("feature.circular_pattern", S),
            b("feature.mirror", S),
            sep,
            h(words::BODIES.text()),
            b("feature.combine", S),
            b("feature.cut_bodies", S),
            b("feature.move_bodies", S),
            b("feature.scale", S),
            sep,
            h(words::REFERENCE.text()),
            b("feature.plane", L),
            b("feature.axis", S),
            b("feature.point", S),
            b("ref_image.new", L),
            sep,
            h(words::PART.text()),
            b("edit.rebuild", S),
            b("drawing.new_from_part", S),
            b("file.export_part", S),
            b("feature.import", S),
        ],
        BarTab::Surfaces => vec![
            h(words::CREATE.text()),
            b("feature.surface_extrude", L),
            b("feature.surface_revolve", S),
            b("feature.surface_sweep", S),
            b("feature.loft", L),
            sep,
            h(words::FILL.text()),
            b("feature.boundary", L),
            b("feature.velar", L),
            sep,
            h(words::BODIES.text()),
            b("feature.knit", L),
            b("feature.cut_bodies", L),
            b("feature.scale", S),
            sep,
            h(words::MODIFY.text()),
            b("feature.thicken", L),
            b("feature.offset_surface", L),
            b("feature.extend_surface", S),
            b("feature.delete_face", S),
            b("feature.repair_surface", S),
            b("feature.split_surface", S),
            sep,
            h(words::CURVES.text()),
            b("sketch.new_3d", L),
            b("feature.projected_curve", S),
            sep,
            h(words::REFERENCE.text()),
            b("feature.plane", L),
        ],
        BarTab::SheetMetal => vec![
            h(words::FLANGES.text()),
            b("feature.base_flange", L),
            b("feature.edge_flange", L),
            b("feature.hem", L),
            b("feature.tab", L),
            sep,
            h(words::BENDS.text()),
            b("feature.sketched_bend", L),
            b("feature.jog", L),
            sep,
            h(words::CUTS_AND_CORNERS.text()),
            b("feature.normal_cut", L),
            b("feature.break_corner", L),
            b("feature.closed_corner", L),
            b("feature.corner_relief", L),
            b("feature.bend_notch", L),
            sep,
            h(words::MANUFACTURE.text()),
            b("view.toggle_flat_pattern", L),
            b("evaluate.bends", L),
            b("evaluate.sheet_checks", L),
        ],
        BarTab::Sketch => vec![
            // outside a sketch
            h(words::START.text()),
            b("sketch.new_3d", L),
            b("sketch.edit", L),
            sep,
            // in one
            h(words::REFERENCE.text()),
            b("sketch.construction", L),
            b("sketch.project", L),
            b("sketch.intersection_curve", S),
            sep,
            h(words::TRANSFORM.text()),
            b("sketch.move", S),
            b("sketch.copy", S),
            b("sketch.rotate", S),
            b("sketch.scale", S),
            b("sketch.linear_pattern", S),
            b("sketch.circular_pattern", S),
            sep,
            h(words::SPLINES.text()),
            b("sketch.show_control_points", S),
            b("sketch.insert_control_point", S),
            b("sketch.raise_degree", S),
            b("sketch.lower_degree", S),
            sep,
            // both; the comb with them, which also makes the group wide
            // enough for its heading at Compact density
            h(words::CHECK.text()),
            b("sketch.curvature_comb", S),
            b("sketch.check", S),
            b("sketch.find_intersections", S),
            sep,
            h(words::ENTITIES.text()),
            b("sketch.insert_entity", L),
            sep,
            h(words::VIEW.text()),
            b("view.normal_to", S),
            b("view.toggle_grid", S),
        ],
        BarTab::View => vec![
            h(words::ZOOM.text()),
            b("view.fit", L),
            sep,
            h(words::ORIENTATION.text()),
            b("view.isometric", L),
            b("view.front", S),
            b("view.top", S),
            b("view.right", S),
            b("view.normal_to", S),
            sep,
            h(words::DISPLAY.text()),
            b("view.toggle_references", S),
            b("view.toggle_planes", S),
            b("view.toggle_edges", S),
            b("view.toggle_sketches", S),
            b("view.toggle_perspective", S),
            b("view.toggle_shadows", S),
            b("view.toggle_occlusion", S),
        ],
        BarTab::Evaluate => vec![
            h(words::MEASURE.text()),
            b("evaluate.measure", L),
            b("evaluate.mass_properties", L),
            sep,
            h(words::INSPECT.text()),
            b("evaluate.section_view", L),
            b("evaluate.wireframe", L),
            b("evaluate.draft_analysis", L),
            b("evaluate.interference", L),
            sep,
            h(words::PERFORMANCE.text()),
            b("evaluate.part_performance", L),
        ],
        BarTab::AssemblyEvaluate => vec![
            // its components' faces, edges and vertices
            h(words::MEASURE.text()),
            b("evaluate.measure", L),
            b("evaluate.mass_properties", L),
            sep,
            h(words::INSPECT.text()),
            b("evaluate.section_view", L),
            b("evaluate.wireframe", L),
            b("evaluate.interference", L),
            sep,
            h(words::PERFORMANCE.text()),
            b("evaluate.part_performance", L),
        ],
        BarTab::Assembly => vec![
            h(words::ASSEMBLE.text()),
            b("assembly.insert", L),
            b("assembly.mate", L),
            b("assembly.linear_pattern", S),
            b("assembly.circular_pattern", S),
            b("assembly.new_part", S),
            sep,
            h(words::POSITION.text()),
            b("assembly.move_component", L),
            b("assembly.rotate_component", L),
            sep,
            h(words::COMPONENTS.text()),
            b("assembly.fix", S),
            b("assembly.float", S),
            b("assembly.hide", S),
            b("assembly.isolate", S),
            b("assembly.open_part", S),
            b("assembly.make_sub_assembly", S),
            b("assembly.dissolve_sub_assembly", S),
            sep,
            h(words::EXPLODED.text()),
            b("assembly.exploded_view", L),
            b("assembly.auto_explode", S),
            b("assembly.collapse", S),
            sep,
            h(words::FILE.text()),
            b("drawing.new_from_part", S),
            b("file.export_assembly", S),
        ],
        BarTab::DrawingViews => vec![
            h(words::PLACE.text()),
            b("drawing.standard_3_view", L),
            b("drawing.projected_view", L),
            b("drawing.flat_view", L),
            sep,
            h(words::SECTION_AND_DETAIL.text()),
            b("drawing.section_view", L),
            b("drawing.detail_view", L),
            b("drawing.break", S),
        ],
        BarTab::DrawingAnnotate => vec![
            h(words::DIMENSION.text()),
            b("annotate.radius", S),
            b("annotate.diameter", S),
            b("annotate.angle", S),
            sep,
            h(words::NOTES.text()),
            b("annotate.note", L),
            b("annotate.hole_callout", L),
            b("annotate.balloon", L),
            b("annotate.auto_balloon", L),
            sep,
            h(words::MARKS.text()),
            b("annotate.centre_mark", S),
            b("annotate.centreline", S),
            b("annotate.intersection", S),
            sep,
            h(words::SYMBOLS.text()),
            b("annotate.geometric_tolerance", L),
            b("annotate.datum_feature", L),
            b("annotate.weld_symbol", L),
            b("annotate.surface_finish", L),
            sep,
            h(words::TABLES.text()),
            b("annotate.bom", L),
            b("annotate.bend_table", L),
            sep,
            h(words::REVISIONS.text()),
            b("annotate.new_revision", L),
            b("annotate.revision_table", L),
            b("annotate.revision_cloud", S),
            b("annotate.revision_mark", S),
        ],
        BarTab::DrawingSheet => vec![
            h(words::SETUP.text()),
            b("sheet.template", L),
            b("sheet.properties", L),
            b("drawing.properties", L),
            sep,
            h(words::OUTPUT.text()),
            b("file.export_drawing", L),
            b("file.print", L),
            b("file.print_sheet", S),
        ],
        BarTab::DrawingView => vec![
            h(words::DISPLAY.text()),
            b("drawing.toggle_hidden_lines", L),
            b("drawing.toggle_tangent_edges", L),
        ],
        BarTab::TemplateAnnotate => vec![
            h(words::INSERT.text()),
            b("annotate.note", L),
            b("template.picture", L),
            b("template.symbol", L),
        ],
        BarTab::TemplateSheet => vec![
            h(words::SETUP.text()),
            b("sheet.properties", L),
            b("template.properties", L),
            b("drawing.properties", L),
        ],
        // the user's own start empty
        BarTab::Own(_) => Vec::new(),
    }
}

/// A tab's layout with the user's sizes over the app's.
pub fn layout(tab: BarTab, sizes: &Sizes) -> Vec<Entry> {
    let mine = sizes.get(&*tab.id());
    default_layout(tab)
        .into_iter()
        .map(|e| match (e, mine) {
            (Entry::Button { command, size }, Some(mine)) => Entry::Button {
                command,
                size: mine.get(command).copied().unwrap_or(size),
            },
            (e, _) => e,
        })
        .collect()
}

/// A command's size on a tab, or `None` when the tab has no such button.
pub fn size_of(tab: BarTab, command: &str, sizes: &Sizes) -> Option<Size> {
    let command = slot(command);
    layout(tab, sizes).into_iter().find_map(|e| match e {
        Entry::Button { command: c, size } if c == command => Some(size),
        _ => None,
    })
}

/// The layout's name for a button whose command changes with the state:
/// Isolate turns into Exit Isolate in place.
fn slot(command: &str) -> &str {
    match command {
        "assembly.exit_isolate" => "assembly.isolate",
        c => c,
    }
}

/// A button as the bar shows it: built from the state, laid out here.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Button {
        command: &'static str,
        icon: &'static str,
        label: &'static str,
        active: bool,
        primary: bool,
        disabled: bool,
        /// Shown in the tooltip after the title.
        note: Option<String>,
        /// Set by [`arrange`] from the tab's layout.
        size: Size,
    },
    Separator,
}

impl Item {
    pub fn command(&self) -> Option<&'static str> {
        match self {
            Item::Button { command, .. } => Some(command),
            Item::Separator => None,
        }
    }

    fn size(&self) -> Size {
        match self {
            Item::Button { size, .. } => *size,
            Item::Separator => Size::Large,
        }
    }
}

/// What a tab offers now (`offered`, separators ignored) in its layout's
/// order and sizes. A button the layout does not know goes at the end, in
/// a group of its own, large; a divider never leads, trails or doubles.
pub fn arrange(tab: BarTab, offered: Vec<Item>, sizes: &Sizes) -> Vec<Item> {
    let mut pool: Vec<Option<Item>> = offered
        .into_iter()
        .filter(|i| *i != Item::Separator)
        .map(Some)
        .collect();
    let mut out = Vec::new();
    for entry in layout(tab, sizes) {
        match entry {
            Entry::Separator => out.push(Item::Separator),
            Entry::Heading(_) => {}
            Entry::Button { command, size } => {
                let found = pool
                    .iter_mut()
                    .find(|i| i.as_ref().and_then(Item::command).map(slot) == Some(command));
                if let Some(mut item) = found.and_then(Option::take) {
                    if let Item::Button { size: s, .. } = &mut item {
                        *s = size;
                    }
                    out.push(item);
                }
            }
        }
    }
    let strays: Vec<Item> = pool
        .into_iter()
        .flatten()
        .map(|mut i| {
            if let Item::Button { size, .. } = &mut i {
                *size = Size::Large;
            }
            i
        })
        .collect();
    if !strays.is_empty() {
        out.push(Item::Separator);
        out.extend(strays);
    }
    let mut tidy: Vec<Item> = Vec::with_capacity(out.len());
    for item in out {
        if item == Item::Separator && tidy.last().is_none_or(|l| *l == Item::Separator) {
            continue;
        }
        tidy.push(item);
    }
    if tidy.last() == Some(&Item::Separator) {
        tidy.pop();
    }
    tidy
}

// ------------------------------------------------------------------ grid

/// The grid's measures, logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// A cell: a small button's size.
    pub cell_w: f32,
    pub cell_h: f32,
    /// Between columns.
    pub gap: f32,
    /// A divider between groups, its margins included.
    pub divider: f32,
    /// Kept for More when something does not fit.
    pub more: f32,
    /// A large button's label keeps this much room on either side.
    pub pad: f32,
}

impl Metrics {
    /// At Regular density.
    pub fn regular() -> Metrics {
        Metrics::scaled(1.0)
    }

    /// As Settings' Density has it now (cells scale; label text does not).
    pub fn current() -> Metrics {
        Metrics::scaled(crate::kit::density_factor())
    }

    fn scaled(k: f32) -> Metrics {
        let d = |v: f32| (v * k * 2.).round() / 2.;
        Metrics {
            cell_w: d(30.),
            cell_h: d(24.),
            gap: d(1.),
            divider: d(13.),
            more: d(60.),
            pad: 3.,
        }
    }

    /// A large button spanning `span` columns.
    pub fn width_of(&self, span: usize) -> f32 {
        span as f32 * self.cell_w + span.saturating_sub(1) as f32 * self.gap
    }

    /// `rows` rows high: a large button is two, a small one one, with the
    /// gap between rows as between columns, so two lit small buttons one
    /// over the other read as two.
    pub fn height_of(&self, rows: usize) -> f32 {
        rows as f32 * self.cell_h + rows.saturating_sub(1) as f32 * self.gap
    }
}

/// IBM Plex Sans Regular's advances (per mille of the em) for ASCII
/// space to tilde, read from the font the app ships: labels are
/// measured, not guessed, so a large button is as wide as its label needs.
const ADVANCE: [u16; 95] = [
    236, 284, 419, 713, 598, 927, 694, 242, 335, 335, 450, 600, 272, 399, 272, 383, 600, 600, 600,
    600, 600, 600, 600, 600, 600, 600, 292, 292, 600, 600, 600, 477, 891, 641, 653, 621, 671, 583,
    559, 695, 707, 400, 510, 634, 501, 812, 707, 708, 606, 708, 640, 581, 572, 678, 609, 891, 613,
    593, 580, 317, 383, 317, 600, 565, 600, 534, 580, 503, 580, 549, 324, 528, 568, 250, 250, 527,
    272, 873, 568, 560, 580, 580, 367, 487, 351, 568, 492, 768, 507, 499, 464, 343, 314, 343, 600,
];

/// A large button's label size, px.
pub const LABEL_SIZE: f32 = 10.5;

/// How wide `label` is at the bar's label size, px.
pub fn label_width(label: &str) -> f32 {
    let em: u32 = label
        .chars()
        .map(|c| {
            let i = c as u32;
            if (32..127).contains(&i) {
                ADVANCE[(i - 32) as usize] as u32
            } else {
                600
            }
        })
        .sum();
    em as f32 / 1000. * LABEL_SIZE
}

/// How many columns a large button takes: two, or more for a long label.
pub fn span(label: &str, m: &Metrics) -> usize {
    let need = label_width(label) + 2. * m.pad;
    let mut span = 2;
    while m.width_of(span) < need {
        span += 1;
    }
    span
}

/// A column of the grid: indices into the items laid out.
#[derive(Clone, Debug, PartialEq)]
pub enum Column {
    /// A large button, two cells high, `span` wide.
    Large { item: usize, span: usize },
    /// One or two small buttons, top first.
    Small(Vec<usize>),
    /// Between groups.
    Divider,
}

impl Column {
    /// Its width on the bar, gaps not included.
    pub fn width(&self, m: &Metrics) -> f32 {
        match self {
            Column::Large { span, .. } => m.width_of(*span),
            Column::Small(_) => m.cell_w,
            Column::Divider => m.divider,
        }
    }

    fn items(&self) -> usize {
        match self {
            Column::Large { .. } | Column::Divider => 1,
            Column::Small(v) => v.len(),
        }
    }
}

/// Places `items` on the grid, left to right: a large button takes both
/// rows; small ones fill a column's top cell, then its bottom one. A
/// large button or a divider after a lone small one leaves its bottom
/// cell empty.
pub fn columns(items: &[Item], m: &Metrics) -> Vec<Column> {
    let mut out: Vec<Column> = Vec::new();
    let mut open = false; // the last column holds one small button
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Separator => {
                out.push(Column::Divider);
                open = false;
            }
            Item::Button { label, .. } if item.size() == Size::Large => {
                out.push(Column::Large {
                    item: i,
                    span: span(label, m),
                });
                open = false;
            }
            Item::Button { .. } => {
                if open && let Some(Column::Small(v)) = out.last_mut() {
                    v.push(i);
                    open = false;
                } else {
                    out.push(Column::Small(vec![i]));
                    open = true;
                }
            }
        }
    }
    out
}

/// Where a button sits on the grid, in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub col: usize,
    pub row: usize,
    pub cols: usize,
    pub rows: usize,
}

/// Each item's cell (`None` for a divider), columns counted without
/// dividers.
pub fn cells(items: &[Item], m: &Metrics) -> Vec<Option<Cell>> {
    let mut out = vec![None; items.len()];
    let mut col = 0;
    for c in columns(items, m) {
        match c {
            Column::Large { item, span } => {
                out[item] = Some(Cell {
                    col,
                    row: 0,
                    cols: span,
                    rows: 2,
                });
                col += span;
            }
            Column::Small(v) => {
                for (row, item) in v.into_iter().enumerate() {
                    out[item] = Some(Cell {
                        col,
                        row,
                        cols: 1,
                        rows: 1,
                    });
                }
                col += 1;
            }
            Column::Divider => {}
        }
    }
    out
}

/// The tools' width on the bar, gaps included.
pub fn width(items: &[Item], m: &Metrics) -> f32 {
    columns(items, m).iter().map(|c| c.width(m) + m.gap).sum()
}

/// How many of `items` fit in `room` after `tray` (the bar's other contents), More's own width kept
/// when some do not: whole columns, so two small buttons stacked go together, and a trailing
/// divider goes too.
pub fn fitting(items: &[Item], tray: f32, room: f32, m: &Metrics) -> usize {
    let cols = columns(items, m);
    let all: f32 = cols.iter().map(|c| c.width(m) + m.gap).sum();
    if tray + all <= room {
        return items.len();
    }
    let mut used = tray + m.more;
    let mut kept: Vec<&Column> = Vec::new();
    for c in &cols {
        let w = c.width(m) + m.gap;
        if used + w > room {
            break;
        }
        used += w;
        kept.push(c);
    }
    while kept.last() == Some(&&Column::Divider) {
        kept.pop();
    }
    kept.iter().map(|c| c.items()).sum()
}

// ------------------------------------------------------------- commands

impl AppState {
    /// The tab whose tools the bar shows, if it shows any: one of the
    /// user's own while it shows, else Volastra's the moment
    /// asks for, or the row's first shown when the user hid that one (a
    /// sketch open keeps Sketch).
    pub fn bar_tab(&self) -> Option<BarTab> {
        if let Some(own) = self.own_bar_tab() {
            return Some(own);
        }
        let stock = self.stock_bar_tab()?;
        let Some(row) = self.bar_row() else {
            return Some(stock);
        };
        let in_sketch =
            stock == BarTab::Sketch && self.active().is_some_and(|d| d.session().is_some());
        if self.bar_arrangement().is_hidden(row, stock) && !in_sketch {
            return Some(self.bar_row_tabs().first().copied().unwrap_or(stock));
        }
        Some(stock)
    }

    /// Volastra's tab the moment asks for.
    fn stock_bar_tab(&self) -> Option<BarTab> {
        if let Some(e) = self.drawing() {
            return Some(if e.is_template_doc() {
                BarTab::of_template(self.drawing_tab)
            } else {
                BarTab::of_drawing(self.drawing_tab)
            });
        }
        let d = self.active()?;
        // an algorithmic part's tabs: Script, View, Evaluate
        if d.state.algo.is_some() {
            return Some(match self.command_tab {
                CommandTab::View => BarTab::View,
                CommandTab::Evaluate => BarTab::Evaluate,
                _ => BarTab::Script,
            });
        }
        if d.assembly.is_some() && self.command_tab != CommandTab::View {
            return Some(match self.command_tab {
                CommandTab::Evaluate => BarTab::AssemblyEvaluate,
                _ => BarTab::Assembly,
            });
        }
        // Freeform has no Sketch or Sheet Metal tab: its first
        let free = d.is_free();
        Some(match self.command_tab {
            CommandTab::SheetMetal | CommandTab::Sketch if free => BarTab::Solids,
            // a part shown after an assembly: its first tab
            CommandTab::Solids | CommandTab::Assembly | CommandTab::Script => BarTab::Solids,
            CommandTab::Surfaces => BarTab::Surfaces,
            CommandTab::SheetMetal => BarTab::SheetMetal,
            CommandTab::Sketch => BarTab::Sketch,
            CommandTab::View => BarTab::View,
            CommandTab::Evaluate => BarTab::Evaluate,
        })
    }

    /// The tab named in `args` ("tab"), else the one showing.
    fn bar_tab_of(&self, args: &Value) -> Result<BarTab, cad_words::Text> {
        match args.get("tab").and_then(Value::as_str) {
            Some(id) => BarTab::from_id(id).ok_or_else(|| words::no_command_bar_tab_id(&id)),
            None => self
                .bar_tab()
                .ok_or_else(|| words::NO_COMMAND_BAR_SHOWS_JUST_NOW.into()),
        }
    }

    /// `command_bar.*`; `None` when `id` is not one.
    ///
    /// `command_bar.large_button` and `command_bar.small_button`:
    /// `{"tab": "solids", "command": "feature.shell"}` sizes that button
    /// (the tab defaults to the one showing); without a command the bar
    /// waits for a click on one. `command_bar.reset_tab`: `{"tab": ...}`
    /// back to the app's layout.
    pub(crate) fn bar_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if let Some(r) = self.bar_custom_command(id, args) {
            return Some(r);
        }
        let size = match id {
            // `{"tab": id}`: the tab shows
            "command_bar.tab" => {
                let tab = match self.bar_tab_of(args) {
                    Ok(tab) => tab,
                    Err(e) => return Some(Err(e.into())),
                };
                // one of the user's own shows over Volastra's; a click on
                // one of Volastra's shows it
                self.bar_own_tab = match tab {
                    BarTab::Own(n) => Some(n),
                    _ => None,
                };
                // a tab shown while customising starts at its start
                if let Some(s) = &mut self.bar_custom {
                    s.scroll = 0.;
                }
                match tab {
                    BarTab::Own(_) => {}
                    BarTab::Solids => self.command_tab = CommandTab::Solids,
                    BarTab::Surfaces => self.command_tab = CommandTab::Surfaces,
                    BarTab::SheetMetal => self.command_tab = CommandTab::SheetMetal,
                    BarTab::Sketch => self.command_tab = CommandTab::Sketch,
                    BarTab::View => self.command_tab = CommandTab::View,
                    BarTab::Evaluate | BarTab::AssemblyEvaluate => {
                        self.command_tab = CommandTab::Evaluate
                    }
                    BarTab::Assembly => self.command_tab = CommandTab::Assembly,
                    BarTab::Script => self.command_tab = CommandTab::Script,
                    BarTab::DrawingViews => self.drawing_tab = DrawingTab::Views,
                    BarTab::DrawingAnnotate => self.drawing_tab = DrawingTab::Annotate,
                    BarTab::DrawingSheet => self.drawing_tab = DrawingTab::Sheet,
                    BarTab::DrawingView => self.drawing_tab = DrawingTab::View,
                    BarTab::TemplateAnnotate => self.drawing_tab = DrawingTab::Annotate,
                    BarTab::TemplateSheet => self.drawing_tab = DrawingTab::Sheet,
                }
                return Some(Ok(()));
            }
            // `{"open": bool}`, or the other way: More's list
            "command_bar.more" => {
                let open = args.get("open").and_then(Value::as_bool);
                // a part's pane keeps it, a drawing's drop-down
                crate::command_bar::set_more_open(self, open);
                return Some(Ok(()));
            }
            "command_bar.large_button" => Size::Large,
            "command_bar.small_button" => Size::Small,
            // asks first: the tab's arrangement and sizes go
            "command_bar.reset_tab" => return Some(self.bar_reset_tab(args)),
            _ => return None,
        };
        let tab = match self.bar_tab_of(args) {
            Ok(tab) => tab,
            Err(e) => return Some(Err(e.into())),
        };
        let Some(command) = args.get("command").and_then(Value::as_str) else {
            // from the palette: the next click on a button says which
            self.bar_pick = Some(size);
            return Some(Ok(()));
        };
        let command = slot(command);
        // a tab arranged by the user keeps its sizes in its arrangement; one not, in Settings, as before
        let arranged = matches!(tab, BarTab::Own(_))
            || self.bar_custom.is_some()
            || self.bar_arrangement().tabs.contains_key(&*tab.id())
            // a button Volastra's layout does not list (an extension's):
            // its size goes into an arrangement of the tab
            || size_of(tab, command, &self.settings.command_bar).is_none();
        if arranged {
            let mut l = self.custom_layout(tab);
            let Some((g, i)) = l.find(command) else {
                return Some(Err(words::command_is_not_on_the_tab(
                    &command,
                    &self.bar_tab_name(tab),
                )));
            };
            l.groups[g].buttons[i].size = size;
            self.bar_pick = None;
            self.put_tab_layout(tab, l);
            return Some(Ok(()));
        }
        if size_of(tab, command, &self.settings.command_bar).is_none() {
            return Some(Err(words::command_is_not_on_the_name(
                &command,
                &tab.name(),
            )));
        }
        self.bar_pick = None;
        self.settings
            .command_bar
            .entry(tab.id().into_owned())
            .or_default()
            .insert(slot(command).to_owned(), size);
        self.save_settings();
        Some(Ok(()))
    }

    /// A click on a bar button: its command, or, while the bar waits for
    /// a pick, the size it waits to give.
    pub fn bar_click(&mut self, tab: BarTab, command: &'static str) {
        match self.bar_pick {
            Some(size) => self.run(
                size.command(),
                serde_json::json!({ "tab": tab.id(), "command": command }),
            ),
            None => self.run(command, Value::Null),
        }
    }

    /// A right-click on a bar button: its menu at `at` (window pixels).
    pub fn open_bar_menu(&mut self, tab: BarTab, command: &str, at: (f32, f32)) {
        let Some(size) = self.custom_layout(tab).size_of(slot(command)) else {
            return;
        };
        self.bar_pick = None;
        let entries = crate::menus::bar_button(tab, slot(command), size, self.bar_custom.is_some());
        self.menu = Some(crate::menus::OpenMenu::new(at, entries));
    }

    /// The bar button whose right-click menu is open, if one's is.
    pub fn bar_menu_button(&self) -> Option<(BarTab, &str)> {
        let menu = self.menu.as_ref()?;
        match menu.entries.first() {
            Some(crate::menus::MenuEntry::Item(crate::menus::MenuItem {
                command: Some((id, args)),
                ..
            })) if *id == Size::Large.command() => Some((
                BarTab::from_id(args.get("tab")?.as_str()?)?,
                args.get("command")?.as_str()?,
            )),
            _ => None,
        }
    }

    /// Esc while the bar waits for a click. Returns whether it waited.
    pub fn cancel_bar_pick(&mut self) -> bool {
        self.bar_pick.take().is_some()
    }

    /// The status bar's hint while the bar waits for a click.
    pub(crate) fn bar_pick_hint(&self) -> Option<String> {
        self.bar_pick
            .map(|size| words::title_click_a_button_in_the(&size.title()).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;
    use serde_json::json;

    fn button(command: &'static str, label: &'static str, size: Size) -> Item {
        Item::Button {
            command,
            icon: "x",
            label,
            active: false,
            primary: false,
            disabled: false,
            note: None,
            size,
        }
    }

    fn state() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        // the blank part
        s.settle();
        s
    }

    #[test]
    fn labels_are_measured_from_the_font() {
        // as the bar draws them (Intersect 44 px)
        assert!((label_width("Intersect") - 43.3).abs() < 0.1);
        assert!(label_width("Drawing Props") > label_width("Mass Props"));
        let m = Metrics::regular();
        assert_eq!(span("Extrude", &m), 2);
        assert_eq!(span("Mass Props", &m), 2);
        assert_eq!(span("Drawing Props", &m), 3, "a long label takes a third");
        assert_eq!(m.width_of(2), 61.);
    }

    #[test]
    fn small_buttons_stack_two_to_a_column() {
        use Size::*;
        let m = Metrics::regular();
        let items = vec![
            button("a", "Extrude", Large),
            button("b", "B", Small),
            button("c", "C", Small),
            button("d", "D", Small),
            button("e", "Drawing Props", Large),
            Item::Separator,
            button("f", "F", Small),
            button("g", "G", Small),
        ];
        let cell = |col, row, cols, rows| {
            Some(Cell {
                col,
                row,
                cols,
                rows,
            })
        };
        assert_eq!(
            cells(&items, &m),
            vec![
                cell(0, 0, 2, 2),
                cell(2, 0, 1, 1),
                cell(2, 1, 1, 1),
                // a lone small one leaves its bottom cell empty
                cell(3, 0, 1, 1),
                cell(4, 0, 3, 2),
                None,
                cell(7, 0, 1, 1),
                cell(7, 1, 1, 1),
            ]
        );
        assert_eq!(
            columns(&items, &m),
            vec![
                Column::Large { item: 0, span: 2 },
                Column::Small(vec![1, 2]),
                Column::Small(vec![3]),
                Column::Large { item: 4, span: 3 },
                Column::Divider,
                Column::Small(vec![6, 7]),
            ]
        );
        // four small buttons take one large one's room
        let four: Vec<Item> = (0..4).map(|_| button("s", "S", Small)).collect();
        let one = vec![button("l", "Large", Large)];
        assert_eq!(width(&four, &m), width(&one, &m));
        assert_eq!(2. * m.height_of(1) + m.gap, m.height_of(2));
    }

    #[test]
    fn fitting_keeps_whole_columns_with_mixed_sizes() {
        use Size::*;
        let m = Metrics::regular();
        let items = vec![
            button("a", "Extrude", Large),
            button("b", "B", Small),
            button("c", "C", Small),
            Item::Separator,
            button("d", "D", Small),
            button("e", "E", Small),
            button("f", "Fillet", Large),
        ];
        let all = width(&items, &m);
        assert_eq!(fitting(&items, 100., 100. + all, &m), items.len());
        // room for the large one and the first column of two: both small
        // ones go together, and the divider after them does not stay
        let room = 100. + m.more + (61. + 1.) + (30. + 1.) + 5.;
        assert_eq!(fitting(&items, 100., room, &m), 3);
        // one pixel short of the second column: the large one alone
        assert_eq!(fitting(&items, 100., room - 6., &m), 1);
        assert_eq!(fitting(&items, 100., 120., &m), 0);
        // more room never fits fewer
        let mut last = 0;
        for r in (100..1000).step_by(7) {
            let n = fitting(&items, 100., r as f32, &m);
            assert!(n >= last, "{r}: {n} < {last}");
            assert_ne!(items.get(n.wrapping_sub(1)), Some(&Item::Separator));
            last = n;
        }
    }

    #[test]
    fn arrange_follows_the_layout_and_tidies_dividers() {
        let mut sizes = Sizes::new();
        sizes
            .entry("sketch".into())
            .or_default()
            .insert("sketch.check".into(), Size::Large);
        // outside a sketch the Sketch tab offers Edit, Check and Intersect
        let offered = vec![
            button("sketch.find_intersections", "Intersect", Size::Large),
            Item::Separator,
            button("sketch.check", "Check", Size::Large),
            button("sketch.edit", "Edit", Size::Large),
            button("debug.new_thing", "New", Size::Small),
        ];
        let got = arrange(BarTab::Sketch, offered, &sizes);
        let shape: Vec<(Option<&str>, Size)> =
            got.iter().map(|i| (i.command(), i.size())).collect();
        assert_eq!(
            shape,
            [
                (Some("sketch.edit"), Size::Large),
                (None, Size::Large),
                (Some("sketch.check"), Size::Large),
                (Some("sketch.find_intersections"), Size::Small),
                (None, Size::Large),
                // what the layout does not know: at the end, large
                (Some("debug.new_thing"), Size::Large),
            ]
        );
    }

    /// A small button is known by its icon alone: no other button on its
    /// tab may have the same one.
    fn small_icons_are_their_own(tab: BarTab, items: &[Item]) {
        for i in items {
            if let Item::Button {
                command,
                icon,
                size: Size::Small,
                ..
            } = i
            {
                let twins: Vec<_> = items
                    .iter()
                    .filter(|o| {
                        matches!(o, Item::Button { icon: oi, command: oc, .. }
                            if oi == icon && oc != command)
                    })
                    .collect();
                assert!(
                    twins.is_empty(),
                    "{command} is small on {tab:?} with the icon of {twins:?}"
                );
            }
        }
    }

    #[test]
    fn every_tab_lays_out_what_it_offers() {
        // the layouts and the bars' own lists cannot drift apart: what
        // each tab offers, in and out of a sketch, in an assembly and in
        // a drawing, is in its layout, and nothing is laid out twice
        use crate::command_bar::items;
        let mut s = state();
        let mut seen: BTreeMap<BarTab, Vec<&str>> = BTreeMap::new();
        let mut look = |s: &AppState| {
            let tab = s.bar_tab().unwrap();
            let shown = items(s);
            assert!(!shown.is_empty(), "{tab:?} shows nothing");
            small_icons_are_their_own(tab, &shown);
            for i in shown {
                // an extension's tools are its own: `arrange` puts them
                // last, in a group of their own
                let from_extension =
                    |c: &str| s.extensions.openers.iter().any(|(id, _, _)| *id == c);
                if let Some(c) = i.command().filter(|c| !from_extension(c)) {
                    assert!(
                        size_of(tab, c, &Sizes::new()).is_some(),
                        "{c} is offered on {tab:?} but not in its layout"
                    );
                    seen.entry(tab).or_default().push(slot(c));
                }
            }
        };
        let part_tabs = [
            CommandTab::Solids,
            CommandTab::Surfaces,
            CommandTab::SheetMetal,
            CommandTab::Sketch,
            CommandTab::View,
            CommandTab::Evaluate,
        ];
        for tab in part_tabs {
            s.command_tab = tab;
            look(&s);
        }
        s.run("selection.set", json!({ "object": "XY_Plane" }));
        s.run("sketch.new", Value::Null);
        s.settle();
        assert!(s.active().unwrap().session().is_some(), "in a sketch");
        s.command_tab = CommandTab::Sketch;
        look(&s);
        s.run("sketch.discard", Value::Null);
        s.settle();
        s.run("file.new_assembly", Value::Null);
        s.settle();
        assert_eq!(s.bar_tab(), Some(BarTab::Assembly));
        look(&s);
        // every command of the Sketch tab shows in one mode or the other,
        // and every one of the Assembly tab's
        for tab in [BarTab::Sketch, BarTab::Assembly, BarTab::Solids] {
            for e in default_layout(tab) {
                if let Entry::Button { command, .. } = e {
                    assert!(
                        seen[&tab].contains(&command),
                        "{command} is laid out on {tab:?} but never offered"
                    );
                }
            }
        }
        for (tab, template) in [
            (DrawingTab::Views, false),
            (DrawingTab::Annotate, false),
            (DrawingTab::Sheet, false),
            (DrawingTab::View, false),
            // a sheet template's own tab's
            (DrawingTab::Annotate, true),
            (DrawingTab::Sheet, true),
        ] {
            let bar = if template {
                BarTab::of_template(tab)
            } else {
                BarTab::of_drawing(tab)
            };
            let (_, _, _, offered) = crate::drawing_panels::tab_items(tab, template);
            let shown = arrange(
                bar,
                offered
                    .iter()
                    .flatten()
                    .map(|&(command, icon, label)| Item::Button {
                        command,
                        icon,
                        label,
                        active: false,
                        primary: false,
                        disabled: false,
                        note: None,
                        size: Size::Large,
                    })
                    .collect(),
                &Sizes::new(),
            );
            small_icons_are_their_own(bar, &shown);
            let offered: Vec<&str> = offered.into_iter().flatten().map(|b| b.0).collect();
            let laid: Vec<&str> = default_layout(bar)
                .into_iter()
                .filter_map(|e| match e {
                    Entry::Button { command, .. } => Some(command),
                    Entry::Separator | Entry::Heading(_) => None,
                })
                .collect();
            let mut a = offered.clone();
            let mut b = laid.clone();
            a.sort();
            b.sort();
            assert_eq!(a, b, "{bar:?}: the drawing's tools and its layout");
        }
        for tab in BarTab::ALL {
            let layout = default_layout(tab);
            assert_ne!(layout.first(), Some(&Entry::Separator));
            assert_ne!(layout.last(), Some(&Entry::Separator));
            let mut cmds: Vec<&str> = layout
                .iter()
                .filter_map(|e| match e {
                    Entry::Button { command, .. } => Some(*command),
                    _ => None,
                })
                .collect();
            let n = cmds.len();
            cmds.sort();
            cmds.dedup();
            assert_eq!(cmds.len(), n, "{tab:?} lays out a command twice");
            for c in &cmds {
                assert!(s.commands.get(c).is_some(), "{c} is not a command");
            }
            assert_eq!(BarTab::from_id(&tab.id()), Some(tab));
        }
    }

    #[test]
    fn solids_fits_at_1440_with_room_to_spare() {
        // the group stays narrow enough to fit
        let mut s = state();
        s.command_tab = CommandTab::Solids;
        let items = crate::command_bar::items(&s);
        let acts = crate::command_bar::actions(&s);
        let m = Metrics::regular();
        let tray = crate::command_bar::tray_width(&acts);
        // the bar at 1440 wide, the left pane at its default width
        let bar = 1440. - crate::settings::LEFT_PANE.1 - 3. * 6.;
        let room = bar - 20.;
        assert_eq!(fitting(&items, tray, room, &m), items.len());
        assert!(tray + width(&items, &m) < room - 100., "room to spare");
        let large = items
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    Item::Button {
                        size: Size::Large,
                        ..
                    }
                )
            })
            .count();
        assert!((6..=10).contains(&large), "{large} large");
    }

    #[test]
    fn sizes_switch_by_command_and_survive_a_round_trip() {
        let mut s = state();
        s.command_tab = CommandTab::Solids;
        let size = |s: &AppState, c: &str| size_of(BarTab::Solids, c, &s.settings.command_bar);
        assert_eq!(size(&s, "feature.revolve"), Some(Size::Large));
        s.run(
            "command_bar.small_button",
            json!({ "command": "feature.revolve" }),
        );
        assert_eq!(size(&s, "feature.revolve"), Some(Size::Small));
        // per tab: Surfaces' own Plane stays as it was
        s.run(
            "command_bar.large_button",
            json!({ "tab": "surfaces", "command": "feature.plane" }),
        );
        assert_eq!(size(&s, "feature.plane"), Some(Size::Large));
        assert_eq!(
            size_of(BarTab::Surfaces, "feature.plane", &s.settings.command_bar),
            Some(Size::Large)
        );
        s.run(
            "command_bar.small_button",
            json!({ "tab": "surfaces", "command": "feature.plane" }),
        );
        // the bar shows it
        let revolve = crate::command_bar::items(&s)
            .into_iter()
            .find(|i| i.command() == Some("feature.revolve"))
            .unwrap();
        assert_eq!(revolve.size(), Size::Small);
        // Settings keep it, as JSON, and read it back
        let text = serde_json::to_string(&s.settings).unwrap();
        assert!(text.contains(r#""command_bar":{"solids":{"feature.revolve":"small"}"#));
        let back: crate::settings::Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s.settings);
        // a size from a later app reads as large rather than losing
        // every setting
        let later: crate::settings::Settings = serde_json::from_str(
            r#"{"command_bar": {"solids": {"feature.cut": "medium"}}, "theme": "x"}"#,
        )
        .unwrap();
        assert_eq!(later.command_bar["solids"]["feature.cut"], Size::Large);
        assert_eq!(later.theme, "x");
        // a tab reset: the app's again, other tabs untouched
        // Reset Tab Layout… asks first
        s.run("command_bar.reset_tab", json!({ "tab": "solids" }));
        assert_eq!(size(&s, "feature.revolve"), Some(Size::Small));
        s.run(
            "command_bar.reset_tab",
            json!({ "tab": "solids", "confirm": true }),
        );
        assert_eq!(size(&s, "feature.revolve"), Some(Size::Large));
        assert!(s.settings.command_bar.contains_key("surfaces"));
        s.command_tab = CommandTab::Surfaces;
        s.run("command_bar.reset_tab", json!({ "confirm": true }));
        assert!(s.settings.command_bar.is_empty());
        // what is not on the tab is refused
        let id = s.commands.get("command_bar.small_button").unwrap().id;
        use cad_commands::CommandHandler;
        assert!(
            s.execute(id, json!({ "command": "feature.extrude" }))
                .is_err(),
            "Extrude is not on Surfaces"
        );
        assert!(s.execute(id, json!({ "tab": "nowhere" })).is_err());
    }

    #[test]
    fn from_the_palette_the_bar_waits_for_a_click() {
        let mut s = state();
        s.command_tab = CommandTab::Solids;
        // the palette runs commands without arguments
        s.run("command_bar.small_button", Value::Null);
        assert_eq!(s.bar_pick, Some(Size::Small));
        assert!(s.hint().starts_with("Small Button: click a button"));
        // the click names the button (`command_bar` sends it)
        s.run(
            "command_bar.small_button",
            json!({ "tab": "solids", "command": "feature.cut" }),
        );
        assert_eq!(s.bar_pick, None);
        assert_eq!(
            size_of(BarTab::Solids, "feature.cut", &s.settings.command_bar),
            Some(Size::Small)
        );
        // Esc, or any other tool, stops waiting
        s.run("command_bar.large_button", Value::Null);
        assert!(s.cancel_bar_pick());
        s.run("command_bar.large_button", Value::Null);
        s.run("view.toggle_edges", Value::Null);
        assert_eq!(s.bar_pick, None);
    }

    #[test]
    fn the_right_click_menu_says_which_size_and_resets_the_tab() {
        use crate::menus::MenuEntry;
        let mut s = state();
        s.command_tab = CommandTab::Solids;
        s.open_bar_menu(BarTab::Solids, "feature.shell", (300., 100.));
        let menu = s.menu.clone().unwrap();
        let rows: Vec<(String, bool)> = menu
            .entries
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item(i) => Some((i.label.clone(), i.checked)),
                MenuEntry::Separator => None,
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Large Button".into(), false),
                ("Small Button".into(), true),
                ("Reset Tab Layout…".into(), false),
                ("Customise Command Bar…".into(), false),
            ]
        );
        assert_eq!(s.bar_menu_button(), Some((BarTab::Solids, "feature.shell")));
        // a click on Large Button switches it
        s.menu_click(0, 0);
        assert!(s.menu.is_none());
        assert_eq!(
            size_of(BarTab::Solids, "feature.shell", &s.settings.command_bar),
            Some(Size::Large)
        );
        s.open_bar_menu(BarTab::Solids, "feature.shell", (300., 100.));
        s.menu_click(0, 3);
        // it asks first
        s.run(
            "command_bar.reset_tab",
            json!({ "tab": "solids", "confirm": true }),
        );
        assert!(s.settings.command_bar.is_empty(), "Reset Tab Layout");
        // Isolate keeps its place as Exit Isolate
        assert_eq!(
            size_of(BarTab::Assembly, "assembly.exit_isolate", &Sizes::new()),
            Some(Size::Small)
        );
    }

    #[test]
    fn a_drawing_tab_is_its_own() {
        let mut s = state();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        assert_eq!(s.bar_tab(), Some(BarTab::DrawingViews));
        s.run(
            "command_bar.large_button",
            json!({ "command": "drawing.break" }),
        );
        assert_eq!(
            s.settings.command_bar["drawing.views"]["drawing.break"],
            Size::Large
        );
        // a part's View tab is not the drawing's
        assert!(!s.settings.command_bar.contains_key("view"));
        s.drawing_tab = DrawingTab::View;
        assert_eq!(s.bar_tab(), Some(BarTab::DrawingView));
    }
}
