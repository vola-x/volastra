//! The app's own keys: one hand on the left of the keyboard, the other on
//! the mouse. What is used most sits under the resting fingers, Shift
//! gives a key's second tool and Option its third, whatever the tool is
//! called. GPUI-free.
//!
//! Three profiles, by the parts a user makes: Solids, Surfacing and Sheet
//! Metal. They differ in a part's keys ([`Part::model`]), in a few of a
//! sketch's and in what Tab shows; everything else ([`EVERY`]) is the same
//! in all three, so a change of profile is not a new app to learn.
//!
//! A layout is whole: it starts from the keymap without its letters
//! (`Keymap::clear_letters`), so the ⌘ keys, the digits, the arrows and
//! the named keys stay as `builtin.rs` gives them. The other programs'
//! presets (`key_presets`) are changes to `builtin.rs`'s keys and know
//! nothing of these.
//!
//! What to keep when changing one:
//! - F is Find everywhere, inside a tool too.
//! - A drawing tool's bare key is bound for every context (`None`): a part,
//!   an assembly and a drawing bind that letter to a tool of their own,
//!   which wins there, and its Option key starts it from a part.
//! - No Ctrl and letter: on a PC, Ctrl is ⌘. No ⌥E, ⌥N, ⌥U or ⌥I, which a
//!   Mac waits on to accent the next letter.

use cad_commands::{FEATURE_TOOL, FREE_MODEL, FREE_TOOL, TRANSFORM_TOOL};

/// A chord and the command it runs.
type Key = (&'static str, &'static str);
/// A keymap context (`None`: everywhere) and its keys.
type Block = (Option<&'static str>, &'static [Key]);

/// What one profile has of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Solids,
    Surfacing,
    SheetMetal,
}

impl Part {
    /// Every key of the layout: its context, chord and command.
    pub fn keys(self) -> impl Iterator<Item = (Option<&'static str>, Key)> {
        let own: [Block; 3] = [
            (None, self.everywhere()),
            (Some("model"), self.model()),
            (Some("sketch"), self.sketch()),
        ];
        EVERY
            .iter()
            .copied()
            .chain(own)
            .flat_map(|(context, keys)| keys.iter().map(move |k| (context, *k)))
    }

    /// The drawing tools, each bare for a sketch and with Option from a
    /// part, and the profile's other view of the model on Tab.
    fn everywhere(self) -> &'static [Key] {
        const TWO_D: &[Key] = &[
            ("w", "sketch.rectangle_center"),
            ("alt-w", "sketch.rectangle_center"),
            ("s", "sketch.rectangle"),
            ("alt-s", "sketch.rectangle"),
            ("g", "sketch.arc_three_point"),
            ("alt-g", "sketch.arc_three_point"),
            ("tab", "evaluate.wireframe"),
        ];
        const SHEET: &[Key] = &[
            ("w", "sketch.rectangle_center"),
            ("alt-w", "sketch.rectangle_center"),
            ("s", "sketch.rectangle"),
            ("alt-s", "sketch.rectangle"),
            ("g", "sketch.arc_three_point"),
            ("alt-g", "sketch.arc_three_point"),
            ("tab", "view.toggle_flat_pattern"),
        ];
        const CURVES: &[Key] = &[
            ("w", "sketch.spline"),
            ("alt-w", "sketch.spline"),
            ("s", "sketch.bezier"),
            ("alt-s", "sketch.bezier"),
            ("g", "sketch.bridge"),
            ("alt-g", "sketch.bridge"),
            ("tab", "view.toggle_zebra"),
        ];
        match self {
            Part::Solids => TWO_D,
            Part::Surfacing => CURVES,
            Part::SheetMetal => SHEET,
        }
    }

    /// A part's keys, no tool running and no sketch open.
    fn model(self) -> &'static [Key] {
        match self {
            Part::Solids => &[
                ("q", "feature.hole"),
                ("shift-q", "feature.shell"),
                ("w", "feature.revolve"),
                ("shift-w", "feature.cut_revolve"),
                ("e", "feature.extrude"),
                ("shift-e", "feature.cut"),
                ("r", "feature.mirror"),
                ("t", "feature.linear_pattern"),
                ("shift-t", "feature.circular_pattern"),
                ("a", "feature.plane"),
                ("shift-a", "feature.axis"),
                ("s", "sketch.new"),
                ("shift-s", "sketch.new_3d"),
                ("d", "feature.fillet"),
                ("shift-d", "feature.chamfer"),
                ("g", "transform.move"),
                ("shift-g", "transform.rotate"),
                ("z", "evaluate.measure"),
                ("shift-z", "evaluate.mass_properties"),
                ("shift-x", "feature.delete_face"),
                ("c", "evaluate.section_view"),
                ("b", "feature.combine"),
                ("shift-b", "feature.cut_bodies"),
            ],
            Part::Surfacing => &[
                ("q", "feature.offset_surface"),
                ("shift-q", "feature.thicken"),
                ("w", "feature.surface_sweep"),
                ("shift-w", "feature.surface_revolve"),
                ("e", "feature.surface_extrude"),
                ("shift-e", "feature.extrude"),
                ("r", "feature.knit"),
                ("shift-r", "feature.extend_surface"),
                ("t", "feature.cut_bodies"),
                ("shift-t", "feature.split_surface"),
                ("a", "feature.velar"),
                ("shift-a", "feature.plane"),
                ("s", "sketch.new_3d"),
                ("shift-s", "sketch.new"),
                ("d", "feature.loft"),
                ("shift-d", "feature.boundary"),
                ("g", "transform.move"),
                ("shift-g", "transform.rotate"),
                ("z", "evaluate.measure"),
                ("shift-z", "evaluate.section_view"),
                ("shift-x", "feature.delete_face"),
                ("c", "feature.fillet"),
                ("shift-c", "feature.chamfer"),
                ("b", "feature.combine"),
                ("shift-b", "feature.mirror"),
            ],
            Part::SheetMetal => &[
                ("q", "feature.hole"),
                ("shift-q", "feature.plane"),
                ("w", "feature.normal_cut"),
                ("shift-w", "feature.bend_notch"),
                ("e", "feature.extrude"),
                ("shift-e", "feature.cut"),
                ("r", "feature.mirror"),
                ("t", "feature.linear_pattern"),
                ("shift-t", "feature.circular_pattern"),
                ("a", "feature.edge_flange"),
                ("shift-a", "feature.base_flange"),
                ("s", "sketch.new"),
                ("shift-s", "sketch.new_3d"),
                ("d", "feature.break_corner"),
                ("shift-d", "feature.corner_relief"),
                ("g", "transform.move"),
                ("shift-g", "transform.rotate"),
                ("z", "evaluate.measure"),
                ("shift-z", "evaluate.mass_properties"),
                ("shift-x", "feature.delete_face"),
                ("c", "feature.hem"),
                ("shift-c", "evaluate.section_view"),
                ("b", "evaluate.bends"),
                ("shift-b", "evaluate.sheet_checks"),
            ],
        }
    }

    /// Shift with a drawing tool's key draws construction geometry; where
    /// Surfacing has curves on S, W and G, Shift gives the shapes the
    /// other profiles have there.
    fn sketch(self) -> &'static [Key] {
        match self {
            Part::Surfacing => &[
                ("shift-w", "sketch.rectangle_center"),
                ("shift-s", "sketch.rectangle"),
                ("shift-g", "sketch.arc_three_point"),
            ],
            Part::Solids | Part::SheetMetal => &[
                ("shift-w", "sketch.construction_rectangle_center"),
                ("shift-s", "sketch.construction_rectangle"),
                ("shift-g", "sketch.construction_arc"),
            ],
        }
    }
}

/// The keys every profile has.
const EVERY: &[Block] = &[
    (
        None,
        &[
            ("f", "window.palette"),
            ("shift-f", "view.fit"),
            ("shift-space", "view.fit_selection"),
            ("x", "edit.delete"),
            ("q", "sketch.point"),
            ("alt-q", "sketch.point"),
            ("a", "sketch.line"),
            ("alt-a", "sketch.line"),
            ("c", "sketch.circle"),
            ("alt-c", "sketch.circle"),
        ],
    ),
    (
        Some("model"),
        &[
            ("v", "selection.hide"),
            ("shift-v", "selection.isolate"),
            ("alt-v", "selection.show_all"),
        ],
    ),
    // no sketches to start in Freeform: the Curves are drawn at once
    (
        Some(FREE_MODEL),
        &[
            ("s", "sketch.bezier"),
            ("shift-s", "sketch.spline"),
            ("alt-d", "constraint.dimension"),
            ("alt-t", "sketch.trim"),
            ("alt-z", "sketch.construction"),
        ],
    ),
    (
        Some(FEATURE_TOOL),
        &[
            ("q", "feature.option_add"),
            ("w", "feature.option_cut"),
            ("r", "feature.option_reverse"),
            ("t", "feature.option_through_all"),
            ("a", "feature.option_up_to_next"),
            ("s", "feature.option_surface"),
            ("d", "feature.option_two_directions"),
            ("c", "feature.option_mid_plane"),
            ("shift-q", "feature.option_smaller"),
            ("shift-w", "feature.option_larger"),
        ],
    ),
    (
        Some(FREE_TOOL),
        &[
            ("x", "feature.direction_x"),
            ("y", "feature.direction_y"),
            ("z", "feature.direction_z"),
        ],
    ),
    // C is Y's, between X and V, for the left hand
    (
        Some(TRANSFORM_TOOL),
        &[
            ("w", "transform.orientation"),
            ("s", "transform.drive_uniform"),
            ("d", "transform.freestyle"),
            ("g", "transform.drive_free"),
            ("x", "transform.drive_x"),
            ("c", "transform.drive_y"),
            ("y", "transform.drive_y"),
            ("z", "transform.drive_z"),
            ("shift-x", "transform.drive_yz"),
            ("shift-c", "transform.drive_xz"),
            ("shift-y", "transform.drive_xz"),
            ("shift-z", "transform.drive_xy"),
            ("v", "transform.place_pivot"),
            ("alt-v", "transform.clear_pivot"),
        ],
    ),
    // E is the model's, which extrudes the open sketch
    (
        Some("sketch"),
        &[
            ("r", "sketch.project"),
            ("shift-r", "sketch.intersection_curve"),
            ("t", "sketch.trim"),
            ("shift-t", "sketch.extend"),
            ("shift-a", "sketch.construction_line"),
            ("d", "constraint.dimension"),
            ("shift-d", "sketch.fillet"),
            ("z", "sketch.construction"),
            ("shift-c", "sketch.construction_circle"),
            ("b", "sketch.offset"),
            ("shift-b", "sketch.mirror"),
            ("alt-q", "constraint.parallel"),
            ("alt-w", "constraint.perpendicular"),
            ("alt-r", "constraint.tangent"),
            ("alt-a", "constraint.horizontal"),
            ("alt-s", "constraint.vertical"),
            ("alt-d", "constraint.equal"),
            ("alt-f", "constraint.coincident"),
            ("alt-g", "constraint.midpoint"),
            ("alt-z", "constraint.symmetric"),
            ("alt-x", "constraint.collinear"),
            ("alt-c", "constraint.concentric"),
            ("alt-b", "constraint.curvature"),
        ],
    ),
    (
        Some("assembly"),
        &[
            ("tab", "evaluate.wireframe"),
            ("q", "assembly.suppress_component"),
            ("w", "assembly.fix"),
            ("shift-w", "assembly.float"),
            ("e", "assembly.edit_in_context"),
            ("shift-e", "assembly.open_part"),
            ("r", "assembly.grab_rotate"),
            ("t", "assembly.linear_pattern"),
            ("shift-t", "assembly.circular_pattern"),
            ("a", "assembly.mate"),
            ("s", "assembly.insert"),
            ("shift-s", "assembly.insert_browse"),
            ("d", "assembly.transparent"),
            ("g", "assembly.grab_move"),
            ("z", "evaluate.measure"),
            ("shift-z", "evaluate.mass_properties"),
            ("c", "evaluate.section_view"),
            ("shift-c", "evaluate.interference"),
            ("v", "assembly.hide"),
            ("shift-v", "assembly.isolate"),
            ("alt-v", "assembly.show_all"),
            ("b", "assembly.toggle_planes"),
        ],
    ),
    (
        Some("assembly.mate"),
        &[
            ("a", "mate.align"),
            ("s", "mate.flip"),
            ("d", "mate.align_axes"),
        ],
    ),
    (
        Some("drawing"),
        &[
            ("q", "annotate.intersection"),
            ("w", "annotate.centre_mark"),
            ("shift-w", "annotate.centreline"),
            ("e", "annotate.note"),
            ("shift-e", "note.add_leader"),
            ("r", "annotate.reattach"),
            ("t", "annotate.balloon"),
            ("shift-t", "annotate.auto_balloon"),
            ("a", "drawing.projected_view"),
            ("shift-a", "drawing.model_view"),
            ("alt-a", "drawing.line"),
            ("s", "drawing.section_view"),
            ("shift-s", "drawing.detail_view"),
            ("alt-s", "drawing.rectangle"),
            ("d", "annotate.smart_dimension"),
            ("shift-d", "annotate.aligned"),
            ("g", "drawing.grab"),
            ("alt-g", "drawing.arc"),
            ("alt-c", "drawing.circle"),
            ("v", "drawing.toggle_hidden_lines"),
            ("shift-v", "drawing.toggle_tangent_edges"),
            ("b", "annotate.bom"),
            ("shift-b", "annotate.bend_table"),
        ],
    ),
    (
        Some("drawing.dimension"),
        &[
            ("q", "dimension.far_side"),
            ("w", "dimension.measure_vertical"),
            ("r", "dimension.reflex"),
            ("t", "dimension.cycle_text"),
            ("a", "dimension.measure_aligned"),
            ("s", "dimension.measure_horizontal"),
            ("d", "dimension.measure_smart"),
            ("g", "dimension.flip_arrows"),
            ("z", "dimension.toggle_text_place"),
            ("c", "dimension.toggle_diameter"),
        ],
    ),
    (
        Some("drawing.section"),
        &[("s", "section.flip"), ("a", "section.toggle_alignment")],
    ),
    (
        Some("drawing.projected"),
        &[("a", "projected.toggle_alignment")],
    ),
];
