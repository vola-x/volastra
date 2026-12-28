// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Volume, centre, inertia and area of a solid, integrated on its faces' own
// surfaces.
//
// OCCT's (BRepGProp) takes at most 61 points along an edge and 61 across its
// face, whatever the surface's and the edge's spans: on a freeform face it is
// some thousandths off, and on a lofted wing of a generated part a quarter. Here every piece integrated is one span of the surface both
// ways and of the edge, where what is integrated is smooth, so a dozen points
// are exact to rounding.
//
// A face's integral of f(u, v) is taken round its edges (Green's theorem), as
// OCCT's is: the sum along each of G(u, v) dv, G being f integrated across the
// face from its first u. What G comes to at the spans' edges is worked out
// once a row of spans, at a few v, and interpolated in between.
//
// A face's edge on its surface and the edge in space are a tolerance apart,
// and each of the two faces beside it is off it its own way, which far from
// the middle of a big part is no small volume. So the strip between the two is
// integrated as well: every face then ends on the same curve, and the solid is
// closed.
#include "props.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <exception>
#include <list>
#include <memory>
#include <mutex>
#include <optional>
#include <unordered_map>
#include <utility>
#include <vector>

#include <BOPAlgo_KeptMeetings.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepGProp.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <BRepBndLib.hxx>
#include <GProp_GProps.hxx>
#include <Geom2dAdaptor_Curve.hxx>
#include <GeomAdaptor_Curve.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <Geom_Curve.hxx>
#include <Geom_Surface.hxx>
#include <Geom2d_Curve.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_DataMap.hxx>
#include <OSD_Parallel.hxx>
#include <Precision.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <gp_Pnt.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Vec.hxx>
#include <gp_Vec2d.hxx>

namespace cad_occt {

namespace {

// Gauss-Legendre points and weights on [-1, 1], worked out once for each
// order.
struct Gauss {
    std::vector<double> x;
    std::vector<double> w;
};

constexpr int MOST_POINTS = 48;
// How many bytes of faces' tables `total` works out at once, on threads, before
// it weighs those faces: a face's whole table, rows of a few hundred spans of
// tens of points each, can be tens of MB for a weight with inertia.
constexpr size_t TABLES_AT_ONCE = size_t(256) << 20;
// The row of a face of one row (an extrusion's side: as many spans as its
// curve has) of at least this many points is worked out on threads
// (`Face::spreadRow`).
constexpr size_t SPREAD_POINTS = 4096;
// How many of a spread row's points are evaluated before they are added up,
// at most: what holds them stays under 5 MB.
constexpr size_t POINTS_AT_ONCE = size_t(1) << 16;

const Gauss& gauss(int n)
{
    static const std::vector<Gauss> all = [] {
        std::vector<Gauss> out(MOST_POINTS + 1);
        for (int n = 1; n <= MOST_POINTS; ++n) {
            Gauss& g = out[static_cast<size_t>(n)];
            g.x.resize(static_cast<size_t>(n));
            g.w.resize(static_cast<size_t>(n));
            for (int i = 0; i < n; ++i) {
                double x = std::cos(M_PI * (i + 0.75) / (n + 0.5));
                double d = 1.0;
                for (int it = 0; it < 100; ++it) {
                    double p0 = 1.0, p1 = x;
                    for (int k = 2; k <= n; ++k) {
                        const double p2 = ((2 * k - 1) * x * p1 - (k - 1) * p0) / k;
                        p0 = p1;
                        p1 = p2;
                    }
                    if (n == 1) {
                        p0 = 1.0;
                        p1 = x;
                    }
                    d = n * (x * p1 - p0) / (x * x - 1.0);
                    const double step = p1 / d;
                    x -= step;
                    if (std::abs(step) < 1e-15) {
                        break;
                    }
                }
                g.x[static_cast<size_t>(i)] = x;
                g.w[static_cast<size_t>(i)] = 2.0 / ((1.0 - x * x) * d * d);
            }
        }
        return out;
    }();
    return all[static_cast<size_t>(std::clamp(n, 1, MOST_POINTS))];
}

// What is integrated, about a point of its own: where the surface is by its
// normal (nine: each of the three ones along is the volume, and the rest come
// to nothing, for faces that close), its normal, its area, and the volume's
// first and second moments by the divergence theorem (four times the first,
// five the second).
constexpr int BY = 0;
constexpr int OPEN = 9;
constexpr int AREA = 12;
constexpr int VOLUME_ALONE = 13;
constexpr int FIRST = 13;
constexpr int SECOND = 16;
constexpr int ALL = 22;
// and a face's own first and second moments by its area, for what it weighs
// as a sheet of no thickness (a measure's centre of area, a surface body's
// inertia): weighed by area, not by the volume under it
constexpr int AREA_FIRST = 22;
constexpr int AREA_SECOND = 25;
constexpr int BY_AREA = 31;

// `n` the surface's own normal times its area (Su x Sv), `w` the weight. The
// area is left out of what is no part of a face.
template<int N, bool FACE = true>
inline void add(const gp_XYZ& p, const gp_XYZ& n, double w, double* out)
{
    const double x[3] = {p.X(), p.Y(), p.Z()};
    const double m[3] = {n.X() * w, n.Y() * w, n.Z() * w};
    for (int i = 0; i < 3; ++i) {
        for (int j = 0; j < 3; ++j) {
            out[BY + 3 * i + j] += x[i] * m[j];
        }
        out[OPEN + i] += m[i];
    }
    if constexpr (FACE) {
        const double a = std::sqrt(n.X() * n.X() + n.Y() * n.Y() + n.Z() * n.Z()) * w;
        out[AREA] += a;
        if constexpr (N > ALL) {
            for (int i = 0; i < 3; ++i) {
                out[AREA_FIRST + i] += x[i] * a;
            }
            out[AREA_SECOND] += x[0] * x[0] * a;
            out[AREA_SECOND + 1] += x[1] * x[1] * a;
            out[AREA_SECOND + 2] += x[2] * x[2] * a;
            out[AREA_SECOND + 3] += x[0] * x[1] * a;
            out[AREA_SECOND + 4] += x[0] * x[2] * a;
            out[AREA_SECOND + 5] += x[1] * x[2] * a;
        }
    }
    // (a weight by area wants none of the volume's moments)
    if constexpr (N > VOLUME_ALONE && N <= ALL) {
        const double dv = x[0] * m[0] + x[1] * m[1] + x[2] * m[2];
        out[FIRST] += x[0] * dv;
        out[FIRST + 1] += x[1] * dv;
        out[FIRST + 2] += x[2] * dv;
        out[SECOND] += x[0] * x[0] * dv;
        out[SECOND + 1] += x[1] * x[1] * dv;
        out[SECOND + 2] += x[2] * x[2] * dv;
        out[SECOND + 3] += x[0] * x[1] * dv;
        out[SECOND + 4] += x[0] * x[2] * dv;
        out[SECOND + 5] += x[1] * x[2] * dv;
    }
}

// What breaks a surface's smoothness one way, over [lo, hi]: its spans, and
// for what turns (a cylinder's round) an eighth of a turn each.
std::vector<double> breaks(const BRepAdaptor_Surface& s, bool u, double lo, double hi)
{
    std::vector<double> out {lo, hi};
    const GeomAbs_SurfaceType type = s.GetType();
    const bool turns = type == GeomAbs_Cylinder || type == GeomAbs_Cone || type == GeomAbs_Sphere
        || type == GeomAbs_Torus || type == GeomAbs_SurfaceOfRevolution
        || type == GeomAbs_SurfaceOfExtrusion || type == GeomAbs_OffsetSurface
        || type == GeomAbs_OtherSurface;
    const bool plain = type == GeomAbs_Plane;
    if (turns) {
        const double step = M_PI / 4.0;
        // what turns is measured in radians; what does not is in millimetres,
        // of which a face has thousands and needs no breaks
        const double period = u ? (s.IsUPeriodic() ? s.UPeriod() : 0.0)
                                : (s.IsVPeriodic() ? s.VPeriod() : 0.0);
        const bool radians = std::abs(period - 2.0 * M_PI) < 1e-9
            || (type == GeomAbs_Sphere && !u);
        if (radians) {
            for (double x = std::ceil(lo / step) * step; x < hi; x += step) {
                out.push_back(x);
            }
        }
    }
    if (!plain) {
        const int n = u ? s.NbUIntervals(GeomAbs_CN) : s.NbVIntervals(GeomAbs_CN);
        if (n > 1) {
            NCollection_Array1<double> at(1, n + 1);
            if (u) {
                s.UIntervals(at, GeomAbs_CN);
            }
            else {
                s.VIntervals(at, GeomAbs_CN);
            }
            const bool periodic = u ? s.IsUPeriodic() : s.IsVPeriodic();
            const double period = periodic ? (u ? s.UPeriod() : s.VPeriod()) : 0.0;
            int from = 0, to = 0;
            if (periodic && period > 0.0) {
                from = static_cast<int>(std::floor((lo - at(1)) / period)) - 1;
                to = static_cast<int>(std::ceil((hi - at(1)) / period)) + 1;
            }
            for (int k = from; k <= to; ++k) {
                for (int i = 1; i <= n + 1; ++i) {
                    const double x = at(i) + k * period;
                    if (x > lo && x < hi) {
                        out.push_back(x);
                    }
                }
            }
        }
    }
    std::sort(out.begin(), out.end());
    const double near = (hi - lo) * 1e-12;
    std::vector<double> kept;
    for (double x : out) {
        if (kept.empty() || x - kept.back() > near) {
            kept.push_back(x);
        }
    }
    if (kept.size() < 2) {
        kept = {lo, hi};
    }
    return kept;
}

// The degree of what a surface is across one span, and whether it is a ratio.
int degree(const BRepAdaptor_Surface& s, bool u)
{
    switch (s.GetType()) {
        case GeomAbs_Plane:
            return 1;
        case GeomAbs_BezierSurface:
        case GeomAbs_BSplineSurface: {
            const int d = u ? s.UDegree() : s.VDegree();
            const bool ratio = u ? s.IsURational() : s.IsVRational();
            return d + (ratio ? 2 : 0);
        }
        case GeomAbs_Cylinder:
        case GeomAbs_Cone:
            return u ? 5 : 1;
        case GeomAbs_Sphere:
        case GeomAbs_Torus:
            return 5;
        default:
            return 6;
    }
}

// The points a span takes for an integrand of a surface of degree `d`.
int across(int d, bool whole)
{
    // three of the surface's factors, five in a second moment
    const int of = whole ? 5 : 3;
    return std::clamp((of * d) / 2 + 1, 3, MOST_POINTS);
}

struct Side {
    TopoDS_Edge edge;
    occ::handle<Geom2d_Curve> flat;
    // `flat` as OCCT evaluates it span by span from a table it keeps ready
    // (`Geom2dAdaptor_Curve`'s cache): the curve itself works each point out
    // from its poles, finding its span first, a fifth of a weighing on a
    // freeform face. Asked only for a volume alone
    // (`Face::flatAt`): it comes out within rounding of the curve's own,
    // which a boolean's checks and a cut's `took` cannot tell apart, while a
    // weight a feature builds from (a body's centre to scale about) and what
    // a measure shows stay the same to the bit
    occ::handle<Geom2dAdaptor_Curve> on;
    double first = 0.0;
    double last = 0.0;
    double way = 1.0;
    // where it is smooth
    std::vector<double> pieces;
};

struct Failed {};

template<int N>
class Face {
public:
    Face(const TopoDS_Face& face, const gp_XYZ& about):
        about_(about), face_(TopoDS::Face(face.Oriented(TopAbs_FORWARD))), s_(face_, false)
    {
        sides();
        if (sides_.empty()) {
            throw Failed {};
        }
        bounds();
        us_ = breaks(s_, true, lo_[0], hi_[0]);
        vs_ = breaks(s_, false, lo_[1], hi_[1]);
        nu_ = across(degree(s_, true), N > VOLUME_ALONE);
        // the rows' table, at Chebyshev's points
        const int dv = degree(s_, false);
        const int k = std::clamp((N > VOLUME_ALONE ? 5 : 3) * dv + 1, 5, 64);
        for (int i = 0; i < k; ++i) {
            nodes_.push_back(std::cos(M_PI * (2 * i + 1) / (2.0 * k)));
            weights_.push_back((i % 2 ? -1.0 : 1.0) * std::sin(M_PI * (2 * i + 1) / (2.0 * k)));
        }
        nl_ = std::clamp(2 * std::max(degree(s_, true), dv) + 6, 8, MOST_POINTS);
        rows_.resize(vs_.size() - 1);
    }

    // How many rows its table has.
    size_t rows() const { return rows_.size(); }

    // What its whole table takes, in bytes.
    size_t tableBytes() const
    {
        return rows_.size() * nodes_.size() * us_.size() * N * sizeof(double);
    }

    // Row `j` of its table worked out now, on a copy of its surface of the
    // row's own, so that rows of one face can be worked out on threads at
    // once (`total`). The same row as `whole` works out when it needs it: an
    // evaluation is the same whichever patch the surface's cache was on, and
    // a row adds up in its own order. One that throws is left to `whole`,
    // which throws where it did.
    void makeRow(size_t j)
    {
        try {
            const occ::handle<BRepAdaptor_Surface> s
                = occ::down_cast<BRepAdaptor_Surface>(s_.ShallowCopy());
            if (!s.IsNull()) {
                rows_[j] = rowOn(*s, j);
            }
        }
        catch (...) {
        }
    }

    // How many points of its surface each row of its table evaluates.
    size_t rowPoints() const { return (us_.size() - 1) * nodes_.size() * gauss(nu_).x.size(); }

    // Row `j` of its table worked out now on threads, as `rowOn` works it
    // out: its points evaluated first, a run of spans at a time, each run on
    // a copy of the surface of its own, then added up, each of the row's v on
    // a thread, span by span as `rowOn` adds them, with the same `add`. A
    // face of one row (an extrusion's side) had no other row to work out
    // beside it, and its row was all the time it took.
    // The same row to the bit: an evaluation is the same whichever patch the
    // surface's cache was on, and each value adds the same terms in the same
    // order. One that throws is left to `whole`, which throws where it did.
    void spreadRow(size_t j)
    {
        try {
            rows_[j] = rowSpread(j);
        }
        catch (...) {
            rows_[j].clear();
        }
    }

    // The face's integrals, its own normal outwards.
    std::array<double, N> whole()
    {
        std::array<double, N> out {};
        for (const Side& side : sides_) {
            along(side, out.data());
        }
        return out;
    }

private:
    void sides()
    {
        for (TopExp_Explorer x(face_, TopAbs_EDGE); x.More(); x.Next()) {
            const TopoDS_Edge& e = TopoDS::Edge(x.Current());
            if (e.Orientation() != TopAbs_FORWARD && e.Orientation() != TopAbs_REVERSED) {
                continue;
            }
            Side s;
            s.edge = e;
            s.flat = BRep_Tool::CurveOnSurface(e, face_, s.first, s.last);
            if (s.flat.IsNull() || Precision::IsInfinite(s.first) || Precision::IsInfinite(s.last)) {
                throw Failed {};
            }
            s.way = e.Orientation() == TopAbs_FORWARD ? 1.0 : -1.0;
            s.on = new Geom2dAdaptor_Curve(s.flat, s.first, s.last);
            const Geom2dAdaptor_Curve& c = *s.on;
            const int n = c.NbIntervals(GeomAbs_CN);
            NCollection_Array1<double> at(1, n + 1);
            c.Intervals(at, GeomAbs_CN);
            s.pieces.push_back(s.first);
            for (int i = 1; i <= n; ++i) {
                const double a = at(i), b = at(i + 1);
                // what turns, an eighth of a turn at a time
                int cuts = 1;
                if (c.GetType() == GeomAbs_Circle || c.GetType() == GeomAbs_Ellipse) {
                    cuts = std::max(1, static_cast<int>(std::ceil((b - a) / (M_PI / 4.0) - 1e-9)));
                }
                for (int k = 1; k <= cuts; ++k) {
                    s.pieces.push_back(a + (b - a) * k / cuts);
                }
            }
            s.pieces.back() = s.last;
            sides_.push_back(s);
        }
    }

    void bounds()
    {
        lo_ = {1e100, 1e100};
        hi_ = {-1e100, -1e100};
        for (const Side& s : sides_) {
            for (size_t i = 0; i + 1 < s.pieces.size(); ++i) {
                for (int k = 0; k <= 8; ++k) {
                    const gp_Pnt2d p
                        = flatAt(s, s.pieces[i] + (s.pieces[i + 1] - s.pieces[i]) * k / 8.0);
                    lo_[0] = std::min(lo_[0], p.X());
                    hi_[0] = std::max(hi_[0], p.X());
                    lo_[1] = std::min(lo_[1], p.Y());
                    hi_[1] = std::max(hi_[1], p.Y());
                }
            }
        }
        for (size_t k = 0; k < 2; ++k) {
            if (!(hi_[k] > lo_[k]) || std::abs(lo_[k]) > 1e50 || std::abs(hi_[k]) > 1e50) {
                throw Failed {};
            }
        }
    }

    // A side's point on the face: from OCCT's table for a volume alone
    // (`Side::on`), else from the curve itself.
    static gp_Pnt2d flatAt(const Side& s, double t)
    {
        if constexpr (N == VOLUME_ALONE) {
            return s.on->Value(t);
        }
        else {
            return s.flat->Value(t);
        }
    }

    void at(double u, double v, double w, double* out) { atOn(s_, u, v, w, out); }

    void atOn(const BRepAdaptor_Surface& s, double u, double v, double w, double* out) const
    {
        gp_Pnt p;
        gp_Vec du, dv;
        s.D1(u, v, p, du, dv);
        add<N>(p.XYZ() - about_, du.XYZ().Crossed(dv.XYZ()), w, out);
    }

    static size_t span(const std::vector<double>& at, double x)
    {
        const auto past = std::upper_bound(at.begin(), at.end(), x);
        const auto k = static_cast<ptrdiff_t>(past - at.begin()) - 1;
        return static_cast<size_t>(
            std::clamp<ptrdiff_t>(k, 0, static_cast<ptrdiff_t>(at.size()) - 2));
    }

    // Row `j` of the table: for each of its v, what is integrated from the
    // first u to each of the spans' edges. Span by span, each of its v in
    // turn: every point of a span is on one patch of the surface, whose
    // evaluation OCCT keeps ready (`GeomAdaptor_Surface`'s cache), where v by
    // v across every span made it again at every span. Each
    // value is added up as before, so the same to the bit: an evaluation is
    // the same whichever patch the cache was on.
    const std::vector<double>& row(size_t j)
    {
        if (rows_[j].empty()) {
            rows_[j] = rowOn(s_, j);
        }
        return rows_[j];
    }

    // A point of a row, as `atOn` evaluates it.
    struct Evaluated {
        gp_Pnt p;
        gp_Vec du, dv;
    };

    // Row `j` worked out as `rowOn` works it out (`spreadRow`).
    std::vector<double> rowSpread(size_t j) const
    {
        const size_t cols = us_.size();
        const size_t spans = cols - 1;
        const size_t nk = nodes_.size();
        std::vector<double> r(nk * cols * N, 0.0);
        const Gauss& g = gauss(nu_);
        const size_t nq = g.x.size();
        const double vm = 0.5 * (vs_[j] + vs_[j + 1]), vr = 0.5 * (vs_[j + 1] - vs_[j]);
        const size_t run = std::max<size_t>(1, POINTS_AT_ONCE / (nk * nq));
        std::vector<Evaluated> at;
        std::atomic<bool> failed {false};
        for (size_t i0 = 0; i0 < spans && !failed; i0 += run) {
            const size_t i1 = std::min(spans, i0 + run);
            at.resize((i1 - i0) * nk * nq);
            const int pieces = static_cast<int>(std::min<size_t>(i1 - i0, 64));
            OSD_Parallel::For(0, pieces, [&](int c) {
                try {
                    const occ::handle<BRepAdaptor_Surface> s
                        = occ::down_cast<BRepAdaptor_Surface>(s_.ShallowCopy());
                    if (s.IsNull()) {
                        failed = true;
                        return;
                    }
                    const size_t n = i1 - i0;
                    const size_t a = i0 + n * static_cast<size_t>(c) / static_cast<size_t>(pieces);
                    const size_t b
                        = i0 + n * static_cast<size_t>(c + 1) / static_cast<size_t>(pieces);
                    for (size_t i = a; i < b; ++i) {
                        const double um = 0.5 * (us_[i] + us_[i + 1]);
                        const double ur = 0.5 * (us_[i + 1] - us_[i]);
                        for (size_t k = 0; k < nk; ++k) {
                            const double v = vm + vr * nodes_[k];
                            for (size_t q = 0; q < nq; ++q) {
                                Evaluated& e = at[((i - i0) * nk + k) * nq + q];
                                s->D1(um + ur * g.x[q], v, e.p, e.du, e.dv);
                            }
                        }
                    }
                }
                catch (...) {
                    failed = true;
                }
            });
            if (failed) {
                break;
            }
            OSD_Parallel::For(0, static_cast<int>(nk), [&](int kk) {
                const size_t k = static_cast<size_t>(kk);
                for (size_t i = i0; i < i1; ++i) {
                    const double ur = 0.5 * (us_[i + 1] - us_[i]);
                    double* to = &r[(k * cols + i + 1) * N];
                    std::copy_n(&r[(k * cols + i) * N], N, to);
                    for (size_t q = 0; q < nq; ++q) {
                        const Evaluated& e = at[((i - i0) * nk + k) * nq + q];
                        add<N>(e.p.XYZ() - about_, e.du.XYZ().Crossed(e.dv.XYZ()), g.w[q] * ur, to);
                    }
                }
            });
        }
        if (failed) {
            throw Failed {};
        }
        return r;
    }

    // Row `j` worked out with `s`, a surface of its own.
    std::vector<double> rowOn(const BRepAdaptor_Surface& s, size_t j) const
    {
        const size_t cols = us_.size();
        std::vector<double> r(nodes_.size() * cols * N, 0.0);
        const Gauss& g = gauss(nu_);
        const double vm = 0.5 * (vs_[j] + vs_[j + 1]), vr = 0.5 * (vs_[j + 1] - vs_[j]);
        for (size_t i = 0; i + 1 < cols; ++i) {
            const double um = 0.5 * (us_[i] + us_[i + 1]), ur = 0.5 * (us_[i + 1] - us_[i]);
            for (size_t k = 0; k < nodes_.size(); ++k) {
                const double v = vm + vr * nodes_[k];
                double* to = &r[(k * cols + i + 1) * N];
                std::copy_n(&r[(k * cols + i) * N], N, to);
                for (size_t q = 0; q < g.x.size(); ++q) {
                    atOn(s, um + ur * g.x[q], v, g.w[q] * ur, to);
                }
            }
        }
        return r;
    }

    // What is integrated across the face at `v`, from its first u to `u`.
    void across_to(double u, double v, double w, double* out)
    {
        const size_t i = span(us_, u);
        const size_t j = span(vs_, v);
        const std::vector<double>& r = row(j);
        const size_t cols = us_.size();
        const double vm = 0.5 * (vs_[j] + vs_[j + 1]), vr = 0.5 * (vs_[j + 1] - vs_[j]);
        const double x = (v - vm) / vr;
        double bottom = 0.0;
        std::array<double, N> top {};
        bool on = false;
        for (size_t k = 0; k < nodes_.size() && !on; ++k) {
            const double d = x - nodes_[k];
            const double* h = &r[(k * cols + i) * N];
            if (std::abs(d) < 1e-14) {
                std::copy_n(h, N, top.begin());
                bottom = 1.0;
                on = true;
                break;
            }
            const double c = weights_[k] / d;
            bottom += c;
            for (int q = 0; q < N; ++q) {
                top[static_cast<size_t>(q)] += c * h[q];
            }
        }
        for (int q = 0; q < N; ++q) {
            out[q] += w * top[static_cast<size_t>(q)] / bottom;
        }
        // and the rest of its span
        const Gauss& g = gauss(nu_);
        const double um = 0.5 * (us_[i] + u), ur = 0.5 * (u - us_[i]);
        if (ur != 0.0) {
            for (size_t q = 0; q < g.x.size(); ++q) {
                at(um + ur * g.x[q], v, w * g.w[q] * ur, out);
            }
        }
    }

    // Where a piece of a side crosses the spans' edges.
    void crossings(const Side& side, double a, double b, std::vector<double>& cuts) const
    {
        constexpr int LOOKS = 12;
        gp_Pnt2d p = flatAt(side, a);
        double t0 = a;
        for (int k = 1; k <= LOOKS; ++k) {
            const double t1 = k == LOOKS ? b : a + (b - a) * k / LOOKS;
            const gp_Pnt2d q = flatAt(side, t1);
            for (int c = 0; c < 2; ++c) {
                const std::vector<double>& at = c == 0 ? us_ : vs_;
                double x0 = p.Coord(c + 1), x1 = q.Coord(c + 1);
                const double low = std::min(x0, x1), high = std::max(x0, x1);
                // one it runs along is none it crosses
                if (!(high - low > 1e-13 * (at.back() - at.front()))) {
                    continue;
                }
                // one at a look's end is taken from both sides: a piece of no
                // length between them is passed over
                auto it = std::lower_bound(at.begin(), at.end(), low);
                for (; it != at.end() && *it <= high; ++it) {
                    double lo = t0, hi = t1;
                    const bool up = x1 > x0;
                    for (int s = 0; s < 50 && hi - lo > 1e-14 * (std::abs(lo) + std::abs(hi) + 1e-300);
                         ++s) {
                        const double m = 0.5 * (lo + hi);
                        if ((flatAt(side, m).Coord(c + 1) < *it) == up) {
                            lo = m;
                        }
                        else {
                            hi = m;
                        }
                    }
                    cuts.push_back(0.5 * (lo + hi));
                }
            }
            p = q;
            t0 = t1;
        }
    }

    void along(const Side& side, double* out)
    {
        TopLoc_Location loc;
        double f, l;
        occ::handle<Geom_Curve> space;
        // evaluated from OCCT's table for a volume alone, as `Side::on`
        occ::handle<GeomAdaptor_Curve> curve;
        if (!BRep_Tool::Degenerated(side.edge) && BRep_Tool::SameParameter(side.edge)
            && BRep_Tool::SameRange(side.edge)) {
            space = BRep_Tool::Curve(side.edge, loc, f, l);
            if (N == VOLUME_ALONE && !space.IsNull()) {
                curve = new GeomAdaptor_Curve(space, f, l);
            }
        }
        const gp_Trsf& move = loc.Transformation();
        const bool moved = !loc.IsIdentity();
        const Gauss& g = gauss(nl_);
        const Gauss& two = gauss(N > VOLUME_ALONE ? 3 : 2);
        std::vector<double> cuts;
        for (size_t i = 0; i + 1 < side.pieces.size(); ++i) {
            const double a = side.pieces[i], b = side.pieces[i + 1];
            cuts.clear();
            cuts.push_back(a);
            crossings(side, a, b, cuts);
            cuts.push_back(b);
            std::sort(cuts.begin(), cuts.end());
            for (size_t c = 0; c + 1 < cuts.size(); ++c) {
                const double tm = 0.5 * (cuts[c] + cuts[c + 1]), tr = 0.5 * (cuts[c + 1] - cuts[c]);
                if (!(tr > 0.0)) {
                    continue;
                }
                for (size_t q = 0; q < g.x.size(); ++q) {
                    const double t = tm + tr * g.x[q];
                    gp_Pnt2d uv;
                    gp_Vec2d duv;
                    if constexpr (N == VOLUME_ALONE) {
                        side.on->D1(t, uv, duv);
                    }
                    else {
                        side.flat->D1(t, uv, duv);
                    }
                    const double w = side.way * g.w[q] * tr;
                    if (std::abs(duv.Y()) * tr > 1e-15 * (hi_[1] - lo_[1])) {
                        across_to(uv.X(), uv.Y(), w * duv.Y(), out);
                    }
                    // a weight by area is of the face alone: no strip adds to it
                    if (space.IsNull() || N > ALL) {
                        continue;
                    }
                    // the strip from the face to the edge in space
                    gp_Pnt on, at;
                    gp_Vec du, dv, way;
                    s_.D1(uv.X(), uv.Y(), on, du, dv);
                    if (curve.IsNull()) {
                        space->D1(t, at, way);
                    }
                    else {
                        curve->D1(t, at, way);
                    }
                    if (moved) {
                        at.Transform(move);
                        way.Transform(move);
                    }
                    const gp_XYZ over = at.XYZ() - on.XYZ();
                    const double reach = over.Modulus();
                    if (!(reach > 1e-12)) {
                        continue;
                    }
                    const gp_XYZ tangent = du.XYZ() * duv.X() + dv.XYZ() * duv.Y();
                    for (size_t k = 0; k < two.x.size(); ++k) {
                        const double s = 0.5 + 0.5 * two.x[k];
                        const gp_XYZ p = on.XYZ() + over * s - about_;
                        const gp_XYZ along = tangent * (1.0 - s) + way.XYZ() * s;
                        // to the right of the way round the face
                        add<N, false>(p, over.Crossed(along), w * 0.5 * two.w[k], out);
                    }
                }
            }
        }
    }

    gp_XYZ about_;
    TopoDS_Face face_;
    BRepAdaptor_Surface s_;
    std::vector<Side> sides_;
    std::array<double, 2> lo_ {}, hi_ {};
    std::vector<double> us_, vs_, nodes_, weights_;
    std::vector<std::vector<double>> rows_;
    int nu_ = 4;
    int nl_ = 8;
};

// A face OCCT alone can weigh (a mesh's, one with no edges): its volume,
// centre, inertia and area, as they add up.
void byOcct(const TopoDS_Face& face, const gp_XYZ& about, std::array<double, ALL>& out)
{
    GProp_GProps v(gp_Pnt(about.X(), about.Y(), about.Z()));
    BRepGProp::VolumeProperties(face, v);
    GProp_GProps a;
    BRepGProp::SurfaceProperties(face, a);
    const double m = v.Mass();
    const gp_XYZ c = v.CentreOfMass().XYZ() - about;
    const gp_Mat i = v.MatrixOfInertia();
    for (int k = 0; k < 3; ++k) {
        out[static_cast<size_t>(BY + 4 * k)] += m;
        out[static_cast<size_t>(FIRST + k)] += 4.0 * m * c.Coord(k + 1);
    }
    // the tensor about the centre, moved to `about`, as second moments
    const double trace = 0.5 * (i.Value(1, 1) + i.Value(2, 2) + i.Value(3, 3));
    const int of[6][2] = {{1, 1}, {2, 2}, {3, 3}, {1, 2}, {1, 3}, {2, 3}};
    for (int k = 0; k < 6; ++k) {
        const int r = of[k][0], q = of[k][1];
        const double own = r == q ? trace - i.Value(r, r) : -i.Value(r, q);
        out[static_cast<size_t>(SECOND + k)] += 5.0 * (own + m * c.Coord(r) * c.Coord(q));
    }
    out[AREA] += a.Mass();
}

// A face OCCT alone can weigh, by its area: its area and its moments by area
// about `about`, as they add up.
void byOcctArea(const TopoDS_Face& face, const gp_XYZ& about, std::array<double, BY_AREA>& out)
{
    GProp_GProps a(gp_Pnt(about.X(), about.Y(), about.Z()));
    BRepGProp::SurfaceProperties(face, a);
    const double m = a.Mass();
    const gp_XYZ c = a.CentreOfMass().XYZ() - about;
    const gp_Mat i = a.MatrixOfInertia();
    out[AREA] += m;
    for (int k = 0; k < 3; ++k) {
        out[static_cast<size_t>(AREA_FIRST + k)] += m * c.Coord(k + 1);
    }
    // the tensor about its centre, moved to `about`, as second moments
    const double trace = 0.5 * (i.Value(1, 1) + i.Value(2, 2) + i.Value(3, 3));
    const int of[6][2] = {{1, 1}, {2, 2}, {3, 3}, {1, 2}, {1, 3}, {2, 3}};
    for (int k = 0; k < 6; ++k) {
        const int r = of[k][0], q = of[k][1];
        const double own = r == q ? trace - i.Value(r, r) : -i.Value(r, q);
        out[static_cast<size_t>(AREA_SECOND + k)] += own + m * c.Coord(r) * c.Coord(q);
    }
}

// The middle of a box, and half its diagonal.
std::pair<gp_XYZ, double> middleOfBox(const Bnd_Box& box)
{
    if (box.IsVoid() || box.IsOpen()) {
        return {gp_XYZ(0.0, 0.0, 0.0), 1.0};
    }
    const gp_Pnt lo = box.CornerMin(), hi = box.CornerMax();
    return {(lo.XYZ() + hi.XYZ()) * 0.5, std::max(0.5 * lo.Distance(hi), 1e-12)};
}

// The middle of a shape's box, and half its diagonal.
std::pair<gp_XYZ, double> middle(const TopoDS_Shape& shape)
{
    Bnd_Box box;
    BRepBndLib::AddClose(shape, box);
    return middleOfBox(box);
}

// One face's share of what `total` adds up, worked out on its own.
struct Share {
    // integrated here (`Face`), its own way round; else OCCT's additions
    bool own = false;
    double way = 1.0;
    std::array<double, ALL> values {};
    // what stopped it, thrown where the face comes
    std::exception_ptr failed;
};

// Whether a shape's faces are worth weighing on threads: two or more of them
// freeform (a B-spline face takes milliseconds, an offset one more), or many.
// A few planes and cylinders take microseconds each, less than the threads.
bool worthThreads(const std::vector<TopoDS_Face>& faces)
{
    if (faces.size() >= 64) {
        return true;
    }
    int freeform = 0;
    for (const TopoDS_Face& f : faces) {
        TopLoc_Location l;
        const occ::handle<Geom_Surface>& g = BRep_Tool::Surface(f, l);
        if (!g.IsNull() && GeomAdaptor_Surface(g).GetType() > GeomAbs_Torus && ++freeform >= 2) {
            return true;
        }
    }
    return false;
}

// The faces that bound a shape, in the order they come.
std::vector<TopoDS_Face> bounding(const TopoDS_Shape& shape)
{
    std::vector<TopoDS_Face> faces;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face& f = TopoDS::Face(x.Current());
        if (f.Orientation() == TopAbs_FORWARD || f.Orientation() == TopAbs_REVERSED) {
            faces.push_back(f);
        }
    }
    return faces;
}

// Each face's integrals, worked out apart, on threads where they are worth
// it: the same to the bit whichever thread worked a face out, a failure kept
// where it came (a boolean weighs what it is made of and what
// it made, and on one thread that was most of a freeform part's rebuild).
// All about `about`; or what is integrated here each about its own of `own`,
// and only what OCCT weighs about `about`.
template<int N>
std::vector<Share> sharesOf(
    const std::vector<TopoDS_Face>& faces,
    const gp_XYZ& about,
    const std::vector<gp_XYZ>& own = {}
)
{
    std::vector<Share> shares(faces.size());
    // each face's integrator, none where OCCT weighs it (no surface, or one it
    // cannot integrate: `Failed` as it is made)
    std::vector<std::unique_ptr<Face<N>>> made(faces.size());
    const auto make = [&](int i) {
        const TopoDS_Face& f = faces[static_cast<size_t>(i)];
        Share& out = shares[static_cast<size_t>(i)];
        try {
            out.way = f.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
            TopLoc_Location none;
            if (BRep_Tool::Surface(f, none).IsNull()) {
                return;
            }
            try {
                made[static_cast<size_t>(i)] = std::make_unique<Face<N>>(
                    f, own.empty() ? about : own[static_cast<size_t>(i)]
                );
            }
            catch (const Failed&) {
            }
        }
        catch (...) {
            out.failed = std::current_exception();
        }
    };
    const auto weigh = [&](int i) {
        const TopoDS_Face& f = faces[static_cast<size_t>(i)];
        Share& out = shares[static_cast<size_t>(i)];
        if (out.failed) {
            return;
        }
        try {
            Face<N>* face = made[static_cast<size_t>(i)].get();
            if (face == nullptr) {
                byOcct(f, about, out.values);
                return;
            }
            try {
                const std::array<double, N> one = face->whole();
                for (const double value : one) {
                    if (!std::isfinite(value)) {
                        throw Failed {};
                    }
                }
                std::copy(one.begin(), one.end(), out.values.begin());
                out.own = true;
            }
            catch (const Failed&) {
                byOcct(f, about, out.values);
            }
        }
        catch (...) {
            out.failed = std::current_exception();
        }
        made[static_cast<size_t>(i)].reset();
    };
    // the row of a face of one row, of many points, worked out on threads: a face
    // of several has its rows worked out side by side instead, which spreading
    // each in turn was slower than
    const auto spread = [&](size_t i) {
        Face<N>* face = made[i].get();
        if (face == nullptr || shares[i].failed || face->rows() != 1
            || face->rowPoints() < SPREAD_POINTS) {
            return;
        }
        face->spreadRow(0);
    };
    if (faces.size() > 1 && worthThreads(faces)) {
        // a launch inside another (`pieces_wrong` weighs solids on threads)
        // takes only the threads that are free, else runs here: it never
        // waits on itself
        OSD_Parallel::For(0, static_cast<int>(faces.size()), make);
        // every row of each face of several, each on its own, then the faces:
        // a freeform face of many spans worked its rows out one after another
        // on one thread while the threads that had weighed the other faces
        // waited for it. Each is the row the face would have
        // worked out, so the sums are the same to the bit. A run of faces at a
        // time, whose tables fit in TABLES_AT_ONCE
        size_t from = 0;
        while (from < faces.size()) {
            std::vector<std::pair<size_t, size_t>> rows;
            size_t bytes = 0;
            size_t to = from;
            for (; to < faces.size(); ++to) {
                const Face<N>* face = made[to].get();
                if (face == nullptr || face->rows() < 2) {
                    continue;
                }
                if (bytes > 0 && bytes + face->tableBytes() > TABLES_AT_ONCE) {
                    break;
                }
                bytes += face->tableBytes();
                for (size_t j = 0; j < face->rows(); ++j) {
                    rows.emplace_back(to, j);
                }
            }
            OSD_Parallel::For(0, static_cast<int>(rows.size()), [&](int k) {
                const std::pair<size_t, size_t>& r = rows[static_cast<size_t>(k)];
                made[r.first]->makeRow(r.second);
            });
            for (size_t i = from; i < to; ++i) {
                spread(i);
            }
            OSD_Parallel::For(static_cast<int>(from), static_cast<int>(to), weigh);
            from = to;
        }
    }
    else {
        for (int i = 0; i < static_cast<int>(faces.size()); ++i) {
            make(i);
            spread(static_cast<size_t>(i));
            weigh(i);
        }
    }
    return shares;
}

// Adds a face's integrals to its shape's, the face turned `way` in it.
template<int N>
void addShare(const Share& s, double way, std::array<double, ALL>& sum)
{
    if (s.failed) {
        std::rethrow_exception(s.failed);
    }
    if (s.own) {
        for (int k = 0; k < N; ++k) {
            sum[static_cast<size_t>(k)]
                += (k == AREA ? 1.0 : way) * s.values[static_cast<size_t>(k)];
        }
    }
    else {
        // OCCT's additions touch each value once, onto nothing, so adding them
        // here adds what it would have added
        for (size_t k = 0; k < ALL; ++k) {
            sum[k] += s.values[k];
        }
    }
}

// A shape's faces' integrals, added up in the order the faces come, as one
// after another added them.
template<int N>
std::array<double, ALL> total(const TopoDS_Shape& shape, const gp_XYZ& about)
{
    std::array<double, ALL> sum {};
    for (const Share& s : sharesOf<N>(bounding(shape), about)) {
        addShare<N>(s, s.way, sum);
    }
    return sum;
}

// How far a shape reaches from `about`: its box's farthest corner, half its
// box's diagonal at least.
double reachFrom(const TopoDS_Shape& shape, const gp_XYZ& about)
{
    Bnd_Box box;
    BRepBndLib::AddClose(shape, box);
    double reach = middleOfBox(box).second;
    if (!box.IsVoid() && !box.IsOpen()) {
        const gp_Pnt lo = box.CornerMin(), hi = box.CornerMax();
        for (int k = 0; k < 8; ++k) {
            const gp_XYZ corner(
                k & 1 ? hi.X() : lo.X(), k & 2 ? hi.Y() : lo.Y(), k & 4 ? hi.Z() : lo.Z()
            );
            reach = std::max(reach, (corner - about).Modulus());
        }
    }
    return reach;
}

// What both answer: `half` half the diagonal of the box.
void whole(const std::array<double, ALL>& sum, double half, Weight& out)
{
    out.volume = (sum[BY] + sum[BY + 4] + sum[BY + 8]) / 3.0;
    out.area = sum[AREA];
    out.open = gp_XYZ(sum[OPEN], sum[OPEN + 1], sum[OPEN + 2]).Modulus();
    for (int i = 0; i < 3; ++i) {
        for (int j = 0; j < 3; ++j) {
            const double by = sum[static_cast<size_t>(BY + 3 * i + j)] - (i == j ? out.volume : 0.0);
            out.open = std::max(out.open, std::abs(by) / half);
        }
    }
    out.doubt = out.open * half;
}

}  // namespace

Weight weightOf(const TopoDS_Shape& shape)
{
    Weight out;
    if (shape.IsNull()) {
        return out;
    }
    const auto [about, half] = middle(shape);
    const std::array<double, ALL> sum = total<ALL>(shape, about);
    whole(sum, half, out);
    const double m = out.volume;
    if (m == 0.0) {
        out.centre = about;
        return out;
    }
    const gp_XYZ c(sum[FIRST] / 4.0 / m, sum[FIRST + 1] / 4.0 / m, sum[FIRST + 2] / 4.0 / m);
    out.centre = about + c;
    // about the centre, each a product of the coordinates over the volume
    double s[3][3];
    const int of[6][2] = {{0, 0}, {1, 1}, {2, 2}, {0, 1}, {0, 2}, {1, 2}};
    for (int k = 0; k < 6; ++k) {
        const int r = of[k][0], q = of[k][1];
        s[r][q] = sum[static_cast<size_t>(SECOND + k)] / 5.0 - m * c.Coord(r + 1) * c.Coord(q + 1);
        s[q][r] = s[r][q];
    }
    const double trace = s[0][0] + s[1][1] + s[2][2];
    for (int r = 0; r < 3; ++r) {
        for (int q = 0; q < 3; ++q) {
            out.inertia.SetValue(r + 1, q + 1, (r == q ? trace : 0.0) - s[r][q]);
        }
    }
    return out;
}

Weight areaWeight(const TopoDS_Shape& shape)
{
    Weight out;
    if (shape.IsNull()) {
        return out;
    }
    const gp_XYZ about = middle(shape).first;
    std::array<double, BY_AREA> sum {};
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face& f = TopoDS::Face(x.Current());
        if (f.Orientation() != TopAbs_FORWARD && f.Orientation() != TopAbs_REVERSED) {
            continue;
        }
        TopLoc_Location none;
        bool done = false;
        if (!BRep_Tool::Surface(f, none).IsNull()) {
            try {
                Face<BY_AREA> face(f, about);
                const std::array<double, BY_AREA> one = face.whole();
                for (const double value : one) {
                    if (!std::isfinite(value)) {
                        throw Failed {};
                    }
                }
                // what it weighs by area whichever way it faces
                sum[AREA] += one[AREA];
                for (int k = AREA_FIRST; k < BY_AREA; ++k) {
                    sum[static_cast<size_t>(k)] += one[static_cast<size_t>(k)];
                }
                done = true;
            }
            catch (const Failed&) {
            }
        }
        if (!done) {
            byOcctArea(f, about, sum);
        }
    }
    const double m = sum[AREA];
    out.area = m;
    if (!(m > 0.0)) {
        out.centre = about;
        return out;
    }
    const gp_XYZ c(sum[AREA_FIRST] / m, sum[AREA_FIRST + 1] / m, sum[AREA_FIRST + 2] / m);
    out.centre = about + c;
    double s[3][3];
    const int of[6][2] = {{0, 0}, {1, 1}, {2, 2}, {0, 1}, {0, 2}, {1, 2}};
    for (int k = 0; k < 6; ++k) {
        const int r = of[k][0], q = of[k][1];
        s[r][q] = sum[static_cast<size_t>(AREA_SECOND + k)] - m * c.Coord(r + 1) * c.Coord(q + 1);
        s[q][r] = s[r][q];
    }
    const double trace = s[0][0] + s[1][1] + s[2][2];
    for (int r = 0; r < 3; ++r) {
        for (int q = 0; q < 3; ++q) {
            out.inertia.SetValue(r + 1, q + 1, (r == q ? trace : 0.0) - s[r][q]);
        }
    }
    return out;
}

Weight volumeWeight(const TopoDS_Shape& shape)
{
    Weight out;
    if (shape.IsNull()) {
        return out;
    }
    const auto [about, half] = middle(shape);
    whole(total<VOLUME_ALONE>(shape, about), half, out);
    return out;
}

namespace {

// What a face's integrals are worked out from, by handle: its surface, and of
// each edge its curve on it (none where it keeps none, on a plane) and in
// space, with their ends. The same handles, the same integrals.
struct Made {
    occ::handle<Standard_Transient> what;
    double first = 0.0;
    double last = 0.0;

    bool operator==(const Made& other) const
    {
        return what == other.what && first == other.first && last == other.last;
    }
};

std::vector<Made> madeOf(const TopoDS_Face& face)
{
    std::vector<Made> out(1);
    TopLoc_Location none;
    out[0].what = BRep_Tool::Surface(face, none);
    for (TopExp_Explorer x(face.Oriented(TopAbs_FORWARD), TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge& e = TopoDS::Edge(x.Current());
        Made flat, space;
        bool kept = false;
        flat.what = BRep_Tool::CurveOnSurface(e, face, flat.first, flat.last, &kept);
        if (!kept) {
            flat.what.Nullify();
        }
        // (`Face::along` takes the strip up to it only where these say it may)
        if (!BRep_Tool::Degenerated(e) && BRep_Tool::SameParameter(e) && BRep_Tool::SameRange(e)) {
            space.what = BRep_Tool::Curve(e, none, space.first, space.last);
        }
        out.push_back(std::move(flat));
        out.push_back(std::move(space));
    }
    return out;
}

}  // namespace

namespace {

// A point of a face to integrate it about, the same whoever asks: its first
// corner. None: `else_`.
gp_XYZ cornerOf(const TopoDS_Face& face, const gp_XYZ& else_)
{
    const TopExp_Explorer x(face.Oriented(TopAbs_FORWARD), TopAbs_VERTEX);
    return x.More() ? BRep_Tool::Pnt(TopoDS::Vertex(x.Current())).XYZ() : else_;
}

// What a face integrated here weighs about `from`, about `to`.
void moveShare(Share& share, const gp_XYZ& from, const gp_XYZ& to)
{
    const gp_XYZ by = from - to;
    for (int i = 0; i < 3; ++i) {
        for (int j = 0; j < 3; ++j) {
            share.values[static_cast<size_t>(BY + 3 * i + j)]
                += by.Coord(i + 1) * share.values[static_cast<size_t>(OPEN + j)];
        }
    }
}

// What the faces weighed last came to, each about its corner, by every number
// the face is made of (`BOPAlgo_KeptMeetings`): a boolean makes the faces it
// cuts anew, most of them as they were.
class WeighedFaces {
public:
    using Key = BOPAlgo_KeptMeetings::Digest;

    static WeighedFaces& all()
    {
        static WeighedFaces one;
        return one;
    }

    // `face`'s, whichever way round it is used; none where its numbers do not
    // tell it.
    static std::optional<Key> keyOf(const TopoDS_Face& face)
    {
        const BOPAlgo_KeptMeetings::SideOf side
            = BOPAlgo_KeptMeetings::Of(face.Oriented(TopAbs_FORWARD));
        return side->IsKnown() ? std::optional<Key>(side->Of()) : std::nullopt;
    }

    bool find(const Key& key, Share& out)
    {
        const std::lock_guard<std::mutex> lock(mutex_);
        const auto known = at_.find(key);
        if (known == at_.end()) {
            return false;
        }
        kept_.splice(kept_.begin(), kept_, known->second);
        out = known->second->second;
        return true;
    }

    void keep(const Key& key, const Share& share)
    {
        const std::lock_guard<std::mutex> lock(mutex_);
        const auto [at, fresh] = at_.try_emplace(key);
        if (!fresh) {
            return;
        }
        kept_.emplace_front(key, share);
        at->second = kept_.begin();
        if (kept_.size() > MOST) {
            at_.erase(kept_.back().first);
            kept_.pop_back();
        }
    }

    void forget()
    {
        const std::lock_guard<std::mutex> lock(mutex_);
        at_.clear();
        kept_.clear();
    }

private:
    struct Hash {
        size_t operator()(const Key& key) const { return static_cast<size_t>(key.A); }
    };
    using Kept = std::list<std::pair<Key, Share>>;
    static constexpr size_t MOST = 8192;

    std::mutex mutex_;
    // the last asked for first
    Kept kept_;
    std::unordered_map<Key, Kept::iterator, Hash> at_;
};

}  // namespace

void forget_weights()
{
    WeighedFaces::all().forget();
}

struct Weigher::Faces {
    struct Kept {
        TopoDS_Face face;
        Share share;
        std::vector<Made> made;
        // what it is kept by (`WeighedFaces`)
        std::optional<WeighedFaces::Key> key;
        // the call it was last found the same in
        size_t round = 0;
    };

    gp_XYZ about;
    size_t round = 0;
    // whichever way round a face is used
    NCollection_DataMap<TopoDS_Shape, size_t, TopTools_ShapeMapHasher> at;
    std::vector<Kept> kept;
};

Weigher::Weigher(const gp_XYZ& about): faces_(std::make_unique<Faces>())
{
    faces_->about = about;
}

Weigher::~Weigher() = default;

std::vector<Weight> Weigher::of(
    const std::vector<TopoDS_Shape>& shapes,
    std::vector<std::exception_ptr>& failed
)
{
    Faces& all = *faces_;
    ++all.round;
    std::vector<std::vector<std::pair<TopoDS_Face, size_t>>> uses(shapes.size());
    std::vector<size_t> fresh;
    for (size_t i = 0; i < shapes.size(); ++i) {
        if (shapes[i].IsNull()) {
            continue;
        }
        for (const TopoDS_Face& f : bounding(shapes[i])) {
            size_t at = all.kept.size();
            if (const size_t* known = all.at.Seek(f)) {
                at = *known;
            }
            else {
                all.at.Bind(f, at);
                all.kept.emplace_back();
            }
            uses[i].emplace_back(f, at);
            Faces::Kept& one = all.kept[at];
            if (one.round == all.round) {
                continue;
            }
            // weighed for an earlier call: a boolean since may have given an
            // edge of it another curve
            std::vector<Made> made = madeOf(f);
            if (one.round == 0 || made != one.made) {
                one.face = f;
                one.made = std::move(made);
                one.key = WeighedFaces::keyOf(f);
                if (one.key && WeighedFaces::all().find(*one.key, one.share)) {
                    moveShare(one.share, cornerOf(f, all.about), all.about);
                }
                else {
                    fresh.push_back(at);
                }
            }
            one.round = all.round;
        }
    }
    std::vector<TopoDS_Face> faces;
    std::vector<gp_XYZ> corners;
    for (const size_t at : fresh) {
        faces.push_back(all.kept[at].face);
        corners.push_back(cornerOf(faces.back(), all.about));
    }
    std::vector<Share> shares = sharesOf<VOLUME_ALONE>(faces, all.about, corners);
    for (size_t k = 0; k < fresh.size(); ++k) {
        Faces::Kept& one = all.kept[fresh[k]];
        one.share = std::move(shares[k]);
        if (one.share.own && !one.share.failed) {
            if (one.key) {
                WeighedFaces::all().keep(*one.key, one.share);
            }
            moveShare(one.share, corners[k], all.about);
        }
    }
    std::vector<Weight> out(shapes.size());
    failed.assign(shapes.size(), nullptr);
    OSD_Parallel::For(0, static_cast<int>(shapes.size()), [&](int i) {
        const size_t k = static_cast<size_t>(i);
        if (shapes[k].IsNull()) {
            return;
        }
        try {
            const double reach = reachFrom(shapes[k], all.about);
            std::array<double, ALL> sum {};
            for (const auto& [face, at] : uses[k]) {
                const Faces::Kept& one = all.kept[at];
                if (!one.share.own && face.Orientation() != one.face.Orientation()) {
                    // OCCT weighs a face as it is turned
                    Share turned;
                    byOcct(face, all.about, turned.values);
                    addShare<VOLUME_ALONE>(turned, 1.0, sum);
                    continue;
                }
                const double way = face.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
                addShare<VOLUME_ALONE>(one.share, way, sum);
            }
            whole(sum, reach, out[k]);
        }
        catch (...) {
            failed[k] = std::current_exception();
        }
    });
    return out;
}

}  // namespace cad_occt
