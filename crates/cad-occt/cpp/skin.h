// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A solid's faces offset together, joined along lines walked from the edges
// they share (skin.cpp), for `mitred_skin` in surfaces.cpp, which hands it to
// the bridge with its history.
#pragma once

#include <functional>
#include <utility>
#include <vector>

#include <Geom_Surface.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shape.hxx>

namespace cad_occt {

// The offset faces, each with the faces of the solid it is the offset of
// (1-based), and their edges, each with the solid's edge it lies beside.
struct Skin {
    std::vector<std::pair<std::vector<int>, TopoDS_Face>> faces;
    std::vector<std::pair<int, TopoDS_Edge>> edges;
};

// `solid`'s faces but those `opened` (by 1-based face) offset `distance`
// along their normals out of it, each carried on `reach` or more past the
// faces opened; not sewn. Throws where it cannot. `asked` is called between
// steps, and throws to stop.
Skin skinAlongEdges(
    const TopoDS_Shape& solid,
    const std::vector<bool>& opened,
    double distance,
    double reach,
    const std::function<void()>& asked
);

// Whether OCCT's offset loses the line two of `solid`'s faces but those `opened`
// meet along: their crease fades (it turns by 3 degrees or more at one place
// and by next to nothing at another) or closes to a knife's edge.
bool creaseLost(const TopoDS_Shape& solid, const std::vector<bool>& opened);

// `surface` carried on as itself to take in those parameters (`reaching` in
// surfaces.cpp); null where it cannot be.
occ::handle<Geom_Surface> surfaceReaching(const occ::handle<Geom_Surface>& surface, double u0, double u1, double v0, double v1);

}  // namespace cad_occt
