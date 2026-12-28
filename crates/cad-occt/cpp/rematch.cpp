// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Update from File's measures (rematch.h): rematch.py's, over OCCT
// directly.

#include "cad-occt/cpp/rematch.h"

#include <algorithm>
#include <cmath>

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepLProp_SLProps.hxx>
#include <BRepTools.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_BezierSurface.hxx>
#include <Geom_Curve.hxx>
#include <Geom_Surface.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Vertex.hxx>
#include <gp_Circ.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Elips.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>

#include "cad-occt/src/rematch_ffi.rs.h"

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

void push(rust::Vec<double>& v, const gp_XYZ& p)
{
    v.push_back(p.X());
    v.push_back(p.Y());
    v.push_back(p.Z());
}

// a line's or a plane's point nearest the origin along `d` (unit)
gp_XYZ foot(const gp_XYZ& p, const gp_XYZ& d)
{
    return p - d * p.Dot(d);
}

// The 2D classification FreeCAD's Face.isPartOfDomain makes: inside or on.
class Domain {
public:
    explicit Domain(const TopoDS_Face& face)
        : face_(face)
    {
        double tol = Precision::Confusion();
        TopLoc_Location loc;
        occ::handle<Geom_Surface> surf = BRep_Tool::Surface(face, loc);
        if (!surf.IsNull()) {
            double u1, u2, v1, v2;
            surf->Bounds(u1, u2, v1, v2);
            if (std::isfinite(u1) && std::isfinite(u2) && std::isfinite(v1) && std::isfinite(v2)) {
                double dia = std::sqrt((u2 - u1) * (u2 - u1) + (v2 - v1) * (v2 - v1)) / 400.0;
                tol = std::max(dia, tol);
            }
        }
        classifier_ = std::make_unique<BRepTopAdaptor_FClass2d>(face, tol);
    }
    bool has(double u, double v) const
    {
        TopAbs_State s = classifier_->Perform(gp_Pnt2d(u, v));
        return s == TopAbs_IN || s == TopAbs_ON;
    }

private:
    TopoDS_Face face_;
    std::unique_ptr<BRepTopAdaptor_FClass2d> classifier_;
};

gp_Dir normalAt(const TopoDS_Face& face, const BRepAdaptor_Surface& surf, double u, double v, bool& ok)
{
    BRepLProp_SLProps props(surf, u, v, 1, Precision::Confusion());
    ok = props.IsNormalDefined();
    if (!ok) {
        return gp_Dir(0, 0, 1);
    }
    gp_Dir n = props.Normal();
    if (face.Orientation() == TopAbs_REVERSED) {
        n.Reverse();
    }
    return n;
}

void measureFace(const TopoDS_Face& face, ElementMeasure& out)
{
    BRepAdaptor_Surface surf(face);
    GeomAbs_SurfaceType type = surf.GetType();
    out.geometry = static_cast<uint8_t>(type);
    switch (type) {
        case GeomAbs_Plane: {
            gp_Pln p = surf.Plane();
            gp_XYZ n = p.Axis().Direction().XYZ();
            push(out.carrier, n);
            push(out.carrier, n * p.Location().XYZ().Dot(n));
            break;
        }
        case GeomAbs_Cylinder: {
            gp_Cylinder c = surf.Cylinder();
            gp_XYZ d = c.Axis().Direction().XYZ();
            push(out.carrier, d);
            push(out.carrier, foot(c.Location().XYZ(), d));
            out.carrier.push_back(c.Radius());
            break;
        }
        case GeomAbs_Cone: {
            gp_Cone c = surf.Cone();
            push(out.carrier, c.Axis().Direction().XYZ());
            push(out.carrier, c.Apex().XYZ());
            out.carrier.push_back(std::abs(c.SemiAngle()));
            break;
        }
        case GeomAbs_Sphere: {
            gp_Sphere s = surf.Sphere();
            push(out.carrier, s.Location().XYZ());
            out.carrier.push_back(s.Radius());
            break;
        }
        case GeomAbs_Torus: {
            gp_Torus t = surf.Torus();
            push(out.carrier, t.Axis().Direction().XYZ());
            push(out.carrier, t.Location().XYZ());
            out.carrier.push_back(t.MajorRadius());
            out.carrier.push_back(t.MinorRadius());
            break;
        }
        case GeomAbs_BSplineSurface: {
            occ::handle<Geom_BSplineSurface> b = surf.BSpline();
            int nu = b->NbUPoles(), nv = b->NbVPoles();
            out.carrier.push_back(b->UDegree());
            out.carrier.push_back(b->VDegree());
            out.carrier.push_back(nu);
            out.carrier.push_back(nv);
            const int at[5][2] = {{1, 1}, {nu, 1}, {1, nv}, {nu, nv}, {nu / 2 + 1, nv / 2 + 1}};
            for (const auto& ij : at) {
                push(out.carrier, b->Pole(ij[0], ij[1]).XYZ());
            }
            break;
        }
        case GeomAbs_BezierSurface: {
            occ::handle<Geom_BezierSurface> b = surf.Bezier();
            int nu = b->NbUPoles(), nv = b->NbVPoles();
            out.carrier.push_back(b->UDegree());
            out.carrier.push_back(b->VDegree());
            out.carrier.push_back(nu);
            out.carrier.push_back(nv);
            const int at[5][2] = {{1, 1}, {nu, 1}, {1, nv}, {nu, nv}, {nu / 2 + 1, nv / 2 + 1}};
            for (const auto& ij : at) {
                push(out.carrier, b->Pole(ij[0], ij[1]).XYZ());
            }
            break;
        }
        default:
            // compared by its points (`carrier_distance`)
            break;
    }
    GProp_GProps props;
    BRepGProp::SurfaceProperties(face, props);
    out.size = props.Mass();
    gp_Pnt c = props.CentreOfMass();
    out.centre = {c.X(), c.Y(), c.Z()};

    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    Domain domain(face);
    // up to three points well inside it, spread over it: its middle, then
    // a grid ever finer
    std::vector<std::pair<double, double>> grid {{0.5, 0.5}, {0.25, 0.25}, {0.75, 0.75}, {0.25, 0.75},
                                                 {0.75, 0.25}};
    for (int i = 1; i < 6; ++i) {
        for (int j = 1; j < 6; ++j) {
            grid.emplace_back(i / 6.0, j / 6.0);
        }
    }
    for (int i = 1; i < 12; i += 2) {
        for (int j = 1; j < 12; j += 2) {
            grid.emplace_back(i / 12.0, j / 12.0);
        }
    }
    for (int i = 1; i < 48; i += 2) {
        for (int j = 1; j < 48; j += 2) {
            grid.emplace_back(i / 48.0, j / 48.0);
        }
    }
    int taken = 0;
    for (const auto& [a, b] : grid) {
        if (taken == 3) {
            break;
        }
        double u = u0 + (u1 - u0) * a, v = v0 + (v1 - v0) * b;
        if (!domain.has(u, v)) {
            continue;
        }
        bool ok = false;
        gp_Dir n = normalAt(face, surf, u, v, ok);
        if (!ok) {
            continue;
        }
        push(out.points, surf.Value(u, v).XYZ());
        push(out.normals, n.XYZ());
        ++taken;
    }
    // points just inside its edges, where they are on it (`_rim`)
    const double rim[8][2] = {{0.02, 0.5}, {0.98, 0.5}, {0.5, 0.02}, {0.5, 0.98},
                              {0.02, 0.02}, {0.98, 0.98}, {0.02, 0.98}, {0.98, 0.02}};
    for (const auto& r : rim) {
        double u = u0 + (u1 - u0) * r[0], v = v0 + (v1 - v0) * r[1];
        if (domain.has(u, v)) {
            push(out.rim, surf.Value(u, v).XYZ());
        }
    }
}

void measureEdge(const TopoDS_Edge& edge, ElementMeasure& out)
{
    out.degenerated = BRep_Tool::Degenerated(edge);
    TopoDS_Vertex first, last;
    ShapeMap vs;
    TopExp::MapShapes(edge, TopAbs_VERTEX, vs);
    // its ends as rematch.py takes them: its first and last vertex
    if (vs.Extent() > 0) {
        push(out.rim, BRep_Tool::Pnt(TopoDS::Vertex(vs(1))).XYZ());
        push(out.rim, BRep_Tool::Pnt(TopoDS::Vertex(vs(vs.Extent()))).XYZ());
    }
    if (out.degenerated) {
        return;
    }
    BRepAdaptor_Curve curve(edge);
    GeomAbs_CurveType type = curve.GetType();
    out.geometry = static_cast<uint8_t>(type);
    switch (type) {
        case GeomAbs_Line: {
            gp_Lin l = curve.Line();
            gp_XYZ d = l.Direction().XYZ();
            push(out.carrier, d);
            push(out.carrier, foot(l.Location().XYZ(), d));
            break;
        }
        case GeomAbs_Circle: {
            gp_Circ c = curve.Circle();
            push(out.carrier, c.Axis().Direction().XYZ());
            push(out.carrier, c.Location().XYZ());
            out.carrier.push_back(c.Radius());
            break;
        }
        case GeomAbs_Ellipse: {
            gp_Elips e = curve.Ellipse();
            push(out.carrier, e.Axis().Direction().XYZ());
            push(out.carrier, e.Location().XYZ());
            push(out.carrier, e.XAxis().Direction().XYZ());
            out.carrier.push_back(e.MajorRadius());
            out.carrier.push_back(e.MinorRadius());
            break;
        }
        case GeomAbs_BSplineCurve: {
            occ::handle<Geom_BSplineCurve> b = curve.BSpline();
            int n = b->NbPoles();
            out.carrier.push_back(b->Degree());
            out.carrier.push_back(n);
            for (int i : {1, n, n / 2 + 1}) {
                push(out.carrier, b->Pole(i).XYZ());
            }
            break;
        }
        case GeomAbs_BezierCurve: {
            occ::handle<Geom_BezierCurve> b = curve.Bezier();
            int n = b->NbPoles();
            out.carrier.push_back(b->Degree());
            out.carrier.push_back(n);
            for (int i : {1, n, n / 2 + 1}) {
                push(out.carrier, b->Pole(i).XYZ());
            }
            break;
        }
        default:
            break;
    }
    GProp_GProps props;
    BRepGProp::LinearProperties(edge, props);
    out.size = props.Mass();
    gp_Pnt c = props.CentreOfMass();
    out.centre = {c.X(), c.Y(), c.Z()};
    double a = curve.FirstParameter(), b = curve.LastParameter();
    for (double t : {0.25, 0.5, 0.75}) {
        push(out.points, curve.Value(a + (b - a) * t).XYZ());
    }
}

double distanceTo(const TopoDS_Shape& shape, const gp_Pnt& p)
{
    BRepExtrema_DistShapeShape dist(BRepBuilderAPI_MakeVertex(p).Vertex(), shape);
    if (!dist.IsDone()) {
        return std::numeric_limits<double>::infinity();
    }
    return dist.Value();
}

}  // namespace

Elements::Elements(const TopoDS_Shape& shape)
{
    if (!shape.IsNull()) {
        TopExp::MapShapes(shape, TopAbs_VERTEX, of_[0]);
        TopExp::MapShapes(shape, TopAbs_EDGE, of_[1]);
        TopExp::MapShapes(shape, TopAbs_FACE, of_[2]);
    }
}

std::array<double, 6> bound_box(const Shape& shape)
{
    std::array<double, 6> out;
    out.fill(std::nan(""));
    Bnd_Box box;
    BRepBndLib::Add(shape.shape, box);
    box.SetGap(0.0);
    if (!box.IsVoid()) {
        box.Get(out[0], out[1], out[2], out[3], out[4], out[5]);
    }
    return out;
}

std::unique_ptr<Elements> elements_of(const Shape& shape)
{
    return std::make_unique<Elements>(shape.shape);
}

uint32_t Elements::count(uint8_t kind) const
{
    return kind < 3 ? static_cast<uint32_t>(of_[kind].Extent()) : 0;
}

const TopoDS_Shape& Elements::at(uint8_t kind, uint32_t index) const
{
    if (kind > 2 || index < 1 || static_cast<int>(index) > of_[kind].Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    return of_[kind](static_cast<int>(index));
}

ElementMeasure Elements::measure(uint8_t kind, uint32_t index) const
{
    const TopoDS_Shape& el = at(kind, index);
    ElementMeasure out {};
    out.kind = kind;
    Bnd_Box box;
    BRepBndLib::Add(el, box);
    box.SetGap(0.0);
    if (!box.IsVoid()) {
        double x0, y0, z0, x1, y1, z1;
        box.Get(x0, y0, z0, x1, y1, z1);
        out.bbox = {x0, y0, z0, x1, y1, z1};
    }
    if (kind == 2) {
        measureFace(TopoDS::Face(el), out);
    }
    else if (kind == 1) {
        measureEdge(TopoDS::Edge(el), out);
    }
    else {
        gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(el));
        push(out.points, p.XYZ());
        out.centre = {p.X(), p.Y(), p.Z()};
    }
    return out;
}

double Elements::distance(uint8_t kind, uint32_t index, std::array<double, 3> point) const
{
    return distanceTo(at(kind, index), gp_Pnt(point[0], point[1], point[2]));
}

double Elements::boundary_distance(uint8_t kind, uint32_t index, std::array<double, 3> point) const
{
    const TopoDS_Shape& el = at(kind, index);
    BRep_Builder builder;
    TopoDS_Compound rim;
    builder.MakeCompound(rim);
    bool any = false;
    for (TopoDS_Iterator it(el); it.More(); it.Next()) {
        builder.Add(rim, it.Value());
        any = true;
    }
    if (!any) {
        return std::numeric_limits<double>::infinity();
    }
    return distanceTo(rim, gp_Pnt(point[0], point[1], point[2]));
}

double Elements::carrier_distance(uint8_t kind, uint32_t index, std::array<double, 3> point) const
{
    const TopoDS_Shape& el = at(kind, index);
    gp_Pnt p(point[0], point[1], point[2]);
    if (kind == 2) {
        TopLoc_Location loc;
        occ::handle<Geom_Surface> surf = BRep_Tool::Surface(TopoDS::Face(el), loc);
        if (surf.IsNull()) {
            return std::numeric_limits<double>::infinity();
        }
        occ::handle<Geom_Surface> placed = occ::down_cast<Geom_Surface>(surf->Transformed(loc.Transformation()));
        GeomAPI_ProjectPointOnSurf project(p, placed);
        return project.NbPoints() > 0 ? project.LowerDistance() : std::numeric_limits<double>::infinity();
    }
    if (kind == 1) {
        double a, b;
        TopLoc_Location loc;
        occ::handle<Geom_Curve> curve = BRep_Tool::Curve(TopoDS::Edge(el), loc, a, b);
        if (curve.IsNull()) {
            return std::numeric_limits<double>::infinity();
        }
        occ::handle<Geom_Curve> placed = occ::down_cast<Geom_Curve>(curve->Transformed(loc.Transformation()));
        GeomAPI_ProjectPointOnCurve project(p, placed);
        return project.NbPoints() > 0 ? project.LowerDistance() : std::numeric_limits<double>::infinity();
    }
    return BRep_Tool::Pnt(TopoDS::Vertex(el)).Distance(p);
}

std::array<double, 3> Elements::normal_at(uint32_t index, std::array<double, 3> point) const
{
    TopoDS_Face face = TopoDS::Face(at(2, index));
    TopLoc_Location loc;
    occ::handle<Geom_Surface> surf = BRep_Tool::Surface(face, loc);
    if (surf.IsNull()) {
        return {0, 0, 0};
    }
    occ::handle<Geom_Surface> placed = occ::down_cast<Geom_Surface>(surf->Transformed(loc.Transformation()));
    GeomAPI_ProjectPointOnSurf project(gp_Pnt(point[0], point[1], point[2]), placed);
    if (project.NbPoints() == 0) {
        return {0, 0, 0};
    }
    double u, v;
    project.LowerDistanceParameters(u, v);
    // a transformed surface keeps its parameters: the face's own
    BRepAdaptor_Surface adaptor(face, false);
    bool ok = false;
    gp_Dir n = normalAt(face, adaptor, u, v, ok);
    if (!ok) {
        return {0, 0, 0};
    }
    return {n.X(), n.Y(), n.Z()};
}

}  // namespace cad_occt
