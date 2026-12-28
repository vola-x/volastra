// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Drawings (src/hlr_ffi.rs, decoded by hlr.rs): a model projected onto a
// view plane with exact hidden-line removal (OCCT's HLRBRep, never
// TechDraw), optionally cut by section planes first; each projected curve
// typed in the view frame and named by the model element it draws; and the
// geometry of model elements as drawing references give it.
//
// FreeCAD's kernel did this in Python over HLRBRep_HLRToShape's
// compounds, and found each curve's model edge again by geometry: the
// compounds keep no link to it. Here HLR's own data is walked as
// HLRToShape walks it, so each piece is the same, and its edge (or, for
// an outline, its face) is read from the outliner's record of what each
// of its shapes came from: exact, and no search.
#pragma once

#include "cad-occt/cpp/bridge.h"
#include "cad-occt/cpp/occlude.h"

namespace cad_occt {

struct HlrResult;
struct ElementGeom;

// `model` is a compound whose children are the bodies, in order: sources
// are named by body (0-based) and the element's index on it (1-based, map
// order). `planes` is (origin, normal) six numbers at a time, the
// outermost section first and the section itself last; none: no section.
// `whole` are the bodies a section leaves uncut (an assembly's fasteners,
// shafts and pins): kept whole where it would cut them, gone only when they
// lie wholly on the side it takes away, and none of their faces a region.
// The hiding is split across `threads` threads, 0: as many as the model
// keeps busy on the cores worth one; the result is the same either way.
// Curves that are neither lines, arcs nor ellipses are polylines within
// `deflection` mm (0: 0.01). `cancel` stops it, between two bodies' cuts or
// two faces' hiding (a view cancelled).
// `hidden_at_most`: with more edges than this in bodies wholly behind others,
// those bodies' lines are left out and the result says so
// (`hidden_left_out`); the largest number leaves none out. `meshes` keeps
// what one view of the model makes for its next (occlude.h): the result is
// the same whatever it holds.
HlrResult hlr_project(const Shape& model,
                      std::array<double, 3> toward,
                      std::array<double, 3> right,
                      rust::Slice<const double> planes,
                      rust::Slice<const uint32_t> whole,
                      uint32_t threads,
                      double deflection,
                      uint32_t hidden_at_most,
                      const KeptMeshes& meshes,
                      const CancelFlag& cancel);

// Each of `kinds[i]`'s element `indices[i]` of `shape` (0 vertex, 1 edge,
// 2 face; 1-based) as a drawing reference gives its geometry (FreeCAD's
// kernel's geometry.element_geometry); kind 255 where there is none.
rust::Vec<ElementGeom> element_geometry(const Shape& shape,
                                        rust::Slice<const uint8_t> kinds,
                                        rust::Slice<const uint32_t> indices);

}  // namespace cad_occt
