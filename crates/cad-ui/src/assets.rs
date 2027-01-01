//! Assets compiled into the binary: the icon set (24x24 stroked outlines,
//! tinted by GPUI with the text colour), the IBM Plex fonts (SIL OFL 1.1,
//! `assets/fonts/OFL.txt`), so text measures the same on every machine,
//! and Cinzel (SIL OFL 1.1, `assets/fonts/Cinzel-OFL.txt`), the brand's
//! for names.

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

macro_rules! icon {
    ($name:literal) => {
        (
            concat!("icons/", $name, ".svg"),
            include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice(),
        )
    };
}

/// Another name for an icon's picture (`icon_look::ALIASES`): a mate
/// drawn as the relation it is like, coloured as the assembly's.
macro_rules! alias {
    ($name:literal, $of:literal) => {
        (
            concat!("icons/", $name, ".svg"),
            include_bytes!(concat!("../assets/icons/", $of, ".svg")).as_slice(),
        )
    };
}

/// One layer of a coloured icon (`icon_look`), from `assets/icons/colour`.
macro_rules! layer {
    ($name:literal) => {
        (
            concat!("icons/colour/", $name, ".svg"),
            include_bytes!(concat!("../assets/icons/colour/", $name, ".svg")).as_slice(),
        )
    };
}

pub(crate) const ICONS: &[(&str, &[u8])] = &[
    // the PDM, drawn as the approved canvas draws them
    icon!("arrow-left"),
    // the start page's search, its way to the PDM tab
    icon!("arrow-right"),
    icon!("ban"),
    icon!("bell"),
    icon!("box"),
    icon!("branch"),
    icon!("cache"),
    icon!("check-circle"),
    icon!("checkbox"),
    icon!("clock"),
    icon!("cloud"),
    icon!("cloud-off"),
    icon!("compare"),
    icon!("download"),
    icon!("error-circle"),
    icon!("filter"),
    icon!("folder"),
    icon!("follow"),
    icon!("globe"),
    icon!("history"),
    icon!("image"),
    icon!("inbox"),
    icon!("key"),
    icon!("label"),
    icon!("layers"),
    icon!("library"),
    icon!("link"),
    icon!("message"),
    icon!("minus"),
    icon!("more"),
    // the corner of a tool dock's button holding a group
    icon!("group-mark"),
    icon!("newer"),
    icon!("open"),
    icon!("pencil"),
    icon!("pin"),
    icon!("queue"),
    icon!("seal"),
    icon!("server"),
    icon!("shield"),
    icon!("star"),
    icon!("star-fill"),
    icon!("bookmark"),
    icon!("bookmark-fill"),
    icon!("bookmark-plus"),
    icon!("bookmark-search"),
    icon!("stop"),
    icon!("store"),
    icon!("database"),
    icon!("sub"),
    icon!("tag"),
    icon!("upload"),
    icon!("user"),
    icon!("users"),
    icon!("warn"),
    icon!("alert"),
    // the playback bar
    icon!("play"),
    icon!("pause"),
    // its Restart
    icon!("restart"),
    icon!("arc-center"),
    icon!("arc3"),
    icon!("boss"),
    icon!("button-large"),
    icon!("button-small"),
    icon!("boundary"),
    icon!("fill-surface"),
    // Velar, a fill Velarium solves
    icon!("velar"),
    icon!("knit"),
    icon!("loft"),
    icon!("solid"),
    icon!("shape-sphere"),
    icon!("shape-cube"),
    icon!("shape-pyramid"),
    // the selection filter's switches
    icon!("select-points"),
    icon!("select-edges"),
    icon!("select-faces"),
    icon!("select-bodies"),
    icon!("select-groups"),
    icon!("group"),
    icon!("surface"),
    icon!("check"),
    icon!("check-sketch"),
    icon!("chip-inherit"),
    icon!("chip-none"),
    icon!("chip-raw"),
    icon!("render"),
    icon!("references"),
    icon!("chevron-down"),
    icon!("chevron-up"),
    icon!("chevron-left"),
    icon!("chevron-right"),
    icon!("swap"),
    icon!("circle"),
    // the view's Loading label turns it
    icon!("spinner"),
    icon!("construction"),
    icon!("cut"),
    icon!("dimension"),
    icon!("d-add-sheet"),
    icon!("d-adim"),
    icon!("d-angle"),
    icon!("d-balloon"),
    icon!("d-auto-balloon"),
    icon!("d-bom"),
    icon!("d-brk"),
    icon!("d-centre"),
    icon!("d-centreline"),
    icon!("d-ddim"),
    icon!("d-detail"),
    icon!("d-dim"),
    icon!("d-drawing"),
    icon!("d-edit-format"),
    icon!("d-export-i"),
    icon!("d-print"),
    icon!("d-print-sheet"),
    icon!("d-folder"),
    icon!("d-font"),
    icon!("d-format"),
    icon!("d-hole"),
    icon!("d-field"),
    icon!("d-picture"),
    icon!("d-symbol"),
    icon!("d-hatch"),
    icon!("d-hdim"),
    icon!("d-hidden"),
    icon!("d-intersection"),
    icon!("d-linework"),
    icon!("d-note"),
    icon!("sticky-note"),
    icon!("d-projected"),
    icon!("d-props"),
    icon!("d-rdim"),
    icon!("d-reattach"),
    icon!("d-section"),
    icon!("d-sheet"),
    icon!("d-std3"),
    icon!("d-tangent"),
    icon!("d-vdim"),
    icon!("d-view"),
    icon!("edges"),
    icon!("edit"),
    icon!("edit-sketch"),
    icon!("exit"),
    icon!("eye"),
    icon!("isolate"),
    icon!("transparent"),
    icon!("rename"),
    icon!("extend"),
    icon!("fillet"),
    icon!("fit"),
    icon!("folder-plus"),
    icon!("gear"),
    icon!("grid"),
    icon!("grip"),
    icon!("intersections"),
    icon!("keyboard"),
    icon!("hide"),
    icon!("home"),
    icon!("info"),
    // Show Me How's card: its header and a step's tip
    icon!("compass"),
    icon!("bulb"),
    icon!("line"),
    icon!("lock"),
    icon!("lock-open"),
    icon!("mirror"),
    icon!("import-bodies"),
    icon!("file"),
    icon!("normal"),
    icon!("offset"),
    icon!("origin"),
    icon!("panel-left"),
    icon!("dock-bottom"),
    icon!("dock-features"),
    icon!("dock-finishes"),
    icon!("dock-configurations"),
    icon!("dock-graph"),
    icon!("dock-layout"),
    icon!("dock-materials"),
    icon!("dock-models"),
    icon!("dock-outliner"),
    icon!("dock-pdm"),
    icon!("dock-states"),
    icon!("dock-styles"),
    icon!("dock-table"),
    icon!("dock-terminal"),
    icon!("dock-script"),
    icon!("dock-arguments"),
    icon!("agent"),
    icon!("dock-variables"),
    icon!("panel-right"),
    icon!("part"),
    // an algorithmic part: braces round a part (a placeholder)
    icon!("algo-part"),
    icon!("perspective"),
    icon!("shadows"),
    icon!("occlusion"),
    icon!("plane"),
    // a reference image on a plane
    icon!("reference-image"),
    icon!("projected-curve"),
    icon!("plus"),
    icon!("point"),
    icon!("polygon"),
    icon!("sketch-text"),
    icon!("sketch-explode"),
    icon!("sketch-entity"),
    icon!("project"),
    icon!("rebuild"),
    icon!("rect"),
    icon!("rect-center"),
    icon!("redo"),
    icon!("rel-coincident"),
    icon!("rel-pierce"),
    icon!("bezier"),
    icon!("ellipse"),
    icon!("partial-ellipse"),
    icon!("split"),
    icon!("control-points"),
    icon!("insert-point"),
    icon!("degree-up"),
    icon!("degree-down"),
    icon!("curvature-comb"),
    icon!("intersection-curve"),
    icon!("rel-collinear"),
    icon!("rel-concentric"),
    icon!("rel-tangent"),
    icon!("rel-curvature"),
    icon!("rel-flow"),
    icon!("rel-equal"),
    icon!("rel-fix"),
    icon!("rel-horizontal"),
    icon!("rel-midpoint"),
    icon!("rel-on-curve"),
    icon!("rel-on-plane"),
    icon!("rel-parallel"),
    icon!("rel-perpendicular"),
    icon!("rel-symmetric"),
    icon!("rel-vertical"),
    // a 3D sketch's Horizontal and Vertical, by the axis they run along
    icon!("rel-x-horizontal"),
    icon!("rel-x-vertical"),
    icon!("rel-y-horizontal"),
    icon!("rel-y-vertical"),
    icon!("rel-z-horizontal"),
    icon!("rel-z-vertical"),
    icon!("relation"),
    icon!("measure"),
    icon!("mass"),
    icon!("section-view"),
    icon!("draft-analysis"),
    icon!("interference"),
    // the view's Wireframe
    icon!("wireframe"),
    // Part Performance
    icon!("performance"),
    icon!("mountain"),
    icon!("ground"),
    icon!("search"),
    icon!("sketch"),
    icon!("sketch-3d"),
    icon!("bridge-curve"),
    icon!("sketch-bridge"),
    icon!("handle-diamond"),
    icon!("handle-flip"),
    icon!("sliders"),
    icon!("slot"),
    icon!("snap-align"),
    icon!("snap-end"),
    icon!("snap-mid"),
    icon!("snap-on"),
    icon!("snap-origin"),
    icon!("snap-quadrant"),
    icon!("spline"),
    icon!("start-assembly"),
    icon!("start-drawing"),
    icon!("start-part"),
    icon!("trash"),
    icon!("trim"),
    // Trim's other three, each a tool in its group
    icon!("trim-corner"),
    icon!("trim-inside"),
    icon!("trim-outside"),
    icon!("sketch-chamfer"),
    icon!("move"),
    icon!("copy"),
    // a clipboard: Join My Team's Paste
    icon!("paste"),
    // Check Again on the server's card
    icon!("refresh"),
    // Organisation › Devices
    icon!("devices"),
    icon!("rotate"),
    icon!("scale"),
    icon!("undo"),
    icon!("view-front"),
    icon!("view-right"),
    icon!("view-top"),
    icon!("x"),
    // windows: a window, a tab moved out into one
    icon!("window"),
    icon!("window-out"),
    // Windows' caption buttons, drawn in the title bar (`shell::window_controls`)
    icon!("window-minimize"),
    icon!("window-maximize"),
    icon!("window-restore"),
    icon!("window-close"),
    // the app menu's mark in every window (the small cut)
    icon!("cad-mark"),
    // the other windows' marks, which stack the windows as a column: the last window opened its base, any between its
    // shaft
    icon!("cad-mark-shaft"),
    icon!("cad-mark-base"),
    // the modelling features
    icon!("revolve"),
    icon!("shell"),
    icon!("hole"),
    icon!("linear-pattern"),
    icon!("circular-pattern"),
    icon!("sweep"),
    icon!("draft"),
    icon!("combine"),
    icon!("cut-bodies"),
    icon!("move-bodies"),
    icon!("scale-bodies"),
    icon!("delete-body"),
    icon!("thicken"),
    icon!("offset-surface"),
    icon!("extend-surface"),
    icon!("delete-face"),
    icon!("repair-surface"),
    icon!("split-surface"),
    icon!("base-flange"),
    icon!("edge-flange"),
    icon!("hem"),
    icon!("normal-cut"),
    icon!("break-corner"),
    icon!("bend-data"),
    icon!("sheet-checks"),
    icon!("corner-relief"),
    icon!("bend-notch"),
    icon!("sketched-bend"),
    icon!("jog"),
    icon!("sheet-tab"),
    icon!("closed-corner"),
    icon!("flat-pattern"),
    icon!("axis"),
    // pictures of their own for tools that drew another's:
    // the sketch's, the surfaces', an assembly's, Iso, Chamfer, the cuts
    icon!("sketch-point"),
    icon!("sketch-fillet"),
    icon!("sketch-mirror"),
    icon!("sketch-move"),
    icon!("sketch-copy"),
    icon!("sketch-rotate"),
    icon!("sketch-scale"),
    icon!("sketch-linear-pattern"),
    icon!("sketch-circular-pattern"),
    icon!("surface-revolve"),
    icon!("surface-sweep"),
    icon!("surface-loft"),
    icon!("insert-component"),
    icon!("component-linear-pattern"),
    icon!("component-circular-pattern"),
    icon!("component-move"),
    icon!("exploded-view"),
    icon!("collapse-view"),
    icon!("auto-explode"),
    icon!("d-new-revision"),
    icon!("d-revision-table"),
    icon!("d-revision-cloud"),
    icon!("d-revision-mark"),
    icon!("d-weld"),
    icon!("d-surface-finish"),
    icon!("d-tolerance"),
    icon!("d-datum"),
    icon!("make-sub-assembly"),
    icon!("dissolve-sub-assembly"),
    icon!("flexible"),
    icon!("rigid"),
    icon!("component-rotate"),
    icon!("fix"),
    icon!("float"),
    icon!("mate"),
    icon!("mate-lock"),
    icon!("view-iso"),
    icon!("chamfer"),
    icon!("cut-revolve"),
    icon!("cut-sweep"),
    icon!("cut-loft"),
    icon!("cut-thicken"),
    // the mates draw the relations' glyphs, the same idea, under names of
    // their own so they take the assembly's colour
    alias!("mate-coincident", "rel-coincident"),
    alias!("mate-parallel", "rel-parallel"),
    alias!("mate-perpendicular", "rel-perpendicular"),
    alias!("mate-tangent", "rel-tangent"),
    alias!("mate-concentric", "rel-concentric"),
    alias!("mate-distance", "dimension"),
    alias!("mate-angle", "d-angle"),
];

/// Coloured icons' layers (`icon_look`): each one's fill
/// (the start page's documents drawn on 64, as their outlines are), and
/// for an icon with an axis or a centreline drawn apart, its outline
/// without it and that line.
pub(crate) const LAYERS: &[(&str, &[u8])] = &[
    layer!("base-flange.fill"),
    layer!("bend-notch.fill"),
    layer!("sketched-bend.fill"),
    layer!("jog.fill"),
    layer!("sheet-tab.fill"),
    layer!("closed-corner.fill"),
    layer!("bezier.fill"),
    layer!("boss.fill"),
    layer!("boss.line"),
    layer!("boss.ref"),
    layer!("boundary.fill"),
    layer!("break-corner.fill"),
    layer!("chamfer.fill"),
    layer!("chamfer.line"),
    layer!("chamfer.ref"),
    layer!("check-sketch.fill"),
    layer!("circle.fill"),
    layer!("circular-pattern.fill"),
    layer!("circular-pattern.line"),
    layer!("circular-pattern.ref"),
    layer!("combine.fill"),
    layer!("combine.line"),
    layer!("combine.ref"),
    layer!("exploded-view.fill"),
    layer!("exploded-view.line"),
    layer!("exploded-view.ref"),
    layer!("collapse-view.fill"),
    layer!("collapse-view.line"),
    layer!("collapse-view.ref"),
    layer!("auto-explode.fill"),
    layer!("auto-explode.line"),
    layer!("auto-explode.ref"),
    layer!("d-new-revision.fill"),
    layer!("d-revision-table.fill"),
    layer!("d-revision-cloud.fill"),
    layer!("d-revision-mark.fill"),
    layer!("d-weld.fill"),
    layer!("d-tolerance.fill"),
    layer!("d-datum.fill"),
    layer!("make-sub-assembly.fill"),
    layer!("make-sub-assembly.line"),
    layer!("make-sub-assembly.ref"),
    layer!("dissolve-sub-assembly.fill"),
    layer!("dissolve-sub-assembly.line"),
    layer!("dissolve-sub-assembly.ref"),
    layer!("component-move.fill"),
    layer!("component-move.line"),
    layer!("component-move.ref"),
    layer!("component-rotate.fill"),
    layer!("component-rotate.line"),
    layer!("component-rotate.ref"),
    layer!("control-points.fill"),
    layer!("corner-relief.fill"),
    layer!("cut-bodies.fill"),
    layer!("cut-bodies.line"),
    layer!("cut-bodies.ref"),
    layer!("cut-loft.line"),
    layer!("cut-loft.ref"),
    layer!("cut-revolve.line"),
    layer!("cut-revolve.ref"),
    layer!("cut-sweep.line"),
    layer!("cut-sweep.ref"),
    layer!("cut.fill"),
    layer!("cut.line"),
    layer!("cut.ref"),
    layer!("d-add-sheet.fill"),
    layer!("d-balloon.fill"),
    layer!("d-auto-balloon.fill"),
    layer!("d-bom.fill"),
    layer!("d-centre.fill"),
    layer!("d-ddim.fill"),
    layer!("d-detail.fill"),
    layer!("d-drawing.fill"),
    layer!("d-edit-format.fill"),
    layer!("d-format.fill"),
    layer!("d-field.fill"),
    layer!("d-picture.fill"),
    layer!("d-symbol.fill"),
    layer!("d-hatch.fill"),
    layer!("d-note.fill"),
    layer!("d-print-sheet.fill"),
    layer!("d-print.fill"),
    layer!("d-projected.fill"),
    layer!("d-rdim.fill"),
    layer!("d-section.fill"),
    layer!("d-sheet.fill"),
    layer!("d-std3.fill"),
    layer!("d-view.fill"),
    layer!("delete-body.fill"),
    layer!("delete-body.line"),
    layer!("delete-body.ref"),
    layer!("delete-face.fill"),
    layer!("draft-analysis.fill"),
    layer!("interference.fill"),
    layer!("performance.fill"),
    layer!("draft.fill"),
    layer!("draft.line"),
    layer!("draft.ref"),
    layer!("edge-flange.fill"),
    layer!("edges.fill"),
    layer!("edit-sketch.fill"),
    layer!("ellipse.fill"),
    layer!("extend-surface.fill"),
    layer!("fill-surface.fill"),
    layer!("fillet.fill"),
    layer!("fillet.line"),
    layer!("fillet.ref"),
    layer!("fix.fill"),
    layer!("flexible.fill"),
    layer!("rigid.fill"),
    layer!("flat-pattern.fill"),
    layer!("float.fill"),
    layer!("grid.fill"),
    layer!("hem.fill"),
    layer!("hole.fill"),
    layer!("hole.line"),
    layer!("hole.ref"),
    layer!("import-bodies.fill"),
    layer!("import-bodies.line"),
    layer!("import-bodies.ref"),
    layer!("component-linear-pattern.fill"),
    layer!("component-linear-pattern.line"),
    layer!("component-linear-pattern.ref"),
    layer!("component-circular-pattern.fill"),
    layer!("component-circular-pattern.line"),
    layer!("component-circular-pattern.ref"),
    layer!("insert-component.fill"),
    layer!("insert-component.line"),
    layer!("insert-component.ref"),
    layer!("insert-point.fill"),
    layer!("intersections.fill"),
    layer!("knit.fill"),
    layer!("linear-pattern.fill"),
    layer!("linear-pattern.line"),
    layer!("linear-pattern.ref"),
    layer!("loft.fill"),
    layer!("loft.line"),
    layer!("loft.ref"),
    layer!("mass.fill"),
    layer!("mate-lock.fill"),
    layer!("mate.fill"),
    layer!("measure.fill"),
    layer!("mirror.fill"),
    layer!("mirror.line"),
    layer!("mirror.ref"),
    layer!("mountain.fill"),
    layer!("move-bodies.fill"),
    layer!("move-bodies.line"),
    layer!("move-bodies.ref"),
    layer!("scale-bodies.fill"),
    layer!("scale-bodies.line"),
    layer!("scale-bodies.ref"),
    layer!("normal.fill"),
    layer!("offset-surface.fill"),
    layer!("origin.fill"),
    layer!("part.fill"),
    layer!("algo-part.fill"),
    layer!("perspective.fill"),
    layer!("plane.fill"),
    layer!("reference-image.fill"),
    layer!("point.fill"),
    layer!("polygon.fill"),
    layer!("sketch-text.fill"),
    layer!("rect-center.fill"),
    layer!("rect.fill"),
    layer!("rel-coincident.fill"),
    layer!("rel-concentric.fill"),
    layer!("rel-fix.fill"),
    layer!("rel-on-curve.fill"),
    layer!("rel-on-plane.fill"),
    layer!("rel-pierce.fill"),
    layer!("rel-tangent.fill"),
    layer!("render.fill"),
    layer!("repair-surface.fill"),
    layer!("revolve.fill"),
    layer!("revolve.line"),
    layer!("revolve.ref"),
    layer!("section-view.fill"),
    layer!("shadows.fill"),
    layer!("shell.fill"),
    layer!("shell.line"),
    layer!("shell.ref"),
    layer!("sketch-chamfer.fill"),
    layer!("sketch-circular-pattern.fill"),
    layer!("sketch-copy.fill"),
    layer!("sketch-fillet.fill"),
    layer!("sketch-linear-pattern.fill"),
    layer!("sketch-mirror.line"),
    layer!("sketch-mirror.ref"),
    layer!("sketch-move.fill"),
    layer!("sketch-point.fill"),
    layer!("sketch-scale.fill"),
    layer!("sketch.fill"),
    layer!("slot.fill"),
    layer!("solid.fill"),
    layer!("split-surface.fill"),
    layer!("start-assembly.fill"),
    layer!("start-drawing.fill"),
    layer!("start-part.fill"),
    layer!("surface-loft.fill"),
    layer!("surface-revolve.line"),
    layer!("surface-revolve.ref"),
    layer!("surface-sweep.fill"),
    layer!("surface.fill"),
    layer!("sweep.fill"),
    layer!("sweep.line"),
    layer!("sweep.ref"),
    layer!("thicken.fill"),
    layer!("velar.fill"),
    layer!("view-front.fill"),
    layer!("view-iso.fill"),
    layer!("view-right.fill"),
    layer!("view-top.fill"),
];

/// One of the start page's line drawings, from
/// `assets/start`, which `scripts/start-art.py` writes.
macro_rules! art {
    ($name:literal) => {
        (
            concat!("start/", $name, ".svg"),
            include_bytes!(concat!("../assets/start/", $name, ".svg")).as_slice(),
        )
    };
}

/// The start page's figures, each at the page's size and the plate's, as
/// the layers `start_art` tints, the motifs behind its band, and Imbrex's
/// figures (`pdm_ways_views::figure`).
pub(crate) const ART: &[(&str, &[u8])] = &[
    art!("column-page.fill"),
    art!("column-page.hatch"),
    art!("column-page.line"),
    art!("column-plate.fill"),
    art!("column-plate.hatch"),
    art!("column-plate.line"),
    art!("temple-page.fill"),
    art!("temple-page.hole"),
    art!("temple-page.hatch"),
    art!("temple-page.line"),
    art!("temple-plate.fill"),
    art!("temple-plate.hole"),
    art!("temple-plate.hatch"),
    art!("temple-plate.line"),
    art!("drawing-page.fill"),
    art!("drawing-page.line"),
    art!("drawing-plate.fill"),
    art!("drawing-plate.line"),
    art!("cad-mark.line"),
    art!("cad-mark.dot"),
    art!("pdm-mark.line"),
    art!("pdm-mark.dot"),
    // the ruled art (scripts/ruled-art.py): the dome as half
    // a coffer laid round its eye, the aqueduct as one bay, and Imbrex's
    // ways in at the sizes the pages draw them
    art!("dome-wedge"),
    art!("aqueduct.sil"),
    art!("aqueduct.line"),
    art!("scroll-116.sil"),
    art!("scroll-116.line"),
    art!("scroll-104.sil"),
    art!("scroll-104.line"),
    art!("scroll-52.sil"),
    art!("scroll-52.line"),
    art!("scroll-44.sil"),
    art!("scroll-44.line"),
    art!("amphora-116.sil"),
    art!("amphora-116.line"),
    art!("amphora-112.sil"),
    art!("amphora-112.line"),
    art!("amphora-104.sil"),
    art!("amphora-104.line"),
    art!("amphora-64.sil"),
    art!("amphora-64.line"),
    art!("amphora-52.sil"),
    art!("amphora-52.line"),
    art!("tholos-116.dot"),
    art!("tholos-116.sil"),
    art!("tholos-116.line"),
    art!("tholos-112.dot"),
    art!("tholos-112.sil"),
    art!("tholos-112.line"),
    art!("tholos-104.dot"),
    art!("tholos-104.sil"),
    art!("tholos-104.line"),
    art!("tholos-64.dot"),
    art!("tholos-64.sil"),
    art!("tholos-64.line"),
    art!("tholos-52.dot"),
    art!("tholos-52.sil"),
    art!("tholos-52.line"),
];

/// One of Get Started's line drawings, from `assets/welcome`, which
/// `scripts/welcome-art.py` writes.
macro_rules! welcome {
    ($name:literal) => {
        (
            concat!("welcome/", $name, ".svg"),
            include_bytes!(concat!("../assets/welcome/", $name, ".svg")).as_slice(),
        )
    };
}

/// Get Started's figures as the layers `get_started` tints: the
/// standards' flags, the two projections' sheets, the mouse and its
/// buttons, files and folders' folder.
pub(crate) const WELCOME: &[(&str, &[u8])] = &[
    welcome!("flag-iso.line"),
    welcome!("flag-ansi.line"),
    welcome!("flag-as1100.line"),
    welcome!("proj-first.paper"),
    welcome!("proj-first.edge"),
    welcome!("proj-first.line"),
    welcome!("proj-first.thin"),
    welcome!("proj-third.paper"),
    welcome!("proj-third.edge"),
    welcome!("proj-third.line"),
    welcome!("proj-third.thin"),
    welcome!("mouse.line"),
    welcome!("mouse.left"),
    welcome!("mouse.middle"),
    welcome!("mouse.right"),
    welcome!("folder.line"),
    welcome!("folder.hatch"),
    welcome!("folder.dot"),
];

/// Fonts registered at startup; the UI uses the family names below.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../assets/fonts/Cinzel-Regular.ttf"),
];

pub const SANS: &str = "IBM Plex Sans";
pub const MONO: &str = "IBM Plex Mono";
/// The brand's capitals, for names only (the start page's app and the
/// organisation's): its Regular, one of the weights it comes in.
pub const CINZEL: &str = "Cinzel";

/// The UI font with fallbacks for the key glyphs Plex lacks (⌘ ⌃ ⌥ ⇧ ↵).
/// Set once at the root; children change only the family, so the
/// fallbacks are inherited.
pub fn ui_font() -> gpui::Font {
    let mut f = gpui::font(SANS);
    f.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![
        "Lucida Grande".into(),
        "Apple Symbols".into(),
    ]));
    f
}

pub struct Assets;

/// Extensions' folders by id: their own icons are `ext/<id>/<name>.svg`,
/// read from `<folder>/icons/<name>.svg`.
static EXTENSION_DIRS: std::sync::RwLock<Vec<(String, std::path::PathBuf)>> =
    std::sync::RwLock::new(Vec::new());

/// Where each extension's icons are (its folder), set once its manifest is read.
pub fn set_extension_dirs(dirs: Vec<(String, std::path::PathBuf)>) {
    if let Ok(mut d) = EXTENSION_DIRS.write() {
        *d = dirs;
    }
}

/// An extension's icon: its own file, else the app's icon of that name.
fn extension_icon(path: &str) -> Option<Cow<'static, [u8]>> {
    let rest = path.strip_prefix("ext/")?;
    let (id, name) = rest.split_once('/')?;
    let dir = EXTENSION_DIRS
        .read()
        .ok()?
        .iter()
        .find(|(i, _)| i == id)
        .map(|(_, d)| d.clone());
    if let Some(bytes) = dir.and_then(|d| std::fs::read(d.join("icons").join(name)).ok()) {
        return Some(Cow::Owned(bytes));
    }
    let own = format!("icons/{name}");
    ICONS
        .iter()
        .find(|(p, _)| *p == own)
        .map(|(_, bytes)| Cow::Borrowed(*bytes))
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.starts_with("ext/") {
            return Ok(extension_icon(path));
        }
        Ok(ICONS
            .iter()
            .chain(LAYERS)
            .chain(ART)
            .chain(WELCOME)
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    /// Every path, extensions' icons too: GPUI registers what this lists
    /// when the app starts and loads nothing else, so an extension's own
    /// icons and the app's under its prefix are listed here
    /// ([`set_extension_dirs`] first).
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = ICONS
            .iter()
            .chain(LAYERS)
            .chain(ART)
            .chain(WELCOME)
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect();
        let dirs = EXTENSION_DIRS.read().map(|d| d.clone()).unwrap_or_default();
        for (id, dir) in dirs {
            let mut names: Vec<String> = ICONS
                .iter()
                .filter_map(|(p, _)| p.strip_prefix("icons/").map(str::to_owned))
                .collect();
            if let Ok(entries) = std::fs::read_dir(dir.join("icons")) {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.ends_with(".svg") && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            out.extend(
                names
                    .into_iter()
                    .map(|n| format!("ext/{id}/{n}"))
                    .filter(|p| p.starts_with(path))
                    .map(SharedString::from),
            );
        }
        Ok(out)
    }
}

/// The asset path of a named icon, e.g. `icon("plane")`.
pub fn icon(name: &str) -> SharedString {
    // an extension's icon comes as its path (`ext/<id>/<name>.svg`)
    if name.starts_with("ext/") {
        return name.to_owned().into();
    }
    format!("icons/{name}.svg").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_loads() {
        for (path, _) in ICONS.iter().chain(LAYERS) {
            assert!(Assets.load(path).unwrap().is_some(), "{path}");
        }
        assert!(Assets.load("icons/nope.svg").unwrap().is_none());
        // an extension's icon falls back to the app's of that name
        assert!(Assets.load("ext/none/plus.svg").unwrap().is_some());
        assert!(Assets.load("ext/none/nope.svg").unwrap().is_none());
    }
}

#[cfg(test)]
mod extension_icon_tests {
    use super::*;

    #[test]
    fn an_extensions_own_icon_loads_from_its_folder() {
        let dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions/flow");
        set_extension_dirs(vec![("flow".into(), dir)]);
        let own = Assets.load("ext/flow/play.svg").unwrap();
        assert!(own.is_some_and(|b| b.starts_with(b"<svg")));
        // listed, so GPUI's registry has them
        let listed = Assets.list("").unwrap();
        assert!(listed.iter().any(|p| p == "ext/flow/play.svg"));
        assert!(listed.iter().any(|p| p == "ext/flow/x.svg"));
    }
}
