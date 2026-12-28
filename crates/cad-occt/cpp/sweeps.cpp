// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Lofts and sweeps, each OCCT's call sequence as FreeCAD makes it, with
// its history for naming (src/sweeps_ffi.rs). FreeCAD's sources, 26.3:
// src/Mod/Part/App/PartFeatures.cpp (Part::Loft 222, Part::Sweep 303),
// TopoShapeExpansion.cpp (prepareProfiles 2412, makeElementPipeShell
// 2444, makeElementLoft 4523 and its MapperThruSections 3639, splitWires
// 5570, makeElementWires 3154), TopoShape.cpp (makePipeShell 2065:
// Wire.makePipeShell, which the kernel's holes take), AppPartPy.cpp
// (sort_Edges 195, Part.makeLoft 2364), TopoShapeWirePyImp.cpp
// (Wire.discretize 464), BSplineCurvePyImp.cpp (interpolate 1093),
// GeometrySurfacePyImp.cpp (Surface.parameter 519, vIso 599). And the
// app's kernel's own, ported: loftguides.py (`through`: the sections a
// guided loft goes through) and sweeps.py (`hole_solids`: what a sweep's
// or a loft's profiles' holes make, taken out of it).
//
// OCCT writes into the profiles it lofts or sweeps (ThruSections' input is
// mutable unless told, and a pipe adds curves to its profile's edges), so
// every operation works on private copies, each element of a copy linked
// to its original's place for the history.
#include "cad-occt/src/sweeps_ffi.rs.h"
#include "cad-occt/cpp/said.h"

#include <algorithm>
#include <cmath>
#include <list>
#include <memory>
#include <string>
#include <vector>

#include <BRepAdaptor_CompCurve.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_FindPlane.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_UniformAbscissa.hxx>
#include <GProp_GProps.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_Curve.hxx>
#include <Geom_Plane.hxx>
#include <Geom_Surface.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <ShapeAnalysis_Surface.hxx>
#include <StdFail_NotDone.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <NCollection_DataMap.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Trsf.hxx>
#include <gp_XYZ.hxx>
#include <limits>

#include "wires.h"

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

// ops.cpp's relations (cad-occt's Relation).
enum : uint32_t { Same = 0, Modified = 1, Generated = 2, First = 3, Last = 4, Image = 5 };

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

const TopAbs_ShapeEnum KINDS[3] = {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE};

struct Maps {
    ShapeMap of[3];
    explicit Maps(const TopoDS_Shape& s)
    {
        if (!s.IsNull()) {
            for (int k = 0; k < 3; ++k) {
                TopExp::MapShapes(s, KINDS[k], of[k]);
            }
        }
    }
};

struct Runs {
    std::vector<uint32_t> links;
    std::vector<uint32_t> deleted;

    void link(uint32_t input, int kind, int from, uint32_t relation, int toKind, int to)
    {
        links.insert(links.end(), {
            input,
            static_cast<uint32_t>(kind),
            static_cast<uint32_t>(from),
            relation,
            static_cast<uint32_t>(toKind),
            static_cast<uint32_t>(to)
        });
    }

    void to(const Maps& result, uint32_t input, int kind, int from, uint32_t relation, const TopoDS_Shape& to)
    {
        if (to.IsNull()) {
            return;
        }
        const int k = kindIndex(to.ShapeType());
        if (k < 0) {
            return;
        }
        const int j = result.of[k].FindIndex(to);
        if (j > 0) {
            link(input, kind, from, relation, k, j);
        }
    }
};

Made made(const TopoDS_Shape& shape, Runs& runs)
{
    Made out;
    out.shape = std::make_unique<Shape>();
    out.shape->shape = shape;
    out.links = std::make_unique<std::vector<uint32_t>>(std::move(runs.links));
    out.deleted = std::make_unique<std::vector<uint32_t>>(std::move(runs.deleted));
    return out;
}

std::vector<TopoDS_Shape> childrenOf(const TopoDS_Shape& s)
{
    std::vector<TopoDS_Shape> out;
    if (s.IsNull()) {
        return out;
    }
    if (s.ShapeType() != TopAbs_COMPOUND) {
        out.push_back(s);
        return out;
    }
    for (TopoDS_Iterator it(s); it.More(); it.Next()) {
        out.push_back(it.Value());
    }
    return out;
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

int countOf(const TopoDS_Shape& s, TopAbs_ShapeEnum type)
{
    ShapeMap m;
    TopExp::MapShapes(s, type, m);
    return m.Extent();
}

// The `index`-th (1-based) sub-shape of `type`, as TopoShape's
// getSubTopoShape reads it: TopExp::MapShapes' order.
TopoDS_Shape subShape(const TopoDS_Shape& s, TopAbs_ShapeEnum type, int index)
{
    ShapeMap m;
    TopExp::MapShapes(s, type, m);
    return m(index);
}

// A private copy of `s` (its geometry too: OCCT writes into what it lofts
// or sweeps), and for each element of `s` (by its map index) its copy.
struct Copied {
    TopoDS_Shape shape;
    // of[k][i - 1]: element i of kind k of the original, copied
    std::vector<TopoDS_Shape> of[3];
};

Copied copied(const TopoDS_Shape& s)
{
    Copied out;
    if (s.IsNull()) {
        return out;
    }
    BRepBuilderAPI_Copy copier(s, Standard_True, Standard_False);
    out.shape = copier.Shape();
    const Maps in(s);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            out.of[k].push_back(copier.ModifiedShape(in.of[k](i)));
        }
    }
    return out;
}

// splitWires' Reorient of an outer wire (TopoShapeExpansion.cpp:5570): a
// wire of one edge made again round the edge turned FORWARD unless both
// are forward already (BRepFill_OffsetWire reads a circle's side from its
// edge alone), any other wire turned FORWARD.
TopoDS_Shape forwardWire(const TopoDS_Wire& w)
{
    int n = 0;
    TopoDS_Shape edge;
    for (TopExp_Explorer x(w, TopAbs_EDGE); x.More(); x.Next()) {
        ++n;
        edge = x.Current();
    }
    if (n == 1) {
        if (edge.Orientation() == TopAbs_FORWARD) {
            if (w.Orientation() == TopAbs_FORWARD) {
                return w;
            }
        }
        else {
            edge = edge.Oriented(TopAbs_FORWARD);
        }
        return BRepBuilderAPI_MakeWire(TopoDS::Edge(edge)).Wire();
    }
    if (w.Orientation() != TopAbs_FORWARD) {
        return w.Oriented(TopAbs_FORWARD);
    }
    return w;
}

// TopoShape::makeElementWires (TopoShapeExpansion.cpp:3154, connecting by
// tolerance): `s`'s edges in map order, each wire started at the first edge
// left and grown by the first edge left that meets it (wires.h), each wire
// fixed (TopoShape::fix). One wire, or a compound of them.
TopoDS_Shape makeWires(const TopoDS_Shape& s, JoinedEdges* joined = nullptr)
{
    ShapeMap edges;
    TopExp::MapShapes(s, TopAbs_EDGE, edges);
    if (edges.Extent() == 0) {
        throw Standard_Failure("Null shape");
    }
    std::vector<std::pair<int, TopoDS_Edge>> all;
    for (int i = 1; i <= edges.Extent(); ++i) {
        all.emplace_back(i, TopoDS::Edge(edges(i)));
    }
    JoinedEdges j = joinEdges(all);
    std::vector<TopoDS_Shape> wires;
    for (const TopoDS_Wire& w : j.wires) {
        wires.push_back(fixedWire(w));
    }
    if (joined) {
        *joined = std::move(j);
    }
    return oneOrCompound(wires);
}

// FreeCAD's prepareProfiles (TopoShapeExpansion.cpp:2412) of one section:
// a shape of one face is its outer wire (splitWires, the wire turned
// forward); one of edges and no wire, its edges joined into wires; then it
// is one wire, or one vertex, else refused in FreeCAD's words.
TopoDS_Shape prepared(const TopoDS_Shape& section)
{
    if (section.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    TopoDS_Shape shape = section;
    if (countOf(shape, TopAbs_FACE) == 1) {
        const TopoDS_Face face = TopoDS::Face(subShape(shape, TopAbs_FACE, 1));
        const TopoDS_Wire outer = BRepTools::OuterWire(face);
        shape = TopoDS_Shape();
        if (!outer.IsNull()) {
            for (TopExp_Explorer x(face, TopAbs_WIRE); x.More(); x.Next()) {
                if (x.Current().IsSame(outer)) {
                    shape = forwardWire(TopoDS::Wire(x.Current()));
                    break;
                }
            }
        }
        if (shape.IsNull()) {
            throw Standard_Failure("Profile shape is not a single vertex, edge, wire nor face.");
        }
    }
    else if (countOf(shape, TopAbs_WIRE) == 0 && countOf(shape, TopAbs_EDGE) > 0) {
        shape = makeWires(shape);
    }
    if (countOf(shape, TopAbs_WIRE) == 1) {
        return subShape(shape, TopAbs_WIRE, 1);
    }
    if (countOf(shape, TopAbs_VERTEX) == 1) {
        return subShape(shape, TopAbs_VERTEX, 1);
    }
    throw Standard_Failure("Profile shape is not a single vertex, edge, wire nor face.");
}

// The middle of a shape's mass, as TopoShape::getCenterOfGravity takes it
// (its lines' for a wire, its point for a vertex); false where it has none.
bool centreOf(const TopoDS_Shape& s, gp_Pnt& c)
{
    if (s.ShapeType() == TopAbs_VERTEX) {
        c = BRep_Tool::Pnt(TopoDS::Vertex(s));
        return true;
    }
    GProp_GProps props;
    if (countOf(s, TopAbs_SOLID) > 0) {
        BRepGProp::VolumeProperties(s, props);
    }
    else if (countOf(s, TopAbs_FACE) > 0) {
        BRepGProp::SurfaceProperties(s, props);
    }
    else if (countOf(s, TopAbs_EDGE) > 0) {
        BRepGProp::LinearProperties(s, props);
    }
    else {
        return false;
    }
    c = props.CentreOfMass();
    return true;
}

// makeElementLoft's checkProfiles: two sections one after the other are
// apart (FreeCAD refuses a loft of a section and itself).
bool apart(const TopoDS_Shape& a, const TopoDS_Shape& b)
{
    if (a.IsPartner(b)) {
        // the same TShape: placed apart (Base::Matrix4D's !=, each entry
        // to a double's epsilon)
        const gp_Trsf ta = a.Location().Transformation();
        const gp_Trsf tb = b.Location().Transformation();
        for (int r = 1; r <= 3; ++r) {
            for (int c = 1; c <= 4; ++c) {
                if (std::abs(ta.Value(r, c) - tb.Value(r, c)) > std::numeric_limits<double>::epsilon()) {
                    return true;
                }
            }
        }
        return false;
    }
    try {
        Bnd_Box ba, bb;
        BRepBndLib::Add(a, ba);
        BRepBndLib::Add(b, bb);
        if (!ba.CornerMin().IsEqual(bb.CornerMin(), Precision::Confusion())) {
            return true;
        }
        if (!ba.CornerMax().IsEqual(bb.CornerMax(), Precision::Confusion())) {
            return true;
        }
    }
    catch (const Standard_Failure&) {
        return false;
    }
    gp_Pnt ca, cb;
    if (!centreOf(a, ca) || !centreOf(b, cb)) {
        return true;
    }
    return !ca.IsEqual(cb, Precision::Confusion());
}

// ---------------------------------------------------------------- guides
//
// The app's kernel's loftguides.py, ported: the sections a guided loft
// goes through, each profile and between each two STATIONS of the plain
// loft's own sections moved onto the guides there.

constexpr int STATIONS = 8;
constexpr int SAMPLES = 96;
constexpr int TRACK = 400;
constexpr double FREE = 1.0 / 3.0;

// Python's `%` of floats: the sign of the divisor.
double pyMod(double a, double b)
{
    double r = std::fmod(a, b);
    if (r != 0.0 && ((r < 0.0) != (b < 0.0))) {
        r += b;
    }
    return r;
}

double length(const gp_XYZ& v)
{
    return std::sqrt(v.X() * v.X() + v.Y() * v.Y() + v.Z() * v.Z());
}

// Wire.discretize(Number=n): points at equal lengths along it.
std::vector<gp_XYZ> discretized(const TopoDS_Wire& w, int n)
{
    BRepAdaptor_CompCurve adapt(w);
    GCPnts_UniformAbscissa d;
    d.Initialize(adapt, n, adapt.FirstParameter(), adapt.LastParameter());
    if (!d.IsDone() || d.NbPoints() <= 0) {
        throw Standard_Failure("Discretization of wire failed");
    }
    std::vector<gp_XYZ> out;
    for (int i = 1; i <= d.NbPoints(); ++i) {
        out.push_back(adapt.Value(d.Parameter(i)).XYZ());
    }
    return out;
}

// loftguides.Track: a wire read at TRACK points equally spaced along it.
struct Track {
    std::vector<gp_XYZ> pts;
    bool closed = false;

    static Track of(const TopoDS_Wire& w, bool closed)
    {
        Track t;
        t.closed = closed;
        t.pts = discretized(w, closed ? TRACK + 1 : TRACK);
        if (closed && !t.pts.empty()) {
            t.pts.pop_back();
        }
        return t;
    }

    Track reversed() const
    {
        Track t;
        t.closed = closed;
        t.pts.assign(pts.rbegin(), pts.rend());
        if (closed && !t.pts.empty()) {
            std::rotate(t.pts.begin(), t.pts.end() - 1, t.pts.end());
        }
        return t;
    }

    // a closed track starting at parameter `a` (Python's round: half to
    // even, as nearbyint rounds)
    Track shifted(double a) const
    {
        const long n = static_cast<long>(pts.size());
        long k = static_cast<long>(std::nearbyint(a * static_cast<double>(n)));
        k = ((k % n) + n) % n;
        Track t;
        t.closed = true;
        t.pts.assign(pts.begin() + k, pts.end());
        t.pts.insert(t.pts.end(), pts.begin(), pts.begin() + k);
        return t;
    }

    gp_XYZ at(double a) const
    {
        const size_t n = pts.size();
        gp_XYZ p, q;
        double f;
        if (closed) {
            const double x = pyMod(a, 1.0) * static_cast<double>(n);
            const size_t i = static_cast<size_t>(std::floor(x)) % n;
            f = x - std::floor(x);
            p = pts[i];
            q = pts[(i + 1) % n];
        }
        else {
            const double x = std::min(std::max(a, 0.0), 1.0) * static_cast<double>(n - 1);
            const size_t i = std::min(static_cast<size_t>(std::floor(x)), n - 2);
            f = x - static_cast<double>(i);
            p = pts[i];
            q = pts[i + 1];
        }
        return p + (q - p) * f;
    }

    double param(const gp_XYZ& point) const
    {
        const size_t n = pts.size();
        const size_t segs = closed ? n : n - 1;
        double best = -1.0;
        double where = 0.0;
        for (size_t i = 0; i < segs; ++i) {
            const gp_XYZ& p = pts[i];
            const gp_XYZ& q = pts[(i + 1) % n];
            const gp_XYZ d = q - p;
            const double l2 = d.Dot(d);
            const double f = l2 < 1e-30 ? 0.0 : std::max(0.0, std::min(1.0, (point - p).Dot(d) / l2));
            const double dist = length(p + d * f - point);
            if (best < 0.0 || dist < best) {
                best = dist;
                where = static_cast<double>(i) + f;
            }
        }
        return where / static_cast<double>(segs);
    }
};

using Anchor = std::pair<double, gp_XYZ>;

// loftguides._anchors: each guide's place round a section and how far it
// moves there, and a still point in the middle of every gap between them
// wider than FREE.
std::vector<Anchor> anchors(std::vector<Anchor> stations, bool closed)
{
    const gp_XYZ still(0.0, 0.0, 0.0);
    std::stable_sort(stations.begin(), stations.end(), [](const Anchor& a, const Anchor& b) {
        return a.first < b.first;
    });
    std::vector<Anchor> out;
    const size_t n = stations.size();
    if (closed) {
        for (size_t k = 0; k < n; ++k) {
            const double a = stations[k].first;
            out.push_back(stations[k]);
            const double next = stations[(k + 1) % n].first + (k + 1 == n ? 1.0 : 0.0);
            if (next - a > FREE) {
                out.emplace_back(a + (next - a) / 2, still);
            }
        }
        return out;
    }
    if (n > 0 && stations[0].first > FREE) {
        out.emplace_back(0.0, still);
    }
    for (size_t k = 0; k < n; ++k) {
        const double a = stations[k].first;
        out.push_back(stations[k]);
        if (k + 1 < n && stations[k + 1].first - a > FREE) {
            out.emplace_back((a + stations[k + 1].first) / 2, still);
        }
    }
    if (n > 0 && stations[n - 1].first < 1.0 - FREE) {
        out.emplace_back(1.0, still);
    }
    return out;
}

// loftguides._moved: how far the point at parameter `a` moves, blended
// smoothly between the anchors either side of it.
gp_XYZ moved(const std::vector<Anchor>& given, double a, bool closed)
{
    if (given.empty()) {
        return gp_XYZ(0.0, 0.0, 0.0);
    }
    if (given.size() == 1) {
        return given[0].second;
    }
    std::vector<Anchor> pts = given;
    if (closed) {
        pts.emplace_back(pts[0].first + 1.0, pts[0].second);
        if (a < pts[0].first) {
            a += 1.0;
        }
    }
    else {
        if (a <= pts[0].first) {
            return pts[0].second;
        }
        if (a >= pts.back().first) {
            return pts.back().second;
        }
    }
    for (size_t k = 0; k + 1 < pts.size(); ++k) {
        const double a0 = pts[k].first;
        const double a1 = pts[k + 1].first;
        if (a0 <= a && a <= a1) {
            const double f = a1 - a0 < 1e-12 ? 0.0 : (a - a0) / (a1 - a0);
            const double w = (1 - std::cos(M_PI * f)) / 2;
            return pts[k].second * (1 - w) + pts[k + 1].second * w;
        }
    }
    return pts.back().second;
}

// Part.__sortEdges__ (AppPartPy.cpp:195, sort_Edges): the edges in a chain
// from the first, end to end, an edge that runs the other way made again
// reversed; the edges left once the chain closes or nothing meets it stay
// in `edges`.
std::list<TopoDS_Edge> sortEdges(double tol3d, std::list<TopoDS_Edge>& edges)
{
    tol3d = tol3d * tol3d;
    struct EdgePoints {
        gp_Pnt v1, v2;
        std::list<TopoDS_Edge>::iterator it;
        TopoDS_Edge edge;
    };
    std::list<EdgePoints> points;
    for (auto it = edges.begin(); it != edges.end(); ++it) {
        EdgePoints ep;
        TopExp_Explorer xp(*it, TopAbs_VERTEX);
        ep.v1 = BRep_Tool::Pnt(TopoDS::Vertex(xp.Current()));
        xp.Next();
        ep.v2 = BRep_Tool::Pnt(TopoDS::Vertex(xp.Current()));
        ep.it = it;
        ep.edge = *it;
        points.push_back(ep);
    }
    if (points.empty()) {
        return {};
    }
    std::list<TopoDS_Edge> sorted;
    gp_Pnt first = points.front().v1;
    gp_Pnt last = points.front().v2;
    sorted.push_back(points.front().edge);
    edges.erase(points.front().it);
    points.erase(points.begin());
    auto reversedEdge = [](const TopoDS_Edge& e) -> TopoDS_Edge {
        double f, l;
        BRepLib::BuildCurves3d(e);
        const occ::handle<Geom_Curve>& curve = BRep_Tool::Curve(e, f, l);
        if (curve.IsNull()) {
            return TopoDS_Edge();
        }
        const double rf = curve->ReversedParameter(f);
        const double rl = curve->ReversedParameter(l);
        return BRepBuilderAPI_MakeEdge(curve->Reversed(), rl, rf);
    };
    while (!points.empty()) {
        auto p = points.begin();
        for (; p != points.end(); ++p) {
            if (p->v1.SquareDistance(last) <= tol3d) {
                last = p->v2;
                sorted.push_back(p->edge);
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
            if (p->v2.SquareDistance(first) <= tol3d) {
                first = p->v1;
                sorted.push_front(p->edge);
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
            if (p->v2.SquareDistance(last) <= tol3d) {
                last = p->v1;
                const TopoDS_Edge r = reversedEdge(p->edge);
                if (!r.IsNull()) {
                    sorted.push_back(r);
                }
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
            if (p->v1.SquareDistance(first) <= tol3d) {
                first = p->v2;
                const TopoDS_Edge r = reversedEdge(p->edge);
                if (!r.IsNull()) {
                    sorted.push_front(r);
                }
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
        }
        if (p == points.end() || last.SquareDistance(first) <= tol3d) {
            return sorted;
        }
    }
    return sorted;
}

// Part.Wire(edges): BRepBuilderAPI_MakeWire adding each in order.
TopoDS_Wire wireOf(const std::list<TopoDS_Edge>& edges)
{
    BRepBuilderAPI_MakeWire make;
    for (const TopoDS_Edge& e : edges) {
        make.Add(e);
    }
    return make.Wire();
}

// `shape`'s edges in map order, as `Shape.Edges` lists them.
std::list<TopoDS_Edge> edgesOf(const TopoDS_Shape& shape)
{
    std::list<TopoDS_Edge> out;
    ShapeMap m;
    TopExp::MapShapes(shape, TopAbs_EDGE, m);
    for (int i = 1; i <= m.Extent(); ++i) {
        out.push_back(TopoDS::Edge(m(i)));
    }
    return out;
}

// loftguides.wires: a guide's curves end to end as one wire
// (Part.sortEdges, one chain); refused in the kernel's words otherwise.
TopoDS_Wire guideWire(const TopoDS_Shape& guide, size_t index)
{
    std::list<TopoDS_Edge> edges = edgesOf(guide);
    if (edges.empty()) {
        cad_said::said(cad_said::words(
            "occt-sweeps-guide-is-gone", {cad_said::count("guide", index + 1)}
        ));
    }
    std::list<TopoDS_Edge> chain = sortEdges(Precision::Confusion(), edges);
    if (!edges.empty()) {
        cad_said::said(cad_said::words(
            "occt-sweeps-guide-is-curves-that-do-not",
            {cad_said::count("guide", index + 1)}
        ));
    }
    return wireOf(chain);
}

// loftguides.profile_wire: a guided loft's section as the one wire it
// takes: a region's or a face's outline (as the face holds it), or a
// chain of curves.
TopoDS_Wire guidedProfile(const TopoDS_Shape& section)
{
    const std::string one = cad_said::words("occt-sweeps-a-loft-with-guide-curves-takes");
    if (countOf(section, TopAbs_FACE) > 0) {
        if (countOf(section, TopAbs_FACE) != 1) {
            cad_said::said(one);
        }
        const TopoDS_Face face = TopoDS::Face(subShape(section, TopAbs_FACE, 1));
        if (countOf(face, TopAbs_WIRE) != 1) {
            cad_said::said(one);
        }
        return BRepTools::OuterWire(face);
    }
    if (countOf(section, TopAbs_WIRE) != 1) {
        cad_said::said(one);
    }
    return TopoDS::Wire(subShape(section, TopAbs_WIRE, 1));
}

double diagonal(const TopoDS_Shape& s)
{
    Bnd_Box box;
    BRepBndLib::Add(s, box);
    box.SetGap(0.0);
    if (box.IsVoid()) {
        return 0.0;
    }
    return std::sqrt(box.SquareExtent());
}

// FreeCAD's distToShape: (distance, the first solution's points).
bool distance(const TopoDS_Shape& a, const TopoDS_Shape& b, double& d, gp_Pnt& onA, gp_Pnt& onB)
{
    BRepExtrema_DistShapeShape ext;
    ext.SetDeflection(Precision::Confusion());
    ext.SetMultiThread(true);
    ext.LoadS1(a);
    ext.LoadS2(b);
    ext.Perform();
    if (!ext.IsDone() || ext.NbSolution() == 0) {
        return false;
    }
    d = ext.Value();
    onA = ext.PointOnShape1(1);
    onB = ext.PointOnShape2(1);
    return true;
}

// Part.makeLoft(sections, solid, ruled, closed, degree) of wires as they
// are (makeElementLoft's prepareProfiles keeps a wire as it is).
TopoDS_Shape plainLoft(
    const std::vector<TopoDS_Shape>& sections,
    bool solid,
    int degree,
    const CancelFlag& cancel
)
{
    BRepOffsetAPI_ThruSections gen(solid ? Standard_True : Standard_False, Standard_False);
    gen.SetMaxDegree(degree);
    for (const TopoDS_Shape& s : sections) {
        if (s.ShapeType() == TopAbs_VERTEX) {
            gen.AddVertex(TopoDS::Vertex(s));
        }
        else {
            gen.AddWire(TopoDS::Wire(s));
        }
    }
    gen.CheckCompatibility(Standard_True);
    occ::handle<Progress> progress = new Progress(cancel);
    gen.Build(progress->Start());
    stopIfCancelled(cancel);
    return gen.Shape();
}

// loftguides.through: the sections a guided loft goes through.
std::vector<TopoDS_Shape> through(
    const std::vector<TopoDS_Wire>& profiles,
    const std::vector<TopoDS_Wire>& guides,
    const CancelFlag& cancel
)
{
    const bool closed = BRep_Tool::IsClosed(profiles[0]);
    for (const TopoDS_Wire& p : profiles) {
        if (BRep_Tool::IsClosed(p) != closed) {
            cad_said::said(cad_said::words("occt-sweeps-a-lofts-profiles-are-all-closed"));
        }
    }
    TopoDS_Shape plain;
    try {
        std::vector<TopoDS_Shape> sections(profiles.begin(), profiles.end());
        plain = plainLoft(sections, false, 5, cancel);
    }
    catch (const Cancelled&) {
        throw;
    }
    catch (const Standard_Failure&) {
        cad_said::said(cad_said::words("occt-sweeps-these-profiles-do-not-loft"));
    }
    std::vector<TopoDS_Face> faces;
    {
        ShapeMap m;
        TopExp::MapShapes(plain, TopAbs_FACE, m);
        for (int i = 1; i <= m.Extent(); ++i) {
            faces.push_back(TopoDS::Face(m(i)));
        }
    }
    if (faces.empty()) {
        cad_said::said(cad_said::words("occt-sweeps-these-profiles-do-not-loft"));
    }
    std::vector<occ::handle<Geom_Surface>> surfaces;
    std::vector<std::array<double, 4>> ranges;
    for (const TopoDS_Face& f : faces) {
        surfaces.push_back(BRep_Tool::Surface(f));
        double u0, u1, v0, v1;
        BRepTools::UVBounds(f, u0, u1, v0, v1);
        ranges.push_back({u0, u1, v0, v1});
    }
    std::vector<Track> tracks;
    for (const TopoDS_Wire& g : guides) {
        tracks.push_back(Track::of(g, false));
    }
    // where each profile is across the plain loft
    std::vector<double> v;
    for (const TopoDS_Wire& p : profiles) {
        const gp_Pnt q = BRep_Tool::Pnt(TopoDS::Vertex(subShape(p, TopAbs_VERTEX, 1)));
        const TopoDS_Vertex at = BRepBuilderAPI_MakeVertex(q).Vertex();
        size_t best = 0;
        double nearest = -1.0;
        for (size_t k = 0; k < faces.size(); ++k) {
            double d;
            gp_Pnt a, b;
            if (!distance(faces[k], at, d, a, b)) {
                continue;
            }
            if (nearest < 0.0 || d < nearest) {
                nearest = d;
                best = k;
            }
        }
        ShapeAnalysis_Surface sas(surfaces[best]);
        v.push_back(sas.ValueOfUV(q, Precision::Confusion()).Y());
    }
    // where each guide crosses each profile, along the guide
    std::vector<std::vector<double>> s;
    for (size_t j = 0; j < guides.size(); ++j) {
        std::vector<double> col;
        for (size_t i = 0; i < profiles.size(); ++i) {
            double d = 0.0;
            gp_Pnt onP, onG;
            if (!distance(profiles[i], guides[j], d, onP, onG)) {
                throw Standard_Failure("BRepExtrema_DistShapeShape failed");
            }
            const double size = std::max(diagonal(profiles[i]), 1.0);
            if (d > 1e-4 * size + 1e-6) {
                cad_said::said(cad_said::words(
                    "occt-sweeps-guide-does-not-touch-profile",
                    {cad_said::count("guide", j + 1), cad_said::count("profile", i + 1)}
                ));
            }
            col.push_back(tracks[j].param(onG.XYZ()));
        }
        if (col.back() < col.front()) {
            tracks[j] = tracks[j].reversed();
            for (double& c : col) {
                c = 1.0 - c;
            }
        }
        s.push_back(col);
    }

    // the plain loft's section at `vv`, from its first face's start on, the
    // way its faces run
    auto natural = [&](double vv) -> Track {
        std::list<TopoDS_Edge> edges;
        for (size_t k = 0; k < faces.size(); ++k) {
            const occ::handle<Geom_Curve> c = surfaces[k]->VIso(vv);
            if (c.IsNull()) {
                throw Standard_Failure("failed to create v iso curve");
            }
            edges.push_back(BRepBuilderAPI_MakeEdge(c, ranges[k][0], ranges[k][1]).Edge());
        }
        std::list<TopoDS_Edge> sorted = sortEdges(Precision::Confusion(), edges);
        Track t = Track::of(wireOf(sorted), closed);
        const double u0 = ranges[0][0];
        const double u1 = ranges[0][1];
        const gp_XYZ start = surfaces[0]->Value(u0, vv).XYZ();
        const gp_XYZ ahead = surfaces[0]->Value(u0 + (u1 - u0) * 0.01, vv).XYZ();
        if (closed) {
            t = t.shifted(t.param(start));
            if (length(t.at(0.002) - ahead) > length(t.reversed().at(0.002) - ahead)) {
                t = t.reversed();
            }
        }
        else if (length(t.at(0.0) - start) > length(t.at(1.0) - start)) {
            t = t.reversed();
        }
        return t;
    };

    std::vector<TopoDS_Shape> out {profiles[0]};
    const int n = SAMPLES;
    std::vector<double> params;
    for (int k = 0; k < n; ++k) {
        params.push_back(closed ? static_cast<double>(k) / n : static_cast<double>(k) / (n - 1));
    }
    for (size_t i = 0; i + 1 < profiles.size(); ++i) {
        for (int k = 1; k <= STATIONS; ++k) {
            stopIfCancelled(cancel);
            const double f = static_cast<double>(k) / (STATIONS + 1);
            const Track t = natural(v[i] + f * (v[i + 1] - v[i]));
            std::vector<Anchor> stations;
            for (size_t j = 0; j < guides.size(); ++j) {
                const gp_XYZ target = tracks[j].at(s[j][i] + f * (s[j][i + 1] - s[j][i]));
                const double c = t.param(target);
                stations.emplace_back(c, target - t.at(c));
            }
            const std::vector<Anchor> held = anchors(stations, closed);
            occ::handle<NCollection_HArray1<gp_Pnt>> pts = new NCollection_HArray1<gp_Pnt>(1, n);
            for (int m = 0; m < n; ++m) {
                pts->SetValue(m + 1, gp_Pnt(t.at(params[m]) + moved(held, params[m], closed)));
            }
            GeomAPI_Interpolate interpolate(pts, closed ? Standard_True : Standard_False, Precision::Approximation());
            interpolate.Perform();
            if (!interpolate.IsDone()) {
                throw Standard_Failure("failed to interpolate points");
            }
            const occ::handle<Geom_BSplineCurve> curve = interpolate.Curve();
            const TopoDS_Edge e =
                BRepBuilderAPI_MakeEdge(curve, curve->FirstParameter(), curve->LastParameter()).Edge();
            out.push_back(BRepBuilderAPI_MakeWire(e).Wire());
        }
        out.push_back(profiles[i + 1]);
    }
    return out;
}

// ----------------------------------------------------------------- holes

// sweeps._holes: a face's wires but its outer one, as the face holds them
// (Face.Wires' order).
std::vector<TopoDS_Wire> holesOf(const TopoDS_Face& face)
{
    const TopoDS_Wire outer = BRepTools::OuterWire(face);
    std::vector<TopoDS_Wire> out;
    ShapeMap m;
    TopExp::MapShapes(face, TopAbs_WIRE, m);
    for (int i = 1; i <= m.Extent(); ++i) {
        if (!m(i).IsSame(outer)) {
            out.push_back(TopoDS::Wire(m(i)));
        }
    }
    return out;
}

gp_Pnt wireCentre(const TopoDS_Wire& w)
{
    GProp_GProps props;
    BRepGProp::LinearProperties(w, props);
    return props.CentreOfMass();
}

// sweeps.hole_solids' sections: each profile one face, its holes; a
// sweep's the first's, a loft's chained profile to profile, each hole the
// one nearest the chain's last (sweeps._nearest). None where a profile is
// not one face, none has a hole, or (a loft) their numbers of holes differ.
std::vector<std::vector<TopoDS_Wire>> holeChains(const std::vector<TopoDS_Shape>& sections, bool loft)
{
    if (sections.empty()) {
        return {};
    }
    std::vector<std::vector<TopoDS_Wire>> holes;
    for (const TopoDS_Shape& s : sections) {
        if (s.IsNull() || countOf(s, TopAbs_FACE) != 1) {
            return {};
        }
        holes.push_back(holesOf(TopoDS::Face(subShape(s, TopAbs_FACE, 1))));
    }
    bool any = false;
    for (const auto& h : holes) {
        any = any || !h.empty();
    }
    if (!any) {
        return {};
    }
    std::vector<std::vector<TopoDS_Wire>> chains;
    for (const TopoDS_Wire& w : holes[0]) {
        chains.push_back({w});
    }
    if (!loft) {
        return chains;
    }
    for (const auto& h : holes) {
        if (h.size() != holes[0].size()) {
            return {};
        }
    }
    for (size_t k = 1; k < holes.size(); ++k) {
        std::vector<TopoDS_Wire> left = holes[k];
        for (auto& chain : chains) {
            const gp_Pnt at = wireCentre(chain.back());
            size_t best = 0;
            double nearest = -1.0;
            for (size_t m = 0; m < left.size(); ++m) {
                const double d = wireCentre(left[m]).Distance(at);
                if (nearest < 0.0 || d < nearest) {
                    nearest = d;
                    best = m;
                }
            }
            chain.push_back(left[best]);
            left.erase(left.begin() + static_cast<long>(best));
        }
    }
    return chains;
}

// Where each element of a section copy's original is: its index among
// input `input`'s elements (the copy's `of` lists them in the original's
// map order), for the history.
struct Origin {
    uint32_t input;
    const Copied* copy;
};

// The input element `s` (of a copy) is, by kind: (input, index) or none.
bool originOf(const std::vector<Origin>& origins, const TopoDS_Shape& s, uint32_t& input, int& index)
{
    const int k = kindIndex(s.ShapeType());
    if (k < 0) {
        return false;
    }
    for (const Origin& o : origins) {
        const auto& list = o.copy->of[k];
        for (size_t i = 0; i < list.size(); ++i) {
            if (list[i].IsSame(s)) {
                input = o.input;
                index = static_cast<int>(i) + 1;
                return true;
            }
        }
    }
    return false;
}

// The history of an algorithm that lofts or sweeps copies of the inputs:
// for every element of every input, what its copy became (shared,
// modified, generated), as FreeCAD's MapperMaker reads it.
template<class Algo>
void copiedHistory(Algo& algo, const std::vector<Origin>& origins, const Maps& res, Runs& runs)
{
    for (const Origin& o : origins) {
        for (int k = 0; k < 3; ++k) {
            const auto& list = o.copy->of[k];
            for (size_t i = 0; i < list.size(); ++i) {
                const TopoDS_Shape& s = list[i];
                const int from = static_cast<int>(i) + 1;
                if (s.IsNull()) {
                    continue;
                }
                const int same = res.of[k].FindIndex(s);
                if (same > 0) {
                    runs.link(o.input, k, from, Same, k, same);
                }
                try {
                    for (const TopoDS_Shape& x : algo.Modified(s)) {
                        runs.to(res, o.input, k, from, Modified, x);
                    }
                }
                catch (const Standard_Failure&) {
                }
                try {
                    for (const TopoDS_Shape& x : algo.Generated(s)) {
                        runs.to(res, o.input, k, from, Generated, x);
                    }
                }
                catch (const Standard_Failure&) {
                }
            }
        }
    }
}

// What a section's elements are of the inputs, linked to `cap` as its copy
// at the start (First) or the end (Last): FreeCAD's MapperThruSections
// generates a loft's end faces from its first and last profiles.
void capFrom(
    const TopoDS_Shape& section,
    const std::vector<Origin>& origins,
    const TopoDS_Shape& cap,
    uint32_t relation,
    const Maps& res,
    Runs& runs
)
{
    if (section.IsNull() || cap.IsNull()) {
        return;
    }
    for (const int k : {0, 1}) {
        ShapeMap m;
        TopExp::MapShapes(section, KINDS[k], m);
        for (int i = 1; i <= m.Extent(); ++i) {
            uint32_t input;
            int index;
            if (originOf(origins, m(i), input, index)) {
                runs.to(res, input, k, index, relation, cap);
            }
        }
    }
}

}  // namespace

Made loft_made(
    const Shape& profiles,
    const Shape& guides,
    bool solid,
    bool ruled,
    bool closed,
    int32_t max_degree,
    int32_t hole,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    const std::vector<TopoDS_Shape> given = childrenOf(profiles.shape);
    if (given.size() < 2) {
        throw Standard_Failure("Need at least two vertices, edges or wires to create loft face");
    }
    std::vector<Copied> copies;
    copies.reserve(given.size());
    for (const TopoDS_Shape& s : given) {
        copies.push_back(copied(s));
    }
    std::vector<Origin> origins;
    for (size_t i = 0; i < copies.size(); ++i) {
        origins.push_back({static_cast<uint32_t>(i), &copies[i]});
    }
    // each section, and the input it is of (-1: a guided station)
    std::vector<TopoDS_Shape> sections;
    std::vector<int> of;
    const std::vector<TopoDS_Shape> wanted = childrenOf(guides.shape);
    if (hole >= 0) {
        // sweeps.hole_solids: one hole of each profile, chained, lofted as
        // the kernel lofts them (Part.makeLoft of the wires as they are)
        std::vector<TopoDS_Shape> shapes;
        for (const Copied& c : copies) {
            shapes.push_back(c.shape);
        }
        const auto chains = holeChains(shapes, true);
        if (hole >= static_cast<int32_t>(chains.size())) {
            throw Standard_Failure("cad-occt: no such hole");
        }
        for (size_t i = 0; i < chains[hole].size(); ++i) {
            sections.push_back(chains[hole][i]);
            of.push_back(static_cast<int>(i));
        }
    }
    else if (!wanted.empty()) {
        std::vector<TopoDS_Wire> wires;
        for (const Copied& c : copies) {
            wires.push_back(guidedProfile(c.shape));
        }
        std::vector<TopoDS_Wire> rails;
        for (size_t j = 0; j < wanted.size(); ++j) {
            rails.push_back(guideWire(wanted[j], j));
        }
        sections = through(wires, rails, cancel);
        // the profiles are every STATIONS + 1-th section
        for (size_t k = 0; k < sections.size(); ++k) {
            of.push_back(k % (STATIONS + 1) == 0 ? static_cast<int>(k / (STATIONS + 1)) : -1);
        }
    }
    else {
        for (size_t i = 0; i < copies.size(); ++i) {
            sections.push_back(prepared(copies[i].shape));
            of.push_back(static_cast<int>(i));
        }
    }
    for (size_t i = 1; i < sections.size(); ++i) {
        if (!apart(sections[i], sections[i - 1])) {
            throw Standard_Failure("Segments of a loft do not have sufficient separation");
        }
    }
    // makeElementLoft (TopoShapeExpansion.cpp:4523)
    BRepOffsetAPI_ThruSections gen(solid ? Standard_True : Standard_False, ruled ? Standard_True : Standard_False);
    gen.SetMaxDegree(max_degree);
    for (const TopoDS_Shape& s : sections) {
        if (s.ShapeType() == TopAbs_VERTEX) {
            gen.AddVertex(TopoDS::Vertex(s));
        }
        else {
            gen.AddWire(TopoDS::Wire(s));
        }
    }
    // closed by the first profile again (FreeCAD's "not perfect"); a last
    // profile that is a point cannot close
    if (closed && sections.back().ShapeType() != TopAbs_VERTEX) {
        const TopoDS_Shape& first = sections.front();
        if (first.ShapeType() == TopAbs_VERTEX) {
            gen.AddVertex(TopoDS::Vertex(first));
        }
        else if (first.ShapeType() == TopAbs_EDGE) {
            gen.AddWire(BRepBuilderAPI_MakeWire(TopoDS::Edge(first)).Wire());
        }
        else {
            gen.AddWire(TopoDS::Wire(first));
        }
    }
    gen.CheckCompatibility(Standard_True);
    occ::handle<Progress> progress = new Progress(cancel);
    gen.Build(progress->Start());
    stopIfCancelled(cancel);
    const TopoDS_Shape result = gen.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    const Maps res(result);
    Runs runs;
    // MapperThruSections: what each input element generated, the face an
    // edge made where OCCT's history says nothing
    std::vector<Origin> used;
    for (const Origin& o : origins) {
        bool in = false;
        for (const int x : of) {
            in = in || x == static_cast<int>(o.input);
        }
        if (in) {
            used.push_back(o);
        }
    }
    copiedHistory(gen, used, res, runs);
    for (const Origin& o : used) {
        const auto& edges = o.copy->of[1];
        for (size_t i = 0; i < edges.size(); ++i) {
            try {
                if (!gen.Generated(edges[i]).IsEmpty()) {
                    continue;
                }
                runs.to(res, o.input, 1, static_cast<int>(i) + 1, Generated, gen.GeneratedFace(edges[i]));
            }
            catch (const Standard_Failure&) {
            }
        }
    }
    // its ends: the first and last profiles' copies (an adapter of the
    // naming's, made for every element of them, as the prism's ends are)
    if (of.front() >= 0) {
        capFrom(sections.front(), used, gen.FirstShape(), First, res, runs);
    }
    if (of.back() >= 0 && !closed) {
        capFrom(sections.back(), used, gen.LastShape(), Last, res, runs);
    }
    return made(result, runs);
}

Made pipe_made(
    const Shape& spine,
    const Shape& profiles,
    bool frenet,
    uint8_t transition,
    bool solid,
    int32_t hole,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (spine.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    const std::vector<TopoDS_Shape> given = childrenOf(profiles.shape);
    if (given.empty()) {
        throw Standard_Failure("Not enough input shapes");
    }
    // the path: a copy, its edges joined into one wire (makeElementWires;
    // the kernel's holes take Part.__sortEdges__ and Part.Wire instead)
    const Copied path = copied(spine.shape);
    TopoDS_Wire wire;
    JoinedEdges joined;
    if (hole >= 0) {
        std::list<TopoDS_Edge> edges = edgesOf(path.shape);
        wire = wireOf(sortEdges(Precision::Confusion(), edges));
    }
    else {
        const TopoDS_Shape made = makeWires(path.shape, &joined);
        if (made.IsNull()) {
            throw Standard_Failure("Null input shape");
        }
        if (made.ShapeType() != TopAbs_WIRE) {
            throw Standard_Failure("Spine shape cannot form a single wire");
        }
        wire = TopoDS::Wire(made);
    }
    std::vector<Copied> copies;
    copies.reserve(given.size());
    for (const TopoDS_Shape& s : given) {
        copies.push_back(copied(s));
    }
    std::vector<TopoDS_Shape> sections;
    if (hole >= 0) {
        if (copies.size() != 1) {
            throw Standard_Failure("cad-occt: a sweep's holes are its one profile's");
        }
        const auto chains = holeChains({copies[0].shape}, false);
        if (hole >= static_cast<int32_t>(chains.size())) {
            throw Standard_Failure("cad-occt: no such hole");
        }
        sections.push_back(chains[hole][0]);
    }
    else {
        for (const Copied& c : copies) {
            sections.push_back(prepared(c.shape));
        }
    }
    BRepBuilderAPI_TransitionMode mode = BRepBuilderAPI_Transformed;
    if (transition == 1) {
        mode = BRepBuilderAPI_RightCorner;
    }
    else if (transition == 2) {
        mode = BRepBuilderAPI_RoundCorner;
    }
    // the pipe, its profile turned as Frenet's trihedron turns, as little as
    // it can (OCCT's corrected Frenet), or held square to `binormal`
    const auto attempt = [&](const gp_Dir* binormal) {
        auto pipe = std::make_unique<BRepOffsetAPI_MakePipeShell>(wire);
        if (binormal != nullptr) {
            pipe->SetMode(*binormal);
        }
        else {
            pipe->SetMode(frenet ? Standard_True : Standard_False);
        }
        pipe->SetTransitionMode(mode);
        for (const TopoDS_Shape& s : sections) {
            pipe->Add(s);
        }
        if (!pipe->IsReady()) {
            throw Standard_Failure("shape is not ready to build");
        }
        occ::handle<Progress> progress = new Progress(cancel);
        pipe->Build(progress->Start());
        stopIfCancelled(cancel);
        return pipe;
    };
    std::unique_ptr<BRepOffsetAPI_MakePipeShell> pipe;
    try {
        pipe = attempt(nullptr);
    }
    catch (const Standard_Failure&) {
        if (frenet) {
            throw;
        }
    }
    // a flat path that does not build turning as little as it can: OCCT's
    // corrected Frenet measures a flat path's turn from its start's tangent
    // straight to its end's, and where they point exactly opposite ways (a C
    // whose legs are level) it reads half a turn of twist, and nothing
    // builds. On a flat path, the profile held square to the
    // path's plane is the same turning as little as it can, so it is tried
    // then; a sweep that built before builds as it did
    if (!frenet && (!pipe || !pipe->IsDone())) {
        BRepBuilderAPI_FindPlane flat(wire, Precision::Confusion());
        if (flat.Found()) {
            const gp_Dir normal = flat.Plane()->Position().Direction();
            pipe = attempt(&normal);
        }
        else if (!pipe) {
            pipe = attempt(nullptr);
        }
    }
    BRepOffsetAPI_MakePipeShell& make = *pipe;
    if (solid) {
        make.MakeSolid();
    }
    const TopoDS_Shape result = make.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    const Maps res(result);
    Runs runs;
    // the path's (input 0): each edge of the wire is the edge it was made
    // of (or the very edge), each vertex the path's vertex there
    {
        const Maps in(spine.shape);
        NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> edgeFrom;
        for (const auto& [edge, number] : joined.placed) {
            if (!edgeFrom.IsBound(edge)) {
                edgeFrom.Bind(edge, number);
            }
        }
        ShapeMap wireEdges;
        TopExp::MapShapes(wire, TopAbs_EDGE, wireEdges);
        for (int j = 1; j <= wireEdges.Extent(); ++j) {
            const TopoDS_Shape& e = wireEdges(j);
            int from = 0;
            if (const int* n = edgeFrom.Seek(e)) {
                from = *n;
            }
            else {
                for (size_t i = 0; i < path.of[1].size(); ++i) {
                    if (path.of[1][i].IsSame(e)) {
                        from = static_cast<int>(i) + 1;
                        break;
                    }
                }
            }
            if (from <= 0) {
                continue;
            }
            const int same = res.of[1].FindIndex(e);
            if (same > 0) {
                runs.link(0, 1, from, Same, 1, same);
            }
            try {
                for (const TopoDS_Shape& x : make.Generated(e)) {
                    runs.to(res, 0, 1, from, Generated, x);
                }
            }
            catch (const Standard_Failure&) {
            }
        }
        ShapeMap wireVertices;
        TopExp::MapShapes(wire, TopAbs_VERTEX, wireVertices);
        for (int j = 1; j <= wireVertices.Extent(); ++j) {
            const TopoDS_Vertex v = TopoDS::Vertex(wireVertices(j));
            const gp_Pnt p = BRep_Tool::Pnt(v);
            int from = 0;
            for (size_t i = 0; i < path.of[0].size(); ++i) {
                const TopoDS_Shape& x = path.of[0][i];
                if (x.IsSame(v) || BRep_Tool::Pnt(TopoDS::Vertex(x)).Distance(p) <= Precision::Confusion()) {
                    from = static_cast<int>(i) + 1;
                    break;
                }
            }
            if (from <= 0) {
                continue;
            }
            try {
                for (const TopoDS_Shape& x : make.Generated(v)) {
                    runs.to(res, 0, 0, from, Generated, x);
                }
            }
            catch (const Standard_Failure&) {
            }
        }
    }
    // the profiles' (inputs 1, 2, ...)
    std::vector<Origin> origins;
    for (size_t i = 0; i < copies.size(); ++i) {
        origins.push_back({static_cast<uint32_t>(i + 1), &copies[i]});
    }
    copiedHistory(make, origins, res, runs);
    // its ends: the first profile's copies at the path's start and end
    capFrom(sections.front(), origins, make.FirstShape(), First, res, runs);
    capFrom(sections.front(), origins, make.LastShape(), Last, res, runs);
    return made(result, runs);
}

uint32_t hole_chains(const Shape& profiles, bool loft)
{
    return static_cast<uint32_t>(holeChains(childrenOf(profiles.shape), loft).size());
}

Made sub_shapes_made(const Shape& shape, uint8_t kind, rust::Slice<const uint32_t> indices)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    if (kind > 2) {
        throw Standard_Failure("cad-occt: no such kind of element");
    }
    const Maps in(shape.shape);
    std::vector<TopoDS_Shape> picked;
    for (const uint32_t index : indices) {
        if (index < 1 || static_cast<int>(index) > in.of[kind].Extent()) {
            throw Standard_Failure("cad-occt: no such element");
        }
        picked.push_back(in.of[kind](static_cast<int>(index)));
    }
    if (picked.empty()) {
        throw Standard_Failure("cad-occt: nothing picked");
    }
    TopoDS_Compound compound;
    BRep_Builder builder;
    builder.MakeCompound(compound);
    for (const TopoDS_Shape& s : picked) {
        builder.Add(compound, s);
    }
    const Maps res(compound);
    Runs runs;
    for (int k = 0; k < 3; ++k) {
        for (int j = 1; j <= res.of[k].Extent(); ++j) {
            const int i = in.of[k].FindIndex(res.of[k](j));
            if (i > 0) {
                runs.link(0, k, i, Same, k, j);
            }
        }
    }
    return made(compound, runs);
}

Made wires_made(const Shape& edges)
{
    JoinedEdges joined;
    const TopoDS_Shape result = makeWires(edges.shape, &joined);
    Runs runs;
    const Maps res(result);
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> from;
    for (const auto& [edge, number] : joined.placed) {
        if (!from.IsBound(edge)) {
            from.Bind(edge, number);
        }
    }
    for (int j = 1; j <= res.of[1].Extent(); ++j) {
        if (const int* n = from.Seek(res.of[1](j))) {
            runs.link(0, 1, *n, Modified, 1, j);
        }
    }
    const Maps in(edges.shape);
    for (int i = 1; i <= in.of[0].Extent(); ++i) {
        const int same = res.of[0].FindIndex(in.of[0](i));
        if (same > 0) {
            runs.link(0, 0, i, Same, 0, same);
        }
    }
    return made(result, runs);
}

std::unique_ptr<std::vector<double>> edge_discretized(const Shape& shape, uint32_t edge, uint32_t count)
{
    ShapeMap edges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    if (edge < 1 || static_cast<int>(edge) > edges.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    // TopoShapeEdgePy::discretize(Number=count): equal lengths along the
    // edge's own parameter range, its orientation aside
    BRepAdaptor_Curve adapt(TopoDS::Edge(edges(static_cast<int>(edge))));
    GCPnts_UniformAbscissa d;
    d.Initialize(adapt, static_cast<int>(count), adapt.FirstParameter(), adapt.LastParameter());
    if (!d.IsDone() || d.NbPoints() <= 0) {
        throw Standard_Failure("Discretization of edge failed");
    }
    auto out = std::make_unique<std::vector<double>>();
    for (int i = 1; i <= d.NbPoints(); ++i) {
        const gp_Pnt p = adapt.Value(d.Parameter(i));
        out->push_back(p.X());
        out->push_back(p.Y());
        out->push_back(p.Z());
    }
    return out;
}

}  // namespace cad_occt
