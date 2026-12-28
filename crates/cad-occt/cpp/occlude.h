// SPDX-License-Identifier: LGPL-2.1-or-later

// What of a view lies wholly behind something else, told before the exact
// hiding (hlr.cpp) so that it need not ask.
//
// The hiding asks each face about each edge whose box it meets, and most of
// a big assembly is inside it or behind it: a building of a hundred parts
// took three minutes a view. Here each body is meshed coarsely and drawn into
// a grid of pixels that keeps, for each, how near the viewer something is
// that surely covers the whole of it. An edge or a face with every pixel it
// touches covered by something nearer is hidden whole; anything less sure is
// left to the hiding.
//
// The hiding slips where faces of two bodies lie on each other, or an edge
// along another, and leaves lines showing that are behind something, so the
// same grid is asked again of what it left (`hidden_of`). Exact rays from
// some 270,000 points it hid in four views of a boat of 500 bodies found
// every one covered.
#pragma once

#include <functional>
#include <memory>
#include <mutex>
#include <utility>
#include <vector>

#include <TopoDS_Shape.hxx>
#include <gp_Ax2.hxx>
#include <gp_Pnt.hxx>

#include "cad-occt/cpp/meet.h"

namespace cad_occt {

// The meshes a model's views were drawn into the grid with, kept for its next
// view: most of the time drawing them took was making them, and two views as
// wide as each other, or one drawn again after an edit, ask for the same ones. A mesh is a shape's (never changed once made) and as fine
// as was asked, to the last bit: a view of another size makes its own. It goes
// once nothing but this has its shape, and the ones longest unused go where
// they come to more than `kMost` bytes.
class KeptMeshes {
public:
    KeptMeshes();
    ~KeptMeshes();

    static constexpr size_t kMost = size_t(64) << 20;

    // where its bodies meet (meet.h)
    KeptMeets meets;

private:
    friend class Occluder;
    struct Held;
    mutable std::mutex lock_;
    std::unique_ptr<Held> held_;
};

std::unique_ptr<KeptMeshes> new_kept_meshes();

class Occluder {
public:
    // `bodies` (a null one is passed) seen as `frame` has it, its Z toward
    // the viewer. `threads` at most work at once. The meshes come from `kept`
    // where it has them, and those of the bodies that are `lasting` (not made
    // for this view, as a section's are) are put into it.
    Occluder(const std::vector<TopoDS_Shape>& bodies,
             const std::vector<char>& lasting,
             const gp_Ax2& frame,
             int threads,
             const KeptMeshes& kept);
    ~Occluder();

    // Whether the curve from `first` to `last` is hidden whole: `at` gives
    // its points, `pieces` how many steps follow its turns.
    bool hides_curve(const std::function<gp_Pnt(double)>& at, double first, double last, int pieces) const;

    // The stretches of it that are, as parameters from and to, in order.
    std::vector<std::pair<double, double>>
    hidden_of(const std::function<gp_Pnt(double)>& at, double first, double last, int pieces) const;

    // The faces hidden whole, by body, in TopExp::MapShapes' order (0 the
    // first).
    const std::vector<std::vector<char>>& faces() const;

private:
    struct Grid;
    // Each step along the curve, whether it is hidden, until `take` says no.
    template <typename F>
    void walk(const std::function<gp_Pnt(double)>& at, double first, double last, int pieces, F&& take) const;
    std::unique_ptr<Grid> grid_;
};

}  // namespace cad_occt
