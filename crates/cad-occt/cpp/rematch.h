// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Update from File (src/rematch_ffi.rs, decoded by rematch.rs): what
// finding a face, edge or vertex of an imported body again on the file
// read anew measures of it (the app's kernel's rematch.py): what its
// surface or curve is and where (its carrier, in numbers that do not
// depend on how OCCT parametrises it), its size and centre, points well
// inside it with the normal at each, points just inside its rim; and how
// far a point is from an element, its boundary and its carrier, and the
// normal a face has where a point falls on it.
#pragma once

#include "cad-occt/cpp/bridge.h"

namespace cad_occt {

struct ElementMeasure;

// A shape's faces, edges and vertices in map order, for asking about each
// many times (`kind`: 0 vertex, 1 edge, 2 face; `index` 1-based). Read
// only once made: any number of threads may ask it at once.
class Elements {
public:
    explicit Elements(const TopoDS_Shape& shape);

    uint32_t count(uint8_t kind) const;
    // element `index` of `kind`, measured
    ElementMeasure measure(uint8_t kind, uint32_t index) const;
    // how far `point` is from it
    double distance(uint8_t kind, uint32_t index, std::array<double, 3> point) const;
    // how far `point` is from its boundary: a face's wires, an edge's
    // vertices
    double boundary_distance(uint8_t kind, uint32_t index, std::array<double, 3> point) const;
    // how far `point` is from the surface (a face) or curve (an edge) it
    // lies on, all of it
    double carrier_distance(uint8_t kind, uint32_t index, std::array<double, 3> point) const;
    // face `index`'s normal (its orientation applied) where `point`
    // projects on its surface; zero where it does not
    std::array<double, 3> normal_at(uint32_t index, std::array<double, 3> point) const;

private:
    const TopoDS_Shape& at(uint8_t kind, uint32_t index) const;
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> of_[3];
};

std::unique_ptr<Elements> elements_of(const Shape& shape);

// A shape's box as FreeCAD's TopoShape::getBoundBox measures one; NaN
// for an empty shape.
std::array<double, 6> bound_box(const Shape& shape);

}  // namespace cad_occt
