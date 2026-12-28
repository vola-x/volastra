// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A solid's faces offset together, the offsets joined where the faces meet
// along lines walked from the edges they share (the app's own, for Shell's
// walls; src/surfaces_ffi.rs).
//
// OCCT's offset (BRepOffset_MakeOffset) finds the line two faces' offsets
// meet along by carrying both surfaces on far past the faces and
// intersecting them there, whole. Where the crease between the faces fades
// (the angle between them runs out to nothing, as a hull's knuckle does at
// its stem) the two surfaces come to touch, the search loses the line short
// of where they do, and the offset faces come back untrimmed, one apart from
// the other, OCCT calling it done and valid. It does so though the faces end
// well before the crease fades, since it is the surfaces it intersects.
//
// Here nothing is searched for. The offsets of two faces that share an edge
// meet beside that edge: at each point of it, on the plane square to it, a
// step along each face's offset from the edge's own offset (`crossing`). What
// the step along the crease's bisector comes to is well determined however
// flat the crease; what is not is only how far across it, which a crease that
// flat does not feel. So the line is walked along the edge, creased, faded
// or smooth alike, and on past its ends. Where two faces close to a knife's
// edge (a hull's keel, at the forefoot) the offsets meet far from the edge, and
// nowhere beside the knife itself, so there the line is walked on from what it
// is beside the rest of the edge, step by step where both offsets are at once,
// round to beside the next edge between the same two faces (`walked`). And each face is its offset surface
// bounded by the lines of its edges, each ended where the next crosses it.
// Past an opened face the face goes on in its own surface: a rim there would
// be the wrong one wherever the opening is not square to the walls (two
// faces' rims then end apart at the edge they share).
#include "cad-occt/src/surfaces_ffi.rs.h"
#include "cad-occt/cpp/skin.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <functional>
#include <optional>
#include <vector>

#include <BRepCheck_Analyzer.hxx>
#include <BRepLib.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <ElSLib.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_Line.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <GeomLib_IsPlanarSurface.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_Curve.hxx>
#include <Geom_OffsetSurface.hxx>
#include <Geom_Plane.hxx>
#include <Geom_Surface.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Pln.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Vec.hxx>
#include <gp_Vec2d.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

// Not a message for the user: the walls are then made another way, and what
// is said is Shell's.
[[noreturn]] void declined(const char* why)
{
    throw Standard_Failure((std::string("cad-occt: the offsets do not join along their edges: ") + why).c_str());
}

struct Box {
    double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
    bool holds(const gp_Pnt2d& p) const { return p.X() >= u0 && p.X() <= u1 && p.Y() >= v0 && p.Y() <= v1; }
    void add(const gp_Pnt2d& p)
    {
        u0 = std::min(u0, p.X());
        u1 = std::max(u1, p.X());
        v0 = std::min(v0, p.Y());
        v1 = std::max(v1, p.Y());
    }
};

// A point of a panel's offset: where it is, the ways its surface runs there,
// and the normal out of the body.
struct Spot {
    gp_Pnt p;
    gp_Vec du, dv, n;
};

// One face of the skin, or several lying in one plane: a corner where four
// faces meet, two of them one plane, is then the corner of three it is (a
// stem in two facets, a hull's side and topside), which three offsets agree on.
struct Panel {
    std::vector<int> faces;
    occ::handle<Geom_Surface> base;
    occ::handle<Geom_Surface> off;
    // a plane, its normal out of the body
    bool flat = false;
    // the base's normal out of the body (1) or into it (-1)
    double way = 1;
    // its parameters as far as it is looked at
    Box box;

    bool at(const gp_Pnt2d& uv, Spot& s) const
    {
        if (!box.holds(uv)) {
            return false;
        }
        gp_Pnt q;
        gp_Vec u, v;
        base->D1(uv.X(), uv.Y(), q, u, v);
        const gp_Vec n = u.Crossed(v);
        const double l = n.Magnitude();
        if (!(l > 1e-14 * std::max(1.0, u.Magnitude() * v.Magnitude())) || !std::isfinite(l)) {
            return false;
        }
        s.n = n * (way / l);
        off->D1(uv.X(), uv.Y(), s.p, s.du, s.dv);
        return true;
    }

    // `uv` moved by `d`, a step along the offset at `s`.
    static bool step(const Spot& s, const gp_Vec& d, gp_Pnt2d& uv)
    {
        const double e = s.du.Dot(s.du), f = s.du.Dot(s.dv), g = s.dv.Dot(s.dv);
        const double det = e * g - f * f;
        if (!(det > 1e-20 * std::max(1e-12, e * g))) {
            return false;
        }
        const double a = d.Dot(s.du), b = d.Dot(s.dv);
        uv.SetCoord(uv.X() + (g * a - f * b) / det, uv.Y() + (e * b - f * a) / det);
        return true;
    }
};

// A use of an edge round a panel: which edge, and whether it is run along
// from its first vertex.
struct Use {
    int edge = 0;
    bool forward = true;
};

// The line two panels' offsets meet along, beside the edge they share, or
// beside several of them, one after another round knife's edges.
struct Crease {
    std::vector<int> edges;
    std::array<int, 2> panels {};
    bool closed = false;
    // its points, and theirs on each panel; `first` to `last` beside the
    // edge itself, the rest past its ends
    std::vector<gp_Pnt> x;
    std::array<std::vector<gp_Pnt2d>, 2> uv;
    size_t first = 0, last = 0;
    // through them, each point at its length so far
    std::vector<double> at;
    occ::handle<Geom_BSplineCurve> curve;
    std::array<occ::handle<Geom2d_BSplineCurve>, 2> on;
    double tolerance = 0;

    int side(int panel) const { return panels[0] == panel ? 0 : 1; }
};

// Where `a`'s offset and `b`'s meet on the plane through `at` square to
// `along`, from `ua` and `ub` near it. Off the plane each goes along its own
// face; in it, one step along each face, the gap between them taken in two:
// what lies along the crease's bisector plane's normal (`sum`) and what lies
// across (`dif`), which has the crease's angle to divide by and so counts
// only past `loose`, how far apart the faces are at the edge as it is: under
// it, a crease that flat tells nothing, and nothing is made of it.
bool crossing(const Panel& a, const Panel& b, const gp_Pnt& at, const gp_Vec& along, double loose, gp_Pnt2d& ua, gp_Pnt2d& ub, gp_Pnt& x)
{
    for (int i = 0; i < 40; ++i) {
        Spot p, q;
        if (!a.at(ua, p) || !b.at(ub, q)) {
            return false;
        }
        const auto level = [&](const Spot& s, gp_Vec& way) {
            way = along - s.n * along.Dot(s.n);
            const double k = way.Dot(along);
            if (k < 1e-3) {
                return false;
            }
            way *= gp_Vec(s.p, at).Dot(along) / k;
            return true;
        };
        gp_Vec da, db;
        if (!level(p, da) || !level(q, db)) {
            return false;
        }
        const gp_Vec ta = p.n.Crossed(along).Normalized();
        const gp_Vec tb = q.n.Crossed(along).Normalized();
        const gp_Vec sum = ta + tb, dif = ta - tb;
        const gp_Vec gap = gp_Vec(p.p, q.p) + db - da;
        const double ss = sum.SquareMagnitude(), dd = dif.SquareMagnitude();
        // a knife's edge: the faces all but back to back
        if (ss < 1e-4) {
            return false;
        }
        const double c = 2 * gap.Dot(sum) / ss;
        double s = 0;
        if (dd > 1e-16) {
            const double across = gap.Dot(dif) / std::sqrt(dd);
            const double counts = std::copysign(std::max(0.0, std::abs(across) - loose), across);
            s = 2 * counts / std::sqrt(dd);
        }
        da += ta * ((s + c) / 2);
        db += tb * ((s - c) / 2);
        if (!Panel::step(p, da, ua) || !Panel::step(q, db, ub)) {
            return false;
        }
        if (std::max(da.Magnitude(), db.Magnitude()) < 1e-8) {
            if (!a.at(ua, p) || !b.at(ub, q)) {
                return false;
            }
            x.SetXYZ((p.p.XYZ() + q.p.XYZ()) / 2);
            return p.p.Distance(q.p) <= 2 * loose + 1e-6;
        }
    }
    return false;
}

// How sharp an edge may be (the angle its faces' normals turn by) and still
// tell where their offsets meet beside it. Two faces that close to a knife's
// edge, back to back, have offsets that meet the further from it the sharper it
// is, and nowhere beside the knife itself: at this angle, four times the
// distance they are offset.
constexpr double KNIFE = 150.0 * M_PI / 180.0;

// One of the edges a line lies beside, and whether the line runs along it from
// its first vertex; its faces in the order of the line's panels.
struct Beside {
    TopoDS_Edge edge;
    std::array<TopoDS_Face, 2> faces;
    bool forward = true;

    TopoDS_Vertex end(bool last) const
    {
        const TopoDS_Edge e = TopoDS::Edge(edge.Oriented(TopAbs_FORWARD));
        return last == forward ? TopExp::LastVertex(e) : TopExp::FirstVertex(e);
    }
};

// A point of a line: where on each panel, which way it runs on from there, and
// how sharp the edge beside it is.
struct Station {
    gp_Pnt x;
    std::array<gp_Pnt2d, 2> uv;
    gp_Vec way;
    double sharp = 0;
};

// The curve of an edge and those on its two panels.
struct Track {
    const Panel& a;
    const Panel& b;
    occ::handle<Geom_Curve> k;
    std::array<occ::handle<Geom2d_Curve>, 2> on;
    double f = 0, l = 0, loose = 0;
    bool forward = true;

    Track(const Beside& s, const Panel& pa, const Panel& pb)
        : a(pa)
        , b(pb)
        , forward(s.forward)
    {
        TopLoc_Location loc;
        const occ::handle<Geom_Curve> own = BRep_Tool::Curve(s.edge, loc, f, l);
        if (!own.IsNull()) {
            k = loc.IsIdentity() ? own : occ::down_cast<Geom_Curve>(own->Transformed(loc.Transformation()));
        }
        for (size_t i = 0; i < 2; ++i) {
            double pf = 0, pl = 0;
            on[i] = BRep_Tool::CurveOnSurface(s.edge, s.faces[i], pf, pl);
        }
        loose = std::max(1e-6, BRep_Tool::Tolerance(s.edge));
    }

    double param(double part) const { return f + (l - f) * (forward ? part : 1 - part); }

    // The edge's own place `part` of the way along the line's way: false
    // where the panels do not say where they are there.
    bool start(double part, const gp_Pnt& q, std::array<gp_Pnt2d, 2>& uv) const
    {
        for (size_t i = 0; i < 2; ++i) {
            const Panel& p = i == 0 ? a : b;
            if (p.flat) {
                double u = 0, v = 0;
                ElSLib::Parameters(occ::down_cast<Geom_Plane>(p.base)->Pln(), q, u, v);
                uv[i].SetCoord(u, v);
            }
            else if (on[i].IsNull()) {
                return false;
            }
            else {
                uv[i] = on[i]->Value(param(part));
            }
        }
        return true;
    }

    // The angle the faces' normals turn by there; less than nothing where a
    // face has no normal.
    double sharp(const std::array<gp_Pnt2d, 2>& uv) const
    {
        Spot p, q;
        return a.at(uv[0], p) && b.at(uv[1], q) ? p.n.Angle(q.n) : -1;
    }
};

// `s`, its way the line's own there and not its edge's, which it leaves where
// the edge sharpens: square to both offsets' normals. As it was where they are
// all but one.
void headed(const Panel& a, const Panel& b, Station& s)
{
    Spot p, q;
    if (a.at(s.uv[0], p) && b.at(s.uv[1], q)) {
        const gp_Vec cross = p.n.Crossed(q.n);
        if (cross.Magnitude() > 0.02) {
            s.way = (cross * (cross.Dot(s.way) < 0 ? -1.0 : 1.0)).Normalized();
        }
    }
}

// One step of `h` on along the line `a`'s offset and `b`'s meet along, from
// `s`; false where they do not meet there, or the line has turned off by more
// than `turn` of the step.
bool stepped(const Panel& a, const Panel& b, const Station& s, double h, double turn, double loose, Station& to)
{
    const gp_Pnt next = s.x.Translated(s.way * h);
    to = s;
    Spot p, q;
    if (!a.at(to.uv[0], p) || !b.at(to.uv[1], q) || !Panel::step(p, s.way * h, to.uv[0]) || !Panel::step(q, s.way * h, to.uv[1])
        || !crossing(a, b, next, s.way, loose, to.uv[0], to.uv[1], to.x) || to.x.Distance(next) > turn * h) {
        return false;
    }
    to.way = gp_Vec(s.x, to.x).Normalized();
    headed(a, b, to);
    return true;
}

// The same, `h` cut down where the line bends: never by much more than it
// turns by over `h` when `count` points are taken along an edge.
bool bent(const Panel& a, const Panel& b, const Station& s, double& h, int count, double loose, Station& to)
{
    const double turn = std::min(0.1, 3.2 / count);
    for (int i = 0; i < 12; ++i) {
        if (stepped(a, b, s, h, turn, loose, to)) {
            return true;
        }
        h /= 2;
    }
    return false;
}

// `line` walked on from its last point to `to`, a point of the same line.
bool joined(const Panel& a, const Panel& b, std::vector<Station>& line, const Station& to, double step, int count, double loose)
{
    double h = step;
    for (int i = 0; i < 32 * count; ++i) {
        const Station& s = line.back();
        const gp_Vec left(s.x, to.x);
        const double off = left.Magnitude();
        if (off <= 1.5 * h) {
            // there, if it is on the way to it
            return off < 1e-7 || left.Angle(s.way) < 0.35;
        }
        Station next;
        if (!bent(a, b, s, h, count, loose, next)) {
            return false;
        }
        line.push_back(next);
        h = std::min(step, 1.5 * h);
    }
    return false;
}

// `c`'s points: `count` + 1 beside each of its edges, but where that is too
// sharp to say where the offsets meet (`KNIFE`): there the line is walked on
// from beside one to beside the next, or on past the last; and on past its ends
// as far as `reach` or as the two go on meeting.
bool walked(Crease& c, const std::vector<Panel>& panels, const std::vector<Beside>& run, double reach, int count)
{
    const Panel& a = panels[static_cast<size_t>(c.panels[0])];
    const Panel& b = panels[static_cast<size_t>(c.panels[1])];
    std::vector<Station> line;
    // the longest of the edges' steps, how loosely they are held, and how far
    // the line's knife's edges go at each of its ends
    double step = 0, loose = 1e-6;
    std::array<double, 2> knife = {0, 0};
    for (const Beside& s : run) {
        const Track track(s, a, b);
        if (track.k.IsNull()) {
            return false;
        }
        loose = std::max(loose, track.loose);
        std::vector<Station> here;
        gp_Pnt last;
        double length = 0, after = 0;
        for (int i = 0; i <= count; ++i) {
            const double part = static_cast<double>(i) / count;
            gp_Pnt q;
            gp_Vec d;
            track.k->D1(track.param(part), q, d);
            if (!s.forward) {
                d.Reverse();
            }
            if (d.Magnitude() < 1e-12) {
                // no way of its own there (a curve that starts from rest)
                const gp_Pnt near = track.k->Value(track.param(std::clamp((i + (i == 0 ? 1e-3 : -1e-3)) / count, 0.0, 1.0)));
                d = i == 0 ? gp_Vec(q, near) : gp_Vec(near, q);
                if (d.Magnitude() < 1e-12) {
                    return false;
                }
            }
            d.Normalize();
            const double on = i == 0 ? 0 : last.Distance(q);
            last = q;
            length += on;
            Station x;
            if (!track.start(part, q, x.uv)) {
                return false;
            }
            x.way = d;
            x.sharp = track.sharp(x.uv);
            if (x.sharp > KNIFE) {
                if (line.empty() && here.empty()) {
                    knife[0] += on;
                }
                after += on;
                continue;
            }
            // (sharp between two places that are not: no knife's edge at an end)
            if (!here.empty() && after > 0) {
                return false;
            }
            if (line.empty() && here.empty() && knife[0] > 0) {
                knife[0] += on;
            }
            after = 0;
            if (!crossing(a, b, q, d, track.loose, x.uv[0], x.uv[1], x.x)) {
                return false;
            }
            // turned back on itself: the edge curves tighter than the offset
            if (!here.empty() && gp_Vec(here.back().x, x.x).Dot(d) <= 0) {
                return false;
            }
            here.push_back(x);
        }
        step = std::max(step, length / count);
        knife[1] = here.empty() ? knife[1] + length : after;
        if (here.empty()) {
            continue;
        }
        if (line.empty()) {
            line = std::move(here);
            continue;
        }
        // round the knife's edge between this one and the last: past the
        // places both lie beside, the sharper of the two left out
        for (Station& x : line) {
            headed(a, b, x);
        }
        size_t from = 0;
        while (!line.empty() && from < here.size() && gp_Vec(line.back().x, here[from].x).Dot(line.back().way) <= 0) {
            if (line.back().sharp > here[from].sharp) {
                line.pop_back();
            }
            else {
                ++from;
            }
        }
        if (line.empty() || from == here.size() || !joined(a, b, line, here[from], step, count, loose)) {
            return false;
        }
        line.insert(line.end(), here.begin() + static_cast<std::ptrdiff_t>(from), here.end());
    }
    if (line.empty() || (c.closed && knife[0] + knife[1] > 0)) {
        return false;
    }
    // on past a knife's edge at an end, as far as it goes: the place nearest
    // where the edges end is where the line does
    size_t first = 0, last = line.size() - 1;
    for (const bool ahead : {false, true}) {
        const double far = knife[ahead ? 1 : 0];
        if (far <= 0) {
            continue;
        }
        const gp_Pnt corner = BRep_Tool::Pnt(ahead ? run.back().end(true) : run.front().end(false));
        std::vector<Station> on = {ahead ? line.back() : line.front()};
        headed(a, b, on.back());
        if (!ahead) {
            on.back().way.Reverse();
        }
        double h = step, gone = 0;
        size_t nearest = 0;
        while (gone < far + reach && on.size() < static_cast<size_t>(32 * count)) {
            Station next;
            if (!bent(a, b, on.back(), h, count, loose, next)) {
                break;
            }
            gone += on.back().x.Distance(next.x);
            on.push_back(next);
            h = std::min(step, 1.5 * h);
            if (next.x.Distance(corner) < on[nearest].x.Distance(corner)) {
                nearest = on.size() - 1;
            }
        }
        if (ahead) {
            last = line.size() - 1 + nearest;
            line.insert(line.end(), on.begin() + 1, on.end());
        }
        else {
            const size_t more = on.size() - 1;
            for (Station& s : on) {
                s.way.Reverse();
            }
            line.insert(line.begin(), on.rbegin(), on.rend() - 1);
            first = more - nearest;
            last += more;
        }
    }
    if (!c.closed) {
        // on past an end, a step at a time
        const int steps = std::max(12, count / 4);
        for (const bool ahead : {false, true}) {
            if (knife[ahead ? 1 : 0] > 0) {
                continue;
            }
            std::vector<Station> on = {ahead ? line.back() : line.front()};
            if (!ahead) {
                on.back().way.Reverse();
            }
            for (int i = 0; i < steps; ++i) {
                Station next;
                if (!stepped(a, b, on.back(), reach / steps, 0.5, loose, next)) {
                    break;
                }
                on.push_back(next);
            }
            if (ahead) {
                line.insert(line.end(), on.begin() + 1, on.end());
            }
            else {
                line.insert(line.begin(), on.rbegin(), on.rend() - 1);
                first += on.size() - 1;
                last += on.size() - 1;
            }
        }
    }
    c.x.clear();
    c.uv[0].clear();
    c.uv[1].clear();
    for (const Station& s : line) {
        c.x.push_back(s.x);
        c.uv[0].push_back(s.uv[0]);
        c.uv[1].push_back(s.uv[1]);
    }
    c.first = first;
    c.last = last;
    return true;
}

// Curves through `c`'s points, in space and on each panel, and how far apart
// the three run between the points; infinite where they cannot be made.
double fitted(Crease& c, const std::vector<Panel>& panels)
{
    const int n = static_cast<int>(c.x.size());
    c.at.assign(1, 0.0);
    for (int i = 1; i < n; ++i) {
        const double d = c.x[static_cast<size_t>(i)].Distance(c.x[static_cast<size_t>(i - 1)]);
        if (d < 1e-9) {
            return Precision::Infinite();
        }
        c.at.push_back(c.at.back() + d);
    }
    occ::handle<NCollection_HArray1<gp_Pnt>> points = new NCollection_HArray1<gp_Pnt>(1, n);
    occ::handle<NCollection_HArray1<double>> params = new NCollection_HArray1<double>(1, n);
    for (int i = 0; i < n; ++i) {
        points->SetValue(i + 1, c.x[static_cast<size_t>(i)]);
        params->SetValue(i + 1, c.at[static_cast<size_t>(i)]);
    }
    GeomAPI_Interpolate space(points, params, false, 1e-12);
    space.Perform();
    if (!space.IsDone()) {
        return Precision::Infinite();
    }
    c.curve = space.Curve();
    for (size_t k = 0; k < 2; ++k) {
        occ::handle<NCollection_HArray1<gp_Pnt2d>> flat = new NCollection_HArray1<gp_Pnt2d>(1, n);
        for (int i = 0; i < n; ++i) {
            flat->SetValue(i + 1, c.uv[k][static_cast<size_t>(i)]);
        }
        Geom2dAPI_Interpolate on(flat, params, false, 1e-15);
        on.Perform();
        if (!on.IsDone()) {
            return Precision::Infinite();
        }
        c.on[k] = on.Curve();
    }
    double off = 0;
    for (int i = 0; i + 1 < n; ++i) {
        for (const double part : {0.0, 0.25, 0.5, 0.75, 1.0}) {
            const double t = c.at[static_cast<size_t>(i)] * (1 - part) + c.at[static_cast<size_t>(i) + 1] * part;
            const gp_Pnt p = c.curve->Value(t);
            for (size_t k = 0; k < 2; ++k) {
                const gp_Pnt2d q = c.on[k]->Value(t);
                off = std::max(off, p.Distance(panels[static_cast<size_t>(c.panels[k])].off->Value(q.X(), q.Y())));
            }
        }
    }
    return off;
}

// Whether the segments a1-a2 and b1-b2 cross, ends counted, and how far
// along each.
bool segmentsMeet(const gp_Pnt2d& a1, const gp_Pnt2d& a2, const gp_Pnt2d& b1, const gp_Pnt2d& b2, double& t, double& s)
{
    const gp_Vec2d d(a1, a2), e(b1, b2), w(a1, b1);
    const double den = d.Crossed(e);
    if (std::abs(den) < 1e-300) {
        return false;
    }
    t = w.Crossed(e) / den;
    s = w.Crossed(d) / den;
    return t >= 0 && t <= 1 && s >= 0 && s <= 1;
}

// `wp` and `wq`, near where `p` and `q` cross on a panel, brought there.
void meetOn(const Crease& p, size_t sp, const Crease& q, size_t sq, double& wp, double& wq)
{
    for (int i = 0; i < 20; ++i) {
        gp_Pnt2d a, b;
        gp_Vec2d da, db;
        p.on[sp]->D1(wp, a, da);
        q.on[sq]->D1(wq, b, db);
        const gp_Vec2d gap(a, b);
        const double den = da.Crossed(db);
        if (std::abs(den) < 1e-300) {
            break;
        }
        const double s = gap.Crossed(db) / den, t = gap.Crossed(da) / den;
        wp = std::clamp(wp + s, p.at.front(), p.at.back());
        wq = std::clamp(wq + t, q.at.front(), q.at.back());
        if (std::abs(s) + std::abs(t) < 1e-10) {
            break;
        }
    }
}

// Where round a panel the line of one edge gives way to the next's: how far
// along each. Where they cross, nearest the corner the edges meet at; where
// one runs smoothly on into the other, at that corner.
bool cornerOf(const Crease& p, size_t sp, bool fp, const Crease& q, size_t sq, bool fq, double near, double& wp, double& wq)
{
    const size_t endP = fp ? p.last : p.first, startQ = fq ? q.first : q.last;
    gp_Pnt x, y;
    gp_Vec tp, tq;
    p.curve->D1(p.at[endP], x, tp);
    q.curve->D1(q.at[startQ], y, tq);
    const double turn = tp.Angle(tq);
    const double bend = fp == fq ? turn : M_PI - turn;
    if (bend < 3.0 * M_PI / 180.0 && x.Distance(y) <= near) {
        wp = p.at[endP];
        wq = q.at[startQ];
        return true;
    }
    double best = Precision::Infinite();
    for (size_t i = 0; i + 1 < p.uv[sp].size(); ++i) {
        for (size_t j = 0; j + 1 < q.uv[sq].size(); ++j) {
            double t = 0, s = 0;
            if (!segmentsMeet(p.uv[sp][i], p.uv[sp][i + 1], q.uv[sq][j], q.uv[sq][j + 1], t, s)) {
                continue;
            }
            const double a = p.at[i] * (1 - t) + p.at[i + 1] * t;
            const double b = q.at[j] * (1 - s) + q.at[j + 1] * s;
            const double off = std::abs(a - p.at[endP]) + std::abs(b - q.at[startQ]);
            if (off < best) {
                best = off;
                wp = a;
                wq = b;
            }
        }
    }
    if (Precision::IsInfinite(best)) {
        return false;
    }
    meetOn(p, sp, q, sq, wp, wq);
    return true;
}

// A run of a panel's edges none of them on an opened face, one after
// another: each with how far along its line it starts and ends. Round the
// panel whole, or from the panel's border to its border.
struct Chain {
    std::vector<Use> uses;
    std::vector<int> creases;
    std::vector<std::array<double, 2>> spans;
    bool closed = false;
    // where it starts and ends past its lines: on the border, or where its
    // end crosses the start of the chain `next` on the way there (a face that
    // narrows past its opening), which then has it before it (`follows`)
    gp_Pnt2d in, out;
    int next = -1;
    bool follows = false;
};

// Ends the open `chains` of panel `panel`, whose lines run on past their ends
// to `in` and `out` on its border, where one's end crosses another's start (or
// its own) before they get there.
void joinEnds(std::vector<Chain>& chains, const std::vector<Crease>& creases, int panel)
{
    // from a line's corner out: its points past there, then the border
    struct Way {
        const Crease* line = nullptr;
        size_t side = 0;
        std::vector<gp_Pnt2d> p;
        std::vector<double> at;
    };
    const auto wayOut = [&](const Chain& c, bool last) {
        const size_t i = last ? c.uses.size() - 1 : 0;
        Way w;
        w.line = &creases[static_cast<size_t>(c.creases[i])];
        w.side = static_cast<size_t>(w.line->side(panel));
        const double corner = c.uses.size() < 2 ? (w.line->at.front() + w.line->at.back()) / 2 : c.spans[i][last ? 0 : 1];
        w.p.push_back(w.line->on[w.side]->Value(corner));
        w.at.push_back(corner);
        const bool up = last == c.uses[i].forward;
        const size_t n = w.line->at.size();
        for (size_t k = 0; k < n; ++k) {
            const size_t j = up ? k : n - 1 - k;
            if (up ? w.line->at[j] > corner : w.line->at[j] < corner) {
                w.p.push_back(w.line->uv[w.side][j]);
                w.at.push_back(w.line->at[j]);
            }
        }
        w.p.push_back(last ? c.out : c.in);
        return w;
    };
    std::vector<Way> ins(chains.size()), outs(chains.size());
    for (size_t k = 0; k < chains.size(); ++k) {
        if (!chains[k].closed) {
            ins[k] = wayOut(chains[k], false);
            outs[k] = wayOut(chains[k], true);
        }
    }
    for (size_t k = 0; k < chains.size(); ++k) {
        const Way& out = outs[k];
        // the first start it comes to
        double first = Precision::Infinite(), t = 0, s = 0;
        size_t with = 0, i = 0, j = 0;
        for (size_t m = 0; m < chains.size(); ++m) {
            const Way& in = ins[m];
            for (size_t a = 0; a + 1 < out.p.size(); ++a) {
                for (size_t b = 0; b + 1 < in.p.size(); ++b) {
                    double ta = 0, tb = 0;
                    // (its own two lines start at one corner, which is no
                    // crossing)
                    if ((m == k && a == 0 && b == 0 && chains[k].uses.size() <= 2)
                        || !segmentsMeet(out.p[a], out.p[a + 1], in.p[b], in.p[b + 1], ta, tb) || static_cast<double>(a) + ta >= first) {
                        continue;
                    }
                    first = static_cast<double>(a) + ta;
                    with = m;
                    i = a;
                    j = b;
                    t = ta;
                    s = tb;
                }
            }
        }
        if (Precision::IsInfinite(first)) {
            continue;
        }
        Chain& from = chains[k];
        Chain& to = chains[with];
        if (to.follows) {
            declined("lines that cross more than once");
        }
        const Way& in = ins[with];
        const bool onOut = i + 1 < out.at.size(), onIn = j + 1 < in.at.size();
        gp_Pnt2d meet(out.p[i].XY() * (1 - t) + out.p[i + 1].XY() * t);
        double wo = onOut ? out.at[i] * (1 - t) + out.at[i + 1] * t : 0;
        double wi = onIn ? in.at[j] * (1 - s) + in.at[j + 1] * s : 0;
        if (onOut && onIn) {
            meetOn(*out.line, out.side, *in.line, in.side, wo, wi);
        }
        // on its line, it ends there; past it, on the way to the border
        if (onOut) {
            from.spans.back()[1] = wo;
            meet = out.line->on[out.side]->Value(wo);
        }
        if (onIn) {
            to.spans.front()[0] = wi;
            meet = in.line->on[in.side]->Value(wi);
        }
        from.out = onOut ? out.line->on[out.side]->Value(wo) : meet;
        to.in = meet;
        from.next = static_cast<int>(with);
        to.follows = true;
    }
}

// Where from `p`, `way` on, the box ends.
gp_Pnt2d leaving(const gp_Pnt2d& p, const gp_Vec2d& way, const Box& b)
{
    double t = Precision::Infinite();
    if (way.X() > 0) {
        t = std::min(t, (b.u1 - p.X()) / way.X());
    }
    if (way.X() < 0) {
        t = std::min(t, (b.u0 - p.X()) / way.X());
    }
    if (way.Y() > 0) {
        t = std::min(t, (b.v1 - p.Y()) / way.Y());
    }
    if (way.Y() < 0) {
        t = std::min(t, (b.v0 - p.Y()) / way.Y());
    }
    if (Precision::IsInfinite(t) || t < 0) {
        declined("a line that does not leave its face");
    }
    return p.Translated(way * t);
}

// How far round the box's border, anticlockwise from its low corner, `p` on
// it lies, a side counted 1.
double round(const Box& b, const gp_Pnt2d& p)
{
    const double u = (p.X() - b.u0) / (b.u1 - b.u0), v = (p.Y() - b.v0) / (b.v1 - b.v0);
    const std::array<double, 4> off = {std::abs(v), std::abs(1 - u), std::abs(1 - v), std::abs(u)};
    switch (std::min_element(off.begin(), off.end()) - off.begin()) {
        case 0:
            return std::clamp(u, 0.0, 1.0);
        case 1:
            return 1 + std::clamp(v, 0.0, 1.0);
        case 2:
            return 2 + std::clamp(1 - u, 0.0, 1.0);
        default:
            return 3 + std::clamp(1 - v, 0.0, 1.0);
    }
}

double ahead(double from, double to)
{
    const double d = std::fmod(to - from, 4.0);
    return d < 0 ? d + 4 : d;
}

// The faces of the skin as they are made: edges, vertices and all.
class Maker {
public:
    Maker(const Panel& panel, const std::vector<Crease>& creases, int index)
        : panel_(panel)
        , creases_(creases)
        , index_(index)
    {
        builder_.MakeFace(face_, panel.off, Precision::Confusion());
    }

    // An edge of the lines, and where it was made from.
    std::vector<std::pair<int, TopoDS_Edge>> made;

    TopoDS_Face face(const std::vector<Chain>& chains)
    {
        std::vector<bool> used(chains.size(), false);
        bool bounded = false;
        for (size_t i = 0; i < chains.size(); ++i) {
            if (chains[i].closed) {
                begin();
                lines(chains[i]);
                end();
                used[i] = true;
                // round the outside, not round a hole: it needs no border
                bounded = bounded || areaOf(chains[i]) > 0;
            }
        }
        for (size_t i = 0; i < chains.size(); ++i) {
            if (used[i]) {
                continue;
            }
            bounded = true;
            begin();
            size_t k = i;
            do {
                used[k] = true;
                const Chain& c = chains[k];
                straight(c.in);
                lines(c);
                straight(c.out);
                size_t next = k;
                if (c.next >= 0) {
                    next = static_cast<size_t>(c.next);
                }
                else {
                    // on round the border to the next that starts there
                    const double from = round(panel_.box, c.out);
                    double least = Precision::Infinite();
                    for (size_t j = 0; j < chains.size(); ++j) {
                        if (chains[j].closed || chains[j].follows) {
                            continue;
                        }
                        const double d = ahead(from, round(panel_.box, chains[j].in));
                        if (d < least) {
                            least = d;
                            next = j;
                        }
                    }
                    if (Precision::IsInfinite(least)) {
                        declined("its openings cross");
                    }
                    border(from, least);
                }
                if (next != i && used[next]) {
                    declined("its openings cross");
                }
                straight(chains[next].in);
                k = next;
            } while (k != i);
            end();
        }
        if (!bounded) {
            // a face with openings all round
            begin();
            straight(gp_Pnt2d(panel_.box.u0, panel_.box.v0));
            border(0, 4);
            end();
        }
        if (panel_.way < 0) {
            face_.Reverse();
        }
        return face_;
    }

private:
    const Panel& panel_;
    const std::vector<Crease>& creases_;
    int index_;
    BRep_Builder builder_;
    TopoDS_Face face_;
    TopoDS_Wire wire_;
    TopoDS_Vertex start_, now_;
    std::optional<gp_Pnt2d> from_, at_;

    double areaOf(const Chain& c) const
    {
        double a = 0;
        std::vector<gp_Pnt2d> loop;
        for (size_t i = 0; i < c.uses.size(); ++i) {
            const Crease& crease = creases_[static_cast<size_t>(c.creases[i])];
            const auto& on = crease.on[static_cast<size_t>(crease.side(index_))];
            for (int k = 0; k < 16; ++k) {
                loop.push_back(on->Value(c.spans[i][0] + (c.spans[i][1] - c.spans[i][0]) * k / 16));
            }
        }
        for (size_t i = 0; i < loop.size(); ++i) {
            const gp_Pnt2d& p = loop[i];
            const gp_Pnt2d& q = loop[(i + 1) % loop.size()];
            a += p.X() * q.Y() - q.X() * p.Y();
        }
        return a / 2;
    }

    gp_Pnt point(const gp_Pnt2d& p) const { return panel_.off->Value(p.X(), p.Y()); }

    void begin()
    {
        builder_.MakeWire(wire_);
        start_.Nullify();
        now_.Nullify();
        from_.reset();
        at_.reset();
    }

    void end()
    {
        if (now_.IsNull() || !now_.IsSame(start_)) {
            // the last edge's end is the first's start
            declined("a face that does not close");
        }
        wire_.Closed(true);
        builder_.Add(face_, wire_);
    }

    // The vertex at `p`: the wire's first where it comes back to it.
    TopoDS_Vertex vertex(const gp_Pnt2d& p, double tolerance)
    {
        const gp_Pnt q = point(p);
        if (!start_.IsNull() && BRep_Tool::Pnt(start_).Distance(q) <= 1e-3 && now_.IsNull() == false && !now_.IsSame(start_)) {
            builder_.UpdateVertex(start_, std::max(tolerance, 1.5 * BRep_Tool::Pnt(start_).Distance(q)));
            return start_;
        }
        TopoDS_Vertex v;
        builder_.MakeVertex(v, q, std::max(Precision::Confusion(), tolerance));
        return v;
    }

    void place(const gp_Pnt2d& p, double tolerance)
    {
        if (start_.IsNull()) {
            start_ = vertex(p, tolerance);
            now_ = start_;
            from_ = p;
        }
        else {
            const double off = BRep_Tool::Pnt(now_).Distance(point(p));
            if (off > 1e-2) {
                declined("a corner that does not meet");
            }
            builder_.UpdateVertex(now_, std::max(tolerance, 1.5 * off));
        }
        at_ = p;
    }

    void straight(const gp_Pnt2d& to)
    {
        if (!at_) {
            place(to, Precision::Confusion());
            return;
        }
        if (point(*at_).Distance(point(to)) < 1e-6) {
            return;
        }
        const TopoDS_Vertex v = vertex(to, Precision::Confusion());
        const occ::handle<Geom2d_Line> line = new Geom2d_Line(*at_, gp_Dir2d(gp_Vec2d(*at_, to)));
        TopoDS_Edge e;
        builder_.MakeEdge(e);
        builder_.UpdateEdge(e, line, face_, Precision::Confusion());
        builder_.Add(e, now_.Oriented(TopAbs_FORWARD));
        builder_.Add(e, v.Oriented(TopAbs_REVERSED));
        builder_.Range(e, 0.0, at_->Distance(to));
        if (!BRepLib::BuildCurve3d(e, 1e-5, GeomAbs_C1, 14, 1000)) {
            declined("a border that has no curve");
        }
        builder_.Add(wire_, e);
        now_ = v;
        at_ = to;
    }

    void border(double from, double by)
    {
        const std::array<gp_Pnt2d, 4> corners = {
            gp_Pnt2d(panel_.box.u0, panel_.box.v0),
            gp_Pnt2d(panel_.box.u1, panel_.box.v0),
            gp_Pnt2d(panel_.box.u1, panel_.box.v1),
            gp_Pnt2d(panel_.box.u0, panel_.box.v1),
        };
        for (int k = static_cast<int>(std::floor(from)) + 1; k < from + by - 1e-9; ++k) {
            straight(corners[static_cast<size_t>(k % 4)]);
        }
        if (by >= 4) {
            straight(corners[static_cast<size_t>(static_cast<int>(std::floor(from)) % 4)]);
        }
    }

    void lines(const Chain& c)
    {
        for (size_t i = 0; i < c.uses.size(); ++i) {
            const Crease& crease = creases_[static_cast<size_t>(c.creases[i])];
            const auto& on = crease.on[static_cast<size_t>(crease.side(index_))];
            const double a = c.spans[i][0], b = c.spans[i][1];
            const gp_Pnt2d p = on->Value(a), q = on->Value(b);
            if (i == 0) {
                straight(p);
            }
            place(p, crease.tolerance);
            const bool forward = c.uses[i].forward;
            const TopoDS_Vertex v = crease.closed ? now_ : vertex(q, crease.tolerance);
            TopoDS_Edge e;
            builder_.MakeEdge(e, crease.curve, crease.tolerance);
            builder_.UpdateEdge(e, on, face_, crease.tolerance);
            builder_.Add(e, (forward ? now_ : v).Oriented(TopAbs_FORWARD));
            builder_.Add(e, (forward ? v : now_).Oriented(TopAbs_REVERSED));
            builder_.Range(e, std::min(a, b), std::max(a, b));
            for (const int beside : crease.edges) {
                made.emplace_back(beside, e);
            }
            builder_.Add(wire_, e.Oriented(forward ? TopAbs_FORWARD : TopAbs_REVERSED));
            now_ = v;
            at_ = q;
        }
    }
};

}  // namespace

Skin skinAlongEdges(const TopoDS_Shape& solid, const std::vector<bool>& opened, double distance, double reach, const std::function<void()>& asked)
{
    ShapeMap faces, edges;
    TopExp::MapShapes(solid, TopAbs_FACE, faces);
    TopExp::MapShapes(solid, TopAbs_EDGE, edges);
    const int n = faces.Extent();
    const auto keeps = [&](int f) { return !(static_cast<size_t>(f) < opened.size() && opened[static_cast<size_t>(f)]); };
    // the faces as the solid turns them, and each edge's uses by those kept
    std::vector<TopoDS_Face> face(static_cast<size_t>(n) + 1);
    for (TopExp_Explorer x(solid, TopAbs_FACE); x.More(); x.Next()) {
        face[static_cast<size_t>(faces.FindIndex(x.Current()))] = TopoDS::Face(x.Current());
    }
    struct Side {
        int face;
        bool forward;
    };
    std::vector<std::vector<Side>> sides(static_cast<size_t>(edges.Extent()) + 1);
    // how far off its plane a face taken for flat may be: a fill of flat edges
    // is flat to some ten-thousandths of a millimetre, not to a millionth
    const double level = std::clamp(2e-4 * std::abs(distance), 1e-6, 1e-3);
    // each face's plane, its normal out of the body, where it is flat
    std::vector<std::optional<gp_Pln>> planes(static_cast<size_t>(n) + 1);
    for (int f = 1; f <= n; ++f) {
        if (!keeps(f)) {
            continue;
        }
        const TopoDS_Face& here = face[static_cast<size_t>(f)];
        for (TopExp_Explorer x(here, TopAbs_EDGE); x.More(); x.Next()) {
            const TopoDS_Edge e = TopoDS::Edge(x.Current());
            if (e.Orientation() == TopAbs_INTERNAL || e.Orientation() == TopAbs_EXTERNAL) {
                declined("an edge inside a face");
            }
            sides[static_cast<size_t>(edges.FindIndex(e))].push_back({f, e.Orientation() == TopAbs_FORWARD});
        }
        TopLoc_Location loc;
        const occ::handle<Geom_Surface> own = BRep_Tool::Surface(here, loc);
        const GeomLib_IsPlanarSurface flat(own, level);
        if (flat.IsPlanar()) {
            gp_Pln pln = flat.Plan().Transformed(loc.Transformation());
            // which way is out: the face's own normal at a point of it
            double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
            BRepTools::UVBounds(here, u0, u1, v0, v1);
            gp_Pnt p;
            gp_Vec du, dv;
            own->D1((u0 + u1) / 2, (v0 + v1) / 2, p, du, dv);
            gp_Vec out = du.Crossed(dv);
            if (out.Magnitude() < 1e-14) {
                declined("a flat face with no normal");
            }
            out.Transform(loc.Transformation());
            if (here.Orientation() == TopAbs_REVERSED) {
                out.Reverse();
            }
            pln = gp_Pln(gp_Ax3(pln.Location(), gp_Dir(out)));
            planes[static_cast<size_t>(f)] = pln;
        }
    }
    // the panels: flat faces that lie in one plane, one after another, one
    std::vector<int> root(static_cast<size_t>(n) + 1);
    for (int f = 0; f <= n; ++f) {
        root[static_cast<size_t>(f)] = f;
    }
    const std::function<int(int)> rootOf = [&](int f) { return root[static_cast<size_t>(f)] == f ? f : rootOf(root[static_cast<size_t>(f)]); };
    for (const auto& uses : sides) {
        if (uses.size() != 2 || uses[0].face == uses[1].face) {
            continue;
        }
        const auto& a = planes[static_cast<size_t>(uses[0].face)];
        const auto& b = planes[static_cast<size_t>(uses[1].face)];
        if (a && b && a->Axis().Direction().Angle(b->Axis().Direction()) < 1e-4) {
            bool one = true;
            for (TopExp_Explorer v(face[static_cast<size_t>(uses[1].face)], TopAbs_VERTEX); v.More(); v.Next()) {
                one = one && a->Distance(BRep_Tool::Pnt(TopoDS::Vertex(v.Current()))) < 2 * level;
            }
            if (one) {
                root[static_cast<size_t>(rootOf(uses[1].face))] = rootOf(uses[0].face);
            }
        }
    }
    std::vector<Panel> panels;
    std::vector<int> panelOf(static_cast<size_t>(n) + 1, -1);
    for (int f = 1; f <= n; ++f) {
        if (!keeps(f)) {
            continue;
        }
        const int r = rootOf(f);
        if (panelOf[static_cast<size_t>(r)] < 0) {
            panelOf[static_cast<size_t>(r)] = static_cast<int>(panels.size());
            panels.emplace_back();
        }
        panelOf[static_cast<size_t>(f)] = panelOf[static_cast<size_t>(r)];
        panels[static_cast<size_t>(panelOf[static_cast<size_t>(f)])].faces.push_back(f);
    }
    if (panels.empty()) {
        declined("no face kept");
    }
    // room past each face for its openings and for its corners
    const double room = 1.5 * reach + 2 * std::abs(distance);
    for (Panel& p : panels) {
        const TopoDS_Face& here = face[static_cast<size_t>(p.faces.front())];
        const auto& plane = planes[static_cast<size_t>(p.faces.front())];
        if (plane) {
            p.flat = true;
            const occ::handle<Geom_Plane> own = new Geom_Plane(*plane);
            p.base = own;
            p.off = occ::down_cast<Geom_Surface>(own->Translated(gp_Vec(plane->Axis().Direction()) * distance));
            bool any = false;
            for (const int f : p.faces) {
                for (TopExp_Explorer x(face[static_cast<size_t>(f)], TopAbs_EDGE); x.More(); x.Next()) {
                    double a = 0, b = 0;
                    const occ::handle<Geom_Curve> c = BRep_Tool::Curve(TopoDS::Edge(x.Current()), a, b);
                    if (c.IsNull()) {
                        continue;
                    }
                    for (int k = 0; k <= 16; ++k) {
                        double u = 0, v = 0;
                        ElSLib::Parameters(*plane, c->Value(a + (b - a) * k / 16), u, v);
                        if (!any) {
                            p.box = {u, u, v, v};
                            any = true;
                        }
                        p.box.add(gp_Pnt2d(u, v));
                    }
                }
            }
            p.box = {p.box.u0 - room, p.box.u1 + room, p.box.v0 - room, p.box.v1 + room};
            continue;
        }
        TopLoc_Location loc;
        p.base = BRep_Tool::Surface(here, loc);
        if (!loc.IsIdentity()) {
            p.base = occ::down_cast<Geom_Surface>(p.base->Transformed(loc.Transformation()));
        }
        p.way = here.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
        Box b;
        BRepTools::UVBounds(here, b.u0, b.u1, b.v0, b.v1);
        // how fast it runs each way, over the face
        std::array<std::vector<double>, 2> rates;
        for (int i = 0; i < 5; ++i) {
            for (int j = 0; j < 5; ++j) {
                gp_Pnt q;
                gp_Vec du, dv;
                p.base->D1(b.u0 + (b.u1 - b.u0) * (i + 0.5) / 5, b.v0 + (b.v1 - b.v0) * (j + 0.5) / 5, q, du, dv);
                rates[0].push_back(du.Magnitude());
                rates[1].push_back(dv.Magnitude());
            }
        }
        std::array<double, 2> more {};
        for (size_t k = 0; k < 2; ++k) {
            std::nth_element(rates[k].begin(), rates[k].begin() + 12, rates[k].end());
            if (rates[k][12] < 1e-12) {
                declined("a face that comes to a line");
            }
            more[k] = room / rates[k][12];
        }
        if (p.base->IsUPeriodic()) {
            more[0] = std::min(more[0], 0.45 * (p.base->UPeriod() - (b.u1 - b.u0)));
        }
        if (p.base->IsVPeriodic()) {
            more[1] = std::min(more[1], 0.45 * (p.base->VPeriod() - (b.v1 - b.v0)));
        }
        const Box want = {b.u0 - more[0], b.u1 + more[0], b.v0 - more[1], b.v1 + more[1]};
        const occ::handle<Geom_Surface> longer = surfaceReaching(p.base, want.u0, want.u1, want.v0, want.v1);
        if (!longer.IsNull()) {
            p.base = longer;
        }
        // as far as it goes, where it cannot be carried on
        double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
        p.base->Bounds(u0, u1, v0, v1);
        p.box = want;
        if (!p.base->IsUPeriodic()) {
            p.box.u0 = std::max(p.box.u0, u0);
            p.box.u1 = std::min(p.box.u1, u1);
        }
        if (!p.base->IsVPeriodic()) {
            p.box.v0 = std::max(p.box.v0, v0);
            p.box.v1 = std::min(p.box.v1, v1);
        }
        const occ::handle<Geom_OffsetSurface> off = new Geom_OffsetSurface(p.base, distance * p.way);
        p.off = off;
        // a cylinder's offset is a cylinder, and so on, over the same
        // parameters
        const occ::handle<Geom_Surface> plain = off->Surface();
        if (!plain.IsNull()) {
            const double u = (b.u0 + b.u1) / 2, v = (b.v0 + b.v1) / 2;
            if (plain->Value(u, v).Distance(off->Value(u, v)) < 1e-9 && plain->Value(b.u1, b.v1).Distance(off->Value(b.u1, b.v1)) < 1e-9) {
                p.off = plain;
            }
        }
    }
    // the lines the panels meet along: which, and whether each edge is run
    // along from its first vertex by its own
    std::vector<Crease> creases;
    std::vector<int> creaseOf(sides.size(), -1);
    std::vector<bool> along(sides.size(), true);
    // the two panels an edge is between, the least first; none where it is no
    // line's: at an opened face, or inside a panel
    const auto between = [&](int e) -> std::optional<std::array<int, 2>> {
        const auto& uses = sides[static_cast<size_t>(e)];
        if (uses.size() != 2) {
            return std::nullopt;
        }
        const int a = panelOf[static_cast<size_t>(uses[0].face)], b = panelOf[static_cast<size_t>(uses[1].face)];
        return a == b ? std::nullopt : std::optional(std::array<int, 2> {std::min(a, b), std::max(a, b)});
    };
    const auto besideOf = [&](int e, const std::array<int, 2>& pair, bool forward) {
        const auto& uses = sides[static_cast<size_t>(e)];
        const size_t first = panelOf[static_cast<size_t>(uses[0].face)] == pair[0] ? 0 : 1;
        return Beside {
            TopoDS::Edge(edges(e)),
            {face[static_cast<size_t>(uses[first].face)], face[static_cast<size_t>(uses[1 - first].face)]},
            forward,
        };
    };
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> at;
    TopExp::MapShapesAndUniqueAncestors(solid, TopAbs_VERTEX, TopAbs_EDGE, at);
    // the edge the line beside `e` goes on beside past the vertex at its end,
    // where its two faces close to a knife's edge there: the one other edge
    // there, between the same two. The offsets of faces that meet at a corner
    // so (a hull's keel and its stem, sharp at the forefoot) meet along one
    // line, which passes inside the corner; no two lines cross there.
    const auto onward = [&](const Beside& e, int index, bool last) {
        const std::array<int, 2> pair = *between(index);
        const Track track(e, panels[static_cast<size_t>(pair[0])], panels[static_cast<size_t>(pair[1])]);
        const TopoDS_Vertex v = e.end(last);
        std::array<gp_Pnt2d, 2> uv;
        if (track.k.IsNull() || !track.start(last ? 1 : 0, BRep_Tool::Pnt(v), uv) || track.sharp(uv) <= KNIFE) {
            return 0;
        }
        int next = 0;
        for (const TopoDS_Shape& x : at.FindFromKey(v)) {
            const int i = edges.FindIndex(x);
            if (i == index || BRep_Tool::Degenerated(TopoDS::Edge(x))) {
                continue;
            }
            const auto& uses = sides[static_cast<size_t>(i)];
            if (uses.size() == 2 && !between(i)) {
                // between two faces of one plane
                continue;
            }
            if (next > 0 || between(i) != pair) {
                return 0;
            }
            next = i;
        }
        return next;
    };
    const double close = std::clamp(1e-5 * std::abs(distance), 1e-6, 1e-3);
    for (size_t e = 1; e < sides.size(); ++e) {
        const auto& uses = sides[e];
        const TopoDS_Edge edge = TopoDS::Edge(edges(static_cast<int>(e)));
        if (uses.size() < 2 || creaseOf[e] >= 0) {
            continue;
        }
        if (uses.size() != 2) {
            declined("an edge of more than two faces");
        }
        const auto pair = between(static_cast<int>(e));
        if (!pair) {
            if (uses[0].face == uses[1].face) {
                declined("a face closed on itself");
            }
            continue;
        }
        if (BRep_Tool::Degenerated(edge)) {
            declined("a face that comes to a point");
        }
        asked();
        Crease c;
        c.edges = {static_cast<int>(e)};
        c.panels = *pair;
        TopoDS_Vertex va, vb;
        TopExp::Vertices(edge, va, vb);
        c.closed = !va.IsNull() && va.IsSame(vb);
        std::vector<Beside> run = {besideOf(static_cast<int>(e), *pair, true)};
        for (const bool last : {true, false}) {
            while (!c.closed) {
                const Beside& end = last ? run.back() : run.front();
                const int next = onward(end, last ? c.edges.back() : c.edges.front(), last);
                if (next == 0) {
                    break;
                }
                if (std::find(c.edges.begin(), c.edges.end(), next) != c.edges.end()) {
                    declined("two faces with a knife's edge all round");
                }
                Beside more = besideOf(next, *pair, true);
                more.forward = more.end(!last).IsSame(end.end(last));
                run.insert(last ? run.end() : run.begin(), more);
                c.edges.insert(last ? c.edges.end() : c.edges.begin(), next);
            }
        }
        double off = Precision::Infinite();
        for (int count = 32; count <= 512 && off > close; count *= 2) {
            asked();
            if (!walked(c, panels, run, reach, count)) {
                declined("a line that cannot be walked");
            }
            off = fitted(c, panels);
        }
        if (off > std::max(1e-3, 100 * close)) {
            declined("a line no curve follows");
        }
        c.tolerance = std::max(Precision::Confusion(), 1.2 * off);
        for (size_t i = 0; i < run.size(); ++i) {
            creaseOf[static_cast<size_t>(c.edges[i])] = static_cast<int>(creases.size());
            along[static_cast<size_t>(c.edges[i])] = run[i].forward;
        }
        creases.push_back(std::move(c));
    }
    // each panel's edges round it, in runs between its openings
    Skin out;
    const double near = std::clamp(1e-3 * std::abs(distance), 1e-3, 1e-2);
    for (size_t k = 0; k < panels.size(); ++k) {
        asked();
        const Panel& p = panels[k];
        std::vector<Use> uses;
        for (const int f : p.faces) {
            for (TopExp_Explorer x(face[static_cast<size_t>(f)], TopAbs_EDGE); x.More(); x.Next()) {
                const TopoDS_Edge e = TopoDS::Edge(x.Current());
                const int i = edges.FindIndex(e);
                const auto& both = sides[static_cast<size_t>(i)];
                if (both.size() == 2 && creaseOf[static_cast<size_t>(i)] < 0) {
                    // between two faces of one plane
                    continue;
                }
                if (BRep_Tool::Degenerated(e)) {
                    if (p.flat) {
                        continue;
                    }
                    declined("a face that comes to a point");
                }
                // as they run round the surface, its own normal up
                uses.push_back({i, (e.Orientation() == TopAbs_FORWARD) == (p.way > 0)});
            }
        }
        const auto end = [&](const Use& u, bool last) {
            const TopoDS_Edge e = TopoDS::Edge(edges(u.edge).Oriented(TopAbs_FORWARD));
            return last == u.forward ? TopExp::LastVertex(e) : TopExp::FirstVertex(e);
        };
        std::vector<Chain> chains;
        std::vector<bool> taken(uses.size(), false);
        for (size_t i = 0; i < uses.size(); ++i) {
            if (taken[i]) {
                continue;
            }
            std::vector<Use> loop = {uses[i]};
            taken[i] = true;
            while (!end(loop.back(), true).IsSame(end(loop.front(), false))) {
                int next = -1;
                for (size_t j = 0; j < uses.size(); ++j) {
                    if (!taken[j] && end(uses[j], false).IsSame(end(loop.back(), true))) {
                        if (next >= 0) {
                            declined("a face that touches itself");
                        }
                        next = static_cast<int>(j);
                    }
                }
                if (next < 0) {
                    declined("a face that is not closed");
                }
                taken[static_cast<size_t>(next)] = true;
                loop.push_back(uses[static_cast<size_t>(next)]);
            }
            const auto open = [&](const Use& u) { return creaseOf[static_cast<size_t>(u.edge)] < 0; };
            const auto first = std::find_if(loop.begin(), loop.end(), open);
            if (first == loop.end()) {
                Chain c;
                c.closed = true;
                c.uses = loop;
                chains.push_back(c);
                continue;
            }
            std::rotate(loop.begin(), first, loop.end());
            Chain c;
            for (const Use& u : loop) {
                if (!open(u)) {
                    c.uses.push_back(u);
                }
                else if (!c.uses.empty()) {
                    chains.push_back(c);
                    c.uses.clear();
                }
            }
            if (!c.uses.empty()) {
                chains.push_back(c);
            }
        }
        // the edges one line lies beside, one use of it, run as it runs
        for (Chain& c : chains) {
            std::vector<Use> once;
            const auto same = [&](const Use& a, const Use& b) {
                return a.edge != b.edge && creaseOf[static_cast<size_t>(a.edge)] == creaseOf[static_cast<size_t>(b.edge)];
            };
            for (const Use& u : c.uses) {
                if (once.empty() || !same(once.back(), u)) {
                    once.push_back(u);
                }
            }
            if (c.closed && once.size() > 1 && same(once.front(), once.back())) {
                once.pop_back();
            }
            for (Use& u : once) {
                u.forward = u.forward == along[static_cast<size_t>(u.edge)];
            }
            c.uses = std::move(once);
        }
        for (Chain& c : chains) {
            for (const Use& u : c.uses) {
                const int i = creaseOf[static_cast<size_t>(u.edge)];
                const Crease& line = creases[static_cast<size_t>(i)];
                c.creases.push_back(i);
                const size_t s = u.forward ? line.first : line.last, e = u.forward ? line.last : line.first;
                c.spans.push_back({line.at[s], line.at[e]});
            }
            const size_t count = c.uses.size();
            for (size_t i = 0; i + (c.closed ? 0 : 1) < count; ++i) {
                const size_t j = (i + 1) % count;
                const Crease& a = creases[static_cast<size_t>(c.creases[i])];
                const Crease& b = creases[static_cast<size_t>(c.creases[j])];
                if (a.closed) {
                    break;
                }
                double wa = 0, wb = 0;
                if (!cornerOf(a, static_cast<size_t>(a.side(static_cast<int>(k))), c.uses[i].forward, b,
                              static_cast<size_t>(b.side(static_cast<int>(k))), c.uses[j].forward, near, wa, wb)) {
                    declined("a corner whose lines do not cross");
                }
                c.spans[i][1] = wa;
                c.spans[j][0] = wb;
            }
            if (!c.closed) {
                // on past its lines, straight, to the border
                for (const bool last : {false, true}) {
                    const size_t i = last ? count - 1 : 0;
                    const Crease& a = creases[static_cast<size_t>(c.creases[i])];
                    const bool front = last != c.uses[i].forward;
                    const double w = front ? a.at.front() : a.at.back();
                    c.spans[i][last ? 1 : 0] = w;
                    gp_Pnt2d q;
                    gp_Vec2d way;
                    a.on[static_cast<size_t>(a.side(static_cast<int>(k)))]->D1(w, q, way);
                    (last ? c.out : c.in) = leaving(q, front ? way.Reversed() : way, p.box);
                }
            }
        }
        joinEnds(chains, creases, static_cast<int>(k));
        for (const Chain& c : chains) {
            for (size_t i = 0; i < c.uses.size(); ++i) {
                const double by = c.spans[i][1] - c.spans[i][0];
                if ((c.uses[i].forward ? by : -by) < 1e-5) {
                    declined("an edge the offset leaves none of");
                }
            }
        }
        Maker maker(p, creases, static_cast<int>(k));
        const TopoDS_Face made = maker.face(chains);
        if (!BRepCheck_Analyzer(made).IsValid()) {
            declined("a face whose lines cross");
        }
        out.faces.emplace_back(p.faces, made);
        out.edges.insert(out.edges.end(), maker.made.begin(), maker.made.end());
    }
    return out;
}

bool creaseLost(const TopoDS_Shape& solid, const std::vector<bool>& opened)
{
    ShapeMap faces;
    TopExp::MapShapes(solid, TopAbs_FACE, faces);
    // each edge's faces kept, as the solid turns them
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> edges;
    std::vector<std::vector<TopoDS_Face>> sides(1);
    for (TopExp_Explorer x(solid, TopAbs_FACE); x.More(); x.Next()) {
        const size_t f = static_cast<size_t>(faces.FindIndex(x.Current()));
        if (f < opened.size() && opened[f]) {
            continue;
        }
        for (TopExp_Explorer e(x.Current(), TopAbs_EDGE); e.More(); e.Next()) {
            const size_t i = static_cast<size_t>(edges.Add(e.Current()));
            if (i >= sides.size()) {
                sides.resize(i + 1);
            }
            sides[i].push_back(TopoDS::Face(x.Current()));
        }
    }
    const auto normal = [](const TopoDS_Edge& e, const TopoDS_Face& f, double part, gp_Vec& n) {
        double a = 0, b = 0;
        const occ::handle<Geom2d_Curve> on = BRep_Tool::CurveOnSurface(e, f, a, b);
        TopLoc_Location loc;
        const occ::handle<Geom_Surface> s = BRep_Tool::Surface(f, loc);
        if (on.IsNull() || s.IsNull()) {
            return false;
        }
        const gp_Pnt2d uv = on->Value(a + (b - a) * part);
        gp_Pnt p;
        gp_Vec du, dv;
        s->D1(uv.X(), uv.Y(), p, du, dv);
        n = du.Crossed(dv);
        if (n.Magnitude() < 1e-12) {
            return false;
        }
        n.Transform(loc.Transformation());
        if (f.Orientation() == TopAbs_REVERSED) {
            n.Reverse();
        }
        return true;
    };
    constexpr double DEGREE = M_PI / 180.0;
    for (size_t i = 1; i < sides.size(); ++i) {
        const TopoDS_Edge e = TopoDS::Edge(edges(static_cast<int>(i)));
        if (sides[i].size() != 2 || sides[i][0].IsSame(sides[i][1]) || BRep_Tool::Degenerated(e)) {
            continue;
        }
        double least = M_PI, most = 0;
        for (int k = 0; k <= 16; ++k) {
            gp_Vec a, b;
            if (normal(e, sides[i][0], k / 16.0, a) && normal(e, sides[i][1], k / 16.0, b)) {
                const double angle = a.Angle(b);
                least = std::min(least, angle);
                most = std::max(most, angle);
            }
        }
        if ((least < 1.0 * DEGREE && most > 3.0 * DEGREE) || most > KNIFE) {
            return true;
        }
    }
    return false;
}

}  // namespace cad_occt
