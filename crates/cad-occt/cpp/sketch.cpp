// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A sketch's side of the model, ported
// from FreeCAD 26.3 line for line where it is right:
//
// - the FlatFace attachment: src/Mod/Part/App/Attacher.cpp,
//   getPlanarFaceInfo (89), mmFlatFace (1652), placementFactory's legacy
//   orientation (447);
// - external geometry: src/Mod/Sketcher/App/SketchObjectExternal.cpp,
//   projectLine (1243), fitArcs (1286), adjustParameterRange (1380),
//   processEdge2 (1489), processEdge (1647), and rebuildExternalGeometry's
//   importVertex and intersection (2318-2660).
//
// Where FreeCAD is wrong the difference is said at the line.
#include "cad-occt/src/sketch_ffi.rs.h"

#include <cmath>
#include <iterator>
#include <list>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_NurbsConvert.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepLib_FindSurface.hxx>
#include <BRepOffsetAPI_NormalProjection.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Tool.hxx>
#include <BndLib_Add3dCurve.hxx>
#include <Bnd_Box.hxx>
#include <ElCLib.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomAdaptor_Curve.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <GeomConvert.hxx>
#include <GCPnts_QuasiUniformAbscissa.hxx>
#include <GeomAPI_PointsToBSpline.hxx>
#include <GeomLProp_CLProps.hxx>
#include <GeomLib_IsPlanarSurface.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_Circle.hxx>
#include <Geom_Ellipse.hxx>
#include <Geom_Hyperbola.hxx>
#include <Geom_Line.hxx>
#include <Geom_OffsetCurve.hxx>
#include <Geom_Parabola.hxx>
#include <Geom_Plane.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax3.hxx>
#include <gp_Circ.hxx>
#include <gp_Elips.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>
#include <gp_Vec2d.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
// std::numbers::pi, FreeCAD's (the bridge is C++17)
constexpr double pi = 3.141592653589793238462643383279502884;

std::array<double, 3> xyz(const gp_XYZ& p)
{
    return {p.X(), p.Y(), p.Z()};
}

gp_Dir dir(const std::array<double, 3>& v)
{
    return gp_Dir(v[0], v[1], v[2]);
}

// Element `index` of `kind` of `shape`, in its map's order (FreeCAD's
// FaceN, EdgeN, VertexN).
TopoDS_Shape element(const TopoDS_Shape& shape, uint8_t kind, uint32_t index)
{
    static const TopAbs_ShapeEnum KINDS[] = {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE};
    if (kind > 2) {
        throw Standard_Failure("no such kind of element");
    }
    // The map of the shape asked last, kept: a sketch's links ask for hundreds
    // of edges of one body one by one, and mapping the body for each was a
    // third of a second an edit at a thousand links. One shape
    // a thread; a shape built is never changed, only replaced.
    struct Last {
        TopoDS_Shape shape;
        uint8_t kind = 0;
        ShapeMap map;
    };
    thread_local Last last;
    if (last.shape.IsNull() || last.kind != kind || !last.shape.IsEqual(shape)) {
        last.shape.Nullify();
        last.map.Clear();
        TopExp::MapShapes(shape, KINDS[kind], last.map);
        last.kind = kind;
        last.shape = shape;
    }
    if (index < 1 || static_cast<int>(index) > last.map.Extent()) {
        throw Standard_Failure("no such element");
    }
    return last.map(static_cast<int>(index));
}

// ------------------------------------------------------------- attaching

// Attacher.cpp's getPlanarFaceInfo: the face's plane made right-handed,
// and its normal out of the face (its orientation applied).
struct PlanarFaceInfo {
    gp_Pln plane;
    gp_Dir normal;
};

PlanarFaceInfo planarFaceInfo(const TopoDS_Face& face, double precision)
{
    gp_Pln plane;
    bool reverse = false;
    BRepAdaptor_Surface adapt(face);
    if (adapt.GetType() == GeomAbs_Plane) {
        plane = adapt.Plane();
    }
    else {
        TopLoc_Location loc;
        occ::handle<Geom_Surface> surface = BRep_Tool::Surface(face, loc);
        GeomLib_IsPlanarSurface check(surface, precision);
        if (!check.IsPlanar()) {
            throw Standard_Failure("That face is not flat");
        }
        plane = check.Plan();
    }
    reverse = face.Orientation() == TopAbs_REVERSED;
    if (!plane.Direct()) {
        // a right-handed frame before the face's normal is taken
        plane.UReverse();
        reverse = !reverse;
    }
    gp_Ax1 normal = plane.Axis();
    if (reverse) {
        normal.Reverse();
    }
    return {plane, normal.Direction()};
}

}  // namespace

SketchFrame flat_face_frame(const Shape& shape, uint32_t face, std::array<double, 12> reference, double precision)
{
    const TopoDS_Face f = TopoDS::Face(element(shape.shape, 2, face));
    const PlanarFaceInfo info = planarFaceInfo(f, precision);
    // mmFlatFace: the normal out of the face; the origin the reference's
    // projected onto its plane
    const gp_Dir zAxis = info.normal;
    occ::handle<Geom_Plane> gPlane = new Geom_Plane(info.plane);
    const gp_Pnt refOrg(reference[0], reference[1], reference[2]);
    GeomAPI_ProjectPointOnSurf projector(refOrg, gPlane);
    const gp_Pnt origin = projector.NearestPoint();
    // placementFactory, makeLegacyFlatFaceOrientation: the reference's axis
    // nearest the normal decides the x axis (the first of equals)
    const gp_Dir dirX(reference[3], reference[4], reference[5]);
    const gp_Dir dirY(reference[6], reference[7], reference[8]);
    const gp_Dir dirZ(reference[9], reference[10], reference[11]);
    const double cosNX = zAxis.Dot(dirX);
    const double cosNY = zAxis.Dot(dirY);
    const double cosNZ = zAxis.Dot(dirZ);
    const double cos[3] = {std::fabs(cosNX), std::fabs(cosNY), std::fabs(cosNZ)};
    int pos = 0;
    for (int k = 1; k < 3; ++k) {
        if (cos[k] > cos[pos]) {
            pos = k;
        }
    }
    gp_Ax3 ax3;
    if (pos == 0) {
        ax3 = cosNX > 0 ? gp_Ax3(origin, zAxis, dirY) : gp_Ax3(origin, zAxis, -dirY);
    }
    else if (pos == 1) {
        ax3 = cosNY > 0 ? gp_Ax3(origin, zAxis, -dirX) : gp_Ax3(origin, zAxis, dirX);
    }
    else {
        ax3 = gp_Ax3(origin, zAxis, dirX);
    }
    SketchFrame out {};
    out.origin = xyz(ax3.Location().XYZ());
    out.x = xyz(ax3.XDirection().XYZ());
    out.y = xyz(ax3.YDirection().XYZ());
    out.normal = xyz(ax3.Direction().XYZ());
    return out;
}

namespace {

// ------------------------------------------------------- external geometry

// What a sketch on a frame is to the projection (rebuildExternalGeometry's
// set-up): its plane, its axes, and `mov`, the world into its coordinates.
struct Sketch {
    gp_Ax3 ax3;
    gp_Pln plane;
    occ::handle<Geom_Plane> gPlane;
    TopoDS_Shape projFace;
    gp_Trsf mov;

    explicit Sketch(const SketchFrame& f)
        : ax3(gp_Pnt(f.origin[0], f.origin[1], f.origin[2]), dir(f.normal), dir(f.x))
        , plane(ax3)
    {
        gPlane = new Geom_Plane(plane);
        projFace = BRepBuilderAPI_MakeFace(plane).Shape();
        mov.SetTransformation(ax3);
    }

    gp_Pnt local(const gp_Pnt& p) const { return p.Transformed(mov); }
    gp_Vec local(const gp_Vec& v) const { return v.Transformed(mov); }
};

Geom2 point(const gp_Pnt& p)
{
    Geom2 g {};
    g.kind = 0;
    g.start = xyz(p.XYZ());
    return g;
}

Geom2 segment(const gp_Pnt& a, const gp_Pnt& b)
{
    Geom2 g {};
    g.kind = 1;
    g.start = xyz(a.XYZ());
    g.end = xyz(b.XYZ());
    return g;
}

// A line segment from a to b, a point where they meet
// (Precision::Confusion apart, Base::Distance).
Geom2 segmentOrPoint(const gp_Pnt& a, const gp_Pnt& b)
{
    if (a.Distance(b) < Precision::Confusion()) {
        return point(gp_Pnt((a.XYZ() + b.XYZ()) / 2));
    }
    return segment(a, b);
}

// A conic's record: its frame and, trimmed, its range and ends.
void conic(Geom2& g, const gp_Ax2& pos, double first, double last, const gp_Pnt& p1, const gp_Pnt& p2)
{
    g.centre = xyz(pos.Location().XYZ());
    g.axis = xyz(pos.Direction().XYZ());
    g.x_dir = xyz(pos.XDirection().XYZ());
    g.first = first;
    g.last = last;
    g.start = xyz(p1.XYZ());
    g.end = xyz(p2.XYZ());
}

Geom2 circleOf(const occ::handle<Geom_Circle>& c)
{
    Geom2 g {};
    g.kind = 2;
    g.r1 = c->Radius();
    const gp_Pnt p = c->Value(0.0);
    conic(g, c->Position(), 0.0, 2 * pi, p, p);
    return g;
}

// An arc on `basis` from `first` to `last`, as Geom_TrimmedCurve puts the
// range in the basis's period.
Geom2 trimmedOf(const occ::handle<Geom_Curve>& basis, double first, double last)
{
    occ::handle<Geom_TrimmedCurve> t = new Geom_TrimmedCurve(basis, first, last);
    Geom2 g {};
    const gp_Pnt p1 = t->Value(t->FirstParameter());
    const gp_Pnt p2 = t->Value(t->LastParameter());
    if (auto c = occ::down_cast<Geom_Circle>(basis)) {
        g.kind = 3;
        g.r1 = c->Radius();
        conic(g, c->Position(), t->FirstParameter(), t->LastParameter(), p1, p2);
    }
    else if (auto e = occ::down_cast<Geom_Ellipse>(basis)) {
        g.kind = 5;
        g.r1 = e->MajorRadius();
        g.r2 = e->MinorRadius();
        conic(g, e->Position(), t->FirstParameter(), t->LastParameter(), p1, p2);
    }
    else {
        throw Standard_Failure("not a circle or an ellipse");
    }
    return g;
}

Geom2 ellipseOf(const occ::handle<Geom_Ellipse>& e)
{
    Geom2 g {};
    g.kind = 4;
    g.r1 = e->MajorRadius();
    g.r2 = e->MinorRadius();
    const gp_Pnt p = e->Value(0.0);
    conic(g, e->Position(), 0.0, 2 * pi, p, p);
    return g;
}

Geom2 splineOf(const occ::handle<Geom_BSplineCurve>& s)
{
    Geom2 g {};
    g.kind = 6;
    g.degree = s->Degree();
    g.periodic = s->IsPeriodic();
    for (int i = 1; i <= s->NbPoles(); ++i) {
        const gp_Pnt p = s->Pole(i);
        g.poles.push_back(p.X());
        g.poles.push_back(p.Y());
        g.poles.push_back(p.Z());
        g.weights.push_back(s->Weight(i));
    }
    for (int i = 1; i <= s->NbKnots(); ++i) {
        g.knots.push_back(s->Knot(i));
        g.multiplicities.push_back(s->Multiplicity(i));
    }
    g.start = xyz(s->StartPoint().XYZ());
    g.end = xyz(s->EndPoint().XYZ());
    return g;
}

// ProjVecOnPlane_UV and friends (SketchObjectExternal.cpp:1201-1232).
gp_Vec2d projVecUV(const gp_Vec& v, const gp_Pln& pl)
{
    return gp_Vec2d(v.Dot(pl.Position().XDirection()), v.Dot(pl.Position().YDirection()));
}

gp_Vec projVecUVN(const gp_Vec& v, const gp_Pln& pl)
{
    const gp_Vec2d w = projVecUV(v, pl);
    return gp_Vec(w.X(), w.Y(), 0.0);
}

gp_Vec projPointUVN(const gp_Pnt& p, const gp_Pln& pl)
{
    return projVecUVN(gp_Vec(pl.Location(), p), pl);
}

gp_Pnt projPointXYZ(const gp_Pnt& p, const gp_Pln& pl)
{
    const gp_Vec uvn = projPointUVN(p, pl);
    return gp_Pnt((uvn.X() * pl.Position().XDirection() + uvn.Y() * pl.Position().YDirection()
                   + gp_Vec(pl.Location().XYZ()))
                      .XYZ());
}

gp_Pnt projectOnPlane(const gp_Pnt& p, const Sketch& s)
{
    GeomAPI_ProjectPointOnSurf proj(p, s.gPlane);
    return proj.NearestPoint();
}

// projectLine: a line's ends projected, in the sketch's coordinates; a
// point where they meet.
Geom2 projectLine(const BRepAdaptor_Curve& curve, const Sketch& s)
{
    double first = curve.FirstParameter();
    if (std::fabs(first) > 1E99) {
        first = -10000;
    }
    double last = curve.LastParameter();
    if (std::fabs(last) > 1E99) {
        last = +10000;
    }
    const gp_Pnt p1 = s.local(projectOnPlane(curve.Value(first), s));
    const gp_Pnt p2 = s.local(projectOnPlane(curve.Value(last), s));
    return segmentOrPoint(p1, p2);
}

void adjustPeriodic(const occ::handle<Geom_Curve>& curve, double& f, double& l)
{
    // Geom_TrimmedCurve::setTrim's
    if (curve->IsPeriodic()) {
        const double udeb = curve->FirstParameter();
        const double ufin = curve->LastParameter();
        ElCLib::AdjustPeriodic(udeb, ufin, std::min(std::abs(f - l) / 2, Precision::PConfusion()), f, l);
    }
}

// adjustParameterRange: which part of a projected conic an arc is, by its
// ends and its middle projected.
void adjustParameterRange(
    const TopoDS_Edge& edge,
    const Sketch& s,
    const occ::handle<Geom_Curve>& curve,
    double& firstParameter,
    double& lastParameter
)
{
    occ::handle<Geom_Curve> origCurve = BRepAdaptor_Curve(edge).Curve().Curve();
    const TopoDS_Shape e = edge.Located(TopLoc_Location());
    gp_Pnt firstPoint = BRep_Tool::Pnt(TopExp::FirstVertex(TopoDS::Edge(e)));
    double f = GeomAPI_ProjectPointOnCurve(firstPoint, origCurve).LowerDistanceParameter();
    gp_Pnt lastPoint = BRep_Tool::Pnt(TopExp::LastVertex(TopoDS::Edge(e)));
    double l = GeomAPI_ProjectPointOnCurve(lastPoint, origCurve).LowerDistanceParameter();
    adjustPeriodic(origCurve, f, l);
    const double m = (l - f) * 0.5 + f;
    GeomLProp_CLProps prop(origCurve, m, 0, Precision::Confusion());
    gp_Pnt midPoint = prop.Value();
    const gp_Trsf trsf = edge.Location().Transformation();
    midPoint.Transform(trsf);
    firstPoint.Transform(trsf);
    lastPoint.Transform(trsf);
    gp_Pnt pm = GeomAPI_ProjectPointOnSurf(midPoint, s.gPlane).NearestPoint();
    gp_Pnt pf = GeomAPI_ProjectPointOnSurf(firstPoint, s.gPlane).NearestPoint();
    gp_Pnt pl = GeomAPI_ProjectPointOnSurf(lastPoint, s.gPlane).NearestPoint();
    pm.Transform(s.mov);
    pf.Transform(s.mov);
    pl.Transform(s.mov);
    double f2 = GeomAPI_ProjectPointOnCurve(pf, curve).LowerDistanceParameter();
    double l2 = GeomAPI_ProjectPointOnCurve(pl, curve).LowerDistanceParameter();
    double m2 = GeomAPI_ProjectPointOnCurve(pm, curve).LowerDistanceParameter();
    firstParameter = f2;
    lastParameter = l2;
    adjustPeriodic(curve, f2, l2);
    adjustPeriodic(curve, f2, m2);
    if (m2 > l2) {
        std::swap(firstParameter, lastParameter);
    }
}

// processEdge2: an edge already in the sketch's coordinates, as geometry.
void processEdge2(const TopoDS_Edge& projEdge, std::vector<Geom2>& geos)
{
    BRepAdaptor_Curve projCurve(projEdge);
    const GeomAbs_CurveType type = projCurve.GetType();
    const gp_Pnt P1 = projCurve.Value(projCurve.FirstParameter());
    const gp_Pnt P2 = projCurve.Value(projCurve.LastParameter());
    if (type == GeomAbs_Line) {
        geos.push_back(segmentOrPoint(P1, P2));
    }
    else if (type == GeomAbs_Circle) {
        const gp_Circ c = projCurve.Circle();
        occ::handle<Geom_Circle> circle = new Geom_Circle(c);
        if (P1.SquareDistance(P2) < Precision::Confusion()) {
            geos.push_back(circleOf(circle));
        }
        else {
            geos.push_back(trimmedOf(circle, projCurve.FirstParameter(), projCurve.LastParameter()));
        }
    }
    else if (type == GeomAbs_BSplineCurve) {
        geos.push_back(splineOf(projCurve.BSpline()));
    }
    else if (type == GeomAbs_Ellipse) {
        occ::handle<Geom_Ellipse> e = new Geom_Ellipse(projCurve.Ellipse());
        if (P1.SquareDistance(P2) < Precision::Confusion()) {
            geos.push_back(ellipseOf(e));
        }
        else {
            geos.push_back(trimmedOf(e, projCurve.FirstParameter(), projCurve.LastParameter()));
        }
    }
    else if (type == GeomAbs_BezierCurve) {
        geos.push_back(splineOf(GeomConvert::CurveToBSplineCurve(projCurve.Bezier())));
    }
    else if (type == GeomAbs_OffsetCurve) {
        geos.push_back(splineOf(GeomConvert::CurveToBSplineCurve(projCurve.OffsetCurve())));
    }
    else if (type == GeomAbs_Hyperbola || type == GeomAbs_Parabola) {
        // FreeCAD keeps a hyperbola or a parabola as itself; a sketch here
        // has neither, so it comes as the B-spline it is, over its range
        occ::handle<Geom_Curve> conic;
        if (type == GeomAbs_Hyperbola) {
            conic = new Geom_Hyperbola(projCurve.Hyperbola());
        }
        else {
            conic = new Geom_Parabola(projCurve.Parabola());
        }
        occ::handle<Geom_TrimmedCurve> t =
            new Geom_TrimmedCurve(conic, projCurve.FirstParameter(), projCurve.LastParameter());
        geos.push_back(splineOf(GeomConvert::CurveToBSplineCurve(t)));
    }
    else {
        throw Standard_Failure("Not yet supported geometry for external geometry");
    }
}

// TopoShape::findPlane of one edge (TopoShape.cpp:4339): the plane its
// curve lies in, if it does.
bool findPlane(const TopoDS_Edge& edge, gp_Pln& pln)
{
    const double tol = Precision::Confusion();
    // one edge: copied, for OCCT's bug of an edge's wrong transformation
    const TopoDS_Shape shape = BRepBuilderAPI_Copy(edge).Shape();
    try {
        BRepLib_FindSurface finder(BRepBuilderAPI_Copy(shape).Shape(), tol, true);
        if (!finder.Found()) {
            return false;
        }
        pln = GeomAdaptor_Surface(finder.Surface()).Plane();
        return true;
    }
    catch (const Standard_Failure&) {
        return false;
    }
}

// An edge's curve as the NURBS it is (a conic's is rational), clamped, over
// the edge's own range, where it is in the model: a copy, for the caller to
// move.
occ::handle<Geom_BSplineCurve> nurbsOf(const TopoDS_Edge& edge)
{
    const TopoDS_Shape nurbs = BRepBuilderAPI_NurbsConvert(edge).Shape();
    ShapeMap edges;
    TopExp::MapShapes(nurbs, TopAbs_EDGE, edges);
    if (edges.Extent() < 1) {
        throw Standard_Failure("no NURBS of that edge");
    }
    BRepAdaptor_Curve nc(TopoDS::Edge(edges(1)));
    // a copy: cut and moved here, never the shape's own
    occ::handle<Geom_BSplineCurve> spline = occ::down_cast<Geom_BSplineCurve>(nc.BSpline()->Copy());
    if (spline.IsNull()) {
        throw Standard_Failure("no NURBS of that edge");
    }
    const double a = nc.FirstParameter();
    const double b = nc.LastParameter();
    if (spline->IsPeriodic()) {
        spline->SetNotPeriodic();
        spline->Segment(a, b);
    } else if (a > spline->FirstParameter() + Precision::PConfusion()
               || b < spline->LastParameter() - Precision::PConfusion()) {
        // an edge on part of its curve (a revolve's seam a cut shortened)
        // is that part, as its link makes it
        spline->Segment(a, b);
    }
    return spline;
}

// An edge projected by its control points, each dropped onto the plane, which
// is exact: a projection square to a plane is affine. For what OCCT's normal
// projection says nothing of: a free-form curve seen end-on (a
// line an import wrote as a spline), one seen edge-on whose plane is a hair
// off square to the sketch's, and some long ones it gives up on. A point where
// it is seen end-on, a line over its extent edge-on, as a line and a circle
// come so; else the curve it is seen as.
void projectExactly(const TopoDS_Edge& edge, std::vector<Geom2>& geos, const Sketch& s)
{
    // below these a curve is no curve anyone sees or a solver can hold: the
    // noise an import's splines carry (up to a few 1e-5 mm) is under them
    static constexpr double seenAsPoint = 1e-4;
    static constexpr double seenAsLine = 1e-5;
    const occ::handle<Geom_BSplineCurve> spline = nurbsOf(edge);
    spline->Transform(s.mov);
    gp_Pnt first = spline->Pole(1);
    first.SetZ(0.0);
    gp_Pnt farthest = first;
    for (int i = 1; i <= spline->NbPoles(); ++i) {
        gp_Pnt p = spline->Pole(i);
        p.SetZ(0.0);
        spline->SetPole(i, p);
        if (p.Distance(first) > farthest.Distance(first)) {
            farthest = p;
        }
    }
    const gp_Pnt start = spline->StartPoint();
    const gp_Pnt end = spline->EndPoint();
    if (farthest.Distance(first) < seenAsPoint) {
        geos.push_back(point(gp_Pnt((start.XYZ() + end.XYZ()) / 2)));
        return;
    }
    const gp_Lin line(first, gp_Dir(gp_Vec(first, farthest)));
    bool straight = true;
    for (int i = 1; straight && i <= spline->NbPoles(); ++i) {
        straight = line.Distance(spline->Pole(i)) < seenAsLine;
    }
    if (!straight) {
        geos.push_back(splineOf(spline));
        return;
    }
    // over its extent, which reaches past its ends where it turns back
    gp_Trsf along;
    along.SetTransformation(gp_Ax3(first, gp_Dir(0, 0, 1), line.Direction()));
    const occ::handle<Geom_Curve> turned = occ::down_cast<Geom_Curve>(spline->Transformed(along));
    Bnd_Box box;
    BndLib_Add3dCurve::AddOptimal(GeomAdaptor_Curve(turned), Precision::Confusion(), box);
    box.SetGap(0.0);
    double x1, y1, z1, x2, y2, z2;
    box.Get(x1, y1, z1, x2, y2, z2);
    gp_Pnt a = first.Translated(gp_Vec(line.Direction()) * x1);
    gp_Pnt b = first.Translated(gp_Vec(line.Direction()) * x2);
    if (start.Distance(b) < start.Distance(a)) {
        std::swap(a, b);
    }
    // its own ends, exactly, where the box found them
    if (a.Distance(start) < seenAsLine) {
        a = start;
    }
    if (b.Distance(end) < seenAsLine) {
        b = end;
    }
    geos.push_back(segmentOrPoint(a, b));
}

// processEdge: an edge of the model projected onto the sketch's plane.
void processEdge(const TopoDS_Edge& edge, std::vector<Geom2>& geos, const Sketch& s)
{
    BRepAdaptor_Curve curve(edge);
    const gp_Pln& sketchPlane = s.plane;
    if (curve.GetType() == GeomAbs_Line) {
        geos.push_back(projectLine(curve, s));
        return;
    }
    if (curve.GetType() == GeomAbs_Circle) {
        auto isFullCircle = [](const BRepAdaptor_Curve& c) {
            gp_Circ unit;
            unit.SetRadius(1.0);
            return std::abs(c.LastParameter() - c.FirstParameter() - unit.Length()) < gp::Resolution();
        };
        const gp_Dir vec1 = sketchPlane.Axis().Direction();
        const gp_Dir vec2 = curve.Circle().Axis().Direction();
        const gp_Pnt beg = curve.Value(curve.FirstParameter());
        const gp_Pnt end = curve.Value(curve.LastParameter());
        if (vec1.IsParallel(vec2, Precision::Confusion())) {
            gp_Circ circle = curve.Circle();
            gp_Pnt cnt = projectOnPlane(circle.Location(), s);
            circle.SetLocation(cnt);
            circle.Transform(s.mov);
            occ::handle<Geom_Circle> c = new Geom_Circle(circle);
            if (beg.SquareDistance(end) < Precision::Confusion()) {
                geos.push_back(circleOf(c));
            }
            else {
                geos.push_back(trimmedOf(c, curve.FirstParameter(), curve.LastParameter()));
            }
            return;
        }
        const gp_Circ origCircle = curve.Circle();
        if (vec1.IsNormal(vec2, Precision::Angular())) {
            // seen edge-on: a line over its extent
            const gp_Pnt cnt = projectOnPlane(origCircle.Location(), s);
            const gp_Dir dirOrientation {vec1 ^ vec2};
            const gp_Dir dirLine(dirOrientation);
            Geom_Line ligne(cnt, dirLine);
            gp_Pnt P1, P2;
            ligne.D0(-origCircle.Radius(), P1);
            ligne.D0(origCircle.Radius(), P2);
            if (!curve.IsClosed()) {
                const double alpha = dirOrientation.AngleWithRef(
                    curve.Circle().XAxis().Direction(),
                    curve.Circle().Axis().Direction()
                );
                const double baseAngle = curve.FirstParameter();
                int tours = 0;
                double startAngle = baseAngle + alpha;
                while (startAngle < -pi / 2.0 && tours < 10) {
                    startAngle = baseAngle + ++tours * 2.0 * pi + alpha;
                }
                while (startAngle >= 3.0 * pi / 2.0 && tours > -10) {
                    startAngle = baseAngle + --tours * 2.0 * pi + alpha;
                }
                const double endAngle = curve.LastParameter() + startAngle - baseAngle;
                if (startAngle <= 0.0) {
                    if (endAngle <= 0.0) {
                        P1 = projPointXYZ(beg, sketchPlane);
                        P2 = projPointXYZ(end, sketchPlane);
                    }
                    else if (endAngle <= std::fabs(startAngle)) {
                        P1 = projPointXYZ(beg, sketchPlane);
                    }
                    else if (endAngle < pi) {
                        P1 = projPointXYZ(end, sketchPlane);
                    }
                }
                else if (startAngle < pi) {
                    if (endAngle < pi) {
                        P1 = projPointXYZ(beg, sketchPlane);
                        P2 = projPointXYZ(end, sketchPlane);
                    }
                    else if (endAngle < 2.0 * pi - startAngle) {
                        P2 = projPointXYZ(beg, sketchPlane);
                    }
                    else if (endAngle < 2.0 * pi) {
                        P2 = projPointXYZ(end, sketchPlane);
                    }
                }
                else {
                    if (endAngle < 2 * pi) {
                        P1 = projPointXYZ(beg, sketchPlane);
                        P2 = projPointXYZ(end, sketchPlane);
                    }
                    else if (endAngle < 4 * pi - startAngle) {
                        P1 = projPointXYZ(beg, sketchPlane);
                    }
                    else if (endAngle < 3 * pi) {
                        P2 = projPointXYZ(end, sketchPlane);
                    }
                }
            }
            geos.push_back(segment(s.local(P1), s.local(P2)));
            return;
        }
        // the general case: an ellipse, or an arc of one
        const gp_Pnt cnt = s.local(projectOnPlane(origCircle.Location(), s));
        gp_Vec vecMajorAxis = vec1 ^ vec2;
        const double cosTheta = std::fabs(vec1.Dot(vec2));
        const double minorRadius = origCircle.Radius() * cosTheta;
        vecMajorAxis = s.local(vecMajorAxis);
        // the ellipse's normal the sketch's
        const gp_Ax2 refFrameEllipse(cnt, gp_Dir(0, 0, 1), gp_Dir(vecMajorAxis));
        gp_Elips elipsDest;
        elipsDest.SetPosition(refFrameEllipse);
        elipsDest.SetMajorRadius(origCircle.Radius());
        elipsDest.SetMinorRadius(minorRadius);
        occ::handle<Geom_Ellipse> projCurve = new Geom_Ellipse(elipsDest);
        if (isFullCircle(curve)) {
            geos.push_back(ellipseOf(projCurve));
        }
        else {
            double firstParam, lastParam;
            adjustParameterRange(edge, s, projCurve, firstParam, lastParam);
            geos.push_back(trimmedOf(projCurve, firstParam, lastParam));
        }
        return;
    }
    if (curve.GetType() == GeomAbs_Ellipse) {
        const gp_Pnt P1 = curve.Value(curve.FirstParameter());
        const gp_Pnt P2 = curve.Value(curve.LastParameter());
        const gp_Elips elipsOrig = curve.Ellipse();
        const gp_Pnt origCenter = elipsOrig.Location();
        const gp_Pnt destCenter = projPointUVN(origCenter, sketchPlane).XYZ();
        const gp_Vec origAxisMajor = elipsOrig.MajorRadius() * gp_Vec(elipsOrig.XAxis().Direction());
        const gp_Vec origAxisMinor = elipsOrig.MinorRadius() * gp_Vec(elipsOrig.YAxis().Direction());
        const gp_Vec2d PA = projVecUV(origAxisMajor, sketchPlane);
        const gp_Vec2d PB = projVecUV(origAxisMinor, sketchPlane);
        double t_max = 0.0;
        const double dPAPB = PA.SquareMagnitude() - PB.SquareMagnitude();
        if (std::fabs(dPAPB) > std::numeric_limits<double>::epsilon()) {
            t_max = 2.0 * PA.Dot(PB) / (PA.SquareMagnitude() - PB.SquareMagnitude());
            t_max = 0.5 * std::atan(t_max);
        }
        const double t_min = t_max + 0.5 * pi;
        const gp_Vec ON_max = origAxisMajor * std::cos(t_max) + origAxisMinor * std::sin(t_max);
        const gp_Vec ON_min = origAxisMajor * std::cos(t_min) + origAxisMinor * std::sin(t_min);
        gp_Vec destAxisMajor = projVecUVN(ON_max, sketchPlane);
        gp_Vec destAxisMinor = projVecUVN(ON_min, sketchPlane);
        double RDest = destAxisMajor.Magnitude();
        double rDest = destAxisMinor.Magnitude();
        if (RDest < rDest) {
            std::swap(RDest, rDest);
            std::swap(destAxisMajor, destAxisMinor);
        }
        const double sens = s.ax3.Direction().Dot(elipsOrig.Position().Direction());
        const int flip = sens > 0.0 ? 1 : -1;
        const gp_Ax2 destCurveAx2(destCenter, gp_Dir(0, 0, flip), gp_Dir(destAxisMajor));
        if ((RDest - rDest) < Precision::Confusion()) {
            occ::handle<Geom_Circle> projCurve = new Geom_Circle(destCurveAx2, 0.5 * (rDest + RDest));
            if (P1.SquareDistance(P2) < Precision::Confusion()) {
                geos.push_back(circleOf(projCurve));
            }
            else {
                double firstParam, lastParam;
                adjustParameterRange(edge, s, projCurve, firstParam, lastParam);
                geos.push_back(trimmedOf(projCurve, firstParam, lastParam));
            }
            return;
        }
        if (sketchPlane.Position().Direction().IsNormal(elipsOrig.Position().Direction(), Precision::Angular())) {
            const gp_Vec start = gp_Vec(destCenter.XYZ()) + destAxisMajor;
            const gp_Vec finish = gp_Vec(destCenter.XYZ()) - destAxisMajor;
            geos.push_back(segment(gp_Pnt(start.XYZ()), gp_Pnt(finish.XYZ())));
            return;
        }
        gp_Elips elipsDest;
        elipsDest.SetPosition(destCurveAx2);
        elipsDest.SetMajorRadius(destAxisMajor.Magnitude());
        elipsDest.SetMinorRadius(destAxisMinor.Magnitude());
        occ::handle<Geom_Ellipse> projCurve = new Geom_Ellipse(elipsDest);
        if (P1.SquareDistance(P2) < Precision::Confusion()) {
            geos.push_back(ellipseOf(projCurve));
        }
        else {
            double firstParam, lastParam;
            adjustParameterRange(edge, s, projCurve, firstParam, lastParam);
            geos.push_back(trimmedOf(projCurve, firstParam, lastParam));
        }
        return;
    }
    // any other curve
    gp_Pln plane;
    const bool planar = findPlane(edge, plane);
    if (planar && plane.Axis().IsNormal(sketchPlane.Axis(), Precision::Angular())) {
        // In a plane square to the sketch's: the line over its extent, from
        // its box turned so that the line runs along x. Not carried:
        // FreeCAD turns it by the unsigned angle between the plane's
        // normal and the sketch's y axis, so a plane whose normal has its
        // x in the sketch below 0 turns the wrong way and its box gives the
        // wrong extent; and it puts both ends at one y after turning back,
        // so a line not along x comes out along x
        // (SketchObjectExternal.cpp:2160-2205).
        TopoDS_Shape shape = edge;
        shape.Location(TopLoc_Location(s.mov) * shape.Location());
        const gp_Vec n = s.local(gp_Vec(plane.Axis().Direction()));
        const double angle = pi / 2 - std::atan2(n.Y(), n.X());
        gp_Trsf trsf;
        if (std::fabs(angle) > Precision::Angular()) {
            trsf.SetRotation(gp_Ax1(gp_Pnt(), gp_Dir(0, 0, 1)), angle);
            shape.Move(TopLoc_Location(trsf));
        }
        // a copy, for OCCT's bug of a circular edge's transformation
        shape = BRepBuilderAPI_Copy(shape).Shape();
        Bnd_Box bbox;
        BRepBndLib::AddOptimal(shape, bbox, false, false);
        bbox.SetGap(0.0);
        if (bbox.IsVoid()) {
            throw Standard_Failure("Invalid bounding box");
        }
        double xMin, yMin, zMin, xMax, yMax, zMax;
        bbox.Get(xMin, yMin, zMin, xMax, yMax, zMax);
        // the box has no extent across the line: both ends at its middle
        gp_Pnt p1(xMin, (yMin + yMax) / 2.0, 0);
        gp_Pnt p2(xMax, (yMin + yMax) / 2.0, 0);
        if (std::fabs(angle) > Precision::Angular()) {
            trsf.SetRotation(gp_Ax1(gp_Pnt(), gp_Dir(0, 0, 1)), -angle);
            p1.Transform(trsf);
            p2.Transform(trsf);
        }
        if (p1.SquareDistance(p2) < Precision::SquareConfusion()) {
            geos.push_back(point(gp_Pnt((p1.XYZ() + p2.XYZ()) / 2)));
        }
        else {
            geos.push_back(segment(p1, p2));
        }
        return;
    }
    TopoDS_Shape projShape;
    if (planar && plane.Axis().Direction().IsParallel(sketchPlane.Axis().Direction(), Precision::Confusion())) {
        // in a plane parallel to the sketch's: itself, moved onto it
        TopoDS_Edge projEdge = edge;
        if (curve.GetType() == GeomAbs_BSplineCurve) {
            double param1 = curve.FirstParameter();
            double param2 = curve.LastParameter();
            if (param1 > param2) {
                std::swap(param1, param2);
            }
            occ::handle<Geom_BSplineCurve> bspline = curve.BSpline();
            if (param2 - param1 > Precision::Confusion()) {
                bspline->Segment(param1, param2);
                projEdge = BRepBuilderAPI_MakeEdge(bspline).Edge();
            }
        }
        const gp_Pnt& aP = sketchPlane.Location();
        const gp_Pnt& aLoc = plane.Location();
        const gp_Dir& aDir = plane.Axis().Direction();
        const double d = aDir.X() * (aP.X() - aLoc.X()) + aDir.Y() * (aP.Y() - aLoc.Y())
            + aDir.Z() * (aP.Z() - aLoc.Z());
        gp_Trsf trsf;
        trsf.SetTranslation(gp_Vec(aDir) * d);
        projShape = projEdge.Moved(TopLoc_Location(trsf));
    }
    else {
        try {
            BRepOffsetAPI_NormalProjection mkProj(s.projFace);
            mkProj.Add(edge);
            mkProj.Build();
            projShape = mkProj.Projection();
        }
        catch (const Standard_Failure&) {
            projShape.Nullify();
        }
    }
    std::vector<Geom2> found;
    if (!projShape.IsNull()) {
        try {
            ShapeMap edges;
            TopExp::MapShapes(projShape, TopAbs_EDGE, edges);
            for (int i = 1; i <= edges.Extent(); ++i) {
                BRepBuilderAPI_Transform moved(edges(i), s.mov, /*copy=*/true);
                processEdge2(TopoDS::Edge(moved.Shape()), found);
            }
        }
        catch (const Standard_Failure&) {
            // an edge with no curve of its own: seen end-on or edge-on
            found.clear();
        }
    }
    if (found.empty()) {
        projectExactly(edge, found, s);
    }
    geos.insert(geos.end(), std::make_move_iterator(found.begin()), std::make_move_iterator(found.end()));
}

Geom2 importVertex(const TopoDS_Vertex& v, const Sketch& s)
{
    return point(s.local(projectOnPlane(BRep_Tool::Pnt(v), s)));
}

// fitArcs: arcs of one circle where a face crosses the plane, as one.
bool fitArcs(std::vector<Geom2>& geos, const gp_Pnt& P1, const gp_Pnt& P2, double tol, Geom2& out)
{
    double radius = 0.0;
    double m = 0.0;
    const Geom2* firstArc = nullptr;
    for (const Geom2& g : geos) {
        if (g.kind != 3) {
            return false;
        }
        if (radius == 0.0) {
            radius = g.r1;
            m = (g.last - g.first) * 0.5 + g.first;
            firstArc = &g;
        }
        else if (std::abs(radius - g.r1) > tol) {
            return false;
        }
    }
    if (radius == 0.0) {
        return false;
    }
    const gp_Ax2 pos(gp_Pnt(firstArc->centre[0], firstArc->centre[1], firstArc->centre[2]),
                     dir(firstArc->axis), dir(firstArc->x_dir));
    occ::handle<Geom_Circle> circle = new Geom_Circle(pos, radius);
    if (P1.SquareDistance(P2) < Precision::Confusion()) {
        out = circleOf(circle);
        return true;
    }
    if (geos.size() == 1) {
        return false;
    }
    occ::handle<Geom_TrimmedCurve> first = new Geom_TrimmedCurve(circle, firstArc->first, firstArc->last);
    GeomLProp_CLProps prop(first, m, 0, Precision::Confusion());
    const gp_Pnt midPoint = prop.Value();
    GC_MakeArcOfCircle arc(P1, midPoint, P2);
    occ::handle<Geom_TrimmedCurve> t = arc.Value();
    out = trimmedOf(t->BasisCurve(), t->FirstParameter(), t->LastParameter());
    return true;
}

// A free-form crossing as a sketch wants it: the B-spline OCCT walked it
// as (of high degree and some 150 poles for a raised patch's loop), fitted
// again through points along it by their spacing, cubic to quintic, C2,
// within a millionth of its size; a curve of another type as it is.
TopoDS_Edge simplified(const TopoDS_Edge& edge)
{
    BRepAdaptor_Curve curve(edge);
    if (curve.GetType() != GeomAbs_BSplineCurve) {
        return edge;
    }
    Bnd_Box box;
    BRepBndLib::Add(edge, box);
    if (box.IsVoid()) {
        return edge;
    }
    const double tol = std::max(1e-7, 1e-6 * std::sqrt(box.SquareExtent()));
    const int n = std::max(64, 2 * curve.NbPoles());
    GCPnts_QuasiUniformAbscissa along(curve, n);
    if (!along.IsDone() || along.NbPoints() < 4) {
        return edge;
    }
    NCollection_Array1<gp_Pnt> points(1, along.NbPoints());
    for (int i = 1; i <= along.NbPoints(); ++i) {
        points(i) = curve.Value(along.Parameter(i));
    }
    GeomAPI_PointsToBSpline fit(points, Approx_ChordLength, 3, 5, GeomAbs_C2, tol);
    if (!fit.IsDone()) {
        return edge;
    }
    occ::handle<Geom_BSplineCurve> b = fit.Curve();
    if (b->NbPoles() >= curve.NbPoles()) {
        return edge;
    }
    // and between the points too, or the curve as OCCT walked it
    for (int i = 1; i < along.NbPoints(); ++i) {
        const gp_Pnt p = curve.Value(0.5 * (along.Parameter(i) + along.Parameter(i + 1)));
        GeomAPI_ProjectPointOnCurve on(p, b);
        if (on.NbPoints() == 0 || on.LowerDistance() > 10.0 * tol) {
            return edge;
        }
    }
    BRepBuilderAPI_MakeEdge made(b);
    return made.IsDone() ? made.Edge() : edge;
}

// rebuildExternalGeometry's intersection: where `ref` crosses the
// sketch's plane (FCBRepAlgoAPI_Section with the plane: the shape checked,
// the automatic fuzzy value, in parallel). Not carried: FreeCAD asks for
// the crossing approximated only after its section is built (the
// constructor builds it), which changes nothing, so a free-form face's
// crossing is a polyline of hundreds of points. Asked
// before it is built here, and simplified.
void intersect(const TopoDS_Shape& ref, std::vector<Geom2>& geos, const Sketch& s, double arcFit)
{
    if (!BRepCheck_Analyzer(ref).IsValid()) {
        throw Standard_Failure("Base shape is not valid for boolean operation");
    }
    BRepAlgoAPI_Section maker(ref, s.plane, false);
    Bnd_Box bounds;
    for (const TopoDS_Shape& a : maker.Arguments()) {
        BRepBndLib::Add(a, bounds);
    }
    for (const TopoDS_Shape& t : maker.Tools()) {
        BRepBndLib::Add(t, bounds);
    }
    maker.SetFuzzyValue(1.0 * std::sqrt(bounds.SquareExtent()) * Precision::Confusion());
    maker.SetRunParallel(true);
    // asked before the section is built, so a free-form face's crossing
    // is a curve, not a polyline
    maker.Approximation(true);
    maker.Build();
    if (!maker.IsDone()) {
        throw Standard_Failure("Failed to get intersection");
    }
    const TopoDS_Shape section = maker.Shape();
    ShapeMap edges;
    TopExp::MapShapes(section, TopAbs_EDGE, edges);
    std::vector<Geom2> found;
    for (int i = 1; i <= edges.Extent(); ++i) {
        processEdge(simplified(TopoDS::Edge(edges(i))), found, s);
    }
    // a face's crossing in arcs of one circle (a sphere's) as one arc
    if (ref.ShapeType() == TopAbs_FACE && found.size() > 1) {
        // makeElementWires' default: each wire grown by BRepBuilderAPI_MakeWire
        std::list<TopoDS_Edge> edgeList;
        for (int i = 1; i <= edges.Extent(); ++i) {
            edgeList.push_back(TopoDS::Edge(edges(i)));
        }
        std::vector<TopoDS_Wire> wires;
        while (!edgeList.empty()) {
            BRepBuilderAPI_MakeWire mkWire;
            mkWire.Add(edgeList.front());
            edgeList.pop_front();
            TopoDS_Wire wire = mkWire.Wire();
            bool more = true;
            while (more) {
                more = false;
                for (auto it = edgeList.begin(); it != edgeList.end(); ++it) {
                    mkWire.Add(*it);
                    if (mkWire.Error() != BRepBuilderAPI_DisconnectedWire) {
                        more = true;
                        edgeList.erase(it);
                        wire = mkWire.Wire();
                        break;
                    }
                }
            }
            wires.push_back(wire);
        }
        if (wires.size() == 1) {
            BRepTools_WireExplorer exp(wires[0]);
            const TopoDS_Vertex firstVertex = exp.CurrentVertex();
            // Not carried: FreeCAD's loop here never runs (`while
            // (!exp.More())`), so its last vertex is its first and two
            // arcs of one circle always come out a whole circle
            // (SketchObjectExternal.cpp:2622)
            TopoDS_Vertex lastVertex = firstVertex;
            const TopoDS_Edge* lastEdge = nullptr;
            TopoDS_Edge current;
            for (; exp.More(); exp.Next()) {
                current = exp.Current();
                lastEdge = &current;
                lastVertex = exp.CurrentVertex();
            }
            if (lastEdge != nullptr) {
                // the wire's end: the far vertex of its last edge
                const TopoDS_Vertex a = TopExp::FirstVertex(current, true);
                const TopoDS_Vertex b = TopExp::LastVertex(current, true);
                lastVertex = a.IsSame(lastVertex) ? b : a;
            }
            const gp_Pnt P1 = BRep_Tool::Pnt(firstVertex);
            const gp_Pnt P2 = BRep_Tool::Pnt(lastVertex);
            // the arcs are in the sketch's coordinates, their ends too
            Geom2 fitted {};
            if (fitArcs(found, s.local(P1), s.local(P2), arcFit, fitted)) {
                found.clear();
                found.push_back(fitted);
            }
        }
    }
    geos.insert(geos.end(), found.begin(), found.end());
    // the crossing's points no edge holds (an edge piercing the plane)
    for (TopExp_Explorer x(section, TopAbs_VERTEX, TopAbs_EDGE); x.More(); x.Next()) {
        geos.push_back(importVertex(TopoDS::Vertex(x.Current()), s));
    }
}

}  // namespace

rust::Vec<Geom2> external_geometry(
    const Shape& shape,
    uint8_t kind,
    uint32_t index,
    const SketchFrame& frame,
    bool intersection,
    double arc_fit_tolerance
)
{
    const Sketch s(frame);
    const TopoDS_Shape ref = element(shape.shape, kind, index);
    std::vector<Geom2> geos;
    if (intersection) {
        intersect(ref, geos, s, arc_fit_tolerance);
    }
    else {
        switch (ref.ShapeType()) {
            case TopAbs_EDGE:
                processEdge(TopoDS::Edge(ref), geos, s);
                break;
            case TopAbs_VERTEX:
                geos.push_back(importVertex(TopoDS::Vertex(ref), s));
                break;
            default:
                // a face's edges come one by one, each linked (the kernel's
                // Project Geometry of a face)
                throw Standard_Failure("A face is projected by its edges");
        }
    }
    rust::Vec<Geom2> out;
    out.reserve(geos.size());
    for (Geom2& g : geos) {
        out.push_back(std::move(g));
    }
    return out;
}

Geom2 curve_seen(const Shape& shape, uint32_t index, const SketchFrame& frame)
{
    const Sketch s(frame);
    const TopoDS_Edge edge = TopoDS::Edge(element(shape.shape, 1, index));
    BRepAdaptor_Curve curve(edge);
    const double first = curve.FirstParameter();
    const double last = curve.LastParameter();
    if (curve.GetType() == GeomAbs_Ellipse) {
        occ::handle<Geom_Ellipse> e = new Geom_Ellipse(curve.Ellipse());
        e->Transform(s.mov);
        if (std::abs(std::abs(e->Axis().Direction().Z()) - 1.0) < 1e-9) {
            if (BRep_Tool::IsClosed(edge)) {
                return ellipseOf(e);
            }
            return trimmedOf(e, first, last);
        }
    }
    // exact: OCCT's own NURBS of it (a conic's is rational), clamped
    const occ::handle<Geom_BSplineCurve> spline = nurbsOf(edge);
    spline->Transform(s.mov);
    return splineOf(spline);
}

rust::Vec<uint32_t> seam_edges(const Shape& shape)
{
    ShapeMap edges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    std::vector<bool> seam(edges.Extent() + 1, false);
    for (TopExp_Explorer f(shape.shape, TopAbs_FACE); f.More(); f.Next()) {
        const TopoDS_Face& face = TopoDS::Face(f.Current());
        for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
            const int i = edges.FindIndex(e.Current());
            if (i > 0 && !seam[i] && BRep_Tool::IsClosed(TopoDS::Edge(e.Current()), face)) {
                seam[i] = true;
            }
        }
    }
    rust::Vec<uint32_t> out;
    for (int i = 1; i <= edges.Extent(); ++i) {
        if (seam[i]) {
            out.push_back(static_cast<uint32_t>(i));
        }
    }
    return out;
}

rust::Vec<uint32_t> seam_split_edges(const Shape& shape)
{
    ShapeMap edges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    const int n = edges.Extent();
    std::vector<bool> seam(n + 1, false);
    for (TopExp_Explorer f(shape.shape, TopAbs_FACE); f.More(); f.Next()) {
        const TopoDS_Face& face = TopoDS::Face(f.Current());
        for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
            const int i = edges.FindIndex(e.Current());
            if (i > 0 && BRep_Tool::IsClosed(TopoDS::Edge(e.Current()), face)) {
                seam[i] = true;
            }
        }
    }
    std::vector<int> leader(n + 1);
    for (int i = 0; i <= n; ++i) {
        leader[i] = i;
    }
    const auto root = [&leader](int i) {
        while (leader[i] != i) {
            leader[i] = leader[leader[i]];
            i = leader[i];
        }
        return i;
    };
    // an edge and the faces it lies on, a vertex and the edges at it
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher>
        facesOf, edgesAt;
    TopExp::MapShapesAndUniqueAncestors(shape.shape, TopAbs_EDGE, TopAbs_FACE, facesOf);
    TopExp::MapShapesAndUniqueAncestors(shape.shape, TopAbs_VERTEX, TopAbs_EDGE, edgesAt);
    const auto sameFaces = [&facesOf](const TopoDS_Shape& a, const TopoDS_Shape& b) {
        const NCollection_List<TopoDS_Shape>& fa = facesOf.FindFromKey(a);
        const NCollection_List<TopoDS_Shape>& fb = facesOf.FindFromKey(b);
        if (fa.Extent() != fb.Extent()) {
            return false;
        }
        for (NCollection_List<TopoDS_Shape>::Iterator i(fa); i.More(); i.Next()) {
            if (!fb.Contains(i.Value())) {
                return false;
            }
        }
        return true;
    };
    // the angle a dress-up follows an edge round: an edge drawn as one takes
    // a fillet as one (ChFi3d_Builder, angular)
    static constexpr double tangent = 1e-2; // static: read by a lambda (wires.h says why)
    const auto goesOn = [](const TopoDS_Edge& a, const TopoDS_Edge& b, const TopoDS_Vertex& v) {
        BRepAdaptor_Curve ca(a), cb(b);
        gp_Pnt p;
        gp_Vec da, db;
        ca.D1(BRep_Tool::Parameter(v, a), p, da);
        cb.D1(BRep_Tool::Parameter(v, b), p, db);
        if (da.Magnitude() < 1e-12 || db.Magnitude() < 1e-12) {
            return false;
        }
        const double angle = da.Angle(db);
        return std::min(angle, M_PI - angle) < tangent;
    };
    for (int k = 1; k <= edgesAt.Extent(); ++k) {
        bool atSeam = false;
        std::vector<int> others;
        for (NCollection_List<TopoDS_Shape>::Iterator i(edgesAt(k)); i.More(); i.Next()) {
            const int e = edges.FindIndex(i.Value());
            if (e <= 0 || BRep_Tool::Degenerated(TopoDS::Edge(i.Value()))) {
                continue;
            }
            if (seam[e]) {
                atSeam = true;
            } else {
                others.push_back(e);
            }
        }
        if (!atSeam || others.size() != 2 || others[0] == others[1]) {
            continue;
        }
        const TopoDS_Edge& a = TopoDS::Edge(edges(others[0]));
        const TopoDS_Edge& b = TopoDS::Edge(edges(others[1]));
        if (sameFaces(a, b) && goesOn(a, b, TopoDS::Vertex(edgesAt.FindKey(k)))) {
            const int ra = root(others[0]);
            const int rb = root(others[1]);
            leader[std::max(ra, rb)] = std::min(ra, rb);
        }
    }
    rust::Vec<uint32_t> out;
    out.reserve(n);
    for (int i = 1; i <= n; ++i) {
        out.push_back(static_cast<uint32_t>(root(i)));
    }
    return out;
}

std::unique_ptr<Shape> vertex_shape(std::array<double, 3> point)
{
    auto s = std::make_unique<Shape>();
    s->shape = BRepBuilderAPI_MakeVertex(gp_Pnt(point[0], point[1], point[2])).Shape();
    return s;
}

}  // namespace cad_occt
