// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT for cad-features's solid features after the core
// (src/solids_ffi.rs): a body's face taken as a profile, an extrusion's
// draft (FreeCAD's ExtrusionHelper::makeElementDraft), a face offset along
// its normal (an end Offset From Surface), a shell (Part::Thickness over
// BRepOffsetAPI_MakeThickSolid) and a draft of faces (PartDesign::Draft
// over BRepOffsetAPI_DraftAngle) and a hole before it is placed
// (PartDesign::Hole's prototype). Kept apart from ops.cpp so sections that
// grow the bridge beside it (meshing) touch other files. Every operation
// returns its history as ops.cpp's do (runs of six), for naming.
#pragma once

#include "cad-occt/cpp/bridge.h"
#include "cad-occt/src/ffi.rs.h"
#include "cad-occt/src/ops_ffi.rs.h"

namespace cad_occt {

Made sub_shape_made(const Shape& shape, uint8_t kind, uint32_t index, bool copy);
bool loops_cross(const Shape& wires);
double max_tolerance(const Shape& shape);
Made split_face_by_edges(
    const Shape& face,
    const Shape& edges,
    rust::Slice<const double> keep_points,
    const CancelFlag& cancel
);
Made draft_prism(
    const Shape& profile,
    std::array<double, 3> direction,
    double length_fwd,
    double length_rev,
    double angle_fwd,
    double angle_rev,
    bool inner_inverted,
    const CancelFlag& cancel
);
Made draft_sheet(
    const Shape& profile,
    std::array<double, 3> direction,
    double length_fwd,
    double length_rev,
    double angle_fwd,
    double angle_rev,
    const CancelFlag& cancel
);
Made offset_face(const Shape& face, double offset);
std::array<double, 6> face_near(const Shape& face, std::array<double, 3> point);
rust::Vec<uint32_t> faces_tighter_than(const Shape& shape, double radius, bool convex);
Made thick_solid(
    const Shape& shape,
    rust::Slice<const uint32_t> faces,
    double offset,
    bool intersection_join,
    const CancelFlag& cancel
);
Made draft_faces(
    const Shape& shape,
    rust::Slice<const uint32_t> faces,
    std::array<double, 3> pull,
    double angle,
    std::array<double, 3> plane_origin,
    std::array<double, 3> plane_normal,
    const CancelFlag& cancel
);
Made hole_proto(rust::Slice<const double> profile, std::array<double, 3> z, std::array<double, 3> x);
Made wrapped_solid(
    std::array<double, 3> location,
    std::array<double, 3> axis,
    std::array<double, 3> x,
    double inner,
    double outer,
    rust::Slice<const uint32_t> counts,
    rust::Slice<const double> uv,
    bool exact);
Made edge_through(rust::Slice<const double> points);
Made boolean_plain(uint8_t op, const Shape& arguments, const Shape& tools, const CancelFlag& cancel);
bool line_hits(const Shape& shape, std::array<double, 3> a, std::array<double, 3> b);
Made part_cut(const Shape& base, const Shape& tools, const CancelFlag& cancel);
std::unique_ptr<Shape> moved_shape(const Shape& shape, std::array<double, 12> m);

}  // namespace cad_occt
