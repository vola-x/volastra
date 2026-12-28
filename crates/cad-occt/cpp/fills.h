// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT for cad-features's surface tools from curves
// (src/fills_ffi.rs): FreeCAD's Surface::Sections,
// Surface::GeomFillSurface, Surface::Filling and Surface::Sewing, and
// the app's kernel's own features beside them (features.Halves,
// features.Solid, features.Projected) and the FreeCAD side of Velar
// (velarium.py: the boundary sampled for Velarium, the face made on its
// surface). Every operation returns its history as ops.cpp's do (runs of
// six), for naming.
#pragma once

#include <memory>
#include <vector>

#include "cad-occt/cpp/bridge.h"
#include "cad-occt/src/ffi.rs.h"
#include "cad-occt/src/ops_ffi.rs.h"

namespace cad_occt {

struct VelarSides;

Made sections_made(const Shape& curves);
Made geomfill_made(const Shape& curves, rust::Slice<const uint8_t> reversed, uint8_t style);
Made filling_made(
    const Shape& boundary,
    const Shape& faces,
    rust::Slice<const int32_t> boundary_face,
    rust::Slice<const uint8_t> boundary_order,
    const Shape& unbound,
    rust::Slice<const int32_t> unbound_face,
    rust::Slice<const uint8_t> unbound_order,
    rust::Slice<const double> points
);
Made halves_made(const Shape& edge);
Made sewing_made(const Shape& shapes, double tolerance, const CancelFlag& cancel);
Made closed_solids_made(const Shape& shape);
Made knit_refine_made(const Shape& shape);
Made projected_made(
    const Shape& a,
    std::array<double, 3> na,
    const Shape& b,
    std::array<double, 3> nb,
    const CancelFlag& cancel
);

std::unique_ptr<std::vector<double>> edge_facts(const Shape& edges);
VelarSides velar_sides(
    const Shape& edges,
    const Shape& faces,
    rust::Slice<const int32_t> face_of,
    rust::Slice<const uint8_t> orders,
    rust::Slice<const uint8_t> against,
    rust::Slice<const uint32_t> counts
);
std::unique_ptr<std::vector<double>> edge_samples(const Shape& edge, uint32_t count);
std::unique_ptr<std::vector<double>> edge_tip(const Shape& edge, bool last);
std::unique_ptr<std::vector<double>> face_frame(const Shape& face, double x, double y, double z);
std::unique_ptr<std::vector<double>> face_nearest_frame(const Shape& face, double x, double y, double z);
std::unique_ptr<std::vector<double>> edge_nurbs(const Shape& shape, uint32_t edge);
Made bezier_edge_made(rust::Slice<const double> poles);
std::unique_ptr<std::vector<double>> edges_nearest(const Shape& a, const Shape& b);
Made edge_part_made(const Shape& edge, double from, double to);
Made skin_faces_made(
    rust::Slice<const uint32_t> sizes,
    rust::Slice<const double> poles,
    rust::Slice<const double> knots,
    uint32_t degree,
    bool ring,
    const Shape& edges,
    rust::Slice<const double> runs,
    const Shape& faces,
    rust::Slice<const int32_t> face_of
);
Made velar_face_made(
    rust::Slice<const double> poles,
    uint32_t nu,
    uint32_t nv,
    rust::Slice<const double> knots_u,
    rust::Slice<const double> knots_v,
    uint32_t degree,
    const Shape& edges,
    rust::Slice<const double> free,
    const Shape& faces,
    rust::Slice<const int32_t> face_of,
    bool settled
);
std::unique_ptr<std::vector<uint32_t>> knit_open_edges(const Shape& shape);
std::unique_ptr<std::vector<double>> shape_box(const Shape& shape, bool optimal);

}  // namespace cad_occt
