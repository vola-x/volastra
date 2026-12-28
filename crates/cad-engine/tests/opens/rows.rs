//! The checklist's rows: one for each kind of feature, from a match over
//! [`Feature`], and one for each situation.

use super::table::Table;
use super::{copies, makers, sheets, situations, surfaces, taken};
use cad_features::Feature;

/// A row's check.
pub type Row = fn(&mut Table);

/// A row for every kind of feature. The match has no arm for the rest: a new
/// kind of feature does not compile until it has a row.
macro_rules! kinds {
    ($($kind:ident => $row:path,)*) => {
        pub fn kind_of(f: &Feature) -> &'static str {
            match f {
                $(Feature::$kind(_) => stringify!($kind),)*
            }
        }

        pub const KINDS: &[(&str, Row)] = &[$((stringify!($kind), $row)),*];
    };
}

kinds! {
    Sketch => makers::sketch,
    Extrude => makers::extrude,
    Revolve => makers::revolve,
    Hole => makers::hole,
    Loft => surfaces::loft,
    Sweep => surfaces::sweep,
    Boundary => surfaces::boundary,
    Fill => surfaces::fill,
    Fillet => makers::fillet,
    Chamfer => makers::chamfer,
    Shell => makers::shell,
    Draft => makers::draft,
    Thicken => surfaces::thicken,
    OffsetSurface => surfaces::offset_surface,
    ExtendSurface => surfaces::extend_surface,
    DeleteFace => surfaces::delete_face,
    RepairSurface => surfaces::repair_surface,
    SplitSurface => surfaces::split_surface,
    Knit => surfaces::knit,
    Cut => copies::cut,
    Combine => copies::combine,
    Mirror => copies::mirror,
    LinearPattern => copies::linear_pattern,
    CircularPattern => copies::circular_pattern,
    MoveBodies => copies::move_bodies,
    Scale => makers::scale,
    DeleteBody => makers::delete_body,
    Import => makers::import,
    Datum => makers::datum,
    ProjectedCurve => surfaces::projected_curve,
    Bridge => surfaces::bridge,
    Base => makers::base,
    BaseFlange => sheets::base_flange,
    EdgeFlange => sheets::edge_flange,
    Hem => sheets::hem,
    NormalCut => sheets::normal_cut,
    BreakCorner => sheets::break_corner,
    CornerRelief => sheets::corner_relief,
    BendNotch => sheets::bend_notch,
    SketchedBend => sheets::sketched_bend,
    Jog => sheets::jog,
    Tab => sheets::tab,
    ClosedCorner => sheets::closed_corner,
    Component => situations::component,
    Mate => situations::mate,
    ComponentPattern => situations::component_pattern,
}

pub const SITUATIONS: &[(&str, Row)] = &[
    ("A copy of a copy", situations::copy_of_a_copy),
    ("A Cut copied", taken::cut_copied),
    ("A Combine copied", taken::combine_copied),
    ("After an edit", situations::after_an_edit),
    ("Rolled back", situations::rolled_back),
    ("Suppressed and left out", situations::suppressed),
    ("Another configuration", situations::another_configuration),
    ("Saved and reopened", situations::saved),
    ("An older file", situations::older_file),
    ("Several sketches merged", situations::several_sketches),
    ("A part in an assembly", situations::in_an_assembly),
    ("The showcase", situations::showcase),
];
