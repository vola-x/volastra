// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's own fillet, for where
// OCCT's (ChFi3d) cannot walk a contour, cannot close a corner or builds
// something wrong; and before OCCT's where a round runs out to a point, which OCCT builds tangent but not to the ball.
//
// A fillet is what a ball of the radius leaves as it rolls along an edge
// touching both faces beside it (a rolling-ball blend: Rossignac and Requicha
// 1984, Choi and Ju 1989; surveyed by Vida, Martin and Varady 1994). It is
// built here in three steps, none of which asks OCCT to intersect surfaces
// that touch:
//
// 1. Sections. At places along the edge the ball's centre and its two points
//    of contact are solved for on the two faces' surfaces (Newton on the
//    centre being the radius off both surfaces, in the plane square to the
//    edge there), so the lines of contact (the rails) are known as curves on
//    both faces, never found by intersecting the round with what it is
//    tangent to, which is where surface intersection is weakest. Where a
//    contact leaves a face across a bound the next face carries it on
//    smoothly at, the edge's roller is cut there and its next piece rolls on
//    the next face (`carriedOn`).
// 2. Sheets. The sections of a roller are put on one surface: exact where
//    the centres run along a line (a cylinder) or a circle with the contacts
//    turning with it (a torus); else a B-spline whose sections across are the
//    ball's arcs exactly and which is fitted along the edge with as few spans
//    as stay within tolerance (`splineSheet`). Each sheet runs on past an
//    edge's open ends, where the faces it runs into cut it off. A corner
//    where three rounds of one radius meet, all convex or all concave, is the
//    patch of the ball that touches the corner's three faces.
// 3. Regions. The body, the sheets and any faces run on are cut by one
//    another (OCCT's general fuse, BOPAlgo_MakerVolume, given a pave filler
//    that leaves out every pair of faces the blend made tangent: a sheet with
//    the faces its ball rolls on, and with the sheets and faces of what
//    carries on from it), which gives every region of space the faces and
//    sheets bound. The region on the edge's side of a sheet is taken from the
//    body where the edge is convex and added where it is concave; what bounds
//    the regions kept is the result. Ends (a face the round runs into),
//    mitres (two rounds meeting at a corner, on either side of it), a round
//    wider than a ledge (the face that rises from the ledge, run on, cuts it
//    off) and a short edge whose round vanishes between its neighbours' all
//    fall out of which regions the sheets close off, with no case made for
//    any of them.
//
// What is not built is refused by name (Standard_Failure), and `fillet_edges`
// goes on to say OCCT's own failure.

#include "cad-occt/cpp/coincident.h"
#include "cad-occt/cpp/blend.h"

#include <AppDef_BSplineCompute.hxx>
#include <AppDef_MultiLine.hxx>
#include <AppDef_MultiPointConstraint.hxx>
#include <AppParCurves_MultiBSpCurve.hxx>
#include <BOPAlgo_Builder.hxx>
#include <BOPAlgo_MakerVolume.hxx>
#include <BOPAlgo_PaveFiller.hxx>
#include <BOPDS_DS.hxx>
#include <BOPDS_Iterator.hxx>
#include <BOPDS_Pair.hxx>
#include <BOPDS_Tools.hxx>
#include <BOPTools_AlgoTools.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepCheck_Result.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepClass3d_SolidExplorer.hxx>
#include <IntTools_Context.hxx>
#include <BRepGProp.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <ElSLib.hxx>
#include <Extrema_ExtPC.hxx>
#include <GProp_GProps.hxx>
#include <Geom2d_Curve.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_Circle.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_SphericalSurface.hxx>
#include <Geom_Surface.hxx>
#include <Geom_ToroidalSurface.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <Message_ProgressIndicator.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_Array2.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <NCollection_Map.hxx>
#include <Precision.hxx>
#include <ShapeFix_ShapeTolerance.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Vertex.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax3.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Pnt.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Vec.hxx>
#include <math_Vector.hxx>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <set>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
using AncestorMap = NCollection_IndexedDataMap<
    TopoDS_Shape,
    NCollection_List<TopoDS_Shape>,
    TopTools_ShapeMapHasher
>;

// CAD_BLEND_LOG: what the blend does, on stderr (for looking at a case).
bool logging()
{
    static const bool on = std::getenv("CAD_BLEND_LOG") != nullptr;
    return on;
}

#define BLOG(...)                                \
    do {                                         \
        if (logging()) {                         \
            std::fprintf(stderr, "blend: ");     \
            std::fprintf(stderr, __VA_ARGS__);   \
            std::fputc('\n', stderr);            \
        }                                        \
    } while (0)

[[noreturn]] void refuse(const char* why)
{
    BLOG("refused: %s", why);
    throw Standard_Failure(why);
}

// Asks the cancel token as the general fuse goes: one that cuts hundreds of
// rounds by one another takes minutes, and a build that was stopped went on
// working for nobody.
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

// --------------------------------------------------------------- sections

// A face a ball rolls on.
struct Support {
    TopoDS_Face face;                    // as the solid has it
    occ::handle<Geom_Surface> surface;   // placed
    occ::handle<Geom2d_Curve> pcurve;    // the edge's curve on it
    double sign = 1.0;                   // the solid's outward normal: the surface's times this
    bool sphere = false;                 // a sphere: its (u, v) kept this side of its poles
    double into = 1.0;                   // (surface normal x edge tangent) times this points into the face
};

// The ball at one place along an edge.
struct Section {
    double t = 0.0;
    gp_Pnt e;         // on the edge
    gp_Vec tangent;   // the edge's there, unit
    gp_Pnt c;         // the ball's centre
    gp_Pnt p[2];      // where it touches each support
    double x[4] = {0.0, 0.0, 0.0, 0.0};   // (u, v) on each support
    double w = 0.0;   // where it is along a sheet fitted through sections
};

// An edge and the ball that rolls along it.
struct Roller {
    TopoDS_Edge edge;
    Support s[2];
    BRepAdaptor_Curve curve;
    double a = 0.0;
    double b = 0.0;
    double r = 0.0;
    bool convex = true;
    // the centre is a contact point moved by sigma * r along the outward
    // normal: into the material under a convex edge, out of it over a concave
    double sigma = -1.0;
    bool closed = false;
    // the edge that carries on from its start and from its end (itself where
    // it is closed), or -1 where it ends
    int next[2] = {-1, -1};
    // where its ball is known to sit at one of its ends (a piece of an edge's
    // roller carried on from another face has no curve of the edge on that
    // face to guess from)
    bool seeded = false;
    bool seedAtEnd = false;
    double seed[4] = {0.0, 0.0, 0.0, 0.0};
    // an end where the round runs out: the ball's two contacts have come
    // together there, the faces meeting smoothly at that place (the seam
    // between two earlier rounds, where it reaches the face both are tangent
    // to), so the round ends in a point with nothing to run on to. `tip` is
    // the ball there, both its contacts the one place.
    bool pointed[2] = {false, false};
    Section tip[2];
    // a ball that stays where it is all along the edge: both faces are as
    // tightly curved across the edge as the ball (a seam between two rounds
    // of the radius asked for), so the ball that fits one place fits them all
    // and the round is a patch of the ball itself (`stillBall`)
    bool still = false;
    std::vector<Section> sections;
};

// Whether the face lies to the left of the edge's curve seen against the
// surface's normal (+1: normal x tangent points into the face), to its right
// (-1), or the edge is not the face's or is there twice (0, a seam).
int sideOf(const TopoDS_Edge& e, const TopoDS_Face& f)
{
    int found = 0;
    int side = 0;
    for (TopExp_Explorer x(f.Oriented(TopAbs_FORWARD), TopAbs_EDGE); x.More(); x.Next()) {
        if (x.Current().IsSame(e)) {
            ++found;
            side = x.Current().Orientation() == TopAbs_REVERSED ? -1 : 1;
        }
    }
    return found == 1 ? side : 0;
}

// A support's point at (u, v), the ball's centre there (the point moved `k`
// along the outward normal) and the centre's derivatives. False where the
// surface has no normal (a pole).
bool centreAt(const Support& s, double k, double u, double v, gp_Pnt& p, gp_Pnt& c, gp_Vec& cu, gp_Vec& cv)
{
    gp_Vec su, sv, suu, svv, suv;
    s.surface->D2(u, v, p, su, sv, suu, svv, suv);
    const gp_Vec big = su.Crossed(sv);
    const double len = big.Magnitude();
    if (!(len > 1e-14)) {
        return false;
    }
    const gp_Vec n = big / len;
    const gp_Vec bigU = suu.Crossed(sv) + su.Crossed(suv);
    const gp_Vec bigV = suv.Crossed(sv) + su.Crossed(svv);
    const gp_Vec nu = (bigU - n * n.Dot(bigU)) / len;
    const gp_Vec nv = (bigV - n * n.Dot(bigV)) / len;
    const double ks = k * s.sign;
    c = p.Translated(n * ks);
    cu = su + nu * ks;
    cv = sv + nv * ks;
    return true;
}

// Solves the 4 by 4 system m x = y by elimination with partial pivoting.
bool solve4(double m[4][4], double y[4], double x[4])
{
    int order[4] = {0, 1, 2, 3};
    for (int col = 0; col < 4; ++col) {
        int best = col;
        for (int row = col + 1; row < 4; ++row) {
            if (std::abs(m[order[row]][col]) > std::abs(m[order[best]][col])) {
                best = row;
            }
        }
        std::swap(order[col], order[best]);
        const double pivot = m[order[col]][col];
        if (!(std::abs(pivot) > 1e-300)) {
            return false;
        }
        for (int row = col + 1; row < 4; ++row) {
            const double f = m[order[row]][col] / pivot;
            for (int k = col; k < 4; ++k) {
                m[order[row]][k] -= f * m[order[col]][k];
            }
            y[order[row]] -= f * y[order[col]];
        }
    }
    for (int col = 3; col >= 0; --col) {
        double sum = y[order[col]];
        for (int k = col + 1; k < 4; ++k) {
            sum -= m[order[col]][k] * x[k];
        }
        x[col] = sum / m[order[col]][col];
    }
    return true;
}

// Where the ball sits at `t` along the edge, from the guess `x`: Newton on
// the two centres being one place (three equations) that lies in the plane
// square to the edge at `t` (the fourth).
bool solveSection(const Roller& R, double t, double x[4], Section& out)
{
    gp_Pnt e;
    gp_Vec d1;
    R.curve.D1(t, e, d1);
    if (!(d1.Magnitude() > 1e-12)) {
        return false;
    }
    const gp_Vec T = d1.Normalized();
    const double k = R.sigma * R.r;
    bool polish = false;
    for (int it = 0; it < 50; ++it) {
        gp_Pnt p1, c1, p2, c2;
        gp_Vec c1u, c1v, c2u, c2v;
        if (!centreAt(R.s[0], k, x[0], x[1], p1, c1, c1u, c1v)
            || !centreAt(R.s[1], k, x[2], x[3], p2, c2, c2u, c2v)) {
            return false;
        }
        const gp_Vec g(c2, c1);
        double f[4] = {g.X(), g.Y(), g.Z(), gp_Vec(e, c1).Dot(T)};
        const double norm = std::sqrt(f[0] * f[0] + f[1] * f[1] + f[2] * f[2] + f[3] * f[3]);
        if (!std::isfinite(norm)) {
            return false;
        }
        if (polish || norm < 1e-13 * std::max(1.0, R.r)) {
            out.t = t;
            out.e = e;
            out.tangent = T;
            out.c = gp_Pnt(0.5 * (c1.XYZ() + c2.XYZ()));
            out.p[0] = p1;
            out.p[1] = p2;
            for (int i = 0; i < 4; ++i) {
                out.x[i] = x[i];
            }
            return norm < 1e-9 * std::max(1.0, R.r);
        }
        // one more step once it is near, for the last digits
        polish = norm < 1e-10 * std::max(1.0, R.r);
        double m[4][4] = {
            {c1u.X(), c1v.X(), -c2u.X(), -c2v.X()},
            {c1u.Y(), c1v.Y(), -c2u.Y(), -c2v.Y()},
            {c1u.Z(), c1v.Z(), -c2u.Z(), -c2v.Z()},
            {T.Dot(c1u), T.Dot(c1v), 0.0, 0.0},
        };
        double dx[4];
        if (!solve4(m, f, dx)) {
            return false;
        }
        for (int i = 0; i < 4; ++i) {
            x[i] -= dx[i];
        }
        // a step over a sphere's pole comes back as the same place seen from
        // this side: past the pole the surface's normal, made of its
        // derivatives, points the other way, and the ball would be solved
        // for on the wrong side of the sphere
        for (int i = 0; i < 2; ++i) {
            if (!R.s[i].sphere) {
                continue;
            }
            double& u = x[2 * i];
            double& v = x[2 * i + 1];
            for (int turn = 0; turn < 4 && std::abs(v) > M_PI_2; ++turn) {
                v = (v > 0.0 ? M_PI : -M_PI) - v;
                u += M_PI;
            }
        }
    }
    return false;
}

// The edge at `t`: its point and tangent, each support's outward normal and
// the way into each face square to the edge, and where the point is on each.
struct Along {
    gp_Pnt e;
    gp_Vec tangent;
    gp_Vec normal[2];
    gp_Vec into[2];
    gp_Pnt2d uv[2];
    gp_Vec su[2];
    gp_Vec sv[2];
};

bool alongAt(const Roller& R, double t, Along& out)
{
    gp_Vec d1;
    R.curve.D1(t, out.e, d1);
    if (!(d1.Magnitude() > 1e-12)) {
        return false;
    }
    out.tangent = d1.Normalized();
    for (int i = 0; i < 2; ++i) {
        if (R.s[i].pcurve.IsNull()) {
            return false;
        }
        out.uv[i] = R.s[i].pcurve->Value(t);
        gp_Pnt p;
        R.s[i].surface->D1(out.uv[i].X(), out.uv[i].Y(), p, out.su[i], out.sv[i]);
        gp_Vec n = out.su[i].Crossed(out.sv[i]);
        if (!(n.Magnitude() > 1e-14)) {
            return false;
        }
        n.Normalize();
        out.normal[i] = n * R.s[i].sign;
        gp_Vec in = n.Crossed(out.tangent) * R.s[i].into;
        if (!(in.Magnitude() > 1e-12)) {
            return false;
        }
        out.into[i] = in.Normalized();
    }
    return true;
}

// +1 where the edge is convex at `t` (the faces fall away from each other),
// -1 where it is concave, 0 where they meet smoothly.
int convexityAt(const Roller& R, double t)
{
    Along at;
    if (!alongAt(R, t, at)) {
        return 0;
    }
    const double lean = at.normal[1].Dot(at.into[0]);
    if (lean < -1e-6) {
        return 1;
    }
    if (lean > 1e-6) {
        return -1;
    }
    return 0;
}

// A first guess of the ball at `t`: each contact as far into its face from
// the edge as the ball would sit were the faces flat there.
bool guessAt(const Roller& R, double t, double x[4])
{
    Along at;
    if (!alongAt(R, t, at)) {
        return false;
    }
    const double c = std::max(-1.0, std::min(1.0, at.normal[0].Dot(at.normal[1])));
    const double reach = R.r * std::tan(0.5 * std::acos(c));
    for (int i = 0; i < 2; ++i) {
        const gp_Vec want = at.into[i] * reach;
        const double a11 = at.su[i].Dot(at.su[i]);
        const double a12 = at.su[i].Dot(at.sv[i]);
        const double a22 = at.sv[i].Dot(at.sv[i]);
        const double b1 = at.su[i].Dot(want);
        const double b2 = at.sv[i].Dot(want);
        const double det = a11 * a22 - a12 * a12;
        if (!(std::abs(det) > 1e-300)) {
            return false;
        }
        x[2 * i] = at.uv[i].X() + (b1 * a22 - b2 * a12) / det;
        x[2 * i + 1] = at.uv[i].Y() + (a11 * b2 - a12 * b1) / det;
    }
    return true;
}

// The way the ball's arc from one contact to the other turns about its
// centre: square to the arc's plane, as long as the arc is wide. It turns
// over where the two contacts pass through each other, which is where the
// round has run out. (Not measured against the edge's own way: a ball that
// hardly moves while its contacts sweep round it turns its arc's plane as far
// as they sweep, the edge going straight on.)
gp_Vec spread(const Section& s)
{
    return gp_Vec(s.c, s.p[0]).Crossed(gp_Vec(s.c, s.p[1]));
}

// Whether the contacts have passed through each other between `a` and `b`,
// two places of the ball one after the other (neither being where they are
// one place).
bool crossedBetween(const Roller& R, const Section& a, const Section& b)
{
    const double small = 1e-9 * R.r * R.r;
    const gp_Vec sa = spread(a);
    const gp_Vec sb = spread(b);
    return sa.Magnitude() > small && sb.Magnitude() > small && sa.Dot(sb) < 0.0;
}

bool contactOn(const Roller& R, const Section& s, int i, const occ::handle<IntTools_Context>& faces);

const char* const CROSSED = "blend: the ball's two contacts cross somewhere along an edge";

// The place `p` is, or the end of `edge` it is at (within what the vertex is
// known to, a millionth of the radius and `slack`).
gp_Pnt atVertexOf(const TopoDS_Edge& edge, const gp_Pnt& p, double r, double slack = 0.0)
{
    TopoDS_Vertex v[2];
    TopExp::Vertices(edge, v[0], v[1]);
    for (const TopoDS_Vertex& one : v) {
        if (one.IsNull()) {
            continue;
        }
        const gp_Pnt at = BRep_Tool::Pnt(one);
        if (at.Distance(p) < 10.0 * BRep_Tool::Tolerance(one) + 1e-6 * std::max(1.0, r) + slack) {
            return at;
        }
    }
    return p;
}

// The end of `R`'s edge near `p` (within a thousandth of the radius) where
// the edge's two faces are tangent, else `p`: a crease that fades into a
// smooth join has no corner left there, so its round runs
// out at that vertex exactly. Its contacts close on each other only as fast
// as the faces' angle falls, which on a crease fading evenly is no faster
// than the edge runs out, so the last ball found stops short of it by more
// than they are apart (two millionths at a radius of 1 where they were a
// tenth of that apart), and the round's tip left that far from the vertex
// kept a sliver of the crease on the body.
gp_Pnt atTangentEndOf(const Roller& R, const gp_Pnt& p)
{
    TopoDS_Vertex v[2];
    TopExp::Vertices(R.edge, v[0], v[1]);
    for (const TopoDS_Vertex& one : v) {
        if (one.IsNull()) {
            continue;
        }
        const gp_Pnt at = BRep_Tool::Pnt(one);
        if (at.Distance(p) > 1e-3 * std::max(1.0, R.r)) {
            continue;
        }
        const double t = BRep_Tool::Parameter(one, R.edge);
        gp_Vec n[2];
        bool known = true;
        for (int i = 0; i < 2 && known; ++i) {
            const TopoDS_Face& f = R.s[i].face;
            double a = 0, b = 0;
            const occ::handle<Geom2d_Curve> on = BRep_Tool::CurveOnSurface(R.edge, f, a, b);
            const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(f);
            if (on.IsNull() || surface.IsNull()) {
                known = false;
                break;
            }
            const gp_Pnt2d uv = on->Value(t);
            gp_Pnt foot;
            gp_Vec su, sv;
            surface->D1(uv.X(), uv.Y(), foot, su, sv);
            n[i] = su.Crossed(sv);
            if (!(n[i].Magnitude() > 1e-12)) {
                known = false;
                break;
            }
            if (f.Orientation() == TopAbs_REVERSED) {
                n[i].Reverse();
            }
        }
        // (as `runsOutSomewhere` finds a round that runs out)
        if (known && n[0].Angle(n[1]) < 1e-4) {
            BLOG("  its tip put on the edge's end, where its faces are tangent, %.3e away", at.Distance(p));
            return at;
        }
    }
    return p;
}

// The ball where its round runs out, from the ball `s` found as near that
// place as could be: its two contacts made the one place. That is the edge's
// end where they are as near it as they are to each other: they close on
// each other as a square root of what is left of the edge, so the place is
// known far less finely than where along the edge it is. Or it is the end
// where the edge's faces are tangent (`atTangentEndOf`).
Section tipAt(const Roller& R, const Section& s)
{
    Section tip = s;
    const gp_Pnt mid(0.5 * (s.p[0].XYZ() + s.p[1].XYZ()));
    gp_Pnt meet = atVertexOf(R.edge, mid, R.r, 2.0 * s.p[0].Distance(s.p[1]));
    if (meet.Distance(mid) == 0.0) {
        meet = atTangentEndOf(R, mid);
    }
    const gp_Vec out(meet, s.c);
    if (out.Magnitude() > 1e-12) {
        tip.c = meet.Translated(out.Normalized() * R.r);
    }
    tip.p[0] = tip.p[1] = meet;
    return tip;
}

// Between `lo` and `hi`, two places the ball's contacts lie opposite ways
// about it, the last place they lie as at `lo`: where they come together.
Section lastBefore(const Roller& R, Section lo, Section hi)
{
    const double span = std::max(1.0, std::abs(R.b - R.a));
    for (int it = 0; it < 80 && std::abs(hi.t - lo.t) > 1e-13 * span; ++it) {
        const double t = 0.5 * (lo.t + hi.t);
        Section mid;
        double x[4] = {lo.x[0], lo.x[1], lo.x[2], lo.x[3]};
        if (!solveSection(R, t, x, mid)) {
            double y[4] = {hi.x[0], hi.x[1], hi.x[2], hi.x[3]};
            if (!solveSection(R, t, y, mid)) {
                refuse(CROSSED);
            }
        }
        (spread(mid).Dot(spread(lo)) > 0.0 ? lo : hi) = mid;
    }
    return lo;
}

// Ends `R` at its end `end` (0 its start, 1 its end) where its round runs
// out, `kept` the ball as near that place as it was found.
void endAt(Roller& R, const Section& kept, int end)
{
    const double span = std::max(1.0, std::abs(R.b - R.a));
    BLOG(
        "  a round runs out at t %.9f of %.6f to %.6f (its %s), its contacts %.3e apart at (%.6f %.6f %.6f)%s",
        kept.t, R.a, R.b, end == 1 ? "end" : "start", kept.p[0].Distance(kept.p[1]), kept.p[0].X(), kept.p[0].Y(),
        kept.p[0].Z(), R.pointed[end] ? ", where it already did" : ""
    );
    if (R.pointed[end] || kept.p[0].Distance(kept.p[1]) > 1e-4 * std::max(1.0, R.r)) {
        refuse(CROSSED);
    }
    // (rolled again from where it was rolled from, unless that is the end
    // now cut off: then from the place it runs out at)
    const int origin = R.seeded && R.seedAtEnd ? 1 : 0;
    if (origin == end) {
        R.seeded = true;
        R.seedAtEnd = end == 1;
        for (int q = 0; q < 4; ++q) {
            R.seed[q] = kept.x[q];
        }
    }
    (end == 1 ? R.b : R.a) = kept.t;
    R.closed = false;
    R.pointed[end] = true;
    R.tip[end] = tipAt(R, kept);
    if (!(R.b - R.a > 1e-12 * span)) {
        refuse(CROSSED);
    }
}

// The ball at `count + 1` places from one end of the edge to the other, each
// started from the one before. Where the round runs out before the edge does
// (the ball's two contacts come together: `Roller::pointed`), the edge's
// roller is ended there and rolled again. With `faces`, a ball rolled from a
// place it is known to sit at is the one whose contacts stay on their faces:
// where the edge's planes only just reach the ball's path there (`feetOf`),
// the equations have two answers a step on, the ball gone either way along
// its path, and one of them rolls back off the faces.
void roll(Roller& R, int count, const occ::handle<IntTools_Context>* faces = nullptr)
{
    const bool backwards = R.seeded && R.seedAtEnd;
    const int far = backwards ? 0 : 1;
    const double span = std::max(1.0, std::abs(R.b - R.a));
    // The ball goes on from where it was: a centre that leaps (many times as
    // far as the edge went, and more than a radius) is another answer to the
    // same equations, a ball touching the two surfaces somewhere else, found
    // where the one followed stops being there (a wall too thin for the
    // ball).
    auto leaps = [&](const Section& a, const Section& b) {
        return a.c.Distance(b.c) > 4.0 * a.e.Distance(b.e) + 0.5 * R.r;
    };
    // the places found, in the order they were rolled to
    std::vector<Section> found;
    found.reserve(static_cast<size_t>(count) + 1);
    double x[4] = {R.seed[0], R.seed[1], R.seed[2], R.seed[3]};
    bool have = R.seeded;
    for (int step = 0; step <= count; ++step) {
        const int j = backwards ? count - step : step;
        const double t = R.a + (R.b - R.a) * j / count;
        Section s;
        bool done = false;
        bool leapt = false;
        if (have) {
            double from[4] = {x[0], x[1], x[2], x[3]};
            done = solveSection(R, t, from, s);
            // (a leap is followed in smaller steps, and where it still leaps
            // the ball does not fit)
            if (done && !found.empty() && leaps(found.back(), s)) {
                const Section& last = found.back();
                Section at = last;
                bool followed = true;
                const int parts = 16;
                for (int k = 1; k <= parts && followed; ++k) {
                    Section next;
                    double start[4] = {at.x[0], at.x[1], at.x[2], at.x[3]};
                    followed = solveSection(R, last.t + (t - last.t) * k / parts, start, next)
                               && !leaps(at, next);
                    at = next;
                }
                done = followed;
                leapt = !followed;
                if (followed) {
                    s = at;
                }
            }
        }
        // from the edge itself, there or a little along it either way: at a
        // surface's pole (a sphere's, where an edge can run through) the
        // surface has no normal to guess from
        // (a ball found so is the one before it gone on, its centre and its
        // contacts moved about as far as the edge has: another answer to the
        // equations, the ball touching the faces somewhere else, is not the
        // round)
        const double nudges[] = {0.0, 1e-4, -1e-4, 1e-2, -1e-2, 5e-2, -5e-2};
        for (size_t k = 0; !done && !leapt && k < std::size(nudges); ++k) {
            const double near = std::max(R.a, std::min(R.b, t + nudges[k] * (R.b - R.a)));
            double from[4];
            done = guessAt(R, near, from) && solveSection(R, t, from, s);
            if (done && !found.empty()) {
                const Section& before = found.back();
                const double reach = 4.0 * before.e.Distance(s.e) + 0.5 * R.r;
                done = before.c.Distance(s.c) < reach && before.p[0].Distance(s.p[0]) < reach
                       && before.p[1].Distance(s.p[1]) < reach;
            }
        }
        // Where the ball still cannot be put, it is followed from the last
        // place in steps as small as it takes: to this place, or to where
        // its two contacts cross or come together and go no further, which
        // is where the round runs out.
        bool ended = false;
        Section kept;
        if (!done && !found.empty()) {
            // (the contacts may have crossed some places back, the equations
            // still answering for a while past it)
            for (size_t k = 1; !ended && k < found.size(); ++k) {
                if (crossedBetween(R, found[k - 1], found[k])) {
                    kept = lastBefore(R, found[k - 1], found[k]);
                    ended = true;
                }
            }
            Section at = found.back();
            double h = 0.5 * (t - at.t);
            for (int it = 0; it < 400 && !done && !ended && std::abs(h) > 1e-13 * span; ++it) {
                const bool last = std::abs(t - at.t) <= std::abs(h) * (1.0 + 1e-9);
                Section next;
                double start[4] = {at.x[0], at.x[1], at.x[2], at.x[3]};
                if (solveSection(R, last ? t : at.t + h, start, next) && !leaps(at, next)) {
                    if (crossedBetween(R, at, next)) {
                        kept = lastBefore(R, at, next);
                        ended = true;
                    } else if (last) {
                        s = next;
                        done = true;
                    } else {
                        at = next;
                        h *= 2.0;
                    }
                } else {
                    h *= 0.5;
                }
            }
            if (!done && !ended && at.p[0].Distance(at.p[1]) < 1e-5 * std::max(1.0, R.r)) {
                kept = at;
                ended = true;
            }
        }
        if (ended) {
            if (R.pointed[far]) {
                // (the end it is already known to run out at)
                found.push_back(kept);
                break;
            }
            endAt(R, kept, far);
            roll(R, count, faces);
            return;
        }
        if (!done) {
            refuse(
                leapt ? "blend: the ball does not fit between the two faces somewhere along an edge"
                      : "blend: the ball does not sit on both faces somewhere along an edge"
            );
        }
        if (faces != nullptr && R.seeded && found.size() == 1
            && !(contactOn(R, s, 0, *faces) && contactOn(R, s, 1, *faces))) {
            // (the other way from where it sat: as far the other side of it)
            const Section& sat = found.front();
            double other[4];
            for (int i = 0; i < 4; ++i) {
                other[i] = 2.0 * sat.x[i] - s.x[i];
            }
            Section turned;
            if (solveSection(R, t, other, turned) && !leaps(sat, turned) && contactOn(R, turned, 0, *faces)
                && contactOn(R, turned, 1, *faces)) {
                s = turned;
            }
        }
        for (int i = 0; i < 4; ++i) {
            x[i] = s.x[i];
        }
        have = true;
        found.push_back(s);
    }
    if (backwards) {
        std::reverse(found.begin(), found.end());
    }
    R.sections = std::move(found);
    // an end the round runs out at: the ball as it was found there, its two
    // contacts exactly the one place
    for (int e = 0; e < 2; ++e) {
        if (R.pointed[e]) {
            Section& s = e == 0 ? R.sections.front() : R.sections.back();
            s.c = R.tip[e].c;
            s.p[0] = s.p[1] = R.tip[e].p[0];
        }
    }
}

// The places along `R`'s edge the ball about `c` sits at: where the plane
// square to the edge passes through its centre. There can be more than one
// (a ball that hardly moves while the edge goes a long way round it).
std::vector<double> feetOf(const Roller& R, const gp_Pnt& c)
{
    auto ahead = [&](double t) {
        gp_Pnt at;
        gp_Vec speed;
        R.curve.D1(t, at, speed);
        return speed.Magnitude() > 1e-12 ? gp_Vec(at, c).Dot(speed.Normalized()) : 0.0;
    };
    const double tiny = 1e-9 * std::max(1.0, R.r);
    const int n = 96;
    std::vector<double> feet;
    double t0 = R.a;
    double f0 = ahead(t0);
    if (std::abs(f0) < tiny) {
        feet.push_back(t0);
    }
    for (int k = 1; k <= n; ++k) {
        const double t1 = R.a + (R.b - R.a) * k / n;
        const double f1 = ahead(t1);
        if (std::abs(f1) < tiny) {
            feet.push_back(t1);
        } else if (std::abs(f0) >= tiny && (f0 > 0.0) != (f1 > 0.0)) {
            double lo = t0;
            double hi = t1;
            for (int it = 0; it < 60; ++it) {
                const double mid = 0.5 * (lo + hi);
                ((ahead(mid) > 0.0) == (f0 > 0.0) ? lo : hi) = mid;
            }
            feet.push_back(0.5 * (lo + hi));
        }
        t0 = t1;
        f0 = f1;
    }
    return feet;
}

// Ends `R` where its round runs out before its edge does, the ball having
// been rolled on past the place without stopping: where the ball's two
// contacts come together (a ball larger than the rounds whose seam it rolls
// along reaches the face both are tangent to before the seam does), the faces
// have met smoothly and there is no edge left to round; past it the equations
// still have an answer, the contacts crossed over, which is no round. The
// side kept is the one whose contacts lie on their faces. True where `R` was
// cut short, to be rolled again; an end whose contacts are already one place
// is marked as such.
bool runsOut(Roller& R, const occ::handle<IntTools_Context>& faces)
{
    const int n = static_cast<int>(R.sections.size());
    int from = -1;
    int to = -1;
    int last = -1;
    const double small = 1e-9 * R.r * R.r;
    for (int j = 0; j < n && from < 0; ++j) {
        if (spread(R.sections[static_cast<size_t>(j)]).Magnitude() <= small) {
            continue;
        }
        if (last >= 0 && crossedBetween(R, R.sections[static_cast<size_t>(last)], R.sections[static_cast<size_t>(j)])) {
            from = last;
            to = j;
        }
        last = j;
    }
    if (from < 0) {
        const double near = 1e-7 * std::max(1.0, R.r);
        for (int e = 0; e < 2; ++e) {
            const Section& s = e == 0 ? R.sections.front() : R.sections.back();
            if (!R.pointed[e] && !R.closed && s.p[0].Distance(s.p[1]) < near) {
                R.pointed[e] = true;
                R.tip[e] = tipAt(R, s);
            }
        }
        return false;
    }
    auto real = [&](int j) {
        const Section& s = R.sections[static_cast<size_t>(j)];
        return contactOn(R, s, 0, faces) && contactOn(R, s, 1, faces);
    };
    const bool low = real(from / 2);
    const bool high = real((to + n - 1) / 2);
    if (low == high) {
        BLOG(
            "  the contacts cross between places %d and %d of %d, and are %s their faces on both sides", from, to, n,
            low ? "on" : "off"
        );
        refuse(CROSSED);
    }
    const Section& lo = R.sections[static_cast<size_t>(from)];
    const Section& hi = R.sections[static_cast<size_t>(to)];
    const Section kept = low ? lastBefore(R, lo, hi) : lastBefore(R, hi, lo);
    endAt(R, kept, low ? 1 : 0);
    return true;
}

// Whether the ball's contact on support `i` at section `s` lies on the
// support's face: the point in space put back on the face (where a contact is
// in a closed surface's parameters says nothing across its seam) and looked
// for inside its bounds. `faces` keeps each face's bounds and its classifier
// (OCCT's, as its booleans keep them): made anew for each contact, they cost
// a pass over every edge of the face, and a top of hundreds of edges took
// minutes.
bool contactOn(const Roller& R, const Section& s, int i, const occ::handle<IntTools_Context>& faces)
{
    return faces->IsValidPointForFace(s.p[i], R.s[i].face, 1e-6 * std::max(1.0, R.r));
}

double offEdge(const gp_Pnt& p, const TopoDS_Edge& e);
int boundConvexity(const TopoDS_Edge& bound, const TopoDS_Face& a, const TopoDS_Face& b);

// The bound of support `i`'s face nearest `p` (never the roller's own edge),
// and the face across it that is neither of the roller's supports. False
// where there is none.
bool boundNear(
    const Roller& R,
    int i,
    const gp_Pnt& p,
    const AncestorMap& facesOf,
    TopoDS_Edge& crossed,
    TopoDS_Face& across
)
{
    double nearest = std::numeric_limits<double>::infinity();
    bool found = false;
    for (TopExp_Explorer ex(R.s[i].face, TopAbs_EDGE); ex.More(); ex.Next()) {
        const TopoDS_Edge& bound = TopoDS::Edge(ex.Current());
        if (bound.IsSame(R.edge) || BRep_Tool::Degenerated(bound)) {
            continue;
        }
        const double d = offEdge(p, bound);
        if (d >= nearest) {
            continue;
        }
        const int at = facesOf.FindIndex(bound);
        if (at == 0) {
            continue;
        }
        for (const TopoDS_Shape& f : facesOf(at)) {
            if (!f.IsSame(R.s[0].face) && !f.IsSame(R.s[1].face)) {
                nearest = d;
                across = TopoDS::Face(f);
                crossed = bound;
                found = true;
            }
        }
    }
    return found;
}

// An edge's roller in the pieces its ball rolls in: where a contact leaves a
// support across a bound the next face carries the support on smoothly at (an
// earlier round beside a flat face, the faces of one swept wall), the ball
// rolls on onto that face, and the roller is cut there, the next piece rolling
// on the next face. Each piece's contacts stay on its two faces, so each makes
// a sheet of one kind, and the pieces join where the ball sits the same on
// both (a contact on the bound itself). A contact that leaves across a bound
// that is not smooth is left: the round is cut off or refused there
// (`capZones`).
std::vector<Roller> carriedOn(
    const Roller& whole,
    const AncestorMap& facesOf,
    const occ::handle<IntTools_Context>& faces
)
{
    std::vector<Roller> settled;
    std::vector<std::pair<Roller, int>> waiting{{whole, 0}};
    while (!waiting.empty()) {
        Roller R = std::move(waiting.back().first);
        const int depth = waiting.back().second;
        waiting.pop_back();
        roll(R, 24, &faces);
        // (cut short where its round runs out, at either end)
        for (int pass = 0; pass < 2 && runsOut(R, faces); ++pass) {
            roll(R, 24, &faces);
        }
        const int n = static_cast<int>(R.sections.size());
        bool cut = false;
        for (int i = 0; i < 2 && !cut && depth < 8; ++i) {
            // the runs of sections whose contact is on the face, and off it
            struct Run {
                int from;
                int to;
                bool on;
                TopoDS_Face over;
            };
            std::vector<Run> runs;
            for (int j = 0; j < n; ++j) {
                // (where the round runs out its contact is on both faces' bounds)
                const bool on = (j == 0 && R.pointed[0]) || (j == n - 1 && R.pointed[1])
                                || contactOn(R, R.sections[static_cast<size_t>(j)], i, faces);
                if (runs.empty() || runs.back().on != on) {
                    runs.push_back({j, j, on, TopoDS_Face()});
                } else {
                    runs.back().to = j;
                }
            }
            if (runs.size() < 2) {
                continue;
            }
            // every run off the face: onto a face that carries the support on
            bool smooth = true;
            for (size_t k = 0; k < runs.size() && smooth; ++k) {
                if (runs[k].on) {
                    continue;
                }
                // (looked at beside where it leaves the face)
                const int beside = k > 0 ? runs[k].from : runs[k].to;
                TopoDS_Edge crossed;
                smooth = boundNear(R, i, R.sections[static_cast<size_t>(beside)].p[i], facesOf, crossed, runs[k].over)
                         && boundConvexity(crossed, R.s[i].face, runs[k].over) == 0;
            }
            if (!smooth) {
                continue;
            }
            // where the contact crosses, between the last section of each run
            // and the first of the next
            std::vector<Section> crossings;
            bool found = true;
            for (size_t k = 0; k + 1 < runs.size() && found; ++k) {
                Section lo = R.sections[static_cast<size_t>(runs[k].to)];
                Section hi = R.sections[static_cast<size_t>(runs[k + 1].from)];
                for (int it = 0; it < 40 && hi.t - lo.t > 1e-12 * std::max(1.0, std::abs(R.b - R.a)); ++it) {
                    Section mid;
                    double from[4] = {lo.x[0], lo.x[1], lo.x[2], lo.x[3]};
                    if (!solveSection(R, 0.5 * (lo.t + hi.t), from, mid)) {
                        found = false;
                        break;
                    }
                    (contactOn(R, mid, i, faces) == runs[k].on ? lo : hi) = mid;
                }
                // (the section on the face's side of the crossing)
                crossings.push_back(runs[k].on ? lo : hi);
            }
            if (!found) {
                continue;
            }
            if (logging()) {
                for (size_t k = 0; k < runs.size(); ++k) {
                    const Section& s = R.sections[static_cast<size_t>(runs[k].from)];
                    BLOG(
                        "  contact %d is %s its face from place %d to %d of %d (t %.6f, at %.6f %.6f %.6f)", i,
                        runs[k].on ? "on" : "off", runs[k].from, runs[k].to, n, s.t, s.p[i].X(), s.p[i].Y(), s.p[i].Z()
                    );
                }
            }
            for (size_t k = 0; k < runs.size(); ++k) {
                Roller piece = R;
                piece.sections.clear();
                piece.closed = false;
                piece.next[0] = piece.next[1] = -1;
                piece.a = k == 0 ? R.a : crossings[k - 1].t;
                piece.b = k + 1 == runs.size() ? R.b : crossings[k].t;
                // (the round runs out at the edge's own end, not at a piece's)
                piece.pointed[0] = piece.pointed[0] && k == 0;
                piece.pointed[1] = piece.pointed[1] && k + 1 == runs.size();
                if (!(piece.b - piece.a > 1e-9 * std::max(1.0, std::abs(R.b - R.a)))) {
                    continue;
                }
                // started from the crossing it begins at, or the one it ends at
                const Section& from = k > 0 ? crossings[k - 1] : crossings[k];
                piece.seeded = true;
                piece.seedAtEnd = k == 0;
                for (int q = 0; q < 4; ++q) {
                    piece.seed[q] = from.x[q];
                }
                if (!runs[k].on) {
                    Support& support = piece.s[i];
                    support.face = runs[k].over;
                    support.surface = BRep_Tool::Surface(runs[k].over);
                    support.pcurve.Nullify();
                    support.sign = runs[k].over.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
                    support.into = 0.0;
                    support.sphere = GeomAdaptor_Surface(support.surface).GetType() == GeomAbs_Sphere;
                    GeomAPI_ProjectPointOnSurf onto(from.p[i], support.surface);
                    if (onto.NbPoints() < 1) {
                        refuse("blend: the ball could not be carried on onto the next face");
                    }
                    onto.LowerDistanceParameters(piece.seed[2 * i], piece.seed[2 * i + 1]);
                }
                waiting.emplace_back(std::move(piece), depth + 1);
            }
            cut = true;
        }
        if (!cut) {
            settled.push_back(std::move(R));
        }
    }
    return settled;
}

// Whether the ball that sits at end `e` of `R`'s edge, about `centre` with its
// contacts at `R.seed`, sits there all along the edge, and `R` made that ball
// if so. It does where both faces are curved across the edge as tightly as
// the ball: between two rounds of the radius asked for, along the seam they
// meet in, the ball that fits where the seam starts touches each round along
// a whole arc and cannot roll at all, and what rounds the seam is the ball
// itself. That is so where the seam's far end, the place the two faces meet
// smoothly, is on the ball, and the arc of the ball's great circle from each
// contact to that place lies on its face, the ball touching the face all
// along it: which is looked at, not taken from the solver's having failed.
bool stillBall(Roller& R, const gp_Pnt& centre, int e, const occ::handle<IntTools_Context>& faces)
{
    const double k = R.sigma * R.r;
    const double joint = e == 0 ? R.a : R.b;
    const double far = e == 0 ? R.b : R.a;
    const gp_Pnt tip = atVertexOf(R.edge, R.curve.Value(far), R.r);
    // (as near as the edge's ends are known)
    double near = 1e-6 * std::max(1.0, R.r);
    TopoDS_Vertex v[2];
    TopExp::Vertices(R.edge, v[0], v[1]);
    for (const TopoDS_Vertex& one : v) {
        if (!one.IsNull()) {
            near = std::max(near, 10.0 * BRep_Tool::Tolerance(one));
        }
    }
    if (std::abs(centre.Distance(tip) - R.r) > near) {
        return false;
    }
    gp_Pnt contact[2];
    double at[2][2] = {};
    for (int i = 0; i < 2; ++i) {
        gp_Pnt c;
        gp_Vec cu, cv;
        if (!centreAt(R.s[i], k, R.seed[2 * i], R.seed[2 * i + 1], contact[i], c, cu, cv)
            || c.Distance(centre) > near) {
            return false;
        }
        const gp_Vec a(centre, contact[i]);
        const gp_Vec b(centre, tip);
        const gp_Vec axis = a.Crossed(b);
        const double angle = a.Angle(b);
        if (!(axis.Magnitude() > 1e-9 * R.r * R.r) || !(angle > 1e-6)) {
            return false;
        }
        const gp_Ax1 about(centre, gp_Dir(axis));
        for (int j = 1; j <= 10; ++j) {
            const gp_Pnt x = j == 10 ? tip : contact[i].Rotated(about, angle * j / 10.0);
            GeomAPI_ProjectPointOnSurf onto(x, R.s[i].surface);
            if (onto.NbPoints() < 1 || onto.LowerDistance() > near) {
                return false;
            }
            double u, w;
            onto.LowerDistanceParameters(u, w);
            gp_Pnt foot, c2;
            gp_Vec c2u, c2v;
            if (!centreAt(R.s[i], k, u, w, foot, c2, c2u, c2v) || c2.Distance(centre) > 10.0 * near) {
                return false;
            }
            if (j < 10 && !faces->IsValidPointForFace(x, R.s[i].face, near)) {
                return false;
            }
            if (j == 10) {
                at[i][0] = u;
                at[i][1] = w;
            }
        }
    }
    Section here;
    Section there;
    gp_Vec d;
    R.curve.D1(joint, here.e, d);
    if (!(d.Magnitude() > 1e-12)) {
        return false;
    }
    here.t = joint;
    here.tangent = d.Normalized();
    here.c = centre;
    R.curve.D1(far, there.e, d);
    if (!(d.Magnitude() > 1e-12)) {
        return false;
    }
    there.t = far;
    there.tangent = d.Normalized();
    there.c = centre;
    for (int i = 0; i < 2; ++i) {
        here.p[i] = contact[i];
        here.x[2 * i] = R.seed[2 * i];
        here.x[2 * i + 1] = R.seed[2 * i + 1];
        there.p[i] = tip;
        there.x[2 * i] = at[i][0];
        there.x[2 * i + 1] = at[i][1];
    }
    R.still = true;
    R.closed = false;
    R.pointed[e == 0 ? 1 : 0] = true;
    R.tip[e == 0 ? 1 : 0] = there;
    R.sections.clear();
    R.sections.push_back(e == 0 ? here : there);
    R.sections.push_back(e == 0 ? there : here);
    return true;
}

// ----------------------------------------------------------------- sheets

// What the ball leaves along one edge: a patch of a surface from one rail to
// the other, the edge's length long (`face`), and the same surface run on
// past each open end (`extensions`).
struct Sheet {
    int roller = 0;
    // what its tangent pairs are told by: its roller, or for a corner's ball
    // the corner's number past the rollers'
    int tag = 0;
    // what it comes of: the edge it rounds, or a corner's vertex
    TopoDS_Shape from;
    // a corner's ball (`origin` its centre) and the faces it touches
    bool ball = false;
    std::vector<TopoDS_Face> touches;
    occ::handle<Geom_Surface> surface;
    bool torus = false;
    // a cylinder's axis; a torus's centre, axis and the radius of the circle
    // its ball's centre runs round
    gp_Pnt origin;
    gp_Vec axis;
    double major = 0.0;
    TopoDS_Face face;
    // the rest of its own patch, where it is in more than one piece (a ring's
    // other half)
    std::vector<TopoDS_Face> more;
    std::vector<TopoDS_Face> extensions;
    // a sheet that is neither: the ball's centres it was put through
    std::vector<gp_Pnt> centres;
    // where its ball's centre runs along the ends run on straight
    // (`straightOn`), and the ball's radius
    std::vector<std::array<gp_Pnt, 2>> straights;
    double radius = 0.0;

    // Its own patch, every piece.
    std::vector<TopoDS_Face> own() const
    {
        std::vector<TopoDS_Face> out{face};
        out.insert(out.end(), more.begin(), more.end());
        return out;
    }

    // The ball's centre for `q`, a place on the sheet: of the nearest on the
    // round and on each end run on straight, the one the ball is at `q` from.
    gp_Pnt centreNear(const gp_Pnt& q) const
    {
        gp_Pnt best = centreAlong(q);
        for (const std::array<gp_Pnt, 2>& run : straights) {
            const gp_Vec along(run[0], run[1]);
            const double at = std::clamp(gp_Vec(run[0], q).Dot(along) / along.SquareMagnitude(), 0.0, 1.0);
            const gp_Pnt on = run[0].Translated(along * at);
            if (std::abs(on.Distance(q) - radius) < std::abs(best.Distance(q) - radius)) {
                best = on;
            }
        }
        return best;
    }

    // The ball's centre nearest `q` along the round itself.
    gp_Pnt centreAlong(const gp_Pnt& q) const
    {
        if (ball) {
            return origin;
        }
        if (!centres.empty()) {
            // (between two of the centres it was put through, nearest `q`)
            gp_Pnt best = centres.front();
            double least = std::numeric_limits<double>::infinity();
            for (size_t k = 0; k + 1 < centres.size(); ++k) {
                const gp_Vec run(centres[k], centres[k + 1]);
                const double len2 = run.SquareMagnitude();
                const double at =
                    len2 > 0.0 ? std::max(0.0, std::min(1.0, gp_Vec(centres[k], q).Dot(run) / len2)) : 0.0;
                const gp_Pnt on = centres[k].Translated(run * at);
                const double d = on.SquareDistance(q);
                if (d < least) {
                    least = d;
                    best = on;
                }
            }
            return best;
        }
        const gp_Vec w(origin, q);
        const double along = w.Dot(axis);
        if (!torus) {
            return origin.Translated(axis * along);
        }
        gp_Vec flat = w - axis * along;
        if (!(flat.Magnitude() > 1e-12)) {
            return origin;
        }
        return origin.Translated(flat.Normalized() * major);
    }
};

double wrap(double a)
{
    while (a > M_PI) {
        a -= 2.0 * M_PI;
    }
    while (a <= -M_PI) {
        a += 2.0 * M_PI;
    }
    return a;
}

TopoDS_Face patch(const occ::handle<Geom_Surface>& surface, double u0, double u1, double v0, double v1)
{
    BRepBuilderAPI_MakeFace make(surface, u0, u1, v0, v1, Precision::Confusion());
    if (!make.IsDone()) {
        refuse("blend: a sheet's patch could not be made");
    }
    return make.Face();
}

// How many radii a round's sheet is run on past an open end.
constexpr double SHEET_REACH = 4.0;

// How far past an end of its edge a round's sheet is run on, at the least
// (`goes_on_past`).
double slantReach(const Roller& R, int end, const AncestorMap& facesAt)
{
    if (R.sections.empty()) {
        return 0.0;
    }
    const Section& s = end == 0 ? R.sections.front() : R.sections.back();
    for (TopExp_Explorer x(R.edge, TopAbs_VERTEX); x.More(); x.Next()) {
        const TopoDS_Vertex& v = TopoDS::Vertex(x.Current());
        const int at = facesAt.FindIndex(v);
        if (at != 0 && BRep_Tool::Pnt(v).Distance(s.e) <= 1e-4 * R.r + 2.0 * BRep_Tool::Tolerance(v)) {
            return goes_on_past(
                s.e, s.tangent * (end == 0 ? -1.0 : 1.0), s.p, facesAt(at), R.s[0].face, R.s[1].face, R.r);
        }
    }
    return 0.0;
}

// The sheet run on past an open end straight: the ball rolled on the way it
// was going there, a cylinder tangent to the round. Where the edge curves, its
// own surfaces carried on may never leave the part (a gear's tip, whose arc
// goes on into the tooth), and a face the edge ends at on a slant is left the
// soonest by going straight on.
bool straightOn(const Roller& R, int end, double reach, Sheet& out)
{
    const Section& s = end == 0 ? R.sections.front() : R.sections.back();
    const gp_Vec r0 = gp_Vec(s.c, s.p[0]) / R.r;
    const gp_Vec r1 = gp_Vec(s.c, s.p[1]) / R.r;
    // (the centre keeps its distance from both faces, so it moves square to
    // both contacts' directions)
    gp_Vec way = r0.Crossed(r1);
    if (!(way.Magnitude() > 1e-9)) {
        return false;
    }
    way.Normalize();
    if (way.Dot(s.tangent * (end == 0 ? -1.0 : 1.0)) < 0.0) {
        way.Reverse();
    }
    double turn = std::atan2(r0.Crossed(r1).Dot(way), r0.Dot(r1));
    const bool with = turn > 0.0;
    turn = std::abs(turn);
    if (!(turn > 1e-9 && turn < M_PI - 1e-9)) {
        return false;
    }
    const occ::handle<Geom_Surface> surface =
        new Geom_CylindricalSurface(gp_Ax3(s.c, gp_Dir(with ? way : -way), gp_Dir(r0)), R.r);
    out.extensions.push_back(patch(surface, 0.0, turn, with ? 0.0 : -reach, with ? reach : 0.0));
    out.straights.push_back({s.c, s.c.Translated(way * reach)});
    out.radius = R.r;
    return true;
}

// The sheet of a roller whose ball's centre runs along a line, its contacts
// keeping their directions: a cylinder. False where it is no such thing.
bool cylinderSheet(const Roller& R, double before, double after, Sheet& out)
{
    const std::vector<Section>& s = R.sections;
    const double fit = 1e-9 * std::max(1.0, R.r);
    gp_Vec d(s.front().c, s.back().c);
    const double length = d.Magnitude();
    if (!(length > 1e-7)) {
        return false;
    }
    d /= length;
    // a straight edge's own direction, exactly
    if (R.curve.GetType() == GeomAbs_Line) {
        const gp_Vec own(R.curve.Line().Direction());
        if (own.Crossed(d).Magnitude() < 1e-9) {
            d = own * (own.Dot(d) > 0.0 ? 1.0 : -1.0);
        }
    }
    const gp_Pnt o = s.front().c;
    const gp_Vec r0 = gp_Vec(s.front().c, s.front().p[0]) / R.r;
    const gp_Vec r1 = gp_Vec(s.front().c, s.front().p[1]) / R.r;
    for (const Section& k : s) {
        const gp_Vec w(o, k.c);
        if ((w - d * w.Dot(d)).Magnitude() > fit) {
            return false;
        }
        if ((gp_Vec(k.c, k.p[0]) / R.r - r0).Magnitude() > 1e-9
            || (gp_Vec(k.c, k.p[1]) / R.r - r1).Magnitude() > 1e-9) {
            return false;
        }
    }
    gp_Vec x = r0 - d * r0.Dot(d);
    if (!(x.Magnitude() > 0.5)) {
        return false;
    }
    x.Normalize();
    double turn = std::atan2(x.Crossed(r1).Dot(d), x.Dot(r1));
    if (turn < 0.0) {
        d.Reverse();
        turn = -turn;
    }
    if (!(turn > 1e-9 && turn < M_PI - 1e-9)) {
        return false;
    }
    const double v0 = gp_Vec(o, s.front().c).Dot(d);
    const double v1 = gp_Vec(o, s.back().c).Dot(d);
    const double lo = std::min(v0, v1);
    const double hi = std::max(v0, v1);
    out.torus = false;
    out.origin = o;
    out.axis = d;
    out.surface = new Geom_CylindricalSurface(gp_Ax3(o, gp_Dir(d), gp_Dir(x)), R.r);
    out.face = patch(out.surface, 0.0, turn, lo, hi);
    // which end of the edge is which end of the axis
    const double atLo = v0 <= v1 ? before : after;
    const double atHi = v0 <= v1 ? after : before;
    if (atLo > 0.0) {
        out.extensions.push_back(patch(out.surface, 0.0, turn, lo - atLo, lo));
    }
    if (atHi > 0.0) {
        out.extensions.push_back(patch(out.surface, 0.0, turn, hi, hi + atHi));
    }
    return true;
}

// The sheet of a roller whose ball's centre runs round a circle, its contacts
// turning with it: a torus. False where it is no such thing.
bool torusSheet(const Roller& R, double before, double after, Sheet& out)
{
    const std::vector<Section>& s = R.sections;
    const int n = static_cast<int>(s.size()) - 1;
    if (n < 6) {
        return false;
    }
    const double fit = 1e-9 * std::max(1.0, R.r);
    const gp_Pnt c0 = s[0].c;
    const gp_Vec a(c0, s[n / 3].c);
    const gp_Vec b(c0, s[2 * n / 3].c);
    const gp_Vec ab = a.Crossed(b);
    const double ab2 = ab.SquareMagnitude();
    if (!(ab2 > 1e-18 * std::max(1.0, a.SquareMagnitude() * b.SquareMagnitude()))) {
        return false;
    }
    // the centre of the circle through three of the ball's centres
    const gp_Vec to = (ab.Crossed(a) * b.SquareMagnitude() + b.Crossed(ab) * a.SquareMagnitude()) / (2.0 * ab2);
    const gp_Pnt centre = c0.Translated(to);
    const double major = to.Magnitude();
    if (!(major > 1e-7)) {
        return false;
    }
    gp_Vec axis = ab.Normalized();
    const gp_Vec x = gp_Vec(centre, c0).Normalized();
    // the axis the way the ball goes round it
    if (x.Crossed(gp_Vec(centre, s[1].c)).Dot(axis) < 0.0) {
        axis.Reverse();
    }
    // a plane or an axis of the supports that this is, exactly
    for (int i = 0; i < 2; ++i) {
        const GeomAdaptor_Surface kind(R.s[i].surface);
        gp_Vec own;
        switch (kind.GetType()) {
            case GeomAbs_Plane:
                own = gp_Vec(kind.Plane().Axis().Direction());
                break;
            case GeomAbs_Cylinder:
                own = gp_Vec(kind.Cylinder().Axis().Direction());
                break;
            case GeomAbs_Cone:
                own = gp_Vec(kind.Cone().Axis().Direction());
                break;
            case GeomAbs_Torus:
                own = gp_Vec(kind.Torus().Axis().Direction());
                break;
            default:
                continue;
        }
        if (own.Crossed(axis).Magnitude() < 1e-9) {
            axis = own * (own.Dot(axis) > 0.0 ? 1.0 : -1.0);
            break;
        }
    }
    const gp_Vec y = axis.Crossed(x);
    // each section: on the circle, its contacts in the plane through the
    // axis, at the same angles round the ball as the first's
    double turn[2] = {0.0, 0.0};
    double sweep = 0.0;
    double last = 0.0;
    for (int j = 0; j <= n; ++j) {
        const gp_Vec w(centre, s[j].c);
        const double off = w.Dot(axis);
        const gp_Vec flat = w - axis * off;
        if (std::abs(off) > fit || std::abs(flat.Magnitude() - major) > fit) {
            return false;
        }
        const gp_Vec out1 = flat.Normalized();
        const gp_Vec round = axis.Crossed(out1);
        for (int i = 0; i < 2; ++i) {
            const gp_Vec arm = gp_Vec(s[j].c, s[j].p[i]) / R.r;
            if (std::abs(arm.Dot(round)) > 1e-9) {
                return false;
            }
            const double v = std::atan2(arm.Dot(axis), arm.Dot(out1));
            if (j == 0) {
                turn[i] = v;
            } else if (std::abs(wrap(v - turn[i])) > 1e-8) {
                return false;
            }
        }
        const double u = std::atan2(w.Dot(y), w.Dot(x));
        if (j > 0) {
            double step = wrap(u - last);
            if (step <= 0.0) {
                step += 2.0 * M_PI;
            }
            sweep += step;
        }
        last = u;
    }
    if (R.closed) {
        if (std::abs(sweep - 2.0 * M_PI) > 1e-6) {
            return false;
        }
        sweep = 2.0 * M_PI;
    } else if (!(sweep > 1e-9 && sweep < 2.0 * M_PI - 1e-9)) {
        return false;
    }
    // the arc from one contact to the other, the short way
    const double lo = turn[0];
    const double span = wrap(turn[1] - turn[0]);
    if (!(std::abs(span) > 1e-9 && std::abs(span) < M_PI - 1e-9)) {
        return false;
    }
    const double v0 = span > 0.0 ? lo : lo + span;
    const double v1 = span > 0.0 ? lo + span : lo;
    try {
        out.surface = new Geom_ToroidalSurface(gp_Ax3(centre, gp_Dir(axis), gp_Dir(x)), major, R.r);
    }
    catch (const Standard_Failure&) {
        return false;
    }
    out.torus = true;
    out.origin = centre;
    out.axis = axis;
    out.major = major;
    out.face = patch(out.surface, 0.0, sweep, v0, v1);
    if (!R.closed) {
        const double room = 0.5 * (2.0 * M_PI - sweep) - 1e-3;
        const double lead = std::min(before / major, room);
        const double tail = std::min(after / major, room);
        if (lead > 1e-9) {
            out.extensions.push_back(patch(out.surface, -lead, 0.0, v0, v1));
        }
        if (tail > 1e-9) {
            out.extensions.push_back(patch(out.surface, sweep, sweep + tail, v0, v1));
        }
    }
    return true;
}

// The surface through a run of the ball's sections (four or more, in the
// order of the edge's parameter). Across it each section is the ball's arc
// between its two contacts, exactly: a rational quadratic of the contacts and
// the point their tangents meet at. Along it the three rows (and the middle
// row's weight, the rows being fitted on homogeneous coordinates so the arcs
// stay arcs) are fitted together, over each section's `w`, by one B-spline of as few spans as keep it
// within `within` of the sections (OCCT's least-squares fit of several curves
// on one knot vector, as its own fillets' sections are fitted), so the sheet
// is light: what cuts the body with a sheet samples it by its spans. Where
// the fit does not come within, a cubic through every section. Its u is the
// sections' `w`; its v runs from the first support's contact (0) to the
// second's (1).
occ::handle<Geom_BSplineSurface> surfaceThrough(const std::vector<Section>& s, double r, double within)
{
    const int n = static_cast<int>(s.size());
    if (n < 4) {
        return nullptr;
    }
    occ::handle<NCollection_HArray1<double>> at = new NCollection_HArray1<double>(1, n);
    occ::handle<NCollection_HArray1<gp_Pnt>> row[4];
    for (auto& points : row) {
        points = new NCollection_HArray1<gp_Pnt>(1, n);
    }
    for (int j = 0; j < n; ++j) {
        const Section& k = s[static_cast<size_t>(j)];
        const gp_Vec a = gp_Vec(k.c, k.p[0]) / r;
        const gp_Vec b = gp_Vec(k.c, k.p[1]) / r;
        gp_Vec mid = a + b;
        const double half = 0.5 * mid.Magnitude();   // the cosine of half the arc
        if (!(half > 1e-6)) {
            return nullptr;
        }
        mid.Normalize();
        const gp_Pnt apex = k.c.Translated(mid * (r / half));
        at->SetValue(j + 1, k.w);
        row[0]->SetValue(j + 1, k.p[0]);
        row[1]->SetValue(j + 1, gp_Pnt(apex.XYZ() * half));
        row[2]->SetValue(j + 1, k.p[1]);
        row[3]->SetValue(j + 1, gp_Pnt(half, 0.0, 0.0));
    }
    // the four rows' poles on one knot vector
    std::vector<NCollection_Array1<gp_Pnt>> rows;
    NCollection_Array1<double> knots;
    NCollection_Array1<int> mults;
    int degree = 0;
    try {
        math_Vector where(1, n);
        AppDef_MultiLine line(n);
        for (int j = 1; j <= n; ++j) {
            // (from 0 to 1, as the fit takes them)
            where(j) = (at->Value(j) - at->Value(1)) / (at->Value(n) - at->Value(1));
            NCollection_Array1<gp_Pnt> four(1, 4);
            for (int k = 0; k < 4; ++k) {
                four.SetValue(k + 1, row[k]->Value(j));
            }
            line.SetValue(j, AppDef_MultiPointConstraint(four));
        }
        AppDef_BSplineCompute fit(where, 3, 6, within, 1e-9, 0, true, true);
        fit.SetContinuity(2);
        fit.Perform(line);
        if (fit.IsAllApproximated() && fit.IsToleranceReached()) {
            const AppParCurves_MultiBSpCurve& fitted = fit.Value();
            for (int k = 1; k <= 4; ++k) {
                NCollection_Array1<gp_Pnt> poles(1, fitted.NbPoles());
                fitted.Curve(k, poles);
                rows.push_back(poles);
            }
            knots = fitted.Knots();
            mults = fitted.Multiplicities();
            degree = fitted.Degree();
            // (the fit's knots run from 0 to 1 whatever the parameters given:
            // carried to the sections' own span)
            const double k0 = knots.First();
            const double k1 = knots.Last();
            const double w0 = at->Value(1);
            const double w1 = at->Value(n);
            if (k1 > k0 && (std::abs(k0 - w0) > 1e-12 || std::abs(k1 - w1) > 1e-12)) {
                for (int i = knots.Lower(); i <= knots.Upper(); ++i) {
                    knots.SetValue(i, w0 + (knots.Value(i) - k0) * (w1 - w0) / (k1 - k0));
                }
            }
        }
    }
    catch (const Standard_Failure&) {
        rows.clear();
    }
    if (rows.size() != 4) {
        rows.clear();
        for (int k = 0; k < 4; ++k) {
            GeomAPI_Interpolate through(row[k], at, Standard_False, 1e-12);
            through.Perform();
            if (!through.IsDone()) {
                return nullptr;
            }
            const occ::handle<Geom_BSplineCurve>& curve = through.Curve();
            if (k == 0) {
                knots = curve->Knots();
                mults = curve->Multiplicities();
                degree = curve->Degree();
            } else if (curve->NbPoles() != rows[0].Length() || curve->Degree() != degree) {
                return nullptr;
            }
            rows.push_back(curve->Poles());
        }
    }
    const int count = rows[0].Length();
    NCollection_Array2<gp_Pnt> poles(1, count, 1, 3);
    NCollection_Array2<double> weights(1, count, 1, 3);
    for (int i = 1; i <= count; ++i) {
        const double w = rows[3].Value(i).X();
        if (!(w > 1e-9)) {
            return nullptr;
        }
        poles.SetValue(i, 1, rows[0].Value(i));
        poles.SetValue(i, 2, gp_Pnt(rows[1].Value(i).XYZ() / w));
        poles.SetValue(i, 3, rows[2].Value(i));
        weights.SetValue(i, 1, 1.0);
        weights.SetValue(i, 2, w);
        weights.SetValue(i, 3, 1.0);
    }
    NCollection_Array1<double> across(1, 2);
    across.SetValue(1, 0.0);
    across.SetValue(2, 1.0);
    NCollection_Array1<int> ends(1, 2);
    ends.SetValue(1, 3);
    ends.SetValue(2, 3);
    try {
        return new Geom_BSplineSurface(poles, weights, knots, across, mults, ends, degree, 2);
    }
    catch (const Standard_Failure&) {
        return nullptr;
    }
}

// How far `surface` (of `surfaceThrough`) is from the ball's section `k`: at
// its two contacts and the middle of its arc.
double offSection(const occ::handle<Geom_BSplineSurface>& surface, const Section& k, double r)
{
    const gp_Vec a = gp_Vec(k.c, k.p[0]) / r;
    const gp_Vec b = gp_Vec(k.c, k.p[1]) / r;
    gp_Vec mid = a + b;
    if (!(mid.Magnitude() > 1e-9)) {
        return std::numeric_limits<double>::infinity();
    }
    mid.Normalize();
    return std::max(
        {surface->Value(k.w, 0.0).Distance(k.p[0]),
         surface->Value(k.w, 1.0).Distance(k.p[1]),
         surface->Value(k.w, 0.5).Distance(k.c.Translated(mid * r))}
    );
}

// The sheet of any other roller: a surface through its sections, as many as
// keep it within a ten millionth of the radius (or of a millimetre) of the
// ball between them, its edges said as loose as it is where that takes more
// sections than is sane. Run on past an open end by rolling the ball on along
// the edge's curve and the supports' surfaces carried on, as far as it sits.
bool splineSheet(Roller& R, double before, double after, Sheet& out)
{
    // (half a millionth of the radius, or of a millimetre: its edges are then
    // said a millionth loose, ten times OCCT's finest and a hundredth of what
    // its own fillets' sheets are fitted to)
    const double fine = 5e-7 * std::max(1.0, R.r);
    occ::handle<Geom_BSplineSurface> surface;
    double off = std::numeric_limits<double>::infinity();
    for (int count = 48; count <= 384; count *= 2) {
        // twice the sections: every other one is fitted, the ones between
        // say how far the surface is from the ball there
        roll(R, 2 * count);
        // along the sheet by how far the ball's centre has run: an edge's own
        // parameter can be uneven (a curve where two surfaces meet), and a
        // sheet fitted over it takes many more spans
        double run = 0.0;
        for (size_t j = 1; j < R.sections.size(); ++j) {
            run += R.sections[j].c.Distance(R.sections[j - 1].c);
            R.sections[j].w = run;
        }
        if (!(run > 1e-9)) {
            return false;
        }
        std::vector<Section> nodes;
        for (size_t j = 0; j < R.sections.size(); j += 2) {
            nodes.push_back(R.sections[j]);
        }
        surface = surfaceThrough(nodes, R.r, 0.2 * fine);
        if (surface.IsNull()) {
            BLOG("a spline sheet: no surface through %zu sections", nodes.size());
            return false;
        }
        off = 0.0;
        for (const Section& k : R.sections) {
            off = std::max(off, offSection(surface, k, R.r));
        }
        if (off <= fine) {
            break;
        }
    }
    if (!(off <= 20.0 * fine)) {
        BLOG("a spline sheet: %.3e off the ball with %zu sections", off, R.sections.size());
        return false;
    }
    const double loose = std::max(Precision::Confusion(), 2.0 * off);
    BLOG(
        "a spline sheet: %zu sections, %d by %d poles, %.3e off the ball",
        R.sections.size(), surface->NbUPoles(), surface->NbVPoles(), off
    );
    auto faceOf = [&](const occ::handle<Geom_BSplineSurface>& s, double u0, double u1) {
        TopoDS_Face f = patch(s, u0, u1, 0.0, 1.0);
        if (loose > Precision::Confusion()) {
            ShapeFix_ShapeTolerance().SetTolerance(f, loose);
        }
        return f;
    };
    out.torus = false;
    out.surface = surface;
    out.centres.clear();
    for (size_t j = 0; j < R.sections.size(); j += 2) {
        out.centres.push_back(R.sections[j].c);
    }
    if (R.closed) {
        // a ring: two halves, each end of one meeting an end of the other
        // (a patch whose own two ends are one place is not one edge there)
        // Three, each on a copy of the surface of its own. Where the ring
        // closes, the last piece's end is the first's start: one edge once
        // the body is cut, which keeps one curve on a surface, the first
        // piece's (at the surface's start); the last piece, on the same
        // surface, was then made again from it as everything but itself.
        // (And two faces meeting at both their ends, as halves would, are
        // bounded by the same places.)
        const double third = R.sections.back().w / 3.0;
        auto copyOf = [&]() { return occ::down_cast<Geom_BSplineSurface>(surface->Copy()); };
        out.face = faceOf(surface, 0.0, third);
        out.more.push_back(faceOf(copyOf(), third, 2.0 * third));
        out.more.push_back(faceOf(copyOf(), 2.0 * third, R.sections.back().w));
        return true;
    }
    out.face = faceOf(surface, 0.0, R.sections.back().w);
    // past each open end
    gp_Pnt e;
    gp_Vec speed;
    for (int end = 0; end < 2; ++end) {
        const double reach = end == 0 ? before : after;
        if (!(reach > 0.0)) {
            continue;
        }
        const Section& from = end == 0 ? R.sections.front() : R.sections.back();
        R.curve.D1(from.t, e, speed);
        if (!(speed.Magnitude() > 1e-12)) {
            continue;
        }
        const double span = reach / speed.Magnitude() * (end == 0 ? -1.0 : 1.0);
        std::vector<Section> run{from};
        double x[4] = {from.x[0], from.x[1], from.x[2], from.x[3]};
        const int steps = 24;
        for (int k = 1; k <= steps; ++k) {
            Section next;
            double guess[4] = {x[0], x[1], x[2], x[3]};
            if (!solveSection(R, from.t + span * k / steps, guess, next)) {
                break;
            }
            for (int i = 0; i < 4; ++i) {
                x[i] = next.x[i];
            }
            next.w = run.back().w + (end == 0 ? -1.0 : 1.0) * next.c.Distance(run.back().c);
            run.push_back(next);
        }
        if (run.size() < 4) {
            continue;
        }
        if (end == 0) {
            std::reverse(run.begin(), run.end());
        }
        const occ::handle<Geom_BSplineSurface> on = surfaceThrough(run, R.r, 0.2 * fine);
        if (on.IsNull()) {
            continue;
        }
        out.extensions.push_back(faceOf(on, run.front().w, run.back().w));
        // (the centres, in the order of the edge's parameter)
        std::vector<gp_Pnt> more;
        for (const Section& k : run) {
            more.push_back(k.c);
        }
        if (end == 0) {
            more.pop_back();
            out.centres.insert(out.centres.begin(), more.begin(), more.end());
        } else {
            out.centres.insert(out.centres.end(), more.begin() + 1, more.end());
        }
    }
    return true;
}

// The sheet of a ball that stays where it is (`stillBall`): the patch of the
// ball between the arc it is left with where the round before it stops and
// the two arcs it touches its faces along, which meet in the point the round
// runs out at.
void stillSheet(const Roller& R, const occ::handle<IntTools_Context>& faces, Sheet& out)
{
    const char* why = "blend: a ball that stays where it is could not be made";
    const Section& here = R.pointed[1] ? R.sections.front() : R.sections.back();
    const Section& there = R.pointed[1] ? R.sections.back() : R.sections.front();
    const gp_Pnt centre = here.c;
    gp_Vec towards(centre, R.curve.Value(0.5 * (R.a + R.b)));
    if (!(towards.Magnitude() > 1e-9)) {
        refuse(why);
    }
    towards.Normalize();
    const gp_Pnt corner[3] = {here.p[0], here.p[1], there.p[0]};
    // a sphere whose seam lies behind the ball and whose poles are as far
    // from the patch's corners as can be
    gp_Vec pole;
    double best = -1.0;
    for (const gp_Pnt& p : corner) {
        gp_Vec candidate = towards.Crossed(gp_Vec(centre, p));
        if (!(candidate.Magnitude() > 1e-9 * R.r)) {
            continue;
        }
        candidate.Normalize();
        double least = std::numeric_limits<double>::infinity();
        for (const gp_Pnt& q : corner) {
            least = std::min(least, 1.0 - std::abs(candidate.Dot(gp_Vec(centre, q))) / R.r);
        }
        if (least > best) {
            best = least;
            pole = candidate;
        }
    }
    if (!(best > 1e-6)) {
        refuse(why);
    }
    out.surface = new Geom_SphericalSurface(gp_Ax3(centre, gp_Dir(pole), gp_Dir(-towards)), R.r);
    BRepBuilderAPI_MakeFace whole(out.surface, Precision::Confusion());
    if (!whole.IsDone()) {
        refuse(why);
    }
    BOPAlgo_Builder cut;
    cut.AddArgument(whole.Face());
    const int ends[3][2] = {{0, 1}, {0, 2}, {1, 2}};
    for (const auto& pair : ends) {
        const gp_Vec a(centre, corner[pair[0]]);
        const gp_Vec b(centre, corner[pair[1]]);
        const gp_Vec square = a.Crossed(b);
        if (!(square.Magnitude() > 1e-12)) {
            refuse(why);
        }
        const occ::handle<Geom_Circle> circle = new Geom_Circle(gp_Ax2(centre, gp_Dir(square), gp_Dir(a)), R.r);
        BRepBuilderAPI_MakeEdge arc(circle, 0.0, a.Angle(b));
        if (!arc.IsDone()) {
            refuse(why);
        }
        cut.AddArgument(arc.Edge());
    }
    cut.SetNonDestructive(true);
    cut.SetRunParallel(false);
    cut.Perform();
    if (cut.HasErrors()) {
        refuse(why);
    }
    // the piece of the ball that faces the edge
    const gp_Pnt facing = centre.Translated(towards * R.r);
    bool found = false;
    for (const TopoDS_Shape& piece : cut.Modified(whole.Face())) {
        if (faces->IsValidPointForFace(facing, TopoDS::Face(piece), 1e-6 * std::max(1.0, R.r))) {
            out.face = TopoDS::Face(piece);
            found = true;
            break;
        }
    }
    if (!found) {
        refuse(why);
    }
    out.centres.assign(1, centre);
}

// ---------------------------------------------------------------- regions

// What a face is to the blend: a sheet (or a sheet's run-on) of one edge, or
// a face of the body some edges' balls roll on.
struct Role {
    bool sheet = false;
    int roller = -1;
    std::vector<int> rolls;   // the edges it is beside
};

using Roles = NCollection_DataMap<TopoDS_Shape, Role, TopTools_ShapeMapHasher>;

// Each edge with the edges that carry on from its ends (itself among them).
using Joined = std::vector<std::vector<int>>;

bool among(const std::vector<int>& list, int k)
{
    for (int x : list) {
        if (x == k) {
            return true;
        }
    }
    return false;
}

// Whether two faces touch tangentially by the blend's making, so that they
// are not to be intersected: a sheet with the faces its ball rolls on, and
// with those of the edges that carry on from it (a point of contact, or a
// line across where one sheet takes over from the next); and a sheet with the
// sheets that carry on from it.
bool tangentPair(const Role& a, const Role& b, const Joined& joined)
{
    if (!a.sheet) {
        return b.sheet && tangentPair(b, a, joined);
    }
    const std::vector<int>& near = joined[static_cast<size_t>(a.roller)];
    if (b.sheet) {
        return among(near, b.roller);
    }
    for (int k : b.rolls) {
        if (among(near, k)) {
            return true;
        }
    }
    return false;
}

// OCCT's pave filler (what intersects a boolean's arguments), never asked to
// intersect two faces the blend made tangent.
class BlendFiller: public BOPAlgo_PaveFiller {
public:
    BlendFiller(const Roles& roles, const Joined& joined)
        : roles_(roles)
        , joined_(joined)
    {}

protected:
    void Init(const Message_ProgressRange& range) override
    {
        BOPAlgo_PaveFiller::Init(range);
        if (HasErrors()) {
            return;
        }
        skip_.clear();
        std::vector<std::pair<int, const Role*>> sheets;
        std::vector<std::pair<int, const Role*>> all;
        for (int i = 0; i < myDS->NbSourceShapes(); ++i) {
            if (myDS->ShapeInfo(i).ShapeType() != TopAbs_FACE) {
                continue;
            }
            const Role* role = roles_.Seek(myDS->Shape(i));
            if (role == nullptr) {
                continue;
            }
            all.emplace_back(i, role);
            if (role->sheet) {
                sheets.emplace_back(i, role);
            }
        }
        for (const auto& [i, a] : sheets) {
            for (const auto& [j, b] : all) {
                if (i != j && tangentPair(*a, *b, joined_)) {
                    skip_.insert({std::min(i, j), std::max(i, j)});
                }
            }
        }
        delete myIterator;
        SkipIterator* pairs = new SkipIterator(myAllocator, skip_);
        pairs->SetRunParallel(myRunParallel);
        pairs->SetDS(myDS);
        pairs->Prepare(myContext, myUseOBB, myFuzzyValue);
        myIterator = pairs;
    }

private:
    const Roles& roles_;
    const Joined& joined_;
    std::set<std::pair<int, int>> skip_;
};

// A point inside `cell`: from a point of one of its faces, halfway to where
// the line into the cell from there next meets it.
bool pointInside(const TopoDS_Shape& cell, gp_Pnt& out)
{
    BRepClass3d_SolidClassifier inside(cell);
    IntCurvesFace_ShapeIntersector meet;
    meet.Load(cell, 1e-7);
    for (TopExp_Explorer fx(cell, TopAbs_FACE); fx.More(); fx.Next()) {
        const TopoDS_Face& f = TopoDS::Face(fx.Current());
        gp_Pnt p;
        double u, v;
        if (!BRepClass3d_SolidExplorer::FindAPointInTheFace(f, p, u, v)) {
            continue;
        }
        gp_Pnt at;
        gp_Vec su, sv;
        BRepAdaptor_Surface(f, false).D1(u, v, at, su, sv);
        gp_Vec n = su.Crossed(sv);
        if (!(n.Magnitude() > 1e-14)) {
            continue;
        }
        n.Normalize();
        if (f.Orientation() == TopAbs_REVERSED) {
            n.Reverse();
        }
        meet.Perform(gp_Lin(at, gp_Dir(-n)), 1e-7, 1e9);
        double nearest = std::numeric_limits<double>::infinity();
        if (meet.IsDone()) {
            for (int i = 1; i <= meet.NbPnt(); ++i) {
                const double w = meet.WParameter(i);
                if (w > 1e-6 && w < nearest) {
                    nearest = w;
                }
            }
        }
        if (!std::isfinite(nearest)) {
            continue;
        }
        out = at.Translated(n * (-0.5 * nearest));
        inside.Perform(out, 1e-9);
        if (inside.State() == TopAbs_IN) {
            return true;
        }
    }
    return false;
}

// The solid of `base`: the blend rounds one solid.
TopoDS_Solid solidOf(const TopoDS_Shape& base)
{
    TopoDS_Solid solid;
    int count = 0;
    for (TopExp_Explorer x(base, TopAbs_SOLID); x.More(); x.Next()) {
        solid = TopoDS::Solid(x.Current());
        ++count;
    }
    if (count != 1) {
        refuse("blend: it rounds one solid");
    }
    return solid;
}

// ------------------------------------------------------------------- caps

// How far `p` is from edge `e`'s curve (its ends included).
double offEdge(const gp_Pnt& p, const TopoDS_Edge& e)
{
    BRepAdaptor_Curve c(e);
    double best = std::min(p.Distance(c.Value(c.FirstParameter())), p.Distance(c.Value(c.LastParameter())));
    Extrema_ExtPC ext(p, c);
    if (ext.IsDone()) {
        for (int i = 1; i <= ext.NbExt(); ++i) {
            best = std::min(best, std::sqrt(ext.SquareDistance(i)));
        }
    }
    return best;
}

// A face of the body run on past its bounds over a place the rounds reach:
// what closes a round's region where the face its ball rolls on stops short
// (a round wider than the face beside it runs into the next face, carried on)
// and where an edge ends against a face that does not cross the round (its
// end is that face, carried on).
struct Cap {
    TopoDS_Face of;     // the body's face
    TopoDS_Face face;   // the patch of its surface
};

// The places (`zone`) each face is to be run on over.
using Zones = NCollection_IndexedDataMap<TopoDS_Shape, std::vector<gp_Pnt>, TopTools_ShapeMapHasher>;

void zoneAdd(Zones& zones, const TopoDS_Shape& face, const Section& s, const gp_Vec& shift)
{
    if (!zones.Contains(face)) {
        zones.Add(face, {});
    }
    std::vector<gp_Pnt>& at = zones.ChangeFromKey(face);
    for (const gp_Pnt& p : {s.e, s.c, s.p[0], s.p[1]}) {
        at.push_back(p.Translated(shift));
    }
}

// The faces to run on and where: beside each support a contact leaves (the
// face across the support's bound nearest the contact), and with `ends` the
// faces at each end of an edge that no edge carries on from.
// Whether `bound`, between faces `a` and `b`, is convex (+1), concave (-1) or
// smooth (0) at its middle.
int boundConvexity(const TopoDS_Edge& bound, const TopoDS_Face& a, const TopoDS_Face& b)
{
    Roller R;
    R.edge = bound;
    R.curve.Initialize(bound);
    const TopoDS_Face f[2] = {a, b};
    for (int i = 0; i < 2; ++i) {
        Support& s = R.s[i];
        s.face = f[i];
        s.surface = BRep_Tool::Surface(f[i]);
        double first, last;
        s.pcurve = BRep_Tool::CurveOnSurface(bound, f[i], first, last);
        const int side = sideOf(bound, f[i]);
        if (s.surface.IsNull() || s.pcurve.IsNull() || side == 0) {
            return 0;
        }
        s.sign = f[i].Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
        s.into = side;
    }
    return convexityAt(R, 0.5 * (R.curve.FirstParameter() + R.curve.LastParameter()));
}

// (`overflowed`: for each roller, whether a contact leaves each of its
// supports for a face that is run on.)
Zones capZones(
    const TopoDS_Solid& solid,
    const std::vector<Roller>& rollers,
    const AncestorMap& facesOf,
    bool ends,
    bool mitres,
    const occ::handle<IntTools_Context>& faces,
    std::vector<std::array<bool, 2>>& overflowed
)
{
    Zones zones;
    overflowed.assign(rollers.size(), {false, false});
    AncestorMap atVertex;
    if (ends) {
        TopExp::MapShapesAndAncestors(solid, TopAbs_VERTEX, TopAbs_FACE, atVertex);
    }
    for (const Roller& R : rollers) {
        const int n = static_cast<int>(R.sections.size());
        for (int i = 0; i < 2; ++i) {
            // a contact is off its support where it is further from the face
            // than it was solved to (measured in space: where a contact is in
            // a closed surface's parameters says nothing across its seam);
            // some fifty places along the edge are looked at
            std::vector<bool> off(static_cast<size_t>(n), false);
            bool any = false;
            const int stride = std::max(1, (n - 1) / 48);
            for (int j = 0; j < n; j += stride) {
                const Section& s = R.sections[static_cast<size_t>(j)];
                // (where the round runs out its contact is on both faces' bounds)
                off[static_cast<size_t>(j)] = !((j == 0 && R.pointed[0]) || (j == n - 1 && R.pointed[1]))
                                              && !contactOn(R, s, i, faces);
                any = any || off[static_cast<size_t>(j)];
            }
            if (!any) {
                continue;
            }
            for (int j = 0; j < n; ++j) {
                if (!off[static_cast<size_t>(j)]) {
                    continue;
                }
                const Section& s = R.sections[static_cast<size_t>(j)];
                // the bound of the support the contact left by, and the face across it
                TopoDS_Shape across;
                TopoDS_Edge crossed;
                double nearest = std::numeric_limits<double>::infinity();
                for (TopExp_Explorer ex(R.s[i].face, TopAbs_EDGE); ex.More(); ex.Next()) {
                    const TopoDS_Edge& bound = TopoDS::Edge(ex.Current());
                    if (bound.IsSame(R.edge) || BRep_Tool::Degenerated(bound)) {
                        continue;
                    }
                    const double d = offEdge(s.p[i], bound);
                    if (d < nearest) {
                        const int at = facesOf.FindIndex(bound);
                        if (at == 0) {
                            continue;
                        }
                        for (const TopoDS_Shape& f : facesOf(at)) {
                            if (!f.IsSame(R.s[0].face) && !f.IsSame(R.s[1].face)) {
                                nearest = d;
                                across = f;
                                crossed = bound;
                            }
                        }
                    }
                }
                if (across.IsNull()) {
                    continue;
                }
                // (near an end of the edge that no edge carries on from, a
                // bound that starts at that end is not a far edge: where the
                // edge meets a face askew, the ball's contact there lies past
                // that face on one side, and the round is simply cut off by
                // it)
                TopoDS_Vertex corner;
                const bool atEnd = (R.next[0] < 0 && j <= n / 5) || (R.next[1] < 0 && j >= n - 1 - n / 5);
                if (atEnd && TopExp::CommonVertex(crossed, R.edge, corner)) {
                    continue;
                }
                // into a face that rises from the support (a concave bound)
                // the round runs and is cut off by it, carried on; off a
                // bound the body falls away at there is nothing for the ball
                // to sit on (the geometry forbids the radius), and over a
                // smooth one it would roll on along the next face, which is
                // not built yet
                const int way = boundConvexity(crossed, R.s[i].face, TopoDS::Face(across));
                if (way == 0) {
                    refuse("blend: a round that rolls on from one face onto the next is not built yet");
                }
                if (R.convex && way > 0) {
                    refuse("blend: the round is wider than a face beside it and runs off its far edge");
                }
                if (!R.convex && way < 0) {
                    // a round that fills, running into a face that rises
                    // from its support: that face cuts it off as it stands
                    continue;
                }
                // (a round that fills, past where its support ends: the face
                // beyond the support's edge, carried on, cuts it off flush)
                overflowed[static_cast<size_t>(&R - rollers.data())][static_cast<size_t>(i)] = true;
                for (int k = std::max(0, j - stride); k <= std::min(n - 1, j + stride); k += stride) {
                    zoneAdd(zones, across, R.sections[static_cast<size_t>(k)], gp_Vec());
                }
            }
        }
        if (!ends || R.closed) {
            continue;
        }
        TopoDS_Vertex v[2];
        TopExp::Vertices(R.edge, v[0], v[1]);
        for (int e = 0; e < 2; ++e) {
            // (an end the round runs out at closes itself)
            if (R.next[e] >= 0 || R.pointed[e]) {
                continue;
            }
            const Section& s = e == 0 ? R.sections.front() : R.sections.back();
            // the vertex at this end of the curve
            const TopoDS_Vertex& here =
                BRep_Tool::Pnt(v[0]).Distance(s.e) <= BRep_Tool::Pnt(v[1]).Distance(s.e) ? v[0] : v[1];
            const int at = atVertex.FindIndex(here);
            if (at == 0) {
                continue;
            }
            if (mitres) {
                // (another round ends at the same corner, on the same side of
                // the body: the two close each other off where they cross, and
                // a face run on between them parts what lies round the corner
                // from both)
                bool shared = false;
                for (const Roller& other : rollers) {
                    if (&other == &R || other.closed || other.convex != R.convex) {
                        continue;
                    }
                    TopoDS_Vertex w[2];
                    TopExp::Vertices(other.edge, w[0], w[1]);
                    shared = shared || w[0].IsSame(here) || w[1].IsSame(here);
                }
                if (shared) {
                    continue;
                }
            }
            const gp_Vec onward = s.tangent * ((e == 0 ? -1.0 : 1.0) * 4.0 * R.r);
            for (const TopoDS_Shape& f : atVertex(at)) {
                if (f.IsSame(R.s[0].face) || f.IsSame(R.s[1].face)) {
                    continue;
                }
                zoneAdd(zones, f, s, gp_Vec());
                zoneAdd(zones, f, s, onward);
            }
        }
    }
    return zones;
}

// The patch of `face`'s surface that covers `zone` and `margin` about it: a
// plane's and, where `curved`, a cylinder's, cone's, sphere's or torus's, which
// go on past the face as themselves. False where its surface is
// not run on.
bool capPatch(
    const TopoDS_Face& face, const std::vector<gp_Pnt>& zone, double margin, bool curved, TopoDS_Face& out
)
{
    const GeomAdaptor_Surface kind(BRep_Tool::Surface(face));
    const GeomAbs_SurfaceType type = kind.GetType();
    if (type != GeomAbs_Plane
        && !(curved
             && (type == GeomAbs_Cylinder || type == GeomAbs_Cone || type == GeomAbs_Sphere
                 || type == GeomAbs_Torus))) {
        return false;
    }
    const auto at = [&](const gp_Pnt& p, double& u, double& v) {
        switch (type) {
        case GeomAbs_Cylinder:
            return ElSLib::Parameters(kind.Cylinder(), p, u, v);
        case GeomAbs_Cone:
            return ElSLib::Parameters(kind.Cone(), p, u, v);
        case GeomAbs_Sphere:
            return ElSLib::Parameters(kind.Sphere(), p, u, v);
        case GeomAbs_Torus:
            return ElSLib::Parameters(kind.Torus(), p, u, v);
        default:
            return ElSLib::Parameters(kind.Plane(), p, u, v);
        }
    };
    const bool roundU = type != GeomAbs_Plane;
    const bool roundV = type == GeomAbs_Torus;
    double u0 = std::numeric_limits<double>::infinity();
    double v0 = u0;
    double u1 = -u0;
    double v1 = -u0;
    double firstU = 0.0;
    double firstV = 0.0;
    double thin = u0;
    for (const gp_Pnt& p : zone) {
        double u, v;
        at(p, u, v);
        // (round a surface that closes, the way round nearest the first)
        if (&p == &zone.front()) {
            firstU = u;
            firstV = v;
        }
        u = roundU ? ElCLib::InPeriod(u, firstU - M_PI, firstU + M_PI) : u;
        v = roundV ? ElCLib::InPeriod(v, firstV - M_PI, firstV + M_PI) : v;
        u0 = std::min(u0, u);
        u1 = std::max(u1, u);
        v0 = std::min(v0, v);
        v1 = std::max(v1, v);
        // how far from its axis the surface is there
        switch (type) {
        case GeomAbs_Cylinder:
            thin = kind.Cylinder().Radius();
            break;
        case GeomAbs_Cone:
            thin = std::min(thin, std::abs(kind.Cone().RefRadius() + v * std::sin(kind.Cone().SemiAngle())));
            break;
        case GeomAbs_Sphere:
            thin = std::min(thin, kind.Sphere().Radius() * std::cos(v));
            break;
        case GeomAbs_Torus:
            thin = std::min(thin, std::abs(kind.Torus().MajorRadius() + kind.Torus().MinorRadius() * std::cos(v)));
            break;
        default:
            break;
        }
    }
    if (roundU && !(thin > Precision::Confusion())) {
        return false;
    }
    double marginU = roundU ? margin / thin : margin;
    double marginV = margin;
    if (type == GeomAbs_Sphere) {
        marginV = margin / kind.Sphere().Radius();
    } else if (type == GeomAbs_Torus) {
        marginV = margin / kind.Torus().MinorRadius();
    }
    // (never all the way round: a patch that closes on itself has a seam in
    // what it is to cut)
    const double most = 1.8 * M_PI;
    if (roundU) {
        marginU = std::min(marginU, 0.5 * (most - (u1 - u0)));
    }
    if (roundV) {
        marginV = std::min(marginV, 0.5 * (most - (v1 - v0)));
    }
    if (!(marginU > 0.0 && marginV > 0.0)) {
        return false;
    }
    u0 -= marginU;
    u1 += marginU;
    v0 -= marginV;
    v1 += marginV;
    if (type == GeomAbs_Sphere) {
        // (short of the poles)
        v0 = std::max(v0, -0.5 * M_PI + 1e-3);
        v1 = std::min(v1, 0.5 * M_PI - 1e-3);
    } else if (type == GeomAbs_Cone) {
        // (short of the apex, on the side of it the face is)
        const double slope = std::sin(kind.Cone().SemiAngle());
        const double apex = -kind.Cone().RefRadius() / slope;
        const double near = 1e-3 * margin;
        if (firstV > apex) {
            v0 = std::max(v0, apex + near);
        } else {
            v1 = std::min(v1, apex - near);
        }
    }
    if (!(v1 > v0)) {
        return false;
    }
    BRepBuilderAPI_MakeFace make;
    switch (type) {
    case GeomAbs_Cylinder:
        make = BRepBuilderAPI_MakeFace(kind.Cylinder(), u0, u1, v0, v1);
        break;
    case GeomAbs_Cone:
        make = BRepBuilderAPI_MakeFace(kind.Cone(), u0, u1, v0, v1);
        break;
    case GeomAbs_Sphere:
        make = BRepBuilderAPI_MakeFace(kind.Sphere(), u0, u1, v0, v1);
        break;
    case GeomAbs_Torus:
        make = BRepBuilderAPI_MakeFace(kind.Torus(), u0, u1, v0, v1);
        break;
    default:
        make = BRepBuilderAPI_MakeFace(kind.Plane(), u0, u1, v0, v1);
        break;
    }
    if (!make.IsDone()) {
        return false;
    }
    out = make.Face();
    return true;
}

// ------------------------------------------------------------ the regions

// Why a try did not build: `open` where a round's region was not closed off
// from the body (another try, with more faces run on, may close it).
struct NotClosed {};

// A run-on of a round along an arc on a torus of its own, turned so that its
// patch is far from the seam. Before the edge's start the patch
// is at angles below nought, which the cutting brings round by a turn for some
// of its bounds and not for others: its face then holds all of the torus but
// itself. Said a turn further on it would share with the round itself an edge
// that is at nought on the one and at a whole turn on the other, and an edge has
// one place on a surface.
TopoDS_Face clearOfSeam(const TopoDS_Face& runOn)
{
    const occ::handle<Geom_ToroidalSurface> surface =
        occ::down_cast<Geom_ToroidalSurface>(BRep_Tool::Surface(runOn));
    if (surface.IsNull()) {
        return runOn;
    }
    double u0, u1, v0, v1;
    BRepTools::UVBounds(runOn, u0, u1, v0, v1);
    const double from = 1.0;
    gp_Torus turned = surface->Torus();
    turned.Rotate(turned.Axis(), (turned.Position().Direct() ? 1.0 : -1.0) * (u0 - from));
    return patch(new Geom_ToroidalSurface(turned), from, from + (u1 - u0), v0, v1);
}

// One try: the body, the sheets and the caps cut by one another, the regions
// kept, what bounds them made one solid, faces of one surface that the cutting
// parted made one again, and what became of the base's shapes.
Blended arrange(
    const TopoDS_Shape& base,
    const TopoDS_Solid& solid,
    const std::vector<Roller>& rollers,
    const std::vector<Sheet>& sheets,
    const Joined& joined,
    const std::vector<Cap>& caps,
    const CancelFlag& cancel
)
{
    Roles roles;
    for (size_t k = 0; k < sheets.size(); ++k) {
        const Roller& R = rollers[static_cast<size_t>(sheets[k].roller)];
        Role role;
        role.sheet = true;
        role.roller = sheets[k].tag;
        for (const TopoDS_Face& piece : sheets[k].own()) {
            roles.Bind(piece, role);
        }
        for (const TopoDS_Face& more : sheets[k].extensions) {
            roles.Bind(more, role);
        }
        std::vector<TopoDS_Face> rolledOn = sheets[k].touches;
        if (!sheets[k].ball) {
            rolledOn = {R.s[0].face, R.s[1].face};
        }
        for (const TopoDS_Face& face : rolledOn) {
            Role* support = roles.ChangeSeek(face);
            if (support == nullptr) {
                roles.Bind(face, Role());
                support = roles.ChangeSeek(face);
            }
            support->rolls.push_back(sheets[k].tag);
        }
    }
    NCollection_List<TopoDS_Shape> arguments;
    arguments.Append(solid);
    for (const Sheet& sheet : sheets) {
        for (const TopoDS_Face& piece : sheet.own()) {
            arguments.Append(piece);
        }
        for (const TopoDS_Face& more : sheet.extensions) {
            arguments.Append(more);
        }
    }
    for (const Cap& cap : caps) {
        arguments.Append(cap.face);
    }
    BlendFiller filler(roles, joined);
    filler.SetArguments(arguments);
    filler.SetNonDestructive(true);
    filler.SetRunParallel(false);
    // Pairs are told apart by boxes turned to what they hold as well as by
    // boxes square to the axes: the same pairs cross either way, and sheets
    // and their mitres are long and thin and lie askew, so boxes square to the
    // axes overlap where nothing meets (a prism of hundreds of sides, each
    // round's box over its neighbours'). No fuzzy value: what one settles (a
    // mitre's end beside a corner) is said at the corner itself, above, and
    // one as large as the engine's booleans' (ten times the body's size times
    // OCCT's confusion) holds every round within it of its neighbours' and
    // takes the cut minutes where it took seconds.
    filler.SetUseOBB(true);
    occ::handle<Progress> cutting = new Progress(cancel);
    filler.Perform(cutting->Start());
    stopIfCancelled(cancel);
    if (filler.HasErrors()) {
        refuse("blend: the sheets could not be intersected with the body");
    }
    if (logging()) {
        // what the cut found: the pairs of faces that cross, their curves and
        // the curves' pieces, the shortest and the longest
        BOPDS_DS& ds = *filler.PDS();
        const NCollection_DynamicArray<BOPDS_InterfFF>& crossed = ds.InterfFF();
        int curves = 0;
        int pieces = 0;
        int points = 0;
        double shortest = std::numeric_limits<double>::infinity();
        double longest = 0.0;
        for (int i = 0; i < crossed.Length(); ++i) {
            const NCollection_DynamicArray<BOPDS_Curve>& lines = crossed(i).Curves();
            points += crossed(i).Points().Length();
            for (int j = 0; j < lines.Length(); ++j) {
                ++curves;
                for (const occ::handle<BOPDS_PaveBlock>& block : lines(j).PaveBlocks()) {
                    ++pieces;
                    if (block->HasEdge()) {
                        GProp_GProps length;
                        BRepGProp::LinearProperties(ds.Shape(block->Edge()), length);
                        shortest = std::min(shortest, length.Mass());
                        longest = std::max(longest, length.Mass());
                    }
                }
            }
        }
        BLOG(
            "the cut: %d pair(s) of faces cross in %d curve(s), %d piece(s) from %.3e to %.3e long, and %d point(s)",
            crossed.Length(), curves, pieces, pieces > 0 ? shortest : 0.0, longest, points
        );
    }
    BOPAlgo_MakerVolume volumes;
    volumes.SetArguments(arguments);
    volumes.SetIntersect(true);
    volumes.SetAvoidInternalShapes(true);
    volumes.SetRunParallel(false);
    occ::handle<Progress> making = new Progress(cancel);
    volumes.PerformWithFiller(filler, making->Start());
    stopIfCancelled(cancel);
    if (volumes.HasErrors() || volumes.Shape().IsNull()) {
        refuse("blend: the regions the sheets bound could not be made");
    }
    std::vector<TopoDS_Shape> cells;
    for (TopExp_Explorer x(volumes.Shape(), TopAbs_SOLID); x.More(); x.Next()) {
        cells.push_back(x.Current());
    }
    if (cells.empty()) {
        refuse("blend: the sheets bound no region");
    }
    auto imagesOf = [&](const TopoDS_Shape& s) {
        std::vector<TopoDS_Shape> out;
        for (const TopoDS_Shape& m : volumes.Modified(s)) {
            out.push_back(m);
        }
        if (out.empty() && !volumes.IsDeleted(s)) {
            out.push_back(s);
        }
        return out;
    };

    // what is left of each sheet's own patch, by the sheet
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> pieceOf;
    for (size_t k = 0; k < sheets.size(); ++k) {
        for (const TopoDS_Face& part : sheets[k].own()) {
            if (logging() && std::strcmp(std::getenv("CAD_BLEND_LOG"), "2") == 0) {
                GProp_GProps area;
                BRepGProp::SurfaceProperties(part, area);
                BLOG(
                    "  sheet %zu's patch: area %.4f about (%.2f %.2f %.2f), %zu piece(s) of it in the regions",
                    k, area.Mass(), area.CentreOfMass().X(), area.CentreOfMass().Y(), area.CentreOfMass().Z(),
                    imagesOf(part).size()
                );
            }
            for (const TopoDS_Shape& piece : imagesOf(part)) {
                if (logging() && std::strcmp(std::getenv("CAD_BLEND_LOG"), "2") == 0) {
                    GProp_GProps area;
                    BRepGProp::SurfaceProperties(piece, area);
                    BLOG(
                        "    a piece: area %.4f about (%.2f %.2f %.2f)%s",
                        area.Mass(), area.CentreOfMass().X(), area.CentreOfMass().Y(), area.CentreOfMass().Z(),
                        piece.IsSame(part) ? ", the patch itself" : ""
                    );
                }
                pieceOf.Bind(piece, static_cast<int>(k));
            }
        }
    }

    // each region: in the body or out of it, and whether a sheet has it on
    // its edge's side (taken away under a convex edge, added over a concave)
    BRepClass3d_SolidClassifier inBody(solid);
    std::vector<bool> kept(cells.size(), false);
    std::vector<bool> rounded(sheets.size(), false);
    GProp_GProps whole;
    BRepGProp::VolumeProperties(solid, whole);
    for (size_t c = 0; c < cells.size(); ++c) {
        stopIfCancelled(cancel);
        GProp_GProps size;
        BRepGProp::VolumeProperties(cells[c], size);
        gp_Pnt inside;
        if (!pointInside(cells[c], inside)) {
            if (std::abs(size.Mass()) > 1e-9 * std::abs(whole.Mass())) {
                refuse("blend: a region without a point inside it");
            }
            BLOG("region %zu: no volume, dropped", c);
            continue;
        }
        inBody.Perform(inside, 1e-9);
        const bool body = inBody.State() == TopAbs_IN;
        int take = 0;
        int add = 0;
        for (TopExp_Explorer fx(cells[c], TopAbs_FACE); fx.More(); fx.Next()) {
            const TopoDS_Face& f = TopoDS::Face(fx.Current());
            const int* which = pieceOf.Seek(f);
            if (which == nullptr) {
                continue;
            }
            const Sheet& sheet = sheets[static_cast<size_t>(*which)];
            gp_Pnt p;
            double u, v;
            if (!BRepClass3d_SolidExplorer::FindAPointInTheFace(f, p, u, v)) {
                continue;
            }
            gp_Pnt at;
            gp_Vec su, sv;
            BRepAdaptor_Surface(f, false).D1(u, v, at, su, sv);
            gp_Vec n = su.Crossed(sv);
            if (f.Orientation() == TopAbs_REVERSED) {
                n.Reverse();
            }
            // out of the region through the sheet is towards the ball's
            // centre: the region lies on the edge's side
            if (n.Dot(gp_Vec(at, sheet.centreNear(at))) > 0.0) {
                (rollers[static_cast<size_t>(sheet.roller)].convex ? take : add) += 1;
                rounded[static_cast<size_t>(*which)] = true;
            }
        }
        kept[c] = body ? take == 0 : add > 0;
        if (logging()) {
            int faces = 0;
            int ofSheets = 0;
            for (TopExp_Explorer fx(cells[c], TopAbs_FACE); fx.More(); fx.Next()) {
                ++faces;
                ofSheets += pieceOf.IsBound(fx.Current()) ? 1 : 0;
            }
            if (std::strcmp(std::getenv("CAD_BLEND_LOG"), "2") == 0) {
                for (TopExp_Explorer fx(cells[c], TopAbs_FACE); fx.More(); fx.Next()) {
                    GProp_GProps area;
                    BRepGProp::SurfaceProperties(fx.Current(), area);
                    int edges = 0;
                    for (TopExp_Explorer ex(fx.Current(), TopAbs_EDGE); ex.More(); ex.Next()) {
                        ++edges;
                    }
                    BLOG(
                        "  region %zu face: surface kind %d, area %.4f about (%.2f %.2f %.2f), %d edges%s",
                        c, static_cast<int>(BRepAdaptor_Surface(TopoDS::Face(fx.Current()), false).GetType()),
                        area.Mass(), area.CentreOfMass().X(), area.CentreOfMass().Y(), area.CentreOfMass().Z(), edges,
                        pieceOf.IsBound(fx.Current()) ? ", of a sheet" : ""
                    );
                }
            }
            const gp_Pnt g = size.CentreOfMass();
            BLOG(
                "region %zu: volume %.6f about (%.2f %.2f %.2f), %d faces (%d of sheets), %s the body, take %d add %d: %s",
                c, size.Mass(), g.X(), g.Y(), g.Z(), faces, ofSheets, body ? "in" : "out of", take, add,
                kept[c] ? "kept" : "dropped"
            );
        }
        if (body && take > 0 && size.Mass() > 0.5 * whole.Mass()) {
            throw NotClosed();
        }
    }
    for (size_t k = 0; k < sheets.size(); ++k) {
        if (!rounded[k]) {
            throw NotClosed();
        }
    }

    // the faces between what is kept and what is not
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> uses;
    for (size_t c = 0; c < cells.size(); ++c) {
        if (!kept[c]) {
            continue;
        }
        for (TopExp_Explorer fx(cells[c], TopAbs_FACE); fx.More(); fx.Next()) {
            if (int* n = uses.ChangeSeek(fx.Current())) {
                ++*n;
            } else {
                uses.Bind(fx.Current(), 1);
            }
        }
    }
    BRep_Builder build;
    TopoDS_Compound skin;
    build.MakeCompound(skin);
    int skinFaces = 0;
    for (size_t c = 0; c < cells.size(); ++c) {
        if (!kept[c]) {
            continue;
        }
        for (TopExp_Explorer fx(cells[c], TopAbs_FACE); fx.More(); fx.Next()) {
            if (uses.Find(fx.Current()) == 1) {
                build.Add(skin, fx.Current());
                ++skinFaces;
            }
        }
    }
    if (skinFaces == 0) {
        refuse("blend: nothing is left of the body");
    }
    NCollection_List<TopoDS_Shape> blocks;
    BOPTools_AlgoTools::MakeConnexityBlocks(skin, TopAbs_EDGE, TopAbs_FACE, blocks);
    TopoDS_Solid cut;
    build.MakeSolid(cut);
    int outer = 0;
    for (const TopoDS_Shape& block : blocks) {
        TopoDS_Shell shell;
        build.MakeShell(shell);
        for (TopExp_Explorer fx(block, TopAbs_FACE); fx.More(); fx.Next()) {
            build.Add(shell, fx.Current());
        }
        shell.Closed(BRep_Tool::IsClosed(shell));
        if (!shell.Closed()) {
            refuse("blend: what is left of the body is not closed");
        }
        TopoDS_Solid alone;
        build.MakeSolid(alone);
        build.Add(alone, shell);
        GProp_GProps g;
        BRepGProp::VolumeProperties(alone, g);
        if (g.Mass() > 0.0) {
            ++outer;
        }
        build.Add(cut, shell);
    }
    if (outer != 1) {
        refuse("blend: it leaves the body in pieces");
    }

    // whose each face of it is: a face of the base (what is left of it, or
    // its run-on), or a sheet (its patch or its run-on)
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> owner;
    ShapeMap baseFaces;
    TopExp::MapShapes(base, TopAbs_FACE, baseFaces);
    // an edge that stops inside a face (a run-on's or a cap's edge lying on
    // it, ending where the run-on does) is left in the face cut for it as an
    // edge with the face on both its sides: taken out (never of a face the
    // base has, which is the base's own)
    bool stray = false;
    for (TopExp_Explorer fx(cut, TopAbs_FACE); fx.More(); fx.Next()) {
        if (baseFaces.Contains(fx.Current())) {
            continue;
        }
        bool inner = false;
        for (TopExp_Explorer ex(fx.Current(), TopAbs_EDGE); ex.More() && !inner; ex.Next()) {
            inner = ex.Current().Orientation() == TopAbs_INTERNAL;
        }
        if (inner) {
            TopoDS_Shape face = fx.Current();
            BRepTools::RemoveInternals(face, Standard_True);
            stray = true;
        }
    }
    for (int i = 1; i <= baseFaces.Extent(); ++i) {
        for (const TopoDS_Shape& m : imagesOf(baseFaces(i))) {
            owner.Bind(m, i);
        }
    }
    for (const Cap& cap : caps) {
        const int of = baseFaces.FindIndex(cap.of);
        for (const TopoDS_Shape& m : imagesOf(cap.face)) {
            // (a piece of the run-on that lies on the face itself is the face's)
            if (!owner.IsBound(m)) {
                owner.Bind(m, of);
            }
        }
    }
    for (size_t k = 0; k < sheets.size(); ++k) {
        // (the pieces of a ring's sheet each their own: made one, they would
        // be a face closed round a surface that is not)
        const int of = -1 - 64 * static_cast<int>(k);
        int further = 0;
        for (const TopoDS_Face& part : sheets[k].own()) {
            for (const TopoDS_Shape& m : imagesOf(part)) {
                owner.Bind(m, of - further);
            }
            ++further;
        }
        for (const TopoDS_Face& more : sheets[k].extensions) {
            for (const TopoDS_Shape& m : imagesOf(more)) {
                owner.Bind(m, of);
            }
        }
    }

    // faces of one owner that the cutting parted, made one again: every edge
    // between faces of two owners is kept, and every vertex of the base
    ShapeMap baseVertices;
    TopExp::MapShapes(base, TopAbs_VERTEX, baseVertices);
    AncestorMap around;
    TopExp::MapShapesAndAncestors(cut, TopAbs_EDGE, TopAbs_FACE, around);
    NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> keep;
    bool parted = stray;
    for (int i = 1; i <= around.Extent(); ++i) {
        const NCollection_List<TopoDS_Shape>& two = around(i);
        bool same = false;
        if (two.Extent() == 2 && !two.First().IsSame(two.Last())) {
            const int* a = owner.Seek(two.First());
            const int* b = owner.Seek(two.Last());
            same = a != nullptr && b != nullptr && *a == *b;
        }
        if (same) {
            parted = true;
        } else {
            keep.Add(around.FindKey(i));
        }
    }
    TopoDS_Shape result = cut;
    occ::handle<BRepTools_History> merged;
    if (parted) {
        for (TopExp_Explorer vx(cut, TopAbs_VERTEX); vx.More(); vx.Next()) {
            bool ofBase = baseVertices.Contains(vx.Current());
            for (int i = 1; !ofBase && i <= baseVertices.Extent(); ++i) {
                for (const TopoDS_Shape& m : volumes.Modified(baseVertices(i))) {
                    ofBase = ofBase || m.IsSame(vx.Current());
                }
            }
            if (ofBase) {
                keep.Add(vx.Current());
            }
        }
        ShapeUpgrade_UnifySameDomain unify(cut, Standard_True, Standard_True, Standard_False);
        unify.KeepShapes(keep);
        unify.Build();
        result = unify.Shape();
        merged = unify.History();
    }
    if (result.IsNull() || !BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid()) {
        if (logging() && !result.IsNull()) {
            BRepCheck_Analyzer check(result, Standard_True, Standard_True);
            int said = 0;
            for (const TopAbs_ShapeEnum kind : {TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX}) {
                for (TopExp_Explorer x(result, kind); x.More() && said < 6; x.Next()) {
                    if (!check.IsValid(x.Current())) {
                        const occ::handle<BRepCheck_Result>& r = check.Result(x.Current());
                        const int status = r.IsNull() || r->Status().IsEmpty() ? -1 : static_cast<int>(r->Status().First());
                        BLOG("not valid: a %s, status %d", kind == TopAbs_FACE ? "face" : kind == TopAbs_EDGE ? "edge" : "vertex", status);
                        ++said;
                    }
                }
            }
        }
        refuse("blend: what it built is not a valid solid");
    }

    // what became of the base's faces, edges and vertices
    auto after = [&](const TopoDS_Shape& s) {
        std::vector<TopoDS_Shape> out;
        if (merged.IsNull()) {
            out.push_back(s);
            return out;
        }
        for (const TopoDS_Shape& m : merged->Modified(s)) {
            out.push_back(m);
        }
        if (out.empty() && !merged->IsRemoved(s)) {
            out.push_back(s);
        }
        return out;
    };
    Blended out;
    out.history = new BRepTools_History;
    ShapeMap made;
    TopExp::MapShapes(result, TopAbs_VERTEX, made);
    TopExp::MapShapes(result, TopAbs_EDGE, made);
    TopExp::MapShapes(result, TopAbs_FACE, made);
    // the faces of the result that come of something: a face of the base, or
    // an edge rounded
    NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> accounted;
    for (const TopAbs_ShapeEnum kind : {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE}) {
        ShapeMap of;
        TopExp::MapShapes(base, kind, of);
        for (int i = 1; i <= of.Extent(); ++i) {
            const TopoDS_Shape& s = of(i);
            if (made.Contains(s)) {
                accounted.Add(s);
                continue;
            }
            // (each once: a face a run-on's bound cut in two, its pieces made
            // one again, became one face, and said twice is named as a piece
            // of a split face, by an id the next radius does not give it:
            // what a later feature holds of it is then lost)
            NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> became;
            for (const TopoDS_Shape& m : imagesOf(s)) {
                for (const TopoDS_Shape& last : after(m)) {
                    if (made.Contains(last) && became.Add(last)) {
                        out.history->AddModified(s, last);
                        accounted.Add(last);
                    }
                }
            }
            if (became.IsEmpty()) {
                out.history->Remove(s);
            }
        }
    }
    int own = 0;
    for (size_t k = 0; k < sheets.size(); ++k) {
        const TopoDS_Shape& edge = sheets[k].from;
        std::vector<TopoDS_Shape> pieces;
        for (const TopoDS_Face& part : sheets[k].own()) {
            for (const TopoDS_Shape& piece : imagesOf(part)) {
                pieces.push_back(piece);
            }
        }
        for (const TopoDS_Face& more : sheets[k].extensions) {
            for (const TopoDS_Shape& piece : imagesOf(more)) {
                pieces.push_back(piece);
            }
        }
        NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> became;
        for (const TopoDS_Shape& piece : pieces) {
            for (const TopoDS_Shape& last : after(piece)) {
                if (made.Contains(last) && became.Add(last)) {
                    out.history->AddGenerated(edge, last);
                    accounted.Add(last);
                    ++own;
                }
            }
        }
        // a ring made in pieces: which is its first and which its last
        // (`Blended::ends`; a face that came of both is neither)
        const std::vector<TopoDS_Face> parts = sheets[k].own();
        if (parts.size() > 1) {
            for (int end = 1; end <= 2; ++end) {
                for (const TopoDS_Shape& piece : imagesOf(end == 1 ? parts.front() : parts.back())) {
                    for (const TopoDS_Shape& last : after(piece)) {
                        if (!made.Contains(last)) {
                            continue;
                        }
                        if (const int* said = out.ends.Seek(last)) {
                            if (*said != end) {
                                out.ends.ChangeFind(last) = 0;
                            }
                        } else {
                            out.ends.Bind(last, end);
                        }
                    }
                }
            }
        }
    }
    if (own == 0) {
        refuse("blend: nothing of the rounds is left on the body");
    }
    // no edge it rolled along is left on the body: one still there, whole or
    // in part, is a round whose region the sheets did not close off (its
    // sheet reaches no mitre at one end, say, and hangs there), which the
    // next try's run-ons may. A sliver of a region at a corner, bounded by a
    // piece of the round's sheet, is not its round, though the regions above
    // count the sheet as having one
    for (const Roller& R : rollers) {
        for (const TopoDS_Shape& m : imagesOf(R.edge)) {
            for (const TopoDS_Shape& last : after(m)) {
                if (made.Contains(last)) {
                    BLOG("an edge it rolled along is still on the body: its round's region is not closed off");
                    throw NotClosed();
                }
            }
        }
    }
    // a face run on to close a round's region is part of the face it runs on
    // from, joined to it; one left a face of its own closes the region away
    // from its face, across a corner that wants a round of its own
    for (TopExp_Explorer fx(result, TopAbs_FACE); fx.More(); fx.Next()) {
        if (!accounted.Contains(fx.Current())) {
            refuse("blend: a face run on to close a round's region does not join the face it runs on from");
        }
    }
    if (base.ShapeType() == TopAbs_SOLID) {
        out.shape = result;
    } else {
        TopoDS_Compound wrapped;
        build.MakeCompound(wrapped);
        build.Add(wrapped, result);
        out.shape = wrapped;
    }
    BLOG("built: %d faces before any were made one again, %d cap(s)", skinFaces, static_cast<int>(caps.size()));
    if (logging()) {
        // edges too short to draw, and the loosest edge and vertex: what a
        // mesh of the result stumbles on
        ShapeMap all;
        TopExp::MapShapes(result, TopAbs_EDGE, all);
        int tiny = 0;
        double loosest = 0.0;
        for (int i = 1; i <= all.Extent(); ++i) {
            const TopoDS_Edge& e = TopoDS::Edge(all(i));
            loosest = std::max(loosest, BRep_Tool::Tolerance(e));
            if (BRep_Tool::Degenerated(e)) {
                continue;
            }
            GProp_GProps length;
            BRepGProp::LinearProperties(e, length);
            if (length.Mass() < 1e-3) {
                const gp_Pnt at = length.CentreOfMass();
                if (++tiny <= 12) {
                    BLOG("  an edge %.3e long about (%.4f %.4f %.4f), tolerance %.2e", length.Mass(), at.X(), at.Y(), at.Z(), BRep_Tool::Tolerance(e));
                }
            }
        }
        BLOG("  %d edge(s) under a thousandth long of %d, the loosest edge %.2e", tiny, all.Extent(), loosest);
        if (std::strcmp(std::getenv("CAD_BLEND_LOG"), "2") == 0) {
            // every face that is not the base's as it was: its size, where, how many edges
            for (TopExp_Explorer fx(result, TopAbs_FACE); fx.More(); fx.Next()) {
                if (baseFaces.Contains(fx.Current())) {
                    continue;
                }
                GProp_GProps area;
                BRepGProp::SurfaceProperties(fx.Current(), area);
                ShapeMap bounds;
                TopExp::MapShapes(fx.Current(), TopAbs_EDGE, bounds);
                const gp_Pnt at = area.CentreOfMass();
                BLOG(
                    "  a face of area %.4e about (%.3f %.3f %.3f), %d edge(s), a %s",
                    area.Mass(), at.X(), at.Y(), at.Z(), bounds.Extent(),
                    BRepAdaptor_Surface(TopoDS::Face(fx.Current()), Standard_False).GetType() == GeomAbs_Plane ? "plane" : "curved surface"
                );
            }
        }
    }
    return out;
}

}  // namespace

Blended blend_edges(
    const TopoDS_Shape& base, const std::vector<BlendEdge>& edges, const CancelFlag& cancel, bool further
)
{
    stopIfCancelled(cancel);
    if (edges.empty()) {
        refuse("blend: no edges");
    }
    const TopoDS_Solid solid = solidOf(base);
    AncestorMap facesOf;
    TopExp::MapShapesAndAncestors(solid, TopAbs_EDGE, TopAbs_FACE, facesOf);

    // 1. each edge's ball
    const occ::handle<IntTools_Context> faces = new IntTools_Context;
    std::vector<Roller> rollers;
    rollers.reserve(edges.size());
    // (each asked edge's roller in its pieces, or why it would not roll)
    struct Asked {
        Roller whole;
        std::vector<Roller> pieces;
        std::string stuck;
    };
    std::vector<Asked> asked;
    asked.reserve(edges.size());
    for (const BlendEdge& given : edges) {
        Roller R;
        R.edge = given.edge;
        R.r = given.radius;
        if (!(R.r > 0.0) || BRep_Tool::Degenerated(R.edge)) {
            refuse("blend: an edge without a radius or without length");
        }
        const int at = facesOf.FindIndex(R.edge);
        if (at == 0 || facesOf(at).Extent() != 2) {
            refuse("blend: an edge that is not between two faces");
        }
        const TopoDS_Face f[2] = {TopoDS::Face(facesOf(at).First()), TopoDS::Face(facesOf(at).Last())};
        if (f[0].IsSame(f[1])) {
            refuse("blend: an edge both of whose sides are one face (a seam)");
        }
        R.curve.Initialize(R.edge);
        R.a = R.curve.FirstParameter();
        R.b = R.curve.LastParameter();
        R.closed = BRep_Tool::IsClosed(R.edge) || R.curve.Value(R.a).Distance(R.curve.Value(R.b)) < 1e-7;
        for (int i = 0; i < 2; ++i) {
            Support& s = R.s[i];
            s.face = f[i];
            s.surface = BRep_Tool::Surface(f[i]);
            double a, b;
            s.pcurve = BRep_Tool::CurveOnSurface(R.edge, f[i], a, b);
            const int side = sideOf(R.edge, f[i]);
            if (s.surface.IsNull() || s.pcurve.IsNull() || side == 0) {
                refuse("blend: an edge without its curves on its faces");
            }
            s.sphere = GeomAdaptor_Surface(s.surface).GetType() == GeomAbs_Sphere;
            s.sign = f[i].Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
            s.into = side;
        }
        int convex = 0;
        for (int k = 1; k <= 3; ++k) {
            const int here = convexityAt(R, R.a + (R.b - R.a) * k / 4.0);
            if (here == 0 || (convex != 0 && here != convex)) {
                refuse("blend: an edge that is smooth, or convex in one part and concave in another");
            }
            convex = here;
        }
        R.convex = convex > 0;
        R.sigma = R.convex ? -1.0 : 1.0;
        Asked one;
        one.whole = R;
        try {
            one.pieces = carriedOn(R, facesOf, faces);
        }
        catch (const Standard_Failure& why) {
            one.stuck = why.what() != nullptr ? why.what() : "blend: an edge's ball could not be rolled";
        }
        asked.push_back(std::move(one));
    }
    stopIfCancelled(cancel);

    // Edges that run on from one another smoothly (a contour's) share the
    // ball where they meet. An edge is rolled from its own start with nothing
    // to say which of the equations' answers is its ball, and between tightly
    // curved faces (the seam of two earlier rounds) it can settle on another,
    // or on none: so an edge that did not roll, or whose ball where it meets
    // the edge before it is not that edge's, is rolled again from that edge's
    // ball, and kept where its ball there is then the same. Where it still
    // cannot roll, the ball may be one that stays where it is (`stillBall`).
    auto sameBall = [](const Roller& a, const Section& sa, const Roller& b, const Section& sb) {
        const double near = 1e-6 * std::max(1.0, a.r);
        if (std::abs(a.r - b.r) > 1e-12 || a.convex != b.convex || sa.c.Distance(sb.c) > near) {
            return false;
        }
        return (sa.p[0].Distance(sb.p[0]) < near && sa.p[1].Distance(sb.p[1]) < near)
               || (sa.p[0].Distance(sb.p[1]) < near && sa.p[1].Distance(sb.p[0]) < near);
    };
    // the ball at an end of an asked edge: where its first piece starts, or
    // its last ends (which is not always at the edge's own end: `feetOf`),
    // unless its round runs out there
    auto endOf = [](const std::vector<Roller>& pieces, int e) -> const Section* {
        const Roller* at = nullptr;
        for (const Roller& piece : pieces) {
            if (at == nullptr || (e == 0 ? piece.a < at->a : piece.b > at->b)) {
                at = &piece;
            }
        }
        if (at == nullptr || at->pointed[e]) {
            return nullptr;
        }
        return e == 0 ? &at->sections.front() : &at->sections.back();
    };
    // whether edge `i`'s end `e` is where edge `j`'s end `f` is, the two
    // running on smoothly
    auto carries = [&](size_t i, int e, size_t j, int f) {
        const Roller& A = asked[i].whole;
        const Roller& B = asked[j].whole;
        if (A.closed || B.closed || std::abs(A.r - B.r) > 1e-12 || A.convex != B.convex) {
            return false;
        }
        gp_Pnt pa, pb;
        gp_Vec da, db;
        A.curve.D1(e == 0 ? A.a : A.b, pa, da);
        B.curve.D1(f == 0 ? B.a : B.b, pb, db);
        if (pa.Distance(pb) > 1e-6 * std::max(1.0, A.r) || !(da.Magnitude() > 1e-12) || !(db.Magnitude() > 1e-12)) {
            return false;
        }
        return std::abs(da.Normalized().Dot(db.Normalized())) > 1.0 - 1e-4;
    };
    // edge `i` rolled from the ball `joint` at its end `e` (edge `N`'s
    // there): true, and kept, where it rolls or stays still and its ball
    // there is that one
    auto rollFrom = [&](size_t i, int e, const Roller& N, const Section& joint) {
        Roller R = asked[i].whole;
        // which of the ball's contacts is on which of this edge's faces
        double uv[2][2][2] = {};
        double far[2][2];
        for (int q = 0; q < 2; ++q) {
            for (int s = 0; s < 2; ++s) {
                GeomAPI_ProjectPointOnSurf onto(joint.p[q], R.s[s].surface);
                far[q][s] = std::numeric_limits<double>::infinity();
                if (onto.NbPoints() > 0) {
                    far[q][s] = onto.LowerDistance();
                    onto.LowerDistanceParameters(uv[q][s][0], uv[q][s][1]);
                }
            }
        }
        const bool straight = far[0][0] + far[1][1] <= far[0][1] + far[1][0];
        const int of[2] = {straight ? 0 : 1, straight ? 1 : 0};
        const double near = 1e-5 * std::max(1.0, R.r);
        if (!(far[of[0]][0] < near) || !(far[of[1]][1] < near)) {
            return false;
        }
        R.seeded = true;
        R.seedAtEnd = e == 1;
        for (int s = 0; s < 2; ++s) {
            R.seed[2 * s] = uv[of[s]][s][0];
            R.seed[2 * s + 1] = uv[of[s]][s][1];
        }
        // from each place along the edge that ball sits at, nearest the end
        // it is at first: the round is the one that rolls on from there
        std::vector<double> feet = feetOf(R, joint.c);
        if (e == 1) {
            std::reverse(feet.begin(), feet.end());
        }
        std::vector<Roller> pieces;
        const double span = std::max(1.0, std::abs(R.b - R.a));
        for (const double foot : feet) {
            Roller from = R;
            (e == 0 ? from.a : from.b) = foot;
            if (!(from.b - from.a > 1e-9 * span)) {
                continue;
            }
            try {
                pieces = carriedOn(from, facesOf, faces);
            }
            catch (const Standard_Failure&) {
                pieces.clear();
                continue;
            }
            const Section* now = endOf(pieces, e);
            if (now != nullptr && sameBall(R, *now, N, joint)) {
                break;
            }
            pieces.clear();
        }
        if (pieces.empty()) {
            Roller still = R;
            if (!stillBall(still, joint.c, e, faces)) {
                BLOG("  asked edge %zu did not roll from the ball before it, and its ball does not stay still", i);
                return false;
            }
            pieces.assign(1, still);
        }
        asked[i].pieces = std::move(pieces);
        asked[i].stuck.clear();
        return true;
    };
    for (size_t round = 0; round <= asked.size(); ++round) {
        bool changed = false;
        for (size_t i = 0; i < asked.size(); ++i) {
            for (int e = 0; e < 2; ++e) {
                for (size_t j = 0; j < asked.size(); ++j) {
                    for (int f = 0; f < 2 && j != i; ++f) {
                        if (!asked[j].stuck.empty() || !carries(i, e, j, f)) {
                            continue;
                        }
                        const Section* theirs = endOf(asked[j].pieces, f);
                        if (theirs == nullptr) {
                            continue;
                        }
                        // (its own ball there plainly another: balls that differ by
                        // what they were solved to are two ends, each run on,
                        // as they always were)
                        const Section* mine = asked[i].stuck.empty() ? endOf(asked[i].pieces, e) : nullptr;
                        if (mine != nullptr) {
                            const double apart = 1e-2 * asked[i].whole.r;
                            const bool straight = mine->p[0].Distance(theirs->p[0]) + mine->p[1].Distance(theirs->p[1])
                                                  <= mine->p[0].Distance(theirs->p[1]) + mine->p[1].Distance(theirs->p[0]);
                            const double contacts = straight
                                ? std::max(mine->p[0].Distance(theirs->p[0]), mine->p[1].Distance(theirs->p[1]))
                                : std::max(mine->p[0].Distance(theirs->p[1]), mine->p[1].Distance(theirs->p[0]));
                            if (mine->c.Distance(theirs->c) < apart && contacts < apart) {
                                continue;
                            }
                        }
                        const Section joint = *theirs;
                        if (rollFrom(i, e, asked[j].whole, joint)) {
                            BLOG("asked edge %zu rolled again from the ball asked edge %zu ends with", i, j);
                            changed = true;
                        }
                    }
                }
            }
        }
        stopIfCancelled(cancel);
        if (!changed) {
            break;
        }
    }
    for (Asked& one : asked) {
        if (!one.stuck.empty()) {
            refuse(one.stuck.c_str());
        }
        for (Roller& piece : one.pieces) {
            BLOG(
                "edge %zu: r %g %s %s, centre %.6f %.6f %.6f to %.6f %.6f %.6f%s",
                rollers.size(), piece.r, piece.convex ? "convex" : "concave", piece.closed ? "closed" : "open",
                piece.sections.front().c.X(), piece.sections.front().c.Y(), piece.sections.front().c.Z(),
                piece.sections.back().c.X(), piece.sections.back().c.Y(), piece.sections.back().c.Z(),
                piece.still                              ? " (a ball that stays where it is)"
                : piece.pointed[0] || piece.pointed[1] ? " (runs out to a point)"
                : piece.seeded                         ? " (a piece)"
                                                       : ""
            );
            if (logging() && std::strcmp(std::getenv("CAD_BLEND_LOG"), "2") == 0) {
                for (size_t j = 0; j < piece.sections.size(); j += 3) {
                    const Section& k = piece.sections[j];
                    BLOG(
                        "  t %.4f e (%.3f %.3f %.3f) c (%.3f %.3f %.3f) p0 (%.3f %.3f %.3f) p1 (%.3f %.3f %.3f) uv (%.3f %.3f) (%.3f %.3f)",
                        k.t, k.e.X(), k.e.Y(), k.e.Z(), k.c.X(), k.c.Y(), k.c.Z(), k.p[0].X(), k.p[0].Y(), k.p[0].Z(),
                        k.p[1].X(), k.p[1].Y(), k.p[1].Z(), k.x[0], k.x[1], k.x[2], k.x[3]
                    );
                }
            }
            rollers.push_back(std::move(piece));
        }
    }
    stopIfCancelled(cancel);

    // A round that runs out to a point does so on a face: the one its two
    // faces are both tangent to there (the top of a block whose top edges
    // were rounded first). The ball rolls on its two faces and knows nothing
    // of that one, and where it is more than twice as large as the rounds
    // whose seam it runs up, its arc rises through the face just before the
    // point: by a few ten-thousandths at first, which every check of the
    // result would pass. Looked at all along it, and ever nearer the point.
    {
        AncestorMap atVertex;
        for (const Roller& R : rollers) {
            for (int e = 0; e < 2; ++e) {
                if (!R.pointed[e] || R.still || R.sections.size() < 3) {
                    continue;
                }
                if (atVertex.IsEmpty()) {
                    TopExp::MapShapesAndAncestors(solid, TopAbs_VERTEX, TopAbs_FACE, atVertex);
                }
                const Section& tip = e == 0 ? R.sections.front() : R.sections.back();
                const Section& beside = e == 0 ? R.sections[1] : R.sections[R.sections.size() - 2];
                std::vector<Section> near = R.sections;
                near.push_back(beside);
                for (int k = 1; k <= 12; ++k) {
                    Section s;
                    double x[4] = {near.back().x[0], near.back().x[1], near.back().x[2], near.back().x[3]};
                    if (!solveSection(R, tip.t + (beside.t - tip.t) * std::pow(0.5, k), x, s)) {
                        break;
                    }
                    near.push_back(s);
                }
                TopoDS_Vertex v[2];
                TopExp::Vertices(R.edge, v[0], v[1]);
                for (const TopoDS_Vertex& one : v) {
                    // (the end of the edge the point is at, or all but at)
                    if (one.IsNull() || BRep_Tool::Pnt(one).Distance(tip.p[0]) > 1e-3 * std::max(1.0, R.r)) {
                        continue;
                    }
                    const int at = atVertex.FindIndex(one);
                    if (at == 0) {
                        continue;
                    }
                    for (const TopoDS_Shape& f : atVertex(at)) {
                        if (f.IsSame(R.s[0].face) || f.IsSame(R.s[1].face)) {
                            continue;
                        }
                        const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(TopoDS::Face(f));
                        if (surface.IsNull()) {
                            continue;
                        }
                        const double sign = f.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
                        for (const Section& s : near) {
                            const gp_Vec middle = gp_Vec(s.c, s.p[0]) + gp_Vec(s.c, s.p[1]);
                            if (!(middle.Magnitude() > 1e-9 * R.r)) {
                                continue;
                            }
                            const gp_Pnt m = s.c.Translated(middle.Normalized() * R.r);
                            GeomAPI_ProjectPointOnSurf onto(m, surface);
                            if (onto.NbPoints() < 1) {
                                continue;
                            }
                            double u, w;
                            onto.LowerDistanceParameters(u, w);
                            gp_Pnt foot;
                            gp_Vec su, sv;
                            surface->D1(u, w, foot, su, sv);
                            const gp_Vec n = su.Crossed(sv);
                            if (!(n.Magnitude() > 1e-14)) {
                                continue;
                            }
                            // (out of the body through the face, or into it for a round in a concave edge)
                            const double rise = gp_Vec(foot, m).Dot(n.Normalized()) * sign * (R.convex ? 1.0 : -1.0);
                            if (rise > 1e-6 * std::max(1.0, R.r)) {
                                BLOG("  a round's arc is %.3e through the face it runs out on", rise);
                                refuse("blend: a round that runs out on a face its ball would pass through is not built yet");
                            }
                        }
                    }
                }
            }
        }
    }
    stopIfCancelled(cancel);

    // A corner where three rounds meet, of one radius and all convex or all
    // concave: the ball that touches the corner's three faces is the corner
    // (as a ball rolled into it would come to rest), each round ends where its
    // own ball is that one, and the corner's face is the patch of the ball
    // between the three ends. Corners no one ball fits (radii that differ,
    // convex and concave together, more faces than a ball touches) want a
    // patch of another kind, which is not built yet: refused, since sheets
    // only cut by one another there would leave creases where a corner is
    // smooth.
    struct Corner {
        TopoDS_Vertex vertex;
        gp_Pnt centre;
        std::vector<std::pair<int, int>> ends;   // (roller, which end)
        std::vector<TopoDS_Face> faces;
    };
    std::vector<Corner> corners;
    {
        NCollection_IndexedDataMap<TopoDS_Shape, std::vector<std::pair<int, int>>, TopTools_ShapeMapHasher> meeting;
        for (size_t k = 0; k < rollers.size(); ++k) {
            const Roller& R = rollers[k];
            if (R.closed) {
                continue;
            }
            TopoDS_Vertex v[2];
            TopExp::Vertices(R.edge, v[0], v[1]);
            for (int e = 0; e < 2; ++e) {
                // (a piece of an edge's roller ends at a vertex only where it reaches the edge's end)
                const Section& s = e == 0 ? R.sections.front() : R.sections.back();
                for (int w = 0; w < 2; ++w) {
                    if (v[w].IsNull() || (w == 1 && v[1].IsSame(v[0]))
                        || BRep_Tool::Pnt(v[w]).Distance(s.e) > 1e-7) {
                        continue;
                    }
                    if (!meeting.Contains(v[w])) {
                        meeting.Add(v[w], {});
                    }
                    meeting.ChangeFromKey(v[w]).emplace_back(static_cast<int>(k), e);
                }
            }
        }
        AncestorMap facesAt;
        TopExp::MapShapesAndAncestors(solid, TopAbs_VERTEX, TopAbs_FACE, facesAt);
        for (int m = 1; m <= meeting.Extent(); ++m) {
            const std::vector<std::pair<int, int>>& ends = meeting(m);
            if (ends.size() < 3) {
                continue;
            }
            Corner corner;
            corner.vertex = TopoDS::Vertex(meeting.FindKey(m));
            corner.ends = ends;
            const Roller& first = rollers[static_cast<size_t>(ends.front().first)];
            std::vector<const Support*> supports;
            gp_XYZ mean(0.0, 0.0, 0.0);
            for (const auto& [k, e] : ends) {
                const Roller& R = rollers[static_cast<size_t>(k)];
                if (std::abs(R.r - first.r) > 1e-12 || R.convex != first.convex) {
                    refuse("blend: a corner where rounds of different radii, or convex and concave, meet is not built yet");
                }
                mean += (e == 0 ? R.sections.front() : R.sections.back()).c.XYZ();
                for (int i = 0; i < 2; ++i) {
                    bool have = false;
                    for (const Support* known : supports) {
                        have = have || known->face.IsSame(R.s[i].face);
                    }
                    if (!have) {
                        supports.push_back(&R.s[i]);
                    }
                }
            }
            // every face at the vertex is one a round rolls on: three of them
            NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> around;
            const int at = facesAt.FindIndex(corner.vertex);
            if (at > 0) {
                for (const TopoDS_Shape& f : facesAt(at)) {
                    around.Add(f);
                }
            }
            if (supports.size() != 3 || around.Extent() != 3) {
                refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
            }
            // the ball: its centre the radius off each of the three faces
            const double off = first.sigma * first.r;
            gp_Pnt centre(mean / static_cast<double>(ends.size()));
            bool sits = false;
            for (int it = 0; it < 40 && !sits; ++it) {
                gp_Vec normal[3];
                double gap[3];
                for (int i = 0; i < 3; ++i) {
                    GeomAPI_ProjectPointOnSurf onto(centre, supports[static_cast<size_t>(i)]->surface);
                    if (onto.NbPoints() < 1) {
                        refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
                    }
                    double u, v;
                    onto.LowerDistanceParameters(u, v);
                    gp_Pnt foot;
                    gp_Vec su, sv;
                    supports[static_cast<size_t>(i)]->surface->D1(u, v, foot, su, sv);
                    gp_Vec n = su.Crossed(sv);
                    if (!(n.Magnitude() > 1e-14)) {
                        refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
                    }
                    normal[i] = n.Normalized() * supports[static_cast<size_t>(i)]->sign;
                    gap[i] = gp_Vec(foot, centre).Dot(normal[i]) - off;
                }
                const double worst = std::max({std::abs(gap[0]), std::abs(gap[1]), std::abs(gap[2])});
                if (worst < 1e-11 * std::max(1.0, first.r)) {
                    sits = true;
                    // each contact on its face
                    for (int i = 0; i < 3; ++i) {
                        const gp_Pnt foot = centre.Translated(normal[i] * -off);
                        if (!faces->IsValidPointForFace(foot, supports[static_cast<size_t>(i)]->face, 1e-6 * std::max(1.0, first.r))) {
                            refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
                        }
                    }
                    break;
                }
                // the step that closes the three gaps, the normals taken as fixed
                const gp_Vec cross12 = normal[1].Crossed(normal[2]);
                const double det = normal[0].Dot(cross12);
                if (!(std::abs(det) > 1e-9)) {
                    refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
                }
                const gp_Vec step = (cross12 * -gap[0] + normal[2].Crossed(normal[0]) * -gap[1]
                                     + normal[0].Crossed(normal[1]) * -gap[2])
                                    / det;
                centre.Translate(step);
            }
            if (!sits) {
                refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
            }
            corner.centre = centre;
            for (const Support* support : supports) {
                corner.faces.push_back(support->face);
            }
            corners.push_back(corner);
        }
        // each round ends where its ball is the corner's: where the plane
        // square to its edge passes through the ball's centre
        for (size_t c = 0; c < corners.size(); ++c) {
            for (const auto& [k, e] : corners[c].ends) {
                Roller& R = rollers[static_cast<size_t>(k)];
                auto ahead = [&](double t) {
                    gp_Pnt at;
                    gp_Vec speed;
                    R.curve.D1(t, at, speed);
                    return gp_Vec(at, corners[c].centre).Dot(speed.Normalized());
                };
                const int n = static_cast<int>(R.sections.size());
                double lo = (e == 0 ? R.sections.front() : R.sections.back()).t;
                double hi = lo;
                const double at0 = ahead(lo);
                bool found = false;
                for (int j = 1; j < n && !found; ++j) {
                    hi = R.sections[static_cast<size_t>(e == 0 ? j : n - 1 - j)].t;
                    found = (ahead(hi) > 0.0) != (at0 > 0.0);
                    if (!found) {
                        lo = hi;
                    }
                }
                if (!found) {
                    refuse("blend: an edge between two corners is shorter than the rounds meeting at them are wide");
                }
                for (int it = 0; it < 60; ++it) {
                    const double mid = 0.5 * (lo + hi);
                    ((ahead(mid) > 0.0) == (at0 > 0.0) ? lo : hi) = mid;
                }
                (e == 0 ? R.a : R.b) = 0.5 * (lo + hi);
                if (!(R.b - R.a > 1e-7 * std::max(1.0, std::abs(R.curve.LastParameter() - R.curve.FirstParameter())))) {
                    refuse("blend: an edge between two corners is shorter than the rounds meeting at them are wide");
                }
                // (no end of its own there: nothing to run on, nothing to cap)
                R.next[e] = k;
            }
        }
        for (size_t c = 0; c < corners.size(); ++c) {
            for (const auto& [k, e] : corners[c].ends) {
                Roller& R = rollers[static_cast<size_t>(k)];
                roll(R, 24);
                const Section& s = e == 0 ? R.sections.front() : R.sections.back();
                if (s.c.Distance(corners[c].centre) > 1e-6 * std::max(1.0, R.r)) {
                    refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
                }
            }
        }
        BLOG("%zu corner(s) of three rounds", corners.size());
    }

    // which edges carry on from which: an end whose ball sits where another
    // edge's end ball does, touching the same two places, is no end (the
    // edges of a contour, and edges OCCT ends a contour between, as at a
    // sphere's pole)
    for (size_t a = 0; a < rollers.size(); ++a) {
        Roller& A = rollers[a];
        if (A.closed) {
            A.next[0] = A.next[1] = static_cast<int>(a);
            continue;
        }
        for (int ea = 0; ea < 2; ++ea) {
            const Section& sa = ea == 0 ? A.sections.front() : A.sections.back();
            for (size_t b = 0; b < rollers.size(); ++b) {
                const Roller& B = rollers[b];
                if (b == a || B.closed) {
                    continue;
                }
                for (int eb = 0; eb < 2; ++eb) {
                    const Section& sb = eb == 0 ? B.sections.front() : B.sections.back();
                    if (sameBall(A, sa, B, sb)) {
                        if (A.next[ea] >= 0 && A.next[ea] != static_cast<int>(b)) {
                            refuse("blend: three edges' rounds meet end to end at one place");
                        }
                        A.next[ea] = static_cast<int>(b);
                    }
                }
            }
        }
    }
    Joined joined(rollers.size() + corners.size());
    for (size_t k = 0; k < rollers.size(); ++k) {
        joined[k].push_back(static_cast<int>(k));
        for (int e = 0; e < 2; ++e) {
            if (rollers[k].next[e] >= 0 && !among(joined[k], rollers[k].next[e])) {
                joined[k].push_back(rollers[k].next[e]);
            }
        }
    }
    // a corner's ball touches the rounds that end at it, which touch one
    // another there at a point
    for (size_t c = 0; c < corners.size(); ++c) {
        const int tag = static_cast<int>(rollers.size() + c);
        joined[static_cast<size_t>(tag)].push_back(tag);
        for (const auto& [k, e] : corners[c].ends) {
            joined[static_cast<size_t>(tag)].push_back(k);
            for (const auto& [other, otherEnd] : corners[c].ends) {
                if (!among(joined[static_cast<size_t>(k)], other)) {
                    joined[static_cast<size_t>(k)].push_back(other);
                }
            }
            joined[static_cast<size_t>(k)].push_back(tag);
        }
    }

    // and two rounds on one face, of edges that do not meet, where one's line
    // of contact lies inside the other's strip of the face all along (nine
    // tenths of it): the other takes away all it rolls on there, and the
    // geometry forbids the radius (the two top edges of a rib thinner than
    // two radii; where the two lines of contact are one, a full round, they
    // just touch). Rounds whose strips only cross, near a corner between
    // them, meet as rounds do at a corner.
    auto insideStrip = [](const Roller& A, int i, const Roller& B, int j) {
        const double slack = 1e-6 * std::max(1.0, B.r);
        int inside = 0;
        for (const Section& sa : A.sections) {
            const Section* near = nullptr;
            double best = std::numeric_limits<double>::infinity();
            for (const Section& sb : B.sections) {
                const double d = sa.p[i].Distance(sb.e);
                if (d < best) {
                    best = d;
                    near = &sb;
                }
            }
            gp_Vec across(near->e, near->p[j]);
            const double width = across.Magnitude();
            if (!(width > slack)) {
                continue;
            }
            across /= width;
            const gp_Vec to(near->e, sa.p[i]);
            const double along = to.Dot(near->tangent);
            const double in = to.Dot(across);
            const double spacing = B.sections.size() > 1 ? B.sections[0].e.Distance(B.sections[1].e) : 0.0;
            if (std::abs(along) <= 0.75 * spacing + slack && in > slack && in < width - slack
                && (to - near->tangent * along - across * in).Magnitude() < 0.25 * width + slack) {
                ++inside;
            }
        }
        return 10 * inside > 9 * static_cast<int>(A.sections.size());
    };
    for (size_t a = 0; a < rollers.size(); ++a) {
        for (size_t b = a + 1; b < rollers.size(); ++b) {
            const Roller& A = rollers[a];
            const Roller& B = rollers[b];
            TopoDS_Vertex shared;
            if (among(joined[a], static_cast<int>(b)) || A.edge.IsSame(B.edge)
                || TopExp::CommonVertex(A.edge, B.edge, shared)) {
                continue;
            }
            for (int i = 0; i < 2; ++i) {
                for (int j = 0; j < 2; ++j) {
                    if (A.s[i].face.IsSame(B.s[j].face)
                        && (insideStrip(A, i, B, j) || insideStrip(B, j, A, i))) {
                        refuse("blend: two rounds overlap on the face between them");
                    }
                }
            }
        }
    }

    // The rounds put on the body: each edge's sheet, run on past its open ends
    // (`how`), then the regions they close off. False where they close none.
    enum class RunOn {
        Four,     // four radii, on its supports' surfaces
        Slant,    // as far as the round takes to leave the part there
        Straight  // that far, straight on where it ends on a slant
    };
    Blended made;
    AncestorMap facesAt;
    TopExp::MapShapesAndAncestors(solid, TopAbs_VERTEX, TopAbs_FACE, facesAt);
    const auto rounded = [&](RunOn how, int firstPass, int lastPass) {
        // 2. each edge's sheet, run on past the ends that no edge carries on from
        std::vector<Sheet> sheets;
        double widest = 0.0;
        for (size_t k = 0; k < rollers.size(); ++k) {
            stopIfCancelled(cancel);
            Roller& R = rollers[k];
            const auto open = [&](int end) { return R.next[end] < 0 && !R.pointed[end] && !R.closed; };
            // (not run on by its own surfaces where it is to go straight on)
            const auto reach = [&](int end) {
                const double least = SHEET_REACH * R.r;
                const double slant = how == RunOn::Four || !open(end) ? 0.0 : slantReach(R, end, facesAt);
                return how == RunOn::Straight && slant > R.r ? 0.0 : std::max(least, slant);
            };
            // (nothing to run on to where another edge carries on, or where the
            // round has run out to a point)
            const double before = R.next[0] >= 0 || R.pointed[0] ? 0.0 : reach(0);
            const double after = R.next[1] >= 0 || R.pointed[1] ? 0.0 : reach(1);
            widest = std::max(widest, R.r);
            Sheet sheet;
            sheet.roller = static_cast<int>(k);
            sheet.tag = static_cast<int>(k);
            sheet.from = R.edge;
            if (R.still) {
                stillSheet(R, faces, sheet);
            } else if (!cylinderSheet(R, before, after, sheet) && !torusSheet(R, before, after, sheet)
                       && !splineSheet(R, before, after, sheet)) {
                refuse("blend: a round's surface could not be put through the ball's places within tolerance");
            }
            if (how == RunOn::Straight && !R.still) {
                for (int end = 0; end < 2; ++end) {
                    const double slant = open(end) ? slantReach(R, end, facesAt) : 0.0;
                    if (slant > R.r) {
                        straightOn(R, end, slant + R.r, sheet);
                    }
                }
            }
            BLOG(
                "edge %zu: a %s, %zu run-on(s)",
                k, R.still ? "ball" : !sheet.centres.empty() ? "spline" : sheet.torus ? "torus" : "cylinder",
                sheet.extensions.size()
            );
            sheets.push_back(std::move(sheet));
        }
        // Two rounds that end at one vertex on a face they share, and at one place
        // on the edge between their other two faces (a mitre whose third edge is
        // square to both: every corner of a prism's top), cross in a curve that
        // runs into the corner both patches have at that place. The cut knows the
        // sheets to OCCT's confusion (a fitted one to its fit), so where that
        // curve ends only to that over the sine of the angle the sheets cross at,
        // the angle between the two other faces: a millionth at three degrees, a
        // hundred-thousandth at half a degree. The corner says so in its
        // tolerance and the cut lands the curve on it. Said as finely as any
        // other vertex, the curve ended beside it: the region stayed open without
        // the sheets run on, and with them the body kept an edge that long
        // there, which the drawing's mesh came out open beside.
        {
            auto cornerAt = [&](size_t k, const gp_Pnt& at) {
                const double near = 1e-6 * std::max(1.0, rollers[k].r);
                for (const TopoDS_Face& part : sheets[k].own()) {
                    for (TopExp_Explorer vx(part, TopAbs_VERTEX); vx.More(); vx.Next()) {
                        if (BRep_Tool::Pnt(TopoDS::Vertex(vx.Current())).Distance(at) < near) {
                            return TopoDS::Vertex(vx.Current());
                        }
                    }
                }
                return TopoDS_Vertex();
            };
            int loosened = 0;
            for (size_t a = 0; a < rollers.size(); ++a) {
                const Roller& A = rollers[a];
                for (int ea = 0; ea < 2 && !A.closed; ++ea) {
                    if (A.next[ea] >= 0) {
                        continue;
                    }
                    const Section& sa = ea == 0 ? A.sections.front() : A.sections.back();
                    for (size_t b = 0; b < rollers.size(); ++b) {
                        const Roller& B = rollers[b];
                        if (b == a || B.closed) {
                            continue;
                        }
                        for (int eb = 0; eb < 2; ++eb) {
                            const Section& sb = eb == 0 ? B.sections.front() : B.sections.back();
                            if (B.next[eb] >= 0 || sa.e.Distance(sb.e) > Precision::Confusion()) {
                                continue;
                            }
                            for (int i = 0; i < 2; ++i) {
                                for (int j = 0; j < 2; ++j) {
                                    if (!A.s[i].face.IsSame(B.s[j].face)
                                        || sa.p[1 - i].Distance(sb.p[1 - j]) > Precision::Confusion()) {
                                        continue;
                                    }
                                    const TopoDS_Vertex mine = cornerAt(a, sa.p[1 - i]);
                                    const TopoDS_Vertex other = cornerAt(b, sb.p[1 - j]);
                                    if (mine.IsNull() || other.IsNull()) {
                                        continue;
                                    }
                                    const double sine
                                        = gp_Vec(sa.p[1 - i], sa.c).Crossed(gp_Vec(sb.p[1 - j], sb.c)).Magnitude() / (A.r * B.r);
                                    const double known = std::max(BRep_Tool::Tolerance(mine), BRep_Tool::Tolerance(other));
                                    const double loose
                                        = std::min(4.0 * known / std::max(sine, 1e-9), 1e-3 * std::min(A.r, B.r));
                                    if (BRep_Tool::Tolerance(mine) < loose) {
                                        BRep_Builder().UpdateVertex(mine, loose);
                                        ++loosened;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            BLOG("%d corner(s) of sheets at mitres said as loosely as the mitres' ends are known", loosened);
        }
        // each corner's ball: the patch between the arcs its three rounds end in
        for (size_t c = 0; c < corners.size(); ++c) {
            const Corner& corner = corners[c];
            const Roller& first = rollers[static_cast<size_t>(corner.ends.front().first)];
            Sheet ball;
            ball.ball = true;
            ball.roller = corner.ends.front().first;
            ball.tag = static_cast<int>(rollers.size() + c);
            ball.from = corner.vertex;
            ball.touches = corner.faces;
            ball.origin = corner.centre;
            // a sphere whose poles and seam lie away from the corner
            gp_Vec towards(corner.centre, BRep_Tool::Pnt(corner.vertex));
            const Section& one = corner.ends.front().second == 0 ? first.sections.front() : first.sections.back();
            gp_Vec pole = towards.Crossed(gp_Vec(corner.centre, one.p[0]));
            if (!(towards.Magnitude() > 1e-9) || !(pole.Magnitude() > 1e-9)) {
                refuse("blend: a corner where three rounds meet that no one ball fits is not built yet");
            }
            towards.Normalize();
            ball.surface = new Geom_SphericalSurface(gp_Ax3(corner.centre, gp_Dir(pole), gp_Dir(-towards)), first.r);
            BRepBuilderAPI_MakeFace whole(ball.surface, Precision::Confusion());
            if (!whole.IsDone()) {
                refuse("blend: a corner's ball could not be made");
            }
            BOPAlgo_Builder cut;
            cut.AddArgument(whole.Face());
            for (const auto& [k, e] : corner.ends) {
                const Roller& R = rollers[static_cast<size_t>(k)];
                const Section& s = e == 0 ? R.sections.front() : R.sections.back();
                const gp_Vec a(corner.centre, s.p[0]);
                const gp_Vec b(corner.centre, s.p[1]);
                const gp_Vec square = a.Crossed(b);
                if (!(square.Magnitude() > 1e-12)) {
                    refuse("blend: a corner's ball could not be made");
                }
                const occ::handle<Geom_Circle> circle =
                    new Geom_Circle(gp_Ax2(corner.centre, gp_Dir(square), gp_Dir(a)), first.r);
                BRepBuilderAPI_MakeEdge arc(circle, 0.0, a.Angle(b));
                if (!arc.IsDone()) {
                    refuse("blend: a corner's ball could not be made");
                }
                cut.AddArgument(arc.Edge());
            }
            cut.SetNonDestructive(true);
            cut.SetRunParallel(false);
            cut.Perform();
            if (cut.HasErrors()) {
                refuse("blend: a corner's ball could not be made");
            }
            // the piece of the ball that faces the corner
            const gp_Pnt facing = corner.centre.Translated(towards * first.r);
            bool found = false;
            for (const TopoDS_Shape& piece : cut.Modified(whole.Face())) {
                if (faces->IsValidPointForFace(facing, TopoDS::Face(piece), 1e-6 * std::max(1.0, first.r))) {
                    ball.face = TopoDS::Face(piece);
                    found = true;
                    break;
                }
            }
            if (!found) {
                refuse("blend: a corner's ball could not be made");
            }
            sheets.push_back(std::move(ball));
        }
        stopIfCancelled(cancel);

        // 3. the regions: first with the faces run on that a contact leaves its
        //    support by; then, where a round's region is still open, with the
        //    faces at the edges' open ends run on too, the planes among them
        //    and, where that is not enough, the round ones, but none at a
        //    corner where two rounds close each other off
        for (int pass = firstPass; pass <= lastPass; ++pass) {
            // (the sheets alone first: two rounds that meet at a corner the body
            // bulges at cross within their edges' lengths, and an end square to
            // the face it runs into lies on it; run-ons cost the cutting time)
            std::vector<Sheet> used = sheets;
            if (pass == 0) {
                bool any = false;
                for (Sheet& sheet : used) {
                    any = any || !sheet.extensions.empty();
                    sheet.extensions.clear();
                }
                if (!any) {
                    continue;
                }
            }
            if (pass > 2) {
                for (Sheet& sheet : used) {
                    for (TopoDS_Face& more : sheet.extensions) {
                        more = clearOfSeam(more);
                    }
                }
            }
            std::vector<std::array<bool, 2>> overflowed;
            const Zones zones = capZones(solid, rollers, facesOf, pass > 1, pass > 2, faces, overflowed);
            std::vector<Cap> caps;
            bool round = false;
            for (int i = 1; i <= zones.Extent(); ++i) {
                Cap cap;
                cap.of = TopoDS::Face(zones.FindKey(i));
                if (capPatch(cap.of, zones(i), 3.0 * widest, pass > 2, cap.face)) {
                    caps.push_back(cap);
                    round = round || GeomAdaptor_Surface(BRep_Tool::Surface(cap.of)).GetType() != GeomAbs_Plane;
                } else {
                    BLOG("a face to run on that is %s: left as it is", pass > 2 ? "freeform" : "no plane");
                }
            }
            if (pass > 2 && !round
                && zones.Extent() == capZones(solid, rollers, facesOf, true, false, faces, overflowed).Extent()
                && std::none_of(used.begin(), used.end(), [](const Sheet& sheet) { return sheet.torus; })) {
                // (what the try before it cut)
                continue;
            }
            BLOG("try %d: %zu cap(s)", pass, caps.size());
            try {
                made = arrange(base, solid, rollers, used, joined, caps, cancel);
                return true;
            }
            catch (const NotClosed&) {
                BLOG("try %d: a round's region is not closed off from the body", pass);
            }
            catch (const Standard_Failure& e) {
                stopIfCancelled(cancel);
                if (!further) {
                    throw;
                }
                BLOG("try %d: %s", pass, e.what());
            }
        }
        return false;
    };
    if (!further) {
        if (rounded(RunOn::Four, 0, 2)) {
            return made;
        }
        refuse("blend: a round's region is not closed off from the body");
    }
    // (a round that ends on a slant goes on past what four radii reach: made
    // longer only where that did not close it off, as what is longer costs
    // the cutting time and may cross what it need not)
    bool longer = false;
    bool straight = false;
    for (const Roller& R : rollers) {
        for (int end = 0; end < 2 && !R.closed && !R.still; ++end) {
            if (R.next[end] < 0 && !R.pointed[end]) {
                const double slant = slantReach(R, end, facesAt);
                longer = longer || slant > SHEET_REACH * R.r;
                straight = straight || slant > R.r;
            }
        }
    }
    if ((longer && rounded(RunOn::Slant, 1, 2)) || (straight && rounded(RunOn::Straight, 1, 2))
        || rounded(RunOn::Four, 3, 3) || (longer && rounded(RunOn::Slant, 3, 3))
        || (straight && rounded(RunOn::Straight, 3, 3))) {
        return made;
    }
    refuse("blend: a round's region is not closed off from the body");
}

double goes_on_past(
    const gp_Pnt& at,
    const gp_Vec& along,
    const gp_Pnt (&contacts)[2],
    const NCollection_List<TopoDS_Shape>& faces,
    const TopoDS_Shape& one,
    const TopoDS_Shape& other,
    double radius
)
{
    double furthest = 0.0;
    for (const TopoDS_Shape& f : faces) {
        if (f.IsSame(one) || f.IsSame(other)) {
            continue;
        }
        const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(TopoDS::Face(f));
        GeomAPI_ProjectPointOnSurf there(at, surface);
        if (there.NbPoints() == 0) {
            continue;
        }
        double u, v;
        there.LowerDistanceParameters(u, v);
        gp_Pnt p;
        gp_Vec du, dv;
        surface->D1(u, v, p, du, dv);
        gp_Vec n = du.Crossed(dv);
        if (!(n.Magnitude() > 1e-12)) {
            continue;
        }
        n.Normalize();
        const double slant = along.Dot(n);
        if (std::abs(slant) < 1e-3) {
            continue;
        }
        for (const gp_Pnt& contact : contacts) {
            furthest = std::max(furthest, -gp_Vec(at, contact).Dot(n) / slant);
        }
    }
    return std::min(1.25 * furthest, 60.0 * radius);
}

}  // namespace cad_occt
