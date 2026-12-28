// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The attacher: where a reference plane, axis
// or point goes from what it is placed by, as FreeCAD's attacher puts it
// (src/Mod/Part/App/Attacher.cpp), for the modes the app uses. Each
// mode's arithmetic is FreeCAD's, line for line; which mode a reference
// takes and what it must be is the Rust side's table
// (cad-features' attach.rs).
#pragma once

#include "cad-occt/cpp/bridge.h"

namespace cad_occt {

struct AttachFrame;

// What an attachment is placed by: its references, in order. Each is a
// shape (an element of a body, a sketch's curve or point, or the endless
// face, edge or vertex of a plane, axis or point object) and the
// placement of the object holding it (FreeCAD's `Place`: origin, then its
// x, y and z axes); `whole` for an object taken whole (no element named:
// FreeCAD's rtFlagHasPlacement).
class Attachment {
public:
    struct Ref {
        TopoDS_Shape shape;
        std::array<double, 12> placement;
        bool whole = false;
    };
    std::vector<Ref> refs;
};

std::unique_ptr<Attachment> new_attachment();

// A reference: `shape` (a face, an edge, a vertex) held by an object at
// `placement`.
void attach_shape(Attachment& a, const Shape& shape, std::array<double, 12> placement, bool whole);

// A plane object at `placement` taken whole: its endless face, the plane
// through its origin square to its z axis, as FreeCAD draws an App::Plane
// (PartFeature.cpp's datumShape) and moves it to its placement.
void attach_plane(Attachment& a, std::array<double, 12> placement);

// A line object at `placement` taken whole: its endless edge along
// `base_direction` of its own frame (an origin axis's x, a reference
// axis's z), moved to its placement.
void attach_line(Attachment& a, std::array<double, 12> placement, std::array<double, 3> base_direction);

// A point object at `placement` taken whole: a vertex at its origin.
void attach_point(Attachment& a, std::array<double, 12> placement);

// Where mode `mode` puts the attachment (before any offset): see
// attach.rs's `Mode` for the numbers. `reversed` is FreeCAD's
// MapReversed, `parameter` its MapPathParameter.
AttachFrame attach_place(const Attachment& a, uint8_t mode, bool reversed, double parameter, double precision);

// The centre of mass of a face (BRepGProp's surface properties), what
// the kernel's mid-plane expression takes for a face's point.
std::array<double, 3> face_centre_of_mass(const Shape& face);

// A face's first circular edge in its own order (FreeCAD's `face.Edges`),
// null when it has none: what the kernel takes a round face's axis from.
std::unique_ptr<Shape> first_circle_edge(const Shape& face);

// A face's vertices in its own order (FreeCAD's `face.Vertexes`), x, y, z
// each.
rust::Vec<double> face_vertex_points(const Shape& face);

// An edge's two ends as the attacher reads them: its curve at its first
// and last parameters (0 and 1 for an endless one), x, y, z each.
std::array<double, 6> edge_ends(const Shape& edge);

// A shape's own placement, its top-level location (origin, then the x, y
// and z axes): what FreeCAD's attacher reads as the placement of the
// object holding a reference (Attacher.cpp, `Place`), as a body moved or
// copied by a Part::Compound with a Placement has it.
std::array<double, 12> shape_placement(const Shape& shape);

}  // namespace cad_occt
