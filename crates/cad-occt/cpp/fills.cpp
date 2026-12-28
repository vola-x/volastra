// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The surface tools from curves, each OCCT's call sequence as FreeCAD or
// the app's kernel makes it, with its history for naming
// (src/fills_ffi.rs). FreeCAD's sources, 26.3 with the app's patches:
// src/Mod/Surface/App/FeatureSections.cpp (Sections::execute 53),
// FeatureGeomFillSurface.cpp (getWire 205, createFace 263,
// createBezierSurface 293, createBSplineSurface 339), FeatureFilling.cpp
// (addConstraints 165, execute 331), FeatureSewing.cpp (execute 66),
// CurveMapper.h; src/Mod/Part/App/TopoShapeExpansion.cpp (makeElementSolid
// 3999), AppPartPy.cpp (sort_Edges 195, sortEdges2 2767), Tools.cpp
// (getNormal 786), TopoShape.cpp (fix 3447), Geom2d/Curve2dPyImp.cpp
// (create3dCurve 119). And the app's kernel's own, ported: features.Halves
// (a closed curve in two), features.Solid (a knit's solid),
// features.projected (a curve where two sketches cross) and velarium.py
// (Velar's boundary sampled for Velarium, and the face made on its
// surface).
//
// Inputs are the children of a compound (each child one input: one picked
// edge, a sketch's wires, a body), so each link names the input it comes
// from. What OCCT writes into (a face fixed on a Velar's edges, GeomFill's
// healed wire) works on copies; what it only reads (the filling, the
// sewing, the sections) on the inputs as they are, as FreeCAD gives them.
#include <iomanip>
#include <sstream>
#include "cad-occt/src/fills_ffi.rs.h"
#include "cad-occt/cpp/said.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <exception>
#include <set>
#include <list>
#include <memory>
#include <string>
#include <optional>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepFill_Filling.hxx>
#include <BRepGProp.hxx>
#include <BRepLProp_CLProps.hxx>
#include <BRepLProp_SLProps.hxx>
#include <BRepLib.hxx>
#include <BRepLib_FindSurface.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepTools_History.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <CSLib.hxx>
#include <GCE2d_MakeSegment.hxx>
#include <BSplCLib.hxx>
#include <CPnts_AbscissaPoint.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GCPnts_UniformAbscissa.hxx>
#include <GProp_GProps.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_Curve.hxx>
#include <Geom2d_Line.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <GeomAPI_IntSS.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomConvert.hxx>
#include <GeomConvert_CompCurveToBSplineCurve.hxx>
#include <GeomFill_BSplineCurves.hxx>
#include <GeomFill_BezierCurves.hxx>
#include <GeomFill_FillingStyle.hxx>
#include <GeomFill_NSections.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_BezierSurface.hxx>
#include <Geom_BoundedSurface.hxx>
#include <Geom_Conic.hxx>
#include <Geom_Curve.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_Surface.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_Array2.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_HSequence.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <NCollection_Map.hxx>
#include <NCollection_Sequence.hxx>
#include <OSD_Parallel.hxx>
#include <Precision.hxx>
#include <ShapeAnalysis_Edge.hxx>
#include <ShapeAnalysis_FreeBounds.hxx>
#include <ShapeAnalysis_Surface.hxx>
#include <ShapeConstruct_Curve.hxx>
#include <ShapeExtend_WireData.hxx>
#include <ShapeFix_Face.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeFix_Wire.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <Standard_ConstructionError.hxx>
#include <StdFail_NotDone.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Trsf.hxx>
#include <gp_Vec.hxx>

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

// A compound's children, in order (each one input); anything else is
// one input itself.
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

TopoDS_Shape compoundOf(const std::vector<TopoDS_Shape>& parts)
{
    BRep_Builder b;
    TopoDS_Compound c;
    b.MakeCompound(c);
    for (const TopoDS_Shape& p : parts) {
        if (!p.IsNull()) {
            b.Add(c, p);
        }
    }
    return c;
}

// One edge of the inputs: which input, its index among that input's
// edges.
struct InEdge {
    TopoDS_Edge edge;
    uint32_t input;
    int index;
};

// The inputs' edges in order: each input's in its map order.
std::vector<InEdge> edgesOf(const std::vector<TopoDS_Shape>& inputs, uint32_t first = 0)
{
    std::vector<InEdge> out;
    for (size_t k = 0; k < inputs.size(); ++k) {
        ShapeMap m;
        TopExp::MapShapes(inputs[k], TopAbs_EDGE, m);
        for (int i = 1; i <= m.Extent(); ++i) {
            out.push_back({TopoDS::Edge(m(i)), static_cast<uint32_t>(first + k), i});
        }
    }
    return out;
}

gp_Pnt middleOf(const TopoDS_Edge& e)
{
    BRepAdaptor_Curve c(e);
    return c.Value(0.5 * (c.FirstParameter() + c.LastParameter()));
}

double distanceTo(const TopoDS_Shape& s, const gp_Pnt& p)
{
    BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), s);
    if (!d.IsDone() || d.NbSolution() == 0) {
        return 1e300;
    }
    return d.Value();
}

double lengthOf(const TopoDS_Edge& e)
{
    if (BRep_Tool::Degenerated(e)) {
        return 0.0;
    }
    BRepAdaptor_Curve c(e);
    return GCPnts_AbscissaPoint::Length(c, Precision::Confusion());
}

// The distinct places of an edge's vertices.
std::vector<gp_Pnt> endsOf(const TopoDS_Edge& e, double tol)
{
    std::vector<gp_Pnt> out;
    for (TopExp_Explorer x(e, TopAbs_VERTEX); x.More(); x.Next()) {
        const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(x.Current()));
        if (std::none_of(out.begin(), out.end(), [&](const gp_Pnt& q) { return q.Distance(p) <= tol; })) {
            out.push_back(p);
        }
    }
    return out;
}

// What a surface made from curves came from, as FreeCAD's CurveMapper
// names it (CurveMapper.h): each input edge is the result's edge whose
// vertices are its own (and, where two are, the one along it), each input
// vertex the result's at its place; every face is generated by every
// input edge.
void curveHistory(
    const std::vector<TopoDS_Shape>& inputs,
    const Maps& result,
    double tol,
    Runs& runs,
    uint32_t first = 0
)
{
    for (size_t k = 0; k < inputs.size(); ++k) {
        const uint32_t input = static_cast<uint32_t>(first + k);
        const Maps in(inputs[k]);
        for (int i = 1; i <= in.of[0].Extent(); ++i) {
            const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(in.of[0](i)));
            for (int j = 1; j <= result.of[0].Extent(); ++j) {
                if (BRep_Tool::Pnt(TopoDS::Vertex(result.of[0](j))).Distance(p) <= tol) {
                    runs.link(input, 0, i, Modified, 0, j);
                }
            }
        }
        for (int i = 1; i <= in.of[1].Extent(); ++i) {
            const TopoDS_Edge& e = TopoDS::Edge(in.of[1](i));
            if (BRep_Tool::Degenerated(e)) {
                continue;
            }
            const std::vector<gp_Pnt> ends = endsOf(e, tol);
            std::vector<int> found;
            for (int j = 1; j <= result.of[1].Extent(); ++j) {
                const TopoDS_Edge& r = TopoDS::Edge(result.of[1](j));
                if (BRep_Tool::Degenerated(r)) {
                    continue;
                }
                const std::vector<gp_Pnt> theirs = endsOf(r, tol);
                if (theirs.size() != ends.size()) {
                    continue;
                }
                bool all = true;
                for (const gp_Pnt& p : ends) {
                    all = all && std::any_of(theirs.begin(), theirs.end(), [&](const gp_Pnt& q) {
                        return q.Distance(p) <= tol;
                    });
                }
                if (all) {
                    found.push_back(j);
                }
            }
            if (found.size() > 1) {
                // several between the same places (a closed curve's
                // halves): the one along it
                const gp_Pnt mid = middleOf(e);
                const double reach = 1e-3 * std::max(1.0, lengthOf(e));
                found.erase(
                    std::remove_if(found.begin(), found.end(), [&](int j) {
                        return distanceTo(result.of[1](j), mid) > reach;
                    }),
                    found.end()
                );
            }
            if (found.size() == 1) {
                runs.link(input, 1, i, Modified, 1, found[0]);
            }
            for (int f = 1; f <= result.of[2].Extent(); ++f) {
                runs.link(input, 1, i, Generated, 2, f);
            }
        }
    }
}

// The located surface of a face as FreeCAD's `Face.Surface` gives it: its
// basis where OCCT trimmed it.
occ::handle<Geom_Surface> surfaceOf(const TopoDS_Face& face)
{
    occ::handle<Geom_Surface> s = BRep_Tool::Surface(face);
    occ::handle<Geom_RectangularTrimmedSurface> trimmed = occ::down_cast<Geom_RectangularTrimmedSurface>(s);
    if (!trimmed.IsNull()) {
        return trimmed->BasisSurface();
    }
    return s;
}

// Part::Tools::getNormal (Tools.cpp:736, 786) for a face: its normal at
// (u, v), its orientation applied; FreeCAD's `Face.normalAt`.
gp_Dir faceNormal(const TopoDS_Face& face, double u, double v)
{
    const double tol = Precision::Confusion();
    BRepAdaptor_Surface adapt(face);
    BRepLProp_SLProps prop(adapt, u, v, 1, tol);
    Standard_Real lastU = adapt.LastUParameter();
    Standard_Real lastV = adapt.LastVParameter();
    Standard_Boolean done = Standard_False;
    gp_Dir dir;
    if (prop.D1U().Magnitude() > tol && prop.D1V().Magnitude() > tol && prop.IsNormalDefined()) {
        dir = prop.Normal();
        done = Standard_True;
    }
    else {
        CSLib_NormalStatus stat;
        CSLib::Normal(prop.D1U(), prop.D1V(), prop.D2U(), prop.D2V(), prop.DUV(), tol, done, stat, dir);
        if (stat == CSLib_D1NuIsNull) {
            if (std::abs(lastV - v) < tol) {
                dir.Reverse();
            }
        }
        else if (stat == CSLib_D1NvIsNull || stat == CSLib_D1NuIsParallelD1Nv) {
            if (std::abs(lastU - u) < tol) {
                dir.Reverse();
            }
        }
    }
    if (!done) {
        throw Standard_Failure("normal not defined");
    }
    if (face.Orientation() == TopAbs_REVERSED) {
        dir.Reverse();
    }
    return dir;
}

// FreeCAD's `Surface.parameter(p)` (GeometrySurfacePyImp.cpp:519).
gp_Pnt2d parameterOn(const occ::handle<Geom_Surface>& s, const gp_Pnt& p)
{
    ShapeAnalysis_Surface as(s);
    return as.ValueOfUV(p, Precision::Confusion());
}

// FreeCAD's `Edge.tangentAt(t)`: the curve's way at t, its parameter's
// way whatever the edge's orientation.
gp_Vec tangentOf(const BRepAdaptor_Curve& c, double t)
{
    BRepLProp_CLProps prop(c, t, 2, Precision::Confusion());
    if (!prop.IsTangentDefined()) {
        throw Standard_Failure("Tangent not defined at this position!");
    }
    gp_Dir d;
    prop.Tangent(d);
    return gp_Vec(d);
}

// A curve as GeomFillSurface takes it (createBSplineSurface): a B-spline
// segmented to the edge's range, anything else converted.
occ::handle<Geom_BSplineCurve> asBSpline(const TopoDS_Edge& edge)
{
    Standard_Real u1, u2;
    TopLoc_Location heloc;
    occ::handle<Geom_Curve> c_geom = BRep_Tool::Curve(edge, heloc, u1, u2);
    occ::handle<Geom_BSplineCurve> bspline = occ::down_cast<Geom_BSplineCurve>(c_geom);
    const gp_Trsf transf = heloc.Transformation();
    if (!bspline.IsNull()) {
        // a copy: the edge's own curve is never written into
        bspline = occ::down_cast<Geom_BSplineCurve>(bspline->Copy());
        bspline->Segment(u1, u2);
        bspline->Transform(transf);
        return bspline;
    }
    occ::handle<Geom_TrimmedCurve> trim = new Geom_TrimmedCurve(c_geom, u1, u2);
    occ::handle<Geom_BSplineCurve> bspline2 = GeomConvert::CurveToBSplineCurve(trim, Convert_Polynomial);
    if (!bspline2.IsNull()) {
        bspline2->Transform(transf);
        return bspline2;
    }
    ShapeConstruct_Curve scc;
    occ::handle<Geom_BSplineCurve> spline = scc.ConvertToBSpline(c_geom, u1, u2, Precision::Confusion());
    if (spline.IsNull()) {
        throw Standard_Failure("A curve was not a B-spline and could not be converted into one.");
    }
    spline->Transform(transf);
    return spline;
}

GeomFill_FillingStyle fillingStyle(uint8_t style)
{
    switch (style) {
        case 0:
            return GeomFill_StretchStyle;
        case 1:
            return GeomFill_CoonsStyle;
        case 2:
            return GeomFill_CurvedStyle;
        default:
            throw Standard_Failure("Filling style must be 0 (Stretch), 1 (Coons), or 2 (Curved).\n");
    }
}

// GeomFillSurface::createFace: a face of the whole surface.
TopoDS_Face wholeFace(const occ::handle<Geom_BoundedSurface>& surface)
{
    BRepBuilderAPI_MakeFace aFaceBuilder;
    Standard_Real u1, u2, v1, v2;
    surface->Bounds(u1, u2, v1, v2);
    aFaceBuilder.Init(surface, u1, u2, v1, v2, Precision::Confusion());
    TopoDS_Face aFace = aFaceBuilder.Face();
    if (!aFaceBuilder.IsDone()) {
        throw Standard_Failure("Face unable to be constructed\n");
    }
    if (aFace.IsNull()) {
        throw Standard_Failure("Resulting Face is null\n");
    }
    return aFace;
}

// An order as FreeCAD's Filling passes it: cast to GeomAbs_Shape as it is
// (FeatureFilling.cpp:207, `static_cast<GeomAbs_Shape>(contvals[index])`),
// so 1 is G1 and 2 is C1, which BRepFill_Filling reads as its curvature
// constraint (GeomPlate's order 2: it takes the enum's value as the order,
// and G2, whose value is 3, it refuses: "The continuity is not G0 G1 or
// G2").
GeomAbs_Shape continuity(uint8_t order)
{
    return order <= 2 ? static_cast<GeomAbs_Shape>(order) : GeomAbs_C0;
}

// ------------------------------------------------------- sorted edges

// Part.sortEdges (AppPartPy.cpp:195 sort_Edges, 2767 sortEdges2), each
// edge carrying what it came from: the edges in chains end to end, an
// edge that runs the other way made again reversed.
struct Tagged {
    TopoDS_Edge edge;
    int tag;
};

TopoDS_Edge reversedEdge(const TopoDS_Edge& e)
{
    double f, l;
    BRepLib::BuildCurves3d(e);
    const occ::handle<Geom_Curve>& curve = BRep_Tool::Curve(e, f, l);
    if (curve.IsNull()) {
        return TopoDS_Edge();
    }
    const double rf = curve->ReversedParameter(f);
    const double rl = curve->ReversedParameter(l);
    return BRepBuilderAPI_MakeEdge(curve->Reversed(), rl, rf);
}

std::list<Tagged> sortChain(double tol3d, std::list<Tagged>& edges)
{
    tol3d = tol3d * tol3d;
    struct EdgePoints {
        gp_Pnt v1, v2;
        std::list<Tagged>::iterator it;
        Tagged edge;
    };
    std::list<EdgePoints> points;
    for (auto it = edges.begin(); it != edges.end(); ++it) {
        EdgePoints ep;
        TopExp_Explorer xp(it->edge, TopAbs_VERTEX);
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
    std::list<Tagged> sorted;
    gp_Pnt first = points.front().v1;
    gp_Pnt last = points.front().v2;
    sorted.push_back(points.front().edge);
    edges.erase(points.front().it);
    points.erase(points.begin());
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
                const TopoDS_Edge r = reversedEdge(p->edge.edge);
                if (!r.IsNull()) {
                    sorted.push_back({r, p->edge.tag});
                }
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
            if (p->v1.SquareDistance(first) <= tol3d) {
                first = p->v2;
                const TopoDS_Edge r = reversedEdge(p->edge.edge);
                if (!r.IsNull()) {
                    sorted.push_front({r, p->edge.tag});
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

// ------------------------------------------------------ the projected curve

// features._along: `edge` turned, if need be, to run the way `under` (the
// first sketch's curve it lies over, seen square to its plane) runs, the
// two compared at the middle of the piece.
TopoDS_Edge along(const TopoDS_Edge& edge, const TopoDS_Edge& under, const gp_Vec& normal)
{
    try {
        BRepAdaptor_Curve c(edge);
        const double mid = 0.5 * (c.FirstParameter() + c.LastParameter());
        const gp_Pnt at = c.Value(mid);
        gp_Vec runs = tangentOf(c, mid);
        TopExp_Explorer v(under, TopAbs_VERTEX);
        if (!v.More()) {
            return edge;
        }
        const gp_Pnt origin = BRep_Tool::Pnt(TopoDS::Vertex(v.Current()));
        const gp_Vec off(origin, at);
        const gp_Pnt flat = at.Translated(-normal * off.Dot(normal));
        double f, l;
        const occ::handle<Geom_Curve> curve = BRep_Tool::Curve(under, f, l);
        if (curve.IsNull()) {
            return edge;
        }
        double t;
        try {
            GeomAPI_ProjectPointOnCurve ppc(flat, curve);
            t = ppc.LowerDistanceParameter();
        }
        catch (const StdFail_NotDone&) {
            const gp_Pnt a = curve->Value(curve->FirstParameter());
            const gp_Pnt b = curve->Value(curve->LastParameter());
            t = a.SquareDistance(flat) < b.SquareDistance(flat) ? curve->FirstParameter()
                                                                 : curve->LastParameter();
        }
        BRepAdaptor_Curve u(under);
        gp_Vec way = tangentOf(u, t);
        if (edge.Orientation() == TopAbs_REVERSED) {
            runs.Reverse();
        }
        if (under.Orientation() == TopAbs_REVERSED) {
            way.Reverse();
        }
        if (runs.Dot(way) < -1e-12) {
            return TopoDS::Edge(edge.Reversed());
        }
    }
    catch (const Standard_Failure&) {
        return edge;
    }
    return edge;
}

// FreeCAD's `GeomCurve::closestParameter`: the curve's parameter nearest
// `p`, an end where the projection finds none.
double closestParameter(const occ::handle<Geom_Curve>& c, const gp_Pnt& p)
{
    try {
        GeomAPI_ProjectPointOnCurve ppc(p, c);
        return ppc.LowerDistanceParameter();
    }
    catch (const StdFail_NotDone&) {
        const gp_Pnt a = c->Value(c->FirstParameter());
        const gp_Pnt b = c->Value(c->LastParameter());
        return a.SquareDistance(p) < b.SquareDistance(p) ? c->FirstParameter() : c->LastParameter();
    }
}

// features._smoothed: the piece of one of `curves` that `edge` (straight
// bits along it) runs along, between its ends; null where none fits.
TopoDS_Edge smoothed(const TopoDS_Edge& edge, const std::vector<occ::handle<Geom_Curve>>& curves)
{
    BRepAdaptor_Curve c(edge);
    const double a = c.FirstParameter();
    const double b = c.LastParameter();
    const gp_Pnt ends[2] = {c.Value(a), c.Value(b)};
    for (const occ::handle<Geom_Curve>& curve : curves) {
        TopoDS_Edge piece;
        try {
            const double u0 = closestParameter(curve, ends[0]);
            const double u1 = closestParameter(curve, ends[1]);
            if (std::abs(u1 - u0) < 1e-12) {
                continue;
            }
            BRepBuilderAPI_MakeEdge make(curve, std::min(u0, u1), std::max(u0, u1));
            if (!make.IsDone()) {
                continue;
            }
            piece = make.Edge();
        }
        catch (const Standard_Failure&) {
            continue;
        }
        // it fits when it passes through the ends and along the middle
        std::vector<gp_Pnt> probes = {ends[0], ends[1]};
        for (int k = 1; k < 8; ++k) {
            probes.push_back(c.Value(a + (b - a) * k / 8.0));
        }
        if (std::all_of(probes.begin(), probes.end(), [&](const gp_Pnt& p) { return distanceTo(piece, p) < 1e-3; })) {
            return piece;
        }
    }
    return TopoDS_Edge();
}

Bnd_Box boxOf(const TopoDS_Shape& s)
{
    Bnd_Box b;
    BRepBndLib::Add(s, b);
    b.SetGap(0.0);
    return b;
}

double diagonalOf(const Bnd_Box& b)
{
    if (b.IsVoid()) {
        return 0.0;
    }
    double x0, y0, z0, x1, y1, z1;
    b.Get(x0, y0, z0, x1, y1, z1);
    return std::sqrt((x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0) + (z1 - z0) * (z1 - z0));
}

// Base::BoundBox3d::Intersect of two closed boxes.
bool boxesMeet(const Bnd_Box& a, const Bnd_Box& b)
{
    if (a.IsVoid() || b.IsVoid()) {
        return false;
    }
    double a0[3], a1[3], b0[3], b1[3];
    a.Get(a0[0], a0[1], a0[2], a1[0], a1[1], a1[2]);
    b.Get(b0[0], b0[1], b0[2], b1[0], b1[1], b1[2]);
    for (int k = 0; k < 3; ++k) {
        if (a0[k] > b1[k] || b0[k] > a1[k]) {
            return false;
        }
    }
    return true;
}

// ------------------------------------------------------------- Velar

// The points a length along an edge from its start, many of them, each as
// `GCPnts_AbscissaPoint(tolerance, curve, length, start)` finds it, to the bit.
//
// OCCT measures the whole edge for each point, then every span before it, one
// by one, each an integral halved until it settles. On an edge of a hundred
// spans that was some hundred and fifty integrals a point, the same ones for
// every point: nine tenths of a Loft's time between long freeform edges. Each span is measured once here, over the same range to
// the same tolerance, and the walk along them is OCCT's own
// (`GCPnts_AbscissaPoint.cxx`, AdvCompute), its steps in its order. What is
// left for each point is finding it in its span. An edge that is one span is
// measured once and found by OCCT from there; any case this does not know is
// OCCT's whole.
class Along {
public:
    // Throws as `GCPnts_AbscissaPoint::Length` does where it has no length.
    Along(const TopoDS_Edge& edge, const BRepAdaptor_Curve& curve, double tolerance)
        : edge_(edge), tolerance_(tolerance), start_(curve.FirstParameter())
    {
        const int count = curve.NbIntervals(GeomAbs_CN);
        if (count > 1) {
            NCollection_Array1<double> ends(1, count + 1);
            curve.Intervals(ends, GeomAbs_CN);
            int first = 1;
            BSplCLib::Hunt(ends, start_, first);
            // its spans run from its one end to its other: each is then
            // measured over the same range for the whole and for a point
            if (first == 1 && ends(1) == start_ && ends(count + 1) == curve.LastParameter()) {
                ends_.assign(ends.begin(), ends.end());
                measure();
                // (the whole is the spans' lengths added in this order)
                for (double l : lengths_) {
                    length_ += l;
                }
                return;
            }
            known_ = false;
        }
        length_ = GCPnts_AbscissaPoint::Length(curve, tolerance_);
    }

    double length() const { return length_; }

    // The parameter `along` from the start; false where there is none.
    bool at(double along, double& parameter) const
    {
        BRepAdaptor_Curve curve(edge_);
        if (!known_) {
            return whole(curve, along, parameter);
        }
        double guess = 0.0;
        if (length_ >= Precision::Confusion()) {
            guess = start_ + (along / length_) * (curve.LastParameter() - curve.FirstParameter());
        }
        else {
            guess = start_;
        }
        if (lengths_.empty()) {
            const GCPnts_AbscissaPoint point(curve, along, start_, guess, tolerance_);
            return taken(point, parameter);
        }
        double left = along;
        double from = start_;
        for (size_t k = 0; k < lengths_.size(); ++k) {
            const double lo = ends_[k];
            const double hi = ends_[k + 1];
            const double length = lengths_[k];
            if (std::abs(length - left) <= Precision::PConfusion()) {
                parameter = hi;
                return true;
            }
            if (length > left) {
                if (guess < lo || guess > hi) {
                    guess = (left / length) * (hi - from);
                    guess = from + guess;
                }
                CPnts_AbscissaPoint point;
                point.Init(curve, lo, hi, tolerance_);
                point.AdvPerform(left, from, guess, tolerance_);
                return taken(point, parameter);
            }
            from = hi;
            left -= length;
        }
        // past its end by a rounding
        return whole(curve, along, parameter);
    }

private:
    // Each span's length, side by side where there are many, each on a curve
    // of its own: an evaluation is the same whatever span its cache is on.
    void measure()
    {
        const int count = static_cast<int>(ends_.size()) - 1;
        lengths_.assign(static_cast<size_t>(count), 0.0);
        std::vector<std::exception_ptr> failed(static_cast<size_t>(count));
        constexpr int run = 8;
        const auto some = [&](int r) {
            BRepAdaptor_Curve curve(edge_);
            for (int k = r * run; k < std::min(count, (r + 1) * run); ++k) {
                const size_t at = static_cast<size_t>(k);
                try {
                    lengths_[at] = CPnts_AbscissaPoint::Length(curve, ends_[at], ends_[at + 1], tolerance_);
                }
                catch (...) {
                    failed[at] = std::current_exception();
                }
            }
        };
        const int runs = (count + run - 1) / run;
        OSD_Parallel::For(0, runs, some, runs < 2);
        for (const std::exception_ptr& f : failed) {
            if (f) {
                std::rethrow_exception(f);
            }
        }
    }

    template<class Point>
    static bool taken(const Point& point, double& parameter)
    {
        if (!point.IsDone()) {
            return false;
        }
        parameter = point.Parameter();
        return true;
    }

    bool whole(const BRepAdaptor_Curve& curve, double along, double& parameter) const
    {
        const GCPnts_AbscissaPoint point(tolerance_, curve, along, start_);
        return taken(point, parameter);
    }

    TopoDS_Edge edge_;
    double tolerance_;
    double start_;
    double length_ = 0.0;
    // whether each point is found from what is kept, not by OCCT whole
    bool known_ = true;
    // its spans' ends and lengths; none for an edge that is one span
    std::vector<double> ends_;
    std::vector<double> lengths_;
};

// velarium._samples: `count` points along `edge` at even arc lengths and
// each one's parameter: its ends at its own end parameters, the
// parameters evenly spaced where the lengths cannot be had. Its length,
// none where it cannot be had.
std::optional<double>
samplesOf(const TopoDS_Edge& edge, int count, std::vector<gp_Pnt>& points, std::vector<double>& params)
{
    BRepAdaptor_Curve c(edge);
    const double a = c.FirstParameter();
    const double b = c.LastParameter();
    std::vector<double> inner;
    bool even = false;
    std::optional<double> measured;
    try {
        const Along along(edge, c, Precision::Confusion());
        const double length = along.length();
        measured = length;
        // Edge.getParameterByLength (TopoShapeEdgePyImp.cpp:205) measured
        // the whole edge again for every point: the same number. Each point
        // is found from the start on its own, so they are found side by side,
        // each on a curve of its own (an evaluation is the same whatever span
        // the curve's cache is on), the first that fails failing them all as
        // one after another did (the samples of a long
        // freeform edge were most of a Velar's time)
        const int n = std::max(count - 2, 0);
        std::vector<double> found(static_cast<size_t>(n));
        std::vector<char> lost(static_cast<size_t>(n), 0);
        std::vector<std::exception_ptr> failed(static_cast<size_t>(n));
        const auto find = [&](int i) {
            const size_t at = static_cast<size_t>(i);
            try {
                const double u = length * (i + 1) / (count - 1);
                if (u < -length || u > length) {
                    lost[at] = 1;
                    return;
                }
                if (!along.at(u, found[at])) {
                    lost[at] = 1;
                }
            }
            catch (const Standard_Failure&) {
                lost[at] = 1;
            }
            catch (...) {
                failed[at] = std::current_exception();
            }
        };
        OSD_Parallel::For(0, n, find, n < 2);
        for (size_t i = 0; i < static_cast<size_t>(n) && !even; ++i) {
            if (failed[i]) {
                std::rethrow_exception(failed[i]);
            }
            even = lost[i] != 0;
            if (!even) {
                inner.push_back(found[i]);
            }
        }
    }
    catch (const Standard_Failure&) {
        even = true;
    }
    if (even) {
        inner.clear();
        for (int k = 1; k < count - 1; ++k) {
            inner.push_back(a + (b - a) * k / (count - 1));
        }
    }
    params.clear();
    params.push_back(a);
    params.insert(params.end(), inner.begin(), inner.end());
    params.push_back(b);
    points.clear();
    for (double t : params) {
        BRepLProp_CLProps prop(c, t, 0, Precision::Confusion());
        points.push_back(prop.Value());
    }
    return measured;
}

// velarium._into: which way the face lies from the edge, along it: 1
// where the normal crossed with the edge's tangent points into it, -1
// where away; tried once, at the middle of the edge, by a step that way.
// A step off the surface's own bound (an untrimmed patch's edge: a loft's,
// a fill's) finds its nearest point back on that edge, on the face: away,
// unless the surface goes where the step went (surfaces.cpp's
// `outwardAt` asks the same). Back on the edge is both far from where the
// step went and no further along it: far alone is also a face curved tightly
// across a long edge (a rounding's of a radius under 1/1300 of the edge's
// length, a long wing's leading edge), where the step, a thousandth of the
// length, leaves the tangent plane by more than half of itself though the
// face is there, and its nearest point has gone with the step.
// `measured`: the edge's length where it is had already.
double into(const TopoDS_Edge& edge, const TopoDS_Face& face, const std::optional<double>& measured)
{
    BRepAdaptor_Curve c(edge);
    const double mid = 0.5 * (c.FirstParameter() + c.LastParameter());
    const gp_Pnt p = c.Value(mid);
    const occ::handle<Geom_Surface> s = surfaceOf(face);
    gp_Pnt2d uv = parameterOn(s, p);
    const gp_Vec across = gp_Vec(faceNormal(face, uv.X(), uv.Y())).Crossed(tangentOf(c, mid));
    if (across.Magnitude() < 1e-12) {
        return 1.0;
    }
    const double length = measured ? *measured : GCPnts_AbscissaPoint::Length(c, Precision::Confusion());
    const gp_Vec step = across * (1e-3 * std::max(length, 1e-3) / across.Magnitude());
    const gp_Pnt q = p.Translated(step);
    uv = parameterOn(s, q);
    const gp_Pnt on = s->Value(uv.X(), uv.Y());
    // how much of the step the surface's nearest point went along it
    const double went = gp_Vec(p, on).Dot(step) / step.SquareMagnitude();
    if (on.Distance(q) > 0.5 * step.Magnitude() && went < 0.1) {
        return -1.0;
    }
    BRepTopAdaptor_FClass2d cl(face, Precision::Confusion());
    const TopAbs_State state = cl.Perform(uv);
    return (state == TopAbs_IN || state == TopAbs_ON) ? 1.0 : -1.0;
}

// velarium._form: the second fundamental form of `s` at (u, v) against
// the normal `n`, as the symmetric tensor on tangent vectors Velarium
// reads (xx, xy, xz, yy, yz, zz).
std::array<double, 6> formOf(const occ::handle<Geom_Surface>& s, double u, double v, const gp_Vec& n)
{
    const gp_Vec du = s->DN(u, v, 1, 0);
    const gp_Vec dv = s->DN(u, v, 0, 1);
    const gp_Vec duu = s->DN(u, v, 2, 0);
    const gp_Vec duv = s->DN(u, v, 1, 1);
    const gp_Vec dvv = s->DN(u, v, 0, 2);
    const double e = du.Dot(du), f = du.Dot(dv), g = dv.Dot(dv);
    const double det = e * g - f * f;
    if (std::abs(det) < 1e-300) {
        return {0.0, 0.0, 0.0, 0.0, 0.0, 0.0};
    }
    const double ia = g / det, ib = -f / det, ic = e / det;
    const double hl = n.Dot(duu), hm = n.Dot(duv), hn = n.Dot(dvv);
    const double m11 = ia * hl + ib * hm, m12 = ia * hm + ib * hn;
    const double m21 = ib * hl + ic * hm, m22 = ib * hm + ic * hn;
    const double k11 = m11 * ia + m12 * ib;
    const double k12 = m11 * ib + m12 * ic;
    const double k22 = m21 * ib + m22 * ic;
    const double cu[3] = {du.X(), du.Y(), du.Z()};
    const double cv[3] = {dv.X(), dv.Y(), dv.Z()};
    double w[3][3];
    for (int r = 0; r < 3; ++r) {
        for (int k = 0; k < 3; ++k) {
            const double a0 = cu[r], a1 = cv[r];
            const double b0 = cu[k], b1 = cv[k];
            w[r][k] = a0 * (k11 * b0 + k12 * b1) + a1 * (k12 * b0 + k22 * b1);
        }
    }
    return {w[0][0], w[0][1], w[0][2], w[1][1], w[1][2], w[2][2]};
}

// Geom2d's line from `a` to `b` on `srf` as an edge with its 3D curve
// (`Part.Geom2d.Line2dSegment(a, b).toShape(srf)`, Curve2dPyImp.cpp:220,
// create3dCurve 119).
TopoDS_Edge lineOn(const occ::handle<Geom_Surface>& srf, const gp_Pnt2d& a, const gp_Pnt2d& b)
{
    if (a.Distance(b) < gp::Resolution()) {
        throw Standard_Failure("Both points are equal");
    }
    GCE2d_MakeSegment ms(a, b);
    if (!ms.IsDone()) {
        cad_said::said(cad_said::words("occt-fills-the-fill-makes-no-face-within"));
    }
    const occ::handle<Geom2d_TrimmedCurve> curve = ms.Value();
    BRepBuilderAPI_MakeEdge mk(curve, srf);
    TopoDS_Edge edge = mk.Edge();
    // create3dCurve's default: the 3D curve made from the curve on the
    // surface (a line on a B-spline surface is no other kind)
    TopoDS_Edge edge3d = edge;
    BRepLib::BuildCurves3d(edge3d, Precision::Confusion(), GeomAbs_C1, 14, 10000);
    Standard_Real f, l;
    const occ::handle<Geom_Curve> c3 = BRep_Tool::Curve(edge3d, f, l);
    BRep_Builder builder;
    builder.UpdateEdge(edge, c3, Precision::Confusion());
    builder.Range(edge, f, l, true);
    return edge;
}

}  // namespace

// ----------------------------------------------------------- Boundary

// Surface::Sections (FeatureSections.cpp:53): a surface through curves in
// order, GeomFill_NSections over each edge's curve trimmed to it, placed.
// Inputs: the curves' children, in order.
Made sections_made(const Shape& curves)
{
    const std::vector<TopoDS_Shape> inputs = childrenOf(curves.shape);
    NCollection_Sequence<occ::handle<Geom_Curve>> curveSeq;
    for (const InEdge& x : edgesOf(inputs)) {
        BRepAdaptor_Curve curve_adapt(x.edge);
        const TopLoc_Location& loc = x.edge.Location();
        occ::handle<Geom_TrimmedCurve> hCurve = new Geom_TrimmedCurve(
            curve_adapt.Curve().Curve(),
            curve_adapt.FirstParameter(),
            curve_adapt.LastParameter()
        );
        if (!loc.IsIdentity()) {
            hCurve->Transform(loc.Transformation());
        }
        curveSeq.Append(hCurve);
    }
    if (curveSeq.Length() < 2) {
        cad_said::said(cad_said::words("occt-fills-through-one-direction-takes-two-or"));
    }
    GeomFill_NSections fillOp(curveSeq);
    fillOp.ComputeSurface();
    occ::handle<Geom_BSplineSurface> aSurf = fillOp.BSplineSurface();
    if (aSurf.IsNull()) {
        throw Standard_Failure("Failed to create surface from sections.");
    }
    BRepBuilderAPI_MakeFace mkFace(aSurf, Precision::Confusion());
    const TopoDS_Face face = mkFace.Face();
    Runs runs;
    curveHistory(inputs, Maps(face), Precision::Confusion() * 100, runs);
    return made(face, runs);
}

// Surface::GeomFillSurface (FeatureGeomFillSurface.cpp:205-400): a patch of
// 2 to 4 curves round its edge, each copied, the wire they make healed
// (ShapeFix_Wire), Bezier curves filled as Bezier, any other as B-splines,
// `reversed` turning curves by their place in the healed wire. Inputs: the
// curves' children, in order.
Made geomfill_made(const Shape& curves, rust::Slice<const uint8_t> reversed, uint8_t style)
{
    const std::vector<TopoDS_Shape> inputs = childrenOf(curves.shape);
    const std::vector<InEdge> edges = edgesOf(inputs);
    if (edges.size() > 4) {
        throw Standard_Failure("Only 2-4 curves are allowed\n");
    }
    occ::handle<ShapeFix_Wire> aShFW = new ShapeFix_Wire;
    occ::handle<ShapeExtend_WireData> aWD = new ShapeExtend_WireData;
    bool willBezier = true;
    for (const InEdge& x : edges) {
        TopLoc_Location heloc;
        Standard_Real u0, u1;
        occ::handle<Geom_Curve> c_geom = BRep_Tool::Curve(x.edge, heloc, u0, u1);
        if (occ::down_cast<Geom_BezierCurve>(c_geom).IsNull()) {
            willBezier = false;
        }
        BRepBuilderAPI_Copy copier(x.edge);
        aWD->Add(TopoDS::Edge(copier.Shape()));
    }
    if (edges.size() < 2) {
        throw Standard_Failure("Only 2-4 curves are allowed\n");
    }
    aShFW->Load(aWD);
    aShFW->FixReorder();
    aShFW->ClosedWireMode() = Standard_True;
    aShFW->FixConnected();
    aShFW->FixSelfIntersection();
    aShFW->Perform();
    const TopoDS_Wire aWire = aShFW->Wire();
    if (aWire.IsNull()) {
        throw Standard_Failure("Wire unable to be constructed\n");
    }
    const GeomFill_FillingStyle fstyle = fillingStyle(style);
    TopoDS_Face face;
    try {
        if (willBezier) {
            std::vector<occ::handle<Geom_BezierCurve>> bez;
            for (TopExp_Explorer x(aWire, TopAbs_EDGE); x.More(); x.Next()) {
                const TopoDS_Edge hedge = TopoDS::Edge(x.Current());
                TopLoc_Location heloc;
                Standard_Real u1, u2;
                occ::handle<Geom_Curve> c_geom = BRep_Tool::Curve(hedge, heloc, u1, u2);
                occ::handle<Geom_BezierCurve> bezier = occ::down_cast<Geom_BezierCurve>(c_geom);
                if (bezier.IsNull()) {
                    throw Standard_Failure("Curve not a Bezier Curve");
                }
                bezier->Segment(u1, u2);
                bezier->Transform(heloc.Transformation());
                bez.push_back(bezier);
            }
            if (bez.size() == reversed.size()) {
                for (size_t i = 0; i < bez.size(); ++i) {
                    if (reversed[i]) {
                        bez[i]->Reverse();
                    }
                }
            }
            GeomFill_BezierCurves aSurfBuilder;
            if (bez.size() == 2) {
                aSurfBuilder.Init(bez[0], bez[1], fstyle);
            }
            else if (bez.size() == 3) {
                aSurfBuilder.Init(bez[0], bez[1], bez[2], fstyle);
            }
            else if (bez.size() == 4) {
                aSurfBuilder.Init(bez[0], bez[1], bez[2], bez[3], fstyle);
            }
            face = wholeFace(aSurfBuilder.Surface());
        }
        else {
            std::vector<occ::handle<Geom_BSplineCurve>> splines;
            for (TopExp_Explorer x(aWire, TopAbs_EDGE); x.More(); x.Next()) {
                splines.push_back(asBSpline(TopoDS::Edge(x.Current())));
            }
            if (splines.size() == reversed.size()) {
                for (size_t i = 0; i < splines.size(); ++i) {
                    if (reversed[i]) {
                        splines[i]->Reverse();
                    }
                }
            }
            GeomFill_BSplineCurves aSurfBuilder;
            if (splines.size() == 2) {
                aSurfBuilder.Init(splines[0], splines[1], fstyle);
            }
            else if (splines.size() == 3) {
                aSurfBuilder.Init(splines[0], splines[1], splines[2], fstyle);
            }
            else if (splines.size() == 4) {
                aSurfBuilder.Init(splines[0], splines[1], splines[2], splines[3], fstyle);
            }
            face = wholeFace(aSurfBuilder.Surface());
        }
    }
    catch (const Standard_ConstructionError&) {
        // GeomFillSurface::execute's words (FeatureGeomFillSurface.cpp:178)
        cad_said::said(cad_said::words("occt-fills-curves-are-disjoint"));
    }
    catch (const StdFail_NotDone&) {
        throw Standard_Failure("A curve was not a B-spline and could not be converted into one.");
    }
    Runs runs;
    curveHistory(inputs, Maps(face), Precision::Confusion() * 100, runs);
    return made(face, runs);
}

// --------------------------------------------------------------- Fill

// Surface::Filling (FeatureFilling.cpp:165, 331) with its default settings
// (degree 3, 15 points a curve, 2 iterations, tolerances 1e-5 2D, 1e-4
// 3D, 0.01 G1, 0.1 G2, degree 8 and 9 segments at most): the boundary's
// edges added in order, each checked to join the last (BRepFill_Filling
// crashes on edges out of order), with the face beside it and the order
// it meets it (0 C0, 1 G1, 2 G2); then the unbound edges and the points it
// passes through. Inputs: the boundary's children, then the unbound's.
Made filling_made(
    const Shape& boundary,
    const Shape& faces,
    rust::Slice<const int32_t> boundary_face,
    rust::Slice<const uint8_t> boundary_order,
    const Shape& unbound,
    rust::Slice<const int32_t> unbound_face,
    rust::Slice<const uint8_t> unbound_order,
    rust::Slice<const double> points
)
{
    // the inputs as they are, as Filling::execute gives them: BRepFill_Filling
    // reads them and builds new edges of its own (myOldNewMap); a body's
    // binary BRep is the same before and after a fill on its edges and
    // faces (checked)
    const std::vector<TopoDS_Shape> copiedBounds = childrenOf(boundary.shape);
    const std::vector<TopoDS_Shape> copiedLoose = childrenOf(unbound.shape);
    const std::vector<TopoDS_Shape> copiedFaces = childrenOf(faces.shape);
    // each edge where it is in its face (the face's own edge, so its curve
    // on the face is there)
    auto onFace = [&](const TopoDS_Edge& e, const TopoDS_Shape& face) -> TopoDS_Edge {
        for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
            if (x.Current().IsSame(e)) {
                return TopoDS::Edge(x.Current());
            }
        }
        return e;
    };

    BRepFill_Filling builder(3, 15, 2, Standard_False, 0.00001, 0.0001, 0.01, 0.1, 8, 9);
    const std::vector<InEdge> boundEdges = edgesOf(copiedBounds);
    const std::vector<InEdge> looseEdges = edgesOf(copiedLoose, static_cast<uint32_t>(copiedBounds.size()));
    BRepBuilderAPI_MakeWire testWire;
    for (size_t k = 0; k < boundEdges.size(); ++k) {
        const TopoDS_Edge& edge = boundEdges[k].edge;
        const int32_t f = k < boundary_face.size() ? boundary_face[k] : -1;
        const GeomAbs_Shape cont = continuity(k < boundary_order.size() ? boundary_order[k] : 0);
        testWire.Add(edge);
        if (!testWire.IsDone()) {
            cad_said::said(cad_said::words("occt-fills-boundary-edges-must-be-added-in"));
        }
        if (f >= 0 && static_cast<size_t>(f) < copiedFaces.size()) {
            const TopoDS_Face face = TopoDS::Face(copiedFaces[f]);
            builder.Add(onFace(edge, face), face, cont, Standard_True);
        }
        else {
            builder.Add(edge, cont, Standard_True);
        }
    }
    for (size_t k = 0; k < looseEdges.size(); ++k) {
        const TopoDS_Edge& edge = looseEdges[k].edge;
        const int32_t f = k < unbound_face.size() ? unbound_face[k] : -1;
        const GeomAbs_Shape cont = continuity(k < unbound_order.size() ? unbound_order[k] : 0);
        if (f >= 0 && static_cast<size_t>(f) < copiedFaces.size()) {
            const TopoDS_Face face = TopoDS::Face(copiedFaces[f]);
            builder.Add(onFace(edge, face), face, cont, Standard_False);
        }
        else {
            builder.Add(edge, cont, Standard_False);
        }
    }
    for (size_t i = 0; i + 2 < points.size(); i += 3) {
        builder.Add(gp_Pnt(points[i], points[i + 1], points[i + 2]));
    }
    // Filling::execute builds only with more than one boundary link
    if (boundEdges.size() > 1) {
        builder.Build();
    }
    if (!builder.IsDone()) {
        throw Standard_Failure("Failed to create a face from constraints");
    }
    const TopoDS_Face face = builder.Face();
    const Maps result(face);
    Runs runs;
    // what it made of each curve (BRepFill_Filling::Generated, FreeCAD's
    // MapperFilling), else the edge whose vertices are its own
    std::vector<TopoDS_Shape> named(copiedBounds);
    named.insert(named.end(), copiedLoose.begin(), copiedLoose.end());
    for (const std::vector<InEdge>* list : {&boundEdges, &looseEdges}) {
        for (const InEdge& x : *list) {
            try {
                for (const TopoDS_Shape& g : builder.Generated(x.edge)) {
                    runs.to(result, x.input, 1, x.index, Modified, g);
                }
            }
            catch (const Standard_Failure&) {
            }
        }
    }
    if (runs.links.empty()) {
        curveHistory(named, result, 1e-3, runs);
    }
    else {
        // the face from every curve, the vertices where theirs are
        for (const std::vector<InEdge>* list : {&boundEdges, &looseEdges}) {
            for (const InEdge& x : *list) {
                for (int f = 1; f <= result.of[2].Extent(); ++f) {
                    runs.link(x.input, 1, x.index, Generated, 2, f);
                }
            }
        }
        for (size_t k = 0; k < named.size(); ++k) {
            const Maps in(named[k]);
            for (int i = 1; i <= in.of[0].Extent(); ++i) {
                const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(in.of[0](i)));
                for (int j = 1; j <= result.of[0].Extent(); ++j) {
                    if (BRep_Tool::Pnt(TopoDS::Vertex(result.of[0](j))).Distance(p) <= 1e-3) {
                        runs.link(static_cast<uint32_t>(k), 0, i, Modified, 0, j);
                    }
                }
            }
        }
    }
    return made(face, runs);
}

// features.Halves: a closed curve as two halves, each the curve between
// its ends and its middle parameter, joined into a wire (FreeCAD's
// Filling cannot fill inside one closed edge). Input 0 is `edge` (its
// first edge is the curve).
Made halves_made(const Shape& edge)
{
    ShapeMap m;
    TopExp::MapShapes(edge.shape, TopAbs_EDGE, m);
    if (m.Extent() < 1) {
        cad_said::said(cad_said::words("occt-fills-the-closed-edge-it-fills-is"));
    }
    const TopoDS_Edge e = TopoDS::Edge(m(1));
    BRepAdaptor_Curve adapt(e);
    const double a = adapt.FirstParameter();
    const double b = adapt.LastParameter();
    const double mid = 0.5 * (a + b);
    double f, l;
    const occ::handle<Geom_Curve> curve = BRep_Tool::Curve(e, f, l);
    TopoDS_Shape wire;
    if (curve.IsNull()) {
        wire = e;
    }
    else {
        BRepBuilderAPI_MakeWire mk;
        mk.Add(BRepBuilderAPI_MakeEdge(curve, a, mid).Edge());
        mk.Add(BRepBuilderAPI_MakeEdge(curve, mid, b).Edge());
        wire = mk.Wire();
    }
    Runs runs;
    // both halves come of the curve (its vertex at both ends of a closed
    // curve keeps its place)
    const Maps res(wire);
    const int from = Maps(edge.shape).of[1].FindIndex(e);
    for (int j = 1; j <= res.of[1].Extent(); ++j) {
        runs.link(0, 1, from, Modified, 1, j);
    }
    const Maps in(edge.shape);
    for (int i = 1; i <= in.of[0].Extent(); ++i) {
        const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(in.of[0](i)));
        for (int j = 1; j <= res.of[0].Extent(); ++j) {
            if (BRep_Tool::Pnt(TopoDS::Vertex(res.of[0](j))).Distance(p) <= 1e-6) {
                runs.link(0, 0, i, Modified, 0, j);
            }
        }
    }
    return made(wire, runs);
}

// --------------------------------------------------------------- Knit

// Surface::Sewing (FeatureSewing.cpp:66) with its default settings (the
// sewing option, degenerate shapes analysed, free edges cut, no
// non-manifold processing): every input sewn into one shape, each element
// that changed linked to what it became (FreeCAD's MapperSewing), each
// one kept as it was linked to itself. Inputs: the shapes' children.
Made sewing_made(const Shape& shapes, double tolerance, const CancelFlag& cancel)
{
    const std::vector<TopoDS_Shape> inputs = childrenOf(shapes.shape);
    BRepBuilderAPI_Sewing builder(tolerance, Standard_True, Standard_True, Standard_True, Standard_False);
    for (const TopoDS_Shape& s : inputs) {
        if (!s.IsNull()) {
            builder.Add(s);
        }
    }
    occ::handle<Progress> progress = new Progress(cancel);
    builder.Perform(progress->Start());
    stopIfCancelled(cancel);
    const TopoDS_Shape sewn = builder.SewedShape();
    if (sewn.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    const Maps result(sewn);
    Runs runs;
    for (size_t k = 0; k < inputs.size(); ++k) {
        const Maps in(inputs[k]);
        for (int kind = 0; kind < 3; ++kind) {
            for (int i = 1; i <= in.of[kind].Extent(); ++i) {
                const TopoDS_Shape& s = in.of[kind](i);
                const int same = result.of[kind].FindIndex(s);
                if (same > 0) {
                    runs.link(static_cast<uint32_t>(k), kind, i, Same, kind, same);
                    continue;
                }
                TopoDS_Shape now;
                try {
                    const TopoDS_Shape& m = builder.Modified(s);
                    if (!m.IsNull() && !m.IsSame(s)) {
                        now = m;
                    }
                    else {
                        const TopoDS_Shape sub = builder.ModifiedSubShape(s);
                        if (!sub.IsNull() && !sub.IsSame(s)) {
                            now = sub;
                        }
                    }
                }
                catch (const Standard_Failure&) {
                }
                if (now.IsNull()) {
                    continue;
                }
                if (now.ShapeType() == KINDS[kind]) {
                    runs.to(result, static_cast<uint32_t>(k), kind, i, Modified, now);
                }
                else {
                    // a face or an edge sewn into another kind of shape:
                    // its elements of the same kind
                    ShapeMap m;
                    TopExp::MapShapes(now, KINDS[kind], m);
                    for (int j = 1; j <= m.Extent(); ++j) {
                        runs.to(result, static_cast<uint32_t>(k), kind, i, Modified, m(j));
                    }
                }
            }
        }
    }
    return made(sewn, runs);
}

// features.Solid: a solid of each closed shell of `shape` (a knit's,
// refined), as Part.Solid makes one (makeElementSolid:
// BRepBuilderAPI_MakeSolid, the solid oriented closed), turned round where
// its volume came out below nothing; one solid, or a compound of them.
// Each is made forward, its shell turned where it had to be, as the
// kernel's refine after Part.Solid remakes it (BRepBuilderAPI_RefineModel
// makes a solid of the shell it explores, the solid's turn passed to the
// shell, modelRefine.cpp:1424-1445): a solid left reversed fillets
// inside out. Refused, in the kernel's words, where no
// shell closes. Input 0 is `shape`; every element generated by the one it
// is: the kernel's solid keeps no element history, so its `_made_by`
// credits every face to the Knit, which lights the whole solid when
// selected; a name of the knit's own, found again
// from the sewn element it came from.
Made closed_solids_made(const Shape& shape)
{
    std::vector<TopoDS_Shape> solids;
    for (TopExp_Explorer x(shape.shape, TopAbs_SHELL); x.More(); x.Next()) {
        const TopoDS_Shell& shell = TopoDS::Shell(x.Current());
        if (!BRep_Tool::IsClosed(shell)) {
            continue;
        }
        BRepBuilderAPI_MakeSolid mkSolid;
        mkSolid.Add(shell);
        if (!mkSolid.IsDone()) {
            throw Standard_Failure("Failed to create a solid in makeElementSolid!");
        }
        TopoDS_Solid solid = mkSolid.Solid();
        BRepLib::OrientClosedSolid(solid);
        GProp_GProps props;
        BRepGProp::VolumeProperties(solid, props);
        const bool turned = (solid.Orientation() == TopAbs_REVERSED) != (props.Mass() < 0);
        if (!turned) {
            solid.Orientation(TopAbs_FORWARD);
            solids.push_back(solid);
            continue;
        }
        BRepBuilderAPI_MakeSolid forward;
        forward.Add(TopoDS::Shell(shell.Reversed()));
        if (!forward.IsDone()) {
            throw Standard_Failure("Failed to create a solid in makeElementSolid!");
        }
        solids.push_back(forward.Solid());
    }
    if (solids.empty()) {
        // how many edges are left open, and near where the first is, so
        // the gap can be found
        NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> faces;
        TopExp::MapShapesAndAncestors(shape.shape, TopAbs_EDGE, TopAbs_FACE, faces);
        int open = 0;
        gp_Pnt first;
        for (int i = 1; i <= faces.Extent(); ++i) {
            const TopoDS_Edge& e = TopoDS::Edge(faces.FindKey(i));
            if (BRep_Tool::Degenerated(e) || faces(i).Extent() != 1) {
                continue;
            }
            if (open++ == 0) {
                const BRepAdaptor_Curve c(e);
                first = c.Value(0.5 * (c.FirstParameter() + c.LastParameter()));
            }
        }
        if (open == 0) {
            cad_said::said(cad_said::words("occt-fills-these-surfaces-do-not-close-a"));
        }
        // each coordinate as the sentence shows it, to a tenth
        const auto tenth = [](double v) {
            std::ostringstream w;
            w << std::fixed << std::setprecision(1) << v;
            return w.str();
        };
        cad_said::said(cad_said::words(
            "occt-fills-these-surfaces-do-not-close-open",
            {cad_said::count("open", open),
             cad_said::text("x", tenth(first.X())),
             cad_said::text("y", tenth(first.Y())),
             cad_said::text("z", tenth(first.Z()))}
        ));
    }
    const TopoDS_Shape out = solids.size() == 1 ? solids[0] : compoundOf(solids);
    const Maps result(out);
    const Maps in(shape.shape);
    Runs runs;
    for (int kind = 0; kind < 3; ++kind) {
        for (int i = 1; i <= in.of[kind].Extent(); ++i) {
            const int same = result.of[kind].FindIndex(in.of[kind](i));
            if (same > 0) {
                runs.link(0, kind, i, Generated, kind, same);
            }
        }
    }
    return made(out, runs);
}

// features.Solid's refine (removeSplitter is makeElementRefine,
// TopoShapePyImp.cpp:2107: BRepBuilderAPI_RefineModel's FaceUniter,
// modelRefine.cpp), of the knit's sewn shell before it is made a solid:
// faces on one surface merged, and only where some merge are edges on one
// curve fused, never a conic edge or a seam (FaceUniter's AvoidEdges,
// modelRefine.cpp:1326-1333, collectConicEdges and collectSeamEdges): OCCT's
// UnifySameDomain with the vertices of such edges kept. A tube's rim the
// halves of a fill's cap met keeps its two halves, as FreeCAD's does: fused
// into one edge on the cap's B-spline face, a fillet on the rim made an
// invalid solid. Where no faces merge, `shape` itself,
// each element the same, as FaceUniter leaves it. Input 0 is `shape`.
Made knit_refine_made(const Shape& shape)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Cannot remove splitter from empty shape");
    }
    const Maps in(shape.shape);
    auto unchanged = [&]() {
        Runs same;
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                same.link(0, k, i, Same, k, i);
            }
        }
        return made(shape.shape, same);
    };
    const auto closedShells = [](const TopoDS_Shape& s) {
        bool any = false;
        for (TopExp_Explorer x(s, TopAbs_SHELL); x.More(); x.Next()) {
            any = true;
            if (!BRep_Tool::IsClosed(x.Current())) {
                return false;
            }
        }
        return any;
    };
    try {
        // whether any faces merge at all (FaceUniter's facesToSew)
        ShapeUpgrade_UnifySameDomain faces(shape.shape, Standard_False, Standard_True, Standard_False);
        faces.Build();
        const occ::handle<BRepTools_History> seen = faces.History();
        bool merged = false;
        for (int i = 1; i <= in.of[2].Extent() && !merged; ++i) {
            const TopoDS_Shape& f = in.of[2](i);
            merged = !seen.IsNull() && (seen->IsRemoved(f) || !seen->Modified(f).IsEmpty());
        }
        if (!merged) {
            return unchanged();
        }
        NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> keep;
        for (TopExp_Explorer fx(shape.shape, TopAbs_FACE); fx.More(); fx.Next()) {
            const TopoDS_Face& face = TopoDS::Face(fx.Current());
            for (TopExp_Explorer ex(face, TopAbs_EDGE); ex.More(); ex.Next()) {
                const TopoDS_Edge& edge = TopoDS::Edge(ex.Current());
                TopLoc_Location location;
                Standard_Real first = 0.0;
                Standard_Real last = 0.0;
                const occ::handle<Geom_Curve> curve = BRep_Tool::Curve(edge, location, first, last);
                const bool conic = !curve.IsNull() && curve->IsKind(STANDARD_TYPE(Geom_Conic));
                if (conic || BRep_Tool::IsClosed(edge, face)) {
                    for (TopExp_Explorer vx(edge, TopAbs_VERTEX); vx.More(); vx.Next()) {
                        keep.Add(vx.Current());
                    }
                }
            }
        }
        ShapeUpgrade_UnifySameDomain unify(shape.shape, Standard_True, Standard_True, Standard_False);
        unify.KeepShapes(keep);
        unify.Build();
        const TopoDS_Shape result = unify.Shape();
        if (result.IsNull() || closedShells(result) != closedShells(shape.shape)) {
            return unchanged();
        }
        const Maps res(result);
        const occ::handle<BRepTools_History> h = unify.History();
        Runs runs;
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                const TopoDS_Shape& s = in.of[k](i);
                const int same = res.of[k].FindIndex(s);
                if (same > 0) {
                    runs.link(0, k, i, Same, k, same);
                }
                if (h.IsNull()) {
                    continue;
                }
                for (const TopoDS_Shape& x : h->Modified(s)) {
                    runs.to(res, 0, k, i, Modified, x);
                }
                for (const TopoDS_Shape& x : h->Generated(s)) {
                    runs.to(res, 0, k, i, Generated, x);
                }
            }
        }
        return made(result, runs);
    }
    catch (const Standard_Failure&) {
        return unchanged();
    }
}

// ---------------------------------------------------- Projected Curve

namespace {

// The most two pieces of a loop may turn where they meet and still be one
// smooth curve, in degrees, and how far that curve may stray from them, in
// mm. Its points are kSmoothSpacing mm apart at first,
// half as far each time it strays, a loop of more than kSmoothMost staying
// in its pieces; one flat to within kSmoothStray stays in its pieces too.
constexpr double kSmoothJoin = 1.0;
constexpr double kSmoothStray = 1e-3;
constexpr double kSmoothSpacing = 8.0;
constexpr size_t kSmoothMost = 8192;

// `count` points along `e` at even lengths, start to end as its wire runs:
// in one pass (samplesOf measures from the start for every point)
std::vector<gp_Pnt> evenly(const TopoDS_Edge& e, int count)
{
    BRepAdaptor_Curve c(e);
    std::vector<double> params;
    GCPnts_UniformAbscissa even(c, count, Precision::Confusion());
    if (even.IsDone() && even.NbPoints() == count) {
        for (int i = 1; i <= count; ++i) {
            params.push_back(even.Parameter(i));
        }
    }
    else {
        const double a = c.FirstParameter();
        const double b = c.LastParameter();
        for (int i = 0; i < count; ++i) {
            params.push_back(a + (b - a) * i / (count - 1));
        }
    }
    std::vector<gp_Pnt> at;
    at.reserve(params.size());
    for (double u : params) {
        at.push_back(c.Value(u));
    }
    if (e.Orientation() == TopAbs_REVERSED) {
        std::reverse(at.begin(), at.end());
    }
    return at;
}

// A closed wire whose pieces meet without a corner, as one smooth closed edge: where two sketches' curves cross in a loop
// smooth all round and not flat (a circle and a wave), the section comes in
// pieces, each approximated apart, whose ends meet a hair off tangent (a
// tenth of a degree), and a sweep along them cannot join its end to its
// start (the pipe gives each edge a frame of its own). Their points at even
// lengths are interpolated as one periodic B-spline, kept only where it
// passes within kSmoothStray of the pieces halfway between each two points,
// with points closer together until it does. A loop with a corner (more than
// kSmoothJoin) stays in its pieces, as it is drawn, and so does a flat one,
// which sweeps as it is: its arcs stay arcs. Null where it stays.
TopoDS_Edge smoothLoop(const TopoDS_Wire& wire)
{
    std::vector<TopoDS_Edge> edges;
    for (BRepTools_WireExplorer x(wire); x.More(); x.Next()) {
        edges.push_back(x.Current());
    }
    if (edges.size() < 2 || !BRep_Tool::IsClosed(wire)) {
        return TopoDS_Edge();
    }
    try {
        if (BRepLib_FindSurface(wire, kSmoothStray, /*OnlyPlane=*/Standard_True).Found()) {
            return TopoDS_Edge();
        }
        // the way a piece leaves its start or reaches its end, as the wire runs
        auto way = [](const TopoDS_Edge& e, bool atEnd) {
            BRepAdaptor_Curve c(e);
            const bool reversed = e.Orientation() == TopAbs_REVERSED;
            const double t = (atEnd != reversed) ? c.LastParameter() : c.FirstParameter();
            const gp_Vec v = tangentOf(c, t);
            return reversed ? v.Reversed() : v;
        };
        const double most = kSmoothJoin * M_PI / 180.0;
        for (size_t i = 0; i < edges.size(); ++i) {
            if (way(edges[i], true).Angle(way(edges[(i + 1) % edges.size()], false)) > most) {
                return TopoDS_Edge();
            }
        }
        std::vector<double> lengths;
        for (const TopoDS_Edge& e : edges) {
            lengths.push_back(lengthOf(e));
        }
        for (double spacing = kSmoothSpacing;; spacing /= 2.0) {
            // each piece's points, and halfway between each two the point
            // `halves` holds: halves[k] lies between points k and k + 1
            std::vector<gp_Pnt> points;
            std::vector<gp_Pnt> halves;
            for (size_t i = 0; i < edges.size(); ++i) {
                const int spans = std::max(4, static_cast<int>(std::ceil(lengths[i] / spacing)));
                if (points.size() + spans > kSmoothMost) {
                    return TopoDS_Edge();
                }
                const std::vector<gp_Pnt> fine = evenly(edges[i], 2 * spans + 1);
                for (int k = 0; k < 2 * spans; k += 2) {
                    points.push_back(fine[k]);
                    halves.push_back(fine[k + 1]);
                }
            }
            // each point's parameter its length along the polygon, round to
            // the first again
            const int n = static_cast<int>(points.size());
            occ::handle<NCollection_HArray1<gp_Pnt>> through = new NCollection_HArray1<gp_Pnt>(1, n);
            occ::handle<NCollection_HArray1<double>> params = new NCollection_HArray1<double>(1, n + 1);
            double u = 0.0;
            for (int i = 0; i < n; ++i) {
                through->SetValue(i + 1, points[i]);
                params->SetValue(i + 1, u);
                const double chord = points[i].Distance(points[(i + 1) % n]);
                if (chord <= Precision::Confusion()) {
                    return TopoDS_Edge();
                }
                u += chord;
            }
            params->SetValue(n + 1, u);
            GeomAPI_Interpolate interp(through, params, Standard_True, Precision::Confusion());
            interp.Perform();
            if (!interp.IsDone()) {
                return TopoDS_Edge();
            }
            const occ::handle<Geom_BSplineCurve> curve = interp.Curve();
            bool near = true;
            for (int k = 0; k < n && near; ++k) {
                const double a = params->Value(k + 1);
                const double b = params->Value(k + 2);
                GeomAPI_ProjectPointOnCurve on(halves[k], curve, a, b);
                const double off = on.NbPoints() > 0 ? on.LowerDistance()
                                                     : halves[k].Distance(curve->Value(0.5 * (a + b)));
                near = off <= kSmoothStray;
            }
            if (near) {
                BRepBuilderAPI_MakeEdge edge(curve);
                return edge.IsDone() ? edge.Edge() : TopoDS_Edge();
            }
        }
    }
    catch (const Standard_Failure&) {
        return TopoDS_Edge();
    }
}

}  // namespace

// features.projected: where the curves of two sketches on planes that are
// not parallel, each swept square to its own plane, cross. Each curve
// swept once, only sweeps whose boxes meet sectioned; a section of swept
// splines (straight bits, degree 1) taken again from the two sweeps'
// surfaces crossed (GeomAPI_IntSS) and trimmed to the section's ends;
// each piece turned the way the first sketch's curve under it runs; the
// pieces joined into wires as Part.sortEdges joins them. Inputs: 0 the
// first sketch's curves, 1 the second's; each edge made generated by the
// two curves it lies over.
Made projected_made(
    const Shape& a,
    std::array<double, 3> na,
    const Shape& b,
    std::array<double, 3> nb,
    const CancelFlag& cancel
)
{
    const gp_Vec va(na[0], na[1], na[2]);
    const gp_Vec vb(nb[0], nb[1], nb[2]);
    if (va.Crossed(vb).Magnitude() < 1e-6) {
        cad_said::said(cad_said::words("occt-fills-the-two-sketches-are-on-parallel"));
    }
    Bnd_Box box = boxOf(a.shape);
    box.Add(boxOf(b.shape));
    const double reach = diagonalOf(box) + 10.0;

    struct Swept {
        TopoDS_Edge edge;
        int index;
        TopoDS_Face face;
        Bnd_Box box;
    };
    auto swept = [&](const TopoDS_Shape& s, const gp_Vec& n) {
        std::vector<Swept> out;
        ShapeMap m;
        TopExp::MapShapes(s, TopAbs_EDGE, m);
        for (int i = 1; i <= m.Extent(); ++i) {
            const TopoDS_Edge e = TopoDS::Edge(m(i));
            gp_Trsf t;
            t.SetTranslation(-n * reach);
            const TopoDS_Shape moved = e.Moved(TopLoc_Location(t));
            BRepPrimAPI_MakePrism prism(moved, n * (2 * reach));
            ShapeMap faces;
            TopExp::MapShapes(prism.Shape(), TopAbs_FACE, faces);
            if (faces.Extent() < 1) {
                continue;
            }
            Bnd_Box bb = boxOf(prism.Shape());
            bb.Enlarge(1e-4);
            out.push_back({e, i, TopoDS::Face(faces(1)), bb});
        }
        return out;
    };
    const std::vector<Swept> mine = swept(a.shape, va);
    const std::vector<Swept> others = swept(b.shape, vb);

    struct Found {
        TopoDS_Edge edge;
        int from_a;
        int from_b;
    };
    // each two sweeps that meet crossed on their own (the section changes
    // neither), side by side, what they make kept in the pairs' order; one
    // that fails is thrown where its turn comes
    std::vector<std::pair<const Swept*, const Swept*>> pairs;
    for (const Swept& sa : mine) {
        for (const Swept& sb : others) {
            if (boxesMeet(sa.box, sb.box)) {
                pairs.emplace_back(&sa, &sb);
            }
        }
    }
    const auto cross = [&](const Swept& sa, const Swept& sb) {
        std::vector<Found> made;
        stopIfCancelled(cancel);
        BRepAlgoAPI_Section section;
        section.SetRunParallel(Standard_True);
        section.SetNonDestructive(Standard_True);
        NCollection_List<TopoDS_Shape> args, tools;
        args.Append(sa.face);
        tools.Append(sb.face);
        section.SetArguments(args);
        section.SetTools(tools);
        occ::handle<Progress> progress = new Progress(cancel);
        section.Build(progress->Start());
        stopIfCancelled(cancel);
        if (!section.IsDone()) {
            return made;
        }
        bool smoothTried = false;
        std::vector<occ::handle<Geom_Curve>> smooth;
        ShapeMap edges;
        TopExp::MapShapes(section.Shape(), TopAbs_EDGE, edges);
        for (int j = 1; j <= edges.Extent(); ++j) {
            TopoDS_Edge edge = TopoDS::Edge(edges(j));
            BRepAdaptor_Curve adapt(edge);
            if (adapt.GetType() == GeomAbs_BSplineCurve) {
                const occ::handle<Geom_BSplineCurve> spline = adapt.BSpline();
                if (spline->Degree() == 1 && spline->NbPoles() > 2) {
                    if (!smoothTried) {
                        smoothTried = true;
                        try {
                            GeomAPI_IntSS intersector(surfaceOf(sa.face), surfaceOf(sb.face), 1e-7);
                            if (intersector.IsDone()) {
                                for (int k = 1; k <= intersector.NbLines(); ++k) {
                                    smooth.push_back(intersector.Line(k));
                                }
                            }
                        }
                        catch (const Standard_Failure&) {
                            smooth.clear();
                        }
                    }
                    const TopoDS_Edge s = smoothed(edge, smooth);
                    if (!s.IsNull()) {
                        edge = s;
                    }
                }
            }
            made.push_back({along(edge, sa.edge, va), sa.index, sb.index});
        }
        return made;
    };
    std::vector<std::vector<Found>> each(pairs.size());
    std::vector<std::exception_ptr> failed(pairs.size());
    OSD_Parallel::For(
        0,
        static_cast<int>(pairs.size()),
        [&](int i) {
            const size_t k = static_cast<size_t>(i);
            try {
                each[k] = cross(*pairs[k].first, *pairs[k].second);
            }
            catch (...) {
                failed[k] = std::current_exception();
            }
        },
        pairs.size() < 2
    );
    std::vector<Found> found;
    for (size_t k = 0; k < pairs.size(); ++k) {
        if (failed[k]) {
            std::rethrow_exception(failed[k]);
        }
        found.insert(found.end(), each[k].begin(), each[k].end());
    }
    if (found.empty()) {
        cad_said::said(cad_said::words("occt-fills-the-sketches-curves-do-not-cross"));
    }
    std::list<Tagged> left;
    for (size_t k = 0; k < found.size(); ++k) {
        left.push_back({found[k].edge, static_cast<int>(k)});
    }
    std::vector<TopoDS_Shape> wires;
    std::vector<std::vector<int>> tags;
    while (!left.empty()) {
        const std::list<Tagged> run = sortChain(Precision::Confusion(), left);
        BRepBuilderAPI_MakeWire mk;
        std::vector<int> t;
        for (const Tagged& e : run) {
            mk.Add(e.edge);
            t.push_back(e.tag);
        }
        wires.push_back(mk.Wire());
        tags.push_back(t);
    }
    // a loop smooth all round is one smooth closed edge
    std::vector<bool> smoothed(wires.size(), false);
    for (size_t w = 0; w < wires.size(); ++w) {
        const TopoDS_Edge one = smoothLoop(TopoDS::Wire(wires[w]));
        if (!one.IsNull()) {
            wires[w] = BRepBuilderAPI_MakeWire(one).Wire();
            smoothed[w] = true;
        }
    }
    const TopoDS_Shape out = compoundOf(wires);
    const Maps result(out);
    Runs runs;
    // each wire's edges in the order they were added, each from the pair
    // its piece came from (found again by its middle where MakeWire made
    // it anew)
    for (size_t w = 0; w < wires.size(); ++w) {
        std::vector<TopoDS_Edge> edges;
        for (TopoDS_Iterator it(wires[w]); it.More(); it.Next()) {
            edges.push_back(TopoDS::Edge(it.Value()));
        }
        for (const TopoDS_Edge& e : edges) {
            const int j = result.of[1].FindIndex(e);
            if (j <= 0) {
                continue;
            }
            // a smoothed loop's one edge is made from every pair its pieces were
            if (smoothed[w]) {
                std::set<std::pair<int, int>> from;
                for (int tag : tags[w]) {
                    from.insert({0, found[tag].from_a});
                    from.insert({1, found[tag].from_b});
                }
                for (const auto& [input, edge] : from) {
                    runs.link(input, 1, edge, Generated, 1, j);
                }
                continue;
            }
            const gp_Pnt mid = middleOf(e);
            int best = -1;
            double nearest = 1e300;
            for (int tag : tags[w]) {
                const double d = distanceTo(found[tag].edge, mid);
                if (d < nearest) {
                    nearest = d;
                    best = tag;
                }
            }
            if (best < 0) {
                continue;
            }
            runs.link(0, 1, found[best].from_a, Generated, 1, j);
            runs.link(1, 1, found[best].from_b, Generated, 1, j);
        }
    }
    return made(out, runs);
}

// --------------------------------------------------------------- Velar

// For Velarium's round (velarium.round_of, ported in Rust): each child
// edge's start and end (its parameter's), its length, and nine points
// along it at its parameter's eighths, start to end: 34 numbers an edge.
std::unique_ptr<std::vector<double>> edge_facts(const Shape& edges)
{
    auto out = std::make_unique<std::vector<double>>();
    for (const TopoDS_Shape& s : childrenOf(edges.shape)) {
        ShapeMap m;
        TopExp::MapShapes(s, TopAbs_EDGE, m);
        if (m.Extent() < 1) {
            cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
        }
        const TopoDS_Edge e = TopoDS::Edge(m(1));
        BRepAdaptor_Curve c(e);
        const double a = c.FirstParameter();
        const double b = c.LastParameter();
        auto push = [&](const gp_Pnt& p) {
            out->push_back(p.X());
            out->push_back(p.Y());
            out->push_back(p.Z());
        };
        auto at = [&](double t) {
            BRepLProp_CLProps prop(c, t, 0, Precision::Confusion());
            return prop.Value();
        };
        push(at(a));
        push(at(b));
        out->push_back(lengthOf(e));
        for (int k = 0; k <= 8; ++k) {
            push(at(a + (b - a) * k / 8.0));
        }
    }
    return out;
}

// velarium.sides_of's sampling, the round already made: each edge (a
// child, in the round's order) its `counts` points at even lengths with
// their parameters, turned where `against` says; its B-spline's inner
// knots and degree; where it has a face (`face_of`, a child of `faces`),
// the face's normal at each point and the way into it (`_into`), and its
// second fundamental form where `orders` asks curvature (2).
VelarSides velar_sides(
    const Shape& edges,
    const Shape& faces,
    rust::Slice<const int32_t> face_of,
    rust::Slice<const uint8_t> orders,
    rust::Slice<const uint8_t> against,
    rust::Slice<const uint32_t> counts
)
{
    const std::vector<TopoDS_Shape> children = childrenOf(edges.shape);
    const std::vector<TopoDS_Shape> beside = childrenOf(faces.shape);
    VelarSides out;
    out.counts = std::make_unique<std::vector<uint32_t>>();
    out.points = std::make_unique<std::vector<double>>();
    out.params = std::make_unique<std::vector<double>>();
    out.knot_counts = std::make_unique<std::vector<uint32_t>>();
    out.knots = std::make_unique<std::vector<double>>();
    out.degrees = std::make_unique<std::vector<uint32_t>>();
    out.normals = std::make_unique<std::vector<double>>();
    out.beside = std::make_unique<std::vector<double>>();
    out.forms = std::make_unique<std::vector<double>>();
    // each edge's points along it, side by side first: each is measured on a
    // curve of its own, as it was one after another, so they are the same
    // points; a failure is thrown where its edge comes
    struct Sampled {
        TopoDS_Edge edge;
        std::vector<gp_Pnt> run;
        std::vector<double> params;
        std::optional<double> length;
        std::exception_ptr failed;
    };
    std::vector<Sampled> sampled(children.size());
    for (size_t k = 0; k < children.size(); ++k) {
        ShapeMap m;
        TopExp::MapShapes(children[k], TopAbs_EDGE, m);
        if (m.Extent() >= 1) {
            sampled[k].edge = TopoDS::Edge(m(1));
        }
    }
    const auto sample = [&](int i) {
        const size_t k = static_cast<size_t>(i);
        Sampled& s = sampled[k];
        if (s.edge.IsNull()) {
            return;
        }
        try {
            s.length = samplesOf(s.edge, static_cast<int>(k < counts.size() ? counts[k] : 129), s.run, s.params);
        }
        catch (...) {
            s.failed = std::current_exception();
        }
    };
    OSD_Parallel::For(0, static_cast<int>(children.size()), sample, children.size() < 2);
    for (size_t k = 0; k < children.size(); ++k) {
        if (sampled[k].edge.IsNull()) {
            cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
        }
        if (sampled[k].failed) {
            std::rethrow_exception(sampled[k].failed);
        }
        const TopoDS_Edge edge = sampled[k].edge;
        std::vector<gp_Pnt> run = std::move(sampled[k].run);
        std::vector<double> params = std::move(sampled[k].params);
        if (k < against.size() && against[k]) {
            std::reverse(run.begin(), run.end());
            std::reverse(params.begin(), params.end());
        }
        out.counts->push_back(static_cast<uint32_t>(run.size()));
        for (size_t i = 0; i < run.size(); ++i) {
            out.points->push_back(run[i].X());
            out.points->push_back(run[i].Y());
            out.points->push_back(run[i].Z());
            out.params->push_back(params[i]);
        }
        // _pieces: a B-spline's knots strictly inside the edge's range
        BRepAdaptor_Curve c(edge);
        uint32_t inner = 0;
        uint32_t degree = 0;
        if (c.GetType() == GeomAbs_BSplineCurve) {
            const occ::handle<Geom_BSplineCurve> spline = c.BSpline();
            const double lo = std::min(c.FirstParameter(), c.LastParameter());
            const double hi = std::max(c.FirstParameter(), c.LastParameter());
            const double margin = 1e-9 * (hi - lo);
            for (int i = 1; i <= spline->NbKnots(); ++i) {
                const double t = spline->Knot(i);
                if (lo + margin < t && t < hi - margin) {
                    out.knots->push_back(t);
                    ++inner;
                }
            }
            degree = static_cast<uint32_t>(spline->Degree());
        }
        out.knot_counts->push_back(inner);
        out.degrees->push_back(degree);
        const int32_t f = k < face_of.size() ? face_of[k] : -1;
        if (f < 0 || static_cast<size_t>(f) >= beside.size()) {
            continue;
        }
        const TopoDS_Face face = TopoDS::Face(beside[f]);
        const uint8_t order = k < orders.size() ? orders[k] : 1;
        const occ::handle<Geom_Surface> surf = surfaceOf(face);
        const std::optional<double>& length = sampled[k].length;
        const double way = into(edge, face, length);
        // _on_face: the edge's own curve on the face where it is one of
        // the face's, a point it puts off the surface projected after all
        Standard_Real first = 0.0, last = 0.0;
        occ::handle<Geom2d_Curve> pcurve;
        try {
            pcurve = BRep_Tool::CurveOnSurface(edge, face, first, last);
        }
        catch (const Standard_Failure&) {
            pcurve.Nullify();
        }
        const double near =
            1e-6 * std::max(length ? *length : GCPnts_AbscissaPoint::Length(c, Precision::Confusion()), 1.0);
        // one analysis of the surface for all the points: it
        // keeps its boxes and its projector, which give the same answers as
        // a fresh one's (`parameterOn`), where making them again for each
        // point approximated an offset surface's bounding isos 129 times
        // (seconds on a wing skin's offset)
        std::unique_ptr<ShapeAnalysis_Surface> analysis;
        for (size_t i = 0; i < run.size(); ++i) {
            const double t = params[i];
            const gp_Pnt& p = run[i];
            gp_Pnt2d uv;
            bool have = false;
            if (!pcurve.IsNull()) {
                const gp_Pnt2d q = pcurve->Value(t);
                if (surf->Value(q.X(), q.Y()).Distance(p) <= near) {
                    uv = q;
                    have = true;
                }
            }
            if (!have) {
                if (!analysis) {
                    analysis = std::make_unique<ShapeAnalysis_Surface>(surf);
                }
                uv = analysis->ValueOfUV(p, Precision::Confusion());
            }
            const gp_Dir n = faceNormal(face, uv.X(), uv.Y());
            out.normals->push_back(n.X());
            out.normals->push_back(n.Y());
            out.normals->push_back(n.Z());
            gp_Vec bv = gp_Vec(n).Crossed(tangentOf(c, t));
            if (bv.Magnitude() > 1e-12) {
                bv *= way / bv.Magnitude();
            }
            out.beside->push_back(bv.X());
            out.beside->push_back(bv.Y());
            out.beside->push_back(bv.Z());
            if (order >= 2) {
                for (double w : formOf(surf, uv.X(), uv.Y(), gp_Vec(n))) {
                    out.forms->push_back(w);
                }
            }
        }
    }
    return out;
}

// velarium._samples' points of one edge (a guide curve's), `count` of
// them at even lengths.
std::unique_ptr<std::vector<double>> edge_samples(const Shape& edge, uint32_t count)
{
    ShapeMap m;
    TopExp::MapShapes(edge.shape, TopAbs_EDGE, m);
    if (m.Extent() < 1) {
        cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
    }
    std::vector<gp_Pnt> points;
    std::vector<double> params;
    samplesOf(TopoDS::Edge(m(1)), static_cast<int>(std::max<uint32_t>(count, 2)), points, params);
    auto out = std::make_unique<std::vector<double>>();
    for (const gp_Pnt& p : points) {
        out->push_back(p.X());
        out->push_back(p.Y());
        out->push_back(p.Z());
    }
    return out;
}

// velarium.surface_of and face_on: Velarium's surface (`degree` both
// ways, `nu` by `nv` poles row by row, its knots in full) as OCCT's
// B-spline surface, and a face on it bounded by copies of the edges (each
// child, in the round's order); where the fill runs free (`free`: runs of
// five, the side it comes after and the parameters it goes from and to),
// by its own curves across the parameter square, joined within the
// fill's reach. The face fixed (ShapeFix, 1e-7, 1e-7, 1e-3), refused
// where that leaves it invalid, off its surface or bigger than it, and
// turned to face the way the first face beside it does (`face_of`, a
// child of `faces`); `settled`, the first it does not stand square to.
// Inputs: the edges' children; each face edge linked
// to the edge it lies along (velarium.named_from), the face generated by
// every edge.
Made velar_face_made(
    rust::Slice<const double> poles,
    uint32_t nu,
    uint32_t nv,
    rust::Slice<const double> knots_u,
    rust::Slice<const double> knots_v,
    uint32_t degree,
    const Shape& edges,
    rust::Slice<const double> free,
    const Shape& faces,
    rust::Slice<const int32_t> face_of,
    bool settled
)
{
    if (nu < 2 || nv < 2 || poles.size() != static_cast<size_t>(nu) * nv * 3) {
        cad_said::said(cad_said::words("occt-fills-velarium-gave-no-surface"));
    }
    NCollection_Array2<gp_Pnt> net(1, static_cast<int>(nu), 1, static_cast<int>(nv));
    for (uint32_t i = 0; i < nu; ++i) {
        for (uint32_t j = 0; j < nv; ++j) {
            const size_t at = (static_cast<size_t>(i) * nv + j) * 3;
            net.SetValue(static_cast<int>(i) + 1, static_cast<int>(j) + 1, gp_Pnt(poles[at], poles[at + 1], poles[at + 2]));
        }
    }
    auto distinct = [](rust::Slice<const double> full, std::vector<double>& knots, std::vector<int>& mults) {
        for (double k : full) {
            if (!knots.empty() && std::abs(k - knots.back()) < 1e-12) {
                ++mults.back();
            }
            else {
                knots.push_back(k);
                mults.push_back(1);
            }
        }
    };
    std::vector<double> uk, vk;
    std::vector<int> um, vm;
    distinct(knots_u, uk, um);
    distinct(knots_v, vk, vm);
    NCollection_Array1<double> uknots(1, static_cast<int>(uk.size()));
    NCollection_Array1<double> vknots(1, static_cast<int>(vk.size()));
    NCollection_Array1<int> umults(1, static_cast<int>(um.size()));
    NCollection_Array1<int> vmults(1, static_cast<int>(vm.size()));
    for (size_t i = 0; i < uk.size(); ++i) {
        uknots.SetValue(static_cast<int>(i) + 1, uk[i]);
        umults.SetValue(static_cast<int>(i) + 1, um[i]);
    }
    for (size_t i = 0; i < vk.size(); ++i) {
        vknots.SetValue(static_cast<int>(i) + 1, vk[i]);
        vmults.SetValue(static_cast<int>(i) + 1, vm[i]);
    }
    const occ::handle<Geom_BSplineSurface> srf = new Geom_BSplineSurface(
        net,
        uknots,
        vknots,
        umults,
        vmults,
        static_cast<int>(degree),
        static_cast<int>(degree),
        Standard_False,
        Standard_False
    );

    const std::vector<TopoDS_Shape> inputs = childrenOf(edges.shape);
    std::vector<TopoDS_Edge> loop;
    for (const TopoDS_Shape& s : inputs) {
        ShapeMap m;
        TopExp::MapShapes(s, TopAbs_EDGE, m);
        if (m.Extent() < 1) {
            cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
        }
        loop.push_back(TopoDS::Edge(m(1)));
    }
    const std::string noFace = cad_said::words("occt-fills-the-fill-makes-no-face-within");
    TopoDS_Face face;
    if (!free.empty()) {
        std::vector<TopoDS_Shape> parts;
        for (const TopoDS_Edge& e : loop) {
            if (lengthOf(e) > 1e-9) {
                parts.push_back(BRepBuilderAPI_Copy(e).Shape());
            }
        }
        struct Gap {
            int after;
            gp_Pnt2d from, to;
        };
        std::vector<Gap> gaps;
        for (size_t i = 0; i + 4 < free.size(); i += 5) {
            gaps.push_back({static_cast<int>(free[i]), gp_Pnt2d(free[i + 1], free[i + 2]), gp_Pnt2d(free[i + 3], free[i + 4])});
        }
        std::stable_sort(gaps.begin(), gaps.end(), [](const Gap& x, const Gap& y) { return x.after > y.after; });
        for (const Gap& g : gaps) {
            const size_t at = std::min(parts.size(), static_cast<size_t>(std::max(g.after + 1, 0)));
            parts.insert(parts.begin() + static_cast<long>(at), lineOn(srf, g.from, g.to));
        }
        occ::handle<NCollection_HSequence<TopoDS_Shape>> hEdges = new NCollection_HSequence<TopoDS_Shape>();
        for (TopExp_Explorer x(compoundOf(parts), TopAbs_EDGE); x.More(); x.Next()) {
            hEdges->Append(x.Current());
        }
        const occ::handle<NCollection_HSequence<TopoDS_Shape>> hWires =
            ShapeAnalysis_FreeBounds::ConnectEdgesToWires(hEdges, 1e-2, Standard_False);
        if (hWires.IsNull() || hWires->Length() != 1) {
            cad_said::said(noFace);
        }
        BRepBuilderAPI_MakeFace mk(srf, TopoDS::Wire(hWires->Value(1)));
        if (!mk.IsDone()) {
            cad_said::said(noFace);
        }
        face = mk.Face();
    }
    else {
        BRepBuilderAPI_MakeWire mw;
        for (const TopoDS_Edge& e : loop) {
            mw.Add(TopoDS::Edge(BRepBuilderAPI_Copy(e).Shape()));
        }
        if (!mw.IsDone()) {
            cad_said::said(noFace);
        }
        BRepBuilderAPI_MakeFace mk(srf, mw.Wire());
        if (!mk.IsDone()) {
            cad_said::said(noFace);
        }
        face = mk.Face();
    }
    // face.fix(1e-7, 1e-7, 1e-3) (TopoShape::fix, TopoShape.cpp:3447)
    {
        ShapeFix_Shape fix(face);
        fix.SetPrecision(1e-7);
        fix.SetMinTolerance(1e-7);
        fix.SetMaxTolerance(1e-3);
        fix.Perform();
        fix.FixWireTool()->Perform();
        fix.FixFaceTool()->Perform();
        const TopoDS_Shape fixed = fix.Shape();
        if (fixed.IsNull() || fixed.ShapeType() != TopAbs_FACE) {
            cad_said::said(noFace);
        }
        face = TopoDS::Face(fixed);
    }
    {
        BRepCheck_Analyzer check(face);
        const occ::handle<Geom_BSplineSurface> on = occ::down_cast<Geom_BSplineSurface>(surfaceOf(face));
        GProp_GProps props;
        BRepGProp::SurfaceProperties(face, props);
        GProp_GProps whole;
        BRepGProp::SurfaceProperties(BRepBuilderAPI_MakeFace(srf, Precision::Confusion()).Face(), whole);
        if (!check.IsValid() || on.IsNull() || on->NbUPoles() != srf->NbUPoles() || !(props.Mass() > 0)
            || props.Mass() > whole.Mass() * 1.001) {
            cad_said::said(noFace);
        }
    }
    constexpr double SQUARE = 1e-6;
    const std::vector<TopoDS_Shape> beside = childrenOf(faces.shape);
    for (size_t k = 0; k < loop.size(); ++k) {
        const int32_t f = k < face_of.size() ? face_of[k] : -1;
        if (f < 0 || static_cast<size_t>(f) >= beside.size()) {
            continue;
        }
        const gp_Pnt p = middleOf(loop[k]);
        const gp_Pnt2d mine = parameterOn(surfaceOf(face), p);
        const TopoDS_Face other = TopoDS::Face(beside[f]);
        const gp_Pnt2d theirs = parameterOn(surfaceOf(other), p);
        const gp_Dir a = faceNormal(face, mine.X(), mine.Y());
        const gp_Dir b = faceNormal(other, theirs.X(), theirs.Y());
        const double with = a.Dot(b);
        // a face it stands square to says neither way: rounding picked the
        // side for it, so the last digits of a sketch turned the fill over. The next edge's face says, and with none that does
        // it faces as it was built, as a skin does
        if (settled && std::abs(with) <= SQUARE) {
            continue;
        }
        if (with < 0) {
            face.Reverse();
        }
        break;
    }
    // velarium.named_from: each face edge from the loop edge it lies
    // along, by its middle (the fill's own curves where it runs free come
    // of none); the face from every edge
    const Maps result(face);
    Runs runs;
    double longest = 0.0;
    for (const TopoDS_Edge& e : loop) {
        longest = std::max(longest, lengthOf(e));
    }
    const double reach = 1e-3 * std::max(1.0, longest);
    std::vector<Maps> ins;
    for (const TopoDS_Shape& s : inputs) {
        ins.emplace_back(s);
    }
    for (int j = 1; j <= result.of[1].Extent(); ++j) {
        const TopoDS_Edge& mine = TopoDS::Edge(result.of[1](j));
        if (BRep_Tool::Degenerated(mine)) {
            continue;
        }
        const gp_Pnt p = middleOf(mine);
        int best = -1;
        double nearest = 1e300;
        for (size_t k = 0; k < loop.size(); ++k) {
            const double d = distanceTo(loop[k], p);
            if (d < nearest) {
                nearest = d;
                best = static_cast<int>(k);
            }
        }
        if (best >= 0 && nearest <= reach) {
            const int from = ins[best].of[1].FindIndex(loop[best]);
            if (from > 0) {
                runs.link(static_cast<uint32_t>(best), 1, from, Modified, 1, j);
            }
        }
    }
    for (size_t k = 0; k < inputs.size(); ++k) {
        const int from = ins[k].of[1].FindIndex(loop[k]);
        if (from > 0) {
            for (int f = 1; f <= result.of[2].Extent(); ++f) {
                runs.link(static_cast<uint32_t>(k), 1, from, Generated, 2, f);
            }
        }
        for (int i = 1; i <= ins[k].of[0].Extent(); ++i) {
            const gp_Pnt q = BRep_Tool::Pnt(TopoDS::Vertex(ins[k].of[0](i)));
            for (int v = 1; v <= result.of[0].Extent(); ++v) {
                if (BRep_Tool::Pnt(TopoDS::Vertex(result.of[0](v))).Distance(q) <= reach) {
                    runs.link(static_cast<uint32_t>(k), 0, i, Modified, 0, v);
                }
            }
        }
    }
    return made(face, runs);
}

namespace {

// A surface from Velarium's net: `degree` both ways, `nu` by `nv` poles row
// by row, its knots in full.
occ::handle<Geom_BSplineSurface> surfaceOfNet(
    const double* poles,
    uint32_t nu,
    uint32_t nv,
    const double* ku,
    size_t nku,
    const double* kv,
    size_t nkv,
    uint32_t degree
)
{
    NCollection_Array2<gp_Pnt> net(1, static_cast<int>(nu), 1, static_cast<int>(nv));
    for (uint32_t i = 0; i < nu; ++i) {
        for (uint32_t j = 0; j < nv; ++j) {
            const size_t at = (static_cast<size_t>(i) * nv + j) * 3;
            net.SetValue(static_cast<int>(i) + 1, static_cast<int>(j) + 1, gp_Pnt(poles[at], poles[at + 1], poles[at + 2]));
        }
    }
    auto distinct = [](const double* full, size_t n, std::vector<double>& knots, std::vector<int>& mults) {
        for (size_t i = 0; i < n; ++i) {
            if (!knots.empty() && std::abs(full[i] - knots.back()) < 1e-12) {
                ++mults.back();
            }
            else {
                knots.push_back(full[i]);
                mults.push_back(1);
            }
        }
    };
    std::vector<double> uk, vk;
    std::vector<int> um, vm;
    distinct(ku, nku, uk, um);
    distinct(kv, nkv, vk, vm);
    NCollection_Array1<double> uknots(1, static_cast<int>(uk.size()));
    NCollection_Array1<double> vknots(1, static_cast<int>(vk.size()));
    NCollection_Array1<int> umults(1, static_cast<int>(um.size()));
    NCollection_Array1<int> vmults(1, static_cast<int>(vm.size()));
    for (size_t i = 0; i < uk.size(); ++i) {
        uknots.SetValue(static_cast<int>(i) + 1, uk[i]);
        umults.SetValue(static_cast<int>(i) + 1, um[i]);
    }
    for (size_t i = 0; i < vk.size(); ++i) {
        vknots.SetValue(static_cast<int>(i) + 1, vk[i]);
        vmults.SetValue(static_cast<int>(i) + 1, vm[i]);
    }
    return new Geom_BSplineSurface(
        net,
        uknots,
        vknots,
        umults,
        vmults,
        static_cast<int>(degree),
        static_cast<int>(degree),
        Standard_False,
        Standard_False
    );
}

// A curve on a surface along one of its rows: at parameter t[i] of the curve
// it lies at (u[i], v); `t` rising.
occ::handle<Geom2d_Curve> curveOnRow(const std::vector<double>& t, const std::vector<double>& u, double v)
{
    const int n = static_cast<int>(t.size());
    auto points = new NCollection_HArray1<gp_Pnt2d>(1, n);
    auto params = new NCollection_HArray1<double>(1, n);
    for (int i = 0; i < n; ++i) {
        points->SetValue(i + 1, gp_Pnt2d(u[i], v));
        params->SetValue(i + 1, t[i]);
    }
    try {
        Geom2dAPI_Interpolate through(points, params, Standard_False, 1e-10);
        through.Perform();
        if (through.IsDone()) {
            return through.Curve();
        }
    }
    catch (const Standard_Failure&) {
    }
    // straight between its points, where they are too close to bend through
    NCollection_Array1<gp_Pnt2d> poles(1, n);
    NCollection_Array1<double> knots(1, n);
    NCollection_Array1<int> mults(1, n);
    for (int i = 0; i < n; ++i) {
        poles.SetValue(i + 1, gp_Pnt2d(u[i], v));
        knots.SetValue(i + 1, t[i]);
        mults.SetValue(i + 1, (i == 0 || i == n - 1) ? 2 : 1);
    }
    return new Geom2d_BSplineCurve(poles, knots, mults, 1);
}

// A curve on a surface along one of its columns: at parameter t[i] of the
// curve it lies at (u, v[i]); `t` rising. Nothing where its points do not
// make one.
occ::handle<Geom2d_Curve> curveOnColumn(const std::vector<double>& t, const std::vector<double>& v, double u)
{
    const int n = static_cast<int>(t.size());
    auto points = new NCollection_HArray1<gp_Pnt2d>(1, n);
    auto params = new NCollection_HArray1<double>(1, n);
    for (int i = 0; i < n; ++i) {
        points->SetValue(i + 1, gp_Pnt2d(u, v[i]));
        params->SetValue(i + 1, t[i]);
    }
    try {
        Geom2dAPI_Interpolate through(points, params, Standard_False, 1e-10);
        through.Perform();
        if (through.IsDone()) {
            return through.Curve();
        }
    }
    catch (const Standard_Failure&) {
    }
    return nullptr;
}

// A guide's curves as one curve, from `f` to `l`: its edge's own where it is
// one edge, else its edges' curves joined end to end, changed by nothing
// but rounding. Null where they do not join into one. So the side of a skin
// along a guide of several curves is one edge, as the skin's own curve
// along it was: a side has the lasting id it had, and what picked it in a
// part saved before still finds it.
occ::handle<Geom_Curve> guideAsOne(const std::vector<TopoDS_Edge>& guide, double& f, double& l)
{
    // how far apart two curves' ends may be and still join, mm
    constexpr double JOINED = 1e-6;
    try {
        if (guide.size() == 1) {
            return BRep_Tool::Curve(guide[0], f, l);
        }
        std::vector<occ::handle<Geom_BoundedCurve>> rest;
        for (const TopoDS_Edge& e : guide) {
            Standard_Real a = 0.0, b = 0.0;
            const occ::handle<Geom_Curve> c = BRep_Tool::Curve(e, a, b);
            if (c.IsNull() || b - a <= 1e-12) {
                return nullptr;
            }
            rest.push_back(new Geom_TrimmedCurve(c, a, b));
        }
        if (rest.empty()) {
            return nullptr;
        }
        GeomConvert_CompCurveToBSplineCurve all(rest.front());
        rest.erase(rest.begin());
        // more than any degree: no knot is taken out where two join, which
        // would move the curve off the guide
        constexpr int KEPT = 100;
        while (!rest.empty()) {
            bool added = false;
            for (size_t k = 0; k < rest.size() && !added; ++k) {
                if (all.Add(rest[k], JOINED, Standard_False, Standard_True, KEPT)) {
                    rest.erase(rest.begin() + static_cast<std::ptrdiff_t>(k));
                    added = true;
                }
            }
            if (!added) {
                return nullptr;
            }
        }
        const occ::handle<Geom_BSplineCurve> one = all.BSplineCurve();
        if (one.IsNull()) {
            return nullptr;
        }
        // as smooth across each join as the guide is there: a knot is left
        // out only where the curve stays where it is
        for (int k = one->LastUKnotIndex() - 1; k > one->FirstUKnotIndex(); --k) {
            int m = one->Multiplicity(k);
            while (m > 1 && one->RemoveKnot(k, m - 1, 1e-10)) {
                --m;
            }
        }
        f = one->FirstParameter();
        l = one->LastParameter();
        return one;
    }
    catch (const Standard_Failure&) {
        return nullptr;
    }
}

// How a skin's side runs along a guide's curve: the curve's parameters `t`,
// rising, and where along v the side comes nearest each.
struct SideAlong
{
    std::vector<double> t, v;
    // whether the curve's parameter rises with v
    bool rising = true;
};

// Whether a skin's side (`iso`, its own curve along v from 0 to 1) runs along
// a guide's curve (`c`, from `f` to `l`) from end to end, and how (`out`):
// not where it leaves the guide by more than `reach` or runs back along it.
// The guide may run on past the side's ends.
bool sideAlongGuide(
    const occ::handle<Geom_Curve>& iso,
    const occ::handle<Geom_Curve>& c,
    double f,
    double l,
    double reach,
    SideAlong& out
)
{
    try {
        if (c.IsNull() || l - f <= 1e-12) {
            return false;
        }
        // where along the guide each end of the side is
        double ends[2] = {f, l};
        for (int k = 0; k < 2; ++k) {
            const gp_Pnt p = iso->Value(k);
            double best = 1e300;
            for (const double t : {f, l}) {
                const double d = c->Value(t).Distance(p);
                if (d < best) {
                    best = d;
                    ends[k] = t;
                }
            }
            GeomAPI_ProjectPointOnCurve foot(p, c, f, l);
            if (foot.NbPoints() > 0 && foot.LowerDistance() < best) {
                best = foot.LowerDistance();
                ends[k] = foot.LowerDistanceParameter();
            }
            if (best > reach) {
                return false;
            }
        }
        if (std::abs(ends[1] - ends[0]) <= 1e-9 * (l - f)) {
            return false;
        }
        constexpr int STEPS = 64;
        for (int k = 0; k <= STEPS; ++k) {
            const double t = ends[0] + (ends[1] - ends[0]) * k / STEPS;
            double v = k == 0 ? 0.0 : 1.0;
            if (k > 0 && k < STEPS) {
                GeomAPI_ProjectPointOnCurve foot(c->Value(t), iso, 0.0, 1.0);
                if (foot.NbPoints() == 0 || foot.LowerDistance() > reach) {
                    return false;
                }
                v = foot.LowerDistanceParameter();
                if (v <= out.v.back() + 1e-9 || v >= 1.0 - 1e-9) {
                    return false;
                }
            }
            out.t.push_back(t);
            out.v.push_back(v);
        }
        out.rising = ends[1] > ends[0];
        if (!out.rising) {
            std::reverse(out.t.begin(), out.t.end());
            std::reverse(out.v.begin(), out.v.end());
        }
        return true;
    }
    catch (const Standard_Failure&) {
        return false;
    }
}

}  // namespace

// Velarium's skin as faces, one a patch, a shell where there
// are more. Each patch's v = 0 and v = 1 edges are copies of the curves it was
// given (`runs`: patch, 0 first or 1 last, the curve's child in `edges`, how
// many points, their parameters on the curve, where they fall along u; in the
// order of u), its u = 0 and u = 1 edges its own iso curves, shared with the
// patch beside it; a closed patch's are one seam. Curves on the surface are
// written from what Velarium says, never projected: on a surface closed round
// u a point at the seam has two places, and a projection cannot tell which.
// Turned to face the way the first face beside does. Inputs: the edges'
// children; each face edge linked to the edge it lies along, the faces to every
// edge.
Made skin_faces_made(
    rust::Slice<const uint32_t> sizes,
    rust::Slice<const double> poles,
    rust::Slice<const double> knots,
    uint32_t degree,
    bool ring,
    const Shape& edges,
    rust::Slice<const double> runs,
    const Shape& faces,
    rust::Slice<const int32_t> face_of
)
{
    const std::string noFace = cad_said::words("occt-fills-the-surface-makes-no-face-between");
    const size_t patches = sizes.size() / 5;
    if (patches == 0) {
        cad_said::said(noFace);
    }
    std::vector<occ::handle<Geom_BSplineSurface>> surfaces;
    std::vector<bool> closedPatch;
    {
        size_t atPole = 0;
        size_t atKnot = 0;
        for (size_t i = 0; i < patches; ++i) {
            const uint32_t nu = sizes[i * 5];
            const uint32_t nv = sizes[i * 5 + 1];
            const size_t nku = sizes[i * 5 + 2];
            const size_t nkv = sizes[i * 5 + 3];
            closedPatch.push_back(sizes[i * 5 + 4] != 0);
            const size_t count = static_cast<size_t>(nu) * nv * 3;
            if (nu < 2 || nv < 2 || atPole + count > poles.size() || atKnot + nku + nkv > knots.size()) {
                cad_said::said(noFace);
            }
            surfaces.push_back(surfaceOfNet(
                poles.data() + atPole,
                nu,
                nv,
                knots.data() + atKnot,
                nku,
                knots.data() + atKnot + nku,
                nkv,
                degree
            ));
            atPole += count;
            atKnot += nku + nkv;
        }
    }
    const std::vector<TopoDS_Shape> inputs = childrenOf(edges.shape);
    std::vector<TopoDS_Edge> loop;
    for (const TopoDS_Shape& s : inputs) {
        ShapeMap m;
        TopExp::MapShapes(s, TopAbs_EDGE, m);
        if (m.Extent() < 1) {
            cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
        }
        loop.push_back(TopoDS::Edge(m(1)));
    }
    struct RunData {
        int edge;
        std::vector<double> t, u;
    };
    std::vector<std::array<std::vector<RunData>, 2>> rows(patches);
    // the guide along the skin's u = 0 side and along its u = 1 side: its
    // curves among `edges`, none where the side is the skin's own
    std::array<std::vector<int>, 2> sideGuide;
    std::vector<bool> isGuide(loop.size(), false);
    for (size_t i = 0; i + 4 <= runs.size();) {
        const size_t patch = static_cast<size_t>(runs[i]);
        const size_t side = static_cast<size_t>(runs[i + 1]);
        RunData r;
        r.edge = static_cast<int>(runs[i + 2]);
        const size_t n = static_cast<size_t>(runs[i + 3]);
        i += 4;
        if (side == 2 || side == 3) {
            if (r.edge < 0 || static_cast<size_t>(r.edge) >= loop.size() || n != 0) {
                cad_said::said(noFace);
            }
            sideGuide[side - 2].push_back(r.edge);
            isGuide[static_cast<size_t>(r.edge)] = true;
            continue;
        }
        if (patch >= patches || side > 1 || i + 2 * n > runs.size() || r.edge < 0
            || static_cast<size_t>(r.edge) >= loop.size()) {
            cad_said::said(noFace);
        }
        r.t.assign(runs.begin() + static_cast<long>(i), runs.begin() + static_cast<long>(i + n));
        i += n;
        r.u.assign(runs.begin() + static_cast<long>(i), runs.begin() + static_cast<long>(i + n));
        i += n;
        rows[patch][side].push_back(std::move(r));
    }
    BRep_Builder B;
    // the curves between patches, each with its two vertices
    const size_t places = ring ? patches : patches + 1;
    struct Place {
        TopoDS_Edge edge;
        TopoDS_Vertex low, high;
        // a side that is a guide's curve: where it lies on the surface, and
        // whether its parameter rises with v (the side's own curve's does)
        occ::handle<Geom2d_Curve> on;
        bool rising = true;
    };
    std::vector<Place> between(places);
    for (size_t i = 0; i < places; ++i) {
        const bool end = i == patches;
        const occ::handle<Geom_BSplineSurface>& srf = surfaces[end ? patches - 1 : i];
        const double u = end ? 1.0 : 0.0;
        const occ::handle<Geom_Curve> iso = srf->UIso(u);
        B.MakeVertex(between[i].low, iso->Value(0.0), 1e-7);
        B.MakeVertex(between[i].high, iso->Value(1.0), 1e-7);
        B.MakeEdge(between[i].edge, iso, 1e-7);
        B.Add(between[i].edge, between[i].low.Oriented(TopAbs_FORWARD));
        B.Add(between[i].edge, between[i].high.Oriented(TopAbs_REVERSED));
        B.Range(between[i].edge, 0.0, 1.0);
    }
    auto hold = [&](const TopoDS_Vertex& v, const gp_Pnt& p) {
        const double d = BRep_Tool::Pnt(v).Distance(p);
        if (d * 1.01 > BRep_Tool::Tolerance(v)) {
            B.UpdateVertex(v, d * 1.01 + 1e-9);
        }
    };
    // a side of an open skin that runs along a guide is the guide's own
    // curve, as the ends are the curves they were given: a surface made the
    // other side of the guide is bounded by the same curve, and the two have
    // one edge there. Each one's own curve along the guide runs at its own
    // pace (a row beside a tight end is brought nearer it), so two such lay
    // within the guide's tolerance of each other and no longer as one curve,
    // and a Knit left them apart
    if (!ring) {
        // how far a skin lies from a guide it runs along, at most, mm
        constexpr double ALONG = 1e-2;
        for (int side = 0; side < 2; ++side) {
            if (sideGuide[side].empty()) {
                continue;
            }
            Place& place = between[side == 0 ? 0 : patches];
            const occ::handle<Geom_BSplineSurface>& srf = surfaces[side == 0 ? 0 : patches - 1];
            const double u = side == 0 ? 0.0 : 1.0;
            std::vector<TopoDS_Edge> guide;
            for (const int k : sideGuide[side]) {
                guide.push_back(loop[static_cast<size_t>(k)]);
            }
            Standard_Real f = 0.0, l = 0.0;
            const occ::handle<Geom_Curve> curve = guideAsOne(guide, f, l);
            SideAlong along;
            if (!sideAlongGuide(srf->UIso(u), curve, f, l, ALONG, along)) {
                continue;
            }
            const occ::handle<Geom2d_Curve> on = curveOnColumn(along.t, along.v, u);
            if (on.IsNull()) {
                continue;
            }
            // the guide's points at the side's ends, low then high
            const gp_Pnt a = curve->Value(along.rising ? along.t.front() : along.t.back());
            const gp_Pnt b = curve->Value(along.rising ? along.t.back() : along.t.front());
            hold(place.low, a);
            hold(place.high, b);
            TopoDS_Edge e;
            B.MakeEdge(e, occ::down_cast<Geom_Curve>(curve->Copy()), 1e-7);
            B.Add(e, (along.rising ? place.low : place.high).Oriented(TopAbs_FORWARD));
            B.Add(e, (along.rising ? place.high : place.low).Oriented(TopAbs_REVERSED));
            B.Range(e, along.t.front(), along.t.back());
            place.edge = e;
            place.on = on;
            place.rising = along.rising;
        }
    }
    // a side into a face's wire, up it (the u = 1 side) or down it: its own
    // curve, which lies on the face along the line up the side, or the
    // guide's curve it runs along
    auto addSide = [&](TopoDS_Wire& W, const Place& place, const occ::handle<Geom2d_Line>& line, const TopoDS_Face& F, bool up) {
        if (place.on.IsNull()) {
            B.UpdateEdge(place.edge, line, F, 1e-7);
            B.Add(W, place.edge.Oriented(up ? TopAbs_FORWARD : TopAbs_REVERSED));
            return;
        }
        Standard_Real f = 0.0, l = 0.0;
        BRep_Tool::Range(place.edge, f, l);
        B.UpdateEdge(place.edge, place.on, F, 1e-7);
        B.Range(place.edge, f, l);
        B.SameParameter(place.edge, Standard_False);
        BRepLib::SameParameter(place.edge, 1e-7);
        B.Add(W, place.edge.Oriented(place.rising == up ? TopAbs_FORWARD : TopAbs_REVERSED));
    };
    std::vector<TopoDS_Face> made_faces;
    for (size_t i = 0; i < patches; ++i) {
        TopoDS_Face F;
        B.MakeFace(F, surfaces[i], 1e-7);
        B.NaturalRestriction(F, Standard_False);
        const Place& left = between[i];
        const Place& right = between[(i + 1) % places];
        std::array<std::vector<TopoDS_Edge>, 2> built;
        for (int side = 0; side < 2; ++side) {
            const double v = side == 0 ? 0.0 : 1.0;
            const std::vector<RunData>& row = rows[i][side];
            if (row.empty()) {
                cad_said::said(noFace);
            }
            const TopoDS_Vertex& start = side == 0 ? left.low : left.high;
            const TopoDS_Vertex& stop = side == 0 ? right.low : right.high;
            TopoDS_Vertex at = start;
            for (size_t k = 0; k < row.size(); ++k) {
                const RunData& r = row[k];
                Standard_Real f = 0.0, l = 0.0;
                const occ::handle<Geom_Curve> c = BRep_Tool::Curve(loop[r.edge], f, l);
                if (c.IsNull() || r.t.size() < 2) {
                    cad_said::said(noFace);
                }
                const occ::handle<Geom_Curve> own = occ::down_cast<Geom_Curve>(c->Copy());
                const double t0 = r.t.front();
                const double t1 = r.t.back();
                TopoDS_Vertex next;
                if (k + 1 == row.size()) {
                    next = stop;
                }
                else {
                    const gp_Pnt a = own->Value(t1);
                    Standard_Real f2 = 0.0, l2 = 0.0;
                    const occ::handle<Geom_Curve> c2 = BRep_Tool::Curve(loop[row[k + 1].edge], f2, l2);
                    const gp_Pnt b = c2->Value(row[k + 1].t.front());
                    B.MakeVertex(next, gp_Pnt((a.XYZ() + b.XYZ()) * 0.5), 1e-7);
                    hold(next, a);
                    hold(next, b);
                }
                hold(at, own->Value(t0));
                hold(next, own->Value(t1));
                const bool rising = t1 > t0;
                TopoDS_Edge e;
                B.MakeEdge(e, own, 1e-7);
                B.Add(e, (rising ? at : next).Oriented(TopAbs_FORWARD));
                B.Add(e, (rising ? next : at).Oriented(TopAbs_REVERSED));
                B.Range(e, std::min(t0, t1), std::max(t0, t1));
                std::vector<double> ts = r.t;
                std::vector<double> us = r.u;
                if (!rising) {
                    std::reverse(ts.begin(), ts.end());
                    std::reverse(us.begin(), us.end());
                }
                B.UpdateEdge(e, curveOnRow(ts, us, v), F, 1e-7);
                B.Range(e, std::min(t0, t1), std::max(t0, t1));
                B.SameParameter(e, Standard_False);
                BRepLib::SameParameter(e, 1e-7);
                // the wire runs along u at v = 0, back along it at v = 1
                const bool forward = side == 0 ? rising : !rising;
                built[side].push_back(TopoDS::Edge(e.Oriented(forward ? TopAbs_FORWARD : TopAbs_REVERSED)));
                at = next;
            }
        }
        const occ::handle<Geom2d_Line> atStart = new Geom2d_Line(gp_Pnt2d(0.0, 0.0), gp_Dir2d(0.0, 1.0));
        const occ::handle<Geom2d_Line> atEnd = new Geom2d_Line(gp_Pnt2d(1.0, 0.0), gp_Dir2d(0.0, 1.0));
        TopoDS_Wire W;
        B.MakeWire(W);
        for (const TopoDS_Edge& e : built[0]) {
            B.Add(W, e);
        }
        if (closedPatch[i]) {
            // one seam: its first curve for the way it runs up the u = 1
            // side, its second for down the u = 0 side
            B.UpdateEdge(left.edge, atEnd, atStart, F, 1e-7);
            B.Add(W, left.edge.Oriented(TopAbs_FORWARD));
        }
        else {
            addSide(W, right, atEnd, F, true);
        }
        for (auto it = built[1].rbegin(); it != built[1].rend(); ++it) {
            B.Add(W, *it);
        }
        if (closedPatch[i]) {
            B.Add(W, left.edge.Oriented(TopAbs_REVERSED));
        }
        else {
            addSide(W, left, atStart, F, false);
        }
        W.Closed(Standard_True);
        B.Add(F, W);
        BRepCheck_Analyzer check(F);
        if (!check.IsValid()) {
            ShapeFix_Shape fix(F);
            fix.SetPrecision(1e-7);
            fix.SetMinTolerance(1e-7);
            fix.SetMaxTolerance(1e-3);
            fix.Perform();
            const TopoDS_Shape fixed = fix.Shape();
            if (fixed.IsNull() || fixed.ShapeType() != TopAbs_FACE || !BRepCheck_Analyzer(fixed).IsValid()) {
                cad_said::said(noFace);
            }
            F = TopoDS::Face(fixed);
        }
        made_faces.push_back(F);
    }
    // the way the first face beside faces that says which: a face the skin
    // stands square to (a join in contact with the rim of a wall) faces
    // neither way of the skin's, and rounding picked the side for it, so the
    // same Boundary faced up from one build and down from the next. The next edge's face decides, and with none that does
    // the skin faces as it was built
    constexpr double SQUARE = 1e-6;
    const std::vector<TopoDS_Shape> beside = childrenOf(faces.shape);
    bool turn = false;
    for (size_t k = 0; k < loop.size(); ++k) {
        const int32_t f = k < face_of.size() ? face_of[k] : -1;
        if (f < 0 || static_cast<size_t>(f) >= beside.size()) {
            continue;
        }
        bool done = false;
        for (size_t i = 0; i < patches && !done; ++i) {
            for (int side = 0; side < 2 && !done; ++side) {
                for (const RunData& r : rows[i][side]) {
                    if (r.edge != static_cast<int>(k)) {
                        continue;
                    }
                    const size_t mid = r.t.size() / 2;
                    gp_Pnt p;
                    gp_Vec du, dv;
                    surfaces[i]->D1(r.u[mid], side == 0 ? 0.0 : 1.0, p, du, dv);
                    gp_Vec mine = du.Crossed(dv);
                    const TopoDS_Face other = TopoDS::Face(beside[f]);
                    const gp_Pnt2d theirs = parameterOn(surfaceOf(other), p);
                    const gp_Dir b = faceNormal(other, theirs.X(), theirs.Y());
                    if (mine.Magnitude() > 1e-12) {
                        const double with = mine.Normalized().Dot(gp_Vec(b));
                        if (std::abs(with) > SQUARE) {
                            turn = with < 0;
                            done = true;
                            break;
                        }
                    }
                }
            }
        }
        if (done) {
            break;
        }
    }
    TopoDS_Shape result;
    if (made_faces.size() == 1) {
        result = turn ? made_faces[0].Reversed() : made_faces[0];
    }
    else {
        TopoDS_Shell shell;
        B.MakeShell(shell);
        for (const TopoDS_Face& F : made_faces) {
            B.Add(shell, turn ? F.Reversed() : TopoDS_Shape(F));
        }
        result = shell;
    }
    // each face edge from the curve it lies along, by its middle; the faces
    // from every curve
    const Maps out(result);
    Runs links;
    double longest = 0.0;
    for (size_t k = 0; k < loop.size(); ++k) {
        // a guide along a side lends the side its curve and is no input of
        // the naming: the side is named as the skin's own curve was
        if (!isGuide[k]) {
            longest = std::max(longest, lengthOf(loop[k]));
        }
    }
    const double reach = 1e-3 * std::max(1.0, longest);
    std::vector<Maps> ins;
    for (const TopoDS_Shape& s : inputs) {
        ins.emplace_back(s);
    }
    for (int j = 1; j <= out.of[1].Extent(); ++j) {
        const TopoDS_Edge& mine = TopoDS::Edge(out.of[1](j));
        if (BRep_Tool::Degenerated(mine)) {
            continue;
        }
        const gp_Pnt p = middleOf(mine);
        int best = -1;
        double nearest = 1e300;
        for (size_t k = 0; k < loop.size(); ++k) {
            if (isGuide[k]) {
                continue;
            }
            const double d = distanceTo(loop[k], p);
            if (d < nearest) {
                nearest = d;
                best = static_cast<int>(k);
            }
        }
        if (best >= 0 && nearest <= reach) {
            const int from = ins[best].of[1].FindIndex(loop[best]);
            if (from > 0) {
                links.link(static_cast<uint32_t>(best), 1, from, Modified, 1, j);
            }
        }
    }
    for (size_t k = 0; k < inputs.size(); ++k) {
        if (isGuide[k]) {
            continue;
        }
        const int from = ins[k].of[1].FindIndex(loop[k]);
        if (from > 0) {
            for (int f = 1; f <= out.of[2].Extent(); ++f) {
                links.link(static_cast<uint32_t>(k), 1, from, Generated, 2, f);
            }
        }
        for (int i = 1; i <= ins[k].of[0].Extent(); ++i) {
            const gp_Pnt q = BRep_Tool::Pnt(TopoDS::Vertex(ins[k].of[0](i)));
            for (int v = 1; v <= out.of[0].Extent(); ++v) {
                if (BRep_Tool::Pnt(TopoDS::Vertex(out.of[0](v))).Distance(q) <= reach) {
                    links.link(static_cast<uint32_t>(k), 0, i, Modified, 0, v);
                }
            }
        }
    }
    return made(result, links);
}

// The start (or end, `last`) of the first edge of `edge`: where it is, its unit
// tangent the way its parameter runs, and its curvature vector: nine numbers.
std::unique_ptr<std::vector<double>> edge_tip(const Shape& edge, bool last)
{
    ShapeMap m;
    TopExp::MapShapes(edge.shape, TopAbs_EDGE, m);
    if (m.Extent() < 1) {
        cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
    }
    BRepAdaptor_Curve c(TopoDS::Edge(m(1)));
    const double t = last ? c.LastParameter() : c.FirstParameter();
    gp_Pnt p;
    gp_Vec d1, d2;
    c.D2(t, p, d1, d2);
    const double speed = d1.Magnitude();
    if (speed < 1e-12) {
        cad_said::said(cad_said::words("occt-fills-that-curve-has-no-way-there"));
    }
    const gp_Vec tangent = d1 / speed;
    const gp_Vec bend = (d2 - tangent * tangent.Dot(d2)) / (speed * speed);
    auto out = std::make_unique<std::vector<double>>();
    *out = {p.X(), p.Y(), p.Z(), tangent.X(), tangent.Y(), tangent.Z(), bend.X(), bend.Y(), bend.Z()};
    return out;
}

// A face at the point of it nearest (x, y, z): its normal and its second
// fundamental form, nine numbers.
std::unique_ptr<std::vector<double>> face_frame(const Shape& face, double x, double y, double z)
{
    ShapeMap m;
    TopExp::MapShapes(face.shape, TopAbs_FACE, m);
    if (m.Extent() < 1) {
        cad_said::said(cad_said::words("occt-fills-that-is-no-face"));
    }
    const TopoDS_Face f = TopoDS::Face(m(1));
    const occ::handle<Geom_Surface> s = surfaceOf(f);
    const gp_Pnt2d uv = parameterOn(s, gp_Pnt(x, y, z));
    const gp_Dir n = faceNormal(f, uv.X(), uv.Y());
    const std::array<double, 6> w = formOf(s, uv.X(), uv.Y(), gp_Vec(n));
    auto out = std::make_unique<std::vector<double>>();
    *out = {n.X(), n.Y(), n.Z(), w[0], w[1], w[2], w[3], w[4], w[5]};
    return out;
}

// A face at the point of it nearest (x, y, z): that point, its normal and its
// second fundamental form, twelve numbers.
std::unique_ptr<std::vector<double>> face_nearest_frame(const Shape& face, double x, double y, double z)
{
    ShapeMap m;
    TopExp::MapShapes(face.shape, TopAbs_FACE, m);
    if (m.Extent() < 1) {
        cad_said::said(cad_said::words("occt-fills-that-is-no-face"));
    }
    const TopoDS_Face f = TopoDS::Face(m(1));
    const occ::handle<Geom_Surface> s = surfaceOf(f);
    const gp_Pnt2d uv = parameterOn(s, gp_Pnt(x, y, z));
    const gp_Pnt at = s->Value(uv.X(), uv.Y());
    const gp_Dir n = faceNormal(f, uv.X(), uv.Y());
    const std::array<double, 6> w = formOf(s, uv.X(), uv.Y(), gp_Vec(n));
    auto out = std::make_unique<std::vector<double>>();
    *out = {at.X(), at.Y(), at.Z(), n.X(), n.Y(), n.Z(), w[0], w[1], w[2], w[3], w[4], w[5]};
    return out;
}

// Edge `edge` of `shape` as a B-spline over the edge's own range, exact and not
// periodic: degree, poles, knots, then each pole's x y z, each weight, each knot
// and each multiplicity.
std::unique_ptr<std::vector<double>> edge_nurbs(const Shape& shape, uint32_t edge)
{
    ShapeMap m;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, m);
    if (edge < 1 || static_cast<int>(edge) > m.Extent()) {
        cad_said::said(cad_said::words("occt-fills-that-edge-is-not-on-it"));
    }
    double first = 0.0, last = 0.0;
    const occ::handle<Geom_Curve> c = BRep_Tool::Curve(TopoDS::Edge(m(static_cast<int>(edge))), first, last);
    if (c.IsNull()) {
        cad_said::said(cad_said::words("occt-fills-that-edge-has-no-curve"));
    }
    const occ::handle<Geom_TrimmedCurve> part = new Geom_TrimmedCurve(c, first, last);
    const occ::handle<Geom_BSplineCurve> b = GeomConvert::CurveToBSplineCurve(part);
    if (b->IsPeriodic()) {
        b->SetNotPeriodic();
    }
    auto out = std::make_unique<std::vector<double>>();
    out->push_back(b->Degree());
    out->push_back(b->NbPoles());
    out->push_back(b->NbKnots());
    for (int i = 1; i <= b->NbPoles(); ++i) {
        const gp_Pnt p = b->Pole(i);
        out->push_back(p.X());
        out->push_back(p.Y());
        out->push_back(p.Z());
    }
    for (int i = 1; i <= b->NbPoles(); ++i) {
        out->push_back(b->Weight(i));
    }
    for (int i = 1; i <= b->NbKnots(); ++i) {
        out->push_back(b->Knot(i));
    }
    for (int i = 1; i <= b->NbKnots(); ++i) {
        out->push_back(b->Multiplicity(i));
    }
    return out;
}

// An edge on the Bezier curve of `poles` (x, y, z each), or a line of two. No
// inputs.
Made bezier_edge_made(rust::Slice<const double> poles)
{
    const int n = static_cast<int>(poles.size() / 3);
    if (n < 2) {
        cad_said::said(cad_said::words("occt-fills-a-curve-takes-two-points-or"));
    }
    NCollection_Array1<gp_Pnt> net(1, n);
    for (int i = 0; i < n; ++i) {
        net.SetValue(i + 1, gp_Pnt(poles[3 * i], poles[3 * i + 1], poles[3 * i + 2]));
    }
    const occ::handle<Geom_BezierCurve> curve = new Geom_BezierCurve(net);
    BRepBuilderAPI_MakeEdge mk(curve);
    if (!mk.IsDone()) {
        cad_said::said(cad_said::words("occt-fills-the-curve-does-not-build"));
    }
    Runs links;
    return made(mk.Edge(), links);
}

// Where the first edges of `a` and `b` come nearest: the parameter on each, and
// how far apart they are there.
std::unique_ptr<std::vector<double>> edges_nearest(const Shape& a, const Shape& b)
{
    ShapeMap ma, mb;
    TopExp::MapShapes(a.shape, TopAbs_EDGE, ma);
    TopExp::MapShapes(b.shape, TopAbs_EDGE, mb);
    if (ma.Extent() < 1 || mb.Extent() < 1) {
        cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
    }
    const TopoDS_Edge ea = TopoDS::Edge(ma(1));
    const TopoDS_Edge eb = TopoDS::Edge(mb(1));
    BRepExtrema_DistShapeShape d(ea, eb);
    if (!d.IsDone() || d.NbSolution() < 1) {
        cad_said::said(cad_said::words("occt-fills-those-curves-cannot-be-measured"));
    }
    auto param = [](BRepExtrema_SupportType type, const TopoDS_Shape& support, const TopoDS_Edge& e, double on) {
        return type == BRepExtrema_IsVertex ? BRep_Tool::Parameter(TopoDS::Vertex(support), e) : on;
    };
    double ta = 0.0, tb = 0.0;
    if (d.SupportTypeShape1(1) == BRepExtrema_IsOnEdge) {
        d.ParOnEdgeS1(1, ta);
    }
    if (d.SupportTypeShape2(1) == BRepExtrema_IsOnEdge) {
        d.ParOnEdgeS2(1, tb);
    }
    auto out = std::make_unique<std::vector<double>>();
    out->push_back(param(d.SupportTypeShape1(1), d.SupportOnShape1(1), ea, ta));
    out->push_back(param(d.SupportTypeShape2(1), d.SupportOnShape2(1), eb, tb));
    out->push_back(d.Value());
    return out;
}

// The first edge of `edge` between two of its parameters: a new edge on its
// curve. Input 0 is `edge`.
Made edge_part_made(const Shape& edge, double from, double to)
{
    ShapeMap m;
    TopExp::MapShapes(edge.shape, TopAbs_EDGE, m);
    if (m.Extent() < 1) {
        cad_said::said(cad_said::words("occt-fills-that-is-no-edge"));
    }
    const TopoDS_Edge e = TopoDS::Edge(m(1));
    Standard_Real f = 0.0, l = 0.0;
    const occ::handle<Geom_Curve> c = BRep_Tool::Curve(e, f, l);
    if (c.IsNull() || !(to > from)) {
        cad_said::said(cad_said::words("occt-fills-that-curve-cannot-be-cut-there"));
    }
    BRepBuilderAPI_MakeEdge mk(occ::down_cast<Geom_Curve>(c->Copy()), from, to);
    if (!mk.IsDone()) {
        cad_said::said(cad_said::words("occt-fills-that-curve-cannot-be-cut-there"));
    }
    const TopoDS_Edge part = mk.Edge();
    const Maps in(edge.shape);
    const Maps out(part);
    Runs links;
    links.link(0, 1, in.of[1].FindIndex(e), Modified, 1, 1);
    return made(part, links);
}

// A knit's open edges (builders.knit_open_edges): each edge of `shape`
// with one face beside it that is not that face's seam, 1-based.
std::unique_ptr<std::vector<uint32_t>> knit_open_edges(const Shape& shape)
{
    auto out = std::make_unique<std::vector<uint32_t>>();
    ShapeMap edges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapesAndUniqueAncestors(shape.shape, TopAbs_EDGE, TopAbs_FACE, faces);
    ShapeAnalysis_Edge sae;
    for (int i = 1; i <= edges.Extent(); ++i) {
        const int k = faces.FindIndex(edges(i));
        if (k <= 0 || faces(k).Extent() != 1) {
            continue;
        }
        if (sae.IsSeam(TopoDS::Edge(edges(i)), TopoDS::Face(faces(k).First()))) {
            continue;
        }
        out->push_back(static_cast<uint32_t>(i));
    }
    return out;
}

// A shape's box as FreeCAD's BoundBox gives it (BRepBndLib::Add) or, with
// `optimal`, its optimalBoundingBox (the tight box: a trimmed B-spline
// face's BoundBox holds its whole control net): low x, y, z, high x, y,
// z; nothing where it is empty.
std::unique_ptr<std::vector<double>> shape_box(const Shape& shape, bool optimal)
{
    Bnd_Box b;
    if (optimal) {
        BRepBndLib::AddOptimal(shape.shape, b, Standard_True, Standard_False);
    }
    else {
        BRepBndLib::Add(shape.shape, b);
    }
    b.SetGap(0.0);
    auto out = std::make_unique<std::vector<double>>();
    if (!b.IsVoid()) {
        double x0, y0, z0, x1, y1, z1;
        b.Get(x0, y0, z0, x1, y1, z1);
        *out = {x0, y0, z0, x1, y1, z1};
    }
    return out;
}

}  // namespace cad_occt
