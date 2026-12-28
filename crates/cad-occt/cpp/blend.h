// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's own fillet, for where OCCT's (ChFi3d) cannot
// walk a contour, cannot close a corner or builds something wrong: see
// blend.cpp. `fillet_edges` (ops.cpp) calls it only after OCCT's ways have
// failed or been refused, and holds what it builds to the same checks.
#pragma once

#include "cad-occt/cpp/bridge.h"

#include <BRepTools_History.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_List.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS_Edge.hxx>
#include <gp_Pnt.hxx>
#include <gp_Vec.hxx>

#include <vector>

namespace cad_occt {

// One edge of the base to round. (Which edges carry on from which the blend
// finds itself, from where their balls sit.)
struct BlendEdge {
    TopoDS_Edge edge;
    double radius;
};

struct Blended {
    TopoDS_Shape shape;
    // from the base to `shape`: faces generated from the edges rounded, the
    // faces and edges cut back modified, what the rounds took away removed
    occ::handle<BRepTools_History> history;
    // The faces of `shape` that are the first piece (1) and the last (2) of
    // a round made in pieces along an edge that closes on itself (a ring
    // between freeform faces). Every piece is generated from the one edge
    // and bounded alike, so the history alone names them alike, and the
    // engine then tells them apart by where they lie, a name that moves with
    // the radius: what a later feature holds of the round would be lost when
    // the radius is edited. Which piece starts at the edge's start does not
    // move, so the caller says it with the history (a sweep's `First` and
    // `Last`).
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> ends;
};

// Rounds `edges` of `base`, a solid. Throws Standard_Failure where it cannot
// (what it does not build yet, said by name; a round that does not close).
// `further`: not the tries made without it, but those that come after them:
// sheets run on as far and as straight as a slant takes, round faces run on at
// the ends, two rounds left to close each other off at a corner. Asked only
// where nothing else builds, so what builds without them stays as it is.
Blended blend_edges(
    const TopoDS_Shape& base, const std::vector<BlendEdge>& edges, const CancelFlag& cancel, bool further
);

// How far past an end of its edge a round of `radius` goes on before it leaves
// the part, going straight on: to where the line each contact runs along
// crosses the faces the edge ends at (`faces`, the vertex's; `one` and `other`
// the two it rolls on). `at` the end, `along` the way out of it, unit, and
// `contacts` where the ball there touches. Square to the edge a face cuts it
// off there and then; at a slant, a radius times the cotangent of it: six radii
// along a rim that turns ten degrees at a corner (a gear's tooth), and further
// the flatter. With a quarter over, for faces that curve; sixty
// radii at most, past which a round is a sliver. 0 where nothing takes it past.
double goes_on_past(
    const gp_Pnt& at,
    const gp_Vec& along,
    const gp_Pnt (&contacts)[2],
    const NCollection_List<TopoDS_Shape>& faces,
    const TopoDS_Shape& one,
    const TopoDS_Shape& other,
    double radius
);

}  // namespace cad_occt
