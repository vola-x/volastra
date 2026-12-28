// SPDX-License-Identifier: LGPL-2.1-or-later

// See occlude.h. How a pixel is known to be covered whole:
//
// Take the triangles of a body that touch the pixel's square, those that
// share a side joined. Where such a patch has no open side at the pixel (one
// with nothing beside it), its rim is all outside the square, so how often it
// goes round a point, its layers that face the viewer less those that face
// away, is the same for every point of the square. Counted at the middle: not
// nought, and some layer of the patch is over every point, so the pixel is
// covered whole, however the patch folds there (a step's tread seen edge-on, a
// leaf that turns back on what it grows from). Nought is a silhouette.
//
// The mesh is within a known distance of the body (`off`), so what touches the
// pixel is taken that much wider, and every depth that much further away (of
// what hides) or nearer (of what is hidden).
#include "cad-occt/cpp/occlude.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <iterator>
#include <limits>
#include <map>
#include <mutex>
#include <numeric>
#include <thread>
#include <tuple>
#include <unordered_map>
#include <utility>

#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Poly_PolygonOnTriangulation.hxx>
#include <Poly_Triangulation.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <gp_Trsf.hxx>
#include <gp_Vec.hxx>
#include <gp_XY.hxx>
#include <gp_XYZ.hxx>

namespace cad_occt {

namespace {

// Pixels along the view's longer side.
constexpr int kPixels = 3000;
// The mesh's distance from the body, in pixels, and its angle: coarse, for
// what matters is only where something big is.
constexpr double kMeshPixels = 0.5;
constexpr double kMeshAngle = 0.35;

template <typename F>
void on_threads(int n, int threads, F&& work)
{
    threads = std::max(1, std::min(threads, n));
    std::atomic<int> next {0};
    auto run = [&] {
        for (int i = next++; i < n; i = next++) {
            work(i);
        }
    };
    std::vector<std::thread> pool;
    for (int t = 1; t < threads; ++t) {
        pool.emplace_back(run);
    }
    run();
    for (std::thread& t : pool) {
        t.join();
    }
}

struct Triangle {
    std::array<int, 3> at;
    int face;
    // the triangle across the side from at[k] to at[k + 1], none -1
    std::array<int, 3> beside {-1, -1, -1};
};

// One body's mesh, before it is placed: bodies of one shape share it.
struct Mesh {
    std::vector<gp_XYZ> points;
    std::vector<Triangle> triangles;
    // each face's, false for one that was not meshed whole
    std::vector<char> meshed;
    // how far each face's is from the face
    std::vector<double> off;
};

int root(std::vector<int>& of, int i)
{
    while (of[i] != i) {
        of[i] = of[of[i]];
        i = of[i];
    }
    return i;
}

// How far the face is from its triangles, square to them, at the middles of
// them and of their sides. (What OCCT keeps as a mesh's deflection is how far
// a middle is from the point of the same parameters, which on an unevenly
// parametrised face is many times more, and wiped out what the face covers.)
double strays(const TopoDS_Face& face, const occ::handle<Poly_Triangulation>& tri)
{
    const BRepAdaptor_Surface surface(face, false);
    if (surface.GetType() == GeomAbs_Plane) {
        return 0;
    }
    if (!tri->HasUVNodes()) {
        return tri->Deflection();
    }
    // its nodes and the surface are both the face's own, before it is placed
    const gp_Trsf back = face.Location().Transformation().Inverted();
    double most = 0;
    for (int t = 1; t <= tri->NbTriangles(); ++t) {
        int n[3];
        tri->Triangle(t).Get(n[0], n[1], n[2]);
        const gp_XYZ p[3] {tri->Node(n[0]).XYZ(), tri->Node(n[1]).XYZ(), tri->Node(n[2]).XYZ()};
        const gp_XY uv[3] {tri->UVNode(n[0]).XY(), tri->UVNode(n[1]).XY(), tri->UVNode(n[2]).XY()};
        gp_XYZ up = (p[1] - p[0]).Crossed(p[2] - p[0]);
        const double size = up.Modulus();
        if (size < 1e-14) {
            continue;
        }
        up /= size;
        for (const std::array<double, 3>& w : {std::array {1 / 3., 1 / 3., 1 / 3.},
                                               std::array {0.5, 0.5, 0.},
                                               std::array {0., 0.5, 0.5},
                                               std::array {0.5, 0., 0.5}}) {
            const gp_XY at = uv[0] * w[0] + uv[1] * w[1] + uv[2] * w[2];
            const gp_XYZ on = surface.Value(at.X(), at.Y()).Transformed(back).XYZ();
            most = std::max(most, std::abs((on - p[0]).Dot(up)));
        }
    }
    return most;
}

Mesh mesh_of(const TopoDS_Shape& body, double off)
{
    Mesh m;
    // a copy of its topology, its curves and surfaces shared: the engine's
    // own shape is never written into
    TopoDS_Shape copy = BRepBuilderAPI_Copy(body, false, false).Shape();
    BRepMesh_IncrementalMesh(copy, off, false, kMeshAngle, false);
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapes(copy, TopAbs_FACE, faces);
    m.meshed.assign(faces.Extent(), 0);
    m.off.assign(faces.Extent(), off);
    std::vector<int> joined;
    // points of an edge as each face beside it has them
    NCollection_IndexedDataMap<TopoDS_Shape, std::vector<int>, TopTools_ShapeMapHasher> along;
    for (int i = 1; i <= faces.Extent(); ++i) {
        const TopoDS_Face& face = TopoDS::Face(faces(i));
        TopLoc_Location loc;
        const occ::handle<Poly_Triangulation> tri = BRep_Tool::Triangulation(face, loc);
        if (tri.IsNull() || tri->NbTriangles() == 0) {
            continue;
        }
        // an edge the mesh does not follow (a hole left out of it, its wire
        // crossing itself): it may cover what the face does not
        bool whole = true;
        std::vector<std::pair<TopoDS_Shape, occ::handle<Poly_PolygonOnTriangulation>>> rims;
        for (TopExp_Explorer ex(face, TopAbs_EDGE); ex.More() && whole; ex.Next()) {
            const TopoDS_Edge& edge = TopoDS::Edge(ex.Current());
            const occ::handle<Poly_PolygonOnTriangulation> p = BRep_Tool::PolygonOnTriangulation(edge, tri, loc);
            whole = !p.IsNull();
            rims.push_back({edge, p});
        }
        if (!whole) {
            continue;
        }
        // one the mesh follows badly: its triangles, each that much wider,
        // would cost more than what they are sure of is worth
        const double strayed = std::max(off, 2 * strays(face, tri));
        if (strayed > 6 * off) {
            continue;
        }
        m.off[i - 1] = strayed;
        const int base = static_cast<int>(m.points.size());
        const gp_Trsf& at = loc.Transformation();
        for (int n = 1; n <= tri->NbNodes(); ++n) {
            m.points.push_back(tri->Node(n).Transformed(at).XYZ());
            joined.push_back(base + n - 1);
        }
        const bool turned = (face.Orientation() == TopAbs_REVERSED) != at.IsNegative();
        for (int t = 1; t <= tri->NbTriangles(); ++t) {
            int a, b, c;
            tri->Triangle(t).Get(a, b, c);
            if (turned) {
                std::swap(b, c);
            }
            m.triangles.push_back({{base + a - 1, base + b - 1, base + c - 1}, i - 1});
        }
        m.meshed[i - 1] = 1;
        for (const auto& [edge, p] : rims) {
            const bool point = BRep_Tool::Degenerated(TopoDS::Edge(edge));
            std::vector<int> here;
            for (int n = 1; n <= p->NbNodes(); ++n) {
                here.push_back(base + p->Node(n) - 1);
                if (point) {
                    joined[root(joined, here.back())] = root(joined, here.front());
                }
            }
            const int k = along.FindIndex(edge);
            if (k == 0) {
                along.Add(edge, here);
                continue;
            }
            const std::vector<int>& there = along(k);
            for (size_t n = 0; there.size() == here.size() && n < here.size(); ++n) {
                joined[root(joined, here[n])] = root(joined, there[n]);
            }
        }
    }
    // the sides, each beside another where just two run along it, opposite ways
    struct Side {
        int low, high, triangle, side;
        bool up;
    };
    std::vector<Side> sides;
    std::vector<Triangle> kept;
    for (Triangle& t : m.triangles) {
        for (int& p : t.at) {
            p = root(joined, p);
        }
        if (t.at[0] == t.at[1] || t.at[1] == t.at[2] || t.at[2] == t.at[0]) {
            continue;
        }
        for (int s = 0; s < 3; ++s) {
            const int a = t.at[s], b = t.at[(s + 1) % 3];
            sides.push_back({std::min(a, b), std::max(a, b), static_cast<int>(kept.size()), s, a < b});
        }
        kept.push_back(t);
    }
    m.triangles = std::move(kept);
    std::sort(sides.begin(), sides.end(), [](const Side& a, const Side& b) {
        return std::tie(a.low, a.high, a.triangle, a.side) < std::tie(b.low, b.high, b.triangle, b.side);
    });
    for (size_t i = 0; i < sides.size();) {
        size_t j = i;
        while (j < sides.size() && sides[j].low == sides[i].low && sides[j].high == sides[i].high) {
            ++j;
        }
        if (j - i == 2 && sides[i].up != sides[i + 1].up) {
            m.triangles[sides[i].triangle].beside[sides[i].side] = sides[i + 1].triangle;
            m.triangles[sides[i + 1].triangle].beside[sides[i + 1].side] = sides[i].triangle;
        }
        i = j;
    }
    return m;
}

}  // namespace

struct KeptMeshes::Held {
    struct One {
        // holds the shape, so that its address stays its own
        TopoDS_Shape shape;
        std::shared_ptr<const Mesh> mesh;
        size_t bytes = 0;
        // the view that asked for it last
        size_t used = 0;
    };
    // by the shape's address and how fine
    std::map<std::pair<const TopoDS_TShape*, double>, One> all;
    size_t views = 0;

    // A view begins: what is no part of any model any more goes.
    void begin()
    {
        ++views;
        for (auto it = all.begin(); it != all.end();) {
            it = it->second.shape.TShape()->GetRefCount() == 1 ? all.erase(it) : std::next(it);
        }
    }

    std::shared_ptr<const Mesh> find(const TopoDS_Shape& shape, double off)
    {
        const auto it = all.find({shape.TShape().get(), off});
        if (it == all.end()) {
            return nullptr;
        }
        it->second.used = views;
        return it->second.mesh;
    }

    void put(const TopoDS_Shape& shape, double off, std::shared_ptr<const Mesh> mesh)
    {
        const size_t bytes = sizeof(Mesh) + mesh->points.size() * sizeof(gp_XYZ)
                             + mesh->triangles.size() * sizeof(Triangle) + mesh->meshed.size()
                             + mesh->off.size() * sizeof(double);
        all[{shape.TShape().get(), off}] = {shape, std::move(mesh), bytes, views};
    }

    // The view has all it needs: what is over goes, the longest unused first.
    void end()
    {
        std::vector<decltype(all)::iterator> by_use;
        for (auto it = all.begin(); it != all.end(); ++it) {
            by_use.push_back(it);
        }
        std::sort(by_use.begin(), by_use.end(), [](const auto& a, const auto& b) {
            return a->second.used > b->second.used;
        });
        size_t bytes = 0;
        for (const auto& it : by_use) {
            bytes += it->second.bytes;
            if (bytes > kMost) {
                all.erase(it);
            }
        }
    }
};

KeptMeshes::KeptMeshes()
    : held_(std::make_unique<Held>())
{
}

KeptMeshes::~KeptMeshes() = default;

std::unique_ptr<KeptMeshes> new_kept_meshes()
{
    return std::make_unique<KeptMeshes>();
}

struct Occluder::Grid {
    gp_XYZ x, y, z;
    double left = 0, low = 0, scale = 1;
    int wide = 0, high = 0;
    // how near the viewer what covers each pixel whole is, at its furthest
    std::vector<std::atomic<float>> near;
    std::vector<std::vector<char>> faces;
    // depths closer than this are not told apart
    double apart = 0;

    // In pixels across and up, and in the model's units toward the viewer.
    gp_XYZ seen(const gp_XYZ& p) const
    {
        return {(p.Dot(x) - left) * scale, (p.Dot(y) - low) * scale, p.Dot(z)};
    }

    // Each pixel whose square comes within `r` of the line from `a` to `b`
    // (and some more at its corners), until `take` says no.
    template <typename F>
    bool along(const gp_XYZ& a, const gp_XYZ& b, double r, F&& take) const
    {
        const gp_XYZ &lo = a.Y() <= b.Y() ? a : b, &hi = a.Y() <= b.Y() ? b : a;
        const double rise = hi.Y() - lo.Y();
        const int first = static_cast<int>(std::floor(lo.Y() - r)), last = static_cast<int>(std::floor(hi.Y() + r));
        for (int row = first; row <= last; ++row) {
            double t0 = 0, t1 = 1;
            if (rise > 1e-9) {
                t0 = std::clamp((row - r - lo.Y()) / rise, 0.0, 1.0);
                t1 = std::clamp((row + 1 + r - lo.Y()) / rise, 0.0, 1.0);
            }
            const double p = lo.X() + (hi.X() - lo.X()) * t0, q = lo.X() + (hi.X() - lo.X()) * t1;
            const int from = static_cast<int>(std::floor(std::min(p, q) - r));
            const int to = static_cast<int>(std::floor(std::max(p, q) + r));
            for (int col = from; col <= to; ++col) {
                if (!take(col, row)) {
                    return false;
                }
            }
        }
        return true;
    }

    // Whether the line from `a` to `b` comes within `r` of a pixel's square
    // (or a little further, at its corners).
    static bool touches(const gp_XYZ& a, const gp_XYZ& b, int col, int row, double r)
    {
        const double u = col + 0.5, v = row + 0.5, w = 0.5 + r;
        if (std::max(a.X(), b.X()) < u - w || std::min(a.X(), b.X()) > u + w || std::max(a.Y(), b.Y()) < v - w
            || std::min(a.Y(), b.Y()) > v + w) {
            return false;
        }
        const double nx = a.Y() - b.Y(), ny = b.X() - a.X();
        return std::abs(nx * (u - a.X()) + ny * (v - a.Y())) <= (std::abs(nx) + std::abs(ny)) * w + 1e-9;
    }

    // How a triangle is over a pixel: over all of it and `r` round it, over
    // its middle, or only near it.
    enum class Over { Whole, Middle, Near };

    // Each pixel whose square comes within `r` of the triangle, how, and the
    // furthest and nearest the triangle is there.
    template <typename F>
    static bool over(const gp_XYZ& a, const gp_XYZ& b, const gp_XYZ& c, double r, F&& take)
    {
        const std::array<const gp_XYZ*, 3> p {&a, &b, &c};
        const double area = (b.X() - a.X()) * (c.Y() - a.Y()) - (b.Y() - a.Y()) * (c.X() - a.X());
        const double turn = area < 0 ? -1 : 1;
        const auto [x0, x1] = std::minmax({a.X(), b.X(), c.X()});
        const auto [y0, y1] = std::minmax({a.Y(), b.Y(), c.Y()});
        const auto [z0, z1] = std::minmax({a.Z(), b.Z(), c.Z()});
        std::array<double, 3> nx, ny, n0, reach;
        for (int k = 0; k < 3; ++k) {
            // from the same end whichever triangle the side is taken in, so
            // that the two it parts agree to the last bit on which has a point
            const gp_XYZ *s = p[k], *e = p[(k + 1) % 3];
            double way = turn;
            if (std::make_pair(e->X(), e->Y()) < std::make_pair(s->X(), s->Y())) {
                std::swap(s, e);
                way = -way;
            }
            nx[k] = -(e->Y() - s->Y()) * way;
            ny[k] = (e->X() - s->X()) * way;
            n0[k] = -(nx[k] * s->X() + ny[k] * s->Y());
            reach[k] = (std::abs(nx[k]) + std::abs(ny[k])) * (0.5 + r) + 1e-9;
        }
        // its slope, where it is not seen edge-on
        double dx = 0, dy = 0, spread = std::numeric_limits<double>::infinity();
        if (area != 0) {
            dx = ((b.Z() - a.Z()) * (c.Y() - a.Y()) - (c.Z() - a.Z()) * (b.Y() - a.Y())) / area;
            dy = ((c.Z() - a.Z()) * (b.X() - a.X()) - (b.Z() - a.Z()) * (c.X() - a.X())) / area;
            spread = (std::abs(dx) + std::abs(dy)) * (0.5 + r);
        }
        for (int row = static_cast<int>(std::floor(y0 - r)); row <= static_cast<int>(std::floor(y1 + r)); ++row) {
            // the columns its sides leave in this row
            const double v = row + 0.5;
            double from = x0 - r, to = x1 + r;
            for (int k = 0; k < 3; ++k) {
                const double least = -reach[k] - ny[k] * v - n0[k];
                if (nx[k] > 0) {
                    from = std::max(from, least / nx[k] - 1);
                }
                else if (nx[k] < 0) {
                    to = std::min(to, least / nx[k] + 1);
                }
            }
            if (from > to) {
                continue;
            }
            for (int col = static_cast<int>(std::floor(from)); col <= static_cast<int>(std::floor(to)); ++col) {
                const double u = col + 0.5;
                bool meets = true, inside = std::isfinite(spread), whole = inside;
                for (int k = 0; k < 3 && meets; ++k) {
                    const double d = nx[k] * u + ny[k] * v + n0[k];
                    meets = d >= -reach[k];
                    whole = whole && d > reach[k];
                    // a middle on a side two share is in just one of them
                    inside = inside && (d > 0 || (d == 0 && (nx[k] > 0 || (nx[k] == 0 && ny[k] > 0))));
                }
                if (!meets) {
                    continue;
                }
                double far = z0, near = z1;
                if (std::isfinite(spread)) {
                    const double at = a.Z() + dx * (u - a.X()) + dy * (v - a.Y());
                    far = std::clamp(at - spread, z0, z1);
                    near = std::clamp(at + spread, z0, z1);
                }
                const Over how = whole ? Over::Whole : (inside ? Over::Middle : Over::Near);
                if (!take(col, row, how, far, near)) {
                    return false;
                }
            }
        }
        return true;
    }

    bool behind(int col, int row, double depth) const
    {
        return col >= 0 && row >= 0 && col < wide && row < high
            && near[static_cast<size_t>(row) * wide + col].load(std::memory_order_relaxed) > depth + apart;
    }

    void draw(const Mesh& m, const std::vector<gp_XYZ>& at);
    std::vector<char> hidden(const Mesh& m, const std::vector<gp_XYZ>& at) const;
};

// A triangle at a pixel its sides come near.
struct Part {
    unsigned pixel;
    int triangle;
    float far;
    // over the pixel's middle
    bool middle;
};

// What `m` covers into the grid, its points as they are seen.
void Occluder::Grid::draw(const Mesh& m, const std::vector<gp_XYZ>& at)
{
    const auto cover = [&](size_t p, float far) {
        std::atomic<float>& to = near[p];
        float was = to.load(std::memory_order_relaxed);
        while (was < far && !to.compare_exchange_weak(was, far, std::memory_order_relaxed)) {
        }
    };
    const int n = static_cast<int>(m.triangles.size());
    std::vector<signed char> facing(n);
    std::vector<Part> parts;
    for (int i = 0; i < n; ++i) {
        const Triangle& t = m.triangles[i];
        const gp_XYZ &a = at[t.at[0]], &b = at[t.at[1]], &c = at[t.at[2]];
        const double area = (b.X() - a.X()) * (c.Y() - a.Y()) - (b.Y() - a.Y()) * (c.X() - a.X());
        facing[i] = area > 0 ? 1 : (area < 0 ? -1 : 0);
        const double off = m.off[t.face];
        over(a, b, c, off * scale, [&](int col, int row, Over how, double far, double) {
            if (col >= 0 && row >= 0 && col < wide && row < high) {
                const size_t p = static_cast<size_t>(row) * wide + col;
                const float z = static_cast<float>(far - off);
                if (how == Over::Whole) {
                    cover(p, z);
                }
                else {
                    parts.push_back({static_cast<unsigned>(p), i, z, how == Over::Middle});
                }
            }
            return true;
        });
    }
    std::sort(parts.begin(), parts.end(), [](const Part& a, const Part& b) {
        return std::tie(a.pixel, a.triangle) < std::tie(b.pixel, b.triangle);
    });
    struct Round {
        int times = 0;
        bool ends = false;
        float front = std::numeric_limits<float>::infinity();
        float back = std::numeric_limits<float>::infinity();
    };
    std::vector<int> patch;
    std::vector<char> open;
    std::vector<Round> round;
    for (size_t i = 0, j = 0; i < parts.size(); i = j) {
        while (j < parts.size() && parts[j].pixel == parts[i].pixel) {
            ++j;
        }
        const auto first = parts.begin() + i, last = parts.begin() + j;
        const int k = static_cast<int>(j - i);
        if (std::none_of(first, last, [](const Part& p) { return p.middle; })) {
            continue;
        }
        patch.resize(k);
        std::iota(patch.begin(), patch.end(), 0);
        open.assign(k, 0);
        for (int p = 0; p < k; ++p) {
            const Triangle& t = m.triangles[first[p].triangle];
            for (int s = 0; s < 3; ++s) {
                const int b = t.beside[s];
                if (b >= 0) {
                    const auto it = std::lower_bound(first, last, b, [](const Part& x, int y) { return x.triangle < y; });
                    if (it != last && it->triangle == b) {
                        patch[root(patch, p)] = root(patch, static_cast<int>(it - first));
                    }
                }
                else if (!open[p]) {
                    const int row = static_cast<int>(first->pixel / wide), col = static_cast<int>(first->pixel % wide);
                    open[p] = touches(at[t.at[s]], at[t.at[(s + 1) % 3]], col, row, m.off[t.face] * scale);
                }
            }
        }
        // each patch, at its root: how often it goes round, whether it ends
        // here, and its furthest of either side
        round.assign(k, Round());
        for (int p = 0; p < k; ++p) {
            Round& at_root = round[root(patch, p)];
            const signed char side = facing[first[p].triangle];
            at_root.times += first[p].middle ? side : 0;
            at_root.ends = at_root.ends || open[p];
            if (side >= 0) {
                at_root.front = std::min(at_root.front, first[p].far);
            }
            if (side <= 0) {
                at_root.back = std::min(at_root.back, first[p].far);
            }
        }
        for (const Round& p : round) {
            if (p.times != 0 && !p.ends) {
                cover(first->pixel, p.times > 0 ? p.front : p.back);
            }
        }
    }
}

// Which of `m`'s faces are behind what the grid holds, whole.
std::vector<char> Occluder::Grid::hidden(const Mesh& m, const std::vector<gp_XYZ>& at) const
{
    std::vector<char> out = m.meshed;
    for (const Triangle& t : m.triangles) {
        const double off = m.off[t.face];
        if (out[t.face]) {
            out[t.face] = over(at[t.at[0]], at[t.at[1]], at[t.at[2]], off * scale, [&](int col, int row, Over, double, double z1) {
                return behind(col, row, z1 + off);
            });
        }
    }
    return out;
}

Occluder::Occluder(const std::vector<TopoDS_Shape>& bodies,
                   const std::vector<char>& lasting,
                   const gp_Ax2& frame,
                   int threads,
                   const KeptMeshes& kept)
    : grid_(std::make_unique<Grid>())
{
    const auto began = std::chrono::steady_clock::now();
    Grid& g = *grid_;
    g.x = frame.XDirection().XYZ();
    g.y = frame.YDirection().XYZ();
    g.z = frame.Direction().XYZ();
    g.faces.resize(bodies.size());
    // the bodies by shape: each meshed once, however often it is used
    std::unordered_map<const TopoDS_TShape*, int> which;
    std::vector<TopoDS_Shape> shapes;
    std::vector<char> lasts;
    std::vector<int> shape_of(bodies.size(), -1);
    // each body's box as it is placed, on threads
    std::vector<Bnd_Box> boxes(bodies.size());
    std::vector<char> boxed_so(bodies.size(), 0);
    on_threads(static_cast<int>(bodies.size()), threads, [&](int b) {
        try {
            if (!bodies[b].IsNull()) {
                BRepBndLib::AddClose(bodies[b], boxes[b]);
            }
            boxed_so[b] = 1;
        }
        catch (const Standard_Failure&) {
            // it fails again below, where the caller hears of it
        }
    });
    double x0 = 1e300, x1 = -1e300, y0 = 1e300, y1 = -1e300, z0 = 1e300, z1 = -1e300;
    for (size_t b = 0; b < bodies.size(); ++b) {
        if (!boxed_so[b]) {
            boxes[b].SetVoid();
            BRepBndLib::AddClose(bodies[b], boxes[b]);
        }
        if (bodies[b].IsNull() || boxes[b].IsVoid()) {
            continue;
        }
        const auto [it, fresh] = which.try_emplace(bodies[b].TShape().get(), static_cast<int>(shapes.size()));
        if (fresh) {
            shapes.push_back(bodies[b].Located(TopLoc_Location()).Oriented(TopAbs_FORWARD));
            lasts.push_back(lasting[b]);
        }
        shape_of[b] = it->second;
        double c[6];
        boxes[b].Get(c[0], c[1], c[2], c[3], c[4], c[5]);
        for (int k = 0; k < 8; ++k) {
            const gp_XYZ p(c[k & 1 ? 3 : 0], c[k & 2 ? 4 : 1], c[k & 4 ? 5 : 2]);
            x0 = std::min(x0, p.Dot(g.x));
            x1 = std::max(x1, p.Dot(g.x));
            y0 = std::min(y0, p.Dot(g.y));
            y1 = std::max(y1, p.Dot(g.y));
            z0 = std::min(z0, p.Dot(g.z));
            z1 = std::max(z1, p.Dot(g.z));
        }
    }
    const double size = std::max(x1 - x0, y1 - y0);
    if (!(size > 0) || !std::isfinite(size)) {
        return;
    }
    g.scale = kPixels / size;
    g.left = x0 - 2 / g.scale;
    g.low = y0 - 2 / g.scale;
    g.wide = static_cast<int>((x1 - x0) * g.scale) + 5;
    g.high = static_cast<int>((y1 - y0) * g.scale) + 5;
    // a float's last places at the view's depth, and OCCT's own tolerance
    g.apart = 1e-5 + 1e-6 * std::max({std::abs(z0), std::abs(z1), size});
    g.near = std::vector<std::atomic<float>>(static_cast<size_t>(g.wide) * g.high);
    for (std::atomic<float>& p : g.near) {
        p.store(-std::numeric_limits<float>::infinity(), std::memory_order_relaxed);
    }
    const double off = kMeshPixels / g.scale;
    const auto boxed = std::chrono::steady_clock::now();
    std::vector<std::shared_ptr<const Mesh>> meshes(shapes.size());
    std::vector<int> missing;
    {
        std::lock_guard<std::mutex> l(kept.lock_);
        kept.held_->begin();
        for (size_t i = 0; i < shapes.size(); ++i) {
            meshes[i] = kept.held_->find(shapes[i], off);
            if (!meshes[i]) {
                missing.push_back(static_cast<int>(i));
            }
        }
    }
    on_threads(static_cast<int>(missing.size()), threads, [&](int k) {
        const int i = missing[k];
        try {
            meshes[i] = std::make_shared<const Mesh>(mesh_of(shapes[i], off));
        }
        catch (const Standard_Failure&) {
            // it hides nothing here, and none of it is said to be hidden
            meshes[i] = std::make_shared<const Mesh>();
        }
    });
    {
        std::lock_guard<std::mutex> l(kept.lock_);
        for (int i : missing) {
            if (lasts[i]) {
                kept.held_->put(shapes[i], off, meshes[i]);
            }
        }
        kept.held_->end();
    }
    const auto meshed = std::chrono::steady_clock::now();
    std::vector<std::vector<gp_XYZ>> at(bodies.size());
    on_threads(static_cast<int>(bodies.size()), threads, [&](int b) {
        if (shape_of[b] < 0) {
            return;
        }
        const Mesh& m = *meshes[shape_of[b]];
        const gp_Trsf placed = bodies[b].Location().Transformation();
        // a mirrored one's triangles would face the other way
        if (placed.IsNegative() || std::abs(placed.ScaleFactor() - 1) > 1e-12) {
            return;
        }
        at[b].reserve(m.points.size());
        for (gp_XYZ p : m.points) {
            placed.Transforms(p);
            at[b].push_back(g.seen(p));
        }
        g.draw(m, at[b]);
    });
    const auto drawn = std::chrono::steady_clock::now();
    on_threads(static_cast<int>(bodies.size()), threads, [&](int b) {
        if (!at[b].empty()) {
            g.faces[b] = g.hidden(*meshes[shape_of[b]], at[b]);
        }
    });
    if (std::getenv("CAD_HLR_SAID") != nullptr) {
        const auto ms = [](auto from, auto to) {
            return std::chrono::duration<double, std::milli>(to - from).count();
        };
        std::fprintf(stderr,
                     "hlr: behind others: boxes %.0f ms, %zu of %zu shapes meshed %.0f ms, drawn %.0f ms, read %.0f ms\n",
                     ms(began, boxed),
                     missing.size(),
                     shapes.size(),
                     ms(boxed, meshed),
                     ms(meshed, drawn),
                     ms(drawn, std::chrono::steady_clock::now()));
    }
}

Occluder::~Occluder() = default;

const std::vector<std::vector<char>>& Occluder::faces() const
{
    return grid_->faces;
}

template <typename F>
void Occluder::walk(const std::function<gp_Pnt(double)>& at, double first, double last, int pieces, F&& take) const
{
    const Grid& g = *grid_;
    if (g.wide == 0) {
        return;
    }
    gp_XYZ a = at(first).XYZ();
    for (int k = 1; k <= pieces; ++k) {
        const double u0 = first + (last - first) * (k - 1) / pieces, u1 = first + (last - first) * k / pieces;
        const gp_XYZ b = at(u1).XYZ();
        // how far it strays from the straight line at the same parameter,
        // twice what its middle and quarters do
        double off = 0;
        for (double t : {0.25, 0.5, 0.75}) {
            off = std::max(off, (at(u0 + (u1 - u0) * t).XYZ() - a - (b - a) * t).Modulus());
        }
        off *= 2;
        const gp_XYZ p = g.seen(a), q = g.seen(b);
        // in steps, so that one running away from the viewer is not taken to
        // be as near all along as it is at its nearest
        const int steps = 1 + static_cast<int>(std::max(std::abs(q.X() - p.X()), std::abs(q.Y() - p.Y())) / 8);
        for (int s = 0; s < steps; ++s) {
            const double t0 = double(s) / steps, t1 = double(s + 1) / steps;
            const gp_XYZ from = p + (q - p) * t0, to = p + (q - p) * t1;
            const double nearest = std::max(from.Z(), to.Z()) + off;
            const bool hidden =
                g.along(from, to, off * g.scale, [&](int col, int row) { return g.behind(col, row, nearest); });
            if (!take(u0 + (u1 - u0) * t0, u0 + (u1 - u0) * t1, hidden)) {
                return;
            }
        }
        a = b;
    }
}

bool Occluder::hides_curve(const std::function<gp_Pnt(double)>& at, double first, double last, int pieces) const
{
    bool all = grid_->wide != 0;
    walk(at, first, last, pieces, [&](double, double, bool hidden) { return all = all && hidden; });
    return all;
}

std::vector<std::pair<double, double>>
Occluder::hidden_of(const std::function<gp_Pnt(double)>& at, double first, double last, int pieces) const
{
    std::vector<std::pair<double, double>> out;
    bool on = false;
    walk(at, first, last, pieces, [&](double from, double to, bool hidden) {
        if (hidden && on) {
            out.back().second = to;
        }
        else if (hidden) {
            out.push_back({from, to});
        }
        on = hidden;
        return true;
    });
    return out;
}

}  // namespace cad_occt
