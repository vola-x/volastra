// SPDX-License-Identifier: LGPL-2.1-or-later
//
// See meet.h. Coarse triangles tell which faces cross, the surfaces themselves
// whether they do at an angle there (a laminate on its hull crosses it to and
// fro by hairs, along it), and only those are intersected exactly: the two
// surfaces, and what comes of it trimmed to both faces here. OCCT's section does
// the same and more (each edge with each face), at three times the cost, and is
// asked only where a line was not followed to its end.
#include "cad-occt/cpp/meet.h"
#include "cad-occt/cpp/surfaces.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <limits>
#include <map>
#include <memory>
#include <numeric>
#include <set>
#include <tuple>
#include <thread>
#include <type_traits>
#include <unordered_map>

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <Geom2dAdaptor_Curve.hxx>
#include <Geom2d_Curve.hxx>
#include <GeomConvert_ApproxCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_Curve.hxx>
#include <IntTools_Context.hxx>
#include <IntTools_Curve.hxx>
#include <IntTools_FaceFace.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Poly_Triangulation.hxx>
#include <Precision.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Vertex.hxx>
#include <gp_Trsf.hxx>
#include <gp_Vec.hxx>
#include <gp_XY.hxx>
#include <gp_XYZ.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

// Faces that meet at less than this (its sine, some two degrees) lie along
// each other: where one passes the other is anywhere within what they were
// fitted to.
constexpr double ALONG = 0.035;
// A line on an edge of either face draws nothing new (mm).
constexpr double ON_EDGE = 1e-2;
// How far a line drawn may be from the one worked out (mm), and the poles it has
// before it is worth making another with fewer.
constexpr double DRAWN_TO = 5e-4;
constexpr int MANY_POLES = 24;

double since(std::chrono::steady_clock::time_point t)
{
    return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t).count();
}

// `work(i)`, or `work(i, t)` for one that keeps something by thread.
template <typename F>
void on_threads(int n, int threads, F&& work)
{
    threads = std::max(1, std::min(threads, n));
    std::atomic<int> next {0};
    auto run = [&](int t) {
        for (int i = next++; i < n; i = next++) {
            if constexpr (std::is_invocable_v<F, int, int>) {
                work(i, t);
            }
            else {
                work(i);
            }
        }
    };
    std::vector<std::thread> pool;
    for (int t = 1; t < threads; ++t) {
        pool.emplace_back(run, t);
    }
    run(0);
    for (std::thread& t : pool) {
        t.join();
    }
}

struct Box {
    std::array<double, 3> lo {1e300, 1e300, 1e300}, hi {-1e300, -1e300, -1e300};

    void add(const gp_XYZ& p)
    {
        for (int k = 0; k < 3; ++k) {
            lo[k] = std::min(lo[k], p.Coord(k + 1));
            hi[k] = std::max(hi[k], p.Coord(k + 1));
        }
    }
    void add(const Box& b)
    {
        for (int k = 0; k < 3; ++k) {
            lo[k] = std::min(lo[k], b.lo[k]);
            hi[k] = std::max(hi[k], b.hi[k]);
        }
    }
    bool apart(const Box& b) const
    {
        for (int k = 0; k < 3; ++k) {
            if (lo[k] > b.hi[k] || b.lo[k] > hi[k]) {
                return true;
            }
        }
        return false;
    }
};

struct Triangle {
    std::array<gp_XYZ, 3> p;
    std::array<gp_XY, 3> uv;
    gp_XYZ n;
    Box box;
    int face = 0;
};

void put_triangle(std::vector<Triangle>& out, Triangle one)
{
    one.n = (one.p[1] - one.p[0]).Crossed(one.p[2] - one.p[0]);
    const double twice = one.n.Modulus();
    if (twice > 1e-12) {
        for (const gp_XYZ& p : one.p) {
            one.box.add(p);
        }
        one.n /= twice;
        out.push_back(one);
    }
}

// Whether a mesh of the face costs many times a grid of its surface.
bool is_freeform(const BRepAdaptor_Surface& s)
{
    switch (s.GetType()) {
    case GeomAbs_BezierSurface:
    case GeomAbs_BSplineSurface:
    case GeomAbs_SurfaceOfRevolution:
    case GeomAbs_SurfaceOfExtrusion:
    case GeomAbs_OffsetSurface:
    case GeomAbs_OtherSurface:
        return true;
    default:
        return false;
    }
}

// The face's surface as a grid of triangles within `off` of it, its trimming
// left aside: what crosses it past its rim is told apart where it is asked.
void grid_of(const BRepAdaptor_Surface& s, int face, double off, std::vector<Triangle>& out)
{
    constexpr int MOST = 64;
    const double u0 = s.FirstUParameter(), v0 = s.FirstVParameter();
    const double wide = s.LastUParameter() - u0, high = s.LastVParameter() - v0;
    // by the finest there may be: each place worked out once
    std::vector<gp_XYZ> at((MOST + 1) * (MOST + 1));
    std::vector<char> known(at.size(), 0);
    const auto place = [&](int i, int j) -> const gp_XYZ& {
        const int k = i * (MOST + 1) + j;
        if (!known[k]) {
            known[k] = 1;
            at[k] = s.Value(u0 + wide * i / MOST, v0 + high * j / MOST).XYZ();
        }
        return at[k];
    };
    // as many steps each way as follow it
    int nu = 8, nv = 8;
    const auto strays = [&](bool along_u) {
        const int du = MOST / nu, dv = MOST / nv;
        double most = 0;
        for (int i = 0; i < MOST; i += du) {
            for (int j = 0; j < MOST; j += dv) {
                const gp_XYZ& mid = along_u ? place(i + du / 2, j) : place(i, j + dv / 2);
                const gp_XYZ& end = along_u ? place(i + du, j) : place(i, j + dv);
                most = std::max(most, (mid - (place(i, j) + end) / 2).Modulus());
            }
        }
        return most;
    };
    while (nu < MOST && strays(true) > off) {
        nu *= 2;
    }
    while (nv < MOST && strays(false) > off) {
        nv *= 2;
    }
    for (int i = 0; i < nu; ++i) {
        for (int j = 0; j < nv; ++j) {
            const auto corner = [&](Triangle& t, int k, int a, int b) {
                t.p[k] = place((i + a) * MOST / nu, (j + b) * MOST / nv);
                t.uv[k] = gp_XY(u0 + wide * (i + a) / nu, v0 + high * (j + b) / nv);
            };
            for (const bool low : {true, false}) {
                Triangle one;
                one.face = face;
                corner(one, 0, 0, 0);
                corner(one, 1, 1, low ? 0 : 1);
                corner(one, 2, low ? 1 : 0, 1);
                put_triangle(out, one);
            }
        }
    }
}

// The triangles of a body's faces asked for (`which`, 1-based), where it is
// placed.
std::vector<Triangle> triangles_of(const std::vector<TopoDS_Face>& faces, const std::vector<char>& which, double size)
{
    const double off = std::clamp(size * 1e-3, 0.01, 2.0);
    std::vector<Triangle> out;
    TopoDS_Compound asked;
    BRep_Builder().MakeCompound(asked);
    std::vector<int> number;
    for (size_t f = 1; f < faces.size(); ++f) {
        if (!which[f]) {
            continue;
        }
        const BRepAdaptor_Surface surface(faces[f]);
        if (is_freeform(surface)) {
            grid_of(surface, static_cast<int>(f), off, out);
            continue;
        }
        BRep_Builder().Add(asked, faces[f]);
        number.push_back(static_cast<int>(f));
    }
    // the engine's own shape is never written into
    TopoDS_Shape copy = asked;
    if (!number.empty()) {
        copy = BRepBuilderAPI_Copy(asked, false, false).Shape();
        BRepMesh_IncrementalMesh(copy, off, false, 0.35, false);
    }
    size_t at_face = 0;
    for (TopoDS_Iterator it(copy); it.More() && at_face < number.size(); it.Next(), ++at_face) {
        TopLoc_Location loc;
        const occ::handle<Poly_Triangulation> tri = BRep_Tool::Triangulation(TopoDS::Face(it.Value()), loc);
        if (tri.IsNull() || !tri->HasUVNodes()) {
            continue;
        }
        const gp_Trsf& at = loc.Transformation();
        for (int t = 1; t <= tri->NbTriangles(); ++t) {
            int n[3];
            tri->Triangle(t).Get(n[0], n[1], n[2]);
            Triangle one;
            one.face = number[at_face];
            for (int k = 0; k < 3; ++k) {
                one.p[k] = tri->Node(n[k]).Transformed(at).XYZ();
                one.uv[k] = tri->UVNode(n[k]).XY();
            }
            put_triangle(out, one);
        }
    }
    return out;
}

// The line two triangles go through each other along, by its two ends in the
// parameters of each. Where a side goes through is where that line ends, on
// an edge of the face as often as not.
bool through(const Triangle& s, const Triangle& t, std::array<gp_XY, 2>& on_s, std::array<gp_XY, 2>& on_t)
{
    int ends = 0;
    const auto sides = [&ends](const Triangle& a, const Triangle& b, std::array<gp_XY, 2>& on_a, std::array<gp_XY, 2>& on_b) {
        for (int i = 0; i < 3; ++i) {
            const gp_XYZ &p = a.p[i], &q = a.p[(i + 1) % 3];
            const double dp = (p - b.p[0]).Dot(b.n), dq = (q - b.p[0]).Dot(b.n);
            if (dp * dq > 0 || dp == dq) {
                continue;
            }
            const double k = dp / (dp - dq);
            const gp_XYZ x = p + (q - p) * k;
            double w[3], all = 0;
            bool in = true;
            for (int j = 0; j < 3 && in; ++j) {
                w[j] = (b.p[(j + 2) % 3] - b.p[(j + 1) % 3]).Crossed(x - b.p[(j + 1) % 3]).Dot(b.n);
                in = w[j] >= 0;
                all += w[j];
            }
            if (in && all > 0) {
                const int end = std::min(ends++, 1);
                on_a[end] = a.uv[i] + (a.uv[(i + 1) % 3] - a.uv[i]) * k;
                on_b[end] = (b.uv[0] * w[0] + b.uv[1] * w[1] + b.uv[2] * w[2]) / all;
            }
        }
    };
    sides(s, t, on_s, on_t);
    sides(t, s, on_t, on_s);
    if (ends == 1) {
        on_s[1] = on_s[0];
        on_t[1] = on_t[0];
    }
    return ends > 0;
}

bool normal_at(const BRepAdaptor_Surface& s, const gp_XY& uv, gp_Vec& n)
{
    gp_Pnt p;
    gp_Vec du, dv;
    s.D1(uv.X(), uv.Y(), p, du, dv);
    n = du.Crossed(dv);
    const double size = n.Magnitude();
    if (size < 1e-12) {
        return false;
    }
    n /= size;
    return true;
}

Box box_of(const TopoDS_Shape& s)
{
    Bnd_Box bb;
    if (!s.IsNull()) {
        BRepBndLib::AddClose(s, bb);
    }
    Box out;
    if (!bb.IsVoid()) {
        double c[6];
        bb.Get(c[0], c[1], c[2], c[3], c[4], c[5]);
        out.add(gp_XYZ(c[0], c[1], c[2]));
        out.add(gp_XYZ(c[3], c[4], c[5]));
    }
    return out;
}

// A body's faces, 1-based as they are numbered, with what tells whether a place is
// within each: made once, for all that ask on every thread.
struct Faces {
    std::vector<TopoDS_Face> of;
    std::vector<Box> around;

    explicit Faces(const TopoDS_Shape& body)
    {
        ShapeMap map;
        TopExp::MapShapes(body, TopAbs_FACE, map);
        of.resize(map.Extent() + 1);
        around.resize(map.Extent() + 1);
        rims_ = std::vector<Rim>(map.Extent() + 1);
        for (int f = 1; f <= map.Extent(); ++f) {
            of[f] = TopoDS::Face(map(f));
            around[f] = box_of(of[f]);
        }
    }

    // Whether the place is within the face; none near its rim.
    std::optional<bool> surely_within(int f, const gp_XY& uv) const { return quick(f).has(uv); }
    // The same, and not on its rim, exactly.
    bool within(int f, const gp_XY& uv) const
    {
        if (const std::optional<bool> sure = surely_within(f, uv)) {
            return *sure;
        }
        // (OCCT's changes itself as it answers, and takes half a second to make
        // for a hull met by hundreds of others: only near the rim)
        const Rim& r = rims_[f];
        const std::lock_guard<std::mutex> one_at_a_time(r.lock);
        if (!r.exact) {
            r.exact = std::make_unique<BRepTopAdaptor_FClass2d>(of[f], 1e-7);
        }
        return r.exact->Perform(uv) == TopAbs_IN;
    }

    // The same by the polygon its rim is followed by: near the rim the exact
    // answer costs a hundred times this, and only says "on it".
    bool within_polygon(int f, const gp_XY& uv) const { return quick(f).in_polygon(uv); }

private:
    const Trimmed& quick(int f) const
    {
        const Rim& r = rims_[f];
        std::call_once(r.once, [&] { r.quick = std::make_unique<const Trimmed>(of[f]); });
        return *r.quick;
    }

    struct Rim {
        mutable std::once_flag once;
        mutable std::unique_ptr<const Trimmed> quick;
        mutable std::mutex lock;
        mutable std::unique_ptr<BRepTopAdaptor_FClass2d> exact;
    };
    std::vector<Rim> rims_;
};

// A face as a place is asked of it, made once for all that ask on one thread.
struct Asked {
    Asked(const Faces& all, int f)
        : surface(all.of[f], false)
        , faces(all)
        , face(f)
    {
    }

    // Whether the place is within the face and off its rim.
    bool inside(const gp_XY& uv)
    {
        gp_Pnt p;
        gp_Vec du, dv;
        surface.D1(uv.X(), uv.Y(), p, du, dv);
        const double lu = du.Magnitude(), lv = dv.Magnitude();
        if (lu < 1e-12 || lv < 1e-12) {
            return false;
        }
        // as far each way as is on an edge, by how the face is stretched there
        const gp_XY u(ON_EDGE / lu, 0), v(0, ON_EDGE / lv);
        const std::array<gp_XY, 5> places {uv, uv + u, uv - u, uv + v, uv - v};
        return std::all_of(places.begin(), places.end(), [&](const gp_XY& at) { return faces.within_polygon(face, at); });
    }

    BRepAdaptor_Surface surface;
    const Faces& faces;
    int face;
};

// From a place on each near it, to where the two surfaces are one: each step
// the least that brings their tangent planes together. False where they are
// never, or along each other there.
bool meet_at(const BRepAdaptor_Surface& a, const BRepAdaptor_Surface& b, gp_XY& on_a, gp_XY& on_b)
{
    for (int step = 0; step < 12; ++step) {
        gp_Pnt pa, pb;
        gp_Vec au, av, bu, bv;
        a.D1(on_a.X(), on_a.Y(), pa, au, av);
        b.D1(on_b.X(), on_b.Y(), pb, bu, bv);
        const gp_Vec na = au.Crossed(av), nb = bu.Crossed(bv);
        const double sa = na.Magnitude(), sb = nb.Magnitude();
        if (sa < 1e-12 || sb < 1e-12) {
            return false;
        }
        const gp_Vec ua = na / sa, ub = nb / sb;
        const double cosine = ua.Dot(ub), sine2 = 1 - cosine * cosine;
        if (sine2 < ALONG * ALONG) {
            return false;
        }
        const gp_Vec off(pa, pb);
        if (off.Magnitude() < 1e-6) {
            return true;
        }
        // the point of both planes nearest the middle of the two
        const gp_XYZ middle = (pa.XYZ() + pb.XYZ()) / 2;
        const double da = ua.XYZ().Dot(pa.XYZ() - middle), db = ub.XYZ().Dot(pb.XYZ() - middle);
        const gp_XYZ to = middle + ua.XYZ() * ((da - cosine * db) / sine2) + ub.XYZ() * ((db - cosine * da) / sine2);
        const auto go = [&](const gp_Pnt& p, const gp_Vec& du, const gp_Vec& dv, const gp_Vec& n, double size, gp_XY& uv) {
            const gp_Vec d(to - p.XYZ());
            uv += gp_XY(d.Crossed(dv).Dot(n), du.Crossed(d).Dot(n)) / size;
        };
        go(pa, au, av, ua, sa, on_a);
        go(pb, bu, bv, ub, sb, on_b);
        const auto within = [](const BRepAdaptor_Surface& s, const gp_XY& uv) {
            const double u0 = s.FirstUParameter(), u1 = s.LastUParameter();
            const double v0 = s.FirstVParameter(), v1 = s.LastVParameter();
            const double u = (u1 - u0) * 0.05, v = (v1 - v0) * 0.05;
            return uv.X() > u0 - u && uv.X() < u1 + u && uv.Y() > v0 - v && uv.Y() < v1 + v;
        };
        if (!within(a, on_a) || !within(b, on_b)) {
            return false;
        }
    }
    return false;
}

// Triangles by where they are, halved and halved again: those near one are found
// without a look at the rest, however long some of them are.
class Tree {
public:
    explicit Tree(std::vector<const Triangle*> all)
        : all_(std::move(all))
    {
        if (!all_.empty()) {
            build(0, all_.size());
        }
    }

    template <typename F>
    void near(const Box& box, F&& take) const
    {
        if (!nodes_.empty()) {
            near(0, box, take);
        }
    }

private:
    static constexpr size_t FEW = 8;
    struct Node {
        Box box;
        size_t from, to;  // of `all_`
        size_t second = 0;  // the other half's node, the first's the next; none where not halved
    };

    void build(size_t from, size_t to)
    {
        const size_t at = nodes_.size();
        nodes_.push_back({Box(), from, to});
        Box box;
        for (size_t i = from; i < to; ++i) {
            box.add(all_[i]->box);
        }
        nodes_[at].box = box;
        if (to - from <= FEW) {
            return;
        }
        int k = 0;
        for (int i : {1, 2}) {
            k = box.hi[i] - box.lo[i] > box.hi[k] - box.lo[k] ? i : k;
        }
        const size_t half = (from + to) / 2;
        std::nth_element(all_.begin() + static_cast<long>(from),
                         all_.begin() + static_cast<long>(half),
                         all_.begin() + static_cast<long>(to),
                         [k](const Triangle* a, const Triangle* b) {
                             return a->box.lo[k] + a->box.hi[k] < b->box.lo[k] + b->box.hi[k];
                         });
        build(from, half);
        nodes_[at].second = nodes_.size();
        build(half, to);
    }

    template <typename F>
    void near(size_t at, const Box& box, F&& take) const
    {
        const Node& n = nodes_[at];
        if (n.box.apart(box)) {
            return;
        }
        if (n.second != 0) {
            near(at + 1, box, take);
            near(n.second, box, take);
            return;
        }
        for (size_t i = n.from; i < n.to; ++i) {
            if (!all_[i]->box.apart(box)) {
                take(*all_[i]);
            }
        }
    }

    std::vector<const Triangle*> all_;
    std::vector<Node> nodes_;
};

// The triangles of two bodies near each other, to be asked where they cross.
struct Close {
    std::vector<const Triangle*> a;
    std::unique_ptr<const Tree> b;

    Close(const std::vector<Triangle>& of_a, const std::vector<Triangle>& of_b, const Box& box_a, const Box& box_b)
    {
        for (const Triangle& t : of_a) {
            if (!t.box.apart(box_b)) {
                a.push_back(&t);
            }
        }
        std::vector<const Triangle*> in_b;
        for (const Triangle& t : of_b) {
            if (!t.box.apart(box_a)) {
                in_b.push_back(&t);
            }
        }
        b = std::make_unique<const Tree>(std::move(in_b));
    }
};

// The faces of two bodies that cross at an angle, by the first's triangles
// `from` to `to`.
std::set<std::pair<int, int>>
crossing_faces(const Close& close, size_t from, size_t to, const Faces& faces_a, const Faces& faces_b)
{
    constexpr int EXACTLY = 4;
    std::map<std::pair<int, int>, int> asked;
    std::map<int, Asked> asked_a, asked_b;
    std::set<std::pair<int, int>> out;
    for (size_t i = from; i < to; ++i) {
        const Triangle& s = *close.a[i];
        close.b->near(s.box, [&](const Triangle& t) {
            std::array<gp_XY, 2> on_s, on_t;
            if (std::abs(s.n.Dot(t.n)) > 1 - 1e-5 || out.count({s.face, t.face}) != 0 || !through(s, t, on_s, on_t)) {
                return;
            }
            Asked& fa = asked_a.try_emplace(s.face, faces_a, s.face).first->second;
            Asked& fb = asked_b.try_emplace(t.face, faces_b, t.face).first->second;
            // the triangles are only near the faces: where these do meet (a grid
            // goes on past its face's rim, which the line may cross)
            for (const double k : {0.5, 0.1, 0.9}) {
                gp_XY p = on_s[0] + (on_s[1] - on_s[0]) * k, q = on_t[0] + (on_t[1] - on_t[0]) * k;
                if (!meet_at(fa.surface, fb.surface, p, q)) {
                    return;
                }
                if (!fa.inside(p) || !fb.inside(q)) {
                    continue;
                }
                // by the polygons it is: so near a rim that they may be wrong, the
                // rim itself is asked, a few times. Faces that only touch there
                // would ask it at every triangle, and those that cross are told to
                // somewhere else along the line
                const std::optional<bool> in_a = faces_a.surely_within(s.face, p), in_b = faces_b.surely_within(t.face, q);
                if (!in_a || !in_b) {
                    int& times = asked[{s.face, t.face}];
                    if (times >= EXACTLY || (++times, !faces_a.within(s.face, p) || !faces_b.within(t.face, q))) {
                        continue;
                    }
                }
                out.insert({s.face, t.face});
                return;
            }
        });
    }
    return out;
}

// Whether the place is on the edge.
bool on_edge(const gp_Pnt& p, const Steps& rim, double near_by)
{
    if (rim.box.Distance(Bnd_Box(p, p)) > near_by || !rim.passes(p.XYZ(), near_by)) {
        return false;
    }
    const BRepExtrema_DistShapeShape off(BRepBuilderAPI_MakeVertex(p).Vertex(), rim.curve.Edge());
    return off.IsDone() && off.Value() < near_by;
}

// Whether a line of both faces is worth drawing: they meet at an angle along
// it, and it lies on no edge of either.
bool drawn(const TopoDS_Edge& e, const TopoDS_Face& a, const TopoDS_Face& b, const std::vector<const Steps*>& rims)
{
    const BRepAdaptor_Curve c(e);
    const double first = c.FirstParameter(), last = c.LastParameter();
    if (GCPnts_AbscissaPoint::Length(c, first, last) < ON_EDGE) {
        return false;
    }
    const BRepAdaptor_Surface sa(a, false), sb(b, false);
    double f, l;
    const occ::handle<Geom2d_Curve> ca = BRep_Tool::CurveOnSurface(e, a, f, l);
    const occ::handle<Geom2d_Curve> cb = BRep_Tool::CurveOnSurface(e, b, f, l);
    if (ca.IsNull() || cb.IsNull()) {
        return false;
    }
    int along = 0, there = 0;
    for (double k : {0.11, 0.37, 0.5, 0.71, 0.93}) {
        const double u = first + (last - first) * k;
        gp_Vec na, nb;
        if (!normal_at(sa, ca->Value(u).XY(), na) || !normal_at(sb, cb->Value(u).XY(), nb)
            || na.Crossed(nb).Magnitude() < ALONG) {
            ++along;
        }
        const gp_Pnt p = c.Value(u);
        there += std::any_of(rims.begin(), rims.end(), [&](const Steps* rim) { return on_edge(p, *rim, ON_EDGE); });
    }
    return along < 3 && there < 4;
}

// A line as light as a drawing needs: OCCT follows it to a ten-millionth, at up
// to a thousand poles, and what hides it costs by the pole.
occ::handle<Geom_Curve> lighter(const occ::handle<Geom_Curve>& c)
{
    const occ::handle<Geom_BSplineCurve> fine = occ::down_cast<Geom_BSplineCurve>(c);
    if (fine.IsNull() || fine->NbPoles() <= MANY_POLES) {
        return c;
    }
    try {
        const GeomConvert_ApproxCurve less(c, DRAWN_TO, GeomAbs_C1, 100, 8);
        if (less.HasResult() && less.MaxError() <= DRAWN_TO && less.Curve()->NbPoles() < fine->NbPoles()) {
            return less.Curve();
        }
    }
    catch (const Standard_Failure&) {
        // as it is
    }
    return c;
}

// How much of a face there is to intersect.
long fineness(const TopoDS_Face& f)
{
    const BRepAdaptor_Surface s(f, false);
    if (s.GetType() == GeomAbs_BSplineSurface) {
        return static_cast<long>(s.NbUPoles()) * s.NbVPoles();
    }
    return is_freeform(s) ? 100 : 1;
}

// What one thread keeps of the faces it is given, one face being met by many.
struct Desk {
    struct Side {
        Side(const Faces& all, int f)
            : face(all.of[f])
            , faces(all)
            , number(f)
        {
            for (TopExp_Explorer ex(face, TopAbs_EDGE); ex.More(); ex.Next()) {
                const TopoDS_Edge& e = TopoDS::Edge(ex.Current());
                if (!BRep_Tool::Degenerated(e)) {
                    rims.emplace_back(e);
                }
            }
        }
        TopoDS_Face face;
        const Faces& faces;
        int number;
        std::vector<Steps> rims;

        // Whether a stretch between two places it comes to the rim at is within,
        // by the first place of it that is told at once.
        bool within(const Geom2d_Curve& on, double from, double to) const
        {
            for (const double k : {0.5, 0.25, 0.75, 0.1, 0.9}) {
                if (const std::optional<bool> sure = faces.surely_within(number, on.Value(from + (to - from) * k).XY())) {
                    return *sure;
                }
            }
            return faces.within(number, on.Value(0.5 * (from + to)).XY());
        }
    };

    Side& side(const Faces& faces, int f)
    {
        std::unique_ptr<Side>& it = sides[{&faces, f}];
        if (!it) {
            it = std::make_unique<Side>(faces, f);
        }
        return *it;
    }

    std::map<std::pair<const Faces*, int>, std::unique_ptr<Side>> sides;
    occ::handle<IntTools_Context> context = new IntTools_Context;
};

std::vector<const Steps*> rims_of(const Desk::Side& a, const Desk::Side& b)
{
    std::vector<const Steps*> out;
    for (const Desk::Side* side : {&a, &b}) {
        for (const Steps& rim : side->rims) {
            out.push_back(&rim);
        }
    }
    return out;
}

// The lines two faces go through each other along, by OCCT's section: for the few
// the surfaces alone do not tell.
std::vector<TopoDS_Edge> lines_by_boolean(const Desk::Side& of_a, const Desk::Side& of_b)
{
    const TopoDS_Face &a = of_a.face, &b = of_b.face;
    const std::vector<const Steps*> rims = rims_of(of_a, of_b);
    std::vector<TopoDS_Edge> out;
    BRepAlgoAPI_Section section(a, b, false);
    section.ComputePCurveOn1(true);
    section.ComputePCurveOn2(true);
    section.Approximation(true);
    section.SetNonDestructive(true);
    section.Build();
    if (!section.IsDone()) {
        return out;
    }
    ShapeMap edges;
    TopExp::MapShapes(section.Shape(), TopAbs_EDGE, edges);
    if (edges.IsEmpty()) {
        return out;
    }
    for (int k = 1; k <= edges.Extent(); ++k) {
        const TopoDS_Edge& e = TopoDS::Edge(edges(k));
        if (!BRep_Tool::Degenerated(e) && drawn(e, a, b, rims)) {
            out.push_back(e);
        }
    }
    return out;
}

// The lines two faces go through each other along: where their surfaces do,
// trimmed to both. None where OCCT's section must tell.
std::optional<std::vector<TopoDS_Edge>> lines_of(Desk& desk, Desk::Side& of_a, Desk::Side& of_b)
{
    const TopoDS_Face &a = of_a.face, &b = of_b.face;
    IntTools_FaceFace both;
    both.SetContext(desk.context);
    both.SetParameters(true, true, true, 1e-7);
    both.Perform(a, b, false);
    if (!both.IsDone()) {
        return std::nullopt;
    }
    std::vector<TopoDS_Edge> out;
    if (both.TangentFaces()) {
        return out;
    }
    both.PrepareLines3D(false);
    const std::vector<const Steps*> rims = rims_of(of_a, of_b);
    std::vector<Steps> had;
    std::vector<gp_Pnt> ends, loose;
    const BRep_Builder builder;
    for (const IntTools_Curve& line : both.Lines()) {
        const occ::handle<Geom2d_Curve>&on_a = line.FirstCurve2d(), &on_b = line.SecondCurve2d();
        if (line.Curve().IsNull() || on_a.IsNull() || on_b.IsNull()
            || (!line.HasBounds() && !line.Curve()->IsPeriodic())) {
            return std::nullopt;
        }
        const double first = line.Curve()->FirstParameter();
        const double last = line.HasBounds() ? line.Curve()->LastParameter() : first + line.Curve()->Period();
        const occ::handle<Geom_Curve> curve = lighter(line.Curve());
        // (what hides it asks whether a face it lies on is before it by more than
        // this: too little, and a hull hides the line drawn on it)
        const double room = std::max(2 * (line.Tolerance() + DRAWN_TO), 2e-3);
        const auto edge = [&](double from, double to) {
            TopoDS_Edge e;
            builder.MakeEdge(e, curve, room);
            builder.UpdateEdge(e, on_a, a, room);
            builder.UpdateEdge(e, on_b, b, room);
            TopoDS_Vertex ends[2];
            builder.MakeVertex(ends[0], curve->Value(from), room);
            if (curve->Value(from).Distance(curve->Value(to)) <= 1e-7) {
                ends[1] = ends[0];
            }
            else {
                builder.MakeVertex(ends[1], curve->Value(to), room);
            }
            builder.Add(e, ends[0].Oriented(TopAbs_FORWARD));
            builder.Add(e, ends[1].Oriented(TopAbs_REVERSED));
            builder.Range(e, from, to);
            return e;
        };
        // cut where it comes to an edge of either, each stretch between is of both
        // faces or it is not
        const TopoDS_Edge whole = edge(first, last);
        Steps steps(whole);
        std::vector<double> cuts {first, last};
        for (Desk::Side* side : {&of_a, &of_b}) {
            for (Steps& rim : side->rims) {
                if (!steps.box.IsOut(rim.box)) {
                    steps.meets(rim, ON_EDGE, cuts);
                }
            }
        }
        std::sort(cuts.begin(), cuts.end());
        std::vector<std::pair<double, double>> kept;
        for (size_t k = 0; k + 1 < cuts.size(); ++k) {
            const double from = cuts[k], to = cuts[k + 1];
            // (along an edge of either it draws nothing new)
            if (to - from <= 1e-9 * (last - first) || !of_a.within(*on_a, from, to)
                || !of_b.within(*on_b, from, to)) {
                continue;
            }
            if (!kept.empty() && from - kept.back().second <= 1e-9 * (last - first)) {
                kept.back().second = to;
            }
            else {
                kept.emplace_back(from, to);
            }
        }
        const bool closed = curve->Value(first).Distance(curve->Value(last)) <= ON_EDGE;
        for (const auto& [from, to] : kept) {
            const TopoDS_Edge e = edge(from, to);
            Steps mine(e);
            // the surfaces' line is found twice now and then
            if (std::any_of(had.begin(), had.end(), [&](const Steps& o) { return mine.along(o, 2 * ON_EDGE); })) {
                continue;
            }
            // one that ends within both faces was not followed to its end
            for (const double at : {from, to}) {
                const gp_Pnt p = curve->Value(at);
                if (!closed && (at == first || at == last)
                    && std::none_of(rims.begin(), rims.end(), [&](const Steps* rim) { return on_edge(p, *rim, ON_EDGE); })) {
                    loose.push_back(p);
                }
                ends.push_back(p);
            }
            had.push_back(std::move(mine));
            if (drawn(e, a, b, rims)) {
                out.push_back(e);
            }
        }
    }
    for (const gp_Pnt& p : loose) {
        if (std::count_if(ends.begin(), ends.end(), [&](const gp_Pnt& q) { return p.Distance(q) <= ON_EDGE; }) < 2) {
            return std::nullopt;
        }
    }
    return out;
}

}  // namespace

int pieces_of(const BRepAdaptor_Curve& c)
{
    switch (c.GetType()) {
    case GeomAbs_Line:
        return 1;
    case GeomAbs_Circle:
    case GeomAbs_Ellipse:
        return 1 + static_cast<int>(std::abs(c.LastParameter() - c.FirstParameter()) / 0.4);
    case GeomAbs_BSplineCurve:
        return std::min(400, 4 * std::max(1, c.NbKnots() - 1));
    default:
        return 16;
    }
}

void Steps::d1(double at, gp_Pnt& q, gp_Vec& d) const
{
    curve.D1(at, q, d);
    q = gp_Pnt(seen(q.XYZ()));
    d = gp_Vec(seen(d.XYZ()));
}

Steps::Steps(const TopoDS_Edge& e, std::optional<gp_XYZ> toward)
    : curve(e)
    , flat(toward)
{
    const int n = std::min(400, 8 * pieces_of(curve));
    const double first = curve.FirstParameter(), last = curve.LastParameter();
    for (int k = 0; k <= n; ++k) {
        u.push_back(first + (last - first) * k / n);
        p.push_back(seen(curve.Value(u.back()).XYZ()));
    }
    for (int k = 0; k < n; ++k) {
        const gp_XYZ middle = seen(curve.Value(0.5 * (u[k] + u[k + 1])).XYZ());
        off.push_back(1e-3 + 2 * (middle - (p[k] + p[k + 1]) * 0.5).Modulus());
        box.Add(gp_Pnt(p[k]));
        box.Add(gp_Pnt(p[k + 1]));
        box.Add(gp_Pnt(middle));
    }
    box.Enlarge(*std::max_element(off.begin(), off.end()));
}

void Steps::meets(Steps& o, double near_by, std::vector<double>& at)
{
    const size_t had = at.size();
    const double span = u.back() - u.front();
    // the other's steps that come near any of this
    std::vector<size_t> there;
    for (size_t j = 0; j + 1 < o.p.size(); ++j) {
        Bnd_Box its;
        its.Add(gp_Pnt(o.p[j]));
        its.Add(gp_Pnt(o.p[j + 1]));
        its.Enlarge(o.off[j] + near_by);
        if (!its.IsOut(box)) {
            there.push_back(j);
        }
    }
    if (there.empty()) {
        return;
    }
    for (size_t i = 0; i + 1 < p.size(); ++i) {
        Bnd_Box mine;
        mine.Add(gp_Pnt(p[i]));
        mine.Add(gp_Pnt(p[i + 1]));
        mine.Enlarge(off[i] + near_by);
        if (mine.IsOut(o.box)) {
            continue;
        }
        for (const size_t j : there) {
            const auto apart = [&](int c) {
                const double a = std::min(p[i].Coord(c), p[i + 1].Coord(c)), b = std::max(p[i].Coord(c), p[i + 1].Coord(c));
                const double x = std::min(o.p[j].Coord(c), o.p[j + 1].Coord(c));
                const double y = std::max(o.p[j].Coord(c), o.p[j + 1].Coord(c));
                const double room = off[i] + o.off[j] + near_by;
                return a > y + room || x > b + room;
            };
            if (apart(1) || apart(2) || apart(3)) {
                continue;
            }
            // from their middles, each step the nearest of their tangents
            double s = 0.5 * (u[i] + u[i + 1]), t = 0.5 * (o.u[j] + o.u[j + 1]);
            double far = 1e300;
            for (int k = 0; k < 20; ++k) {
                gp_Pnt a, b;
                gp_Vec da, db;
                d1(s, a, da);
                o.d1(t, b, db);
                const gp_Vec w(a, b);
                const double was = far;
                far = w.Magnitude();
                if (far < 1e-6 || std::abs(was - far) < 1e-9) {
                    break;
                }
                const double aa = da.Dot(da), bb = db.Dot(db), ab = da.Dot(db), wa = w.Dot(da), wb = w.Dot(db);
                const double det = aa * bb - ab * ab;
                if (aa < 1e-24 || bb < 1e-24) {
                    break;
                }
                if (det > 1e-9 * aa * bb) {
                    s += (wa * bb - wb * ab) / det;
                    t += (wa * ab - wb * aa) / det;
                }
                else {
                    s += wa / aa;
                }
                // an end of one on the other: the nearest from there
                const double held_s = std::clamp(s, u.front(), u.back());
                const double held_t = std::clamp(t, o.u.front(), o.u.back());
                if (held_t != t) {
                    const gp_Pnt end(o.seen(o.curve.Value(held_t).XYZ()));
                    s = std::clamp(s, u.front(), u.back());
                    d1(s, a, da);
                    s += gp_Vec(a, end).Dot(da) / da.Dot(da);
                    t = held_t;
                }
                else if (held_s != s) {
                    const gp_Pnt end(seen(curve.Value(held_s).XYZ()));
                    o.d1(t, b, db);
                    t = std::clamp(t + gp_Vec(b, end).Dot(db) / db.Dot(db), o.u.front(), o.u.back());
                }
                s = std::clamp(s, u.front(), u.back());
            }
            if (far > near_by) {
                continue;
            }
            if (std::none_of(at.begin() + static_cast<long>(had), at.end(), [&](double x) {
                    return std::abs(x - s) < 1e-6 * span;
                })) {
                at.push_back(s);
            }
        }
    }
}

bool Steps::passes(const gp_XYZ& at, double near_by) const
{
    for (size_t j = 0; j + 1 < p.size(); ++j) {
        const gp_XYZ d = p[j + 1] - p[j];
        const double len = d.SquareModulus();
        const double t = len > 0 ? std::clamp((at - p[j]).Dot(d) / len, 0.0, 1.0) : 0.0;
        if ((p[j] + d * t - at).Modulus() <= off[j] + near_by) {
            return true;
        }
    }
    return false;
}

bool Steps::along(const Steps& o, double near_by) const
{
    if (box.IsOut(o.box)) {
        return false;
    }
    const size_t n = p.size() - 1;
    for (int k = 1; k < 8; ++k) {
        if (!o.passes(p[n * k / 8], near_by)) {
            return false;
        }
    }
    return true;
}

Trimmed::Trimmed(const TopoDS_Face& face)
{
    const BRepAdaptor_Surface s(face, false);
    round = {s.IsUPeriodic() ? s.UPeriod() : 0, s.IsVPeriodic() ? s.VPeriod() : 0};
    // a closed face has its seam twice, once on either side
    for (TopExp_Explorer ex(face, TopAbs_EDGE); ex.More(); ex.Next()) {
        const TopoDS_Edge& e = TopoDS::Edge(ex.Current());
        // lines inside it are no part of its rim
        if (e.Orientation() == TopAbs_INTERNAL || e.Orientation() == TopAbs_EXTERNAL) {
            continue;
        }
        double a, b;
        const occ::handle<Geom2d_Curve> c = BRep_Tool::CurveOnSurface(e, face, a, b);
        if (c.IsNull()) {
            return;
        }
        const Geom2dAdaptor_Curve kind(c, a, b);
        const int n = kind.GetType() == GeomAbs_Line ? 1
            : kind.GetType() == GeomAbs_BSplineCurve ? std::min(2000, 8 * kind.NbKnots())
                                                     : 64;
        gp_XY was = c->Value(a).XY();
        for (int i = 1; i <= n; ++i) {
            const gp_XY is = c->Value(a + (b - a) * i / n).XY();
            const gp_XY mid = c->Value(a + (b - a) * (i - 0.5) / n).XY();
            off = std::max(off, (mid - (was + is) * 0.5).Modulus());
            sides.push_back({was, is});
            was = is;
        }
    }
    told = !sides.empty();
    if (!told) {
        return;
    }
    gp_XY top(-1e300, -1e300), along(0, 0);
    for (const auto& [a, b] : sides) {
        low = {std::min({low.X(), a.X(), b.X()}), std::min({low.Y(), a.Y(), b.Y()})};
        top = {std::max({top.X(), a.X(), b.X()}), std::max({top.Y(), a.Y(), b.Y()})};
        along += gp_XY(std::abs(b.X() - a.X()), std::abs(b.Y() - a.Y()));
    }
    const gp_XY wide = top - low;
    // the ends of neighbouring edges meet to within their tolerance (of the
    // surface; of the rim where that has no end, as an extruded one: `off` with
    // it told nothing, and every place was asked of the exact rim)
    const auto extent = [](double from, double to, double rim) {
        return Precision::IsInfinite(from) || Precision::IsInfinite(to) ? rim : to - from;
    };
    off = 4 * off
        + 1e-4 * std::max(extent(s.FirstUParameter(), s.LastUParameter(), wide.X()),
                          extent(s.FirstVParameter(), s.LastVParameter(), wide.Y()));
    // each side in every band that it comes within `off` of, the bands across the
    // way the rim runs least: a long thin face's sides are all in one along it
    turned = along.X() * wide.Y() < along.Y() * wide.X();
    if (turned) {
        low = turn(low);
        top = turn(top);
        round = turn(round);
        for (auto& [a, b] : sides) {
            a = turn(a);
            b = turn(b);
        }
    }
    bands.resize(std::clamp<size_t>(sides.size() / 4, 1, 1024));
    band = std::max((top.Y() - low.Y()) / static_cast<double>(bands.size()), 1e-300);
    for (size_t k = 0; k < sides.size(); ++k) {
        const auto& [a, b] = sides[k];
        const int from = band_of(std::min(a.Y(), b.Y()) - 1.01 * off), to = band_of(std::max(a.Y(), b.Y()) + 1.01 * off);
        for (int i = from; i <= to; ++i) {
            bands[i].push_back(static_cast<int>(k));
        }
    }
}

int Trimmed::band_of(double y) const
{
    return static_cast<int>(std::clamp((y - low.Y()) / band, 0.0, static_cast<double>(bands.size() - 1)));
}

gp_XY Trimmed::beside(gp_XY p) const
{
    p = turned ? turn(p) : p;
    if (round.X() > 0) {
        p.SetX(p.X() - std::floor((p.X() - low.X()) / round.X()) * round.X());
    }
    if (round.Y() > 0) {
        p.SetY(p.Y() - std::floor((p.Y() - low.Y()) / round.Y()) * round.Y());
    }
    return p;
}

bool Trimmed::in_polygon(gp_XY p) const
{
    p = beside(p);
    if (!told) {
        return false;
    }
    bool in = false;
    for (const int k : bands[band_of(p.Y())]) {
        const auto& [a, b] = sides[k];
        if ((a.Y() > p.Y()) != (b.Y() > p.Y())
            && p.X() < a.X() + (b.X() - a.X()) * (p.Y() - a.Y()) / (b.Y() - a.Y())) {
            in = !in;
        }
    }
    return in;
}

std::optional<bool> Trimmed::has(gp_XY p) const
{
    if (!told) {
        return std::nullopt;
    }
    p = beside(p);
    bool in = false;
    for (const int k : bands[band_of(p.Y())]) {
        const auto& [a, b] = sides[k];
        const gp_XY d = b - a;
        const double len = d.SquareModulus();
        const double t = len > 0 ? std::clamp((p - a).Dot(d) / len, 0.0, 1.0) : 0.0;
        if ((a + d * t - p).SquareModulus() <= off * off) {
            return std::nullopt;
        }
        if ((a.Y() > p.Y()) != (b.Y() > p.Y()) && p.X() < a.X() + d.X() * (p.Y() - a.Y()) / d.Y()) {
            in = !in;
        }
    }
    return in;
}

struct KeptMeets::Held {
    struct Pair {
        // holds the shapes, so that their addresses stay their own
        TopoDS_Shape a, b;
        // by the faces of the two
        std::vector<std::pair<std::pair<int, int>, TopoDS_Edge>> lines;
        size_t used = 0;
    };
    // by the shapes' addresses, looked through for the places
    std::map<std::pair<const TopoDS_TShape*, const TopoDS_TShape*>, std::vector<Pair>> all;
    size_t views = 0;

    // so many views without being asked for, and two are let go
    static constexpr size_t kViews = 24;

    // An assembly's parts are put in place anew for each view: the same to the
    // last digit, and not the same object.
    static bool same_place(const TopoDS_Shape& a, const TopoDS_Shape& b)
    {
        if (a.Orientation() != b.Orientation()) {
            return false;
        }
        const gp_Trsf &x = a.Location().Transformation(), &y = b.Location().Transformation();
        for (int i = 1; i <= 3; ++i) {
            for (int j = 1; j <= 4; ++j) {
                if (x.Value(i, j) != y.Value(i, j)) {
                    return false;
                }
            }
        }
        return true;
    }

    // Its lines on the faces of these two, which are in the places its own are:
    // a curve on a face is known by the object that places the face.
    static void place(Pair& p, const TopoDS_Shape& a, const TopoDS_Shape& b)
    {
        ShapeMap was[2], is[2];
        TopExp::MapShapes(p.a, TopAbs_FACE, was[0]);
        TopExp::MapShapes(p.b, TopAbs_FACE, was[1]);
        TopExp::MapShapes(a, TopAbs_FACE, is[0]);
        TopExp::MapShapes(b, TopAbs_FACE, is[1]);
        for (auto& [f, e] : p.lines) {
            const TopoDS_Edge made = TopoDS::Edge(BRepBuilderAPI_Copy(e, false, false).Shape());
            for (int side : {0, 1}) {
                const int at = side == 0 ? f.first : f.second;
                double first, last;
                const occ::handle<Geom2d_Curve> on = BRep_Tool::CurveOnSurface(e, TopoDS::Face(was[side](at)), first, last);
                if (!on.IsNull()) {
                    BRep_Builder().UpdateEdge(made, on, TopoDS::Face(is[side](at)), BRep_Tool::Tolerance(e));
                }
            }
            e = made;
        }
        p.a = a;
        p.b = b;
    }

    Pair* find(const TopoDS_Shape& a, const TopoDS_Shape& b)
    {
        const auto it = all.find({a.TShape().get(), b.TShape().get()});
        if (it == all.end()) {
            return nullptr;
        }
        for (Pair& p : it->second) {
            if (same_place(p.a, a) && same_place(p.b, b)) {
                p.used = views;
                if (!p.a.IsEqual(a) || !p.b.IsEqual(b)) {
                    place(p, a, b);
                }
                return &p;
            }
        }
        return nullptr;
    }

    void let_go()
    {
        for (auto it = all.begin(); it != all.end();) {
            std::vector<Pair>& pairs = it->second;
            pairs.erase(std::remove_if(pairs.begin(), pairs.end(), [&](const Pair& p) { return p.used + kViews < views; }),
                        pairs.end());
            it = pairs.empty() ? all.erase(it) : std::next(it);
        }
    }
};

KeptMeets::KeptMeets()
    : held_(std::make_unique<Held>())
{
}

KeptMeets::~KeptMeets() = default;

std::vector<Met> where_bodies_meet(const std::vector<TopoDS_Shape>& bodies,
                                   const std::vector<char>& lasting,
                                   const KeptMeets& kept_ones,
                                   int threads,
                                   const CancelFlag& cancel,
                                   MetSaid* said)
{
    const int n = static_cast<int>(bodies.size());
    std::vector<Met> out;
    if (n < 2) {
        return out;
    }
    std::vector<Box> boxes(n);
    on_threads(n, threads, [&](int b) { boxes[b] = box_of(bodies[b]); });
    // the bodies whose boxes meet, looked for along x
    std::vector<int> along(n);
    std::iota(along.begin(), along.end(), 0);
    std::stable_sort(along.begin(), along.end(), [&](int a, int b) { return boxes[a].lo[0] < boxes[b].lo[0]; });
    std::vector<std::pair<int, int>> near;
    for (int i = 0; i < n; ++i) {
        for (int j = i + 1; j < n && boxes[along[j]].lo[0] <= boxes[along[i]].hi[0]; ++j) {
            if (!boxes[along[i]].apart(boxes[along[j]])) {
                near.push_back(std::minmax(along[i], along[j]));
            }
        }
    }
    std::sort(near.begin(), near.end());
    MetSaid s;
    s.near = static_cast<int>(near.size());
    if (near.empty()) {
        if (said != nullptr) {
            *said = s;
        }
        return out;
    }
    const std::lock_guard<std::mutex> one_at_a_time(kept_ones.lock_);
    KeptMeets::Held& held = *kept_ones.held_;
    ++held.views;
    using Lines = std::vector<std::pair<std::pair<int, int>, TopoDS_Edge>>;
    std::vector<Lines> lines(near.size());
    std::vector<int> missing;
    for (size_t i = 0; i < near.size(); ++i) {
        const auto [a, b] = near[i];
        const KeptMeets::Held::Pair* had = held.find(bodies[a], bodies[b]);
        if (had != nullptr) {
            lines[i] = had->lines;
        }
        else {
            missing.push_back(static_cast<int>(i));
        }
    }
    auto t0 = std::chrono::steady_clock::now();
    // the faces of each that come near one it is asked with, meshed
    std::vector<std::vector<int>> beside(n);
    for (int i : missing) {
        beside[near[i].first].push_back(near[i].second);
        beside[near[i].second].push_back(near[i].first);
    }
    std::vector<std::vector<Triangle>> meshes(n);
    std::vector<std::unique_ptr<const Faces>> faces(n);
    on_threads(n, threads, [&](int b) {
        if (beside[b].empty() || cancel.is_cancelled()) {
            return;
        }
        faces[b] = std::make_unique<const Faces>(bodies[b]);
    });
    on_threads(n, threads, [&](int b) {
        if (beside[b].empty() || cancel.is_cancelled()) {
            return;
        }
        // (a body whose box holds the others' has most of its faces nowhere near
        // a face of theirs)
        std::vector<char> which(faces[b]->of.size(), 0);
        for (size_t f = 1; f < which.size(); ++f) {
            const Box& mine = faces[b]->around[f];
            which[f] = std::any_of(beside[b].begin(), beside[b].end(), [&](int o) {
                const std::vector<Box>& theirs = faces[o]->around;
                return !mine.apart(boxes[o])
                    && std::any_of(theirs.begin() + 1, theirs.end(), [&](const Box& x) { return !mine.apart(x); });
            });
        }
        try {
            const Box& all = boxes[b];
            meshes[b] = triangles_of(
                faces[b]->of, which, gp_XYZ(all.hi[0] - all.lo[0], all.hi[1] - all.lo[1], all.hi[2] - all.lo[2]).Modulus());
        }
        catch (const Standard_Failure&) {
            // one that does not mesh meets nothing
        }
    });
    s.meshed_ms = since(t0);
    t0 = std::chrono::steady_clock::now();
    std::vector<std::unique_ptr<const Close>> close(missing.size());
    on_threads(static_cast<int>(missing.size()), threads, [&](int k) {
        const auto [a, b] = near[missing[k]];
        close[k] = std::make_unique<const Close>(meshes[a], meshes[b], boxes[a], boxes[b]);
    });
    // (a skin along its hull is most of the asking: each two bodies in parts)
    constexpr size_t PART = 256;
    std::vector<std::pair<int, size_t>> parts;
    for (size_t k = 0; k < missing.size(); ++k) {
        for (size_t from = 0; from < close[k]->a.size(); from += PART) {
            parts.emplace_back(static_cast<int>(k), from);
        }
    }
    std::vector<std::set<std::pair<int, int>>> crossing(missing.size()), of_part(parts.size());
    on_threads(static_cast<int>(parts.size()), threads, [&](int i) {
        const auto [k, from] = parts[i];
        const auto [a, b] = near[missing[k]];
        if (!cancel.is_cancelled()) {
            const size_t to = std::min(from + PART, close[k]->a.size());
            of_part[i] = crossing_faces(*close[k], from, to, *faces[a], *faces[b]);
        }
    });
    for (size_t i = 0; i < parts.size(); ++i) {
        crossing[parts[i].first].merge(of_part[i]);
    }
    struct Task {
        int pair, fa, fb;
        std::vector<TopoDS_Edge> lines;
        double took = 0;
    };
    std::vector<Task> tasks;
    for (size_t k = 0; k < missing.size(); ++k) {
        for (const auto& [fa, fb] : crossing[k]) {
            tasks.push_back({missing[k], fa, fb, {}, 0});
        }
    }
    s.crossing = static_cast<int>(tasks.size());
    s.crossed_ms = since(t0);
    t0 = std::chrono::steady_clock::now();
    std::atomic<int> failed {0};
    {
        // a hull is met by hundreds of faces: what OCCT works out of it once
        const std::unique_ptr<KeptPolyhedra> kept = keep_polyhedra();
        std::vector<Desk> desks(std::max(1, threads));
        // the finest faces first: one of them last, and all the rest wait for it
        std::vector<std::pair<long, int>> order;
        for (size_t i = 0; i < tasks.size(); ++i) {
            const Task& t = tasks[i];
            order.emplace_back(-fineness(faces[near[t.pair].first]->of[t.fa]) - fineness(faces[near[t.pair].second]->of[t.fb]),
                               static_cast<int>(i));
        }
        std::sort(order.begin(), order.end());
        on_threads(static_cast<int>(tasks.size()), threads, [&](int k, int thread) {
            const int i = order[k].second;
            if (cancel.is_cancelled()) {
                return;
            }
            Task& t = tasks[i];
            const auto began = std::chrono::steady_clock::now();
            try {
                Desk::Side& a = desks[thread].side(*faces[near[t.pair].first], t.fa);
                Desk::Side& b = desks[thread].side(*faces[near[t.pair].second], t.fb);
                std::optional<std::vector<TopoDS_Edge>> direct;
                try {
                    direct = lines_of(desks[thread], a, b);
                }
                catch (const Standard_Failure&) {
                    // the section may tell
                }
                t.lines = direct ? std::move(*direct) : lines_by_boolean(a, b);
            }
            catch (const Standard_Failure&) {
                // not told where they meet: drawn as before, without
                ++failed;
            }
            t.took = since(began);
        });
    }
    for (const Task& t : tasks) {
        for (const TopoDS_Edge& e : t.lines) {
            lines[t.pair].push_back({{t.fa, t.fb}, e});
        }
        s.slowest_ms = std::max(s.slowest_ms, t.took);
    }
    if (!cancel.is_cancelled()) {
        for (int i : missing) {
            const auto [a, b] = near[i];
            if (lasting[a] && lasting[b]) {
                held.all[{bodies[a].TShape().get(), bodies[b].TShape().get()}].push_back(
                    {bodies[a], bodies[b], lines[i], held.views});
            }
        }
        held.let_go();
    }
    for (size_t i = 0; i < near.size(); ++i) {
        for (const auto& [f, e] : lines[i]) {
            out.push_back({{near[i].first, near[i].second}, {f.first, f.second}, e});
        }
    }
    s.lines = static_cast<int>(out.size());
    s.failed = failed;
    s.exact_ms = since(t0);
    if (said != nullptr) {
        *said = s;
    }
    return out;
}

std::vector<int> first_of_same(const std::vector<Met>& lines)
{
    std::vector<int> first(lines.size());
    std::iota(first.begin(), first.end(), 0);
    const auto root = [&](int k) {
        while (first[k] != k) {
            k = first[k];
        }
        return k;
    };
    struct Ends {
        gp_XYZ a, b;
    };
    std::vector<Ends> ends;
    std::map<std::pair<int, int>, std::vector<int>> on;
    for (size_t k = 0; k < lines.size(); ++k) {
        const BRepAdaptor_Curve c(lines[k].edge);
        const double from = c.FirstParameter(), to = c.LastParameter();
        ends.push_back({c.Value(from).XYZ(), c.Value(to).XYZ()});
        for (const int side : {0, 1}) {
            on[{lines[k].body[side], lines[k].face[side]}].push_back(static_cast<int>(k));
        }
    }
    // each as steps once it is asked for
    std::map<int, Steps> steps;
    const auto as_steps = [&](int k) -> const Steps& { return steps.try_emplace(k, lines[k].edge).first->second; };
    constexpr double SAME = 2 * ON_EDGE;
    const auto near = [&](const gp_XYZ& p, const gp_XYZ& q) { return (p - q).Modulus() <= SAME; };
    for (const auto& [face, some] : on) {
        for (size_t x = 0; x < some.size(); ++x) {
            for (size_t y = x + 1; y < some.size(); ++y) {
                const int j = root(some[x]), k = root(some[y]);
                if (j == k) {
                    continue;
                }
                const Ends &p = ends[j], &q = ends[k];
                if (((near(p.a, q.a) && near(p.b, q.b)) || (near(p.a, q.b) && near(p.b, q.a)))
                    && as_steps(j).along(as_steps(k), SAME) && as_steps(k).along(as_steps(j), SAME)) {
                    first[std::max(j, k)] = std::min(j, k);
                }
            }
        }
    }
    for (size_t k = 0; k < first.size(); ++k) {
        first[k] = root(static_cast<int>(k));
    }
    return first;
}

}  // namespace cad_occt
