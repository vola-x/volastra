// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT for cad-features's lofts and sweeps (src/sweeps_ffi.rs): FreeCAD's
// Part::Loft (BRepOffsetAPI_ThruSections) and Part::Sweep (BRepOffsetAPI_MakePipeShell) with the
// profiles FreeCAD prepares for them, the app's kernel's guided loft and what its sweeps' and
// lofts' profiles' holes make (sweeps.hole_solids). Every operation returns its history as
// ops.cpp's do (runs of six), for naming.
#pragma once

#include <memory>
#include <vector>

#include "cad-occt/cpp/bridge.h"
#include "cad-occt/src/ffi.rs.h"
#include "cad-occt/src/ops_ffi.rs.h"

namespace cad_occt {

Made loft_made(
    const Shape& profiles,
    const Shape& guides,
    bool solid,
    bool ruled,
    bool closed,
    int32_t max_degree,
    int32_t hole,
    const CancelFlag& cancel
);
Made pipe_made(
    const Shape& spine,
    const Shape& profiles,
    bool frenet,
    uint8_t transition,
    bool solid,
    int32_t hole,
    const CancelFlag& cancel
);
uint32_t hole_chains(const Shape& profiles, bool loft);
Made wires_made(const Shape& edges);
Made sub_shapes_made(const Shape& shape, uint8_t kind, rust::Slice<const uint32_t> indices);
std::unique_ptr<std::vector<double>> edge_discretized(const Shape& shape, uint32_t edge, uint32_t count);

}  // namespace cad_occt
