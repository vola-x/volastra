// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A wing's sections (src/sections_ffi.rs): a body cut
// by planes across a span into wires, each wire's points, and what the
// engine reads off a body to place the planes. Ported from the kernel
// that ran on FreeCAD (handlers/evaluate.py, `_quick_cuts`, `_slice`,
// `_wire_points`, `_points`, `_mesh`, `_faces_across`, `_box`) over
// FreeCAD's Part, 26.3: TopoShape.cpp (section 1932, slice 1973,
// getBoundBox, getFaces 3668 and defaultAngularDeflection 225),
// CrossSection.cpp (slice 62, sliceSolid 133, sliceNonSolid 118,
// connectEdges 172, connectWires 207, fixWire 226, removeDuplicates 80),
// TopoShapeExpansion.cpp (makeElementWires 3154: ShapeAnalysis_FreeBounds
// with shared vertices), TopoShapeEdgePy.cpp (discretize: Angular,
// Curvature, Minimum, GCPnts_TangentialDeflection) and
// FCBRepAlgoAPI_BooleanOperation.cpp (setAutoFuzzy 74: the fuzzy value
// from the size of what takes part, booleans run in parallel and leave
// their arguments as they were).
#include "cad-occt/cpp/sections.h"

#include <algorithm>
#include <cmath>
#include <list>
#include <map>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepPrimAPI_MakeHalfSpace.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GCPnts_TangentialDeflection.hxx>
#include <NCollection_HSequence.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Poly_Triangulation.hxx>
#include <Precision.hxx>
#include <ShapeAnalysis_FreeBounds.hxx>
#include <ShapeFix_Wire.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax3.hxx>
#include <gp_Pln.hxx>
#include <gp_Pnt.hxx>
#include <gp_Vec.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
using Seq = NCollection_HSequence<TopoDS_Shape>;

gp_XYZ xyz(rust::Slice<const double> v)
{
    if (v.size() != 3) {
        throw Standard_Failure("cad-occt: a direction is three numbers");
    }
    return gp_XYZ(v[0], v[1], v[2]);
}

void box_of(const Bnd_Box& b, std::array<double, 6>& out)
{
    if (b.IsVoid()) {
        out.fill(0.0);
        return;
    }
    b.Get(out[0], out[1], out[2], out[3], out[4], out[5]);
}

// TopoShape::getBoundBox: OCCT's quick box, its gap taken off.
Bnd_Box loose_box(const TopoDS_Shape& s)
{
    Bnd_Box b;
    BRepBndLib::Add(s, b);
    b.SetGap(0.0);
    return b;
}

double diagonal(const Bnd_Box& b)
{
    return b.IsVoid() ? 0.0 : std::sqrt(b.SquareExtent());
}

// FCBRepAlgoAPIHelper::setAutoFuzzy with Part's BooleanFuzzy of 10 (as
// ops.cpp's `autoFuzzy`), which slice's section and cut set
// (FCBRepAlgoAPI_Section's and _Cut's constructors): of the body alone,
// the half-space and the plane being unbounded.
double fuzzy_of(const TopoDS_Shape& body)
{
    return 10.0 * diagonal(loose_box(body)) * Precision::Confusion();
}

// CrossSection::fixWire.
TopoDS_Wire fix_wire(const TopoDS_Wire& wire)
{
    ShapeFix_Wire fix;
    fix.SetPrecision(Precision::Confusion());
    fix.Load(wire);
    fix.FixReorder();
    fix.FixConnected();
    fix.FixClosed();
    return fix.Wire();
}

// CrossSection::connectEdges: each wire grown by MakeWire from the first
// edge left while an edge joins it.
void connect_edges(std::list<TopoDS_Edge> edges, std::vector<TopoDS_Wire>& wires)
{
    while (!edges.empty()) {
        BRepBuilderAPI_MakeWire make;
        make.Add(edges.front());
        edges.pop_front();
        TopoDS_Wire wire = make.Wire();
        bool found = true;
        while (found) {
            found = false;
            for (auto it = edges.begin(); it != edges.end(); ++it) {
                make.Add(*it);
                if (make.Error() != BRepBuilderAPI_DisconnectedWire) {
                    found = true;
                    edges.erase(it);
                    wire = make.Wire();
                    break;
                }
            }
        }
        wires.push_back(fix_wire(wire));
    }
}

// CrossSection::sliceNonSolid: the plane's section of a shell or a face,
// its edges joined.
void slice_non_solid(const TopoDS_Shape& shape, const gp_Pln& plane, std::vector<TopoDS_Wire>& wires)
{
    BRepAlgoAPI_Section cs(shape, plane, false);
    cs.SetFuzzyValue(fuzzy_of(shape));
    cs.SetRunParallel(true);
    // the part's own shape: OCCT may not write into it
    cs.SetNonDestructive(true);
    cs.Build();
    if (!cs.IsDone()) {
        return;
    }
    std::list<TopoDS_Edge> edges;
    for (TopExp_Explorer xp(cs.Shape(), TopAbs_EDGE); xp.More(); xp.Next()) {
        edges.push_back(TopoDS::Edge(xp.Current()));
    }
    connect_edges(edges, wires);
}

// CrossSection::sliceSolid: the solid cut by the half-space beyond the
// plane, and the wires of the faces left lying in the plane.
void slice_solid(
    const TopoDS_Shape& solid,
    const gp_Pln& plane,
    const gp_XYZ& normal,
    double d,
    std::vector<TopoDS_Wire>& wires
)
{
    TopoDS_Face face = BRepBuilderAPI_MakeFace(plane).Face();
    // a point off the plane, as FreeCAD picks it (#0001228)
    gp_Pnt ref(normal * (d + 1.0));
    TopoDS_Solid half = BRepPrimAPI_MakeHalfSpace(face, ref).Solid();
    BRepAlgoAPI_Cut cut;
    NCollection_List<TopoDS_Shape> args, tools;
    args.Append(solid);
    tools.Append(half);
    cut.SetArguments(args);
    cut.SetTools(tools);
    cut.SetFuzzyValue(fuzzy_of(solid));
    cut.SetRunParallel(true);
    cut.SetNonDestructive(true);
    cut.Build();
    if (!cut.IsDone()) {
        return;
    }
    const double fuzzy = cut.FuzzyValue();
    ShapeMap faces;
    TopExp::MapShapes(cut.Shape(), TopAbs_FACE, faces);
    for (int i = 1; i <= faces.Extent(); ++i) {
        const TopoDS_Face& f = TopoDS::Face(faces(i));
        BRepAdaptor_Surface adapt(f);
        if (adapt.GetType() != GeomAbs_Plane) {
            continue;
        }
        gp_Pln on = adapt.Plane();
        const double tol = BRep_Tool::Tolerance(f) + fuzzy;
        if (!on.Axis().IsParallel(plane.Axis(), Precision::Confusion())
            || on.Distance(plane.Location()) >= tol) {
            continue;
        }
        // CrossSection::connectWires
        occ::handle<Seq> in = new Seq();
        ShapeMap ws;
        TopExp::MapShapes(f, TopAbs_WIRE, ws);
        for (int j = 1; j <= ws.Extent(); ++j) {
            in->Append(ws(j));
        }
        occ::handle<Seq> sorted =
            ShapeAnalysis_FreeBounds::ConnectWiresToWires(in, Precision::Confusion(), false);
        for (int j = 1; !sorted.IsNull() && j <= sorted->Length(); ++j) {
            wires.push_back(fix_wire(TopoDS::Wire(sorted->Value(j))));
        }
    }
}

// CrossSection::removeDuplicates: wires of the same edges once.
std::vector<TopoDS_Wire> without_duplicates(const std::vector<TopoDS_Wire>& wires)
{
    std::vector<TopoDS_Wire> out;
    std::vector<ShapeMap> kept;
    for (const TopoDS_Wire& w : wires) {
        ShapeMap edges;
        TopExp::MapShapes(w, TopAbs_EDGE, edges);
        bool seen = std::any_of(kept.begin(), kept.end(), [&](const ShapeMap& other) {
            if (other.Extent() != edges.Extent()) {
                return false;
            }
            for (int i = 1; i <= edges.Extent(); ++i) {
                if (!edges(i).IsSame(other(i))) {
                    return false;
                }
            }
            return true;
        });
        if (!seen) {
            out.push_back(w);
            kept.push_back(edges);
        }
    }
    return out;
}

// Edges joined into wires where they share vertices: Shape.makeWires
// (makeElementWires' ShapeAnalysis_FreeBounds).
std::vector<TopoDS_Wire> joined(const std::vector<TopoDS_Shape>& edges)
{
    occ::handle<Seq> in = new Seq();
    for (const TopoDS_Shape& e : edges) {
        in->Append(e);
    }
    std::vector<TopoDS_Wire> out;
    occ::handle<Seq> wires = ShapeAnalysis_FreeBounds::ConnectEdgesToWires(in, Precision::Confusion(), true);
    for (int i = 1; !wires.IsNull() && i <= wires->Length(); ++i) {
        out.push_back(TopoDS::Wire(wires->Value(i)));
    }
    return out;
}

// The kernel's `_slice`: Shape.slice (CrossSection::slice: each solid by
// sliceSolid, each shell and face outside a solid by sliceNonSolid), its
// wires joined again where they came apart.
std::vector<TopoDS_Wire> slice(const TopoDS_Shape& shape, const gp_XYZ& normal, double d)
{
    gp_Pln plane(normal.X(), normal.Y(), normal.Z(), -d);
    std::vector<TopoDS_Wire> wires;
    try {
        TopExp_Explorer xp;
        for (xp.Init(shape, TopAbs_SOLID); xp.More(); xp.Next()) {
            slice_solid(xp.Current(), plane, normal, d, wires);
        }
        for (xp.Init(shape, TopAbs_SHELL, TopAbs_SOLID); xp.More(); xp.Next()) {
            slice_non_solid(xp.Current(), plane, wires);
        }
        for (xp.Init(shape, TopAbs_FACE, TopAbs_SHELL); xp.More(); xp.Next()) {
            slice_non_solid(xp.Current(), plane, wires);
        }
    }
    catch (const Standard_Failure&) {
        // nothing there
        return {};
    }
    wires = without_duplicates(wires);
    bool open = std::any_of(wires.begin(), wires.end(), [](const TopoDS_Wire& w) {
        return !BRep_Tool::IsClosed(w);
    });
    if (open) {
        std::vector<TopoDS_Shape> edges;
        for (const TopoDS_Wire& w : wires) {
            for (TopExp_Explorer xp(w, TopAbs_EDGE); xp.More(); xp.Next()) {
                edges.push_back(xp.Current());
            }
        }
        std::vector<TopoDS_Wire> again;
        for (const TopoDS_Wire& w : joined(edges)) {
            again.push_back(fix_wire(w));
        }
        wires = again;
    }
    return wires;
}

// The kernel's `_quick_cuts`: the solids' section by faces in all the
// planes at once (bigger than the solids), each plane's edges joined. A
// plane whose wires do not all close is left out (sliced instead).
std::map<size_t, std::vector<TopoDS_Wire>> quick_cuts(
    const TopoDS_Shape& shape,
    const gp_XYZ& span,
    const gp_XYZ& e1,
    const gp_XYZ& e2,
    const std::vector<std::pair<size_t, double>>& ats
)
{
    std::map<size_t, std::vector<TopoDS_Wire>> out;
    std::vector<TopoDS_Shape> solids;
    for (TopExp_Explorer xp(shape, TopAbs_SOLID); xp.More(); xp.Next()) {
        solids.push_back(xp.Current());
    }
    if (ats.empty() || solids.empty()) {
        return out;
    }
    TopoDS_Shape body = solids[0];
    if (solids.size() > 1) {
        TopoDS_Compound c;
        BRep_Builder b;
        b.MakeCompound(c);
        for (const TopoDS_Shape& s : solids) {
            b.Add(c, s);
        }
        body = c;
    }
    Bnd_Box box = loose_box(body);
    if (box.IsVoid()) {
        return out;
    }
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    double u0 = 1e300, u1 = -1e300, w0 = 1e300, w1 = -1e300;
    for (double x : {x0, x1}) {
        for (double y : {y0, y1}) {
            for (double z : {z0, z1}) {
                gp_XYZ p(x, y, z);
                u0 = std::min(u0, p.Dot(e1));
                u1 = std::max(u1, p.Dot(e1));
                w0 = std::min(w0, p.Dot(e2));
                w1 = std::max(w1, p.Dot(e2));
            }
        }
    }
    const double m = 0.1 * std::max(u1 - u0, w1 - w0) + 1.0;
    u0 -= m;
    u1 += m;
    w0 -= m;
    w1 += m;
    // planes closer than this are one
    const double same = 1e-6 * std::max(diagonal(box), 1.0);
    std::vector<std::pair<size_t, double>> sorted = ats;
    std::sort(sorted.begin(), sorted.end(), [](const auto& a, const auto& b) {
        return a.second < b.second;
    });
    std::vector<double> planes;
    std::vector<std::pair<size_t, size_t>> plane_of;  // (station, plane)
    for (const auto& [i, at] : sorted) {
        if (planes.empty() || at - planes.back() > same) {
            planes.push_back(at);
        }
        plane_of.emplace_back(i, planes.size() - 1);
    }
    TopoDS_Compound faces;
    BRep_Builder builder;
    builder.MakeCompound(faces);
    for (double at : planes) {
        gp_XYZ o = span * at;
        auto point = [&](double u, double w) { return gp_Pnt(o + e1 * u + e2 * w); };
        BRepBuilderAPI_MakePolygon poly(point(u0, w0), point(u1, w0), point(u1, w1), point(u0, w1), true);
        builder.Add(faces, BRepBuilderAPI_MakeFace(poly.Wire(), true).Face());
    }
    TopoDS_Shape cut;
    try {
        // no fuzzy value: Shape.section with no tolerance sets none
        // (makeElementBoolean sets one only for a tolerance given)
        BRepAlgoAPI_Section section(body, faces, false);
        section.SetRunParallel(true);
        section.SetNonDestructive(true);
        section.Build();
        if (!section.IsDone()) {
            return out;
        }
        cut = section.Shape();
    }
    catch (const Standard_Failure&) {
        // OCCT refused: every plane sliced
        return out;
    }
    std::vector<std::vector<TopoDS_Shape>> edges(planes.size());
    ShapeMap all;
    TopExp::MapShapes(cut, TopAbs_EDGE, all);
    for (int i = 1; i <= all.Extent(); ++i) {
        const TopoDS_Edge& e = TopoDS::Edge(all(i));
        ShapeMap vs;
        TopExp::MapShapes(e, TopAbs_VERTEX, vs);
        gp_Pnt p;
        if (vs.Extent() > 0) {
            p = BRep_Tool::Pnt(TopoDS::Vertex(vs(1)));
        }
        else {
            BRepAdaptor_Curve c(e);
            p = c.Value(c.FirstParameter());
        }
        const double k = p.XYZ().Dot(span);
        auto it = std::lower_bound(planes.begin(), planes.end(), k);
        size_t j = static_cast<size_t>(it - planes.begin());
        size_t near = j;
        if (j == planes.size() || (j > 0 && std::abs(planes[j - 1] - k) <= std::abs(planes[j] - k))) {
            near = j - 1;
        }
        edges[near].push_back(e);
    }
    std::map<size_t, std::vector<TopoDS_Wire>> wires;
    for (size_t j = 0; j < planes.size(); ++j) {
        if (edges[j].empty()) {
            wires[j] = {};
            continue;
        }
        std::vector<TopoDS_Wire> ws;
        try {
            ws = joined(edges[j]);
        }
        catch (const Standard_Failure&) {
            continue;
        }
        bool closed = !ws.empty() && std::all_of(ws.begin(), ws.end(), [](const TopoDS_Wire& w) {
            return BRep_Tool::IsClosed(w);
        });
        if (closed) {
            wires[j] = ws;
        }
    }
    for (const auto& [i, j] : plane_of) {
        auto it = wires.find(j);
        if (it != wires.end()) {
            out[i] = it->second;
        }
    }
    return out;
}

// The kernel's `_wire_points`: each edge by sag and turn
// (GCPnts_TangentialDeflection, at least two points), in the wire's order
// and way round, so the wire's corners are points.
std::vector<gp_Pnt> wire_points(const TopoDS_Wire& wire, double sag, double turn)
{
    std::vector<gp_Pnt> pts;
    for (BRepTools_WireExplorer xp(wire); xp.More(); xp.Next()) {
        const TopoDS_Edge& e = xp.Current();
        if (BRep_Tool::Degenerated(e)) {
            continue;
        }
        BRepAdaptor_Curve adapt(e);
        if (!(GCPnts_AbscissaPoint::Length(adapt) > 0.0)) {
            continue;
        }
        GCPnts_TangentialDeflection d(adapt, adapt.FirstParameter(), adapt.LastParameter(), turn, sag, 2);
        std::vector<gp_Pnt> q;
        for (int i = 1; i <= d.NbPoints(); ++i) {
            q.push_back(d.Value(i));
        }
        if (xp.Orientation() == TopAbs_REVERSED) {
            std::reverse(q.begin(), q.end());
        }
        size_t from = 0;
        if (!pts.empty() && !q.empty() && q[0].Distance(pts.back()) < 1e-7) {
            from = 1;
        }
        pts.insert(pts.end(), q.begin() + static_cast<long>(from), q.end());
    }
    return pts;
}

}  // namespace

SectionFacts section_facts(const Shape& shape)
{
    const TopoDS_Shape& s = shape.shape;
    SectionFacts out;
    out.solids = 0;
    {
        // the kernel's `_box`: the geometry's tight box, else the quick one
        Bnd_Box tight;
        try {
            BRepBndLib::AddOptimal(s, tight, false, false);
        }
        catch (const Standard_Failure&) {
            tight = loose_box(s);
        }
        std::array<double, 6> b;
        box_of(tight, b);
        std::copy(b.begin(), b.end(), out.tight.begin());
        box_of(loose_box(s), b);
        std::copy(b.begin(), b.end(), out.loose.begin());
    }
    ShapeMap vertices;
    TopExp::MapShapes(s, TopAbs_VERTEX, vertices);
    for (int i = 1; i <= vertices.Extent(); ++i) {
        gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(vertices(i)));
        out.vertices.push_back(p.X());
        out.vertices.push_back(p.Y());
        out.vertices.push_back(p.Z());
    }
    // its plane faces, for the kernel's `_faces_across`
    ShapeMap faces;
    TopExp::MapShapes(s, TopAbs_FACE, faces);
    for (int i = 1; i <= faces.Extent(); ++i) {
        BRepAdaptor_Surface adapt(TopoDS::Face(faces(i)));
        if (adapt.GetType() != GeomAbs_Plane) {
            continue;
        }
        gp_Pln p = adapt.Plane();
        const gp_XYZ o = p.Location().XYZ();
        const gp_XYZ n = p.Axis().Direction().XYZ();
        for (double v : {o.X(), o.Y(), o.Z(), n.X(), n.Y(), n.Z()}) {
            out.planes.push_back(v);
        }
    }
    for (TopExp_Explorer xp(s, TopAbs_SOLID); xp.More(); xp.Next()) {
        ++out.solids;
    }
    return out;
}

SectionMesh section_mesh(const Shape& shape, double deflection)
{
    // a copy's (`shape.copy(True, False).tessellate`): the part's own
    // triangulation is left as it is
    TopoDS_Shape copy = BRepBuilderAPI_Copy(shape.shape, true, false).Shape();
    BRepMesh_IncrementalMesh mesh(copy, deflection, false, std::min(0.1, deflection * 5.0 + 0.005), true);
    SectionMesh out;
    for (TopExp_Explorer xp(copy, TopAbs_FACE); xp.More(); xp.Next()) {
        const TopoDS_Face& f = TopoDS::Face(xp.Current());
        TopLoc_Location loc;
        occ::handle<Poly_Triangulation> tri = BRep_Tool::Triangulation(f, loc);
        if (tri.IsNull()) {
            continue;
        }
        const uint32_t base = static_cast<uint32_t>(out.nodes.size() / 3);
        const gp_Trsf t = loc.Transformation();
        for (int i = 1; i <= tri->NbNodes(); ++i) {
            gp_Pnt p = tri->Node(i).Transformed(t);
            out.nodes.push_back(p.X());
            out.nodes.push_back(p.Y());
            out.nodes.push_back(p.Z());
        }
        const bool reversed = f.Orientation() == TopAbs_REVERSED;
        for (int i = 1; i <= tri->NbTriangles(); ++i) {
            int a, b, c;
            tri->Triangle(i).Get(a, b, c);
            if (reversed) {
                std::swap(b, c);
            }
            out.triangles.push_back(base + static_cast<uint32_t>(a - 1));
            out.triangles.push_back(base + static_cast<uint32_t>(b - 1));
            out.triangles.push_back(base + static_cast<uint32_t>(c - 1));
        }
    }
    return out;
}

rust::Vec<SectionOutline> section_cuts(
    const Shape& shape,
    rust::Slice<const double> span,
    rust::Slice<const double> e1,
    rust::Slice<const double> e2,
    rust::Slice<const double> ats,
    rust::Slice<const uint8_t> sliced,
    double share,
    double turn
)
{
    const TopoDS_Shape& s = shape.shape;
    const gp_XYZ n = xyz(span);
    std::vector<std::pair<size_t, double>> quick;
    for (size_t i = 0; i < ats.size(); ++i) {
        if (i >= sliced.size() || sliced[i] == 0) {
            quick.emplace_back(i, ats[i]);
        }
    }
    std::map<size_t, std::vector<TopoDS_Wire>> cut = quick_cuts(s, n, xyz(e1), xyz(e2), quick);
    rust::Vec<SectionOutline> out;
    for (size_t i = 0; i < ats.size(); ++i) {
        auto it = cut.find(i);
        std::vector<TopoDS_Wire> wires = it != cut.end() ? it->second : slice(s, n, ats[i]);
        // the kernel's `_points`
        for (const TopoDS_Wire& w : wires) {
            const double size = diagonal(loose_box(w));
            if (!(size > 0.0)) {
                continue;
            }
            const double sag = std::max(1e-4, share * size);
            std::vector<gp_Pnt> pts = wire_points(w, sag, turn);
            const bool closed = BRep_Tool::IsClosed(w);
            if (closed && pts.size() > 1 && pts.front().Distance(pts.back()) < 1e-7) {
                pts.pop_back();
            }
            SectionOutline o;
            o.station = static_cast<uint32_t>(i);
            o.closed = closed;
            for (const gp_Pnt& p : pts) {
                o.points.push_back(p.X());
                o.points.push_back(p.Y());
                o.points.push_back(p.Z());
            }
            out.push_back(std::move(o));
        }
    }
    return out;
}

}  // namespace cad_occt
