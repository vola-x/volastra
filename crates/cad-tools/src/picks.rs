//! What can be picked: the kinds a
//! click in the view, the tree or the Outliner may hand an input, some
//! narrowed by a qualifier, and the named sets every input names. One
//! check ([`Picks::check`]) says whether a set takes an [`Element`] and,
//! when not, why, in its qualifier's words.
//!
//! `Picks` came here from `cad-ui` with every field and set as it was. Its
//! fields are this crate's alone: a set is written here, once, and named
//! everywhere else; the view asks a set what it looks for
//! ([`Picks::looks_for`]) and whether it takes an element ([`Picks::check`]).
//! `make check` refuses a `fn picks` choosing what the view takes outside
//! this crate (`scripts/check-tools.sh`).

use cad_core::ids::ElementKind;
use cad_words::tools::picks as words;
use serde::{Deserialize, Serialize};

/// What the view picks while an input takes clicks: kinds that are taken
/// whole (a kind's flag), some narrowed by qualifiers (`flat_faces`,
/// `round_faces`, `straight_edges`, `straight_curves`: only those shapes;
/// none set, any) or widened (`reference`: construction geometry too).
///
/// A face picked stands for itself where `faces` is set, else for its
/// body where `bodies` is, else for the feature that made it where
/// `features` is ([`Taken`]); a set taking faces as faces takes bodies
/// and features by their rows only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Picks {
    /// Whole sketches, by their geometry.
    pub(crate) sketches: bool,
    /// Single curves of shown sketches (a boundary's or a fill's edges),
    /// and the 3D curves no body holds (Projected Curve's).
    pub(crate) curves: bool,
    /// Closed regions of shown sketches.
    pub(crate) regions: bool,
    /// Planes, standard or made.
    pub(crate) planes: bool,
    pub(crate) faces: bool,
    /// Faces only when flat (a sketch goes on one).
    pub(crate) flat_faces: bool,
    pub(crate) edges: bool,
    /// Vertices, and the points of shown sketches.
    pub(crate) vertices: bool,
    /// Reference axes made in the part. The view picks
    /// the part's reference points wherever this is set
    /// (`refgeom_view::at`), as it did when this field took both; it
    /// reads `points` once it follows the active input (step 3).
    pub(crate) axes: bool,
    /// A sketch's construction (reference) curves and their points, where
    /// what is picked only places or orients something: a plane, an axis,
    /// a direction, where an end stops. Never where it becomes geometry (a
    /// profile, a path, a guide, a boundary's curve): there they neither
    /// light nor pick, as if not there, and the curve or the model behind
    /// takes the click.
    pub(crate) reference: bool,
    /// Faces only when round: with an axis (a cylinder, cone, torus or
    /// turned surface). With `flat_faces` too, flat or round.
    pub(crate) round_faces: bool,
    /// Model edges only when straight.
    pub(crate) straight_edges: bool,
    /// Sketch curves (and 3D curves) only when straight: a line.
    pub(crate) straight_curves: bool,
    /// Model edges only when round: a circle or an arc of one.
    pub(crate) round_edges: bool,
    /// Sketch curves (and 3D curves) only when round: a circle or an
    /// arc. Inside a sketch, the model's and other sketches' curves are
    /// seen projected into it, where a circle at an angle is an ellipse:
    /// one with a centre counts.
    pub(crate) round_curves: bool,
    /// Inside a sketch: only the open sketch's own curves and points,
    /// what a sketch tool copies or changes (a sketch pattern's
    /// entities); nothing of the model's or of another sketch's, which the
    /// view looks past. A set never used inside a sketch leaves it unset.
    pub(crate) own: bool,
    /// Reference points made in the part, and the origin.
    pub(crate) points: bool,
    /// Bodies, each by a face of it or its row in the Outliner.
    pub(crate) bodies: bool,
    /// Features, each by a face it made or its row in the tree.
    pub(crate) features: bool,
    /// Places on a flat face, each where the face was clicked (a hole's
    /// centre): a position, not an element of the model.
    pub(crate) places: bool,
    /// The copies a running tool makes, each by its dot in the view (a
    /// pattern's instances, to leave out).
    pub(crate) instances: bool,
    /// An assembly's components whole, each by its row in the tree (what
    /// Lock holds).
    pub(crate) components: bool,
    /// A 3D sketch's curves, Freeform's Curves' (which the view takes as
    /// edges), where a body's edges are not: Cut's tool,
    /// so the view still takes a face beside its edges for the bodies and
    /// pieces clicked with it. Where `edges` is set they are taken already.
    pub(crate) space_curves: bool,
}

/// The kinds the model's selection takes (the
/// selection modes: 1 control points, 2 edges and curves, 3 faces and
/// regions, 4 solids and sheets, 5 every kind): any of them on together,
/// so switches, never one of several. [`Picks::filtered`] narrows a set by
/// it. Groups (6) is no kind but a layer over them: what is
/// clicked stands for the lowest group it is in, and every group below
/// that (`cad_core::groups`); on alone, anything grouped is taken by
/// its group and nothing else is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Filter {
    /// A body's vertices, a sketch's (and the Curves') points.
    pub points: bool,
    /// A body's edges, the curves of sketches and of the Curves.
    pub edges: bool,
    /// A body's faces, a sketch's regions.
    pub faces: bool,
    /// Bodies whole, solid or surface: a face clicked stands for its body
    /// while faces are off.
    pub bodies: bool,
    /// What is clicked stands for its group (6): the
    /// app's to work out, the view finding what it would without it.
    pub groups: bool,
}

impl Filter {
    /// Every kind: the set as it is.
    pub const ALL: Filter = Filter {
        points: true,
        edges: true,
        faces: true,
        bodies: true,
        groups: false,
    };

    /// Groups alone (6): what is grouped, by its group.
    pub const GROUPS: Filter = Filter {
        points: false,
        edges: false,
        faces: false,
        bodies: false,
        groups: true,
    };

    /// Nothing on: what a place has of no kind (a box taking only places).
    pub const NONE: Filter = Filter {
        points: false,
        edges: false,
        faces: false,
        bodies: false,
        groups: false,
    };

    /// Every kind with groups: what a part's model has, no tool running.
    pub const EVERY: Filter = Filter {
        groups: true,
        ..Filter::ALL
    };

    /// The filter in effect in a place that has `here`'s kinds (each of them on
    /// there), the filter set being this one (the filter applies everywhere a
    /// click selects): this one narrowed to them; where that leaves nothing on,
    /// every kind the place has, so no place is left taking nothing (Faces
    /// alone set in the model, a sketch open takes its points and curves).
    pub fn within(self, here: Filter) -> Filter {
        let f = Filter {
            points: self.points && here.points,
            edges: self.edges && here.edges,
            faces: self.faces && here.faces,
            bodies: self.bodies && here.bodies,
            groups: self.groups && here.groups,
        };
        if f.any_kind() || f.groups {
            f
        } else {
            Filter {
                groups: false,
                ..here
            }
        }
    }

    /// The filter set after a change made in a place that has `here`'s
    /// kinds, where the filter in effect became `now`: those kinds as `now`
    /// has them, the others as this one had them, for the places that have
    /// them. So a kind turned off in a sketch is off in the model too, and
    /// Bodies, which a sketch takes only once the filter is set to them there,
    /// stays as it was.
    pub fn changed_within(self, here: Filter, now: Filter) -> Filter {
        let pick = |has: bool, new: bool, old: bool| if has { new } else { old };
        Filter {
            points: pick(here.points, now.points, self.points),
            edges: pick(here.edges, now.edges, self.edges),
            faces: pick(here.faces, now.faces, self.faces),
            bodies: pick(here.bodies, now.bodies, self.bodies),
            groups: pick(here.groups, now.groups, self.groups),
        }
    }

    /// Whether every kind `here` has is on, groups aside: the place's set
    /// taken as it is, unnarrowed.
    pub fn covers(self, here: Filter) -> bool {
        (self.points || !here.points)
            && (self.edges || !here.edges)
            && (self.faces || !here.faces)
            && (self.bodies || !here.bodies)
    }

    /// Whether any of the four kinds is on: with none, groups alone.
    pub fn any_kind(self) -> bool {
        self.points || self.edges || self.faces || self.bodies
    }

    /// What the view looks for under it: groups alone look for every kind,
    /// for what is found to stand for its group.
    pub fn looking(self) -> Filter {
        if self.any_kind() {
            Filter {
                groups: false,
                ..self
            }
        } else {
            Filter::ALL
        }
    }

    /// Groups turned on or off beside the kinds (Shift+6), unless that
    /// would leave nothing on.
    pub fn toggled_groups(self) -> Option<Filter> {
        let f = Filter {
            groups: !self.groups,
            ..self
        };
        (f.any_kind() || f.groups).then_some(f)
    }

    /// Nothing but `kind`'s (`1` to `4`).
    pub fn only(kind: FilterKind) -> Filter {
        let mut f = Filter {
            points: false,
            edges: false,
            faces: false,
            bodies: false,
            groups: false,
        };
        *f.of_mut(kind) = true;
        f
    }

    /// Whether `kind` is on.
    pub fn of(self, kind: FilterKind) -> bool {
        match kind {
            FilterKind::Points => self.points,
            FilterKind::Edges => self.edges,
            FilterKind::Faces => self.faces,
            FilterKind::Bodies => self.bodies,
        }
    }

    fn of_mut(&mut self, kind: FilterKind) -> &mut bool {
        match kind {
            FilterKind::Points => &mut self.points,
            FilterKind::Edges => &mut self.edges,
            FilterKind::Faces => &mut self.faces,
            FilterKind::Bodies => &mut self.bodies,
        }
    }

    /// `kind` turned on or off beside the others (Shift with its number),
    /// unless it is the last on: a filter taking nothing would leave the
    /// view picking nothing. `None` then.
    pub fn toggled(self, kind: FilterKind) -> Option<Filter> {
        let mut f = self;
        *f.of_mut(kind) = !self.of(kind);
        (f.any_kind() || f.groups).then_some(f)
    }
}

impl Default for Filter {
    fn default() -> Self {
        Filter::ALL
    }
}

/// One kind of [`Filter`]'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterKind {
    Points,
    Edges,
    Faces,
    Bodies,
}

impl FilterKind {
    pub const ALL: [FilterKind; 4] = [
        FilterKind::Points,
        FilterKind::Edges,
        FilterKind::Faces,
        FilterKind::Bodies,
    ];

    /// Its word in the UI, plural, title case.
    pub fn label(self) -> &'static str {
        match self {
            FilterKind::Points => words::POINTS.text(),
            FilterKind::Edges => words::EDGES.text(),
            FilterKind::Faces => words::FACES.text(),
            FilterKind::Bodies => words::BODIES.text(),
        }
    }
}

impl Picks {
    /// Nothing: inside a sketch (its editor picks), or a tool that needs
    /// nothing more once running (Extrude).
    pub const NONE: Picks = Picks {
        sketches: false,
        curves: false,
        regions: false,
        planes: false,
        faces: false,
        flat_faces: false,
        edges: false,
        vertices: false,
        axes: false,
        reference: false,
        round_faces: false,
        straight_edges: false,
        straight_curves: false,
        round_edges: false,
        round_curves: false,
        own: false,
        points: false,
        bodies: false,
        features: false,
        places: false,
        instances: false,
        components: false,
        space_curves: false,
    };

    /// The model with no tool running: everything. A click on a sketch
    /// takes the curve under it, the tree the whole sketch; a sketch with no curve
    /// there (a point) takes the sketch.
    pub const MODEL: Picks = Picks {
        sketches: true,
        curves: true,
        regions: true,
        planes: true,
        faces: true,
        edges: true,
        vertices: true,
        axes: true,
        points: true,
        reference: true,
        ..Picks::NONE
    };

    /// An assembly: its components' faces, edges and vertices,
    /// their planes, axes and origins and the assembly's own, and a
    /// component whole by its row (Lock). What the Mate takes
    /// (`tools::MATE`): any face or edge, the engine
    /// telling a plane, a cylinder, a sphere, a line or a circle from what
    /// it is stored as and refusing the rest with why.
    /// What a component pattern goes along or turns about: a component's face or edge, or a plane or axis of
    /// one or of the assembly; the engine tells a line, a plane's normal or
    /// a round face's or edge's axis from it, refusing the rest with why.
    pub const ASSEMBLY_DIRECTION: Picks = Picks {
        faces: true,
        edges: true,
        planes: true,
        axes: true,
        ..Picks::NONE
    };

    /// Components whole, by a face of each or their rows: what a component
    /// pattern copies and the copies it leaves out.
    pub const COMPONENTS: Picks = Picks {
        components: true,
        ..Picks::NONE
    };

    pub const ASSEMBLY: Picks = Picks {
        faces: true,
        edges: true,
        vertices: true,
        planes: true,
        axes: true,
        points: true,
        components: true,
        ..Picks::NONE
    };

    /// A profile: a sketch, a region of one, or a flat face (Extrude,
    /// Revolve; it was `EXTRUDE_TARGET`).
    pub const PROFILE: Picks = Picks {
        sketches: true,
        regions: true,
        faces: true,
        flat_faces: true,
        ..Picks::NONE
    };

    /// A profile, or curves end to end: a sketch, a region
    /// of one, a flat face, a 3D sketch's curves (Free mode's Curves', which
    /// the view takes as edges) or a body's edges, read as chains as a loft's
    /// sections are; a 2D sketch's curve still takes its sketch whole
    /// (Extrude, Revolve, Sweep).
    pub const PROFILE_CURVES: Picks = Picks {
        sketches: true,
        regions: true,
        faces: true,
        flat_faces: true,
        edges: true,
        ..Picks::NONE
    };

    /// [`Picks::PROFILE_CURVES`] where what it makes is a surface (Extrude's
    /// Surface): a 2D sketch's curve too, taken alone, never standing for its
    /// sketch: a click on a curve the
    /// curve, inside a closed loop its region, the sketch's row all of it.
    pub const SURFACE_PROFILE: Picks = Picks {
        sketches: true,
        regions: true,
        faces: true,
        flat_faces: true,
        edges: true,
        curves: true,
        ..Picks::NONE
    };

    /// A loft's sections: sketches, their regions and faces, flat or not
    /// (before it starts it took any face, after only flat ones; it was
    /// `PROFILES`), model edges and curves, a 2D sketch's taken alone as a
    /// 3D sketch's are, a section of curves making a surface (a click on a
    /// CV curve took its sketch whole, 5fc55604); a sketch whole from its
    /// row, a region by a click inside it.
    pub const SECTIONS: Picks = Picks {
        sketches: true,
        regions: true,
        faces: true,
        edges: true,
        curves: true,
        ..Picks::NONE
    };

    /// A sketch's regions (an extrude from a sketch, running).
    pub const REGIONS: Picks = Picks {
        regions: true,
        ..Picks::NONE
    };

    /// Whole sketches (a Projected Curve's two): a
    /// click on a sketch's curve takes the sketch.
    pub const SKETCHES: Picks = Picks {
        sketches: true,
        ..Picks::NONE
    };

    /// A plane: a plane, or a flat face of a solid (where a sketch goes,
    /// Mirror's and Draft's; it was `SKETCH_PLANE`).
    pub const PLANE: Picks = Picks {
        planes: true,
        faces: true,
        flat_faces: true,
        ..Picks::NONE
    };

    /// Where holes go: places clicked on a flat face (the face selected
    /// first, its centre), or a sketch of points.
    pub const PLACES: Picks = Picks {
        sketches: true,
        faces: true,
        flat_faces: true,
        places: true,
        ..Picks::NONE
    };

    /// An axis: a straight edge or sketch curve (construction too), a
    /// circle or arc of either (its axis: square to its plane through its
    /// centre), a round face (its axis, a tube's), a reference axis.
    /// Revolve's, the patterns' and Rotate's, which each took something
    /// else before; the engine's `axis_of` reads every one.
    pub const AXIS: Picks = Picks {
        edges: true,
        straight_edges: true,
        round_edges: true,
        curves: true,
        straight_curves: true,
        round_curves: true,
        reference: true,
        faces: true,
        round_faces: true,
        axes: true,
        ..Picks::NONE
    };

    /// A direction: a straight edge, a straight sketch curve
    /// (construction too), a reference axis, a plane or a flat face (its
    /// normal).
    pub const DIRECTION: Picks = Picks {
        edges: true,
        straight_edges: true,
        curves: true,
        straight_curves: true,
        reference: true,
        axes: true,
        planes: true,
        faces: true,
        flat_faces: true,
        ..Picks::NONE
    };

    /// A point: a vertex, a sketch's point (construction too), a
    /// reference point.
    pub const POINT: Picks = Picks {
        vertices: true,
        reference: true,
        points: true,
        ..Picks::NONE
    };

    /// Where an end stops: a face (a surface's too), a plane.
    pub const END_AT: Picks = Picks {
        faces: true,
        planes: true,
        ..Picks::NONE
    };

    /// Model edges (a surface tool's edges, each with its contact).
    pub const EDGES: Picks = Picks {
        edges: true,
        ..Picks::NONE
    };

    /// Curves that become geometry: the model's edges and sketches'
    /// curves, never construction ones (Boundary, Fill, Velar, Loft's
    /// guides; it was `EDGES_AND_CURVES`).
    pub const CURVES: Picks = Picks {
        edges: true,
        curves: true,
        ..Picks::NONE
    };

    /// A sweep's path: a whole sketch (a click on a curve of it takes
    /// one curve), model edges and sketch curves end to end, never
    /// construction ones.
    pub const PATH: Picks = Picks {
        sketches: true,
        edges: true,
        curves: true,
        ..Picks::NONE
    };

    /// A fill's guides: curves (the model's edges,
    /// sketches' curves) and points (vertices, sketches' points).
    pub const GUIDES: Picks = Picks {
        edges: true,
        curves: true,
        vertices: true,
        ..Picks::NONE
    };

    /// Model faces, each standing for itself (Shell, Delete Face, Offset
    /// Surface, Draft's faces). Knit, Import's ticks and the body
    /// operations name it today where a face stands for its body: they
    /// move to `BODIES` with their tools (step 3).
    pub const FACES: Picks = Picks {
        faces: true,
        ..Picks::NONE
    };

    /// A body's faces and edges, moved on it (face modelling).
    pub const FACES_EDGES: Picks = Picks {
        faces: true,
        edges: true,
        ..Picks::NONE
    };

    /// A straight line: a straight edge, a straight sketch curve
    /// (construction too), an axis (an Axis along it).
    pub const LINE: Picks = Picks {
        edges: true,
        straight_edges: true,
        curves: true,
        straight_curves: true,
        reference: true,
        axes: true,
        ..Picks::NONE
    };

    /// What has an axis of its own: a round face, a circle or arc, the
    /// model's edge or a sketch's curve, construction too (an Axis square
    /// to its plane through its centre).
    pub const ROUND: Picks = Picks {
        faces: true,
        round_faces: true,
        edges: true,
        round_edges: true,
        curves: true,
        round_curves: true,
        reference: true,
        ..Picks::NONE
    };

    /// Circles and arcs, the model's edges or sketches' curves
    /// (construction too): a Point at the centre.
    pub const ARCS: Picks = Picks {
        edges: true,
        round_edges: true,
        curves: true,
        round_curves: true,
        reference: true,
        ..Picks::NONE
    };

    /// In a sketch, its own curves and points, construction ones too:
    /// what a sketch tool copies or changes (a sketch pattern's
    /// entities; what Trim, Extend, Split, Fillet, Offset, Mirror and
    /// Move/Rotate/Scale take, `cad-sketch`'s `tools::curve_at`).
    /// Never the model's or another sketch's.
    pub const ENTITIES: Picks = Picks {
        curves: true,
        vertices: true,
        reference: true,
        own: true,
        ..Picks::NONE
    };

    /// In a sketch, a centre: a point (the sketch's, another sketch's, a
    /// vertex of the model, the origin), or a circle or an arc (the
    /// sketch's, another sketch's, an edge of the model) standing for its
    /// centre; construction ones too (a circular sketch pattern's
    /// centre). The model's and another sketch's are linked to. In a
    /// drawing, a view's circle or arc or its centre (a centre mark).
    pub const CENTRE: Picks = Picks {
        vertices: true,
        points: true,
        edges: true,
        round_edges: true,
        curves: true,
        round_curves: true,
        reference: true,
        ..Picks::NONE
    };

    /// Model edges, or a face standing for its edges: all of them but its seams for Fillet and
    /// Chamfer (a face input), its open ones for Extend Surface. What a face stands for is the
    /// engine's (`edges_of`, Extend Surface's own reading); it was `OPEN_EDGES`.
    pub const FACE_EDGES: Picks = Picks {
        edges: true,
        faces: true,
        ..Picks::NONE
    };

    /// A sheet's straight edges: along the end of a panel (Edge Flange, Hem). Which it
    /// is the engine says, by its faces and its length.
    pub const SHEET_EDGES: Picks = Picks {
        edges: true,
        straight_edges: true,
        ..Picks::NONE
    };

    /// A sheet's corners: the short edge across it at one, or a flat face standing
    /// for every free corner of its own (Break Corner), or for each of them where two
    /// bends meet (Corner Relief).
    pub const SHEET_CORNERS: Picks = Picks {
        edges: true,
        straight_edges: true,
        faces: true,
        flat_faces: true,
        ..Picks::NONE
    };

    /// Bodies, each by a face of it or its row in the Outliner.
    pub const BODIES: Picks = Picks {
        bodies: true,
        ..Picks::NONE
    };

    /// Features, each by a face it made or its row in the tree (what a
    /// pattern or a mirror copies).
    pub const FEATURES: Picks = Picks {
        features: true,
        ..Picks::NONE
    };

    /// The copies a pattern makes, by their dots: those to leave out.
    pub const INSTANCES: Picks = Picks {
        instances: true,
        ..Picks::NONE
    };

    /// What cuts (Cut's tool): a sketch, a plane, a face (a flat one its
    /// plane, a surface's its surface), a body by its row, or one curve of a
    /// 3D sketch (Freeform's Curves'), swept along the view; a 2D sketch's curve still takes its sketch whole,
    /// and a body's edge is no tool.
    pub const CUTTER: Picks = Picks {
        sketches: true,
        planes: true,
        faces: true,
        bodies: true,
        space_curves: true,
        ..Picks::NONE
    };

    /// Planes alone, made or standard: where a reference image lies.
    pub const PLANES: Picks = Picks {
        planes: true,
        ..Picks::NONE
    };

    /// What places a Plane: planes, faces, edges, vertices, reference
    /// axes and points, and sketches' curves, construction ones too.
    pub const PLANE_REFS: Picks = Picks {
        planes: true,
        faces: true,
        edges: true,
        vertices: true,
        curves: true,
        axes: true,
        points: true,
        reference: true,
        ..Picks::NONE
    };

    /// In a sketch, what a relation or a dimension relates: the sketch's
    /// own curves and points, the origin, other sketches' curves and
    /// points and the model's edges and vertices where the view draws them,
    /// construction ones too; never the sketch's axes, which it does not
    /// draw (Relations and Automode Dimension: their inference stays theirs).
    pub const IN_SKETCH: Picks = Picks {
        curves: true,
        vertices: true,
        points: true,
        edges: true,
        reference: true,
        ..Picks::NONE
    };

    /// In a drawing, a view's model geometry: its edges, its vertices and
    /// its circles' and arcs' centres (points): what Automode Dimension, a
    /// note's leader, a centreline, a balloon or re-attaching takes, and a
    /// click with no tool (`cad-drawing`'s `pick::model_pick`).
    pub const IN_VIEW: Picks = Picks {
        edges: true,
        vertices: true,
        points: true,
        ..Picks::NONE
    };

    /// Every named set, by its name: an input names one of these, never a
    /// set of its own (`conformance::inputs_name_sets`). A set no tool has
    /// yet is added here, once.
    pub const NAMED: &'static [(&'static str, Picks)] = &[
        ("NONE", Picks::NONE),
        ("MODEL", Picks::MODEL),
        ("ASSEMBLY", Picks::ASSEMBLY),
        ("PROFILE", Picks::PROFILE),
        ("PROFILE_CURVES", Picks::PROFILE_CURVES),
        ("SURFACE_PROFILE", Picks::SURFACE_PROFILE),
        ("SECTIONS", Picks::SECTIONS),
        ("REGIONS", Picks::REGIONS),
        ("SKETCHES", Picks::SKETCHES),
        ("PLANE", Picks::PLANE),
        ("PLACES", Picks::PLACES),
        ("AXIS", Picks::AXIS),
        ("DIRECTION", Picks::DIRECTION),
        ("POINT", Picks::POINT),
        ("END_AT", Picks::END_AT),
        ("EDGES", Picks::EDGES),
        ("CURVES", Picks::CURVES),
        ("PATH", Picks::PATH),
        ("GUIDES", Picks::GUIDES),
        ("FACES", Picks::FACES),
        ("FACE_EDGES", Picks::FACE_EDGES),
        ("SHEET_EDGES", Picks::SHEET_EDGES),
        ("SHEET_CORNERS", Picks::SHEET_CORNERS),
        ("LINE", Picks::LINE),
        ("ROUND", Picks::ROUND),
        ("ARCS", Picks::ARCS),
        ("ENTITIES", Picks::ENTITIES),
        ("CENTRE", Picks::CENTRE),
        ("BODIES", Picks::BODIES),
        ("FEATURES", Picks::FEATURES),
        ("INSTANCES", Picks::INSTANCES),
        ("CUTTER", Picks::CUTTER),
        ("PLANE_REFS", Picks::PLANE_REFS),
        ("PLANES", Picks::PLANES),
        ("IN_SKETCH", Picks::IN_SKETCH),
        ("IN_VIEW", Picks::IN_VIEW),
    ];

    /// The name of the named set this is, if it is one.
    pub fn name(self) -> Option<&'static str> {
        Self::NAMED
            .iter()
            .find(|(_, set)| *set == self)
            .map(|(name, _)| *name)
    }

    pub fn is_empty(self) -> bool {
        self == Picks::NONE
    }

    /// Whether an element of this kind may be picked, before its shape is
    /// checked (a face's flatness needs the face). A face is taken for its
    /// body or its feature too.
    pub fn takes(self, kind: ElementKind) -> bool {
        match kind {
            ElementKind::Face => self.takes_faces(),
            ElementKind::Edge => self.edges,
            ElementKind::Vertex => self.vertices,
        }
    }

    /// Whether the view looks for this kind of thing at all under this set,
    /// before its shape is asked (`check`): a face as itself or for its body
    /// or its feature, a sketch's point where vertices are taken. The view
    /// asks this, never the set's fields (private, an input names a set, and
    /// only this crate writes one).
    pub fn looks_for(self, kind: Kind) -> bool {
        match kind {
            Kind::Face => self.takes_faces(),
            Kind::Edge => self.edges,
            Kind::Vertex | Kind::SketchPoint => self.vertices,
            Kind::Plane => self.planes,
            Kind::Axis => self.axes,
            Kind::Point => self.points,
            Kind::Sketch => self.sketches,
            Kind::Region => self.regions,
            Kind::Curve => self.curves,
            Kind::Body => self.bodies,
            Kind::Feature => self.features,
            Kind::Place => self.places,
            Kind::Instance => self.instances,
            Kind::Component => self.components,
        }
    }

    /// Whether the view offers a 3D sketch's curves (the Curves'), which it
    /// takes as edges: where edges are taken, or those curves alone
    /// (`space_curves`, Cut's tool).
    pub fn looks_for_space_curves(self) -> bool {
        self.edges || self.space_curves
    }

    /// Whether construction curves and points are taken (where a pick only
    /// places or orients something), so the view offers them.
    pub fn takes_construction(self) -> bool {
        self.reference
    }

    /// Whether only faces are taken among a solid's elements: then the face
    /// under the cursor is picked even beside its edges.
    pub fn faces_only(self) -> bool {
        self.takes_faces() && !self.edges && !self.vertices
    }

    /// Whether a face under the cursor is taken at all: as itself, or for
    /// its body or its feature.
    fn takes_faces(self) -> bool {
        self.faces || self.bodies || self.features
    }

    /// Whether this set takes `element`, and how; or why not (2.3). A
    /// qualifier whose answer is unknown (FreeCAD's engine sends no kinds)
    /// stays open, so the view offers it and the engine decides; flatness,
    /// which the app works out from the mesh, is known.
    pub fn check(self, element: &Element) -> Result<Taken, Refusal> {
        match *element {
            Element::Face(facts) => self.check_face(facts),
            Element::Edge(_) if self.edges && self.own => Err(Refusal::NotOwn),
            Element::Edge(kind) if self.edges => {
                let straight = kind.map(|k| k == EdgeKind::Straight);
                let round = kind.map(|k| k == EdgeKind::Circular);
                if shaped(self.straight_edges, self.round_edges, straight, round) {
                    Ok(Taken::Itself)
                } else {
                    Err(match (self.straight_edges, self.round_edges) {
                        (true, false) => Refusal::EdgeNotStraight,
                        (false, true) => Refusal::EdgeNotRound,
                        _ => Refusal::EdgeNotStraightOrRound,
                    })
                }
            }
            // a 3D sketch's curve, which the view takes as an edge: the view
            // offers no body's edge here (`looks_for_space_curves`)
            Element::Edge(_) if self.space_curves => Ok(Taken::Itself),
            Element::Curve {
                straight,
                round,
                construction,
                own,
            } if self.curves => {
                if self.own && own == Some(false) {
                    Err(Refusal::NotOwn)
                } else if construction && !self.reference {
                    Err(Refusal::Construction { point: false })
                } else if !shaped(self.straight_curves, self.round_curves, straight, round) {
                    Err(match (self.straight_curves, self.round_curves) {
                        (true, false) => Refusal::CurveNotStraight,
                        (false, true) => Refusal::CurveNotRound,
                        _ => Refusal::CurveNotStraightOrRound,
                    })
                } else {
                    Ok(Taken::Itself)
                }
            }
            // a curve of a sketch where sketches are taken whole: the sketch
            // (as a face stands for its body), a construction one looked
            // past as anywhere it would become geometry
            Element::Curve { construction, .. } if self.sketches => {
                if construction && !self.reference {
                    Err(Refusal::Construction { point: false })
                } else {
                    Ok(Taken::Sketch)
                }
            }
            Element::SketchPoint { construction, own } if self.vertices => {
                if self.own && own == Some(false) {
                    Err(Refusal::NotOwn)
                } else if construction && !self.reference {
                    Err(Refusal::Construction { point: true })
                } else {
                    Ok(Taken::Itself)
                }
            }
            Element::Vertex if self.vertices && self.own => Err(Refusal::NotOwn),
            Element::Vertex if self.vertices => Ok(Taken::Itself),
            Element::Plane if self.planes => Ok(Taken::Itself),
            Element::Axis if self.axes => Ok(Taken::Itself),
            Element::Point if self.points => Ok(Taken::Itself),
            Element::Sketch if self.sketches => Ok(Taken::Itself),
            Element::Region if self.regions => Ok(Taken::Itself),
            Element::Body if self.bodies => Ok(Taken::Itself),
            Element::Feature if self.features => Ok(Taken::Itself),
            Element::Place if self.places => Ok(Taken::Itself),
            Element::Instance if self.instances => Ok(Taken::Itself),
            Element::Component if self.components => Ok(Taken::Itself),
            _ => Err(Refusal::Kind),
        }
    }

    /// A face: as itself where faces are taken (its qualifiers applying:
    /// a curved one where flat ones are taken is refused, not passed on
    /// to its body), else for its body, else for its feature.
    fn check_face(self, facts: FaceFacts) -> Result<Taken, Refusal> {
        if !self.faces {
            return if self.bodies {
                Ok(Taken::Body)
            } else if self.features {
                Ok(Taken::Feature)
            } else {
                Err(Refusal::Kind)
            };
        }
        if !self.flat_faces && !self.round_faces {
            return Ok(Taken::Itself);
        }
        // a shape not known is not refused: open
        let flat = self.flat_faces && facts.is_flat() != Some(false);
        let round = self.round_faces && facts.is_round() != Some(false);
        if flat || round {
            return Ok(Taken::Itself);
        }
        Err(match (self.flat_faces, self.round_faces) {
            (true, true) => Refusal::NotFlatOrRound,
            (true, false) => Refusal::NotFlat,
            _ => Refusal::NotRound,
        })
    }

    /// This set as the model's selection filter lets it through
    /// (the selection modes), the one table of which kind
    /// each thing the view picks is: with Points a body's vertices, a
    /// sketch's points, the part's reference points and the origin; with
    /// Edges its edges, the curves of sketches and of the Curves (a sketch
    /// whole by its geometry) and the reference axes; with Faces faces, a
    /// sketch's regions and the planes; with Bodies and not Faces, a face
    /// stands for its body ([`Taken::Body`]). Reference geometry goes with
    /// the kind it looks like: passing every filter, a
    /// plane behind a face took the click Edges alone did not let the face
    /// take. [`Filter::ALL`] lets the set through unchanged. The view
    /// narrows the model's set by it (`Picks::MODEL`, no tool running) and
    /// an assembly's (`Picks::ASSEMBLY`, a face standing for its component
    /// as it stands for a body in a part); a tool's input is narrowed apart,
    /// never widened ([`Picks::narrowed`]).
    pub fn filtered(self, f: Filter) -> Picks {
        let f = f.looking();
        Picks {
            vertices: self.vertices && f.points,
            points: self.points && f.points,
            edges: self.edges && f.edges,
            space_curves: self.space_curves && f.edges,
            curves: self.curves && f.edges,
            sketches: self.sketches && (f.edges || f.points),
            axes: self.axes && f.edges,
            faces: self.faces && f.faces,
            regions: self.regions && f.faces,
            planes: self.planes && f.faces,
            bodies: self.bodies || (self.faces && f.bodies && !f.faces),
            ..self
        }
    }

    /// The selection filter's kinds this set takes anything of, as
    /// [`Picks::narrowed`] reads them: Points a vertex or a point, Edges an
    /// edge, a curve, an axis or a sketch by its curves, Faces a face, a
    /// region, a plane or a feature by a face it made, Bodies a body or a
    /// component. A place on a face (a hole's centre) and a copy's dot are
    /// no kind. Groups no tool's box takes.
    pub fn kinds(self) -> Filter {
        Filter {
            points: self.vertices || self.points,
            edges: self.edges || self.curves || self.space_curves || self.axes || self.sketches,
            faces: self.faces || self.regions || self.planes || self.features,
            bodies: self.bodies || self.components,
            groups: false,
        }
    }

    /// This set as the selection filter in effect lets it through (a tool's
    /// boxes as the model): each kind only while its filter kind is on,
    /// never one it did not take, so a box of faces under Bodies takes no
    /// body (where [`Picks::filtered`] lets a face stand for its body in
    /// the model). The kinds are [`Picks::kinds`]'; places and copies pass
    /// as they are. [`Filter::ALL`] leaves it as it is.
    pub fn narrowed(self, f: Filter) -> Picks {
        Picks {
            vertices: self.vertices && f.points,
            points: self.points && f.points,
            edges: self.edges && f.edges,
            curves: self.curves && f.edges,
            space_curves: self.space_curves && f.edges,
            axes: self.axes && f.edges,
            sketches: self.sketches && f.edges,
            faces: self.faces && f.faces,
            regions: self.regions && f.faces,
            planes: self.planes && f.faces,
            features: self.features && (f.faces || f.bodies),
            bodies: self.bodies && f.bodies,
            components: self.components && f.bodies,
            ..self
        }
    }

    /// Both sets: what the view looks for while two inputs take clicks
    /// together (`Tool::view_takes`). A kind taken by either is taken; a
    /// qualifier narrows only where every set taking the kind narrows it.
    /// Construction geometry is taken where either takes it, so the union
    /// can look wider than each set: `Tool::route` decides each element
    /// against the sets themselves. Never public: an input names a set,
    /// and a set made of others is a set no one named.
    pub(crate) fn with(self, other: Picks) -> Picks {
        // the shapes a set narrows a kind to, `None` for any
        fn shapes(takes: bool, a: bool, b: bool) -> Option<Option<(bool, bool)>> {
            takes.then(|| (a || b).then_some((a, b)))
        }
        fn join(
            x: Option<Option<(bool, bool)>>,
            y: Option<Option<(bool, bool)>>,
        ) -> (bool, bool, bool) {
            match (x, y) {
                (None, None) => (false, false, false),
                (Some(None), _) | (_, Some(None)) => (true, false, false),
                (Some(Some((a, b))), Some(Some((c, d)))) => (true, a || c, b || d),
                (Some(Some((a, b))), None) | (None, Some(Some((a, b)))) => (true, a, b),
            }
        }
        // a set taking faces for their bodies or features takes them
        // whatever their shape (its qualifiers narrow faces as faces
        // only, `check_face`): beside it, a set narrowing faces to flat
        // ones narrows nothing (Mirror's bodies
        // beside its plane took no curved face)
        let face_shapes = |p: Picks| {
            shapes(
                p.takes_faces(),
                p.faces && p.flat_faces,
                p.faces && p.round_faces,
            )
        };
        let (_, flat_faces, round_faces) = join(face_shapes(self), face_shapes(other));
        let faces = self.faces || other.faces;
        let (edges, straight_edges, round_edges) = join(
            shapes(self.edges, self.straight_edges, self.round_edges),
            shapes(other.edges, other.straight_edges, other.round_edges),
        );
        let (curves, straight_curves, round_curves) = join(
            shapes(self.curves, self.straight_curves, self.round_curves),
            shapes(other.curves, other.straight_curves, other.round_curves),
        );
        // the sketch's own only where every set taking what `own` narrows
        // narrows it
        let narrowed = |p: Picks| p.curves || p.vertices || p.edges;
        let own = (self.own || other.own)
            && (self.own || !narrowed(self))
            && (other.own || !narrowed(other));
        Picks {
            sketches: self.sketches || other.sketches,
            curves,
            regions: self.regions || other.regions,
            planes: self.planes || other.planes,
            faces,
            flat_faces,
            edges,
            vertices: self.vertices || other.vertices,
            axes: self.axes || other.axes,
            reference: self.reference || other.reference,
            round_faces,
            straight_edges,
            straight_curves,
            round_edges,
            round_curves,
            own,
            points: self.points || other.points,
            bodies: self.bodies || other.bodies,
            features: self.features || other.features,
            places: self.places || other.places,
            instances: self.instances || other.instances,
            components: self.components || other.components,
            space_curves: self.space_curves || other.space_curves,
        }
    }
}

/// Whether a kind its set narrows to straight shapes (`straight`), round
/// ones (`round`), both (either shape) or neither (any) takes one of this
/// shape, as far as it is known: a shape not known is not refused.
fn shaped(straight: bool, round: bool, is_straight: Option<bool>, is_round: Option<bool>) -> bool {
    (!straight && !round)
        || (straight && is_straight != Some(false))
        || (round && is_round != Some(false))
}

/// What the engine sends for each face with the mesh (2.3): flat, round
/// (with an axis: a cylinder, cone, torus or turned surface), or other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceKind {
    Flat,
    Round,
    Other,
}

/// What the engine sends for each edge with the mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Straight,
    Circular,
    Other,
}

/// What the view knows of a face's shape: the engine's kind when it sent
/// one, and the app's own finding from the mesh that it is flat or not
/// (`face_frame`). The engine's kind wins; either may be unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FaceFacts {
    pub kind: Option<FaceKind>,
    pub flat: Option<bool>,
}

impl FaceFacts {
    /// Nothing known: every qualifier stays open.
    pub const UNKNOWN: FaceFacts = FaceFacts {
        kind: None,
        flat: None,
    };

    /// As the engine sent it.
    pub const fn kind(kind: FaceKind) -> Self {
        Self {
            kind: Some(kind),
            flat: None,
        }
    }

    /// The engine sent no kind (FreeCAD's sends none); the app found from
    /// the mesh whether it is flat.
    pub const fn found_flat(flat: bool) -> Self {
        Self {
            kind: None,
            flat: Some(flat),
        }
    }

    /// Whether it is flat, if known.
    pub fn is_flat(self) -> Option<bool> {
        match self.kind {
            Some(kind) => Some(kind == FaceKind::Flat),
            None => self.flat,
        }
    }

    /// Whether it is round, if known: a face the app found flat is known
    /// not to be; one it found curved may be round or not.
    pub fn is_round(self) -> Option<bool> {
        match self.kind {
            Some(kind) => Some(kind == FaceKind::Round),
            None if self.flat == Some(true) => Some(false),
            None => None,
        }
    }
}

/// What a click in the view, the tree or the Outliner is on, as far as a
/// set needs to know: its kind, and what is known of its shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Element {
    /// A face of the model.
    Face(FaceFacts),
    /// An edge of the model, its kind if the engine sent one.
    Edge(Option<EdgeKind>),
    /// A vertex of the model.
    Vertex,
    /// A plane, standard or made.
    Plane,
    /// A reference axis.
    Axis,
    /// A reference point, or the origin.
    Point,
    /// A whole sketch (its row, or a click on it where its curves are not
    /// taken).
    Sketch,
    /// A closed region of a sketch.
    Region,
    /// A sketch's curve, straight when a line and round when a circle or
    /// an arc (the sketch knows), or a 3D curve (straight if the engine
    /// says so). Inside a sketch, whether it is the open sketch's own
    /// (`own`; `None` outside one).
    Curve {
        straight: Option<bool>,
        round: Option<bool>,
        construction: bool,
        own: Option<bool>,
    },
    /// A sketch's point; inside a sketch, whether the open sketch's own.
    SketchPoint {
        construction: bool,
        own: Option<bool>,
    },
    /// A body by its row in the Outliner.
    Body,
    /// A feature by its row in the tree.
    Feature,
    /// A place on a flat face, where it was clicked (a hole's centre): a
    /// position, named by its face and where it is, with the face's plane.
    Place,
    /// A copy the running tool makes, by its dot (a pattern's instance,
    /// named by its place along each direction).
    Instance,
    /// An assembly's component whole, by its row in the tree.
    Component,
}

impl Element {
    /// A sketch's curve: a line or not (a line is no circle; another may
    /// be), construction or not.
    pub const fn curve(straight: bool, construction: bool) -> Self {
        Element::Curve {
            straight: Some(straight),
            round: if straight { Some(false) } else { None },
            construction,
            own: None,
        }
    }

    /// Inside a sketch, a curve of its shape (`Straight` a line,
    /// `Circular` a circle or an arc), the open sketch's own or not.
    pub const fn sketch_curve(shape: EdgeKind, construction: bool, own: bool) -> Self {
        Element::Curve {
            straight: Some(matches!(shape, EdgeKind::Straight)),
            round: Some(matches!(shape, EdgeKind::Circular)),
            construction,
            own: Some(own),
        }
    }

    /// Inside a sketch, a point, the open sketch's own or not.
    pub const fn sketch_point(construction: bool, own: bool) -> Self {
        Element::SketchPoint {
            construction,
            own: Some(own),
        }
    }
}

/// What a click can be on, without what is known of its shape: what the
/// view asks a set whether it looks for at all (`Picks::looks_for`), as
/// [`Element`]'s kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Face,
    Edge,
    Vertex,
    Plane,
    Axis,
    Point,
    Sketch,
    Region,
    Curve,
    SketchPoint,
    Body,
    Feature,
    Place,
    Instance,
    Component,
}

/// How a set takes what it takes: as itself, a face standing for its body
/// or its feature, or a sketch's curve standing for its sketch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Taken {
    Itself,
    Body,
    Feature,
    /// A sketch's curve where whole sketches are taken and curves are not:
    /// the sketch (a profile's box, a click on a
    /// circle takes its sketch, never the curve into another box).
    Sketch,
}

/// Why a set does not take an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// It takes nothing of this kind: the view looks past it, and what is
    /// behind takes the click (a plane behind a face where faces are not
    /// taken).
    Kind,
    /// A construction curve or point where it would become geometry: as if
    /// not there, so looked past too; said only when it was selected before
    /// the tool started.
    Construction { point: bool },
    /// It takes faces, flat ones only.
    NotFlat,
    /// It takes faces, round ones only.
    NotRound,
    /// It takes faces, flat or round ones only.
    NotFlatOrRound,
    /// It takes edges, straight ones only.
    EdgeNotStraight,
    /// It takes curves, straight ones only.
    CurveNotStraight,
    /// It takes edges, circles and arcs only.
    EdgeNotRound,
    /// It takes curves, circles and arcs only.
    CurveNotRound,
    /// It takes edges, straight or round ones only.
    EdgeNotStraightOrRound,
    /// It takes curves, lines, circles and arcs only.
    CurveNotStraightOrRound,
    /// Inside a sketch, the model's or another sketch's where only the
    /// sketch's own is taken: looked past, as if not there; said only
    /// when it was selected before the tool started.
    NotOwn,
}

impl Refusal {
    /// Whether the view looks past it to what is behind. A shape refused
    /// picks nothing there, not even what is behind it, and says why
    /// (New Sketch went on the plane behind a cylinder's
    /// side).
    pub fn looks_past(self) -> bool {
        matches!(
            self,
            Refusal::Kind | Refusal::Construction { .. } | Refusal::NotOwn
        )
    }

    /// Why, in its qualifier's words; nothing for a kind not taken.
    pub fn sentence(self) -> Option<cad_words::Msg> {
        use crate::messages as m;
        Some(match self {
            Refusal::Kind => return None,
            Refusal::Construction { point: false } => m::CONSTRUCTION_CURVE,
            Refusal::Construction { point: true } => m::CONSTRUCTION_POINT,
            Refusal::NotFlat => m::NOT_FLAT,
            Refusal::NotRound => m::NOT_ROUND,
            Refusal::NotFlatOrRound => m::NOT_FLAT_OR_ROUND,
            Refusal::EdgeNotStraight => m::EDGE_NOT_STRAIGHT,
            Refusal::CurveNotStraight => m::CURVE_NOT_STRAIGHT,
            Refusal::EdgeNotRound => m::EDGE_NOT_ROUND,
            Refusal::CurveNotRound => m::CURVE_NOT_ROUND,
            Refusal::EdgeNotStraightOrRound => m::EDGE_NOT_STRAIGHT_OR_ROUND,
            Refusal::CurveNotStraightOrRound => m::CURVE_NOT_STRAIGHT_OR_ROUND,
            Refusal::NotOwn => m::NOT_OWN,
        })
    }

    /// Which of two refusals says more: a shape refused (it stops the
    /// click) over construction (looked past, but said) over a kind not
    /// taken. `self` wins a tie, so the first input asked speaks.
    pub(crate) fn or(self, other: Refusal) -> Refusal {
        fn rank(r: Refusal) -> u8 {
            match r {
                Refusal::Kind => 0,
                Refusal::Construction { .. } | Refusal::NotOwn => 1,
                _ => 2,
            }
        }
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The filter in a place: narrowed to the place's
    /// kinds, every kind the place has where that leaves none; a change made
    /// there merged back, the kinds it lacks as they were.
    #[test]
    fn the_filter_in_a_place_is_narrowed_to_its_kinds_and_never_empty() {
        let sketch = Filter {
            points: true,
            edges: true,
            ..Filter::NONE
        };
        let edges = Filter::only(FilterKind::Edges);
        assert_eq!(edges.within(sketch), edges);
        assert_eq!(Filter::ALL.within(sketch), sketch);
        assert_eq!(
            Filter::only(FilterKind::Faces).within(sketch),
            sketch,
            "Faces alone, where a dimension relates none: every kind it does"
        );
        assert!(Filter::ALL.covers(sketch) && !edges.covers(sketch));
        assert!(Filter::EVERY.within(Filter::ALL).covers(Filter::ALL));
        // Points turned off in the sketch: off in the model, Bodies kept
        let set = Filter {
            bodies: true,
            ..sketch
        };
        let now = edges;
        assert_eq!(
            set.changed_within(sketch, now),
            Filter {
                bodies: true,
                ..edges
            }
        );
    }

    /// A tool's set narrowed by the filter: only ever
    /// less, a face never standing for a body the set does not take; every
    /// kind leaves it as it is; its kinds are the filter's.
    #[test]
    fn a_tools_set_is_narrowed_never_widened() {
        assert_eq!(Picks::FACE_EDGES.narrowed(Filter::ALL), Picks::FACE_EDGES);
        assert_eq!(
            Picks::FACE_EDGES.kinds(),
            Filter {
                edges: true,
                faces: true,
                ..Filter::NONE
            }
        );
        let faces = Picks::FACE_EDGES.narrowed(Filter::only(FilterKind::Faces));
        assert!(faces.looks_for(Kind::Face) && !faces.looks_for(Kind::Edge));
        let bodies = Picks::FACE_EDGES.narrowed(Filter::only(FilterKind::Bodies));
        let face = Element::Face(FaceFacts::found_flat(true));
        assert!(bodies.check(&face).is_err(), "no body it does not take");
        assert_eq!(Picks::COMPONENTS.kinds(), Filter::only(FilterKind::Bodies));
    }

    /// The model's set narrowed by the selection filter:
    /// every kind lets it through unchanged; Edges alone takes edges,
    /// curves and axes, no face or plane; Bodies alone takes a face for its
    /// body, no reference geometry; Points alone, vertices and reference
    /// points; Faces alone, faces, regions and planes.
    #[test]
    fn the_selection_filter_narrows_the_models_set() {
        assert_eq!(Picks::MODEL.filtered(Filter::ALL), Picks::MODEL);
        let face = Element::Face(FaceFacts::found_flat(true));
        let edges = Picks::MODEL.filtered(Filter::only(FilterKind::Edges));
        assert!(edges.looks_for(Kind::Edge) && edges.looks_for(Kind::Curve));
        assert!(!edges.looks_for(Kind::Face) && !edges.looks_for(Kind::Vertex));
        assert!(edges.looks_for(Kind::Axis) && !edges.looks_for(Kind::Point));
        assert!(!edges.looks_for(Kind::Plane), "a plane is a face");
        let faces = Picks::MODEL.filtered(Filter::only(FilterKind::Faces));
        assert!(faces.looks_for(Kind::Plane) && faces.looks_for(Kind::Region));
        assert!(!faces.looks_for(Kind::Axis) && !faces.looks_for(Kind::Point));
        let bodies = Picks::MODEL.filtered(Filter::only(FilterKind::Bodies));
        assert_eq!(bodies.check(&face), Ok(Taken::Body));
        assert!(!bodies.looks_for(Kind::Edge) && !bodies.looks_for(Kind::Region));
        assert!(
            !bodies.looks_for(Kind::Plane)
                && !bodies.looks_for(Kind::Axis)
                && !bodies.looks_for(Kind::Point)
        );
        let points = Picks::MODEL.filtered(Filter::only(FilterKind::Points));
        assert!(points.looks_for(Kind::Vertex) && !points.looks_for(Kind::Face));
        assert!(points.looks_for(Kind::Point) && !points.looks_for(Kind::Axis));
        // faces and bodies together: a face is a face
        let both = Filter {
            faces: true,
            bodies: true,
            ..Filter::only(FilterKind::Faces)
        };
        assert_eq!(Picks::MODEL.filtered(both).check(&face), Ok(Taken::Itself));
        // the last kind on stays on
        assert_eq!(
            Filter::only(FilterKind::Faces).toggled(FilterKind::Faces),
            None
        );
        assert_eq!(
            Filter::only(FilterKind::Faces).toggled(FilterKind::Edges),
            Some(Filter {
                edges: true,
                ..Filter::only(FilterKind::Faces)
            })
        );
    }

    const ROUND: Element = Element::Face(FaceFacts::kind(FaceKind::Round));
    const FLAT: Element = Element::Face(FaceFacts::kind(FaceKind::Flat));
    const FREEFORM: Element = Element::Face(FaceFacts::kind(FaceKind::Other));

    #[test]
    fn todays_sets_take_what_they_took() {
        assert!(Picks::MODEL.takes(ElementKind::Vertex));
        assert!(!Picks::PLANE.takes(ElementKind::Edge));
        assert!(Picks::PLANE.faces_only() && Picks::PLANE.flat_faces);
        assert!(Picks::EDGES.takes(ElementKind::Edge) && !Picks::EDGES.takes(ElementKind::Face));
        assert!(Picks::NONE.is_empty() && !Picks::EDGES.is_empty());
        // a face stands for its body: taken, faces only
        assert!(Picks::BODIES.takes(ElementKind::Face) && Picks::BODIES.faces_only());
        assert_eq!(Picks::PROFILE.name(), Some("PROFILE"));
        assert!(Picks::ASSEMBLY.check(&Element::Component).is_ok());
        assert!(Picks::ASSEMBLY.check(&Element::Plane).is_ok());
    }

    /// The qualifiers with the kind unknown, as FreeCAD's engine leaves
    /// them: open, except flatness, which the app works out; and the
    /// engine's kind winning over the app's finding.
    #[test]
    fn a_qualifier_stays_open_until_the_kind_is_known() {
        let unknown = Element::Face(FaceFacts::UNKNOWN);
        let curved = Element::Face(FaceFacts::found_flat(false));
        let flat = Element::Face(FaceFacts::found_flat(true));
        // AXIS takes round faces: unknown and curved stay open, but a
        // face the app found flat is known not round
        assert_eq!(Picks::AXIS.check(&unknown), Ok(Taken::Itself));
        assert_eq!(Picks::AXIS.check(&curved), Ok(Taken::Itself));
        assert_eq!(Picks::AXIS.check(&flat), Err(Refusal::NotRound));
        assert_eq!(Picks::AXIS.check(&ROUND), Ok(Taken::Itself));
        assert_eq!(Picks::AXIS.check(&FREEFORM), Err(Refusal::NotRound));
        // PLANE takes flat faces: the app's finding is enough
        assert_eq!(Picks::PLANE.check(&unknown), Ok(Taken::Itself));
        assert_eq!(Picks::PLANE.check(&curved), Err(Refusal::NotFlat));
        assert_eq!(Picks::PLANE.check(&ROUND), Err(Refusal::NotFlat));
        // the engine's kind wins over a mesh that looked otherwise
        let said_round = Element::Face(FaceFacts {
            kind: Some(FaceKind::Round),
            flat: Some(true),
        });
        assert_eq!(Picks::AXIS.check(&said_round), Ok(Taken::Itself));
        assert_eq!(Picks::PLANE.check(&said_round), Err(Refusal::NotFlat));
        // straight or round edges (a circle's axis, .19.16): an unknown edge
        // is open, a circle taken, a spline not
        assert_eq!(Picks::AXIS.check(&Element::Edge(None)), Ok(Taken::Itself));
        assert_eq!(
            Picks::AXIS.check(&Element::Edge(Some(EdgeKind::Circular))),
            Ok(Taken::Itself)
        );
        assert_eq!(
            Picks::AXIS.check(&Element::Edge(Some(EdgeKind::Other))),
            Err(Refusal::EdgeNotStraightOrRound)
        );
        assert_eq!(
            Picks::LINE.check(&Element::Edge(Some(EdgeKind::Circular))),
            Err(Refusal::EdgeNotStraight)
        );
        // a sketch's spline is known neither straight nor round; a
        // construction line is an axis (it only orients), but never a curve
        // that becomes geometry
        assert_eq!(
            Picks::AXIS.check(&Element::sketch_curve(EdgeKind::Other, false, false)),
            Err(Refusal::CurveNotStraightOrRound)
        );
        assert_eq!(
            Picks::LINE.check(&Element::curve(false, false)),
            Err(Refusal::CurveNotStraight)
        );
        assert_eq!(
            Picks::AXIS.check(&Element::curve(true, true)),
            Ok(Taken::Itself)
        );
        let construction = Picks::CURVES.check(&Element::curve(true, true));
        assert_eq!(construction, Err(Refusal::Construction { point: false }));
        assert!(construction.unwrap_err().looks_past());
        // a construction arc where only straight curves are taken and
        // construction is not: looked past, not refused for its shape
        let straight_only = Picks {
            curves: true,
            straight_curves: true,
            ..Picks::NONE
        };
        assert_eq!(
            straight_only.check(&Element::curve(false, true)),
            Err(Refusal::Construction { point: false })
        );
        // every refusal for a shape stops the click and says why
        for r in [
            Refusal::NotFlat,
            Refusal::NotRound,
            Refusal::EdgeNotStraight,
        ] {
            assert!(!r.looks_past() && r.sentence().is_some(), "{r:?}");
        }
        assert_eq!(
            Refusal::NotFlat.sentence().map(cad_words::Msg::english),
            Some("That face is not flat")
        );
        assert_eq!(Refusal::Kind.sentence(), None);
    }

    /// A profile's box takes a sketch whole: a click on one of its curves
    /// takes the sketch, a line, a circle or a control point curve alike; a box of curves takes the curve.
    #[test]
    fn a_curve_stands_for_its_sketch_where_sketches_are_taken_whole() {
        let curve = |straight, round| Element::Curve {
            straight,
            round,
            construction: false,
            own: None,
        };
        for c in [
            curve(Some(true), Some(false)),
            curve(Some(false), Some(true)),
            curve(Some(false), Some(false)),
        ] {
            assert_eq!(Picks::PROFILE.check(&c), Ok(Taken::Sketch), "{c:?}");
            assert_eq!(Picks::PATH.check(&c), Ok(Taken::Itself), "{c:?}");
        }
        let construction = Element::Curve {
            straight: Some(true),
            round: Some(false),
            construction: true,
            own: None,
        };
        assert!(Picks::PROFILE.check(&construction).is_err());
    }

    #[test]
    fn a_face_stands_for_itself_before_its_body_and_its_feature() {
        assert_eq!(Picks::BODIES.check(&FREEFORM), Ok(Taken::Body));
        assert_eq!(Picks::FEATURES.check(&FLAT), Ok(Taken::Feature));
        // Cut's tool takes faces as faces, and bodies by their rows only
        assert_eq!(Picks::CUTTER.check(&ROUND), Ok(Taken::Itself));
        assert_eq!(Picks::CUTTER.check(&Element::Body), Ok(Taken::Itself));
        // a curved face where flat faces and bodies are taken: refused
        // for its shape, never passed on to its body
        let flat_or_body = Picks {
            bodies: true,
            ..Picks::PLANE
        };
        assert_eq!(flat_or_body.check(&ROUND), Err(Refusal::NotFlat));
        assert_eq!(Picks::FACES.check(&Element::Body), Err(Refusal::Kind));
    }

    /// Every named set: a qualifier never narrows a kind its set does not
    /// take, and the sketch's own only narrows a sketch's curves and
    /// points, a set of them taking nothing of the model.
    #[test]
    fn a_qualifier_narrows_only_a_kind_its_set_takes() {
        for (name, set) in Picks::NAMED {
            assert!(set.faces || !(set.flat_faces || set.round_faces), "{name}");
            assert!(set.edges || !set.straight_edges, "{name}");
            assert!(set.curves || !set.straight_curves, "{name}");
            assert!(set.edges || !set.round_edges, "{name}");
            assert!(set.curves || !set.round_curves, "{name}");
            assert!(set.curves || set.vertices || !set.reference, "{name}");
            assert!(set.curves || set.vertices || !set.own, "{name}");
            assert!(!(set.own && set.edges), "{name}");
        }
    }

    #[test]
    fn a_union_narrows_only_where_both_sets_narrow() {
        // Revolve's profile and axis: faces flat or round, not freeform
        let both = Picks::PROFILE.with(Picks::AXIS);
        assert!(both.faces && both.flat_faces && both.round_faces);
        assert_eq!(both.check(&FLAT), Ok(Taken::Itself));
        assert_eq!(both.check(&ROUND), Ok(Taken::Itself));
        assert_eq!(both.check(&FREEFORM), Err(Refusal::NotFlatOrRound));
        // a set taking any face makes the union take any face
        let any = Picks::AXIS.with(Picks::FACES);
        assert!(any.faces && !any.flat_faces && !any.round_faces);
        // straight curves with any curves: any curve
        let curves = Picks::AXIS.with(Picks::CURVES);
        assert!(curves.curves && !curves.straight_curves);
        assert!(curves.edges && !curves.straight_edges);
        // a qualifier of a set that does not take the kind is no narrowing
        let edges = Picks::EDGES.with(Picks::REGIONS);
        assert!(edges.edges && !edges.straight_edges);
        assert_eq!(Picks::NONE.with(Picks::AXIS), Picks::AXIS);
    }
}
