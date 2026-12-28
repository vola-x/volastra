// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Curves and surfaces from the app's descriptions and back
// (src/geom.rs). FreeCAD's Geometry.cpp makes each kind with OCCT's own
// constructors (GeomLineSegment, GeomCircle, GeomBSplineCurve...); so
// does this, one function for all of them. Not carried: FreeCAD's
// GeomBSplineCurve::setPole, which drops a weight that is not above zero
// and keeps a weight sum that no longer holds (Geometry.cpp:1521,
// 1539-1557): a description with such a weight is refused before OCCT
// sees it (geom.rs), and OCCT's own check stands behind that.
#include "cad-occt/src/ops_ffi.rs.h"

#include <BRep_Tool.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <GeomLProp_SLProps.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_BezierSurface.hxx>
#include <Geom_Circle.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_Ellipse.hxx>
#include <Geom_Hyperbola.hxx>
#include <Geom_Line.hxx>
#include <Geom_OffsetCurve.hxx>
#include <Geom_OffsetSurface.hxx>
#include <Geom_Parabola.hxx>
#include <Geom_Plane.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_SphericalSurface.hxx>
#include <Geom_SurfaceOfLinearExtrusion.hxx>
#include <Geom_SurfaceOfRevolution.hxx>
#include <Geom_ToroidalSurface.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_Array2.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <cmath>
#include <string>
#include <algorithm>
#include <gp_Ax2.hxx>
#include <gp_Ax3.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

gp_Pnt at(const std::array<double, 9>& f)
{
    return gp_Pnt(f[0], f[1], f[2]);
}

gp_Ax2 ax2(const std::array<double, 9>& f)
{
    return gp_Ax2(gp_Pnt(f[0], f[1], f[2]), gp_Dir(f[3], f[4], f[5]), gp_Dir(f[6], f[7], f[8]));
}

gp_Ax3 ax3(const std::array<double, 9>& f)
{
    return gp_Ax3(ax2(f));
}

std::array<double, 9> frameOf(const gp_Ax2& a)
{
    const gp_Pnt& p = a.Location();
    const gp_Dir& z = a.Direction();
    const gp_Dir& x = a.XDirection();
    return {p.X(), p.Y(), p.Z(), z.X(), z.Y(), z.Z(), x.X(), x.Y(), x.Z()};
}

std::array<double, 9> frameOf(const gp_Ax3& a)
{
    // location, z and x; a left-handed frame's hand goes in the record's
    // `left` (its y is x by z), set where the surface is described
    const gp_Pnt& p = a.Location();
    const gp_Dir& z = a.Direction();
    const gp_Dir& x = a.XDirection();
    return {p.X(), p.Y(), p.Z(), z.X(), z.Y(), z.Z(), x.X(), x.Y(), x.Z()};
}

NCollection_Array1<gp_Pnt> poles1(const rust::Vec<double>& v)
{
    const int n = static_cast<int>(v.size() / 3);
    if (n < 2) {
        throw Standard_Failure("cad-occt: a curve needs two poles at least");
    }
    NCollection_Array1<gp_Pnt> out(1, n);
    for (int i = 0; i < n; ++i) {
        out.SetValue(i + 1, gp_Pnt(v[3 * i], v[3 * i + 1], v[3 * i + 2]));
    }
    return out;
}

NCollection_Array1<double> reals(const rust::Vec<double>& v)
{
    NCollection_Array1<double> out(1, static_cast<int>(v.size()));
    for (size_t i = 0; i < v.size(); ++i) {
        out.SetValue(static_cast<int>(i) + 1, v[i]);
    }
    return out;
}

NCollection_Array1<int> ints(const rust::Vec<int32_t>& v)
{
    NCollection_Array1<int> out(1, static_cast<int>(v.size()));
    for (size_t i = 0; i < v.size(); ++i) {
        out.SetValue(static_cast<int>(i) + 1, v[i]);
    }
    return out;
}

occ::handle<Geom_Curve> makeCurve(rust::Slice<const CurveRec> chain, size_t i)
{
    if (i >= chain.size()) {
        throw Standard_Failure("cad-occt: a curve's basis is missing");
    }
    const CurveRec& r = chain[i];
    switch (r.kind) {
        case 0:
            return new Geom_Line(gp_Ax1(at(r.frame), gp_Dir(r.frame[3], r.frame[4], r.frame[5])));
        case 1:
            return new Geom_Circle(ax2(r.frame), r.r1);
        case 2:
            return new Geom_Ellipse(ax2(r.frame), r.r1, r.r2);
        case 3:
            return new Geom_Hyperbola(ax2(r.frame), r.r1, r.r2);
        case 4:
            return new Geom_Parabola(ax2(r.frame), r.r1);
        case 5: {
            const NCollection_Array1<gp_Pnt> poles = poles1(r.poles);
            if (r.weights.empty()) {
                return new Geom_BezierCurve(poles);
            }
            return new Geom_BezierCurve(poles, reals(r.weights));
        }
        case 6: {
            const NCollection_Array1<gp_Pnt> poles = poles1(r.poles);
            if (r.weights.empty()) {
                return new Geom_BSplineCurve(poles, reals(r.knots), ints(r.multiplicities), r.degree, r.periodic);
            }
            return new Geom_BSplineCurve(
                poles,
                reals(r.weights),
                reals(r.knots),
                ints(r.multiplicities),
                r.degree,
                r.periodic
            );
        }
        case 7:
            return new Geom_TrimmedCurve(makeCurve(chain, i + 1), r.first, r.last);
        case 8:
            return new Geom_OffsetCurve(makeCurve(chain, i + 1), r.r2, gp_Dir(r.frame[3], r.frame[4], r.frame[5]));
        default:
            throw Standard_Failure("cad-occt: no such kind of curve");
    }
}

void describeCurve(const occ::handle<Geom_Curve>& c, rust::Vec<CurveRec>& out)
{
    CurveRec r {};
    if (auto line = occ::down_cast<Geom_Line>(c)) {
        r.kind = 0;
        const gp_Ax1& a = line->Position();
        const gp_Dir& d = a.Direction();
        r.frame = {a.Location().X(), a.Location().Y(), a.Location().Z(), d.X(), d.Y(), d.Z(), 0, 0, 0};
        out.push_back(r);
        return;
    }
    if (auto circle = occ::down_cast<Geom_Circle>(c)) {
        r.kind = 1;
        r.frame = frameOf(circle->Position());
        r.r1 = circle->Radius();
        out.push_back(r);
        return;
    }
    if (auto e = occ::down_cast<Geom_Ellipse>(c)) {
        r.kind = 2;
        r.frame = frameOf(e->Position());
        r.r1 = e->MajorRadius();
        r.r2 = e->MinorRadius();
        out.push_back(r);
        return;
    }
    if (auto h = occ::down_cast<Geom_Hyperbola>(c)) {
        r.kind = 3;
        r.frame = frameOf(h->Position());
        r.r1 = h->MajorRadius();
        r.r2 = h->MinorRadius();
        out.push_back(r);
        return;
    }
    if (auto p = occ::down_cast<Geom_Parabola>(c)) {
        r.kind = 4;
        r.frame = frameOf(p->Position());
        r.r1 = p->Focal();
        out.push_back(r);
        return;
    }
    if (auto b = occ::down_cast<Geom_BezierCurve>(c)) {
        r.kind = 5;
        for (int i = 1; i <= b->NbPoles(); ++i) {
            const gp_Pnt& p = b->Pole(i);
            r.poles.push_back(p.X());
            r.poles.push_back(p.Y());
            r.poles.push_back(p.Z());
            if (b->IsRational()) {
                r.weights.push_back(b->Weight(i));
            }
        }
        r.degree = b->Degree();
        out.push_back(r);
        return;
    }
    if (auto b = occ::down_cast<Geom_BSplineCurve>(c)) {
        r.kind = 6;
        for (int i = 1; i <= b->NbPoles(); ++i) {
            const gp_Pnt& p = b->Pole(i);
            r.poles.push_back(p.X());
            r.poles.push_back(p.Y());
            r.poles.push_back(p.Z());
            if (b->IsRational()) {
                r.weights.push_back(b->Weight(i));
            }
        }
        for (int i = 1; i <= b->NbKnots(); ++i) {
            r.knots.push_back(b->Knot(i));
            r.multiplicities.push_back(b->Multiplicity(i));
        }
        r.degree = b->Degree();
        r.periodic = b->IsPeriodic();
        out.push_back(r);
        return;
    }
    if (auto t = occ::down_cast<Geom_TrimmedCurve>(c)) {
        r.kind = 7;
        r.first = t->FirstParameter();
        r.last = t->LastParameter();
        out.push_back(r);
        describeCurve(t->BasisCurve(), out);
        return;
    }
    if (auto o = occ::down_cast<Geom_OffsetCurve>(c)) {
        r.kind = 8;
        r.r2 = o->Offset();
        const gp_Dir& d = o->Direction();
        r.frame = {0, 0, 0, d.X(), d.Y(), d.Z(), 0, 0, 0};
        out.push_back(r);
        describeCurve(o->BasisCurve(), out);
        return;
    }
    throw Standard_Failure("cad-occt: a kind of curve the app does not describe");
}

NCollection_Array2<gp_Pnt> poles2(const SurfaceRec& r)
{
    const int nu = r.u_count;
    const int nv = r.v_count;
    if (nu < 2 || nv < 2 || static_cast<size_t>(3 * nu * nv) != r.poles.size()) {
        throw Standard_Failure("cad-occt: a surface's poles do not fill its grid");
    }
    NCollection_Array2<gp_Pnt> out(1, nu, 1, nv);
    for (int i = 0; i < nu; ++i) {
        for (int j = 0; j < nv; ++j) {
            const size_t k = 3 * static_cast<size_t>(i * nv + j);
            out.SetValue(i + 1, j + 1, gp_Pnt(r.poles[k], r.poles[k + 1], r.poles[k + 2]));
        }
    }
    return out;
}

NCollection_Array2<double> weights2(const SurfaceRec& r)
{
    NCollection_Array2<double> out(1, r.u_count, 1, r.v_count);
    for (int i = 0; i < r.u_count; ++i) {
        for (int j = 0; j < r.v_count; ++j) {
            out.SetValue(i + 1, j + 1, r.weights[static_cast<size_t>(i * r.v_count + j)]);
        }
    }
    return out;
}

occ::handle<Geom_Surface> makeSurface(rust::Slice<const SurfaceRec> chain, size_t i)
{
    if (i >= chain.size()) {
        throw Standard_Failure("cad-occt: a surface's basis is missing");
    }
    const SurfaceRec& r = chain[i];
    auto curveOf = [&]() {
        if (r.curve.empty()) {
            throw Standard_Failure("cad-occt: a swept surface without its curve");
        }
        rust::Slice<const CurveRec> c(r.curve.data(), r.curve.size());
        return makeCurve(c, 0);
    };
    // an elementary surface on a left-handed frame (a mirror image's):
    // its y reversed, x and z kept
    auto frame = [&]() {
        gp_Ax3 a = ax3(r.frame);
        if (r.left) {
            a.YReverse();
        }
        return a;
    };
    switch (r.kind) {
        case 0:
            return new Geom_Plane(frame());
        case 1:
            return new Geom_CylindricalSurface(frame(), r.r1);
        case 2:
            return new Geom_ConicalSurface(frame(), r.angle, r.r1);
        case 3:
            return new Geom_SphericalSurface(frame(), r.r1);
        case 4:
            return new Geom_ToroidalSurface(frame(), r.r1, r.r2);
        case 5: {
            const NCollection_Array2<gp_Pnt> poles = poles2(r);
            if (r.weights.empty()) {
                return new Geom_BezierSurface(poles);
            }
            return new Geom_BezierSurface(poles, weights2(r));
        }
        case 6: {
            const NCollection_Array2<gp_Pnt> poles = poles2(r);
            if (r.weights.empty()) {
                return new Geom_BSplineSurface(
                    poles, reals(r.u_knots), reals(r.v_knots), ints(r.u_multiplicities),
                    ints(r.v_multiplicities), r.u_degree, r.v_degree, r.u_periodic, r.v_periodic
                );
            }
            return new Geom_BSplineSurface(
                poles, weights2(r), reals(r.u_knots), reals(r.v_knots), ints(r.u_multiplicities),
                ints(r.v_multiplicities), r.u_degree, r.v_degree, r.u_periodic, r.v_periodic
            );
        }
        case 7:
            return new Geom_SurfaceOfRevolution(
                curveOf(), gp_Ax1(at(r.frame), gp_Dir(r.frame[3], r.frame[4], r.frame[5]))
            );
        case 8:
            return new Geom_SurfaceOfLinearExtrusion(curveOf(), gp_Dir(r.frame[3], r.frame[4], r.frame[5]));
        case 9:
            return new Geom_OffsetSurface(makeSurface(chain, i + 1), r.angle);
        case 10:
            return new Geom_RectangularTrimmedSurface(
                makeSurface(chain, i + 1), r.bounds[0], r.bounds[1], r.bounds[2], r.bounds[3]
            );
        default:
            throw Standard_Failure("cad-occt: no such kind of surface");
    }
}

void describeSurface(const occ::handle<Geom_Surface>& s, rust::Vec<SurfaceRec>& out)
{
    SurfaceRec r {};
    if (auto p = occ::down_cast<Geom_Plane>(s)) {
        r.kind = 0;
        r.frame = frameOf(p->Position());
        r.left = !p->Position().Direct();
    }
    else if (auto c = occ::down_cast<Geom_CylindricalSurface>(s)) {
        r.kind = 1;
        r.frame = frameOf(c->Position());
        r.left = !c->Position().Direct();
        r.r1 = c->Radius();
    }
    else if (auto c = occ::down_cast<Geom_ConicalSurface>(s)) {
        r.kind = 2;
        r.frame = frameOf(c->Position());
        r.left = !c->Position().Direct();
        r.r1 = c->RefRadius();
        r.angle = c->SemiAngle();
    }
    else if (auto c = occ::down_cast<Geom_SphericalSurface>(s)) {
        r.kind = 3;
        r.frame = frameOf(c->Position());
        r.left = !c->Position().Direct();
        r.r1 = c->Radius();
    }
    else if (auto t = occ::down_cast<Geom_ToroidalSurface>(s)) {
        r.kind = 4;
        r.frame = frameOf(t->Position());
        r.left = !t->Position().Direct();
        r.r1 = t->MajorRadius();
        r.r2 = t->MinorRadius();
    }
    else if (auto b = occ::down_cast<Geom_BezierSurface>(s)) {
        r.kind = 5;
        r.u_count = b->NbUPoles();
        r.v_count = b->NbVPoles();
        const bool rational = b->IsURational() || b->IsVRational();
        for (int i = 1; i <= r.u_count; ++i) {
            for (int j = 1; j <= r.v_count; ++j) {
                const gp_Pnt& q = b->Pole(i, j);
                r.poles.push_back(q.X());
                r.poles.push_back(q.Y());
                r.poles.push_back(q.Z());
                if (rational) {
                    r.weights.push_back(b->Weight(i, j));
                }
            }
        }
        r.u_degree = b->UDegree();
        r.v_degree = b->VDegree();
    }
    else if (auto b = occ::down_cast<Geom_BSplineSurface>(s)) {
        r.kind = 6;
        r.u_count = b->NbUPoles();
        r.v_count = b->NbVPoles();
        const bool rational = b->IsURational() || b->IsVRational();
        for (int i = 1; i <= r.u_count; ++i) {
            for (int j = 1; j <= r.v_count; ++j) {
                const gp_Pnt& q = b->Pole(i, j);
                r.poles.push_back(q.X());
                r.poles.push_back(q.Y());
                r.poles.push_back(q.Z());
                if (rational) {
                    r.weights.push_back(b->Weight(i, j));
                }
            }
        }
        for (int i = 1; i <= b->NbUKnots(); ++i) {
            r.u_knots.push_back(b->UKnot(i));
            r.u_multiplicities.push_back(b->UMultiplicity(i));
        }
        for (int i = 1; i <= b->NbVKnots(); ++i) {
            r.v_knots.push_back(b->VKnot(i));
            r.v_multiplicities.push_back(b->VMultiplicity(i));
        }
        r.u_degree = b->UDegree();
        r.v_degree = b->VDegree();
        r.u_periodic = b->IsUPeriodic();
        r.v_periodic = b->IsVPeriodic();
    }
    else if (auto v = occ::down_cast<Geom_SurfaceOfRevolution>(s)) {
        r.kind = 7;
        const gp_Ax1 a = v->Axis();
        const gp_Dir& d = a.Direction();
        r.frame = {a.Location().X(), a.Location().Y(), a.Location().Z(), d.X(), d.Y(), d.Z(), 0, 0, 0};
        describeCurve(v->BasisCurve(), r.curve);
    }
    else if (auto e = occ::down_cast<Geom_SurfaceOfLinearExtrusion>(s)) {
        r.kind = 8;
        const gp_Dir& d = e->Direction();
        r.frame = {0, 0, 0, d.X(), d.Y(), d.Z(), 0, 0, 0};
        describeCurve(e->BasisCurve(), r.curve);
    }
    else if (auto o = occ::down_cast<Geom_OffsetSurface>(s)) {
        r.kind = 9;
        r.angle = o->Offset();
        out.push_back(r);
        describeSurface(o->BasisSurface(), out);
        return;
    }
    else if (auto t = occ::down_cast<Geom_RectangularTrimmedSurface>(s)) {
        r.kind = 10;
        t->Bounds(r.bounds[0], r.bounds[1], r.bounds[2], r.bounds[3]);
        out.push_back(r);
        describeSurface(t->BasisSurface(), out);
        return;
    }
    else {
        throw Standard_Failure("cad-occt: a kind of surface the app does not describe");
    }
    out.push_back(r);
}

const occ::handle<Geom_Curve>& curveOf(const CurveHandle& c)
{
    if (c.curve.IsNull()) {
        throw Standard_Failure("cad-occt: no curve");
    }
    return c.curve;
}

const occ::handle<Geom_Surface>& surfaceOf(const SurfaceHandle& s)
{
    if (s.surface.IsNull()) {
        throw Standard_Failure("cad-occt: no surface");
    }
    return s.surface;
}

}  // namespace

std::unique_ptr<CurveHandle> curve_make(rust::Slice<const CurveRec> chain)
{
    auto out = std::make_unique<CurveHandle>();
    out->curve = makeCurve(chain, 0);
    return out;
}

rust::Vec<CurveRec> curve_describe(const CurveHandle& curve)
{
    rust::Vec<CurveRec> out;
    describeCurve(curveOf(curve), out);
    return out;
}

std::array<double, 3> curve_value(const CurveHandle& curve, double t)
{
    const gp_Pnt p = curveOf(curve)->Value(t);
    return {p.X(), p.Y(), p.Z()};
}

std::array<double, 6> curve_d1(const CurveHandle& curve, double t)
{
    gp_Pnt p;
    gp_Vec v;
    curveOf(curve)->D1(t, p, v);
    return {p.X(), p.Y(), p.Z(), v.X(), v.Y(), v.Z()};
}

std::array<double, 4> curve_range(const CurveHandle& curve)
{
    const occ::handle<Geom_Curve>& c = curveOf(curve);
    return {c->FirstParameter(), c->LastParameter(), c->IsClosed() ? 1.0 : 0.0, c->IsPeriodic() ? 1.0 : 0.0};
}

// A range a curve or a surface can be bounded by: low to high, finite,
// and within its ends where it has ends. BRepBuilderAPI_MakeEdge and
// MakeFace fold a periodic range into the period, so an empty one is the
// whole circle and a backward one the long way round, and extrapolate a
// bounded surface past its edge into an invalid face.
// A periodic range longer than the period is folded as FreeCAD's
// Part.Edge folds it, so a curve is evaluated across its seam.
void checkRange(double lo, double hi, bool periodic, double first, double last, const char* what)
{
    if (!std::isfinite(lo) || !std::isfinite(hi) || !(lo < hi)) {
        throw Standard_Failure((std::string("cad-occt: ") + what + " runs from a lower parameter to a higher").c_str());
    }
    const double tol = Precision::PConfusion() * std::max(1.0, hi - lo);
    if (!periodic && (lo < first - tol || hi > last + tol)) {
        throw Standard_Failure((std::string("cad-occt: ") + what + " runs past where its geometry ends").c_str());
    }
}

std::unique_ptr<Shape> curve_edge(const CurveHandle& curve, double first, double last)
{
    const occ::handle<Geom_Curve>& c = curveOf(curve);
    // MakeEdge reads a trimmed curve's range on its basis, as here
    occ::handle<Geom_Curve> basis = c;
    while (auto t = occ::down_cast<Geom_TrimmedCurve>(basis)) {
        basis = t->BasisCurve();
    }
    checkRange(first, last, basis->IsPeriodic(), basis->FirstParameter(), basis->LastParameter(), "an edge");
    BRepBuilderAPI_MakeEdge make(c, first, last);
    if (!make.IsDone()) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    auto out = std::make_unique<Shape>();
    out->shape = make.Edge();
    return out;
}

std::unique_ptr<CurveHandle> edge_curve(const Shape& shape, uint32_t edge)
{
    ShapeMap edges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    if (edge < 1 || static_cast<int>(edge) > edges.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    double f = 0, l = 0;
    TopLoc_Location loc;
    occ::handle<Geom_Curve> c = BRep_Tool::Curve(TopoDS::Edge(edges(static_cast<int>(edge))), loc, f, l);
    if (c.IsNull()) {
        throw Standard_Failure("cad-occt: an edge without a 3D curve");
    }
    auto out = std::make_unique<CurveHandle>();
    // placed where the edge is, trimmed to it
    occ::handle<Geom_Curve> placed = occ::down_cast<Geom_Curve>(c->Transformed(loc.Transformation()));
    out->curve = new Geom_TrimmedCurve(placed, f, l);
    return out;
}

std::unique_ptr<SurfaceHandle> surface_make(rust::Slice<const SurfaceRec> chain)
{
    auto out = std::make_unique<SurfaceHandle>();
    out->surface = makeSurface(chain, 0);
    return out;
}

rust::Vec<SurfaceRec> surface_describe(const SurfaceHandle& surface)
{
    rust::Vec<SurfaceRec> out;
    describeSurface(surfaceOf(surface), out);
    return out;
}

std::array<double, 3> surface_value(const SurfaceHandle& surface, double u, double v)
{
    const gp_Pnt p = surfaceOf(surface)->Value(u, v);
    return {p.X(), p.Y(), p.Z()};
}

std::array<double, 3> surface_normal(const SurfaceHandle& surface, double u, double v)
{
    GeomLProp_SLProps props(surfaceOf(surface), u, v, 1, Precision::Confusion());
    if (!props.IsNormalDefined()) {
        throw Standard_Failure("cad-occt: no normal there");
    }
    const gp_Dir& n = props.Normal();
    return {n.X(), n.Y(), n.Z()};
}

std::array<double, 4> surface_bounds(const SurfaceHandle& surface)
{
    std::array<double, 4> b {};
    surfaceOf(surface)->Bounds(b[0], b[1], b[2], b[3]);
    return b;
}

std::unique_ptr<Shape> surface_face(const SurfaceHandle& surface, std::array<double, 4> bounds)
{
    const occ::handle<Geom_Surface>& s = surfaceOf(surface);
    occ::handle<Geom_Surface> basis = s;
    while (auto t = occ::down_cast<Geom_RectangularTrimmedSurface>(basis)) {
        basis = t->BasisSurface();
    }
    double u0, u1, v0, v1;
    basis->Bounds(u0, u1, v0, v1);
    checkRange(bounds[0], bounds[1], basis->IsUPeriodic(), u0, u1, "a face");
    checkRange(bounds[2], bounds[3], basis->IsVPeriodic(), v0, v1, "a face");
    BRepBuilderAPI_MakeFace make(s, bounds[0], bounds[1], bounds[2], bounds[3], Precision::Confusion());
    if (!make.IsDone()) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    auto out = std::make_unique<Shape>();
    out->shape = make.Face();
    return out;
}

std::unique_ptr<SurfaceHandle> face_surface(const Shape& shape, uint32_t face)
{
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    if (face < 1 || static_cast<int>(face) > faces.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    TopLoc_Location loc;
    occ::handle<Geom_Surface> s = BRep_Tool::Surface(TopoDS::Face(faces(static_cast<int>(face))), loc);
    if (s.IsNull()) {
        throw Standard_Failure("cad-occt: a face without a surface");
    }
    auto out = std::make_unique<SurfaceHandle>();
    out->surface = loc.IsIdentity() ? s : occ::down_cast<Geom_Surface>(s->Transformed(loc.Transformation()));
    return out;
}

}  // namespace cad_occt
