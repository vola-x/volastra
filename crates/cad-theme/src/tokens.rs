//! The token set. Add a token here, map it in `mapping.rs`, document it in
//! Never read a raw base colour from UI code.

use crate::color::Rgba;
use crate::scheme::Variant;
use cad_words::theme::tokens as words;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub variant: Variant,
    pub ui: UiTokens,
    pub cad: CadTokens,
    pub drawing: DrawingTokens,
    /// The PDM's states, locks and marks.
    #[serde(default)]
    pub pdm: PdmTokens,
    /// Coloured icons, when Settings has them.
    #[serde(default)]
    pub icon: IconTokens,
    /// The start page's line drawings and the art behind its band.
    #[serde(default)]
    pub ornament: OrnamentTokens,
    /// The Terminal panel.
    #[serde(default)]
    pub terminal: TerminalTokens,
    /// A script's text in its editor.
    #[serde(default)]
    pub code: CodeTokens,
}

/// How the 3D view draws the model's edges (Settings › Appearance ›
/// 3D view's Edge colour): as the theme has them, or dark or light
/// whatever the theme, for a model rendered in light materials under
/// a dark theme, say. Sketches keep their own colours
/// (`SketchColour`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeTone {
    #[default]
    Theme,
    Dark,
    Light,
}

impl EdgeTone {
    pub const ALL: [EdgeTone; 3] = [EdgeTone::Theme, EdgeTone::Dark, EdgeTone::Light];

    pub fn id(self) -> &'static str {
        match self {
            EdgeTone::Theme => "theme",
            EdgeTone::Dark => "dark",
            EdgeTone::Light => "light",
        }
    }

    pub fn label(self) -> cad_words::Msg {
        match self {
            EdgeTone::Theme => words::THEME,
            EdgeTone::Dark => words::DARK,
            EdgeTone::Light => words::LIGHT,
        }
    }

    /// Anything not known is the theme's.
    pub fn from_id(id: &str) -> EdgeTone {
        EdgeTone::ALL
            .into_iter()
            .find(|t| t.id() == id)
            .unwrap_or_default()
    }
}

/// A sketch colour the user can set (Settings › Appearance › Sketch's
/// Custom colours): kept whatever the theme, in place of
/// the theme's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SketchColour {
    UnderDefined,
    FullyDefined,
    OverDefined,
    Construction,
    Dimensions,
}

impl SketchColour {
    pub const ALL: [SketchColour; 5] = [
        SketchColour::UnderDefined,
        SketchColour::FullyDefined,
        SketchColour::OverDefined,
        SketchColour::Construction,
        SketchColour::Dimensions,
    ];

    /// Its key in Settings.
    pub fn id(self) -> &'static str {
        match self {
            SketchColour::UnderDefined => "under_defined",
            SketchColour::FullyDefined => "fully_defined",
            SketchColour::OverDefined => "over_defined",
            SketchColour::Construction => "construction",
            SketchColour::Dimensions => "dimensions",
        }
    }

    pub fn label(self) -> cad_words::Msg {
        match self {
            SketchColour::UnderDefined => words::UNDER_DEFINED,
            SketchColour::FullyDefined => words::FULLY_DEFINED,
            SketchColour::OverDefined => words::OVER_DEFINED,
            SketchColour::Construction => words::CONSTRUCTION,
            SketchColour::Dimensions => words::DIMENSION_LINES,
        }
    }

    pub fn from_id(id: &str) -> Option<SketchColour> {
        SketchColour::ALL.into_iter().find(|c| c.id() == id)
    }

    /// The colour `theme` has for it, opaque.
    pub fn of(self, theme: &Theme) -> Rgba {
        let cad = &theme.cad;
        match self {
            SketchColour::UnderDefined => cad.sketch_under_constrained,
            SketchColour::FullyDefined => cad.sketch_fully_constrained,
            SketchColour::OverDefined => cad.sketch_conflicting,
            SketchColour::Construction => cad.sketch_construction,
            SketchColour::Dimensions => cad.sketch_dimension,
        }
        .with_alpha(1.0)
    }
}

impl Theme {
    /// This theme with `colour` for `which`, each token it sets keeping
    /// the theme's see-through (construction lines and a preview are
    /// faint): geometry being drawn is fully defined's, faint, as every
    /// theme has it. A dimension's text stays the theme's, which it picks
    /// to read on its view, so the theme's colours set again change
    /// nothing.
    pub fn with_sketch_colour(mut self, which: SketchColour, colour: Rgba) -> Theme {
        let cad = &mut self.cad;
        let set = |token: &mut Rgba| *token = colour.with_alpha(token.a);
        match which {
            SketchColour::UnderDefined => set(&mut cad.sketch_under_constrained),
            SketchColour::FullyDefined => {
                set(&mut cad.sketch_fully_constrained);
                set(&mut cad.sketch_preview);
            }
            SketchColour::OverDefined => set(&mut cad.sketch_conflicting),
            SketchColour::Construction => set(&mut cad.sketch_construction),
            SketchColour::Dimensions => set(&mut cad.sketch_dimension),
        }
        self
    }

    /// This theme with the model's edges in `tone`: `cad.edge` and the
    /// faint `cad.base_edge` that follows it, nothing else.
    pub fn with_edge_tone(mut self, tone: EdgeTone) -> Theme {
        let edge = match tone {
            EdgeTone::Theme => return self,
            EdgeTone::Dark => self.cad.edge_dark,
            EdgeTone::Light => self.cad.edge_light,
        };
        self.cad.base_edge = edge.with_alpha(self.cad.base_edge.a);
        self.cad.edge = edge;
        self
    }
}

/// Chrome: panels, text, controls.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiTokens {
    /// Backdrop behind the islands: title bar, gaps, status bar. The darkest
    /// background.
    pub bg_window: Rgba,
    /// Wells inside islands: inputs, list wells, the command bar's tab track.
    pub bg_base: Rgba,
    /// Islands (feature tree, command bar, property panel).
    pub bg_surface: Rgba,
    /// Popovers, palette, menus, tooltips.
    pub bg_elevated: Rgba,
    /// Inputs and list rows on hover.
    pub bg_hover: Rgba,
    /// Selected rows, active tab.
    pub bg_selected: Rgba,
    pub border: Rgba,
    pub border_strong: Rgba,
    pub border_focus: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_faint: Rgba,
    pub text_strong: Rgba,
    /// Primary action colour (buttons, links, active icons).
    pub accent: Rgba,
    /// Text drawn on top of `accent`.
    pub accent_fg: Rgba,
    /// Tint behind an active tool or a focus ring (accent at low alpha).
    pub accent_bg: Rgba,
    /// Behind the text selected in a field being typed in (accent, clearly
    /// stronger than `accent_bg`, at `accent_bg`'s a
    /// selection made with the mouse was hard to see).
    #[serde(default)]
    pub text_selection: Rgba,
    pub error: Rgba,
    pub warning: Rgba,
    pub success: Rgba,
    pub info: Rgba,
    /// Tint behind an error banner or a suggested fix (error at low alpha).
    pub error_bg: Rgba,
    /// Tint behind a warning banner (warning at low alpha).
    pub warning_bg: Rgba,
    /// Tint behind a good state's chip (success at low alpha): Imbrex's
    /// Connected and Running.
    #[serde(default)]
    pub success_bg: Rgba,
    /// Show Me How's colour: the rings round what to click
    /// next and their numbers, the faces and edges to click, the outlines
    /// to draw over. Set per bundled theme, apart from its accent, hover and
    /// errors (`builtin::SHOW_ME`).
    #[serde(default)]
    pub show_me: Rgba,
    /// Text drawn on `show_me`: a ring's number.
    #[serde(default)]
    pub show_me_fg: Rgba,
    /// Tint behind the step the user is on in the guide's list
    /// (`show_me` at low alpha).
    #[serde(default)]
    pub show_me_bg: Rgba,
    /// Drop shadow under floating toolbars and popovers.
    pub shadow: Rgba,
    /// The rollback bar in the feature tree.
    pub rollback_bar: Rgba,
    /// The bar's ghost under the pointer while it is dragged.
    pub rollback_phantom: Rgba,
    /// The thin thumb floating at a scrolling pane's edge, saying there
    /// is more.
    pub scroll_thumb: Rgba,
}

/// Viewport and sketch colours. Alpha matters: selection and preselection
/// tints are blended over the face colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CadTokens {
    pub viewport_bg_top: Rgba,
    pub viewport_bg_bottom: Rgba,
    pub grid_major: Rgba,
    pub grid_minor: Rgba,
    pub axis_x: Rgba,
    pub axis_y: Rgba,
    pub axis_z: Rgba,
    pub face: Rgba,
    pub face_selected: Rgba,
    pub face_preselected: Rgba,
    pub edge: Rgba,
    /// The model's edges when Settings asks for them dark or light,
    /// whatever the theme (`EdgeTone`): the scheme's darker and lighter
    /// ends, one of them `edge` itself.
    #[serde(default)]
    pub edge_dark: Rgba,
    #[serde(default)]
    pub edge_light: Rgba,
    /// The edges of what a fillet builds on, over its preview, and of a
    /// ghost in an extension's view: faint, to pick from.
    pub base_edge: Rgba,
    pub edge_selected: Rgba,
    pub edge_preselected: Rgba,
    pub silhouette: Rgba,
    /// Fill of every plane, standard or made.
    pub datum_plane: Rgba,
    /// Outline of a datum plane.
    pub datum_plane_edge: Rgba,
    /// Every reference axis made (the standard ones are `axis_*`).
    pub datum_axis: Rgba,
    /// Sketch geometry with remaining degrees of freedom (blue).
    pub sketch_under_constrained: Rgba,
    /// Fully constrained geometry (black).
    pub sketch_fully_constrained: Rgba,
    /// Over-defined: relations that contradict each other.
    pub sketch_conflicting: Rgba,
    pub sketch_redundant: Rgba,
    /// What a sketch holds to the model that the model no longer has: an external whose element is gone or no longer
    /// crosses the plane, where it was, and the sketch's copies of it.
    /// The dangling colour, apart from conflict and hover.
    pub sketch_missing: Rgba,
    /// Construction lines, a curve's control polygon among them: see-through,
    /// and drawn thinner, to stay behind the curves. Their
    /// points are drawn in it opaque.
    pub sketch_construction: Rgba,
    /// A sketch shown for what it made, not open: a feature's while it is
    /// edited or selected, a running tool's. Grey whatever the sketch's
    /// state, apart from the model's edges.
    pub sketch_context: Rgba,
    pub sketch_external: Rgba,
    pub sketch_selected: Rgba,
    pub sketch_preselected: Rgba,
    /// Preview of geometry being drawn.
    pub sketch_preview: Rgba,
    pub sketch_constraint_glyph: Rgba,
    pub sketch_dimension: Rgba,
    pub sketch_dimension_text: Rgba,
    /// Reference (non-driving) dimensions.
    pub sketch_dimension_reference: Rgba,
    pub sketch_snap: Rgba,
    pub sketch_origin: Rgba,
    /// Drag handles in the view: the extrude arrow, the fillet handle and
    /// their dot (yellow).
    pub manipulator: Rgba,
    /// Faces a running feature tool makes, tinted over the face colour
    /// (alpha is the blend): what the operation changes.
    pub face_created: Rgba,
    /// A boundary surface's Direction 1 and Direction 2 curves, in the
    /// view and the panel.
    #[serde(default)]
    pub direction_first: Rgba,
    #[serde(default)]
    pub direction_second: Rgba,
    /// A fill's guides, the curves and points it passes through, in the
    /// view and the panel: apart from its edges'
    /// accent.
    #[serde(default)]
    pub guide: Rgba,
    /// An exploded view's lines, from where a component is assembled to where
    /// it is shown: noted, not modelled, as a dimension is.
    #[serde(default)]
    pub explode_line: Rgba,
    /// The sketches and planes other parts offer, drawn round a part edited
    /// in an assembly, and the part's copies of them.
    #[serde(default)]
    pub interface: Rgba,
    /// A flat pattern's bend lines, those bent towards the side it is laid
    /// out from and those away from it.
    #[serde(default)]
    pub bend_up: Rgba,
    #[serde(default)]
    pub bend_down: Rgba,
    /// A section view's cut faces, where it cuts a solid.
    #[serde(default)]
    pub section_cap: Rgba,
    /// What a running cut takes away, see-through over its result, and a
    /// running tool's faces when it cuts (alpha is the blend over the face
    /// colour): the removed material, warm as a cut.
    #[serde(default)]
    pub face_removed: Rgba,
    /// A running knit's open edges, where its surfaces do not meet.
    #[serde(default)]
    pub edge_open: Rgba,
    /// The transform gizmo's centre circle (it moves in the screen's
    /// plane) and the dot it turns about; its arrows,
    /// squares and rings are in the axes' colours.
    #[serde(default)]
    pub gizmo_centre: Rgba,
    /// A curve's curvature comb, its teeth and their outline: purple.
    #[serde(default)]
    pub curvature_comb: Rgba,
    /// Draft Analysis: faces drafted along the pull by
    /// at least the angle, faces that need more draft, faces drafted
    /// against it; green, yellow and red.
    #[serde(default)]
    pub draft_positive: Rgba,
    #[serde(default)]
    pub draft_requires: Rgba,
    #[serde(default)]
    pub draft_negative: Rgba,
    /// A running tool's picks, a colour for each of its boxes in the order
    /// its panel lists them, round again past the last, in the view and on
    /// the box's dots: a Combine's main body apart from the
    /// bodies it takes. The first is the selection's, so a tool of one box
    /// lights as a selection does; faces take `face_selected`'s alpha.
    #[serde(default)]
    pub pick_inputs: [Rgba; 4],
    /// Interference Analysis' pair, one colour each, in the view and on its
    /// row's dots; what the two share is `ui.error`.
    #[serde(default)]
    pub interference: [Rgba; 2],
    /// Freeform's Curves: a curve not selected, whatever its relations
    /// leave free, in the text's colour. Selected it takes `edge_selected`,
    /// as everything selected in the model does, never a sketch's colours:
    /// a sketch's under-defined blue is the model's selection blue, and
    /// every curve read as selected.
    #[serde(default)]
    pub free_curve: Rgba,
}

/// The drawing canvas. On screen a sheet is a
/// themed paper; exports are black on white whatever the theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawingTokens {
    /// The infinite canvas round the sheets.
    pub canvas: Rgba,
    /// A sheet.
    pub paper: Rgba,
    pub paper_edge: Rgba,
    /// Visible edges, section outlines.
    pub line: Rgba,
    /// Hidden and tangent edges, centre lines, hatching.
    pub line_thin: Rgba,
    /// Border and title block lines.
    pub format: Rgba,
    /// Title block labels and values.
    pub format_text: Rgba,
    /// Dimension, leader and callout lines.
    pub annotation: Rgba,
    /// Dimension and note text.
    pub annotation_text: Rgba,
    /// Revision clouds and marks.
    pub revision: Rgba,
    /// A revision not released yet: its row and REV's word, on screen.
    pub draft_text: Rgba,
    /// An exploded view's explode lines.
    pub explode_line: Rgba,
    /// Free sketch geometry on a view or a sheet.
    pub sketch: Rgba,
    /// A view being placed.
    pub ghost_fill: Rgba,
}

/// The PDM: an item's state, the locks, a newer release. A
/// state always carries a word or an icon as well; these only tint it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PdmTokens {
    /// Draft: the ring before the word.
    pub draft: Rgba,
    /// In Review.
    pub review: Rgba,
    /// Released at Prototype: its dot and its revisions (P1, P2).
    pub prototype: Rgba,
    /// Released at Production: its dot, its revisions, main's lane.
    pub production: Rgba,
    /// Obsolete: the dot, the revision struck through.
    pub obsolete: Rgba,
    /// A lock the user holds.
    pub lock_mine: Rgba,
    /// Someone else's lock.
    pub lock_other: Rgba,
    /// The versions graph's branch lanes, one colour each in the order
    /// the branches began, round again past the last (main's lane is
    /// `production`).
    #[serde(default)]
    pub branches: [Rgba; 6],
    /// The ↑ mark: a newer release than the one used.
    pub newer: Rgba,
    /// A bookmark holding the item: the filled ribbon by its name, its
    /// bookmarks' chips.
    #[serde(default)]
    pub bookmark: Rgba,
    /// Comparing two versions: what the newer one adds, changes and
    /// removes (its features, a sketch's curves, a setting's value).
    #[serde(default)]
    pub added: Rgba,
    #[serde(default)]
    pub changed: Rgba,
    #[serde(default)]
    pub removed: Rgba,
    /// Where an Imbrex server runs, and the way in to join one: each figure's colour (On this computer, In
    /// the cloud, Join my team), filled at `icon.fill_alpha` as the part
    /// and assembly icons are; the first two also colour the words over a
    /// server's name that say where it runs.
    #[serde(default)]
    pub host_local: Rgba,
    #[serde(default)]
    pub host_cloud: Rgba,
    #[serde(default)]
    pub invite: Rgba,
    /// The same at 0.14, behind a level's label or a note.
    pub prototype_bg: Rgba,
    pub production_bg: Rgba,
    pub obsolete_bg: Rgba,
    pub newer_bg: Rgba,
}

/// Coloured icons (Settings › Appearance › Icons; look B of
/// the colour-icons canvas, toned down): a tool's icon drawn in its
/// family's colour, its shapes filled with the same at `fill_alpha`, its
/// outline leaning to it by `outline_mix`, an axis or a plane drawn inside
/// it and what a solid tool does (Extrude's arrow) in `reference`. Each family takes the colour the view
/// already gives what its tools make, so an icon and its result agree.
/// Off, every icon is one colour, as the text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IconTokens {
    /// New Sketch and every drawing tool: sketch geometry's blue.
    pub sketch: Rgba,
    /// Solid features, and a drawing's views of the part: the faces a
    /// running tool makes (yellow).
    pub solid: Rgba,
    /// Planes, axes, points: the planes' colour; also the second colour
    /// inside another tool's icon (Revolve's axis, Extrude's arrow).
    pub reference: Rgba,
    /// Surface tools: a fill's guides and a curve's comb.
    pub surface: Rgba,
    /// Sheet metal: a flat pattern's bends up.
    pub sheet: Rgba,
    /// A drawing's annotations: dimension lines.
    pub annotation: Rgba,
    /// An assembly, its mates, Mate, Fix and Float (its components the
    /// solids'): the colour the view gives what dimensions and relates.
    #[serde(default)]
    pub assembly: Rgba,
    /// The fill of tools that change nothing in the part (Evaluate,
    /// View, a sheet's format), their outline the text's.
    pub neutral: Rgba,
    /// How strongly a family's colour fills an icon's shapes.
    pub fill_alpha: f32,
    /// How far an icon's outline and reference line go from the text's
    /// colour towards their own: 0 the text's (look A of the canvas), 1
    /// the family's (look B). Between, the fill carries the family and
    /// the line only leans to it.
    #[serde(default = "IconTokens::full_outline")]
    pub outline_mix: f32,
}

impl IconTokens {
    /// A theme written with the colours but before `outline_mix` keeps
    /// the family's outline it was made with.
    fn full_outline() -> f32 {
        1.0
    }
}

impl Default for IconTokens {
    /// Clear: a theme written before these existed draws its icons in one
    /// colour (`fill_alpha` alone set, so a colour set later shows).
    fn default() -> Self {
        let none = Rgba::default();
        IconTokens {
            sketch: none,
            solid: none,
            reference: none,
            surface: none,
            sheet: none,
            annotation: none,
            assembly: none,
            neutral: none,
            fill_alpha: 0.22,
            outline_mix: 1.0,
        }
    }
}

/// The start page's line art: its figures drawn in line as engravings
/// are, the art ruled faintly behind its band (in `engrave`), and the
/// brand's warm dot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrnamentTokens {
    /// The brand's warm dot: the accent of the app and the PDM marks.
    pub dot: Rgba,
    /// A figure's lines (the column, the temple, the drawing).
    pub engrave: Rgba,
    /// The hatching on a figure's faces turned from the light.
    pub engrave_hatch: Rgba,
    /// An opening in a figure (the temple's door): dark, as a hole is.
    pub engrave_hole: Rgba,
}

impl Default for OrnamentTokens {
    /// Clear: a theme written before these existed draws no line art.
    fn default() -> Self {
        let none = Rgba::default();
        OrnamentTokens {
            dot: none,
            engrave: none,
            engrave_hatch: none,
            engrave_hole: none,
        }
    }
}

/// The Terminal panel's colours: its text and ground, and
/// the sixteen a terminal's programs name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerminalTokens {
    pub ground: Rgba,
    pub text: Rgba,
    pub cursor: Rgba,
    /// Text under a block cursor.
    pub cursor_text: Rgba,
    /// Behind the text selected.
    pub selection: Rgba,
    /// Black, red, green, yellow, blue, magenta, cyan, white, then each
    /// bright.
    pub ansi: [Rgba; 16],
}

impl Default for TerminalTokens {
    /// Clear: a theme written before these existed.
    fn default() -> Self {
        let none = Rgba::default();
        TerminalTokens {
            ground: none,
            text: none,
            cursor: none,
            cursor_text: none,
            selection: none,
            ansi: [none; 16],
        }
    }
}

/// A script's editor: the colours of the language's words,
/// its line numbers and the line the cursor is on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodeTokens {
    pub text: Rgba,
    /// `if`, `end`, `do`, `true`, `nil`.
    pub keyword: Rgba,
    pub string: Rgba,
    /// `:fluted`.
    pub symbol: Rgba,
    /// `32`, `0.5`, and a unit after one: `32.mm`.
    pub number: Rgba,
    pub comment: Rgba,
    /// A function of the script's own: `extrude`, `fillet`, `arg`.
    pub function: Rgba,
    /// A named argument: `name:`.
    pub named: Rgba,
    /// `Math`, `PI`.
    pub constant: Rgba,
    pub line_number: Rgba,
    /// The number of the line the cursor is on.
    pub line_number_current: Rgba,
    /// Behind the line the cursor is on.
    pub current_line: Rgba,
}

impl Default for CodeTokens {
    /// Clear: a theme written before these existed.
    fn default() -> Self {
        let none = Rgba::default();
        CodeTokens {
            text: none,
            keyword: none,
            string: none,
            symbol: none,
            number: none,
            comment: none,
            function: none,
            named: none,
            constant: none,
            line_number: none,
            line_number_current: none,
            current_line: none,
        }
    }
}
