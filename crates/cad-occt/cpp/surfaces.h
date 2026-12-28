// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT for Cut and the surface tools on bodies
// (src/surfaces_ffi.rs): FreeCAD's slice of a shape by
// tools in its Split mode (BOPTools.SplitAPI over the general fuse, its
// shells split where they meet a tool), Part::Offset with and without its
// fill (Thicken, Offset Surface), the faces of a shape in shells by what
// they share, Delete Face's delete, patch (OCCT's defeaturing) and fill
// (OCCT's plate filling), Repair Surface's cuts put back in their faces, Extend Surface (the app's own, the kernel's
// surfacegeom.py ported) and Split Surface (the app's own).
// Kept apart from ops.cpp and solids.cpp so sections that grow the bridge
// beside it touch other files. Every
// operation returns its history as ops.cpp's do (runs of six), for naming.
//
// A failure in the user's words is thrown as "cad: <message>", a message
// of the catalogue by its id (`words` in surfaces.cpp), which the Rust side
// shows as the feature's own sentence, in the user's language.
#pragma once

#include "cad-occt/cpp/props.h"

#include "cad-occt/cpp/bridge.h"
#include "cad-occt/src/ffi.rs.h"
#include "cad-occt/src/ops_ffi.rs.h"

#include <memory>

// OCCT's patch 0027: an OCCT built before it keeps none, and a
// Cut builds as it did, only slower
#if __has_include(<IntTools_KeptPolyhedra.hxx>)
#include <IntTools_KeptPolyhedra.hxx>
#define CAD_KEPT_POLYHEDRA 1
#endif
// OCCT's patch 0071, the same
#if __has_include(<IntCurvesFace_KeptPolyhedra.hxx>)
#include <IntCurvesFace_KeptPolyhedra.hxx>
#define CAD_KEPT_CLASSIFIED 1
#endif
// OCCT's patch 0077, the same
#if __has_include(<BOPAlgo_KeptMeetings.hxx>)
#include <BOPAlgo_KeptMeetings.hxx>
#define CAD_KEPT_MEETINGS 1
#endif

namespace cad_occt {

// While one lives, the polyhedron of a freeform face is made once for every
// straight edge every boolean on every thread meets it with (OCCT's
// IntTools_KeptPolyhedra, patch 0027): a Cut slices each body in a boolean of
// its own, and each made the tool's faces' anew for every edge through them.
struct KeptPolyhedra {
#ifdef CAD_KEPT_POLYHEDRA
    IntTools_KeptPolyhedra kept;
#endif
};
std::unique_ptr<KeptPolyhedra> keep_polyhedra();

// Where faces and edges meet (OCCT's BOPAlgo_KeptMeetings, patch 0077) and what
// faces weigh (`WeighedFaces`) are kept from one boolean to the next: lets go of
// all of it.
void forget_kept();

// How many bytes of where they meet are kept, about.
std::size_t kept_meetings();

// While one lives, what each face is meshed into to say whether a point is
// inside a solid is worked out once (OCCT's IntCurvesFace_KeptPolyhedra, patch
// 0071). Known by the geometry as it is now, not by the solid, so one may live
// for a whole rebuild.
struct KeptChecks {
#ifdef CAD_KEPT_CLASSIFIED
    IntCurvesFace_KeptPolyhedra::KeepOpen kept;
#endif
};
std::unique_ptr<KeptChecks> keep_checks();

Made slice_shape(const Shape& base, const Shape& tools, bool apart, bool reach, const CancelFlag& cancel);
std::unique_ptr<std::vector<uint32_t>> child_elements(const Shape& whole);
rust::String pieces_fault(const Shape& base, const Shape& pieces);
Made offset_shape(const Shape& shape, double offset, bool fill, const CancelFlag& cancel);
bool has_c0(const Shape& shape);
Made offsettable_copy(const Shape& shape);
bool offset_lands(const Shape& source, const Shape& made, double distance, bool solid);
std::array<double, 2> offset_folds(const Shape& shape, double distance);
Made offset_faces(const Shape& bodies, rust::Slice<const uint32_t> faces, double distance, const CancelFlag& cancel);
bool crease_lost(const Shape& solid, rust::Slice<const uint32_t> opened);
Made mitred_skin(
    const Shape& solid,
    rust::Slice<const uint32_t> opened,
    double distance,
    double reach,
    double tolerance,
    const CancelFlag& cancel
);
Made delete_faces(const Shape& shape, rust::Slice<const uint32_t> faces);
Made remove_holes(const Shape& shape, rust::Slice<const uint32_t> edges);
Made patch_faces(const Shape& shape, rust::Slice<const uint32_t> faces, const CancelFlag& cancel);
Made fill_faces(const Shape& shape, rust::Slice<const uint32_t> faces, bool tangent);
Made extend_edges(
    const Shape& shape,
    rust::Slice<const uint32_t> picks,
    double distance,
    bool linear
);
std::array<double, 6> face_arrow(const Shape& shape, uint32_t face);
std::unique_ptr<std::vector<double>> face_outline(const Shape& shape, uint32_t face, uint32_t perEdge);
std::array<double, 6> edge_handle(const Shape& shape, uint32_t edge);
int32_t side_of(const Shape& piece, bool face, uint32_t index, const Shape& tool, uint32_t tool_face);
std::unique_ptr<std::vector<uint32_t>> open_edges(const Shape& shape);
Made split_faces(
    const Shape& shape,
    rust::Slice<const uint32_t> faces,
    const Shape& curves,
    std::array<double, 3> normal,
    bool extend,
    const CancelFlag& cancel
);
Made move_faces(const Shape& shape, rust::Slice<const uint32_t> picks, std::array<double, 12> matrix);

}  // namespace cad_occt
