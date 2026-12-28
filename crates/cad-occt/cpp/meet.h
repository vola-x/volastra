// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Where bodies that lie in one another meet: the lines a face of one goes
// through a face of another along, which are edges of neither, for a drawing to
// draw.
#pragma once

#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <utility>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <Bnd_Box.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shape.hxx>
#include <gp_Pnt.hxx>
#include <gp_Vec.hxx>
#include <gp_XY.hxx>
#include <gp_XYZ.hxx>

#include "cad-occt/cpp/bridge.h"

namespace cad_occt {

// How many steps follow a curve's turns.
int pieces_of(const BRepAdaptor_Curve& c);

// A curve as short straight steps, each in a box that holds the curve there: what
// tells where two come together, at a small part of the cost of a distance
// between any two shapes.
struct Steps {
    BRepAdaptor_Curve curve;
    // toward the viewer, where the curves are to come together in the view alone
    std::optional<gp_XYZ> flat;
    std::vector<double> u;
    std::vector<gp_XYZ> p;
    std::vector<double> off;  // by step, how far the curve leaves it at most
    Bnd_Box box;

    explicit Steps(const TopoDS_Edge& e, std::optional<gp_XYZ> toward = std::nullopt);

    // Where this comes within `near_by` of the other, as its own parameters.
    void meets(Steps& o, double near_by, std::vector<double>& at);

    // Whether it may come within `near_by` of the place.
    bool passes(const gp_XYZ& at, double near_by) const;
    // Whether it runs within `near_by` of the other all along.
    bool along(const Steps& o, double near_by) const;

private:
    gp_XYZ seen(const gp_XYZ& at) const { return flat ? at - *flat * at.Dot(*flat) : at; }
    void d1(double at, gp_Pnt& q, gp_Vec& d) const;
};

// Tells most places well inside or outside a face's trimming at once, from its
// wires as polygons in the surface's parameters; the exact test takes a good
// while on a face of many edges, and only places near the rim need it.
struct Trimmed {
    std::vector<std::pair<gp_XY, gp_XY>> sides;
    double off = 0;  // how far the wires may leave the polygons
    gp_XY round {0, 0}, low {1e300, 1e300};
    bool told = false;

    explicit Trimmed(const TopoDS_Face& face);

    // whether the place is in the face; none near its rim
    std::optional<bool> has(gp_XY p) const;
    // whether it is in the polygons, however near its rim
    bool in_polygon(gp_XY p) const;

private:
    // the same place where the wires are, a turn or more round from it, as the
    // sides have it
    gp_XY beside(gp_XY p) const;
    static gp_XY turn(const gp_XY& p) { return {p.Y(), p.X()}; }
    bool turned = false;  // the sides have u and v the other way round
    // the sides by where they are up it: a hull's rim has thousands, and a place
    // is asked of the few beside it
    std::vector<std::vector<int>> bands;
    double band = 1;
    int band_of(double y) const;
};

// A line, with its curve in the parameters of both faces.
struct MetSaid;

struct Met {
    // the bodies, by their place, and the face of each, 1-based in
    // TopExp::MapShapes' order
    int body[2];
    int face[2];
    TopoDS_Edge edge;
};

// The lines of each two bodies, kept for a model's next view: they are of the
// model, not of the view, and are most of what they cost. Known by the bodies'
// shapes and places; two that no view has asked for in a while go.
class KeptMeets {
public:
    KeptMeets();
    ~KeptMeets();

private:
    friend std::vector<Met> where_bodies_meet(const std::vector<TopoDS_Shape>&,
                                              const std::vector<char>&,
                                              const KeptMeets&,
                                              int,
                                              const CancelFlag&,
                                              MetSaid*);
    struct Held;
    // held while they are worked out: views at once would each do it
    mutable std::mutex lock_;
    std::unique_ptr<Held> held_;
};

// How long each part of it took and how many it came to, for measuring.
struct MetSaid {
    int near = 0, crossing = 0, lines = 0, failed = 0;
    double meshed_ms = 0, crossed_ms = 0, exact_ms = 0, slowest_ms = 0;
};

// The lines of `bodies` (a null one is passed), placed as they are, in the
// order of the bodies and the faces. Bodies that only touch make none. Those of
// two `lasting` bodies (not made for this view, as a section's are) come from
// `kept` where it has them, and are put into it.
std::vector<Met> where_bodies_meet(const std::vector<TopoDS_Shape>& bodies,
                                   const std::vector<char>& lasting,
                                   const KeptMeets& kept,
                                   int threads,
                                   const CancelFlag& cancel,
                                   MetSaid* said = nullptr);

// For each line, the first that is the same one: bodies that lie on each other (a
// hull and the skin copied from it) each meet a third along it. Drawn once, it
// is on the faces of them all.
std::vector<int> first_of_same(const std::vector<Met>& lines);

}  // namespace cad_occt
