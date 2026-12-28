// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT, the modelling operations of the bridge with
// (src/ops_ffi.rs): booleans, refine, transforms, fillets and chamfers
// with their radii, revolve, the splitter that cuts an extrusion back to
// where it ends, 2D offsets for thin walls, and the measures the feature
// harness compares. Every operation returns its history as flat runs of
// six (input, from kind, from, relation, to kind, to), so naming
// (cad-topo) names its result.
#pragma once

#include "cad-occt/cpp/bridge.h"
#include "cad-occt/src/ffi.rs.h"

namespace cad_occt {

struct Made;
struct FilletReport;

Made transform_shape(const Shape& shape, std::array<double, 12> matrix, bool image);
Made scale_shape(
    const Shape& shape,
    std::array<double, 3> centre,
    std::array<double, 3> factors,
    std::array<double, 9> frame);
Made boolean_op(uint8_t op, const Shape& arguments, const Shape& tools, const CancelFlag& cancel);
Made refine_shape(const Shape& shape);
Made join_edges_at(const Shape& shape, rust::Slice<const double> points);
Made compound_made(const Shape& arguments, const Shape& tools);
Made refine_shape_direct(const Shape& shape);
Made mend_paces(const Shape& shape);
Made fillet_edges(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii,
    const CancelFlag& cancel
);
FilletReport fillet_report(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii
);
rust::String face_uv_dump(const Shape& shape, uint32_t face);
rust::Vec<uint32_t> wrapped_faces(const Shape& shape);
std::unique_ptr<Shape> fillet_occt(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii
);
rust::Vec<uint32_t> fillet_occt_made(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii
);
bool fillet_mend(const Shape& base, const Shape& result, uint8_t which);
rust::Vec<double> loose_edges(const Shape& base, const Shape& result, double limit);
rust::Vec<double> fillet_try(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii,
    rust::Slice<const double> params,
    uint8_t shape
);
Made chamfer_edges(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const uint32_t> faces,
    rust::Slice<const double> first,
    rust::Slice<const double> second,
    bool angle,
    const CancelFlag& cancel
);
Made revolve_shape(
    const Shape& profile,
    std::array<double, 3> point,
    std::array<double, 3> direction,
    double angle,
    const CancelFlag& cancel
);
Made split_keep(
    const Shape& shape,
    const Shape& tools,
    rust::Slice<const double> keep_points,
    const CancelFlag& cancel
);
Made offset_2d(const Shape& shape, double distance, bool intersection, bool fill);
Made join_wires(const Shape& edges);

bool check_valid(const Shape& shape, bool parallel);
std::array<double, 2> shape_weighed(const Shape& shape);
// The same to a few last digits, of what its faces were found to weigh before
// (`Weigher`): for what is held to far less than it.
std::array<double, 2> shape_weighed_roughly(const Shape& shape);
std::array<double, 3> solid_closure(const Shape& shape);
double shape_distance(const Shape& a, const Shape& b);
bool shapes_touch(const Shape& a, const Shape& b, double tolerance);
std::array<double, 7> nearest_points(const Shape& a, const Shape& b);
std::unique_ptr<std::vector<double>> point_distances(const Shape& shape, rust::Slice<const double> points);
uint8_t classify_point(const Shape& shape, std::array<double, 3> point, double tolerance);
std::unique_ptr<std::vector<double>> sample_points(const Shape& shape, uint32_t per_edge, uint32_t per_face);
std::unique_ptr<std::vector<double>> edge_points(const Shape& shape, uint32_t edge, uint32_t count);
std::unique_ptr<Shape> read_brep_text(rust::Str text);
rust::String write_brep_text(const Shape& shape);
std::unique_ptr<Shape> plane_face(std::array<double, 3> origin, std::array<double, 3> normal, double half);
std::unique_ptr<Shape> face_extended(
    const Shape& shape,
    uint32_t face,
    double reach,
    std::array<double, 3> toward,
    std::array<double, 3> way
);

}  // namespace cad_occt
