// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Drawings (hlr.h): hidden-line projection and the geometry drawing
// references give, over OCCT directly. Ported from FreeCAD's kernel's
// projection.py and geometry.py, each choice of theirs kept unless said.

#include "cad-occt/cpp/hlr.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <exception>
#include <functional>
#include <limits>
#include <map>
#include <condition_variable>
#include <mutex>
#include <optional>
#include <set>
#include <cstdio>
#include <thread>
#include <tuple>
#include <unordered_set>

#ifdef __APPLE__
#include <sys/sysctl.h>
#endif

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepGProp_Face.hxx>
#include <BRepLib.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <ElCLib.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GCPnts_UniformDeflection.hxx>
#include <GProp_GProps.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <Geom2dAdaptor_Curve.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_Curve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_Plane.hxx>
#include <HLRAlgo.hxx>
#include <HLRAlgo_EdgeIterator.hxx>
#include <HLRAlgo_Projector.hxx>
#include <HLRBRep.hxx>
#include <HLRBRep_Algo.hxx>
#include <HLRBRep_Curve.hxx>
#include <HLRBRep_Data.hxx>
#include <HLRBRep_EdgeData.hxx>
#include <HLRBRep_FaceIterator.hxx>
#include <HLRBRep_Hider.hxx>
#include <HLRBRep_ShapeToHLR.hxx>
#include <HLRBRep_ShapeBounds.hxx>
#include <HLRTopoBRep_Data.hxx>
#include <HLRTopoBRep_OutLiner.hxx>
#include <IntCurveSurface_IntersectionPoint.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_List.hxx>
#include <NCollection_Map.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax3.hxx>
#include <gp_Circ.hxx>
#include <gp_Circ2d.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Elips.hxx>
#include <gp_Elips2d.hxx>
#include <gp_Pln.hxx>
#include <gp_Torus.hxx>
#include <gp_Trsf.hxx>
#include <gp_XY.hxx>

#include <Message_ProgressIndicator.hxx>
#include "cad-occt/cpp/meet.h"
#include "cad-occt/cpp/occlude.h"
#include "cad-occt/src/hlr_ffi.rs.h"

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
using Ancestors =
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher>;

// Splines that are not straight become polylines within this (mm), unless
// the projection asks otherwise (Settings' Curve quality).
constexpr double kDeflection = 0.01;
constexpr double kPi = 3.14159265358979323846;

// Coordinates to seven decimals, as the wire has them: what is sent is
// the same however OCCT's last bits fall.
double r7(double x)
{
    double v = std::round(x * 1e7) / 1e7;
    return v == 0.0 ? 0.0 : v;
}

double since(std::chrono::steady_clock::time_point t)
{
    return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t).count();
}

// (start, end) with end - start the counter-clockwise sweep in (0, 2pi].
std::pair<double, double> sweep(double a0, double a1)
{
    double s = std::fmod(a1 - a0, 2 * kPi);
    if (s < 0) {
        s += 2 * kPi;
    }
    if (s < 1e-12) {
        s = 2 * kPi;
    }
    return {r7(a0), r7(a0 + s)};
}

// An element of a body, where a shape the projection meets came from.
struct Src {
    uint32_t body = 0;
    uint32_t index = 0;
};
using SrcMap = NCollection_DataMap<TopoDS_Shape, Src, TopTools_ShapeMapHasher>;

// The bodies as given, their elements in map order, and what each shape
// the projection meets came from (a body's own, or what a section's cut
// made of it): body by body while the cuts follow them, then all at once.
struct Model {
    std::vector<TopoDS_Shape> bodies;
    std::vector<ShapeMap> faces, edges, vertices;
    std::vector<SrcMap> face_by, edge_by, vertex_by;
    SrcMap face_src, edge_src, vertex_src;
    // Seams (an edge a face has on both its sides, closing a cylinder):
    // where one lies on the outline it is drawn as an edge, and it is the
    // face's silhouette. By (body, edge), the face's index.
    std::map<std::pair<uint32_t, uint32_t>, uint32_t> seams;

    void merge()
    {
        for (size_t b = 0; b < bodies.size(); ++b) {
            for (auto [by, all] : {std::pair {&face_by[b], &face_src},
                                   std::pair {&edge_by[b], &edge_src},
                                   std::pair {&vertex_by[b], &vertex_src}}) {
                for (SrcMap::Iterator it(*by); it.More(); it.Next()) {
                    if (!all->IsBound(it.Key())) {
                        all->Bind(it.Key(), it.Value());
                    }
                }
            }
        }
    }
};

SrcMap sources(const ShapeMap& map, uint32_t body)
{
    SrcMap src;
    for (int i = 1; i <= map.Extent(); ++i) {
        if (!src.IsBound(map(i))) {
            src.Bind(map(i), Src {body, static_cast<uint32_t>(i)});
        }
    }
    return src;
}

// A body as it is projected toward `z`. A whole ring made of one face (a
// torus, a closed section revolved) seen side on, its seam exactly on its
// outline: OCCT's hiding hides both of the face's seams whole, the near
// halves with the far ones, and the ring lost its outline on one side and
// an end. Turned an eighth about its own axis it is the same ring with its
// seam elsewhere, its face, edges and vertex in the same order.
TopoDS_Shape seam_aside(const TopoDS_Shape& s, const gp_Dir& z)
{
    TopExp_Explorer ex(s, TopAbs_FACE);
    if (!ex.More()) {
        return s;
    }
    const TopoDS_Face f = TopoDS::Face(ex.Current());
    ex.Next();
    if (ex.More()) {
        return s;
    }
    ShapeMap edges;
    TopExp::MapShapes(f, TopAbs_EDGE, edges);
    if (edges.Extent() != 2 || !BRep_Tool::IsClosed(TopoDS::Edge(edges(1)), f)
        || !BRep_Tool::IsClosed(TopoDS::Edge(edges(2)), f)) {
        return s;
    }
    BRepAdaptor_Surface surface(f, false);
    gp_Ax1 axis;
    if (surface.GetType() == GeomAbs_Torus) {
        axis = surface.Torus().Axis();
    }
    else if (surface.GetType() == GeomAbs_SurfaceOfRevolution) {
        axis = surface.AxeOfRevolution();
    }
    else {
        return s;
    }
    // the way round at the seam: along the view where the seam's plane is
    // square to it
    gp_Pnt at;
    gp_Vec round, across;
    BRepAdaptor_Surface bounds(f);
    bounds.D1(bounds.FirstUParameter(), bounds.FirstVParameter(), at, round, across);
    if (round.Magnitude() < 1e-9 || !gp_Dir(round).IsParallel(z, 1e-3)) {
        return s;
    }
    gp_Trsf turn;
    turn.SetRotation(axis, kPi / 4);
    return s.Moved(TopLoc_Location(turn));
}

// `shape`'s bodies as they are projected toward `z`.
Model model_of(const TopoDS_Shape& shape, const gp_Dir& z)
{
    Model m;
    uint32_t b = 0;
    for (TopoDS_Iterator it(shape); it.More(); it.Next(), ++b) {
        const TopoDS_Shape s = seam_aside(it.Value(), z);
        m.bodies.push_back(s);
        m.faces.emplace_back();
        m.edges.emplace_back();
        m.vertices.emplace_back();
        TopExp::MapShapes(s, TopAbs_FACE, m.faces.back());
        TopExp::MapShapes(s, TopAbs_EDGE, m.edges.back());
        TopExp::MapShapes(s, TopAbs_VERTEX, m.vertices.back());
        m.face_by.push_back(sources(m.faces.back(), b));
        m.edge_by.push_back(sources(m.edges.back(), b));
        m.vertex_by.push_back(sources(m.vertices.back(), b));
        // FreeCAD's kernel took any edge only one face has for a seam,
        // so a surface's free edge became its face's silhouette; a seam
        // is closed on its face
        Ancestors owners;
        TopExp::MapShapesAndUniqueAncestors(s, TopAbs_EDGE, TopAbs_FACE, owners);
        const ShapeMap& edges = m.edges.back();
        for (int i = 1; i <= edges.Extent(); ++i) {
            int k = owners.FindIndex(edges(i));
            if (k == 0 || owners(k).Extent() != 1) {
                continue;
            }
            const TopoDS_Face& f = TopoDS::Face(owners(k).First());
            if (BRep_Tool::IsClosed(TopoDS::Edge(edges(i)), f)) {
                int fi = m.faces.back().FindIndex(f);
                if (fi > 0) {
                    m.seams[{b, static_cast<uint32_t>(i)}] = static_cast<uint32_t>(fi);
                }
            }
        }
    }
    return m;
}

// What a cut made of the shapes `src` names (one body's): each kept as it
// was, or the pieces it became, names what it did; what it took away,
// nothing.
void follow(BRepAlgoAPI_Cut& cut, SrcMap& src)
{
    SrcMap next;
    for (SrcMap::Iterator it(src); it.More(); it.Next()) {
        const TopoDS_Shape& s = it.Key();
        if (cut.IsDeleted(s)) {
            continue;
        }
        const NCollection_List<TopoDS_Shape>& made = cut.Modified(s);
        if (made.IsEmpty()) {
            if (!next.IsBound(s)) {
                next.Bind(s, it.Value());
            }
            continue;
        }
        for (NCollection_List<TopoDS_Shape>::Iterator m(made); m.More(); m.Next()) {
            if (!next.IsBound(m.Value())) {
                next.Bind(m.Value(), it.Value());
            }
        }
    }
    src.Exchange(next);
}

// The task's cancel, as OCCT's own steps ask it.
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

void stop_if_cancelled(const CancelFlag& cancel)
{
    if (cancel.is_cancelled()) {
        throw Cancelled();
    }
}

// What a section plane leaves of `shape`: the material on the `normal`
// side (toward the viewer) cut away with a box over that half-space, as
// FreeCAD's kernel cut it (projection.cut); `right` turns the box.
TopoDS_Shape cut_away(const TopoDS_Shape& shape,
                      uint32_t body,
                      const gp_Pnt& origin,
                      const gp_Dir& normal,
                      const gp_Dir& right,
                      Model& m,
                      const CancelFlag& cancel)
{
    Bnd_Box bb;
    BRepBndLib::Add(shape, bb);
    if (bb.IsVoid()) {
        return shape;
    }
    gp_Vec n(normal);
    gp_Vec x(right);
    if (std::abs(x.Dot(n)) > 1e-9) {
        x = x - n * x.Dot(n);
        if (x.Magnitude() < 1e-9) {
            x = std::abs(n.X()) < 0.9 ? gp_Vec(1, 0, 0) : gp_Vec(0, 1, 0);
            x = x - n * x.Dot(n);
        }
        x.Normalize();
    }
    gp_Vec y = n.Crossed(x);
    double xmin, ymin, zmin, xmax, ymax, zmax;
    bb.Get(xmin, ymin, zmin, xmax, ymax, zmax);
    gp_Pnt lo(xmin, ymin, zmin), hi(xmax, ymax, zmax);
    gp_Pnt centre((lo.XYZ() + hi.XYZ()) / 2);
    double big = lo.Distance(hi) * 2 + centre.Distance(origin) * 2 + 1.0;
    gp_Pnt base = origin.Translated(-x * big - y * big);
    TopoDS_Shape box = BRepPrimAPI_MakeBox(gp_Ax2(base, normal, gp_Dir(x)), 2 * big, 2 * big, big).Shape();
    NCollection_List<TopoDS_Shape> args, tools;
    args.Append(shape);
    tools.Append(box);
    BRepAlgoAPI_Cut cut;
    cut.SetArguments(args);
    cut.SetTools(tools);
    // as FreeCAD's Shape.cut: in parallel, no fuzzy value; and the model's
    // shapes are shared, so a cut never touches them
    cut.SetRunParallel(true);
    cut.SetNonDestructive(true);
    occ::handle<Progress> progress = new Progress(cancel);
    cut.Build(progress->Start());
    stop_if_cancelled(cancel);
    if (!cut.IsDone()) {
        throw Standard_Failure("The section plane could not cut the model there");
    }
    follow(cut, m.face_by[body]);
    follow(cut, m.edge_by[body]);
    follow(cut, m.vertex_by[body]);
    return cut.Shape();
}

// -- typed 2D curves ---------------------------------------------------------

void line(HlrCurve& c, double x0, double y0, double x1, double y1)
{
    c.kind = 0;
    c.data = {};
    for (double v : {x0, y0, x1, y1}) {
        c.data.push_back(r7(v));
    }
}

// How far the straight curve `a` runs from `p0` along `along`, back and
// forth: a circle seen edge-on past half a turn goes beyond its own ends
// and comes back, so its turning points count as they do (a ring's side
// stopped short of its round end).
std::pair<double, double> extent_along(const Geom2dAdaptor_Curve& a, const gp_Pnt2d& p0, const gp_Vec2d& along)
{
    double f = a.FirstParameter(), l = a.LastParameter();
    double lo = std::numeric_limits<double>::infinity(), hi = -lo;
    auto take = [&](double u) {
        double s = gp_Vec2d(p0, a.Value(u)).Dot(along);
        lo = std::min(lo, s);
        hi = std::max(hi, s);
    };
    auto speed = [&](double u) {
        gp_Pnt2d p;
        gp_Vec2d d;
        a.D1(u, p, d);
        return d.Dot(along);
    };
    take(f);
    take(l);
    const int n = 32;
    int spans = std::max(1, a.NbIntervals(GeomAbs_C1));
    NCollection_Array1<double> knots(1, spans + 1);
    a.Intervals(knots, GeomAbs_C1);
    for (int k = 1; k <= spans; ++k) {
        double u0 = knots(k), step = (knots(k + 1) - knots(k)) / n;
        take(u0);
        double before = speed(u0 + step * 1e-3);
        for (int i = 1; i <= n; ++i) {
            double u1 = i == n ? knots(k + 1) - step * 1e-3 : u0 + step;
            double after = speed(u1);
            if (before * after < 0) {
                double b = u0, e = u1;
                for (int turn = 0; turn < 50; ++turn) {
                    double mid = (b + e) / 2;
                    (speed(mid) * before > 0 ? b : e) = mid;
                }
                take((b + e) / 2);
            }
            u0 = u1;
            before = after;
        }
    }
    return {lo, hi};
}

// A projected piece (an edge on BRepLib's plane, as HLRBRep::MakeEdge
// makes it) as a typed curve (projection.py's curve2): arcs and elliptic
// arcs turned counter-clockwise in the view; straight B-splines (circles
// seen edge-on) lines; anything else a polyline within `deflection`.
// False for one too short to draw.
bool typed_2d(const TopoDS_Edge& e, HlrCurve& c, double deflection)
{
    double f, l;
    occ::handle<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(e, BRepLib::Plane(), TopLoc_Location(), f, l);
    if (pc.IsNull()) {
        return false;
    }
    Geom2dAdaptor_Curve a(pc, f, l);
    if (GCPnts_AbscissaPoint::Length(a) < 1e-9) {
        return false;
    }
    gp_Pnt2d p0 = a.Value(f), p1 = a.Value(l);
    bool closed = BRep_Tool::IsClosed(e);
    c.data = {};
    switch (a.GetType()) {
    case GeomAbs_Line:
        line(c, p0.X(), p0.Y(), p1.X(), p1.Y());
        return true;
    case GeomAbs_Circle: {
        gp_Circ2d ci = a.Circle();
        gp_Pnt2d o = ci.Location();
        if (closed) {
            c.kind = 1;
            c.data = {r7(o.X()), r7(o.Y()), r7(ci.Radius())};
            return true;
        }
        if (!ci.IsDirect()) {
            std::swap(p0, p1);
        }
        auto [s, t] = sweep(std::atan2(p0.Y() - o.Y(), p0.X() - o.X()), std::atan2(p1.Y() - o.Y(), p1.X() - o.X()));
        c.kind = 2;
        c.data = {r7(o.X()), r7(o.Y()), r7(ci.Radius()), s, t};
        return true;
    }
    case GeomAbs_Ellipse: {
        gp_Elips2d el = a.Ellipse();
        gp_Pnt2d o = el.Location();
        gp_Dir2d xd = el.XAxis().Direction();
        double rot = r7(std::atan2(xd.Y(), xd.X()));
        if (closed) {
            c.kind = 3;
            c.data = {r7(o.X()), r7(o.Y()), r7(el.MajorRadius()), r7(el.MinorRadius()), rot};
            return true;
        }
        // with the ellipse turning clockwise its parameter runs the other
        // way: t -> -t turns it
        auto [s, t] = el.IsDirect() ? sweep(f, l) : sweep(-l, -f);
        c.kind = 4;
        c.data = {r7(o.X()), r7(o.Y()), r7(el.MajorRadius()), r7(el.MinorRadius()), rot, s, t};
        return true;
    }
    case GeomAbs_BSplineCurve: {
        occ::handle<Geom2d_BSplineCurve> bs = a.BSpline();
        // the way it runs: to its farthest pole, its ends being one point
        // where it is a whole circle
        gp_Vec2d along;
        for (int i = 1; i <= bs->NbPoles(); ++i) {
            gp_Vec2d d(p0, bs->Pole(i));
            if (d.SquareMagnitude() > along.SquareMagnitude()) {
                along = d;
            }
        }
        if (along.Magnitude() > 1e-9) {
            along.Normalize();
            bool straight = true;
            for (int i = 1; i <= bs->NbPoles() && straight; ++i) {
                straight = std::abs(gp_Vec2d(p0, bs->Pole(i)).Crossed(along)) < 1e-6;
            }
            if (straight) {
                auto [from, to] = extent_along(a, p0, along);
                if (gp_Vec2d(p0, p1).Dot(along) < 0) {
                    std::swap(from, to);
                }
                gp_Pnt2d q0 = p0.Translated(along * from), q1 = p0.Translated(along * to);
                line(c, q0.X(), q0.Y(), q1.X(), q1.Y());
                return true;
            }
        }
        break;
    }
    default:
        break;
    }
    GCPnts_UniformDeflection d(a, deflection, f, l);
    if (!d.IsDone()) {
        throw Standard_Failure("A projected curve could not be drawn");
    }
    c.kind = 5;
    for (int i = 1; i <= d.NbPoints(); ++i) {
        gp_Pnt p = d.Value(i);
        c.data.push_back(r7(p.X()));
        c.data.push_back(r7(p.Y()));
    }
    return true;
}

// A piece of a curve HLR has no kind for once projected (a circle seen
// edge-on, an ellipse at an angle to the view, an offset curve), from its
// parameter `sta` to `end`: HLRBRep::MakeEdge draws fifteen points of it
// however big it is, so an elliptic edge came out a polygon of fourteen
// sides. A circle's or an ellipse's projection is worked
// out: an ellipse exactly, or a line as far as it runs; any other curve is
// a polyline within `deflection`. False for one too short to draw.
bool typed_other(const HLRBRep_Curve& ec, double sta, double end, HlrCurve& c, double deflection)
{
    GeomAbs_CurveType kind = ec.GetCurve().GetType();
    c.data = {};
    if (kind == GeomAbs_Circle || kind == GeomAbs_Ellipse) {
        // its points are o + a cos t + b sin t
        gp_XY at0 = ec.Value(0).XY(), o = (at0 + ec.Value(kPi).XY()) / 2;
        gp_XY a = at0 - o, b = ec.Value(kPi / 2).XY() - o;
        // turned to its axes: o + p cos(t - turn) + q sin(t - turn)
        double turn = std::atan2(2 * a.Dot(b), a.SquareModulus() - b.SquareModulus()) / 2;
        gp_XY p = a * std::cos(turn) + b * std::sin(turn);
        gp_XY q = b * std::cos(turn) - a * std::sin(turn);
        double major = p.Modulus(), minor = q.Modulus();
        double s = sta - turn, t = end - turn;
        if (major < 1e-9) {
            return false;
        }
        if (minor < 1e-6) {
            // edge-on: a line, its turning points at whole half turns
            double lo = std::min(std::cos(s), std::cos(t)), hi = std::max(std::cos(s), std::cos(t));
            for (double k = std::ceil(s / kPi); k * kPi <= t; ++k) {
                double at = std::cos(k * kPi);
                lo = std::min(lo, at);
                hi = std::max(hi, at);
            }
            if ((hi - lo) * major < 1e-9) {
                return false;
            }
            gp_XY from = o + p * lo, to = o + p * hi;
            line(c, from.X(), from.Y(), to.X(), to.Y());
            return true;
        }
        if ((t - s) * major < 1e-9) {
            return false;
        }
        double rot = r7(std::atan2(p.Y(), p.X()));
        if (t - s > 2 * kPi - 1e-7) {
            c.kind = 3;
            c.data = {r7(o.X()), r7(o.Y()), r7(major), r7(minor), rot};
            return true;
        }
        auto [from, to] = p.Crossed(q) > 0 ? sweep(s, t) : sweep(-t, -s);
        c.kind = 4;
        c.data = {r7(o.X()), r7(o.Y()), r7(major), r7(minor), rot, from, to};
        return true;
    }
    // halved until each half's own quarter points lie on its chord
    std::vector<gp_XY> points {ec.Value(sta).XY()};
    double length = 0;
    auto off = [](const gp_XY& p, const gp_XY& a, const gp_XY& b) {
        gp_XY ab = b - a;
        double l = ab.SquareModulus();
        double at = l > 0 ? std::clamp((p - a).Dot(ab) / l, 0.0, 1.0) : 0.0;
        return (p - (a + ab * at)).Modulus();
    };
    std::function<void(double, const gp_XY&, double, const gp_XY&, int)> add =
        [&](double u0, const gp_XY& p0, double u1, const gp_XY& p1, int depth) {
            double mid = (u0 + u1) / 2;
            gp_XY m = ec.Value(mid).XY();
            if (depth < 12
                && (off(m, p0, p1) > deflection || off(ec.Value((u0 + mid) / 2).XY(), p0, p1) > deflection
                    || off(ec.Value((mid + u1) / 2).XY(), p0, p1) > deflection)) {
                add(u0, p0, mid, m, depth + 1);
                add(mid, m, u1, p1, depth + 1);
                return;
            }
            length += (p1 - p0).Modulus();
            points.push_back(p1);
        };
    const int n = 8;
    gp_XY before = points.front();
    for (int i = 1; i <= n; ++i) {
        double u0 = sta + (end - sta) * (i - 1) / n, u1 = i == n ? end : sta + (end - sta) * i / n;
        gp_XY p1 = ec.Value(u1).XY();
        add(u0, before, u1, p1, 0);
        before = p1;
    }
    if (length < 1e-9) {
        return false;
    }
    c.kind = 5;
    for (const gp_XY& p : points) {
        c.data.push_back(r7(p.X()));
        c.data.push_back(r7(p.Y()));
    }
    return true;
}

// A section face's edge, its model coordinates mapped into the view: on a
// plane parallel to the sheet, `e` already turned into the view's frame
// (z its depth) and typed as a projected one is; on any other plane its
// lines exact and the rest polylines, mapped point by point.
HlrCurve typed_3d(const TopoDS_Edge& e, bool turned, const gp_Vec& x, const gp_Vec& y, double deflection)
{
    HlrCurve c;
    BRepAdaptor_Curve a(e);
    double f = a.FirstParameter(), l = a.LastParameter();
    gp_Pnt q0 = a.Value(f), q1 = a.Value(l);
    auto at = [&](const gp_Pnt& p) -> std::pair<double, double> {
        if (turned) {
            return {p.X(), p.Y()};
        }
        return {gp_Vec(p.XYZ()).Dot(x), gp_Vec(p.XYZ()).Dot(y)};
    };
    auto [x0, y0] = at(q0);
    auto [x1, y1] = at(q1);
    if (a.GetType() == GeomAbs_Line) {
        line(c, x0, y0, x1, y1);
        return c;
    }
    if (turned) {
        bool closed = BRep_Tool::IsClosed(e);
        if (a.GetType() == GeomAbs_Circle) {
            gp_Circ ci = a.Circle();
            gp_Pnt o = ci.Location();
            if (closed) {
                c.kind = 1;
                c.data = {r7(o.X()), r7(o.Y()), r7(ci.Radius())};
                return c;
            }
            gp_Pnt p0 = q0, p1 = q1;
            if (ci.Axis().Direction().Z() < 0) {
                std::swap(p0, p1);
            }
            auto [s, t] = sweep(std::atan2(p0.Y() - o.Y(), p0.X() - o.X()), std::atan2(p1.Y() - o.Y(), p1.X() - o.X()));
            c.kind = 2;
            c.data = {r7(o.X()), r7(o.Y()), r7(ci.Radius()), s, t};
            return c;
        }
        if (a.GetType() == GeomAbs_Ellipse) {
            gp_Elips el = a.Ellipse();
            gp_Pnt o = el.Location();
            gp_Dir xd = el.XAxis().Direction();
            double rot = r7(std::atan2(xd.Y(), xd.X()));
            if (closed) {
                c.kind = 3;
                c.data = {r7(o.X()), r7(o.Y()), r7(el.MajorRadius()), r7(el.MinorRadius()), rot};
                return c;
            }
            auto [s, t] = el.Axis().Direction().Z() > 0 ? sweep(f, l) : sweep(-l, -f);
            c.kind = 4;
            c.data = {r7(o.X()), r7(o.Y()), r7(el.MajorRadius()), r7(el.MinorRadius()), rot, s, t};
            return c;
        }
        if (a.GetType() == GeomAbs_BSplineCurve) {
            occ::handle<Geom_BSplineCurve> bs = a.BSpline();
            gp_Vec chord(q0, q1);
            double len = chord.Magnitude();
            bool straight = len > 1e-9;
            for (int i = 1; i <= bs->NbPoles() && straight; ++i) {
                straight = gp_Vec(q0, bs->Pole(i)).Crossed(chord).Magnitude() / len < 1e-6;
            }
            if (straight) {
                line(c, x0, y0, x1, y1);
                return c;
            }
        }
    }
    GCPnts_UniformDeflection d(a, deflection, f, l);
    if (!d.IsDone()) {
        throw Standard_Failure("A section's edge could not be drawn");
    }
    c.kind = 5;
    for (int i = 1; i <= d.NbPoints(); ++i) {
        auto [px, py] = at(d.Value(i));
        c.data.push_back(r7(px));
        c.data.push_back(r7(py));
    }
    return c;
}

// A wire's curves in order (projection.py's _chained): lines and
// polylines turned to run along it, each starting where the one before
// ends; arcs keep their counter-clockwise direction.
HlrLoop loop_of(const TopoDS_Wire& w, bool turned, const gp_Vec& x, const gp_Vec& y, double deflection)
{
    HlrLoop out;
    for (BRepTools_WireExplorer ex(w); ex.More(); ex.Next()) {
        HlrCurve c = typed_3d(ex.Current(), turned, x, y, deflection);
        gp_Pnt p = BRep_Tool::Pnt(ex.CurrentVertex());
        double ax = turned ? p.X() : gp_Vec(p.XYZ()).Dot(x);
        double ay = turned ? p.Y() : gp_Vec(p.XYZ()).Dot(y);
        if (c.kind == 0 || c.kind == 5) {
            double fx = c.data[0], fy = c.data[1];
            if (std::hypot(fx - ax, fy - ay) > 1e-6) {
                if (c.kind == 0) {
                    std::swap(c.data[0], c.data[2]);
                    std::swap(c.data[1], c.data[3]);
                }
                else {
                    size_t n = c.data.size() / 2;
                    for (size_t i = 0; i < n / 2; ++i) {
                        std::swap(c.data[2 * i], c.data[2 * (n - 1 - i)]);
                        std::swap(c.data[2 * i + 1], c.data[2 * (n - 1 - i) + 1]);
                    }
                }
            }
        }
        out.curves.push_back(std::move(c));
    }
    return out;
}

// The faces the section plane cut (projection.regions): the kept shape's
// planar faces lying on the plane, as loops in the view frame, the outer
// one first.
void regions_of(const TopoDS_Shape& kept,
                uint32_t body,
                const gp_Pnt& origin,
                const gp_Dir& normal,
                const gp_Ax3& view,
                double deflection,
                rust::Vec<HlrRegion>& out)
{
    gp_Vec x(view.XDirection()), y(view.YDirection()), z(view.Direction());
    bool parallel = std::abs(std::abs(gp_Vec(normal).Dot(z)) - 1) < 1e-9;
    gp_Trsf to_view;
    to_view.SetTransformation(view);
    ShapeMap faces;
    TopExp::MapShapes(kept, TopAbs_FACE, faces);
    for (int i = 1; i <= faces.Extent(); ++i) {
        const TopoDS_Face& f = TopoDS::Face(faces(i));
        BRepAdaptor_Surface s(f, false);
        if (s.GetType() != GeomAbs_Plane) {
            continue;
        }
        GProp_GProps props;
        BRepGProp::SurfaceProperties(f, props);
        gp_Pnt centre = props.CentreOfMass();
        gp_Vec axis(s.Plane().Axis().Direction());
        if (std::abs(std::abs(axis.Dot(gp_Vec(normal))) - 1) > 1e-9
            || std::abs(gp_Vec(origin, centre).Dot(gp_Vec(normal))) > 1e-6) {
            continue;
        }
        TopoDS_Wire outer = BRepTools::OuterWire(f);
        std::vector<TopoDS_Wire> wires {outer};
        for (TopExp_Explorer ex(f, TopAbs_WIRE); ex.More(); ex.Next()) {
            if (!ex.Current().IsSame(outer)) {
                wires.push_back(TopoDS::Wire(ex.Current()));
            }
        }
        HlrRegion r;
        r.body = body;
        for (const TopoDS_Wire& w : wires) {
            if (parallel) {
                // parallel to the sheet: a rotation maps it exactly
                TopoDS_Shape turned = BRepBuilderAPI_Transform(w, to_view, true).Shape();
                r.loops.push_back(loop_of(TopoDS::Wire(turned), true, x, y, deflection));
            }
            else {
                r.loops.push_back(loop_of(w, false, x, y, deflection));
            }
        }
        out.push_back(std::move(r));
    }
}

// -- the projection ---------------------------------------------------------

// A model point on a grid of a thousandth, to tell where pieces end.
struct Key {
    int64_t x, y, z;
    bool operator==(const Key& o) const { return x == o.x && y == o.y && z == o.z; }
};
struct KeyHash {
    size_t operator()(const Key& k) const
    {
        uint64_t h = static_cast<uint64_t>(k.x) * 0x9E3779B97F4A7C15ull;
        h ^= static_cast<uint64_t>(k.y) + 0x9E3779B97F4A7C15ull + (h << 6) + (h >> 2);
        h ^= static_cast<uint64_t>(k.z) + 0x9E3779B97F4A7C15ull + (h << 6) + (h >> 2);
        return static_cast<size_t>(h);
    }
};
using Keys = std::unordered_set<Key, KeyHash>;

Key key_of(const gp_Pnt& p)
{
    return Key {std::llround(p.X() / 1e-3), std::llround(p.Y() / 1e-3), std::llround(p.Z() / 1e-3)};
}

bool near(const Key& k, const Keys& keys)
{
    for (int i = -1; i <= 1; ++i) {
        for (int j = -1; j <= 1; ++j) {
            for (int l = -1; l <= 1; ++l) {
                if (keys.count(Key {k.x + i, k.y + j, k.z + l})) {
                    return true;
                }
            }
        }
    }
    return false;
}

// HLRBRep_HLRToShape's walk of HLR's data (InternalCompound, DrawFace,
// DrawEdge in OCCT 8, its 2D compounds: `In3d` false), each piece it would
// put in a compound handed on with what drew it.
class Walk {
public:
    Walk(const occ::handle<HLRBRep_Data>& ds, HLRTopoBRep_Data& tds, const Model& m, double deflection)
        : ds_(ds), tds_(tds), m_(m), deflection_(deflection)
    {
    }

    // HLRBRep_TypeOfResultingEdge: 2 outlines, 3 smooth (Rg1) edges, 4
    // sewn (RgN) edges, 5 sharp ones; 7 the lines where bodies meet
    // (`put_on_faces`).
    void run(int typ, bool visible, rust::Vec<HlrCurve>& curves, Keys& ends)
    {
        typ_ = typ;
        visible_ = visible;
        curves_ = &curves;
        ends_ = &ends;
        NCollection_Array1<HLRBRep_EdgeData>& edata = ds_->EDataArray();
        int ne = ds_->NbEdges();
        for (int ie = 1; ie <= ne; ++ie) {
            HLRBRep_EdgeData& ed = edata.ChangeValue(ie);
            if (ed.Selected() && !ed.Vertical()) {
                ed.Used(false);
                ed.HideCount(0);
            }
            else {
                ed.Used(true);
            }
        }
        int nf = ds_->NbFaces();
        for (int iface = 1; iface <= nf; ++iface) {
            draw_face(iface);
        }
        if (typ >= 3 && typ != 7) {
            for (int ie = 1; ie <= ne; ++ie) {
                HLRBRep_EdgeData& ed = edata.ChangeValue(ie);
                if (!ed.Used()) {
                    draw_edge(false, ed, ie, 0);
                    ed.Used(true);
                }
            }
        }
    }

private:
    void draw_face(int iface)
    {
        HLRBRep_FaceIterator itf;
        for (itf.InitEdge(ds_->FDataArray().ChangeValue(iface)); itf.MoreEdge(); itf.NextEdge()) {
            int ie = itf.Edge();
            HLRBRep_EdgeData& edf = ds_->EDataArray().ChangeValue(ie);
            if (edf.Used()) {
                continue;
            }
            bool todraw;
            if (typ_ == 2) {
                todraw = itf.Internal();
            }
            else if (typ_ == 3) {
                todraw = edf.Rg1Line() && !edf.RgNLine() && !itf.OutLine();
            }
            else if (typ_ == 4) {
                todraw = edf.RgNLine() && !itf.OutLine();
            }
            else if (typ_ == 7) {
                todraw = itf.IsoLine();
            }
            else {
                todraw = !itf.IsoLine() && !itf.Internal() && (!edf.Rg1Line() || itf.OutLine());
            }
            if (todraw) {
                draw_edge(true, edf, ie, iface);
                edf.Used(true);
            }
            else if ((typ_ == 5 || typ_ == 2) && (edf.Rg1Line() && !itf.OutLine())) {
                int hc = edf.HideCount();
                if (hc > 0) {
                    edf.Used(true);
                }
                else {
                    edf.HideCount(hc + 1);  // to try with another face
                }
            }
            else {
                edf.Used(true);
            }
        }
    }

    void draw_edge(bool in_face, HLRBRep_EdgeData& ed, int ie, int iface)
    {
        bool todraw;
        if (in_face) {
            todraw = true;
        }
        else if (typ_ == 3) {
            todraw = ed.Rg1Line() && !ed.RgNLine();
        }
        else if (typ_ == 4) {
            todraw = ed.RgNLine();
        }
        else {
            todraw = !ed.Rg1Line();
        }
        if (!todraw) {
            return;
        }
        double sta, end;
        float tolsta, tolend;
        HLRAlgo_EdgeIterator it;
        if (visible_) {
            double first, last;
            float tolfirst, tollast;
            ed.Status().Bounds(first, tolfirst, last, tollast);
            for (it.InitVisible(ed.Status()); it.MoreVisible(); it.NextVisible()) {
                it.Visible(sta, tolsta, end, tolend);
                // what is hidden before the first piece or after the last, no
                // longer than its tolerance, is left out of what is hidden
                // (HLRAlgo_EdgeIterator::InitHidden, NextHidden): it is seen
                // then, where that end of the line was not drawn at all
                if (first + tolfirst >= sta - tolsta) {
                    sta = first;
                }
                if (end + tolend >= last - tollast) {
                    end = last;
                }
                piece(ed, ie, iface, sta, end);
            }
        }
        else {
            for (it.InitHidden(ed.Status()); it.MoreHidden(); it.NextHidden()) {
                it.Hidden(sta, tolsta, end, tolend);
                piece(ed, ie, iface, sta, end);
            }
        }
    }

    void piece(const HLRBRep_EdgeData& ed, int ie, int iface, double sta, double end)
    {
        const HLRBRep_Curve& ec = ed.Geometry();
        if (visible_) {
            // where a visible piece ends, in 3D: a model vertex there shows
            ends_->insert(key_of(ec.Value3D(sta)));
            ends_->insert(key_of(ec.Value3D(end)));
        }
        // sewn edges (a cylinder's seam) draw a false line down every
        // cylinder: never sent
        if (typ_ == 4) {
            return;
        }
        HlrCurve c;
        // a piece OCCT cannot make or measure is left out, not the view
        try {
            if (ec.GetType() == GeomAbs_OtherCurve) {
                if (!typed_other(ec, sta, end, c, deflection_)) {
                    return;
                }
            }
            else {
                TopoDS_Edge e = HLRBRep::MakeEdge(ec, sta, end);
                if (e.IsNull() || !typed_2d(e, c, deflection_)) {
                    return;
                }
            }
        }
        catch (const Standard_Failure&) {
            return;
        }
        c.visible = visible_;
        c.cls = typ_ == 5 || typ_ == 7 ? 0 : (typ_ == 3 ? 1 : 2);
        // (where bodies meet is an element of neither)
        if (typ_ != 7) {
            source(c, ie, iface);
        }
        curves_->push_back(std::move(c));
    }

    // What the piece draws: the model edge it lies on (a split one's whole
    // edge), or the face an outline is of; a seam on the outline is its
    // face's silhouette.
    void source(HlrCurve& c, int ie, int iface)
    {
        TopoDS_Shape old = tds_.NewSOldS(ds_->EdgeMap().FindKey(ie));
        if (!old.IsNull() && old.ShapeType() == TopAbs_EDGE) {
            const Src* s = m_.edge_src.Seek(old);
            if (s != nullptr) {
                auto seam = m_.seams.find({s->body, s->index});
                if (seam != m_.seams.end()) {
                    c.cls = 2;
                    c.source = 2;
                    c.body = s->body;
                    c.index = seam->second;
                }
                else {
                    c.source = 1;
                    c.body = s->body;
                    c.index = s->index;
                }
                return;
            }
        }
        TopoDS_Shape face = old;
        if ((face.IsNull() || face.ShapeType() != TopAbs_FACE) && iface > 0 && typ_ == 2) {
            face = tds_.NewSOldS(ds_->FaceMap().FindKey(iface));
        }
        if (!face.IsNull() && face.ShapeType() == TopAbs_FACE) {
            const Src* s = m_.face_src.Seek(face);
            if (s != nullptr) {
                c.source = 2;
                c.body = s->body;
                c.index = s->index;
            }
        }
    }

    occ::handle<HLRBRep_Data> ds_;
    HLRTopoBRep_Data& tds_;
    const Model& m_;
    double deflection_;
    int typ_ = 5;
    bool visible_ = true;
    rust::Vec<HlrCurve>* curves_ = nullptr;
    Keys* ends_ = nullptr;
};

using Tools = NCollection_DataMap<TopoDS_Shape, BRepTopAdaptor_Tool, TopTools_ShapeMapHasher>;

// HLRBRep_InternalAlgo's InitEdgeStatus (OCCT 8), every edge and face
// selected: what each face shows before anything hides.
void init_edge_status(const occ::handle<HLRBRep_Data>& ds)
{
    HLRBRep_FaceIterator faceIt;
    NCollection_Array1<HLRBRep_EdgeData>& E = ds->EDataArray();
    NCollection_Array1<HLRBRep_FaceData>& F = ds->FDataArray();
    int ne = ds->NbEdges(), nf = ds->NbFaces();
    for (int e = 1; e <= ne; e++) {
        if (E.ChangeValue(e).Selected()) {
            E.ChangeValue(e).Status().ShowAll();
        }
    }
    for (int f = 1; f <= nf; f++) {
        HLRBRep_FaceData& fd = F.ChangeValue(f);
        if (fd.Selected()) {
            for (faceIt.InitEdge(fd); faceIt.MoreEdge(); faceIt.NextEdge()) {
                HLRBRep_EdgeData& edf = E.ChangeValue(faceIt.Edge());
                if (edf.Selected()) {
                    edf.Status().HideAll();
                }
            }
        }
    }
    for (int f = 1; f <= nf; f++) {
        HLRBRep_FaceData& fd = F.ChangeValue(f);
        bool visible = true;
        if (fd.Selected() && fd.Closed()) {
            if (fd.Side()) {
                visible = false;
            }
            else if (!fd.WithOutL()) {
                switch (fd.Orientation()) {
                case TopAbs_REVERSED:
                    visible = fd.Back();
                    break;
                case TopAbs_FORWARD:
                    visible = !fd.Back();
                    break;
                case TopAbs_EXTERNAL:
                case TopAbs_INTERNAL:
                    visible = true;
                    break;
                }
            }
        }
        if (visible) {
            for (faceIt.InitEdge(fd); faceIt.MoreEdge(); faceIt.NextEdge()) {
                HLRBRep_EdgeData& edf = E.ChangeValue(faceIt.Edge());
                if (edf.Selected() && !edf.Vertical()) {
                    edf.Status().ShowAll();
                }
            }
        }
    }
}

// OCCT 8's contour finding keeps a surface's bounds in statics
// (Contap_HContTool.cxx: uinf, vinf, usup, vsup): two outliners filled at
// once overwrite each other's and fail (StdFail_UndefinedDerivative). A
// projection fills one outliner, under this lock, and its threads share it.
std::mutex& contour_lock()
{
    static std::mutex m;
    return m;
}

// The faces of the shape as it came, each forward.
using Faces = NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher>;

// The tool a share classifies `made` with, its own: as HLRTopoBRep_DSFiller
// makes one while it finds the outlines (each face of the shape, forward, at
// OCCT's parametric confusion), and each face the outliner made again
// (HLRTopoBRep_OutLiner::ProcessFace) given its face's. A face's tool keeps
// what it classified last, so no two threads share one. Made as the share
// comes to the face: it hides with a few of them, and every share made them
// all.
void tool_for(const occ::handle<HLRTopoBRep_OutLiner>& outliner,
              const Faces& came,
              const TopoDS_Face& made,
              Tools& tools)
{
    if (tools.IsBound(made)) {
        return;
    }
    const TopoDS_Shape from =
        came.Contains(made) ? TopoDS_Shape(made) : outliner->DataStructure().NewSOldS(made);
    if (!came.Contains(from)) {
        return;
    }
    if (!tools.IsBound(from)) {
        TopoDS_Face f = TopoDS::Face(from);
        f.Orientation(TopAbs_FORWARD);
        tools.Bind(f, BRepTopAdaptor_Tool(f, Precision::PConfusion()));
    }
    if (!tools.IsBound(made)) {
        const BRepTopAdaptor_Tool tool = tools.Find(from);
        tools.Bind(made, tool);
    }
}

template <typename F>
void parallel(int n, int threads, F&& work);

// An edge as places along it, with its box.
struct Along {
    std::vector<std::pair<double, gp_Pnt>> at;
    Bnd_Box box;
    double bends = 0;  // how far it leaves the chords from place to place

    explicit Along(HLRBRep_EdgeData& ed)
    {
        const HLRBRep_Curve& c = ed.ChangeGeometry();
        double first, last;
        float tol_first, tol_last;
        ed.Status().Bounds(first, tol_first, last, tol_last);
        const int n = std::min(64, 8 * pieces_of(ed.ChangeGeometry().Curve()));
        at.reserve(n);
        for (int k = 0; k < n; ++k) {
            const double u = first + (last - first) * (k + 0.5) / n;
            at.emplace_back(u, c.Value3D(u));
            box.Add(at.back().second);
            if (k > 1) {
                const gp_XYZ turn =
                    at[k - 2].second.XYZ() + at[k].second.XYZ() - at[k - 1].second.XYZ() * 2;
                bends = std::max(bends, turn.Modulus() / 4);
            }
        }
        box.Enlarge(bends);
    }

    // a few of its places, and the middle of each stretch between `cuts`: where
    // what a face does to it can change is known, and it does not in between
    void between(HLRBRep_EdgeData& ed, const std::vector<double>& cuts)
    {
        constexpr size_t FEW = 6;
        if (at.size() > FEW) {
            std::vector<std::pair<double, gp_Pnt>> some;
            for (size_t k = 0; k < FEW; ++k) {
                some.push_back(at[(2 * k + 1) * at.size() / (2 * FEW)]);
            }
            at = std::move(some);
        }
        const HLRBRep_Curve& c = ed.ChangeGeometry();
        double first, last;
        float tol_first, tol_last;
        ed.Status().Bounds(first, tol_first, last, tol_last);
        double was = first;
        const auto put = [&](double to) {
            if (to - was > 1e-7 * (last - first)) {
                at.emplace_back(0.5 * (was + to), c.Value3D(0.5 * (was + to)));
            }
            was = std::max(was, to);
        };
        for (double u : cuts) {
            put(std::clamp(u, first, last));
        }
        put(last);
        std::sort(at.begin(), at.end(), [](const auto& a, const auto& b) { return a.first < b.first; });
    }
};

// One share's HLR data, built from the outlines found once (`outliner`,
// filled) as HLRBRep_InternalAlgo's Update builds it for a single shape,
// its edges set up as Hide(1) sets them up (Select, InitEdgeStatus); with
// the shape's box in the view (Update's), what its hiding sorts edges in.
// Null for a shape with nothing in it.
struct Share {
    occ::handle<HLRBRep_Data> ds;
    HLRAlgo_EdgesBlock::MinMaxIndices box {};
    Tools tools;
    double built = 0, hid = 0;
    // of the edges that go through a face (`put_right`): what the face hides of
    // each, in place of what the hiding said it hid
    std::vector<HLRBRep_Data::Hidden> mended;
    std::set<std::pair<int, int>> said_wrong;  // edge, face
    std::map<int, Along> along;                // by edge, those looked at
};

void build_share(const occ::handle<HLRTopoBRep_OutLiner>& outliner, const gp_Ax2& frame, Share& sh)
{
    auto t = std::chrono::steady_clock::now();
    HLRAlgo_Projector proj(frame);
    // its Fill does nothing: the outliner is filled
    sh.ds = HLRBRep_ShapeToHLR::Load(outliner, proj, sh.tools, 0);
    if (sh.ds.IsNull()) {
        return;
    }
    sh.ds->Update(proj);
    NCollection_Array1<HLRBRep_EdgeData>& E = sh.ds->EDataArray();
    NCollection_Array1<HLRBRep_FaceData>& F = sh.ds->FDataArray();
    int ne = sh.ds->NbEdges(), nf = sh.ds->NbFaces();
    for (int e = 1; e <= ne; e++) {
        E.ChangeValue(e).Selected(true);
    }
    for (int f = 1; f <= nf; f++) {
        F.ChangeValue(f).Selected(true);
    }
    if (ne == 0 || nf == 0) {
        for (int e = 1; e <= ne; e++) {
            E.ChangeValue(e).Status().ShowAll();
        }
        sh.built = since(t);
        return;
    }
    HLRAlgo_EdgesBlock::MinMaxIndices shapeMin, shapeMax, theMin, theMax;
    for (int e = 1; e <= ne; e++) {
        HLRAlgo::DecodeMinMax(E.ChangeValue(e).MinMax(), theMin, theMax);
        if (e == 1) {
            HLRAlgo::CopyMinMax(theMin, theMax, shapeMin, shapeMax);
        }
        else {
            HLRAlgo::AddMinMax(theMin, theMax, shapeMin, shapeMax);
        }
    }
    for (int f = 1; f <= nf; f++) {
        HLRAlgo::DecodeMinMax(F.ChangeValue(f).Wires()->MinMax(), theMin, theMax);
        HLRAlgo::AddMinMax(theMin, theMax, shapeMin, shapeMax);
    }
    HLRAlgo::EncodeMinMax(shapeMin, shapeMax, sh.box);
    init_edge_status(sh.ds);
    sh.built = since(t);
}

// Another share as `first` is before it hides anything (OCCT 0067): the same
// data, copied instead of worked out again.
void copy_share(const Share& first, Share& sh)
{
    if (first.ds.IsNull()) {
        return;
    }
    auto t = std::chrono::steady_clock::now();
    sh.ds = first.ds->CopyApart();
    sh.box = first.box;
    sh.built = since(t);
}

// How a face takes part in the hiding.
enum class Hides : uint8_t {
    // with one share, every edge (HideSelected's own)
    Whole,
    // nothing: the only edges whose box meets its own are its own, which a
    // face never hides (HLRBRep_Hider rejects them); a curved face's hiding
    // costs a surface intersector built for it (tens to hundreds of ms on a
    // B-spline skin) though it hides nothing, so it is not asked
    Nothing,
    // with every share, its edges only: a face whose box meets thousands of
    // edges (a skin seen across the part) is a share's work on its own
    Split,
};

// A face's hiding intersects each edge whose box meets the face's with each
// of the face's own edges: the edges it could hide times its own is what it
// costs.
//
// A curved face whose hiding costs this much is split among the shares by
// edges: each share builds its intersector (tens of ms) but tries a share of
// the edges, where whole on one share it is the share the others wait for (a
// big part's skins, seen across it, meet hundreds to thousands of edges and
// have a few of their own: 500 by 4; 2000 edges left an isometric view of
// one waiting 150 ms on the last of them, 300 to 800 alike). A revolved
// shaft with flutes cut round it meets few edges but has many of its own,
// round every flute: whole, its hiding was most of a view's, on one thread.
constexpr long SPLIT_WORK = 2000;

// Whether an edge's box is apart from a face's (the rejection
// HLRBRep_Data::NextEdge makes by box).
bool apart(const HLRAlgo_EdgesBlock::MinMaxIndices& fm, const HLRAlgo_EdgesBlock::MinMaxIndices& em)
{
    for (int k = 0; k < 8; ++k) {
        if (((fm.Max[k] - em.Min[k]) & 0x80008000) != 0 || ((em.Max[k] - fm.Min[k]) & 0x80008000) != 0) {
            return true;
        }
    }
    return false;
}

// The edges a face's hiding takes as its own (`own`).
void own_edges(HLRBRep_FaceData& fd, std::vector<int>& own)
{
    HLRBRep_FaceIterator it;
    own.clear();
    for (it.InitEdge(fd); it.MoreEdge(); it.NextEdge()) {
        own.push_back(it.Edge());
    }
}

// What a face's hiding costs, at most `enough` (counting stops there): the
// edges whose box meets its own, but its own, times its own edges. An edge
// hidden whole before the hiding (`leave_out`) costs it nothing.
long hiding_work(const occ::handle<HLRBRep_Data>& ds,
                 HLRBRep_FaceData& fd,
                 std::vector<int>& own,
                 long enough,
                 bool some_gone)
{
    NCollection_Array1<HLRBRep_EdgeData>& E = ds->EDataArray();
    int ne = ds->NbEdges();
    own_edges(fd, own);
    long each = std::max<long>(1, static_cast<long>(own.size()));
    const HLRAlgo_EdgesBlock::MinMaxIndices& fm = fd.Wires()->MinMax();
    long meets = 0;
    for (int e = 1; e <= ne && meets * each < enough; e++) {
        if (!apart(fm, E.ChangeValue(e).MinMax()) && !(some_gone && E.ChangeValue(e).Status().AllHidden())
            && std::find(own.begin(), own.end(), e) == own.end()) {
            meets++;
        }
    }
    return meets * each;
}

// What a face dealt whole costs the plan (`deal`) over its hiding work:
// a curved face, or a sphere, sets up an intersector for itself, some
// milliseconds whatever it hides; a plane, cylinder, cone or torus hides
// at about half its count. Timed face by face on a real part's views and
// the generated big part's (`make big-part`), this left the slowest share
// the least to do of the weightings tried; no count foretells a face's
// time well, so planned shares end further apart than shares dealt the
// next face as they came free did.
constexpr long SETUP_WORK = 100;

long plan_cost(HLRBRep_FaceData& fd, long work)
{
    if (fd.Plane() || fd.Cylinder() || fd.Cone() || fd.Torus()) {
        return work / 2 + 1;
    }
    return work + SETUP_WORK;
}

// How each curved face (any but a plane, cylinder, cone, sphere or torus:
// those set up in microseconds) takes part, read on `ds`; split where its
// hiding costs `split`. With `cost` (one per face; empty on one share),
// what each face that hides costs the plan too (`plan_cost`): a curved
// face's work counted up to `split` (a face split costs the plan nothing),
// the others' in full.
void classify(const occ::handle<HLRBRep_Data>& ds,
              int from,
              int to,
              long split,
              std::vector<Hides>& out,
              std::vector<long>& cost,
              bool some_gone)
{
    NCollection_Array1<HLRBRep_FaceData>& F = ds->FDataArray();
    std::vector<int> own;
    for (int fi = from; fi <= to; ++fi) {
        HLRBRep_FaceData& fd = F.ChangeValue(fi);
        if (!fd.Hiding()) {
            continue;
        }
        if (fd.Plane() || fd.Cylinder() || fd.Cone() || fd.Sphere() || fd.Torus()) {
            if (!cost.empty()) {
                cost[fi] = plan_cost(fd, hiding_work(ds, fd, own, std::numeric_limits<long>::max() / 2, some_gone));
            }
            continue;
        }
        long w = hiding_work(ds, fd, own, split, some_gone);
        out[fi] = w == 0 ? Hides::Nothing : (w >= split ? Hides::Split : Hides::Whole);
        if (!cost.empty()) {
            cost[fi] = plan_cost(fd, w);
        }
    }
}

// A hiding that costs this much (as `spanned_work` counts) is worth every
// core worth a thread, whatever the model's edges: a view of a fluted shaft,
// too few edges to be split by their count, hid on one thread for many
// seconds; so did views of a real part whose edges have many spans each.
constexpr long WIDE_WORK = 20000;

// The pieces an edge is intersected in: its curve's spans where it is not
// smooth, as HLRBRep_CurveTool gives them, each intersected with those of
// the other edge's its box meets (OCCT 0036).
long spans_of(HLRBRep_EdgeData& ed)
{
    return std::max(1, ed.ChangeGeometry().NbIntervals(GeomAbs_C1));
}

// What the whole hiding costs, at most `enough`, read on `ds`: as
// `hiding_work` counts each face's, but each pair of an edge and one of the
// face's own counted as half their spans together (two edges of one span
// each count one), since an edge of many spans is intersected span by span.
// Counted by edges alone, the views of a real part whose edges have many
// spans each hid on one thread while the other cores waited, each pair
// costing many times another part's.
long spanned_work(const occ::handle<HLRBRep_Data>& ds, long enough)
{
    NCollection_Array1<HLRBRep_EdgeData>& E = ds->EDataArray();
    NCollection_Array1<HLRBRep_FaceData>& F = ds->FDataArray();
    int ne = ds->NbEdges();
    std::vector<long> spans(ne + 1, 1);
    for (int e = 1; e <= ne; ++e) {
        spans[e] = spans_of(E.ChangeValue(e));
    }
    std::vector<int> own;
    // twice the work, so that halves are counted whole
    long twice = 0;
    for (int fi = 1; fi <= ds->NbFaces() && twice < 2 * enough; ++fi) {
        HLRBRep_FaceData& fd = F.ChangeValue(fi);
        if (!fd.Hiding()) {
            continue;
        }
        own_edges(fd, own);
        long each = std::max<long>(1, static_cast<long>(own.size()));
        long own_spans = 0;
        for (int o : own) {
            own_spans += spans[o];
        }
        own_spans = std::max<long>(1, own_spans);
        const HLRAlgo_EdgesBlock::MinMaxIndices& fm = fd.Wires()->MinMax();
        for (int e = 1; e <= ne && twice < 2 * enough; e++) {
            if (!apart(fm, E.ChangeValue(e).MinMax()) && std::find(own.begin(), own.end(), e) == own.end()) {
                twice += spans[e] * each + own_spans;
            }
        }
    }
    return twice / 2;
}

// The faces in the order a hiding takes them (HideSelected's: planes, then
// cylinders, cones, spheres, tori, then the rest; the big first), read on
// `ds`: every share's data is built alike, so the order is the same in each.
std::vector<int> hiding_order(const occ::handle<HLRBRep_Data>& ds)
{
    NCollection_Array1<HLRBRep_FaceData>& F = ds->FDataArray();
    int nf = ds->NbFaces();
    std::vector<int> order;
    if (nf < 1) {
        return order;
    }
    NCollection_Array1<int> val(1, nf);
    NCollection_Array1<double> size(1, nf);
    NCollection_Array1<int> index(1, nf);
    for (int f = 1; f <= nf; f++) {
        HLRBRep_FaceData& fd = F.ChangeValue(f);
        int v = fd.Plane() ? 10 : fd.Cylinder() ? 9 : fd.Cone() ? 8 : fd.Sphere() ? 7 : fd.Torus() ? 6 : 0;
        if (fd.Cut()) {
            v -= 10;
        }
        if (fd.Side()) {
            v -= 100;
        }
        if (fd.WithOutL()) {
            v -= 20;
        }
        val(f) = v;
        size(f) = fd.Size();
        index(f) = f;
    }
    if (nf > 2) {
        // OCCT's heap sort, as it is: equal faces keep its order
        int i, ir, k, l, rra;
        l = (nf >> 1) + 1;
        ir = nf;
        for (;;) {
            if (l > 1) {
                rra = index(--l);
            }
            else {
                rra = index(ir);
                index(ir) = index(1);
                if (--ir == 1) {
                    index(1) = rra;
                    break;
                }
            }
            i = l;
            k = l + l;
            while (k <= ir) {
                if (k < ir) {
                    if (val(index(k)) > val(index(k + 1))) {
                        k++;
                    }
                    else if (val(index(k)) == val(index(k + 1)) && size(index(k)) > size(index(k + 1))) {
                        k++;
                    }
                }
                if (val(rra) > val(index(k))) {
                    index(i) = index(k);
                    i = k;
                    k <<= 1;
                }
                else if (val(rra) == val(index(k)) && size(rra) > size(index(k))) {
                    index(i) = index(k);
                    i = k;
                    k <<= 1;
                }
                else {
                    k = ir + 1;
                }
            }
            index(i) = rra;
        }
    }
    order.reserve(nf);
    for (int f = 1; f <= nf; f++) {
        order.push_back(index(f));
    }
    return order;
}

// Which share hides each face dealt whole (by face, 0 for the others),
// made before the hiding from nothing but the model: the faces in the
// hiding's order, each to the share whose faces cost least so far (the
// first such), as `cost` says (`plan_cost`). A face's hiding reads state its
// share's data kept from the faces it hid before (which faces are simple,
// the intersections kept, OCCT's evaluation caches), so the faces a share
// hides and their order decide the lines a little where edges lie along
// others; dealt to whichever share was free, they came out split
// differently from run to run. Only shares with data are
// dealt to.
std::vector<int> deal(const std::vector<int>& order,
                      const std::vector<Hides>& how,
                      const std::vector<long>& cost,
                      const std::vector<bool>& live)
{
    std::vector<int> owner(how.size(), 0);
    std::vector<long> load(live.size(), 0);
    int first = 0;
    while (first < static_cast<int>(live.size()) && !live[first]) {
        first++;
    }
    if (first == static_cast<int>(live.size())) {
        return owner;
    }
    for (int f : order) {
        if (how[f] != Hides::Whole) {
            continue;
        }
        int best = first;
        for (int k = first + 1; k < static_cast<int>(live.size()); k++) {
            if (live[k] && load[k] < load[best]) {
                best = k;
            }
        }
        owner[f] = best;
        load[best] += cost[f];
    }
    return owner;
}

// How far an edge must stand clear of a face, square to it (mm), to be before
// it or behind it. Nearer, it lies on it: bodies that touch (a laminate on its
// hull) do to within what their surfaces were fitted, and which is the nearer
// goes to and fro along the edge.
constexpr double CLEAR = 0.1;

// A face's surface in flat pieces as the view has them: tells a place that the
// face is well before, and one it is nowhere before nor near, for a small part
// of what a ray through it costs where the surface is a fine freeform one.
struct Rough {
    static constexpr int N = 32, M = 2 * N + 1;
    struct Piece {
        double x0, x1, y0, y1, z1, off;
    };
    std::vector<gp_XYZ> at;  // in the view, z toward the viewer
    std::vector<Piece> pieces;
    std::array<Piece, N> rows;
    double u0 = 0, v0 = 0, du = 0, dv = 0;

    Rough(const HLRAlgo_Projector& view, const TopoDS_Face& face)
        : at(M * M), pieces(N * N)
    {
        const BRepAdaptor_Surface s(face, false);
        double u1, v1;
        BRepTools::UVBounds(face, u0, u1, v0, v1);
        du = (u1 - u0) / (M - 1);
        dv = (v1 - v0) / (M - 1);
        for (int i = 0; i < M; ++i) {
            for (int j = 0; j < M; ++j) {
                double x, y, z;
                view.Project(s.Value(u0 + du * i, v0 + dv * j), x, y, z);
                at[i * M + j] = gp_XYZ(x, y, z);
            }
        }
        for (int i = 0; i < N; ++i) {
            Piece& row = rows[i] = {1e300, -1e300, 1e300, -1e300, -1e300, 0};
            for (int j = 0; j < N; ++j) {
                const auto p = [&](int a, int b) -> const gp_XYZ& { return at[(2 * i + a) * M + 2 * j + b]; };
                Piece& it = pieces[i * N + j] = {1e300, -1e300, 1e300, -1e300, -1e300, 0};
                for (int a = 0; a < 3; a += 2) {
                    for (int b = 0; b < 3; b += 2) {
                        it.x0 = std::min(it.x0, p(a, b).X());
                        it.x1 = std::max(it.x1, p(a, b).X());
                        it.y0 = std::min(it.y0, p(a, b).Y());
                        it.y1 = std::max(it.y1, p(a, b).Y());
                        it.z1 = std::max(it.z1, p(a, b).Z());
                    }
                }
                // how far the surface leaves the piece, at its middle and its sides'
                it.off = std::max({(p(1, 1) - (p(0, 0) + p(2, 2)) * 0.5).Modulus(),
                                   (p(1, 1) - (p(0, 2) + p(2, 0)) * 0.5).Modulus(),
                                   (p(0, 1) - (p(0, 0) + p(0, 2)) * 0.5).Modulus(),
                                   (p(2, 1) - (p(2, 0) + p(2, 2)) * 0.5).Modulus(),
                                   (p(1, 0) - (p(0, 0) + p(2, 0)) * 0.5).Modulus(),
                                   (p(1, 2) - (p(0, 2) + p(2, 2)) * 0.5).Modulus()});
                // room for what of it is not within its corners
                const double room = 4 * it.off + 2 * CLEAR;
                it = {it.x0 - room, it.x1 + room, it.y0 - room, it.y1 + room, it.z1 + room, it.off};
                row.x0 = std::min(row.x0, it.x0);
                row.x1 = std::max(row.x1, it.x1);
                row.y0 = std::min(row.y0, it.y0);
                row.y1 = std::max(row.y1, it.y1);
                row.z1 = std::max(row.z1, it.z1);
            }
        }
    }

    // whether the face, trimmed as `rim` has it, is before the place; none where
    // it is not sure
    std::optional<bool> before(const HLRAlgo_Projector& view, const gp_Pnt& p, const Trimmed& rim) const
    {
        double x, y, z;
        view.Project(p, x, y, z);
        const auto out = [&](const Piece& b) { return x < b.x0 || x > b.x1 || y < b.y0 || y > b.y1 || z > b.z1; };
        bool none = true;
        for (int i = 0; i < N; ++i) {
            if (out(rows[i])) {
                continue;
            }
            for (int j = 0; j < N; ++j) {
                const Piece& it = pieces[i * N + j];
                if (out(it)) {
                    continue;
                }
                none = false;
                const gp_XYZ &a = at[2 * i * M + 2 * j], &c = at[(2 * i + 2) * M + 2 * j + 2];
                for (const bool first : {true, false}) {
                    const gp_XYZ& b = first ? at[(2 * i + 2) * M + 2 * j] : at[2 * i * M + 2 * j + 2];
                    const double d = (b.X() - a.X()) * (c.Y() - a.Y()) - (c.X() - a.X()) * (b.Y() - a.Y());
                    if (std::abs(d) < 1e-12) {
                        continue;
                    }
                    const double s = ((x - a.X()) * (c.Y() - a.Y()) - (c.X() - a.X()) * (y - a.Y())) / d;
                    const double t = ((b.X() - a.X()) * (y - a.Y()) - (x - a.X()) * (b.Y() - a.Y())) / d;
                    if (s < 0 || t < 0 || s + t > 1) {
                        continue;
                    }
                    // the surface is within `off` of the piece, which slanted in
                    // the view is more of it in depth
                    const gp_XYZ n = (b - a).Crossed(c - a);
                    const double slant = std::abs(n.Z()) / n.Modulus();
                    const double far = a.Z() + (b.Z() - a.Z()) * s + (c.Z() - a.Z()) * t - z;
                    if (slant < 0.05 || far * slant <= 4 * it.off + 2 * CLEAR) {
                        continue;
                    }
                    const double u = u0 + du * 2 * (i + (first ? s + t : t));
                    const double v = v0 + dv * 2 * (j + (first ? t : s + t));
                    if (rim.has(gp_XY(u, v)).value_or(false)) {
                        return true;
                    }
                }
            }
        }
        return none ? std::optional<bool>(false) : std::nullopt;
    }
};

// A face and what tells where it lies from a point toward the viewer.
struct Before {
    const HLRAlgo_Projector& view;
    const TopoDS_Face face;
    const BRepAdaptor_Surface surface;
    HLRBRep_Intersector shot;
    std::unique_ptr<BRepTopAdaptor_FClass2d> trimmed;
    std::unique_ptr<Trimmed> quick;
    std::unique_ptr<Rough> rough;
    bool fine;  // a ray through it costs enough for `Rough` to be worth it

    struct Hit {
        double off;    // before the point (+) or behind it, along the view
        double clear;  // the same, square to the surface
        gp_Pnt2d uv;
    };

    // told by the face alone: by how often it is asked, a view hung on how many
    // threads shared the asking
    static bool is_fine(const BRepAdaptor_Surface& s)
    {
        switch (s.GetType()) {
        case GeomAbs_Plane:
        case GeomAbs_Cylinder:
        case GeomAbs_Cone:
        case GeomAbs_Sphere:
        case GeomAbs_Torus:
        case GeomAbs_BezierSurface:
            return false;
        case GeomAbs_BSplineSurface:
            return s.NbUKnots() * s.NbVKnots() >= 40;
        default:
            return true;
        }
    }

    // `of`: the model's face, which the hiding's own has its outline put in
    Before(const HLRAlgo_Projector& v, HLRBRep_FaceData& fd, const TopoDS_Face& of)
        : view(v), face(of), surface(face, false), fine(is_fine(surface))
    {
        shot.Load(&fd.Geometry());
    }

    const Trimmed& rim()
    {
        if (!quick) {
            quick = std::make_unique<Trimmed>(face);
        }
        return *quick;
    }

    // what `hides` says of the point, sooner, where it is sure
    std::optional<bool> surely_hides(const gp_Pnt& p)
    {
        if (!fine || !rim().told) {
            return std::nullopt;
        }
        if (!rough) {
            rough = std::make_unique<Rough>(view, face);
        }
        return rough->before(view, p, rim());
    }

    bool inside(const Hit& h)
    {
        if (const std::optional<bool> in = rim().has(h.uv.XY())) {
            return *in;
        }
        if (!trimmed) {
            trimmed = std::make_unique<BRepTopAdaptor_FClass2d>(face, Precision::PConfusion());
        }
        return trimmed->Perform(h.uv) != TopAbs_OUT;
    }

    // where the face's surface, its trimming left aside, meets the line
    std::vector<Hit> hits(const gp_Pnt& p)
    {
        gp_Pnt2d seen;
        view.Project(p, seen);
        const gp_Lin line = view.Shoot(seen.X(), seen.Y());
        const double at = ElCLib::Parameter(line, p);
        shot.Perform(line, at + 1e5, 0.0);
        std::vector<Hit> out;
        for (int i = 1; shot.IsDone() && i <= shot.NbPoints(); ++i) {
            const IntCurveSurface_IntersectionPoint& met = shot.CSPoint(i);
            gp_Pnt q;
            gp_Vec du, dv;
            surface.D1(met.U(), met.V(), q, du, dv);
            const gp_Vec n = du.Crossed(dv);
            const double off = at - met.W();
            const double square = n.Magnitude() > 1e-12
                ? std::abs(n.Dot(gp_Vec(line.Direction()))) / n.Magnitude()
                : 1.0;
            out.push_back({off, off * square, gp_Pnt2d(met.U(), met.V())});
        }
        return out;
    }

    // whether the face is before the point by more than `far`; none where it is
    // not, but nearer than that to it
    std::optional<bool> hides(const gp_Pnt& p, double far)
    {
        bool on = false;
        for (const Hit& h : hits(p)) {
            if (h.clear > far) {
                if (inside(h)) {
                    return true;
                }
            }
            else if (h.clear > -far && !on) {
                on = inside(h);
            }
        }
        return on ? std::nullopt : std::optional<bool>(false);
    }
};

// Which body each face and each edge is of, by HLR's numbers (-1 where it is
// not told), and which bodies' boxes meet.
struct Whose {
    std::vector<int> face, edge;
    std::vector<std::vector<char>> met;
    // by face, the edges that go through it into the other body, and their
    // parameters where they do (`going_through`), and the lines where bodies meet
    // that lie `on` it
    struct Through {
        int edge;
        std::vector<double> at;
        bool on;
    };
    std::vector<std::vector<Through>> through;

    // whether the edge is of a body that may lie in the face's
    bool may_meet(int e, int f) const
    {
        return !met.empty() && face[f] >= 0 && edge[e] >= 0 && met[face[f]][edge[e]];
    }
};

Whose whose_is(const occ::handle<HLRBRep_Data>& ds, const std::vector<TopoDS_Shape>& kept, HLRTopoBRep_Data& tds)
{
    Whose out;
    if (kept.size() < 2) {
        return out;
    }
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> body;
    std::vector<Bnd_Box> around(kept.size());
    for (size_t b = 0; b < kept.size(); ++b) {
        if (kept[b].IsNull()) {
            continue;
        }
        BRepBndLib::Add(kept[b], around[b]);
        for (TopExp_Explorer ex(kept[b], TopAbs_FACE); ex.More(); ex.Next()) {
            // one face two bodies share is neither's to go through
            if (!body.Bind(ex.Current(), static_cast<int>(b))) {
                body.ChangeFind(ex.Current()) = -1;
            }
        }
    }
    bool any = false;
    std::vector<std::vector<char>> met(kept.size(), std::vector<char>(kept.size(), 0));
    for (size_t a = 0; a < kept.size(); ++a) {
        for (size_t b = 0; b < kept.size(); ++b) {
            if (a != b && !around[a].IsVoid() && !around[b].IsVoid() && !around[a].IsOut(around[b])) {
                met[a][b] = 1;
                any = true;
            }
        }
    }
    if (!any) {
        return out;
    }
    out.met = std::move(met);
    out.face.assign(ds->NbFaces() + 1, -1);
    out.edge.assign(ds->NbEdges() + 1, -1);
    for (int f = 1; f <= ds->NbFaces(); ++f) {
        HLRBRep_FaceData& fd = ds->FDataArray().ChangeValue(f);
        const TopoDS_Shape& made = fd.Geometry().Surface().Face();
        const int* b = body.Seek(made);
        if (b == nullptr) {
            b = body.Seek(tds.NewSOldS(made));
        }
        if (b == nullptr || *b < 0) {
            continue;
        }
        out.face[f] = *b;
        // its edges, its outline among them
        const occ::handle<HLRAlgo_WiresBlock>& wires = fd.Wires();
        for (int w = 1; w <= wires->NbWires(); ++w) {
            const occ::handle<HLRAlgo_EdgesBlock>& wire = wires->Wire(w);
            for (int i = 1; i <= wire->NbEdges(); ++i) {
                int& at = out.edge[wire->Edge(i)];
                at = at < 0 ? *b : at;
            }
        }
    }
    return out;
}

// The lines where bodies meet put on both the faces they lie on, as lines that
// bound nothing (what HLR's lines of a constant parameter are, of which none are
// asked for): the hiding then hides them as any edge, but by those two faces.
void put_on_faces(const std::vector<Met>& met,
                  const std::vector<int>& first,
                  const std::vector<TopoDS_Shape>& kept,
                  const occ::handle<HLRTopoBRep_OutLiner>& outliner)
{
    if (met.empty()) {
        return;
    }
    HLRTopoBRep_Data& tds = outliner->DataStructure();
    // the outlined face of each of the model's
    NCollection_DataMap<TopoDS_Shape, TopoDS_Shape, TopTools_ShapeMapHasher> made;
    for (TopExp_Explorer ex(outliner->OutLinedShape(), TopAbs_FACE); ex.More(); ex.Next()) {
        made.Bind(tds.NewSOldS(ex.Current()), ex.Current());
    }
    std::vector<ShapeMap> faces(kept.size());
    NCollection_DataMap<TopoDS_Shape, TopoDS_Shape, TopTools_ShapeMapHasher> lines;
    BRep_Builder builder;
    for (size_t k = 0; k < met.size(); ++k) {
        if (first[k] != static_cast<int>(k)) {
            continue;
        }
        const Met& m = met[k];
        for (int side : {0, 1}) {
            ShapeMap& of = faces[m.body[side]];
            if (of.IsEmpty()) {
                TopExp::MapShapes(kept[m.body[side]], TopAbs_FACE, of);
            }
            const TopoDS_Shape& face = of(m.face[side]);
            if (!made.IsBound(face)) {
                continue;
            }
            if (!lines.IsBound(face)) {
                TopoDS_Wire wire;
                builder.MakeWire(wire);
                lines.Bind(face, wire);
            }
            const TopoDS_Shape edge = m.edge.Oriented(TopAbs_INTERNAL);
            builder.Add(lines.ChangeFind(face), edge);
            tds.AddIsoL(TopoDS::Face(face)).Append(edge);
        }
    }
    for (NCollection_DataMap<TopoDS_Shape, TopoDS_Shape, TopTools_ShapeMapHasher>::Iterator it(lines); it.More(); it.Next()) {
        // (the outliner's own copy of the face, never the model's)
        TopoDS_Shape onto = made.ChangeFind(it.Key()).Located(TopLoc_Location()).Oriented(TopAbs_FORWARD);
        const TopLoc_Location at = made.Find(it.Key()).Location();
        onto.TShape()->Free(true);
        builder.Add(onto, it.Value().Moved(at.Inverted()));
    }
}

// The edges that go through a face into the body it is of, and where: those of
// a face of the other body that a line where the two meet ends on, or crosses,
// as it does an outline.
void going_through(const occ::handle<HLRBRep_Data>& ds,
                   const std::vector<Met>& met,
                   const std::vector<int>& first,
                   const std::vector<TopoDS_Shape>& kept,
                   HLRTopoBRep_Data& tds,
                   int cores,
                   Whose& whose)
{
    whose.through.assign(ds->NbFaces() + 1, {});
    if (met.empty()) {
        return;
    }
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> number;
    for (int f = 1; f <= ds->NbFaces(); ++f) {
        number.Bind(tds.NewSOldS(ds->FDataArray().ChangeValue(f).Geometry().Surface().Face()), f);
    }
    std::vector<ShapeMap> faces(kept.size());
    for (const Met& m : met) {
        for (int side : {0, 1}) {
            if (faces[m.body[side]].IsEmpty()) {
                TopExp::MapShapes(kept[m.body[side]], TopAbs_FACE, faces[m.body[side]]);
            }
        }
    }
    // the lines' own numbers
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> line_number;
    for (const Met& m : met) {
        line_number.Bind(m.edge, 0);
    }
    for (int e = 1; e <= ds->NbEdges(); ++e) {
        const TopoDS_Shape& edge = ds->EdgeMap()(e);
        if (line_number.IsBound(edge)) {
            line_number.ChangeFind(edge) = e;
        }
    }
    // which edges with which lines, by edge: each edge's steps made once
    std::map<int, std::vector<std::pair<int, int>>> asked;  // edge: line, face
    for (size_t k = 0; k < met.size(); ++k) {
        const Met& m = met[k];
        for (int side : {0, 1}) {
            const int* of = number.Seek(faces[m.body[side]](m.face[side]));
            const int* into = number.Seek(faces[m.body[1 - side]](m.face[1 - side]));
            if (of == nullptr || into == nullptr) {
                continue;
            }
            const occ::handle<HLRAlgo_WiresBlock>& wires = ds->FDataArray().ChangeValue(*of).Wires();
            for (int w = 1; w <= wires->NbWires(); ++w) {
                for (int i = 1; i <= wires->Wire(w)->NbEdges(); ++i) {
                    asked[wires->Wire(w)->Edge(i)].push_back({static_cast<int>(k), *into});
                }
            }
        }
    }
    struct Found {
        int face, edge;
        std::vector<double> at;
    };
    const std::vector<std::pair<int, std::vector<std::pair<int, int>>>> edges(asked.begin(), asked.end());
    std::vector<Bnd_Box> around(met.size());
    for (size_t k = 0; k < met.size(); ++k) {
        BRepBndLib::Add(met[k].edge, around[k]);
        around[k].Enlarge(1e-2);
    }
    std::vector<std::vector<Found>> found(edges.size());
    parallel(static_cast<int>(edges.size()), cores, [&](int k) {
        const auto& [e, lines] = edges[k];
        if (ds->EDataArray().ChangeValue(e).Vertical()) {
            return;
        }
        const TopoDS_Edge edge = ds->EDataArray().ChangeValue(e).Geometry().GetCurve().Edge();
        try {
            std::unique_ptr<Steps> mine;
            Bnd_Box box;
            BRepBndLib::Add(edge, box);
            for (const auto& [line, into] : lines) {
                if (box.IsOut(around[line]) || edge.IsSame(met[line].edge)) {
                    continue;
                }
                if (!mine) {
                    mine = std::make_unique<Steps>(edge);
                }
                Steps other(met[line].edge);
                Found it {into, e, {}};
                mine->meets(other, 1e-2, it.at);
                if (!it.at.empty()) {
                    found[k].push_back(std::move(it));
                }
            }
        }
        catch (const Standard_Failure&) {
            // not told: as the hiding says
        }
    });
    // an edge that has gone in through one face may be behind the next of the
    // body's before it comes out: each of them near it is asked
    if (!whose.face.empty()) {
        std::map<int, std::vector<int>> of_body;
        std::vector<Bnd_Box> face_box(ds->NbFaces() + 1);
        for (int f = 1; f <= ds->NbFaces(); ++f) {
            if (whose.face[f] >= 0 && ds->FDataArray().ChangeValue(f).Hiding()) {
                of_body[whose.face[f]].push_back(f);
            }
        }
        std::set<std::pair<int, int>> into;  // edge, body
        for (const std::vector<Found>& some : found) {
            for (const Found& it : some) {
                if (whose.face[it.face] >= 0) {
                    into.insert({it.edge, whose.face[it.face]});
                }
            }
        }
        std::vector<Found> next;
        for (const auto& [e, b] : into) {
            Bnd_Box box;
            BRepBndLib::Add(ds->EDataArray().ChangeValue(e).Geometry().GetCurve().Edge(), box);
            for (int f : of_body[b]) {
                if (face_box[f].IsVoid()) {
                    BRepBndLib::Add(ds->FDataArray().ChangeValue(f).Geometry().Surface().Face(), face_box[f]);
                }
                if (!face_box[f].IsOut(box)) {
                    next.push_back({f, e, {}});
                }
            }
        }
        // and a line where two bodies meet may be behind any face of either: it
        // begins or runs just where an outline of theirs passes as often as not (a
        // pipe that bends into another), and the hiding then took it for seen
        const gp_Trsf& to_view = ds->Projector().Transformation();
        std::vector<Bnd_Box> in_view(ds->NbFaces() + 1);
        for (size_t k = 0; k < met.size(); ++k) {
            const int e = line_number.Find(met[first[k]].edge);
            if (e == 0) {
                continue;
            }
            Bnd_Box line;
            BRepBndLib::Add(ds->EDataArray().ChangeValue(e).Geometry().GetCurve().Edge(), line);
            line = line.Transformed(to_view);
            // (what is before it is no nearer than its far end)
            line.Add(gp_Dir(0, 0, 1));
            for (const int b : met[k].body) {
                for (const int f : of_body[b]) {
                    if (in_view[f].IsVoid()) {
                        Bnd_Box of;
                        BRepBndLib::Add(ds->FDataArray().ChangeValue(f).Geometry().Surface().Face(), of);
                        in_view[f] = of.Transformed(to_view);
                    }
                    if (!in_view[f].IsOut(line)) {
                        next.push_back({f, e, {}});
                    }
                }
            }
        }
        found.push_back(std::move(next));
    }
    // and each line with the faces it lies on, which may turn over in front of
    // it: that the hiding never asks, but at the outline that says where
    std::vector<std::vector<Found>> own_ones(met.size());
    parallel(static_cast<int>(met.size()), cores, [&](int k) {
        const Met& m = met[k];
        const int e = line_number.Find(met[first[k]].edge);
        if (e == 0 || ds->EDataArray().ChangeValue(e).Vertical()) {
            return;
        }
        try {
            const TopoDS_Edge edge = ds->EDataArray().ChangeValue(e).Geometry().GetCurve().Edge();
            std::unique_ptr<Steps> mine;
            for (int side : {0, 1}) {
                const int* of = number.Seek(faces[m.body[side]](m.face[side]));
                // (a plane never turns over in front of its own line, but a copy
                // of it may be said to hide it)
                if (of == nullptr
                    || (first[k] == k
                        && ds->FDataArray().ChangeValue(*of).Geometry().Surface().GetType() == GeomAbs_Plane)) {
                    continue;
                }
                if (!mine) {
                    mine = std::make_unique<Steps>(edge);
                }
                Found it {*of, e, {}};
                HLRBRep_FaceIterator itf;
                for (itf.InitEdge(ds->FDataArray().ChangeValue(*of)); itf.MoreEdge(); itf.NextEdge()) {
                    if (!itf.Internal() && !itf.OutLine()) {
                        continue;
                    }
                    Steps outline(ds->EDataArray().ChangeValue(itf.Edge()).Geometry().GetCurve().Edge());
                    mine->meets(outline, 1e-2, it.at);
                }
                own_ones[k].push_back(std::move(it));
            }
        }
        catch (const Standard_Failure&) {
            // not told: as the hiding says
        }
    });
    // (two copies of a line may lie on one face: a third body's)
    std::set<std::pair<int, int>> lies;  // face, line
    for (std::vector<Found>& some : own_ones) {
        for (Found& it : some) {
            if (lies.insert({it.face, it.edge}).second) {
                whose.through[it.face].push_back({it.edge, std::move(it.at), true});
            }
        }
    }
    std::map<std::pair<int, int>, std::vector<double>> all;
    for (const std::vector<Found>& some : found) {
        for (const Found& it : some) {
            std::vector<double>& at = all[{it.face, it.edge}];
            at.insert(at.end(), it.at.begin(), it.at.end());
        }
    }
    for (auto& [of, at] : all) {
        // (an edge of the face itself lies on it)
        const occ::handle<HLRAlgo_WiresBlock>& wires = ds->FDataArray().ChangeValue(of.first).Wires();
        bool own = lies.count(of) != 0;
        for (int w = 1; w <= wires->NbWires() && !own; ++w) {
            for (int i = 1; i <= wires->Wire(w)->NbEdges() && !own; ++i) {
                own = wires->Wire(w)->Edge(i) == of.second;
            }
        }
        if (own) {
            continue;
        }
        whose.through[of.first].push_back({of.second, std::move(at), false});
    }
    // and where each passes the face's rim in the view: between those and where it
    // goes through, it is behind the face or it is not, all along
    const gp_XYZ toward = [&] {
        const gp_Lin line = ds->Projector().Shoot(0, 0);
        return line.Direction().XYZ();
    }();
    std::vector<int> asking;
    for (int f = 1; f <= ds->NbFaces(); ++f) {
        if (!whose.through[f].empty()) {
            asking.push_back(f);
        }
    }
    parallel(static_cast<int>(asking.size()), cores, [&](int k) {
        const int f = asking[k];
        std::vector<Steps> rim;
        try {
            HLRBRep_FaceIterator itf;
            for (itf.InitEdge(ds->FDataArray().ChangeValue(f)); itf.MoreEdge(); itf.NextEdge()) {
                if (!itf.IsoLine()) {
                    rim.emplace_back(ds->EDataArray().ChangeValue(itf.Edge()).Geometry().GetCurve().Edge(), toward);
                }
            }
        }
        catch (const Standard_Failure&) {
            // as far as it is told
        }
        for (auto& [e, at, on] : whose.through[f]) {
            try {
                Steps mine(ds->EDataArray().ChangeValue(e).Geometry().GetCurve().Edge(), toward);
                for (Steps& r : rim) {
                    if (!mine.box.IsOut(r.box)) {
                        mine.meets(r, 1e-3, at);
                    }
                }
            }
            catch (const Standard_Failure&) {
                // as far as it is told
            }
            std::sort(at.begin(), at.end());
        }
    });
}

// A face's own edges, its outline among them, in the view.
struct Rim {
    std::vector<std::pair<const HLRBRep_Curve*, std::pair<double, double>>> curves;

    Rim(const occ::handle<HLRBRep_Data>& ds, HLRBRep_FaceData& fd)
    {
        const occ::handle<HLRAlgo_WiresBlock>& wires = fd.Wires();
        for (int w = 1; w <= wires->NbWires(); ++w) {
            const occ::handle<HLRAlgo_EdgesBlock>& wire = wires->Wire(w);
            for (int i = 1; i <= wire->NbEdges(); ++i) {
                HLRBRep_EdgeData& ed = ds->EDataArray().ChangeValue(wire->Edge(i));
                double first, last;
                float tol_first, tol_last;
                ed.Status().Bounds(first, tol_first, last, tol_last);
                curves.push_back({&ed.ChangeGeometry(), {first, last}});
            }
        }
    }

    // whether the face's rim passes within `near_by` of the place in the view
    bool passes(const HLRAlgo_Projector& view, const gp_Pnt& p, double near_by) const
    {
        gp_Pnt2d at;
        view.Project(p, at);
        const auto off = [&](const HLRBRep_Curve& c, double u) {
            gp_Pnt2d q;
            view.Project(c.Value3D(u), q);
            return q.Distance(at);
        };
        for (const auto& [c, bounds] : curves) {
            const int n = std::min(400, 16 * pieces_of(c->GetCurve()));
            const double step = (bounds.second - bounds.first) / n;
            std::vector<double> d(n + 1);
            for (int k = 0; k <= n; ++k) {
                d[k] = off(*c, bounds.first + step * k);
                if (d[k] <= near_by) {
                    return true;
                }
            }
            for (int k = 0; k <= n; ++k) {
                if ((k > 0 && d[k - 1] < d[k]) || (k < n && d[k + 1] < d[k])) {
                    continue;
                }
                // the nearest there, by thirds
                double a = bounds.first + step * std::max(0, k - 1), b = bounds.first + step * std::min(n, k + 1);
                for (int i = 0; i < 60; ++i) {
                    const double x = a + (b - a) / 3, y = b - (b - a) / 3;
                    (off(*c, x) < off(*c, y) ? b : a) = off(*c, x) < off(*c, y) ? y : x;
                }
                if (off(*c, 0.5 * (a + b)) <= near_by) {
                    return true;
                }
            }
        }
        return false;
    }
};

// The model's face one of the hiding's is.
using FaceOf = std::function<TopoDS_Face(HLRBRep_FaceData&)>;

// Whether an edge is where it says over the stretches: on a face it is of,
// within its rim. An outline can be made where the part has none (off a hull's
// keel, in the air), and was drawn nowhere only since the hiding hid it whole.
bool is_there(const occ::handle<HLRBRep_Data>& ds,
              const FaceOf& face_of,
              int e,
              const std::vector<std::pair<double, double>>& stretches)
{
    const HLRBRep_Curve& c = ds->EDataArray().ChangeValue(e).ChangeGeometry();
    std::vector<gp_Pnt> places;
    for (const auto& [a, b] : stretches) {
        for (double k : {0.1, 0.5, 0.9}) {
            places.push_back(c.Value3D(a + (b - a) * k));
        }
    }
    for (int f = 1; f <= ds->NbFaces(); ++f) {
        HLRBRep_FaceData& fd = ds->FDataArray().ChangeValue(f);
        const occ::handle<HLRAlgo_WiresBlock>& wires = fd.Wires();
        bool of_it = false;
        for (int w = 1; w <= wires->NbWires() && !of_it; ++w) {
            for (int i = 1; i <= wires->Wire(w)->NbEdges() && !of_it; ++i) {
                of_it = wires->Wire(w)->Edge(i) == e;
            }
        }
        if (!of_it) {
            continue;
        }
        const TopoDS_Face face = face_of(fd);
        const double near_by = std::max(0.02, 2 * BRep_Tool::Tolerance(c.GetCurve().Edge()));
        const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(face);
        BRepTopAdaptor_FClass2d inside(face, Precision::PConfusion());
        if (std::all_of(places.begin(), places.end(), [&](const gp_Pnt& p) {
                const GeomAPI_ProjectPointOnSurf on(p, surface);
                if (on.NbPoints() < 1 || on.LowerDistance() > near_by) {
                    return false;
                }
                double u, v;
                on.LowerDistanceParameters(u, v);
                if (inside.Perform(gp_Pnt2d(u, v)) != TopAbs_OUT) {
                    return true;
                }
                // an edge of the rim, to its tolerance
                const BRepExtrema_DistShapeShape far(BRepBuilderAPI_MakeVertex(p).Vertex(), face);
                return far.IsDone() && far.Value() <= near_by;
            })) {
            return true;
        }
    }
    return false;
}

// What a face hides of an edge, of what the hiding `said` it does, told at
// places along the edge (`shown`: what comes to be seen past it). None where the
// hiding had it right, or where that is
// not sure: every place the edge comes out from behind the face must be one
// where it goes through the face or passes the face's rim in the view, or a ray
// missed the face. `own`: the edge is of the face's rim, which where it lies on
// the face is not behind it.
//
// Only ever less than the hiding said, but for an edge that goes `through` the
// face, of which all that is behind it is hidden: the line where the two bodies
// meet is drawn there in its place (`where_bodies_meet`). `through`: where it
// does, and where it passes the face's rim, in order.
std::optional<std::vector<std::pair<double, double>>> behind_face(const occ::handle<HLRBRep_Data>& ds,
                                                                  HLRBRep_EdgeData& ed,
                                                                  const Along& along,
                                                                  Before& face,
                                                                  std::unique_ptr<Rim>& rim,
                                                                  HLRBRep_FaceData& fd,
                                                                  bool own,
                                                                  bool meets,
                                                                  const std::vector<double>* through,
                                                                  const std::vector<HLRBRep_Data::Hidden>& said,
                                                                  std::vector<std::pair<double, double>>& shown)
{
    const HLRBRep_Curve& c = ed.ChangeGeometry();
    double first, last;
    float tol_first, tol_last;
    ed.Status().Bounds(first, tol_first, last, tol_last);
    // an edge of the face's own rim lies on it, as near as its tolerance says
    const double on = own ? std::max(1e-3, BRep_Tool::Tolerance(c.GetCurve().Edge())) : 1e-5;
    const auto behind = [&](const gp_Pnt& p) {
        const std::optional<bool> at_once = face.surely_hides(p);
        return at_once ? *at_once : face.hides(p, on).value_or(false);
    };
    // the two bodies are known to go through one another where an edge goes
    // `through`: how little it stands clear of the face there is no doubt
    const double clear = through ? 1e-3 : CLEAR;
    const auto told = [&](const gp_Pnt& p) {
        return own ? std::optional<bool>(behind(p)) : face.hides(p, clear);
    };
    const size_t n = along.at.size();
    std::vector<std::optional<bool>> state(n);
    std::vector<char> asked(n, 0), sure(n, 0);
    const auto ask = [&](size_t k) {
        if (!asked[k]) {
            asked[k] = 1;
            const gp_Pnt& p = along.at[k].second;
            const std::optional<bool> at_once = face.surely_hides(p);
            sure[k] = at_once.value_or(false);
            state[k] = at_once ? at_once : told(p);
        }
        return state[k];
    };
    if (!meets) {
        // a few places first, which tell nearly every one
        bool all = true;
        for (int i = 0; i < 6 && all; ++i) {
            all = ask((2 * i + 1) * n / 12).value_or(true);
        }
        if (all) {
            return std::nullopt;
        }
    }
    // whether the face is well before it somewhere in the stretch it is behind
    // it in: else it runs along the face, in and out of it by hairs, and came
    // out in dashes
    bool deep = true;
    // the stretches it is in front, or past the face
    std::vector<std::pair<double, double>> front;
    // of an edge that goes `through`, every stretch, and whether it is told: the
    // face well before it is, while a ray that found nothing may have missed, and
    // is believed where the edge is known to go through or past the face at one
    // end of it
    struct Stretch {
        double from, to;
        bool behind, told;
    };
    std::vector<Stretch> stretches;
    bool begun_told = false;
    double begun = first;
    std::optional<std::pair<double, bool>> was;
    double from = first;
    for (size_t k = 0; k < n; ++k) {
        const std::optional<bool> is = ask(k);
        if (!is) {
            continue;
        }
        const double u = along.at[k].first;
        if (!was && *is) {
            deep = false;
        }
        if (was && was->second != *is) {
            double a = was->first, b = u;
            // the one place between that it can change at, where that is known
            bool explained = false;
            if (through != nullptr) {
                const auto next = std::lower_bound(through->begin(), through->end(), a);
                const double room = 1e-6 * (last - first);
                if (next != through->end() && *next <= b
                    && *(std::upper_bound(next, through->end(), b) - 1) - *next <= room) {
                    a = b = *next;
                    explained = true;
                }
            }
            gp_Pnt pa = c.Value3D(a), pb = along.at[k].second;
            for (int i = 0; i < 40 && !explained && pa.Distance(pb) > 1e-4; ++i) {
                const double m = 0.5 * (a + b);
                const gp_Pnt pm = c.Value3D(m);
                const bool same = behind(pm) == was->second;
                (same ? a : b) = m;
                (same ? pa : pb) = pm;
            }
            if (!explained) {
                const std::vector<Before::Hit> hits = face.hits(pa);
                // (an edge of the face is on it everywhere: another sheet of it is
                // what the edge would go through)
                explained = std::count_if(hits.begin(), hits.end(), [&](const auto& h) {
                    return std::abs(h.clear) < std::max(1e-2, 2 * on) && face.inside(h);
                }) > (own && through != nullptr ? 1 : 0);
            }
            if (!explained) {
                if (!rim) {
                    rim = std::make_unique<Rim>(ds, fd);
                }
                explained = rim->passes(face.view, pa, 1e-2);
            }
            if (!explained && !through) {
                return std::nullopt;
            }
            stretches.push_back({begun, a, was->second, was->second ? deep : begun_told || explained});
            begun = b;
            begun_told = explained;
            if (*is) {
                front.emplace_back(from, a);
                deep = false;
            }
            else if (!deep && !through) {
                return std::nullopt;
            }
            else {
                from = b;
            }
        }
        if (*is && !deep) {
            deep = sure[k] || face.hides(along.at[k].second, clear).value_or(false);
        }
        was = {u, *is};
    }
    if (was) {
        stretches.push_back({begun, last, was->second, was->second ? deep : begun_told});
    }
    if (was && !was->second) {
        front.emplace_back(from, last);
    }
    else if (!deep && (!through || stretches.size() < 2)) {
        return std::nullopt;
    }
    // never behind it anywhere, though the hiding said so: it lies on it, or
    // next to its rim, and which is not told
    if (front.empty() && through) {
        // (an edge known to go into the body, or a line where two meet that its
        // own face turns over in front of)
        return std::vector<std::pair<double, double>> {{first, last}};
    }
    if (front.empty() || (front.size() == 1 && front[0].first == first && front[0].second == last)) {
        return std::nullopt;
    }
    std::vector<std::pair<double, double>> out;
    bool less = false;
    const double least = 1e-7 * (last - first);
    if (through) {
        const auto put = [&](double a, double b) {
            if (b <= a + least) {
                return;
            }
            // (from one stretch to the next is no more than the bisection's)
            if (!out.empty() && a - out.back().second <= std::max(least, 1e-6 * (last - first))) {
                out.back().second = b;
            }
            else {
                out.emplace_back(a, b);
            }
        };
        for (const Stretch& it : stretches) {
            if (it.told && it.behind) {
                put(it.from, it.to);
            }
            std::vector<std::pair<double, double>> were;
            for (const HLRBRep_Data::Hidden& h : said) {
                const double a = std::max(h.Whole ? first : h.Start, it.from), b = std::min(h.Whole ? last : h.End, it.to);
                if (b > a + least) {
                    were.emplace_back(a, b);
                }
            }
            std::sort(were.begin(), were.end());
            for (const auto& [a, b] : were) {
                if (!it.told) {
                    put(a, b);
                }
                else if (!it.behind) {
                    shown.emplace_back(a, b);
                }
            }
        }
        return out;
    }
    for (const HLRBRep_Data::Hidden& h : said) {
        double a = h.Whole ? first : h.Start;
        const double b = h.Whole ? last : h.End;
        for (const auto& [x, y] : front) {
            if (y <= a + least || x >= b - least) {
                continue;
            }
            less = true;
            shown.emplace_back(std::max(a, x), std::min(b, y));
            if (x > a + least) {
                out.emplace_back(a, x);
            }
            a = y;
        }
        if (b > a + least) {
            out.emplace_back(a, b);
        }
    }
    if (!less) {
        return std::nullopt;
    }
    return out;
}

// Puts right what face `fi` was just said to hide (the stretches `from` that
// many on) that it does not. OCCT's hiding tries an edge that crosses none of
// the face's own edges in the view at one point, and hides it from end to end:
// so a cushion pressed into a hull lost its outline where it stood clear of the
// hull, which it goes through, and so did a post that comes up
// from behind a bulwark, its crossing with the bulwark's edge missed, and an
// edge its own face turns over in front of.
void put_right(Share& sh, const Whose& whose, const FaceOf& face_of, int fi, size_t from)
{
    const occ::handle<HLRBRep_Data>& ds = sh.ds;
    using Hidden = HLRBRep_Data::Hidden;
    std::map<int, std::vector<Hidden>> now;
    for (size_t i = from; i < ds->AllHidden().size(); ++i) {
        const Hidden& h = ds->AllHidden()[i];
        if (h.Whole || whose.may_meet(h.Edge, fi)) {
            now[h.Edge].push_back(h);
        }
    }
    // the edges that go through it, whatever the hiding said of them
    std::map<int, const Whose::Through*> through;
    if (!whose.through.empty()) {
        for (const Whose::Through& it : whose.through[fi]) {
            if (now.count(it.edge) != 0 || !ds->EDataArray().ChangeValue(it.edge).Status().AllHidden()) {
                now[it.edge];
                through[it.edge] = &it;
            }
        }
    }
    if (now.empty()) {
        return;
    }
    HLRBRep_FaceData& fd = ds->FDataArray().ChangeValue(fi);
    Bnd_Box box;
    BRepBndLib::Add(fd.Geometry().Surface().Face(), box);
    std::set<int> own;
    const occ::handle<HLRAlgo_WiresBlock>& wires = fd.Wires();
    for (int w = 1; w <= wires->NbWires(); ++w) {
        for (int i = 1; i <= wires->Wire(w)->NbEdges(); ++i) {
            own.insert(wires->Wire(w)->Edge(i));
        }
    }
    std::unique_ptr<Before> face;
    std::unique_ptr<Rim> rim;
    for (const auto& [e, said] : now) {
        HLRBRep_EdgeData& ed = ds->EDataArray().ChangeValue(e);
        if (ed.Vertical()) {
            continue;
        }
        auto along = sh.along.find(e);
        if (along == sh.along.end()) {
            along = sh.along.emplace(e, Along(ed)).first;
        }
        const bool whole = std::any_of(said.begin(), said.end(), [](const auto& h) { return h.Whole; });
        const auto goes = through.find(e);
        const bool meets = goes != through.end() || (whose.may_meet(e, fi) && !along->second.box.IsOut(box));
        if (!whole && !meets) {
            continue;
        }
        std::optional<std::vector<std::pair<double, double>>> behind;
        std::vector<std::pair<double, double>> shown;
        try {
            if (!face) {
                face = std::make_unique<Before>(ds->Projector(), fd, face_of(fd));
            }
            std::optional<Along> closer;
            if (goes != through.end()) {
                // a place on either side of each it goes through at, and of each
                // the hiding found, however little of it is in the other body
                std::vector<double> cuts = goes->second->at;
                for (const Hidden& h : said) {
                    if (!h.Whole) {
                        cuts.insert(cuts.end(), {h.Start, h.End});
                    }
                }
                std::sort(cuts.begin(), cuts.end());
                closer = along->second;
                closer->between(ed, cuts);
            }
            behind = behind_face(
                ds,
                ed,
                closer ? *closer : along->second,
                *face,
                rim,
                fd,
                own.count(e) != 0 || (closer && goes->second->on),
                meets,
                closer ? &goes->second->at : nullptr,
                said,
                shown);
        }
        catch (const Standard_Failure&) {
            // not told: as the hiding said
        }
        if (!behind || (!shown.empty() && !is_there(ds, face_of, e, shown))) {
            continue;
        }
        sh.said_wrong.insert({e, fi});
        // each a thousandth of a millimetre longer than was found: where one face
        // takes over from the next there is no gap for a share to close or not
        double first, last;
        float tol_first, tol_last;
        ed.Status().Bounds(first, tol_first, last, tol_last);
        const auto slack = [&](double u) {
            const double pace = ed.ChangeGeometry().Curve().DN(u, 1).Magnitude();
            return pace > 1e-12 ? std::min(1e-3 / pace, 1e-3 * (last - first)) : 0.0;
        };
        for (const auto& [a, b] : *behind) {
            sh.mended.push_back({e, fi, std::max(first, a - slack(a)), std::min(last, b + slack(b)), 0, 0, false});
        }
        // its status again, from all this share hid of it
        HLRAlgo_EdgeStatus& status = ed.Status();
        status.ShowAll();
        const auto hide = [&, e = e](const Hidden& h) {
            if (h.Edge != e || status.AllHidden()) {
                return;
            }
            if (h.Whole) {
                status.HideAll();
            }
            else {
                status.Hide(h.Start, h.TolStart, h.End, h.TolEnd, false, false);
            }
        };
        for (const Hidden& h : ds->AllHidden()) {
            if (h.Edge == e && sh.said_wrong.count({e, h.Face}) == 0) {
                hide(h);
            }
        }
        for (const Hidden& h : sh.mended) {
            hide(h);
        }
    }
}

// One share's hiding (HideSelected(1, true) of OCCT 8, its own hiding of
// side faces doing nothing), the faces in the hiding's order (`order`):
// first the faces split among the shares, with this share's edges only
// (the others passed, all hidden for the while, and put back as they
// were), then the faces the plan gave it (`owner`, `deal`), every edge. An
// edge's hiding by a face reads only that face and the edge, so the parts
// all the shares hid together are the whole hiding's, whichever share hid
// which. Nothing a share does depends on when another does what, so a view
// is the same every time on a number of shares.
// Where the shares meet once their split faces are hidden: each waits
// asleep for the last (a share that hides nothing arrives without
// waiting). They waited spinning on a yield, which took a core each from
// the shares still hiding on a busy machine.
struct Meeting {
    std::mutex m;
    std::condition_variable cv;
    int arrived = 0;

    void arrive()
    {
        std::lock_guard<std::mutex> g(m);
        ++arrived;
        cv.notify_all();
    }

    void arrive_and_wait(int all)
    {
        std::unique_lock<std::mutex> g(m);
        ++arrived;
        if (arrived >= all) {
            cv.notify_all();
            return;
        }
        cv.wait(g, [&] { return arrived >= all; });
    }
};

void hide_share(Share& sh,
                const occ::handle<HLRTopoBRep_OutLiner>& outliner,
                const Faces& came,
                int share,
                int shares,
                const std::vector<Hides>& how,
                const std::vector<int>& order,
                const std::vector<int>& owner,
                std::vector<std::atomic<bool>>& gone,
                Meeting& split_done,
                const Whose& whose,
                const CancelFlag& cancel)
{
    const occ::handle<HLRBRep_Data>& ds = sh.ds;
    if (ds.IsNull()) {
        split_done.arrive();
        return;
    }
    NCollection_Array1<HLRBRep_EdgeData>& E = ds->EDataArray();
    NCollection_Array1<HLRBRep_FaceData>& F = ds->FDataArray();
    int ne = ds->NbEdges(), nf = ds->NbFaces();
    if (ne == 0 || nf == 0) {
        split_done.arrive();
        return;
    }
    ds->InitBoundSort(sh.box, 1, ne);
    HLRBRep_Hider cache(ds);
    const FaceOf face_of = [&](HLRBRep_FaceData& fd) {
        const TopoDS_Face& made = fd.Geometry().Surface().Face();
        const TopoDS_Shape of = came.Contains(made) ? TopoDS_Shape(made) : outliner->DataStructure().NewSOldS(made);
        return of.IsNull() ? made : TopoDS::Face(of.Oriented(TopAbs_FORWARD));
    };
    auto hide = [&](int fi) {
        HLRBRep_FaceData& fd = F.ChangeValue(fi);
        // stopped, it hides nothing more and still meets the others, who
        // would wait for it
        if (fd.Selected() && fd.Hiding() && !cancel.is_cancelled()) {
            tool_for(outliner, came, fd.Geometry().Surface().Face(), sh.tools);
            const size_t had = ds->AllHidden().size();
            cache.Hide(fi, sh.tools);
            put_right(sh, whose, face_of, fi, had);
        }
    };
    bool splits = false;
    for (int f = 1; f <= nf && !splits; f++) {
        splits = how[f] == Hides::Split;
    }
    if (splits) {
        std::vector<std::pair<bool, bool>> was(ne + 1);
        for (int e = 1; e <= ne; e++) {
            if ((e - 1) % shares != share) {
                HLRAlgo_EdgeStatus& st = E.ChangeValue(e).Status();
                was[e] = {st.AllHidden(), st.AllVisible()};
                st.HideAll();
            }
        }
        for (int f : order) {
            if (how[f] == Hides::Split) {
                hide(f);
            }
        }
        for (int e = 1; e <= ne; e++) {
            if ((e - 1) % shares != share) {
                HLRAlgo_EdgeStatus& st = E.ChangeValue(e).Status();
                st.AllHidden(was[e].first);
                st.AllVisible(was[e].second);
            }
        }
    }
    // what the split faces hid whole, told to every share once all have
    // hidden them: each says what it hid, they meet, each reads what all
    // said (an edge hidden whole is hidden in the whole hiding too, so a
    // share may pass it; most of a part's edges are hidden whole by its
    // biggest faces). Told only here: told after every face, as the shares
    // went, what a share passed depended on how far the others had got.
    // The split faces are hidden by every share before any hides a face
    // whole: the first faces dealt, the biggest, cost the most
    if (splits && shares > 1 && gone.size() == static_cast<size_t>(ne + 1)) {
        for (int e = 1; e <= ne; e++) {
            if (E.ChangeValue(e).Status().AllHidden()) {
                gone[e].store(true, std::memory_order_relaxed);
            }
        }
        split_done.arrive_and_wait(shares);
        for (int e = 1; e <= ne; e++) {
            HLRAlgo_EdgeStatus& st = E.ChangeValue(e).Status();
            if (!st.AllHidden() && gone[e].load(std::memory_order_relaxed)) {
                st.HideAll();
            }
        }
    }
    for (int f : order) {
        if (how[f] == Hides::Whole && owner[f] == share) {
            hide(f);
        }
    }
}
// What every share hid of edges `from` to `to`, on the first's: all that any
// face hides of an edge joined first, then taken off it. Taken off a face at a
// time, a stretch shorter than its tolerance was lost though the next face's
// hid on beside it, and which were lost hung on the order; and a share's
// status read back leaves out what is hidden at an edge's end where that is
// shorter than its tolerance, so which lines ended where hung on the share a
// face was dealt to. Joined, there is no order left.
void put_together(const occ::handle<HLRBRep_Data>& into, const std::vector<Share>& shares, int from, int to)
{
    using Hidden = HLRBRep_Data::Hidden;
    std::vector<const Hidden*> all;
    // edges whose every stretch was put right since: their status is not what
    // the hiding left it
    std::set<int> again;
    for (const Share& share : shares) {
        if (share.ds.IsNull()) {
            continue;
        }
        for (const Hidden& h : share.ds->AllHidden()) {
            if (h.Edge < from || h.Edge > to) {
                continue;
            }
            if (!share.said_wrong.empty() && share.said_wrong.count({h.Edge, h.Face}) != 0) {
                again.insert(h.Edge);
                continue;
            }
            all.push_back(&h);
        }
        for (const Hidden& h : share.mended) {
            if (h.Edge >= from && h.Edge <= to) {
                all.push_back(&h);
            }
        }
    }
    // by edge, all of it hidden first, then along it: two that say the same
    // are the same whichever comes first
    std::sort(all.begin(), all.end(), [](const Hidden* a, const Hidden* b) {
        return std::make_tuple(a->Edge, !a->Whole, a->Start, a->End, a->TolStart, a->TolEnd)
            < std::make_tuple(b->Edge, !b->Whole, b->Start, b->End, b->TolStart, b->TolEnd);
    });
    NCollection_Array1<HLRBRep_EdgeData>& E = into->EDataArray();
    for (int e : again) {
        E.ChangeValue(e).Status().ShowAll();
    }
    for (size_t i = 0; i < all.size();) {
        const int e = all[i]->Edge;
        HLRAlgo_EdgeStatus& status = E.ChangeValue(e).Status();
        // it was seen whole before any face hid some of it
        status.ShowAll();
        if (all[i]->Whole) {
            status.HideAll();
        }
        while (i < all.size() && all[i]->Edge == e) {
            Hidden h = *all[i++];
            for (; i < all.size() && all[i]->Edge == e && all[i]->Start <= h.End; ++i) {
                if (all[i]->End > h.End) {
                    h.End = all[i]->End;
                    h.TolEnd = all[i]->TolEnd;
                }
            }
            if (!status.AllHidden()) {
                status.Hide(h.Start, h.TolStart, h.End, h.TolEnd, false, false);
            }
        }
    }
}

// The cores worth a thread: on a Mac with performance and efficiency
// cores, the performance ones (a share on an efficiency core finishes last
// and the view waits for it); else every core.
int cores_worth()
{
#ifdef __APPLE__
    int n = 0;
    size_t len = sizeof(n);
    if (sysctlbyname("hw.perflevel0.logicalcpu", &n, &len, nullptr, 0) == 0 && n > 0) {
        return n;
    }
#endif
    return static_cast<int>(std::max(1u, std::thread::hardware_concurrency()));
}

// How many shares a projection's hiding is split into: one per core worth
// a thread where the model has edges enough to keep each busy
// (`CAD_HLR_THREADS` says another number, for measuring).
int shares_for(size_t edges)
{
    if (const char* v = std::getenv("CAD_HLR_THREADS")) {
        int n = std::atoi(v);
        if (n > 0) {
            return n;
        }
    }
    int busy = static_cast<int>(edges / 400);
    return std::max(1, std::min(cores_worth(), busy));
}

// Runs `work(i)` for each i in [0, n) on up to `threads` threads; the first
// failure is thrown again here, after all have ended.
template <typename F>
void parallel(int n, int threads, F&& work)
{
    if (n <= 0) {
        return;
    }
    threads = std::max(1, std::min(threads, n));
    if (threads == 1) {
        for (int i = 0; i < n; ++i) {
            work(i);
        }
        return;
    }
    std::atomic<int> next {0};
    std::mutex failed_at;
    std::string failure;
    std::vector<std::thread> pool;
    for (int t = 0; t < threads; ++t) {
        pool.emplace_back([&]() {
            for (int i = next++; i < n; i = next++) {
                try {
                    work(i);
                }
                catch (const Standard_Failure& e) {
                    std::lock_guard<std::mutex> g(failed_at);
                    if (failure.empty()) {
                        failure = std::string(e.ExceptionType()) + ": " + e.what();
                    }
                }
                catch (const std::exception& e) {
                    std::lock_guard<std::mutex> g(failed_at);
                    if (failure.empty()) {
                        failure = e.what();
                    }
                }
            }
        });
    }
    for (std::thread& t : pool) {
        t.join();
    }
    if (!failure.empty()) {
        throw Standard_Failure(failure.c_str());
    }
}

// From as many edges times faces, what is wholly behind something else is
// left out of the hiding first (`CAD_HLR_ALL` leaves nothing out, for
// measuring): a smaller model's hiding is over before it is worth looking (a
// watch movement of 100 parts comes to 30 million, its view a second; a boat
// to 160 million, a building of 100 to 4 thousand million).
constexpr double OCCLUDED_FROM = 1e8;

// The bodies every face of which is behind something else (by body).
std::vector<char> behind_whole(const Occluder& seen, const std::vector<TopoDS_Shape>& kept)
{
    std::vector<char> out(kept.size(), 0);
    for (size_t b = 0; b < kept.size(); ++b) {
        const std::vector<char>& faces = seen.faces()[b];
        out[b] = !kept[b].IsNull() && !faces.empty()
                 && std::all_of(faces.begin(), faces.end(), [](char f) { return f != 0; });
    }
    return out;
}

// Leaves out of every share's hiding what is wholly behind something else
// (`Occluder`): its edges are hidden whole, as the hiding
// would leave them, and its faces hide nothing, since what is behind one of
// them is behind what hides it.
void leave_out(const Occluder& seen,
               const std::vector<TopoDS_Shape>& kept,
               const occ::handle<HLRTopoBRep_OutLiner>& outliner,
               std::vector<Share>& share,
               double drawn,
               int cores)
{
    const occ::handle<HLRBRep_Data>& ds = share[0].ds;
    NCollection_Array1<HLRBRep_EdgeData>& E = ds->EDataArray();
    NCollection_Array1<HLRBRep_FaceData>& F = ds->FDataArray();
    const int ne = ds->NbEdges(), nf = ds->NbFaces();
    NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> behind;
    for (size_t b = 0; b < kept.size(); ++b) {
        if (kept[b].IsNull() || seen.faces()[b].empty()) {
            continue;
        }
        ShapeMap faces;
        TopExp::MapShapes(kept[b], TopAbs_FACE, faces);
        for (int i = 1; i <= faces.Extent(); ++i) {
            if (seen.faces()[b][i - 1]) {
                behind.Add(faces(i));
            }
        }
    }
    std::vector<char> face(nf + 1, 0), edge(ne + 1, 0);
    HLRTopoBRep_Data& tds = outliner->DataStructure();
    for (int f = 1; f <= nf; ++f) {
        const TopoDS_Shape& made = F.ChangeValue(f).Geometry().Surface().Face();
        face[f] = behind.Contains(made) || behind.Contains(tds.NewSOldS(made));
    }
    const int slices = std::min(cores * 8, std::max(1, ne / 50));
    parallel(slices, cores, [&](int i) {
        const int from = 1 + static_cast<int>(static_cast<long>(ne) * i / slices);
        const int to = static_cast<int>(static_cast<long>(ne) * (i + 1) / slices);
        for (int e = from; e <= to; ++e) {
            HLRBRep_EdgeData& ed = E.ChangeValue(e);
            if (ed.Vertical() || ed.Status().AllHidden()) {
                continue;
            }
            const BRepAdaptor_Curve& c = ed.ChangeGeometry().Curve();
            edge[e] = seen.hides_curve([&](double u) { return c.Value(u); },
                                       c.FirstParameter(),
                                       c.LastParameter(),
                                       pieces_of(c));
        }
    });
    for (Share& sh : share) {
        if (sh.ds.IsNull()) {
            continue;
        }
        for (int e = 1; e <= ne; ++e) {
            if (edge[e]) {
                sh.ds->EDataArray().ChangeValue(e).Status().HideAll();
            }
        }
        for (int f = 1; f <= nf; ++f) {
            if (face[f]) {
                sh.ds->FDataArray().ChangeValue(f).Hiding(false);
            }
        }
    }
    if (std::getenv("CAD_HLR_SAID") != nullptr) {
        std::fprintf(stderr,
                     "hlr: %ld of %d edges and %ld of %d faces are behind others, drawn in %.0f ms\n",
                     static_cast<long>(std::count(edge.begin(), edge.end(), 1)),
                     ne,
                     static_cast<long>(std::count(face.begin(), face.end(), 1)),
                     nf,
                     drawn);
    }
}

// Hides what the hiding left showing of an edge that is surely behind
// something: where bodies' faces lie on each other, or an edge along
// another, it slips, and drew a shaft through a hull.
void hide_missed(const Occluder& seen, const occ::handle<HLRBRep_Data>& ds, int cores)
{
    NCollection_Array1<HLRBRep_EdgeData>& E = ds->EDataArray();
    const int ne = ds->NbEdges();
    const int slices = std::min(cores * 8, std::max(1, ne / 50));
    parallel(slices, cores, [&](int i) {
        const int from = 1 + static_cast<int>(static_cast<long>(ne) * i / slices);
        const int to = static_cast<int>(static_cast<long>(ne) * (i + 1) / slices);
        for (int e = from; e <= to; ++e) {
            HLRBRep_EdgeData& ed = E.ChangeValue(e);
            if (ed.Vertical() || ed.Status().AllHidden()) {
                continue;
            }
            const BRepAdaptor_Curve& c = ed.ChangeGeometry().Curve();
            for (const auto& [u0, u1] : seen.hidden_of([&](double u) { return c.Value(u); },
                                                       c.FirstParameter(),
                                                       c.LastParameter(),
                                                       pieces_of(c))) {
                ed.Status().Hide(u0, 0, u1, 0, false, false);
            }
        }
    });
}

// Where a body lies against a section plane: wholly on the side kept,
// wholly on the side cut away, or across it.
enum class Side { Kept, Gone, Across };

Side side_of(const TopoDS_Shape& s, const gp_Pnt& origin, const gp_Dir& normal)
{
    Bnd_Box bb;
    BRepBndLib::Add(s, bb);
    if (bb.IsVoid()) {
        return Side::Kept;
    }
    double x0, y0, z0, x1, y1, z1;
    bb.Get(x0, y0, z0, x1, y1, z1);
    double lo = std::numeric_limits<double>::infinity(), hi = -lo;
    for (double x : {x0, x1}) {
        for (double y : {y0, y1}) {
            for (double z : {z0, z1}) {
                double d = gp_Vec(origin, gp_Pnt(x, y, z)).Dot(gp_Vec(normal));
                lo = std::min(lo, d);
                hi = std::max(hi, d);
            }
        }
    }
    // a box's margin past its geometry is safe: across only cuts it
    double tol = 1e-6;
    if (hi < -tol) {
        return Side::Kept;
    }
    if (lo > tol) {
        return Side::Gone;
    }
    return Side::Across;
}

}  // namespace

HlrResult hlr_project(const Shape& model,
                      std::array<double, 3> toward,
                      std::array<double, 3> right,
                      rust::Slice<const double> planes,
                      rust::Slice<const uint32_t> whole,
                      uint32_t threads,
                      double deflection,
                      uint32_t hidden_at_most,
                      const KeptMeshes& meshes,
                      const CancelFlag& cancel)
{
    HlrResult out;
    if (!(deflection > 0) || !std::isfinite(deflection)) {
        deflection = kDeflection;
    }
    gp_Dir z(toward[0], toward[1], toward[2]);
    Model m = model_of(model.shape, z);
    gp_Dir x(right[0], right[1], right[2]);
    gp_Ax2 frame;
    frame.SetLocation(gp_Pnt(0, 0, 0));
    frame.SetDirection(z);
    frame.SetXDirection(x);
    gp_Ax3 view(frame);
    gp_Vec vx(frame.XDirection()), vy(frame.YDirection());
    int cores = cores_worth();

    // a section: each body cut by its parents' planes, then its own; one
    // wholly on the side kept stays as it is, one wholly on the side cut
    // away goes, and those across are cut at once, but for those left
    // whole (`whole`), which stay as they are and make no region
    auto t0 = std::chrono::steady_clock::now();
    std::vector<TopoDS_Shape> kept = m.bodies;
    bool sectioned = planes.size() >= 6;
    if (sectioned) {
        size_t n = planes.size() / 6;
        std::vector<char> uncut(kept.size(), 0);
        for (uint32_t b : whole) {
            if (b < uncut.size()) {
                uncut[b] = 1;
            }
        }
        std::vector<rust::Vec<HlrRegion>> regions(kept.size());
        parallel(static_cast<int>(kept.size()), cores, [&](int i) {
            uint32_t b = static_cast<uint32_t>(i);
            if (cancel.is_cancelled()) {
                return;
            }
            for (size_t k = 0; k < n && !kept[b].IsNull(); ++k) {
                const double* p = planes.data() + 6 * k;
                gp_Pnt origin(p[0], p[1], p[2]);
                gp_Dir normal(p[3], p[4], p[5]);
                switch (side_of(kept[b], origin, normal)) {
                case Side::Kept:
                    break;
                case Side::Gone:
                    kept[b] = TopoDS_Shape();
                    m.face_by[b].Clear();
                    m.edge_by[b].Clear();
                    m.vertex_by[b].Clear();
                    break;
                case Side::Across:
                    if (!uncut[b]) {
                        kept[b] = cut_away(kept[b], b, origin, normal, x, m, cancel);
                    }
                    break;
                }
                if (k + 1 == n && !kept[b].IsNull() && !uncut[b]) {
                    regions_of(kept[b], b, origin, normal, view, deflection, regions[b]);
                }
            }
        });
        for (rust::Vec<HlrRegion>& r : regions) {
            for (HlrRegion& g : r) {
                out.regions.push_back(std::move(g));
            }
        }
    }
    stop_if_cancelled(cancel);
    m.merge();
    out.cut_ms = since(t0);

    // what is projected: solids, and the surface bodies' faces, without
    // loose edges (a STEP file's annotation curves)
    auto t1 = std::chrono::steady_clock::now();
    std::unique_ptr<Occluder> seen_first;
    std::vector<char> behind(kept.size(), 0);
    double drawn = 0;
    {
        double all_edges = 0, all_faces = 0;
        for (size_t b = 0; b < kept.size(); ++b) {
            if (!kept[b].IsNull()) {
                all_edges += m.edges[b].Extent();
                all_faces += m.faces[b].Extent();
            }
        }
        if (all_edges * all_faces >= OCCLUDED_FROM && std::getenv("CAD_HLR_ALL") == nullptr) {
            // a body the section cut is this view's alone
            std::vector<char> lasting(kept.size(), 0);
            for (size_t b = 0; b < kept.size(); ++b) {
                lasting[b] = !kept[b].IsNull() && kept[b].TShape() == m.bodies[b].TShape();
            }
            seen_first = std::make_unique<Occluder>(kept, lasting, frame, cores, meshes);
            behind = behind_whole(*seen_first, kept);
            drawn = since(t1);
            stop_if_cancelled(cancel);
        }
    }
    // A body wholly behind others hides nothing they do not and shows
    // nothing: it is kept out of the hiding, whose every share loads all it
    // is given. Its lines, all hidden, are read from data
    // of their own, or left out where there are more than the view would
    // take.
    TopoDS_Compound shown, unseen;
    BRep_Builder builder;
    builder.MakeCompound(shown);
    builder.MakeCompound(unseen);
    bool any = false, any_unseen = false;
    size_t edges = 0, edges_unseen = 0;
    for (size_t b = 0; b < kept.size(); ++b) {
        const TopoDS_Shape& k = kept[b];
        if (k.IsNull()) {
            continue;
        }
        if (behind[b]) {
            for (TopExp_Explorer ex(k, TopAbs_SOLID); ex.More(); ex.Next()) {
                builder.Add(unseen, ex.Current());
            }
            for (TopExp_Explorer ex(k, TopAbs_FACE, TopAbs_SOLID); ex.More(); ex.Next()) {
                builder.Add(unseen, ex.Current());
            }
            any_unseen = true;
            edges_unseen += static_cast<size_t>(m.edges[b].Extent());
            continue;
        }
        for (TopExp_Explorer ex(k, TopAbs_SOLID); ex.More(); ex.Next()) {
            builder.Add(shown, ex.Current());
            any = true;
        }
        for (TopExp_Explorer ex(k, TopAbs_FACE, TopAbs_SOLID); ex.More(); ex.Next()) {
            builder.Add(shown, ex.Current());
            any = true;
        }
        edges += static_cast<size_t>(m.edges[b].Extent());
    }
    if (!any) {
        out.empty = true;
        out.regions.clear();
        return out;
    }

    // the hiding, split into shares of the faces, each on a thread with
    // HLR's data of its own; what each hid merged into the first's, edges
    // in shares; then one walk of it
    out.hidden_left_out = edges_unseen > hidden_at_most;
    int shares = threads > 0 ? static_cast<int>(threads) : shares_for(edges);
    occ::handle<HLRTopoBRep_OutLiner> outliner = new HLRTopoBRep_OutLiner(shown);
    std::vector<Tools> tools(1);
    {
        std::lock_guard<std::mutex> g(contour_lock());
        outliner->Fill(HLRAlgo_Projector(frame), tools[0], 0);
    }
    // where the bodies go through one another
    std::vector<Met> met;
    std::vector<int> first_met;
    {
        std::vector<TopoDS_Shape> asked = kept;
        std::vector<char> lasting(kept.size(), 0);
        for (size_t b = 0; b < kept.size(); ++b) {
            if (behind[b]) {
                asked[b] = TopoDS_Shape();
            }
            lasting[b] = !kept[b].IsNull() && kept[b].TShape() == m.bodies[b].TShape();
        }
        MetSaid said;
        met = where_bodies_meet(asked, lasting, meshes.meets, cores, cancel, &said);
        stop_if_cancelled(cancel);
        first_met = first_of_same(met);
        put_on_faces(met, first_met, kept, outliner);
        if (std::getenv("CAD_HLR_SAID") != nullptr) {
            std::fprintf(stderr,
                         "hlr: %d pairs of bodies near, %d faces cross, %d lines, %d failed; meshed %.0f ms, "
                         "crossings %.0f ms, lines %.0f ms (the slowest %.0f ms)\n",
                         said.near,
                         said.crossing,
                         said.lines,
                         said.failed,
                         said.meshed_ms,
                         said.crossed_ms,
                         said.exact_ms,
                         said.slowest_ms);
        }
    }
    double outlined = since(t1);
    stop_if_cancelled(cancel);
    // the bodies wholly behind others, every edge of theirs hidden: on a
    // thread beside the hiding, of which nothing is needed
    occ::handle<HLRTopoBRep_OutLiner> outliner_unseen;
    Share all_hidden;
    std::exception_ptr unseen_failed;
    const auto build_unseen = [&] {
        try {
            occ::handle<HLRTopoBRep_OutLiner> filled = new HLRTopoBRep_OutLiner(unseen);
            {
                std::lock_guard<std::mutex> g(contour_lock());
                filled->Fill(HLRAlgo_Projector(frame), all_hidden.tools, 0);
            }
            outliner_unseen = filled;
            if (cancel.is_cancelled()) {
                return;
            }
            build_share(outliner_unseen, frame, all_hidden);
            if (!all_hidden.ds.IsNull()) {
                for (int e = 1; e <= all_hidden.ds->NbEdges(); e++) {
                    all_hidden.ds->EDataArray().ChangeValue(e).Status().HideAll();
                }
            }
        }
        catch (...) {
            unseen_failed = std::current_exception();
        }
    };
    std::thread unseen_beside;
    // joined whatever is thrown below
    struct Joined {
        std::thread& beside;
        ~Joined()
        {
            if (beside.joinable()) {
                beside.join();
            }
        }
    } joined {unseen_beside};
    if (any_unseen && !out.hidden_left_out && cores > 1) {
        unseen_beside = std::thread(build_unseen);
    }
    // each share's data built; the curved faces read on the first's; then
    // the hiding; what each share hid merged into the first's, edges in
    // slices
    auto tb = std::chrono::steady_clock::now();
    std::vector<Share> share(shares);
    share[0].tools = std::move(tools[0]);
    if (threads == 0 && shares < cores && std::getenv("CAD_HLR_THREADS") == nullptr) {
        // too few edges to keep every core busy by their count; their
        // hiding may cost enough still
        build_share(outliner, frame, share[0]);
        if (!share[0].ds.IsNull() && spanned_work(share[0].ds, WIDE_WORK) >= WIDE_WORK) {
            shares = cores;
            share.resize(shares);
            parallel(shares - 1, shares - 1, [&](int i) { copy_share(share[0], share[i + 1]); });
        }
        else {
            // too little hiding for more: the one share built does it all
            // (the others were never built, and merging them crashed)
            shares = 1;
            share.resize(1);
        }
    }
    else {
        build_share(outliner, frame, share[0]);
        parallel(shares - 1, shares - 1, [&](int i) { copy_share(share[0], share[i + 1]); });
    }
    out.update_ms = outlined + since(tb);
    out.shares = static_cast<uint32_t>(shares);
    occ::handle<HLRBRep_Data> ds = share[0].ds;
    // the intersections of several points the shares keep, kept in one: an
    // edge and a boundary edge two faces share, the faces dealt to two
    // shares, intersected once (OCCT 0016: the same result whichever share
    // makes it)
    for (int i = 1; i < shares && !ds.IsNull(); i++) {
        if (!share[i].ds.IsNull()) {
            share[i].ds->ShareKept(ds);
        }
    }
    if (!ds.IsNull() && seen_first) {
        leave_out(*seen_first, kept, outliner, share, drawn, cores);
        stop_if_cancelled(cancel);
    }
    if (!ds.IsNull()) {
        int nf = ds->NbFaces(), ne = ds->NbEdges();
        std::vector<Hides> how(nf + 1, Hides::Whole);
        long split = shares > 1 ? SPLIT_WORK : std::numeric_limits<long>::max();
        std::vector<long> cost(shares > 1 ? nf + 1 : 0, 0);
        int slices = std::min(cores, std::max(1, nf / 200));
        parallel(slices, slices, [&](int i) {
            int from = 1 + static_cast<int>(static_cast<long>(nf) * i / slices);
            int to = static_cast<int>(static_cast<long>(nf) * (i + 1) / slices);
            classify(ds, from, to, split, how, cost, seen_first != nullptr);
        });
        Whose whose = whose_is(ds, kept, outliner->DataStructure());
        const auto tm = std::chrono::steady_clock::now();
        going_through(ds, met, first_met, kept, outliner->DataStructure(), cores, whose);
        if (std::getenv("CAD_HLR_SAID") != nullptr) {
            std::fprintf(stderr, "hlr: edges that go through a face told in %.0f ms\n", since(tm));
        }
        // a face an edge goes through, or a line where bodies meet lies on, is
        // asked of it on however many shares, though it hides nothing else
        for (int f = 1; f <= nf; ++f) {
            if (how[f] == Hides::Nothing && !whose.through[f].empty()) {
                how[f] = Hides::Whole;
            }
        }
        std::vector<int> order = hiding_order(ds);
        std::vector<int> owner(nf + 1, 0);
        if (shares > 1) {
            std::vector<bool> live(shares);
            for (int i = 0; i < shares; i++) {
                live[i] = !share[i].ds.IsNull();
            }
            owner = deal(order, how, cost, live);
        }
        std::vector<std::atomic<bool>> gone(shares > 1 ? ne + 1 : 0);
        for (std::atomic<bool>& g : gone) {
            g.store(false, std::memory_order_relaxed);
        }
        Meeting split_done;
        Faces came;
        for (TopExp_Explorer ex(outliner->OriginalShape(), TopAbs_FACE); ex.More(); ex.Next()) {
            came.Add(ex.Current().Oriented(TopAbs_FORWARD));
        }
        // the outlines' tools are not the hiding's: a tool tells a point inside
        // its face at the tolerance it was first asked at, the outlines' wider
        // than the hiding's, and only the first share had them
        share[0].tools.Clear();
        for (const Share& sh : share) {
            if (!sh.ds.IsNull()) {
                sh.ds->KeepHidden();
            }
        }
        stop_if_cancelled(cancel);
        parallel(shares, shares, [&](int i) {
            auto th = std::chrono::steady_clock::now();
            hide_share(share[i], outliner, came, i, shares, how, order, owner, gone, split_done, whose, cancel);
            share[i].hid = since(th);
        });
        stop_if_cancelled(cancel);
        int ms = std::min(cores, std::max(1, ne / 2000));
        parallel(ms, ms, [&](int i) {
            int from = 1 + static_cast<int>(static_cast<long>(ne) * i / ms);
            int to = static_cast<int>(static_cast<long>(ne) * (i + 1) / ms);
            put_together(ds, share, from, to);
        });
        if (seen_first) {
            hide_missed(*seen_first, ds, cores);
        }
    }
    if (unseen_beside.joinable()) {
        unseen_beside.join();
    }
    else if (any_unseen && !out.hidden_left_out) {
        build_unseen();
    }
    if (unseen_failed) {
        std::rethrow_exception(unseen_failed);
    }
    stop_if_cancelled(cancel);
    out.hlr_ms = since(t1);

    auto t2 = std::chrono::steady_clock::now();
    Keys seen;
    if (!ds.IsNull()) {
        Walk walk(ds, outliner->DataStructure(), m, deflection);
        ds->Projector().Scaled(true);
        std::unique_ptr<Walk> walk_unseen;
        if (!all_hidden.ds.IsNull()) {
            walk_unseen = std::make_unique<Walk>(all_hidden.ds, outliner_unseen->DataStructure(), m, deflection);
            all_hidden.ds->Projector().Scaled(true);
        }
        // FreeCAD's kernel's order: sharp, smooth, sewn, outlines; each
        // visible, then hidden; and where bodies meet, which it never drew
        for (int typ : {5, 3, 4, 2, 7}) {
            for (bool visible : {true, false}) {
                walk.run(typ, visible, out.curves, seen);
                if (!visible && walk_unseen) {
                    walk_unseen->run(typ, visible, out.curves, seen);
                }
            }
        }
        ds->Projector().Scaled(false);
    }
    out.walk_ms = since(t2);

    // the model's vertices the kept shape still has, in the view, visible
    // where a visible piece ends on them (in 3D: a corner behind another
    // is hidden)
    auto t3 = std::chrono::steady_clock::now();
    std::set<std::pair<uint32_t, uint32_t>> left;
    if (sectioned) {
        for (SrcMap::Iterator it(m.vertex_src); it.More(); it.Next()) {
            left.insert({it.Value().body, it.Value().index});
        }
    }
    for (uint32_t b = 0; b < m.vertices.size(); ++b) {
        const ShapeMap& vs = m.vertices[b];
        for (int i = 1; i <= vs.Extent(); ++i) {
            if (sectioned && !left.count({b, static_cast<uint32_t>(i)})) {
                continue;
            }
            gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(vs(i)));
            HlrPoint pt;
            pt.at = {r7(gp_Vec(p.XYZ()).Dot(vx)), r7(gp_Vec(p.XYZ()).Dot(vy))};
            pt.visible = near(key_of(p), seen);
            pt.body = b;
            pt.index = static_cast<uint32_t>(i);
            out.points.push_back(pt);
        }
    }
    out.points_ms = since(t3);
    if (std::getenv("CAD_HLR_SAID") != nullptr) {
        std::fprintf(stderr,
                     "hlr: outlines %.0f ms, data %.0f ms on %d shares, hiding in all %.0f ms, read %.0f ms\n",
                     outlined,
                     out.update_ms - outlined,
                     shares,
                     out.hlr_ms,
                     out.walk_ms + out.points_ms);
        for (const Share& sh : share) {
            std::fprintf(stderr, "hlr: a share's data %.0f ms, its hiding %.0f ms\n", sh.built, sh.hid);
        }
    }
    return out;
}

// -- the geometry references give ---------------------------------------------

namespace {

void push3(rust::Vec<double>& v, const gp_XYZ& p)
{
    v.push_back(p.X());
    v.push_back(p.Y());
    v.push_back(p.Z());
}

ElementGeom geometry_of(const TopoDS_Shape& s)
{
    ElementGeom g;
    g.kind = 255;
    if (s.ShapeType() == TopAbs_VERTEX) {
        g.kind = 0;
        push3(g.data, BRep_Tool::Pnt(TopoDS::Vertex(s)).XYZ());
        return g;
    }
    if (s.ShapeType() == TopAbs_EDGE) {
        const TopoDS_Edge& e = TopoDS::Edge(s);
        if (BRep_Tool::Degenerated(e)) {
            g.kind = 0;
            push3(g.data, BRep_Tool::Pnt(TopExp::FirstVertex(e)).XYZ());
            return g;
        }
        BRepAdaptor_Curve a(e);
        double f = a.FirstParameter(), l = a.LastParameter();
        if (a.GetType() == GeomAbs_Line) {
            g.kind = 1;
            push3(g.data, a.Value(f).XYZ());
            push3(g.data, a.Value(l).XYZ());
            return g;
        }
        if (a.GetType() == GeomAbs_Circle) {
            gp_Circ c = a.Circle();
            g.kind = 2;
            push3(g.data, c.Location().XYZ());
            push3(g.data, c.Axis().Direction().XYZ());
            g.data.push_back(c.Radius());
            if (!BRep_Tool::IsClosed(e)) {
                push3(g.data, a.Value(f).XYZ());
                push3(g.data, a.Value(l).XYZ());
            }
            return g;
        }
        GCPnts_UniformDeflection d(a, kDeflection, f, l);
        g.kind = 3;
        if (d.IsDone()) {
            for (int i = 1; i <= d.NbPoints(); ++i) {
                push3(g.data, d.Value(i).XYZ());
            }
        }
        return g;
    }
    if (s.ShapeType() == TopAbs_FACE) {
        const TopoDS_Face& f = TopoDS::Face(s);
        GProp_GProps props;
        BRepGProp::SurfaceProperties(f, props);
        gp_Pnt centre = props.CentreOfMass();
        BRepAdaptor_Surface a(f, true);
        if (a.GetType() == GeomAbs_Plane) {
            // the normal at the middle of its parameters, as the face
            // faces (FreeCAD's Face.normalAt)
            double u0, u1, v0, v1;
            BRepTools::UVBounds(f, u0, u1, v0, v1);
            BRepGProp_Face gf(f);
            gp_Pnt p;
            gp_Vec n;
            gf.Normal((u0 + u1) / 2, (v0 + v1) / 2, p, n);
            if (n.Magnitude() > 1e-12) {
                n.Normalize();
            }
            g.kind = 4;
            push3(g.data, centre.XYZ());
            push3(g.data, n.XYZ());
            return g;
        }
        if (a.GetType() == GeomAbs_Cylinder) {
            gp_Cylinder c = a.Cylinder();
            gp_XYZ axis = c.Axis().Direction().XYZ();
            gp_XYZ base = c.Location().XYZ();
            // the point of the axis level with the face's centre
            gp_XYZ origin = base + axis * (centre.XYZ() - base).Dot(axis);
            g.kind = 5;
            push3(g.data, origin);
            push3(g.data, axis);
            g.data.push_back(c.Radius());
            return g;
        }
        g.kind = 6;
        push3(g.data, centre.XYZ());
        return g;
    }
    return g;
}

}  // namespace

rust::Vec<ElementGeom> element_geometry(const Shape& shape,
                                        rust::Slice<const uint8_t> kinds,
                                        rust::Slice<const uint32_t> indices)
{
    ShapeMap maps[3];
    TopExp::MapShapes(shape.shape, TopAbs_VERTEX, maps[0]);
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, maps[1]);
    TopExp::MapShapes(shape.shape, TopAbs_FACE, maps[2]);
    rust::Vec<ElementGeom> out;
    for (size_t i = 0; i < kinds.size() && i < indices.size(); ++i) {
        uint8_t k = kinds[i];
        uint32_t index = indices[i];
        if (k > 2 || index == 0 || static_cast<int>(index) > maps[k].Extent()) {
            ElementGeom none;
            none.kind = 255;
            out.push_back(std::move(none));
            continue;
        }
        out.push_back(geometry_of(maps[k](static_cast<int>(index))));
    }
    return out;
}

}  // namespace cad_occt
