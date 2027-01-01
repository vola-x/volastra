//! How an icon is drawn: one colour, or coloured, and how large.
//! GPUI-free: `kit::ic` asks this module what to draw and draws it.
//!
//! Coloured, a tool's icon is its family's colour from the theme
//! (`IconTokens`): the icon's shapes filled with it at `fill_alpha`, the
//! outline leaning from the text's colour to it by `outline_mix` (wholly, the
//! developer found a solid tool's orange too loud in the app), and a second
//! colour, the reference one, on an axis or a plane drawn inside a tool's icon
//! (Revolve's axis, Mirror's plane) and on what a solid tool does (Extrude's
//! arrow, Fillet's round, a pattern's direction): for the look over a strict
//! meaning. Material a tool takes away is a hole in the fill, never a colour.
//! GPUI tints an SVG with one colour, so each icon is up to three one-colour
//! layers stacked: `icons/colour/<name>.fill.svg` under the outline, and for
//! an icon with a second colour `<name>.line.svg` (the outline without it)
//! under `<name>.ref.svg`. Plain, the icon's own file alone, as before.
//!
//! The colour follows the icon, not the command: an icon names one family
//! wherever it shows, so a tool has a picture of its own where it would
//! otherwise draw another family's: the sketch's
//! Point, Fillet, Chamfer, Mirror, transforms and patterns, the surfaces'
//! Revolve, Sweep and Loft, an assembly's Insert, Move, Rotate, Fix, Float,
//! Mate and Lock, Iso, a solid's Chamfer and the cuts drawn as their bosses
//! are, what they take away dashed. The mates alone draw the relations'
//! glyphs, the same idea, under names of their own (`ALIASES`). Basic icons
//! (chevrons, the window's, the PDM's, Hide, Open, Export) are in no
//! family and draw as before whichever look is set.
//!
//! Only an icon drawn in a text colour takes its family's (`Paint::of`):
//! the accent (a tool running) keeps the family's fill under an accent
//! outline, the error colour (a feature that failed) makes all of it red,
//! and the faint colour (greyed, suppressed, rolled back) and any other
//! (a glyph in the view's own colours) draw it as before.

use cad_theme::{Rgba, Theme};
use cad_words::ui::icon_look as words;

/// Settings › Appearance › Icons: one colour, or each family's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconStyle {
    Plain,
    Coloured,
}

/// Settings › Appearance › Icons: how large icons are against their
/// boxes, which keep their size (Density sizes both).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconSize {
    Small,
    Standard,
    Large,
}

impl IconSize {
    pub const ALL: [IconSize; 3] = [IconSize::Small, IconSize::Standard, IconSize::Large];

    pub fn from_id(id: &str) -> IconSize {
        match id {
            "small" => IconSize::Small,
            "large" => IconSize::Large,
            _ => IconSize::Standard,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            IconSize::Small => "small",
            IconSize::Standard => "standard",
            IconSize::Large => "large",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            IconSize::Small => words::SMALL.text(),
            IconSize::Standard => words::STANDARD.text(),
            IconSize::Large => words::LARGE.text(),
        }
    }

    /// Against Standard: Large still fits a small button's cell and a
    /// tree row at Compact density.
    pub fn factor(self) -> f32 {
        match self {
            IconSize::Small => 0.85,
            IconSize::Standard => 1.0,
            IconSize::Large => 1.2,
        }
    }
}

/// What a tool's icon is about, and so its colour (`IconTokens`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Sketch,
    Solid,
    Reference,
    Surface,
    Sheet,
    Annotation,
    /// An assembly and its mates; its components are `Solid`.
    Assembly,
    /// Tools that change nothing in the part: a grey fill, the outline
    /// as asked.
    Neutral,
}

impl Family {
    fn colour(self, t: &Theme) -> Rgba {
        let i = &t.icon;
        match self {
            Family::Sketch => i.sketch,
            Family::Solid => i.solid,
            Family::Reference => i.reference,
            Family::Surface => i.surface,
            Family::Sheet => i.sheet,
            Family::Annotation => i.annotation,
            Family::Assembly => i.assembly,
            Family::Neutral => i.neutral,
        }
    }
}

/// An icon's coloured look: its family, whether it has a fill layer and
/// whether a reference line is drawn apart (`<name>.line.svg` and
/// `<name>.ref.svg`), the layers named by its picture's name
/// (`base_of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub family: Family,
    pub fill: bool,
    pub reference: bool,
}

/// The mates' names for the relations' glyphs (`assets::ICONS`): the same
/// idea, coloured as the assembly's.
pub const ALIASES: [(&str, &str); 7] = [
    ("mate-coincident", "rel-coincident"),
    ("mate-parallel", "rel-parallel"),
    ("mate-perpendicular", "rel-perpendicular"),
    ("mate-tangent", "rel-tangent"),
    ("mate-concentric", "rel-concentric"),
    ("mate-distance", "dimension"),
    ("mate-angle", "d-angle"),
];

/// The picture an icon's name draws: an alias's, else its own.
pub fn base_of(name: &str) -> &str {
    ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map(|(_, base)| *base)
        .unwrap_or(name)
}

/// Each coloured icon: its family and its layers (F a fill, R a reference
/// line drawn apart). Every layer named here is in `assets::LAYERS`
/// (`tests::every_layer_is_compiled_in`).
pub fn look(name: &str) -> Option<Look> {
    use Family::*;
    const F: u8 = 1;
    const R: u8 = 2;
    let (family, layers) = match name {
        // Sketch: New Sketch, the drawing tools, relations, dimensions
        "sketch"
        | "edit-sketch"
        | "rect"
        | "rect-center"
        | "circle"
        | "ellipse"
        | "polygon"
        | "sketch-text"
        | "slot"
        | "bezier"
        | "control-points"
        | "insert-point"
        | "check-sketch"
        | "rel-fix"
        | "rel-concentric"
        | "rel-coincident"
        | "rel-on-curve"
        | "rel-on-plane"
        | "rel-pierce"
        | "rel-tangent"
        | "intersections"
        | "sketch-point"
        | "sketch-fillet"
        | "sketch-chamfer"
        | "sketch-linear-pattern"
        | "sketch-circular-pattern"
        | "sketch-move"
        | "sketch-copy"
        | "sketch-scale" => (Sketch, F),
        "sketch-mirror" => (Sketch, R),
        "sketch-3d" | "sketch-bridge" | "line" | "arc3" | "arc-center" | "partial-ellipse"
        | "spline" | "construction" | "project" | "intersection-curve" | "trim" | "trim-corner"
        | "trim-inside" | "trim-outside" | "extend" | "offset" | "dimension" | "degree-up"
        | "degree-down" | "curvature-comb" | "split" | "sketch-explode" | "sketch-entity"
        | "relation" | "rel-collinear" | "rel-curvature" | "rel-flow" | "rel-equal"
        | "rel-horizontal" | "rel-midpoint" | "rel-parallel" | "rel-perpendicular"
        | "rel-symmetric" | "rel-vertical" | "rel-x-horizontal" | "rel-x-vertical"
        | "rel-y-horizontal" | "rel-y-vertical" | "rel-z-horizontal" | "rel-z-vertical"
        | "sketch-rotate" => (Sketch, 0),
        // Solids: what makes, changes or moves a solid body, what the tool
        // does in the second colour (Extrude's arrow, Fillet's round)
        "boss" | "cut" | "sweep" | "loft" | "fillet" | "chamfer" | "shell" | "draft" | "hole"
        | "linear-pattern" | "circular-pattern" | "combine" | "cut-bodies" | "move-bodies"
        | "scale-bodies" | "delete-body" | "import-bodies" | "revolve" | "mirror" => (Solid, F | R),
        "solid" => (Solid, F),
        // a cut drawn as its boss is, what it takes away dashed and empty
        "cut-revolve" | "cut-sweep" | "cut-loft" => (Solid, R),
        // a part, and an assembly's components: Insert puts parts in,
        // Move and Rotate move them
        "insert-component"
        | "component-move"
        | "component-rotate"
        | "component-linear-pattern"
        | "component-circular-pattern"
        | "exploded-view"
        | "collapse-view"
        | "auto-explode"
        | "make-sub-assembly"
        | "dissolve-sub-assembly" => (Solid, F | R),
        "part" | "start-part" | "algo-part" => (Solid, F),
        // an assembly and its mates
        "start-assembly" | "mate" | "mate-coincident" | "mate-tangent" | "mate-concentric"
        | "mate-lock" | "fix" | "float" | "flexible" | "rigid" => (Assembly, F),
        "mate-parallel" | "mate-perpendicular" | "mate-distance" | "mate-angle" => (Assembly, 0),
        // a drawing's views of the part
        "d-std3" | "d-projected" | "d-section" | "d-detail" | "d-view" => (Solid, F),
        "d-brk" => (Solid, 0),
        // Reference geometry
        "plane" | "point" | "origin" | "reference-image" => (Reference, F),
        "axis" => (Reference, 0),
        // Surfaces
        "surface" | "boundary" | "fill-surface" | "velar" | "knit" | "thicken"
        | "offset-surface" | "extend-surface" | "delete-face" | "repair-surface"
        | "split-surface" | "surface-sweep" | "surface-loft" => (Surface, F),
        "surface-revolve" => (Surface, R),
        "projected-curve" | "bridge-curve" | "cut-thicken" => (Surface, 0),
        // Sheet metal
        "base-flange" | "edge-flange" | "hem" | "break-corner" | "corner-relief" | "bend-notch"
        | "sketched-bend" | "jog" | "sheet-tab" | "closed-corner" | "flat-pattern" => (Sheet, F),
        "normal-cut" | "bend-data" | "sheet-checks" => (Sheet, 0),
        // a drawing's annotations, and their styles (the Styles tab)
        "d-rdim" | "d-ddim" | "d-balloon" | "d-auto-balloon" | "d-note" | "d-centre" | "d-bom"
        | "d-hatch" | "d-new-revision" | "d-revision-table" | "d-revision-cloud"
        | "d-revision-mark" | "d-weld" | "d-tolerance" | "d-datum" => (Annotation, F),
        "d-dim" | "d-hdim" | "d-vdim" | "d-adim" | "d-centreline" | "d-intersection" | "d-font"
        | "d-hole" | "d-linework" | "d-surface-finish" => (Annotation, 0),
        // the view's Wireframe: see-through, no fill
        "wireframe" => (Neutral, 0),
        // Evaluate and View, a sheet's format: grey
        "measure" | "mass" | "section-view" | "draft-analysis" | "interference" | "view-front"
        | "view-top" | "performance" | "view-right" | "normal" | "perspective" | "edges"
        | "render" | "mountain" | "grid" | "shadows" | "d-sheet" | "d-add-sheet" | "d-format"
        | "d-edit-format" | "d-drawing" | "d-field" | "d-picture" | "d-symbol" | "d-print"
        | "d-print-sheet" | "start-drawing" | "view-iso" => (Neutral, F),
        _ => return None,
    };
    Some(Look {
        family,
        fill: layers & F != 0,
        reference: layers & R != 0,
    })
}

/// The colours to draw one icon in, layer by layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub outline: Rgba,
    pub fill: Option<Rgba>,
    pub reference: Rgba,
}

impl Paint {
    /// How `name` asked for in `color` is drawn coloured: `None` as
    /// before (an icon of no family, or one greyed, or in a colour of its
    /// own).
    pub fn of(name: &str, color: Rgba, t: &Theme) -> Option<(Look, Paint)> {
        let look = look(name)?;
        let ui = &t.ui;
        let family = look.family.colour(t);
        // a theme from before the icon tokens: one colour
        if family.a == 0.0 {
            return None;
        }
        let alpha = t.icon.fill_alpha;
        let fill = |c: Rgba| look.fill.then(|| c.with_alpha(alpha));
        // the line leans from the text's colour to its own, the fill
        // carrying the family (`outline_mix`)
        let lean = |text: Rgba, own: Rgba| text.mix(own, t.icon.outline_mix);
        let paint = if color == ui.text || color == ui.text_muted || color == ui.text_strong {
            Paint {
                // grey tools keep the text's outline over their grey fill
                outline: if look.family == Family::Neutral {
                    color
                } else {
                    lean(color, family)
                },
                fill: fill(family),
                reference: lean(color, t.icon.reference),
            }
        } else if color == ui.accent {
            // running: the accent outline over its colour
            Paint {
                outline: color,
                fill: fill(family),
                reference: lean(ui.text, t.icon.reference),
            }
        } else if color == ui.error {
            // failed: all of it in the error colour
            Paint {
                outline: color,
                fill: fill(color),
                reference: color,
            }
        } else {
            return None;
        };
        Some((look, paint))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        cad_theme::builtin::theme("tokyo-night").unwrap()
    }

    #[test]
    fn a_tool_takes_its_familys_colour_in_a_text_colour() {
        let t = theme();
        let (look, p) = Paint::of("boss", t.ui.text, &t).unwrap();
        let mix = t.icon.outline_mix;
        assert_eq!(look.family, Family::Solid);
        // the line leans to the family, the fill carries it, and what the
        // tool does (Extrude's arrow) is in the second colour
        assert_eq!(p.outline, t.ui.text.mix(t.icon.solid, mix));
        assert_eq!(p.fill, Some(t.icon.solid.with_alpha(t.icon.fill_alpha)));
        assert!(look.reference);
        assert_eq!(p.reference, t.ui.text.mix(t.icon.reference, mix));
        // the tree's muted rows lean from their own colour
        let muted = Paint::of("boss", t.ui.text_muted, &t).unwrap().1;
        assert_eq!(muted.outline, t.ui.text_muted.mix(t.icon.solid, mix));
        assert_eq!(muted.fill, p.fill);
    }

    #[test]
    fn outline_mix_runs_from_look_a_to_look_b() {
        let mut t = theme();
        t.icon.outline_mix = 1.0;
        let b = Paint::of("fillet", t.ui.text, &t).unwrap().1;
        assert_eq!(b.outline, t.icon.solid);
        assert_eq!(b.reference, t.icon.reference);
        t.icon.outline_mix = 0.0;
        let a = Paint::of("fillet", t.ui.text, &t).unwrap().1;
        assert_eq!(a.outline, t.ui.text);
        assert_eq!(a.fill, b.fill);
    }

    #[test]
    fn running_failed_greyed_and_other_colours() {
        let t = theme();
        let run = Paint::of("revolve", t.ui.accent, &t).unwrap().1;
        assert_eq!(run.outline, t.ui.accent);
        assert_eq!(run.fill, Some(t.icon.solid.with_alpha(t.icon.fill_alpha)));
        assert_eq!(
            run.reference,
            t.ui.text.mix(t.icon.reference, t.icon.outline_mix)
        );
        let failed = Paint::of("fillet", t.ui.error, &t).unwrap().1;
        assert_eq!(failed.outline, t.ui.error);
        assert_eq!(failed.fill, Some(t.ui.error.with_alpha(t.icon.fill_alpha)));
        // greyed, and a glyph in the view's own colour: as before
        assert!(Paint::of("boss", t.ui.text_faint, &t).is_none());
        assert!(Paint::of("rel-tangent", t.cad.sketch_constraint_glyph, &t).is_none());
    }

    #[test]
    fn grey_tools_keep_the_text_outline_and_others_stay_plain() {
        let t = theme();
        let p = Paint::of("measure", t.ui.text, &t).unwrap().1;
        assert_eq!(p.outline, t.ui.text);
        assert_eq!(p.fill, Some(t.icon.neutral.with_alpha(t.icon.fill_alpha)));
        assert!(Paint::of("chevron-down", t.ui.text, &t).is_none());
        // basic icons, and the pictures an assembly's tools borrow, as
        // themselves elsewhere
        assert!(Paint::of("lock", t.ui.text, &t).is_none());
        assert!(Paint::of("move", t.ui.text, &t).is_none());
        assert!(Paint::of("plus", t.ui.text, &t).is_none());
    }

    #[test]
    fn an_assembly_its_mates_and_its_components() {
        let t = theme();
        let family = |name: &str| look(name).map(|l| l.family);
        assert_eq!(family("start-assembly"), Some(Family::Assembly));
        assert_eq!(family("mate-parallel"), Some(Family::Assembly));
        assert_eq!(family("fix"), Some(Family::Assembly));
        assert_eq!(family("part"), Some(Family::Solid));
        assert_eq!(family("component-move"), Some(Family::Solid));
        assert_eq!(family("view-iso"), Some(Family::Neutral));
        let fix = Paint::of("fix", t.ui.text, &t).unwrap().1;
        assert_eq!(
            fix.outline,
            t.ui.text.mix(t.icon.assembly, t.icon.outline_mix)
        );
        assert_eq!(base_of("fix"), "fix");
    }

    #[test]
    fn aliases_draw_their_pictures() {
        // a mate draws the relation it is like, in the assembly's colour
        assert_eq!(base_of("mate-parallel"), "rel-parallel");
        assert_eq!(look("mate-parallel").unwrap().family, Family::Assembly);
        assert_eq!(look("rel-parallel").unwrap().family, Family::Sketch);
        // the sketch's tools have pictures of their own
        assert_eq!(base_of("sketch-mirror"), "sketch-mirror");
        assert_eq!(look("sketch-mirror").unwrap().family, Family::Sketch);
    }

    #[test]
    fn every_layer_is_compiled_in() {
        for (name, _) in crate::assets::ICONS {
            let name = name
                .strip_prefix("icons/")
                .and_then(|n| n.strip_suffix(".svg"))
                .unwrap();
            let Some(look) = look(name) else { continue };
            let has = |layer: &str| {
                crate::assets::LAYERS
                    .iter()
                    .any(|(p, _)| *p == format!("icons/colour/{}.{layer}.svg", base_of(name)))
            };
            assert_eq!(has("fill"), look.fill, "{name}'s fill");
            assert_eq!(has("ref"), look.reference, "{name}'s reference line");
            assert_eq!(has("line"), look.reference, "{name}'s outline without it");
        }
    }
}
