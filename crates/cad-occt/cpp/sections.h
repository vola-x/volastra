// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT for a wing's sections (src/sections_ffi.rs): a body cut by planes across a span, as FreeCAD's
// Part cuts one (Shape.section, Shape.makeWires, Shape.slice,
// Edge.discretize), and what the engine reads off it to place them.
#pragma once

#include "cad-occt/cpp/bridge.h"
#include "cad-occt/src/ffi.rs.h"
#include "cad-occt/src/sections_ffi.rs.h"

namespace cad_occt {

SectionFacts section_facts(const Shape& shape);
SectionMesh section_mesh(const Shape& shape, double deflection);
rust::Vec<SectionOutline> section_cuts(
    const Shape& shape,
    rust::Slice<const double> span,
    rust::Slice<const double> e1,
    rust::Slice<const double> e2,
    rust::Slice<const double> ats,
    rust::Slice<const uint8_t> sliced,
    double share,
    double turn
);

}  // namespace cad_occt
