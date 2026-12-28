// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The operations, each OCCT's call sequence as FreeCAD makes it, with its
// history: a sketch's wires (SketchObject::buildShape, makeElementWires),
// faces from them (FaceMakerBullseye, makeElementFace), the prism
// (Extrusion::extrudeShape, makeElementPrism) and fillets (Part::Fillet).
// FreeCAD's sources, 26.3: src/Mod/Sketcher/App/SketchObject.cpp:398,
// src/Mod/Part/App/TopoShapeExpansion.cpp:3149, 4644, 4979,
// src/Mod/Part/App/FaceMakerBullseye.cpp, src/Mod/Part/App/FeatureFillet.cpp.
#include "cad-occt/src/ffi.rs.h"

#include <algorithm>
#include <cmath>
#include <list>
#include <vector>

#include "wires.h"
#include <functional>
#include <limits>

#include <ElSLib.hxx>
#include <gp_Pnt2d.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepLib_FindSurface.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <Bnd_Box.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <GC_MakeSegment.hxx>
#include <Geom_Circle.hxx>
#include <Geom_Plane.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Precision.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeFix_ShapeTolerance.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <gp_Ax2.hxx>
#include <gp_Circ.hxx>
#include <gp_Pln.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

enum Relation : uint8_t { Same = 0, Modified = 1, Generated = 2, First = 3, Last = 4 };

// The progress indicator OCCT's long operations ask whether to stop.
class Progress: public Message_ProgressIndicator {
public:
    explicit Progress(const CancelFlag& flag)
        : flag_(flag)
    {}

protected:
    bool UserBreak() override { return flag_.check(); }
    void Show(const Message_ProgressScope&, const bool) override {}

private:
    const CancelFlag& flag_;
};

void stopIfCancelled(const CancelFlag& cancel)
{
    if (cancel.is_cancelled()) {
        throw Cancelled();
    }
}

int kindIndex(TopAbs_ShapeEnum type)
{
    switch (type) {
        case TopAbs_VERTEX:
            return 0;
        case TopAbs_EDGE:
            return 1;
        case TopAbs_FACE:
            return 2;
        default:
            return -1;
    }
}

// A shape's vertices, edges and faces, each in map order.
struct Maps {
    ShapeMap of[3];
    explicit Maps(const TopoDS_Shape& s)
    {
        if (!s.IsNull()) {
            TopExp::MapShapes(s, TopAbs_VERTEX, of[0]);
            TopExp::MapShapes(s, TopAbs_EDGE, of[1]);
            TopExp::MapShapes(s, TopAbs_FACE, of[2]);
        }
    }
};

void link(
    OpOutput& out,
    const Maps& result,
    uint8_t input,
    int kind,
    int from,
    Relation relation,
    const TopoDS_Shape& to
)
{
    if (to.IsNull()) {
        return;
    }
    const int k = kindIndex(to.ShapeType());
    if (k < 0) {
        return;
    }
    const int j = result.of[k].FindIndex(to);
    if (j <= 0) {
        return;
    }
    out.links.push_back(Link {
        input,
        static_cast<uint8_t>(kind),
        static_cast<uint32_t>(from),
        relation,
        static_cast<uint8_t>(k),
        static_cast<uint32_t>(j)
    });
}

// What became of every vertex, edge and face of `input` in `algo`'s
// result: kept as it was, modified, generated something, deleted.
template<class Algo>
void history(Algo& algo, const TopoDS_Shape& input, uint8_t inputNo, const Maps& result, OpOutput& out)
{
    const Maps in(input);
    for (int k = 0; k < 3; ++k) {
        const ShapeMap& m = in.of[k];
        for (int i = 1; i <= m.Extent(); ++i) {
            const TopoDS_Shape& s = m(i);
            const int same = result.of[k].FindIndex(s);
            if (same > 0) {
                out.links.push_back(Link {
                    inputNo,
                    static_cast<uint8_t>(k),
                    static_cast<uint32_t>(i),
                    Same,
                    static_cast<uint8_t>(k),
                    static_cast<uint32_t>(same)
                });
            }
            for (const TopoDS_Shape& x : algo.Modified(s)) {
                link(out, result, inputNo, k, i, Modified, x);
            }
            for (const TopoDS_Shape& x : algo.Generated(s)) {
                link(out, result, inputNo, k, i, Generated, x);
            }
            if (same <= 0 && algo.IsDeleted(s)) {
                out.deleted.push_back(Gone {inputNo, static_cast<uint8_t>(k), static_cast<uint32_t>(i)});
            }
        }
    }
}

gp_Pnt pnt(const std::array<double, 3>& p)
{
    return gp_Pnt(p[0], p[1], p[2]);
}

gp_Dir dir(const std::array<double, 3>& d)
{
    return gp_Dir(d[0], d[1], d[2]);
}

// A sketch curve's edge, as Part::GeomCurve::toShape makes it from the
// sketch's geometry (BRepBuilderAPI_MakeEdge over its curve's range).
TopoDS_Edge curveEdge(const Curve3& c)
{
    occ::handle<Geom_Curve> curve;
    switch (c.kind) {
        case 0: {
            const gp_Pnt a = pnt(c.start);
            const gp_Pnt b = pnt(c.end);
            if (a.Distance(b) < Precision::Confusion()) {
                throw Standard_Failure("cad-occt: a line of no length");
            }
            curve = GC_MakeSegment(a, b).Value();
            break;
        }
        case 1: {
            const gp_Circ circle(gp_Ax2(pnt(c.centre), dir(c.normal), dir(c.x_axis)), c.radius);
            curve = new Geom_Circle(circle);
            break;
        }
        case 2: {
            const gp_Circ circle(gp_Ax2(pnt(c.centre), dir(c.normal), dir(c.x_axis)), c.radius);
            curve = GC_MakeArcOfCircle(circle, c.first, c.last, Standard_True).Value();
            break;
        }
        default:
            throw Standard_Failure("cad-occt: no such kind of curve");
    }
    BRepBuilderAPI_MakeEdge make(curve, curve->FirstParameter(), curve->LastParameter());
    return make.Edge();
}

// TopoShape::fix (TopoShape.cpp:3394): fixed on a copy first, and the
// shape itself only when that copy comes out different and valid.
TopoDS_Shape fixed(const TopoDS_Shape& s)
{
    BRepBuilderAPI_Copy copy(s, true, false);
    ShapeFix_Shape fix(copy.Shape());
    fix.Perform();
    if (fix.Shape().IsSame(copy.Shape())) {
        return s;
    }
    if (!BRepCheck_Analyzer(fix.Shape()).IsValid()) {
        return s;
    }
    ShapeFix_Shape fixThis(s);
    fixThis.Perform();
    if (BRepCheck_Analyzer(fixThis.Shape()).IsValid()) {
        return fixThis.Shape();
    }
    return s;
}

// FaceMakerBullseye::FaceDriller::getWireDirection: 1 when the wire
// runs counter-clockwise about the plane's normal.
int wireDirection(const gp_Pln& plane, const TopoDS_Wire& wire)
{
    BRepBuilderAPI_MakeFace make(plane, wire, /*Inside=*/Standard_True);
    const TopoDS_Face face = make.Face();
    if (face.IsNull()) {
        throw Standard_Failure("getWireDirection: Failed to create face from wire");
    }
    TopoDS_Iterator it(face, /*CumOri=*/Standard_False);
    return it.Value().Orientation() == wire.Orientation() ? 1 : -1;
}

// FaceMakerBullseye::FaceDriller, without the reuse of inner wires
// (FaceMakerRing's): a face on the plane, holes drilled into it. Whether
// a wire is a hole of it is asked of its outer wire alone and of the holes
// near the wire's point (the caller's index), never of the whole face with
// every hole so far: a plate of n holes was n classifications against
// faces of up to n holes, and a map of up to n holes' vertices, each.
class FaceDriller {
public:
    FaceDriller(const gp_Pln& plane, TopoDS_Wire outer)
        : plane_(plane)
    {
        if (wireDirection(plane_, outer) < 0) {
            outer.Reverse();
        }
        surface_ = new Geom_Plane(plane_);
        BRep_Builder builder;
        builder.MakeFace(face_, surface_, Precision::Confusion());
        builder.Add(face_, outer);
        outerWire_ = outer;
        // a face of its own (another TShape: holes added to face_ must not
        // reach it) for whether a point is inside the outer wire
        builder.MakeFace(outerFace_, surface_, Precision::Confusion());
        builder.Add(outerFace_, outer);
        TopExp::MapShapes(outer, TopAbs_VERTEX, own_);
    }

    // Whether `wire` (its first vertex `vertex`, at `uv` on the plane) lies
    // on this face (a hole of it): inside its outer wire, on none of its
    // vertices, and inside none of `near`, the holes of it whose boxes hold
    // the point (FaceDriller::hitTest, its plain case).
    bool hit(const TopoDS_Vertex& vertex, const gp_Pnt2d& uv, const std::vector<const TopoDS_Face*>& near) const
    {
        if (own_.FindIndex(vertex) > 0) {
            return false;
        }
        const double tol = BRep_Tool::Tolerance(vertex);
        if (BRepClass_FaceClassifier(outerFace_, uv, tol).State() != TopAbs_IN) {
            return false;
        }
        for (const TopoDS_Face* hole : near) {
            if (BRepClass_FaceClassifier(*hole, uv, tol).State() != TopAbs_OUT) {
                return false;
            }
        }
        return true;
    }

    void addHole(TopoDS_Wire wire)
    {
        if (wireDirection(plane_, wire) > 0) {
            wire.Reverse();
        }
        BRep_Builder().Add(face_, wire);
        TopExp::MapShapes(wire, TopAbs_VERTEX, own_);
    }

    const TopoDS_Face& face() const { return face_; }
    const TopoDS_Wire& outer() const { return outerWire_; }

private:
    gp_Pln plane_;
    occ::handle<Geom_Plane> surface_;
    TopoDS_Face face_;
    TopoDS_Face outerFace_;
    TopoDS_Wire outerWire_;
    ShapeMap own_;
};

// The wires' boxes on the plane, on a grid: which wires' boxes hold a
// point, in a lookup of a cell (the bulk matcher's grid, in 2D).
class LoopGrid {
public:
    struct Box {
        double u0, u1, v0, v1;
        bool holds(const gp_Pnt2d& p, double tol) const
        {
            return p.X() >= u0 - tol && p.X() <= u1 + tol && p.Y() >= v0 - tol && p.Y() <= v1 + tol;
        }
    };

    explicit LoopGrid(const std::vector<Box>& boxes)
        : boxes_(boxes)
    {
        if (boxes_.empty()) {
            return;
        }
        u0_ = v0_ = std::numeric_limits<double>::infinity();
        double u1 = -u0_, v1 = -v0_;
        for (const Box& b : boxes_) {
            u0_ = std::min(u0_, b.u0);
            v0_ = std::min(v0_, b.v0);
            u1 = std::max(u1, b.u1);
            v1 = std::max(v1, b.v1);
        }
        side_ = std::clamp(static_cast<int>(std::ceil(std::sqrt(static_cast<double>(boxes_.size())))), 1, 512);
        du_ = std::max((u1 - u0_) / side_, Precision::Confusion());
        dv_ = std::max((v1 - v0_) / side_, Precision::Confusion());
        cells_.resize(static_cast<size_t>(side_) * side_);
        for (size_t i = 0; i < boxes_.size(); ++i) {
            const Box& b = boxes_[i];
            for (int x = cellU(b.u0); x <= cellU(b.u1); ++x) {
                for (int y = cellV(b.v0); y <= cellV(b.v1); ++y) {
                    cells_[static_cast<size_t>(x) * side_ + y].push_back(i);
                }
            }
        }
    }

    // The wires whose boxes hold `p`.
    std::vector<size_t> holding(const gp_Pnt2d& p, double tol) const
    {
        std::vector<size_t> out;
        if (boxes_.empty()) {
            return out;
        }
        for (size_t i : cells_[static_cast<size_t>(cellU(p.X())) * side_ + cellV(p.Y())]) {
            if (boxes_[i].holds(p, tol)) {
                out.push_back(i);
            }
        }
        return out;
    }

private:
    int cellU(double u) const { return std::clamp(static_cast<int>(std::floor((u - u0_) / du_)), 0, side_ - 1); }
    int cellV(double v) const { return std::clamp(static_cast<int>(std::floor((v - v0_) / dv_)), 0, side_ - 1); }

    std::vector<Box> boxes_;
    double u0_ = 0, v0_ = 0, du_ = 1, dv_ = 1;
    int side_ = 1;
    std::vector<std::vector<size_t>> cells_;
};

void collectWires(const TopoDS_Shape& s, std::vector<TopoDS_Wire>& wires)
{
    switch (s.ShapeType()) {
        case TopAbs_COMPOUND:
            for (TopoDS_Iterator it(s); it.More(); it.Next()) {
                collectWires(it.Value(), wires);
            }
            break;
        case TopAbs_WIRE:
            wires.push_back(TopoDS::Wire(s));
            break;
        case TopAbs_EDGE:
            wires.push_back(BRepBuilderAPI_MakeWire(TopoDS::Edge(s)).Wire());
            break;
        case TopAbs_VERTEX:
            break;
        default:
            throw Standard_Failure("Shape must be a wire, edge or compound. Something else was supplied.");
    }
}

TopoDS_Shape oneOrCompound(const std::vector<TopoDS_Shape>& shapes)
{
    if (shapes.size() == 1) {
        return shapes.front();
    }
    TopoDS_Compound compound;
    BRep_Builder builder;
    builder.MakeCompound(compound);
    for (const TopoDS_Shape& s : shapes) {
        builder.Add(compound, s);
    }
    return compound;
}

}  // namespace

Wires sketch_wires(rust::Slice<const Curve3> curves)
{
    // each curve's edge, in the sketch's order, joined as
    // makeElementWires joins them (wires.h)
    std::vector<std::pair<int, TopoDS_Edge>> all;
    for (size_t i = 0; i < curves.size(); ++i) {
        all.emplace_back(static_cast<int>(i), curveEdge(curves[i]));
    }
    const JoinedEdges joined = joinEdges(all);
    const auto& placed = joined.placed;
    std::vector<TopoDS_Shape> wires;
    for (const TopoDS_Wire& wire : joined.wires) {
        wires.push_back(fixed(wire));
    }
    Wires out;
    out.shape = std::make_unique<Shape>();
    if (wires.empty()) {
        return out;
    }
    out.shape->shape = oneOrCompound(wires);
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> curveOf;
    for (const auto& [edge, c] : placed) {
        if (!curveOf.IsBound(edge)) {
            curveOf.Bind(edge, c);
        }
    }
    ShapeMap edges;
    TopExp::MapShapes(out.shape->shape, TopAbs_EDGE, edges);
    out.edge_curve.reserve(edges.Extent());
    for (int i = 1; i <= edges.Extent(); ++i) {
        const int* curve = curveOf.Seek(edges(i));
        out.edge_curve.push_back(curve ? *curve : -1);
    }
    return out;
}

// Whether the faces a face maker made are valid, as BRepCheck_Analyzer
// says, in n log n: its face check tries every pair of a face's wires for
// crossings (quadratic: 0.37 of the 0.43 s a profile of 1225 holes took).
// A face of up to 64 wires is checked whole; one of more, wire by wire,
// and the pairs of wires whose boxes on the plane meet (a sweep along u)
// by their distance.
bool profileValid(const std::vector<TopoDS_Shape>& faces, const gp_Pln& plane)
{
    for (const TopoDS_Shape& face : faces) {
        std::vector<TopoDS_Shape> wires;
        for (TopoDS_Iterator it(face); it.More(); it.Next()) {
            wires.push_back(it.Value());
        }
        if (wires.size() <= 64) {
            if (!BRepCheck_Analyzer(face).IsValid()) {
                return false;
            }
            continue;
        }
        struct Span {
            double u0, u1, v0, v1;
            size_t wire;
        };
        std::vector<Span> spans;
        for (size_t i = 0; i < wires.size(); ++i) {
            if (!BRepCheck_Analyzer(wires[i]).IsValid()) {
                return false;
            }
            Bnd_Box box;
            BRepBndLib::Add(wires[i], box);
            if (box.IsVoid()) {
                continue;
            }
            double x0, y0, z0, x1, y1, z1;
            box.Get(x0, y0, z0, x1, y1, z1);
            Span s {std::numeric_limits<double>::infinity(), -std::numeric_limits<double>::infinity(),
                    std::numeric_limits<double>::infinity(), -std::numeric_limits<double>::infinity(), i};
            for (const double x : {x0, x1}) {
                for (const double y : {y0, y1}) {
                    for (const double z : {z0, z1}) {
                        double u = 0, v = 0;
                        ElSLib::Parameters(plane, gp_Pnt(x, y, z), u, v);
                        s.u0 = std::min(s.u0, u);
                        s.u1 = std::max(s.u1, u);
                        s.v0 = std::min(s.v0, v);
                        s.v1 = std::max(s.v1, v);
                    }
                }
            }
            spans.push_back(s);
        }
        std::sort(spans.begin(), spans.end(), [](const Span& a, const Span& b) { return a.u0 < b.u0; });
        // the outer wire's box holds every hole's: it is not a pair to try
        const TopoDS_Shape outer = wires.front();
        for (size_t a = 0; a < spans.size(); ++a) {
            for (size_t b = a + 1; b < spans.size() && spans[b].u0 <= spans[a].u1; ++b) {
                const Span& p = spans[a];
                const Span& q = spans[b];
                if (q.v0 > p.v1 || p.v0 > q.v1) {
                    continue;
                }
                const TopoDS_Shape& w1 = wires[p.wire];
                const TopoDS_Shape& w2 = wires[q.wire];
                if (w1.IsSame(outer) || w2.IsSame(outer)) {
                    continue;
                }
                BRepExtrema_DistShapeShape d(w1, w2);
                if (!d.IsDone() || d.Value() <= Precision::Confusion()) {
                    return false;
                }
            }
        }
    }
    return true;
}

OpOutput make_faces(const Shape& input)
{
    OpOutput out;
    out.shape = std::make_unique<Shape>();
    if (input.shape.IsNull()) {
        throw Standard_Failure("Input shape is null.");
    }
    // a private copy, as Extrusion::extrudeShape copies its source
    BRepBuilderAPI_Copy copy(input.shape, true, false);
    std::vector<TopoDS_Wire> wires;
    collectWires(copy.Shape(), wires);
    if (wires.empty()) {
        throw Standard_Failure("The profile has no closed wire.");
    }
    for (const TopoDS_Wire& w : wires) {
        if (!BRep_Tool::IsClosed(w)) {
            throw Standard_Failure("Wire is not closed.");
        }
    }
    // the plane, which every wire must lie on
    gp_Pln plane;
    {
        TopoDS_Compound all;
        BRep_Builder builder;
        builder.MakeCompound(all);
        for (const TopoDS_Wire& w : wires) {
            builder.Add(all, BRepBuilderAPI_Copy(w).Shape());
        }
        BRepLib_FindSurface finder(all, -1, /*OnlyPlane=*/Standard_True);
        if (!finder.Found()) {
            throw Standard_Failure("Wires are not coplanar");
        }
        plane = GeomAdaptor_Surface(finder.Surface()).Plane();
    }
    // biggest first (WireInfo's order: by the square of the box's diagonal)
    struct Info {
        TopoDS_Wire wire;
        double extent;
        LoopGrid::Box box;
        // its place in the profile
        size_t given;
    };
    std::vector<Info> infos;
    for (size_t given = 0; given < wires.size(); ++given) {
        const TopoDS_Wire& w = wires[given];
        Bnd_Box box;
        BRepBndLib::AddOptimal(w, box, Standard_False);
        if (box.IsVoid()) {
            continue;
        }
        // the box on the plane: its corners' parameters bound the wire's
        double x0, y0, z0, x1, y1, z1;
        box.Get(x0, y0, z0, x1, y1, z1);
        LoopGrid::Box b {std::numeric_limits<double>::infinity(), -std::numeric_limits<double>::infinity(),
                         std::numeric_limits<double>::infinity(), -std::numeric_limits<double>::infinity()};
        for (const double x : {x0, x1}) {
            for (const double y : {y0, y1}) {
                for (const double z : {z0, z1}) {
                    double u = 0, v = 0;
                    ElSLib::Parameters(plane, gp_Pnt(x, y, z), u, v);
                    b.u0 = std::min(b.u0, u);
                    b.u1 = std::max(b.u1, u);
                    b.v0 = std::min(b.v0, v);
                    b.v1 = std::max(b.v1, v);
                }
            }
        }
        infos.push_back(Info {w, box.SquareExtent(), b, given});
    }
    std::stable_sort(infos.begin(), infos.end(), [](const Info& a, const Info& b) {
        return a.extent - b.extent > Precision::Confusion();
    });
    std::vector<LoopGrid::Box> boxes;
    boxes.reserve(infos.size());
    for (const Info& info : infos) {
        boxes.push_back(info.box);
    }
    const LoopGrid grid(boxes);
    // what each wire became: the face it is the outer of, or the face it
    // is a hole of (and its own face, for whether a point is in the hole)
    struct Role {
        int outerOf = -1;
        int holeOf = -1;
        TopoDS_Face region;
    };
    std::vector<Role> roles(infos.size());
    std::vector<FaceDriller> faces;
    faces.reserve(infos.size());
    for (size_t k = 0; k < infos.size(); ++k) {
        const TopoDS_Wire& wire = infos[k].wire;
        TopExp_Explorer first(wire, TopAbs_VERTEX);
        int on = -1;
        if (first.More()) {
            const TopoDS_Vertex vertex = TopoDS::Vertex(first.Current());
            double u = 0, v = 0;
            ElSLib::Parameters(plane, BRep_Tool::Pnt(vertex), u, v);
            const gp_Pnt2d uv(u, v);
            const double tol = BRep_Tool::Tolerance(vertex);
            // the wires before it whose boxes hold its point, the latest
            // first: the faces it may lie on, in the order FreeCAD tries
            // its faces, and their holes it may lie in
            std::vector<size_t> near = grid.holding(uv, tol);
            std::sort(near.begin(), near.end(), std::greater<size_t>());
            for (size_t j : near) {
                if (j >= k || roles[j].outerOf < 0) {
                    continue;
                }
                const int f = roles[j].outerOf;
                std::vector<const TopoDS_Face*> holes;
                for (size_t h : near) {
                    if (h < k && roles[h].holeOf == f) {
                        holes.push_back(&roles[h].region);
                    }
                }
                if (faces[static_cast<size_t>(f)].hit(vertex, uv, holes)) {
                    on = f;
                    break;
                }
            }
        }
        if (on >= 0) {
            faces[static_cast<size_t>(on)].addHole(wire);
            roles[k].holeOf = on;
            // the hole as a region of its own: a point in it is in no face
            // the hole is drilled in
            TopoDS_Wire region = wire;
            if (wireDirection(plane, region) < 0) {
                region.Reverse();
            }
            TopoDS_Face hole;
            BRep_Builder builder;
            builder.MakeFace(hole, new Geom_Plane(plane), Precision::Confusion());
            builder.Add(hole, region);
            roles[k].region = hole;
        }
        else {
            roles[k].outerOf = static_cast<int>(faces.size());
            faces.emplace_back(plane, wire);
        }
    }
    // the faces in the order the profile has their outer wires, never by size:
    // two loops of near sizes changed places as one grew, and every solid made
    // of them with it
    std::vector<std::pair<size_t, int>> order;
    for (size_t k = 0; k < infos.size(); ++k) {
        if (roles[k].outerOf >= 0) {
            order.emplace_back(infos[k].given, roles[k].outerOf);
        }
    }
    std::sort(order.begin(), order.end());
    std::vector<TopoDS_Shape> made;
    for (const auto& [given, f] : order) {
        made.push_back(faces[static_cast<size_t>(f)].face());
    }
    TopoDS_Shape result = oneOrCompound(made);
    // makeElementFace: an invalid result's tolerances limited and fixed
    if (!profileValid(made, plane)) {
        ShapeFix_ShapeTolerance tolerance;
        tolerance.LimitTolerance(result, Precision::Confusion(), Precision::Confusion(), TopAbs_SHAPE);
        ShapeFix_Shape fix(result);
        fix.Perform();
        result = fix.Shape();
    }
    out.shape->shape = result;

    // history: the input's vertices and edges are their copies, the same
    // elements in the faces; a face is generated by its outer wire's edges
    // (FaceMaker::postBuild names a face so)
    const Maps res(result);
    const Maps in(input.shape);
    for (int k = 0; k < 2; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            for (const TopoDS_Shape& x : copy.Modified(in.of[k](i))) {
                link(out, res, 0, k, i, Modified, x);
            }
        }
    }
    for (const FaceDriller& f : faces) {
        // a face the fix above made anew has no history: named by its
        // neighbours instead
        if (res.of[2].FindIndex(f.face()) <= 0) {
            continue;
        }
        ShapeMap outer;
        TopExp::MapShapes(f.outer(), TopAbs_EDGE, outer);
        for (int i = 1; i <= in.of[1].Extent(); ++i) {
            for (const TopoDS_Shape& x : copy.Modified(in.of[1](i))) {
                if (outer.FindIndex(x) > 0) {
                    link(out, res, 0, 1, i, Generated, f.face());
                }
            }
        }
    }
    return out;
}

OpOutput prism(const Shape& profile, std::array<double, 3> vector, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    if (profile.shape.IsNull()) {
        throw Standard_Failure("Cannot extrude empty shape");
    }
    // a vector that is no number passes the length check (NaN compares
    // false) and makes a prism of NaN geometry OCCT returns; what is made
    // of it then never returns
    if (!std::isfinite(vector[0]) || !std::isfinite(vector[1]) || !std::isfinite(vector[2])) {
        throw Standard_Failure("cad-occt: an extrusion that is not a number");
    }
    const gp_Vec v(vector[0], vector[1], vector[2]);
    if (v.Magnitude() < Precision::Confusion()) {
        throw Standard_Failure("Total length of extrusion is zero.");
    }
    BRepPrimAPI_MakePrism make(profile.shape, v);
    OpOutput out;
    out.shape = std::make_unique<Shape>();
    out.shape->shape = make.Shape();
    const Maps result(out.shape->shape);
    history(make, profile.shape, 0, result, out);
    // the start and end caps' elements: copies of the profile's
    const Maps in(profile.shape);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            link(out, result, 0, k, i, First, make.FirstShape(s));
            link(out, result, 0, k, i, Last, make.LastShape(s));
        }
    }
    stopIfCancelled(cancel);
    return out;
}

OpOutput fillet(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> radii,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (base.shape.IsNull()) {
        throw Standard_Failure("No object linked");
    }
    if (edges.size() != radii.size()) {
        throw Standard_Failure("cad-occt: an edge without its radius");
    }
    ShapeMap map;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, map);
    BRepFilletAPI_MakeFillet make(base.shape);
    for (size_t i = 0; i < edges.size(); ++i) {
        const int index = static_cast<int>(edges[i]);
        if (index < 1 || index > map.Extent()) {
            throw Standard_Failure("Invalid edge link");
        }
        // as Part::Fillet adds them: a radius at each end
        make.Add(radii[i], radii[i], TopoDS::Edge(map(index)));
    }
    occ::handle<Progress> progress = new Progress(cancel);
    make.Build(progress->Start());
    stopIfCancelled(cancel);
    TopoDS_Shape shape = make.Shape();
    if (shape.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    OpOutput out;
    out.shape = std::make_unique<Shape>();
    out.shape->shape = shape;
    const Maps result(shape);
    history(make, base.shape, 0, result, out);
    return out;
}

}  // namespace cad_occt
