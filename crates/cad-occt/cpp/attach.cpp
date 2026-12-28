// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The attacher's modes the app uses, ported
// from FreeCAD 26.3 line for line (src/Mod/Part/App/Attacher.cpp, with
// the app's patches): getPlanarFaceInfo (89), placementFactory (447),
// getInertialPropsOfShape (961), AttachEngine3D's FlatFace (1652),
// TangentPlane (1688), NormalToEdge and SectionOfRevolution (1771),
// ThreePointsPlane (1955), the O-modes (2132) and ObjectXY (1515),
// AttachEngineLine's TwoPointLine, IntersectionLine and its reuse of the
// 3D modes (2540), AttachEnginePoint's Vertex, CenterOfMass and its reuse
// (2964); Base::Rotation::makeRotationByAxes (Base/Rotation.cpp:541);
// Part::Tools::getNormal (Tools.cpp:736). Which mode a reference takes,
// what each reference must be, and the offset are the Rust side's
// (cad-features' attach.rs): here the arithmetic alone, so a frame
// comes out as FreeCAD's does to the last bits it can.
//
// Where FreeCAD keeps the old placement on a failure (positionBySupport's
// catch), this throws: the attachment fails, saying why.
#include "cad-occt/src/attach_ffi.rs.h"

#include <cmath>
#include <cstring>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepGProp.hxx>
#include <BRepLProp_SLProps.hxx>
#include <BRep_Tool.hxx>
#include <CSLib.hxx>
#include <GProp_GProps.hxx>
#include <GProp_PGProps.hxx>
#include <GeomAPI_IntSS.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomAdaptor_Curve.hxx>
#include <GeomLib_IsPlanarSurface.hxx>
#include <Geom_Plane.hxx>
#include <Precision.hxx>
#include <ShapeExtend_Explorer.hxx>
#include <TopExp.hxx>
#include <TopLoc_Location.hxx>
#include <NCollection_Sequence.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Vertex.hxx>
#include <gp_Ax1.hxx>
#include <gp_Ax3.hxx>
#include <gp_Dir.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Pnt.hxx>
#include <gp_Trsf.hxx>
#include <gp_Vec.hxx>

namespace cad_occt {

namespace {

// The modes, as attach.rs's `Mode` numbers them.
enum Mode : uint8_t {
    FlatFace = 0,
    TangentPlane = 1,
    ThreePointsPlane = 2,
    NormalToEdge = 3,
    OXY = 4,
    OZX = 5,
    ObjectZ = 6,
    IntersectionLine = 7,
    TwoPointLine = 8,
    AxisOfCurvature = 9,
    Vertex = 10,
    ObjectOrigin = 11,
    CenterOfCurvature = 12,
    CenterOfMass = 13,
};

[[noreturn]] void fail(const char* why)
{
    throw Standard_Failure(why);
}

gp_Pnt pnt(const std::array<double, 12>& p)
{
    return gp_Pnt(p[0], p[1], p[2]);
}

gp_Dir axisOf(const std::array<double, 12>& p, int k)
{
    return gp_Dir(p[3 + 3 * k], p[4 + 3 * k], p[5 + 3 * k]);
}

// A placement's transformation (FreeCAD's TopoShape::convertTogpTrsf of
// its matrix): the columns its axes, the last its origin.
gp_Trsf trsfOf(const std::array<double, 12>& p)
{
    gp_Trsf t;
    t.SetValues(p[3], p[6], p[9], p[0], p[4], p[7], p[10], p[1], p[5], p[8], p[11], p[2]);
    return t;
}

TopoDS_Shape placed(const TopoDS_Shape& s, const std::array<double, 12>& p)
{
    return s.Moved(TopLoc_Location(trsfOf(p)));
}

AttachFrame frameOf(const gp_Ax3& ax3)
{
    AttachFrame f {};
    const gp_Pnt& o = ax3.Location();
    f.origin = {o.X(), o.Y(), o.Z()};
    f.x = {ax3.XDirection().X(), ax3.XDirection().Y(), ax3.XDirection().Z()};
    f.y = {ax3.YDirection().X(), ax3.YDirection().Y(), ax3.YDirection().Z()};
    f.z = {ax3.Direction().X(), ax3.Direction().Y(), ax3.Direction().Z()};
    return f;
}

// ------------------------------------------------------------ the factory

// AttachEngine::placementFactory (Attacher.cpp:447): the frame from a
// normal, an x direction (zero: a guess) and an origin; `place` the first
// reference's object's placement, for the legacy flat face orientation.
gp_Ax3 placementFactory(
    const gp_Dir& ZAxis,
    gp_Vec XAxis,
    gp_Pnt Origin,
    const gp_Pnt& refOrg,
    bool useRefOrg_Line,
    bool useRefOrg_Plane,
    bool makeYVertical,
    bool makeLegacyFlatFaceOrientation,
    const std::array<double, 12>* place,
    bool mapReverse
)
{
    if (useRefOrg_Line) {
        // move Origin to projection of refOrg onto ZAxis
        gp_Vec refOrgV = gp_Vec(refOrg.XYZ());
        gp_Vec OriginV = gp_Vec(Origin.XYZ());
        gp_Vec ZAxisV = gp_Vec(ZAxis);
        Origin = gp_Pnt((OriginV + ZAxisV * ZAxisV.Dot(refOrgV - OriginV)).XYZ());
    }
    if (useRefOrg_Plane) {
        gp_Vec refOrgV = gp_Vec(refOrg.XYZ());
        gp_Vec OriginV = gp_Vec(Origin.XYZ());
        gp_Vec ZAxisV = gp_Vec(ZAxis);
        Origin = gp_Pnt((refOrgV + ZAxisV * ZAxisV.Dot(OriginV - refOrgV)).XYZ());
    }

    if (XAxis.Magnitude() < Precision::Confusion()) {
        makeYVertical = true;
    }

    gp_Ax3 ax3;
    if (!makeYVertical) {
        ax3 = gp_Ax3(Origin, ZAxis, XAxis);
    }
    else if (!makeLegacyFlatFaceOrientation) {
        // align Y along Z, if possible
        gp_Vec YAxis(0.0, 0.0, 1.0);
        XAxis = YAxis.Crossed(gp_Vec(ZAxis));
        if (XAxis.Magnitude() < Precision::Confusion()) {
            // ZAxis is along true ZAxis
            XAxis = (gp_Vec(1, 0, 0) * ZAxis.Z()).Normalized();
        }
        ax3 = gp_Ax3(Origin, ZAxis, XAxis);
    }
    else {
        // the reference's axis nearest the normal decides the x axis
        if (place == nullptr) {
            fail("A flat face's legacy orientation needs its object's placement");
        }
        gp_Dir dirX = axisOf(*place, 0);
        gp_Dir dirY = axisOf(*place, 1);
        gp_Dir dirZ = axisOf(*place, 2);
        double cosNX = ZAxis.Dot(dirX);
        double cosNY = ZAxis.Dot(dirY);
        double cosNZ = ZAxis.Dot(dirZ);
        double cosXYZ[3] = {std::fabs(cosNX), std::fabs(cosNY), std::fabs(cosNZ)};
        // std::max_element: the first of equals
        int pos = 0;
        for (int k = 1; k < 3; ++k) {
            if (cosXYZ[k] > cosXYZ[pos]) {
                pos = k;
            }
        }
        if (pos == 0) {
            ax3 = cosNX > 0 ? gp_Ax3(Origin, ZAxis, dirY) : gp_Ax3(Origin, ZAxis, -dirY);
        }
        else if (pos == 1) {
            ax3 = cosNY > 0 ? gp_Ax3(Origin, ZAxis, -dirX) : gp_Ax3(Origin, ZAxis, dirX);
        }
        else {
            ax3 = gp_Ax3(Origin, ZAxis, dirX);
        }
    }

    if (mapReverse) {
        ax3.ZReverse();
        ax3.XReverse();
    }
    return ax3;
}

// ------------------------------------------------------------------ faces

// getPlanarFaceInfo (Attacher.cpp:89): the face's plane made right-handed,
// and its normal out of the face (its orientation applied).
struct PlanarFaceInfo {
    gp_Pln plane;
    gp_Dir normal;
};

PlanarFaceInfo planarFaceInfo(const TopoDS_Shape& shape, double precision)
{
    if (shape.IsNull() || shape.ShapeType() != TopAbs_FACE) {
        fail("No planar face to attach to");
    }
    const TopoDS_Face face = TopoDS::Face(shape);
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
            fail("No planar face to attach to");
        }
        plane = check.Plan();
    }
    reverse = face.Orientation() == TopAbs_REVERSED;
    if (!plane.Direct()) {
        // Use a right-handed coordinate system before calculating the face normal.
        plane.UReverse();
        reverse = !reverse;
    }
    gp_Ax1 normal = plane.Axis();
    if (reverse) {
        normal.Reverse();
    }
    return {plane, normal.Direction()};
}

// Part::Tools::getNormal (Tools.cpp:736, 786) for a face: its normal at
// (u, v), its orientation applied.
bool faceNormal(const TopoDS_Face& face, double u, double v, double tol, gp_Dir& dir)
{
    BRepAdaptor_Surface adapt(face);
    BRepLProp_SLProps prop(adapt, u, v, 1, tol);
    Standard_Real lastU = adapt.LastUParameter();
    Standard_Real lastV = adapt.LastVParameter();
    Standard_Boolean done = Standard_False;
    if (prop.D1U().Magnitude() > tol && prop.D1V().Magnitude() > tol && prop.IsNormalDefined()) {
        dir = prop.Normal();
        done = Standard_True;
    }
    else {
        CSLib_NormalStatus stat;
        CSLib::Normal(prop.D1U(), prop.D1V(), prop.D2U(), prop.D2V(), prop.DUV(), tol, done, stat, dir);
        // at the right boundary, the normal is flipped with respect to the
        // normal on surrounding points.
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
    if (done && face.Orientation() == TopAbs_REVERSED) {
        dir.Reverse();
    }
    return done;
}

// --------------------------------------------------------------- the modes

struct Placed {
    gp_Ax3 ax3;
};

bool isVertex(const TopoDS_Shape& s)
{
    return !s.IsNull() && s.ShapeType() == TopAbs_VERTEX;
}

bool isEdge(const TopoDS_Shape& s)
{
    return !s.IsNull() && s.ShapeType() == TopAbs_EDGE;
}

// An edge's two ends as the three- and two-point modes take them: its
// curve at its first and last parameters (0 and 1 for an endless one).
void edgeEnds(const TopoDS_Edge& e, gp_Pnt& a, gp_Pnt& b)
{
    BRepAdaptor_Curve crv(e);
    double u1 = crv.FirstParameter();
    double u2 = crv.LastParameter();
    if (Precision::IsInfinite(u1) || Precision::IsInfinite(u2)) {
        u1 = 0.0;
        u2 = 1.0;
    }
    a = crv.Value(u1);
    b = crv.Value(u2);
}

// FlatFace (Attacher.cpp:1652).
gp_Ax3 flatFace(const Attachment& a, double precision, bool reversed)
{
    if (a.refs.empty()) {
        fail("Needed one planar face");
    }
    const PlanarFaceInfo info = planarFaceInfo(a.refs[0].shape, precision);
    const gp_Pnt refOrg = pnt(a.refs[0].placement);
    occ::handle<Geom_Plane> gPlane = new Geom_Plane(info.plane);
    GeomAPI_ProjectPointOnSurf projector(refOrg, gPlane);
    const gp_Pnt base = projector.NearestPoint();
    return placementFactory(
        info.normal, gp_Vec(), base, gp_Pnt(), false, false, false, true, &a.refs[0].placement, reversed
    );
}

// TangentPlane (Attacher.cpp:1688): a vertex first, the plane goes
// through it; a face first, through the vertex projected onto it.
gp_Ax3 tangentPlane(const Attachment& a, bool reversed)
{
    if (a.refs.size() < 2) {
        fail("Not enough references: need one face and one vertex");
    }
    const TopoDS_Shape* faceShape = &a.refs[0].shape;
    const TopoDS_Shape* vertexShape = &a.refs[1].shape;
    bool thruVertex = false;
    if (isVertex(*faceShape)) {
        std::swap(faceShape, vertexShape);
        thruVertex = true;
    }
    if (faceShape->IsNull() || faceShape->ShapeType() != TopAbs_FACE) {
        fail("Null face");
    }
    if (!isVertex(*vertexShape)) {
        fail("Null vertex");
    }
    const TopoDS_Face face = TopoDS::Face(*faceShape);
    const TopoDS_Vertex vertex = TopoDS::Vertex(*vertexShape);
    occ::handle<Geom_Surface> hSurf = BRep_Tool::Surface(face);
    const gp_Pnt p = BRep_Tool::Pnt(vertex);

    GeomAPI_ProjectPointOnSurf projector(p, hSurf);
    double u, v;
    if (projector.NbPoints() == 0) {
        fail("Projecting the point onto the surface failed");
    }
    projector.LowerDistanceParameters(u, v);
    BRepAdaptor_Surface surf(face);
    BRepLProp_SLProps prop(surf, u, v, 1, Precision::Confusion());
    gp_Dir dirX;
    gp_Dir normal;
    if (!faceNormal(face, u, v, Precision::Confusion(), normal)) {
        fail("Finding the surface's normal at the point failed");
    }
    // if getNormal succeeds, at least one of the tangent is defined
    if (prop.IsTangentUDefined()) {
        prop.TangentU(dirX);
        if (face.Orientation() == TopAbs_REVERSED) {
            dirX.Reverse();
        }
    }
    // here the orientation of dirX is managed by SketchNormal orientation
    else {
        gp_Dir dirY;
        prop.TangentV(dirY);
        dirX = dirY.Crossed(normal);
    }
    const gp_Vec xAxis = gp_Vec(dirX).Reversed();  // yields upside-down sketches less often.
    const gp_Pnt base = thruVertex ? p : projector.NearestPoint();
    return placementFactory(normal, xAxis, base, gp_Pnt(), false, false, false, false, nullptr, reversed);
}

// ThreePointsPlane (Attacher.cpp:1955): vertices, and edges' two ends.
gp_Ax3 threePointsPlane(const Attachment& a, bool reversed)
{
    std::vector<gp_Pnt> points;
    for (const auto& r : a.refs) {
        if (r.shape.IsNull()) {
            fail("Null shape");
        }
        if (r.shape.ShapeType() == TopAbs_VERTEX) {
            points.push_back(BRep_Tool::Pnt(TopoDS::Vertex(r.shape)));
        }
        else if (r.shape.ShapeType() == TopAbs_EDGE) {
            gp_Pnt p1, p2;
            edgeEnds(TopoDS::Edge(r.shape), p1, p2);
            points.push_back(p1);
            points.push_back(p2);
        }
        if (points.size() >= 3) {
            break;
        }
    }
    if (points.size() < 3) {
        fail("Less than 3 points are given: cannot make a plane");
    }
    const gp_Pnt p0 = points[0];
    const gp_Pnt p1 = points[1];
    const gp_Pnt p2 = points[2];
    gp_Vec vec01(p0, p1);
    gp_Vec vec02(p0, p2);
    if (vec01.Magnitude() < Precision::Confusion() || vec02.Magnitude() < Precision::Confusion()) {
        fail("Some of the 3 points are coincident: cannot make a plane");
    }
    vec01.Normalize();
    vec02.Normalize();
    gp_Vec norm = vec01.Crossed(vec02);
    if (norm.Magnitude() < Precision::Confusion()) {
        fail("The points are collinear: cannot make a plane");
    }
    const gp_Pnt base = gp_Pnt(gp_Vec(p0.XYZ()).Added(p1.XYZ()).Added(p2.XYZ()).Multiplied(1.0 / 3.0).XYZ());
    norm.Normalize();
    return placementFactory(gp_Dir(norm), gp_Vec(), base, gp_Pnt(), false, false, false, false, nullptr, reversed);
}

// The point on a curve the path modes take (Attacher.cpp:1771): at a
// vertex given (projected onto the curve), else at `parameter` of the
// curve's range; the point, its first and second derivatives, and
// whether the plane goes through the vertex itself.
struct OnPath {
    gp_Pnt p;
    gp_Vec d;
    gp_Pnt base;
    BRepAdaptor_Curve adapt;
    double u;
};

OnPath onPath(const Attachment& a, double parameter)
{
    if (a.refs.empty()) {
        fail("Need one edge, and an optional vertex");
    }
    const TopoDS_Shape* pathShape = &a.refs[0].shape;
    const TopoDS_Shape* vertexShape = a.refs.size() >= 2 ? &a.refs[1].shape : nullptr;
    bool thruVertex = false;
    if (isVertex(*pathShape) && a.refs.size() >= 2) {
        std::swap(pathShape, vertexShape);
        thruVertex = true;
    }
    if (!isEdge(*pathShape)) {
        fail("Null path");
    }
    const TopoDS_Edge path = TopoDS::Edge(*pathShape);
    OnPath out {gp_Pnt(), gp_Vec(), gp_Pnt(), BRepAdaptor_Curve(path), 0.0};
    double u = 0.0;
    double u1 = out.adapt.FirstParameter();
    double u2 = out.adapt.LastParameter();
    if (Precision::IsInfinite(u1) || Precision::IsInfinite(u2)) {
        // prevent attachment to infinities in case of infinite shape.
        u1 = 0.0;
        u2 = 1.0;
    }
    gp_Pnt p_in;
    if (vertexShape != nullptr) {
        if (!isVertex(*vertexShape)) {
            fail("Null vertex");
        }
        p_in = BRep_Tool::Pnt(TopoDS::Vertex(*vertexShape));
        // BRep_Tool::Curve sets u1 and u2 to the edge's range
        occ::handle<Geom_Curve> hCurve = BRep_Tool::Curve(path, u1, u2);
        GeomAPI_ProjectPointOnCurve projector(p_in, hCurve);
        if (projector.NbPoints() < 1) {
            fail("Projecting the point onto the curve failed");
        }
        u = projector.LowerDistanceParameter();
    }
    else {
        u = u1 + parameter * (u2 - u1);
    }
    out.adapt.D1(u, out.p, out.d);
    if (out.d.Magnitude() < Precision::Confusion()) {
        fail("The path curve's derivative is below 1e-7, too low to align to");
    }
    out.base = thruVertex ? p_in : out.p;
    out.u = u;
    return out;
}

// NormalToEdge (mmNormalToPath): the plane square to the curve, facing
// back along it.
gp_Ax3 normalToEdge(const Attachment& a, double parameter, bool reversed)
{
    const OnPath at = onPath(a, parameter);
    // sketch normal looks at user. It is natural to have the curve
    // directed away from user, so reversed.
    const gp_Dir normal = gp_Dir(at.d.Reversed());
    return placementFactory(normal, gp_Vec(), at.base, gp_Pnt(), false, false, false, false, nullptr, reversed);
}

// SectionOfRevolution (mmRevolutionSection): at the centre of the
// osculating circle, its normal back along the curve, its x away from the
// centre.
gp_Ax3 revolutionSection(const Attachment& a, double parameter, bool reversed)
{
    OnPath at = onPath(a, parameter);
    gp_Pnt p;
    gp_Vec d;
    gp_Vec dd;  // second derivative
    try {
        at.adapt.D2(at.u, p, d, dd);
    }
    catch (Standard_Failure&) {
        // ignore. This is probably due to insufficient continuity.
        dd = gp_Vec(0., 0., 0.);
    }
    gp_Vec T, N;
    T = d.Normalized();
    N = dd.Subtracted(T.Multiplied(dd.Dot(T)));
    if (N.Magnitude() > Precision::SquareConfusion()) {
        N.Normalize();
    }
    else {
        N = gp_Vec(0., 0., 0.);
    }
    const gp_Dir normal = gp_Dir(T.Reversed());
    const gp_Vec xAxis = N.Reversed();
    if (N.Magnitude() == 0.0) {
        fail("The path has an infinite radius of curvature there: it has no centre");
    }
    double curvature = dd.Dot(N) / std::pow(d.Magnitude(), 2);
    gp_Vec pv(p.XYZ());
    pv.Add(N.Multiplied(1 / curvature));
    const gp_Pnt base = gp_Pnt(pv.XYZ());
    return placementFactory(normal, xAxis, base, gp_Pnt(), false, false, false, false, nullptr, reversed);
}

// Base::Rotation::makeRotationByAxes (Rotation.cpp:541): the frame whose
// axes follow the directions given, in the order of priority given;
// written to `out` (x, y, z).
void makeRotationByAxes(gp_Vec xdir, gp_Vec ydir, gp_Vec zdir, const char* priorityOrder, gp_Vec out[3])
{
    const double tol = Precision::Confusion();
    enum dirIndex { X, Y, Z };
    int order[3];
    for (int i = 0; i < 3; ++i) {
        order[i] = priorityOrder[i] - 'X';
    }
    gp_Vec* dirs[3] = {&xdir, &ydir, &zdir};
    auto dropPriority = [&order](int index) {
        int tmp {};
        if (index == 0) {
            tmp = order[0];
            order[0] = order[1];
            order[1] = order[2];
            order[2] = tmp;
        }
        else if (index == 1) {
            tmp = order[1];
            order[1] = order[2];
            order[2] = tmp;
        }
    };
    // pick up the strict direction
    gp_Vec mainDir;
    for (int i = 0; i < 3; ++i) {
        mainDir = *(dirs[order[0]]);
        if (mainDir.Magnitude() > tol) {
            break;
        }
        dropPriority(0);
        if (i == 2) {
            fail("All the directions given are zero");
        }
    }
    // Base::Vector3d::Normalize leaves a zero vector as it is
    mainDir.Normalize();
    // pick up the 2nd priority direction, "hint" direction.
    gp_Vec hintDir;
    for (int i = 0; i < 2; ++i) {
        hintDir = *(dirs[order[1]]);
        if ((hintDir.Crossed(mainDir)).Magnitude() > tol) {
            break;
        }
        dropPriority(1);
        if (i == 1) {
            hintDir = gp_Vec();
        }
    }
    if (hintDir.Magnitude() == 0.0) {
        switch (order[0]) {
            case X: {
                order[1] = Z;
                order[2] = Y;
                hintDir = gp_Vec(0, 0, 1);
                if ((hintDir.Crossed(mainDir)).Magnitude() <= tol) {
                    hintDir = gp_Vec(0, 1, 0);
                    order[1] = Y;
                    order[2] = Z;
                }
            } break;
            case Y: {
                order[1] = Z;
                order[2] = X;
                hintDir = mainDir.Z() > -tol ? gp_Vec(0, 0, 1) : gp_Vec(0, 0, -1);
                if ((hintDir.Crossed(mainDir)).Magnitude() <= tol) {
                    hintDir = gp_Vec(1, 0, 0);
                    order[1] = X;
                    order[2] = Z;
                }
            } break;
            case Z: {
                order[1] = Y;
                order[2] = X;
                hintDir = gp_Vec(0, 0, 1);
                if ((hintDir.Crossed(mainDir)).Magnitude() <= tol) {
                    hintDir = gp_Vec(1, 0, 0);
                    order[1] = X;
                    order[2] = Y;
                }
            } break;
        }
    }
    hintDir.Normalize();
    gp_Vec lastDir = mainDir.Crossed(hintDir);
    lastDir.Normalize();
    hintDir = lastDir.Crossed(mainDir);
    hintDir.Normalize();
    out[order[0]] = mainDir;
    out[order[1]] = hintDir;
    out[order[2]] = lastDir;
    // fix handedness
    if (out[X].Crossed(out[Y]).Dot(out[Z]) < 0.0) {
        out[order[2]] = out[order[2]] * (-1.0);
    }
}

// The O-modes (Attacher.cpp:2132): a vertex the origin, then the axes in
// the mode's order from the next references (a vertex: from the origin to
// it; an edge: its first end to its last).
AttachFrame oMode(const Attachment& a, uint8_t mode, bool reversed)
{
    const char* orderString = mode == OXY ? "XYZ" : "ZXY";
    int order[3];
    for (int i = 0; i < 3; ++i) {
        order[i] = orderString[i] - 'X';
    }
    if (a.refs.size() < 2) {
        fail("Not enough references: at least two are needed");
    }
    if (!isVertex(a.refs[0].shape)) {
        fail("The first reference must be a vertex");
    }
    const gp_Pnt base = BRep_Tool::Pnt(TopoDS::Vertex(a.refs[0].shape));
    gp_Vec dirs[3];
    for (size_t i = 1; i < 3 && i < a.refs.size(); ++i) {
        const TopoDS_Shape& s = a.refs[i].shape;
        if (s.IsNull()) {
            fail("Null shape");
        }
        if (s.ShapeType() == TopAbs_VERTEX) {
            dirs[order[i - 1]] = gp_Vec(base, BRep_Tool::Pnt(TopoDS::Vertex(s)));
        }
        else if (s.ShapeType() == TopAbs_EDGE) {
            gp_Pnt p1, p2;
            edgeEnds(TopoDS::Edge(s), p1, p2);
            dirs[order[i - 1]] = gp_Vec(p1, p2);
        }
    }
    gp_Vec axes[3];
    makeRotationByAxes(dirs[0], dirs[1], dirs[2], orderString, axes);
    if (reversed) {
        // rot * Rotation(Y, pi): x and z turned over
        axes[0] = axes[0] * -1.0;
        axes[2] = axes[2] * -1.0;
    }
    AttachFrame f {};
    f.origin = {base.X(), base.Y(), base.Z()};
    f.x = {axes[0].X(), axes[0].Y(), axes[0].Z()};
    f.y = {axes[1].X(), axes[1].Y(), axes[1].Z()};
    f.z = {axes[2].X(), axes[2].Y(), axes[2].Z()};
    return f;
}

// ObjectXY (Attacher.cpp:1515) of a whole object: its own frame.
gp_Ax3 objectXY(const Attachment& a, bool reversed)
{
    if (a.refs.empty() || !a.refs[0].whole) {
        fail("Need a whole object for ObjectXY-like modes");
    }
    const auto& p = a.refs[0].placement;
    return placementFactory(axisOf(p, 2), gp_Vec(axisOf(p, 0)), pnt(p), gp_Pnt(), false, false, false, false, nullptr, reversed);
}

// AttachEngineLine's own modes end with the line moved to the foot of the
// first reference's object's origin (placementFactory's useRefOrg_Line).
gp_Ax3 lineAt(const Attachment& a, const gp_Dir& dir, const gp_Pnt& base)
{
    return placementFactory(dir, gp_Vec(), base, pnt(a.refs[0].placement), true, false, false, false, nullptr, false);
}

// IntersectionLine (Attacher.cpp:2829): where two faces' surfaces meet,
// one straight line.
gp_Ax3 intersectionLine(const Attachment& a)
{
    if (a.refs.size() < 2) {
        fail("Intersection mode requires two shapes; only one is supplied");
    }
    if (a.refs[0].shape.IsNull() || a.refs[1].shape.IsNull()) {
        fail("Null shape");
    }
    const TopoDS_Face& face1 = TopoDS::Face(a.refs[0].shape);
    const TopoDS_Face& face2 = TopoDS::Face(a.refs[1].shape);
    occ::handle<Geom_Surface> hSurf1 = BRep_Tool::Surface(face1);
    occ::handle<Geom_Surface> hSurf2 = BRep_Tool::Surface(face2);
    GeomAPI_IntSS intersector(hSurf1, hSurf2, Precision::Confusion());
    if (!intersector.IsDone()) {
        fail("Intersection failed");
    }
    const Standard_Integer intLines = intersector.NbLines();
    if (intLines == 0) {
        fail("The two shapes don't intersect");
    }
    if (intLines != 1) {
        fail("Intersection is not a single curve");
    }
    GeomAdaptor_Curve adapt(intersector.Line(1));
    if (adapt.GetType() != GeomAbs_Line) {
        fail("Intersection is not a straight line");
    }
    return lineAt(a, adapt.Line().Direction(), adapt.Line().Location());
}

// TwoPointLine (Attacher.cpp:2633): from the first point to the second
// (vertices, or an edge's two ends).
gp_Ax3 twoPointLine(const Attachment& a)
{
    std::vector<gp_Pnt> points;
    for (const auto& r : a.refs) {
        if (r.shape.IsNull()) {
            fail("Null shape");
        }
        if (r.shape.ShapeType() == TopAbs_VERTEX) {
            points.push_back(BRep_Tool::Pnt(TopoDS::Vertex(r.shape)));
        }
        else if (r.shape.ShapeType() == TopAbs_EDGE) {
            gp_Pnt p1, p2;
            edgeEnds(TopoDS::Edge(r.shape), p1, p2);
            points.push_back(p1);
            points.push_back(p2);
        }
        if (points.size() >= 2) {
            break;
        }
    }
    if (points.size() < 2) {
        fail("Less than 2 points are given: cannot make a line");
    }
    // gp_Dir of a null vector throws Standard_ConstructionError
    return lineAt(a, gp_Dir(gp_Vec(points[0], points[1])), points[0]);
}

// The line engine's reuse of SectionOfRevolution (mm1AxisCurv): the frame
// turned so the line runs along its y (presuperPlacement, Z onto Y).
AttachFrame axisOfCurvature(const Attachment& a, double parameter)
{
    const gp_Ax3 ax3 = revolutionSection(a, parameter, false);
    // Rotation(Z, Y): the shortest turn of z onto y, a quarter turn about
    // -x: x stays, y goes to -z, z to y
    AttachFrame f = frameOf(ax3);
    const auto y = f.y;
    const auto z = f.z;
    f.y = {-z[0], -z[1], -z[2]};
    f.z = y;
    return f;
}

// Vertex (Attacher.cpp:3010): a vertex, or an edge's first point.
gp_Ax3 vertexPoint(const Attachment& a)
{
    if (a.refs.empty() || a.refs[0].shape.IsNull()) {
        fail("Null shape");
    }
    const TopoDS_Shape& sh = a.refs[0].shape;
    gp_Pnt base;
    if (sh.ShapeType() == TopAbs_VERTEX) {
        base = BRep_Tool::Pnt(TopoDS::Vertex(sh));
    }
    else if (sh.ShapeType() == TopAbs_EDGE) {
        BRepAdaptor_Curve crv(TopoDS::Edge(sh));
        double u = crv.FirstParameter();
        if (Precision::IsInfinite(u)) {
            fail("Edge is infinite");
        }
        base = crv.Value(u);
    }
    else {
        fail("A vertex or an edge is needed");
    }
    return placementFactory(gp_Dir(0, 0, 1), gp_Vec(1, 0, 0), base, gp_Pnt(), false, false, false, false, nullptr, false);
}

// getInertialPropsOfShape (Attacher.cpp:961): the shapes' centre of mass,
// all of one dimension.
gp_Ax3 centerOfMass(const Attachment& a)
{
    // compounds exploded
    NCollection_Sequence<TopoDS_Shape> totalSeq;
    for (const auto& r : a.refs) {
        ShapeExtend_Explorer xp;
        const auto seq = xp.SeqFromCompound(r.shape, /*recursive=*/true);
        for (int i = 1; !seq.IsNull() && i <= seq->Length(); ++i) {
            totalSeq.Append(seq->Value(i));
        }
    }
    if (totalSeq.Length() == 0) {
        fail("No geometry provided");
    }
    const TopoDS_Shape& sh0 = totalSeq.Value(1);
    gp_Pnt base;
    switch (sh0.ShapeType()) {
        case TopAbs_VERTEX: {
            GProp_PGProps gpr;
            for (int i = 0; i < totalSeq.Length(); i++) {
                const TopoDS_Shape& sh = totalSeq.Value(i + 1);
                if (sh.ShapeType() != TopAbs_VERTEX) {
                    fail("The shapes given are not all vertices");
                }
                gpr.AddPoint(BRep_Tool::Pnt(TopoDS::Vertex(sh)));
            }
            base = gpr.CentreOfMass();
        } break;
        case TopAbs_EDGE:
        case TopAbs_WIRE: {
            GProp_GProps gpr_acc;
            GProp_GProps gpr;
            for (int i = 0; i < totalSeq.Length(); i++) {
                const TopoDS_Shape& sh = totalSeq.Value(i + 1);
                if (sh.ShapeType() != TopAbs_EDGE && sh.ShapeType() != TopAbs_WIRE) {
                    fail("The shapes given are not all edges or wires");
                }
                if (sh.Infinite()) {
                    fail("An endless shape has no centre");
                }
                BRepGProp::LinearProperties(sh, gpr);
                gpr_acc.Add(gpr);
            }
            base = gpr_acc.CentreOfMass();
        } break;
        case TopAbs_FACE:
        case TopAbs_SHELL: {
            GProp_GProps gpr_acc;
            GProp_GProps gpr;
            for (int i = 0; i < totalSeq.Length(); i++) {
                const TopoDS_Shape& sh = totalSeq.Value(i + 1);
                if (sh.ShapeType() != TopAbs_FACE && sh.ShapeType() != TopAbs_SHELL) {
                    fail("The shapes given are not all faces or shells");
                }
                if (sh.Infinite()) {
                    fail("An endless shape has no centre");
                }
                BRepGProp::SurfaceProperties(sh, gpr);
                gpr_acc.Add(gpr);
            }
            base = gpr_acc.CentreOfMass();
        } break;
        case TopAbs_SOLID:
        case TopAbs_COMPSOLID: {
            GProp_GProps gpr_acc;
            GProp_GProps gpr;
            for (int i = 0; i < totalSeq.Length(); i++) {
                const TopoDS_Shape& sh = totalSeq.Value(i + 1);
                if (sh.ShapeType() != TopAbs_SOLID && sh.ShapeType() != TopAbs_COMPSOLID) {
                    fail("The shapes given are not all solids");
                }
                if (sh.Infinite()) {
                    fail("An endless shape has no centre");
                }
                BRepGProp::VolumeProperties(sh, gpr);
                gpr_acc.Add(gpr);
            }
            base = gpr_acc.CentreOfMass();
        } break;
        default:
            fail("Unexpected shape type");
    }
    return placementFactory(gp_Dir(0, 0, 1), gp_Vec(1, 0, 0), base, gp_Pnt(), false, false, false, false, nullptr, false);
}

}  // namespace

std::unique_ptr<Attachment> new_attachment()
{
    return std::make_unique<Attachment>();
}

void attach_shape(Attachment& a, const Shape& shape, std::array<double, 12> placement, bool whole)
{
    a.refs.push_back({shape.shape, placement, whole});
}

void attach_plane(Attachment& a, std::array<double, 12> placement)
{
    TopoDS_Shape face = BRepBuilderAPI_MakeFace(gp_Pln(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1))).Shape();
    face.Infinite(Standard_True);
    a.refs.push_back({placed(face, placement), placement, true});
}

void attach_line(Attachment& a, std::array<double, 12> placement, std::array<double, 3> base_direction)
{
    TopoDS_Shape edge = BRepBuilderAPI_MakeEdge(
        gp_Lin(gp_Pnt(0, 0, 0), gp_Dir(base_direction[0], base_direction[1], base_direction[2]))
    ).Shape();
    edge.Infinite(Standard_True);
    a.refs.push_back({placed(edge, placement), placement, true});
}

void attach_point(Attachment& a, std::array<double, 12> placement)
{
    TopoDS_Shape vertex = BRepBuilderAPI_MakeVertex(gp_Pnt(0, 0, 0)).Shape();
    a.refs.push_back({placed(vertex, placement), placement, true});
}

AttachFrame attach_place(const Attachment& a, uint8_t mode, bool reversed, double parameter, double precision)
{
    if (a.refs.empty()) {
        // FreeCAD (with the app's patch 0014) says so too; before it the
        // attachment kept its old placement as though attached
        fail("The references it is attached to are gone");
    }
    switch (mode) {
        case FlatFace:
            return frameOf(flatFace(a, precision, reversed));
        case TangentPlane:
            return frameOf(tangentPlane(a, reversed));
        case ThreePointsPlane:
            return frameOf(threePointsPlane(a, reversed));
        case NormalToEdge:
            return frameOf(normalToEdge(a, parameter, reversed));
        case OXY:
        case OZX:
            return oMode(a, mode, reversed);
        case ObjectZ:
            return frameOf(objectXY(a, false));
        case IntersectionLine:
            return frameOf(intersectionLine(a));
        case TwoPointLine:
            return frameOf(twoPointLine(a));
        case AxisOfCurvature:
            return axisOfCurvature(a, parameter);
        case Vertex:
            return frameOf(vertexPoint(a));
        case ObjectOrigin:
            return frameOf(objectXY(a, false));
        case CenterOfCurvature:
            return frameOf(revolutionSection(a, parameter, false));
        case CenterOfMass:
            return frameOf(centerOfMass(a));
        default:
            fail("No such attachment mode");
    }
}

std::unique_ptr<Shape> first_circle_edge(const Shape& face)
{
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> edges;
    TopExp::MapShapes(face.shape, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        BRepAdaptor_Curve crv(TopoDS::Edge(edges(i)));
        if (crv.GetType() == GeomAbs_Circle) {
            return std::make_unique<Shape>(Shape {edges(i)});
        }
    }
    return std::make_unique<Shape>(Shape {TopoDS_Shape()});
}

rust::Vec<double> face_vertex_points(const Shape& face)
{
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> vertices;
    TopExp::MapShapes(face.shape, TopAbs_VERTEX, vertices);
    rust::Vec<double> out;
    for (int i = 1; i <= vertices.Extent(); ++i) {
        const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(vertices(i)));
        out.push_back(p.X());
        out.push_back(p.Y());
        out.push_back(p.Z());
    }
    return out;
}

std::array<double, 6> edge_ends(const Shape& edge)
{
    if (!isEdge(edge.shape)) {
        fail("That is not an edge");
    }
    gp_Pnt a, b;
    edgeEnds(TopoDS::Edge(edge.shape), a, b);
    return {a.X(), a.Y(), a.Z(), b.X(), b.Y(), b.Z()};
}

std::array<double, 12> shape_placement(const Shape& shape)
{
    const gp_Trsf t = shape.shape.Location().Transformation();
    const gp_XYZ o = t.TranslationPart();
    const gp_Dir x = gp_Dir(1, 0, 0).Transformed(t);
    const gp_Dir y = gp_Dir(0, 1, 0).Transformed(t);
    const gp_Dir z = gp_Dir(0, 0, 1).Transformed(t);
    return {o.X(), o.Y(), o.Z(), x.X(), x.Y(), x.Z(), y.X(), y.Y(), y.Z(), z.X(), z.Y(), z.Z()};
}

std::array<double, 3> face_centre_of_mass(const Shape& face)
{
    GProp_GProps props;
    BRepGProp::SurfaceProperties(face.shape, props);
    const gp_Pnt c = props.CentreOfMass();
    return {c.X(), c.Y(), c.Z()};
}

}  // namespace cad_occt
