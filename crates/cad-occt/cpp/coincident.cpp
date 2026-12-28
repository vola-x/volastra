// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Booleans of shapes that lie on each other along freeform faces: a hull and
// the shell made of it, a body and the solid thickened from its skin, two
// solids built on the one surface.
//
// OCCT looks for the curves two faces cross in by walking along them. Two flat
// or round faces that lie on each other it recognises, and looks for none; two
// freeform ones it does not, and every point of one is then on the other: it
// started a walk from each, for minutes, or without end. The faces need no such
// curves. Where one face ends on the other is found from their edges, before
// the faces are met, which is how OCCT builds two flat faces that lie on each
// other too. So the pairs that lie on each other are found first, and OCCT is
// told of them as faces that touch with nothing more to look for.
//
// Two faces that meet along an edge of one of them (one side of a hull and the
// other side of the shell made of it) could keep it walking without end too, up
// and down that edge. The edge is all they share, and is found as the edge it
// is, so they are left out as well where they cross nowhere else.
#include "cad-occt/cpp/coincident.h"

#include <BOPDS_DS.hxx>
#include <BOPDS_FaceInfo.hxx>
#include <BOPDS_Interf.hxx>
#include <BOPDS_Tools.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepTools.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <Geom_Surface.hxx>
#include <Precision.hxx>
#include <Standard_Real.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Face.hxx>
#include <algorithm>
#include <array>
#include <cmath>
#include <map>
#include <optional>
#include <set>

namespace cad_occt {

namespace {

// Whether OCCT meets a face of this kind with another of it by walking.
bool freeform(const TopoDS_Face& face)
{
    switch (BRepAdaptor_Surface(face, Standard_False).GetType()) {
        case GeomAbs_Plane:
        case GeomAbs_Cylinder:
        case GeomAbs_Cone:
        case GeomAbs_Sphere:
        case GeomAbs_Torus:
            return false;
        default:
            return true;
    }
}

// How many places a face is tried at each way: a few first, which turn down
// nearly every pair at the first of them, then enough to see two surfaces part.
constexpr int FEW = 5;
constexpr int MANY = 11;
// The fewest of them on both faces that say they lie on each other: fewer could
// be places two faces that cross happen to be tried where they do.
constexpr int ENOUGH = 4;

// A freeform face, what asking where a point is on it needs made once.
class Skin {
public:
    explicit Skin(const TopoDS_Face& face)
        : face_(face)
        , tolerance_(BRep_Tool::Tolerance(face))
    {
        BRepBndLib::Add(face, box_);
    }

    const TopoDS_Face& face() const { return face_; }
    const Bnd_Box& box() const { return box_; }
    double tolerance() const { return tolerance_; }

    // Points of it, `n` ways each, none on its edges.
    const std::vector<gp_Pnt>& tried(int n)
    {
        load();
        std::vector<gp_Pnt>& out = tried_[n];
        if (!out.empty()) {
            return out;
        }
        for (int i = 0; i < n; ++i) {
            for (int j = 0; j < n; ++j) {
                const gp_Pnt2d uv(
                    bounds_[0] + (bounds_[1] - bounds_[0]) * (i + 0.5) / n,
                    bounds_[2] + (bounds_[3] - bounds_[2]) * (j + 0.5) / n
                );
                if (inside_->Perform(uv) == TopAbs_IN) {
                    out.push_back(surface_->Value(uv.X(), uv.Y()));
                }
            }
        }
        return out;
    }

    // The place on its surface nearest a point.
    struct Foot {
        // whether it is inside the face's edges
        bool in = false;
        double distance = 0.0;
        // the surface's normal there, none (no length) at a pole, and how far
        // to that side of it the point is
        gp_Vec normal;
        double side = 0.0;
    };

    std::optional<Foot> foot(const gp_Pnt& p)
    {
        load();
        double u = 0.0, v = 0.0;
        if (!nearest(p, u, v)) {
            // round a seam, or where it folds: OCCT's search of all of it, a
            // hundred times the work
            if (!near_) {
                near_ = std::make_unique<GeomAPI_ProjectPointOnSurf>();
                near_->Init(surface_, bounds_[0], bounds_[1], bounds_[2], bounds_[3]);
            }
            near_->Perform(p);
            if (!near_->IsDone() || near_->NbPoints() == 0) {
                return std::nullopt;
            }
            near_->LowerDistanceParameters(u, v);
        }
        Foot out;
        out.in = inside_->Perform(gp_Pnt2d(u, v)) == TopAbs_IN;
        gp_Pnt at;
        out.normal = normal(u, v, at);
        out.distance = at.Distance(p);
        out.side = gp_Vec(at, p).Dot(out.normal);
        return out;
    }

private:
    // Its surface's normal at a place, one long; none where it has none.
    gp_Vec normal(double u, double v, gp_Pnt& at)
    {
        gp_Vec du, dv;
        surface_->D1(u, v, at, du, dv);
        const gp_Vec n = du.Crossed(dv);
        const double length = n.Magnitude();
        return length > 1e-12 ? n / length : gp_Vec();
    }

    // The place nearest `p`, from the nearest of a grid of them: where the way
    // to `p` is square to the surface, or on the border where it leaves it
    // there. Whether it was found.
    bool nearest(const gp_Pnt& p, double& u, double& v) const
    {
        size_t best = 0;
        double least = RealLast();
        for (size_t k = 0; k < grid_.size(); ++k) {
            const double d = grid_[k].SquareDistance(p);
            if (d < least) {
                least = d;
                best = k;
            }
        }
        const double du = bounds_[1] - bounds_[0];
        const double dv = bounds_[3] - bounds_[2];
        u = bounds_[0] + du * static_cast<double>(best / GRID) / (GRID - 1);
        v = bounds_[2] + dv * static_cast<double>(best % GRID) / (GRID - 1);
        for (int step = 0; step < 30; ++step) {
            gp_Pnt at;
            gp_Vec su, sv, suu, svv, suv;
            surface_->D2(u, v, at, su, sv, suu, svv, suv);
            const gp_Vec to(p, at);
            const double fu = to.Dot(su), fv = to.Dot(sv);
            double a = su.Dot(su) + to.Dot(suu), b = su.Dot(sv) + to.Dot(suv), c = sv.Dot(sv) + to.Dot(svv);
            if (a <= 0.0 || a * c - b * b <= 1e-12 * a * std::abs(c)) {
                // no least there: downhill, as if the surface were flat
                a = su.Dot(su);
                b = su.Dot(sv);
                c = sv.Dot(sv);
            }
            // held to the border it is pushed over, it goes along it
            const bool held_u = (u <= bounds_[0] && fu > 0.0) || (u >= bounds_[1] && fu < 0.0);
            const bool held_v = (v <= bounds_[2] && fv > 0.0) || (v >= bounds_[3] && fv < 0.0);
            double mu = 0.0, mv = 0.0;
            if (held_u && held_v) {
                return !closed_;
            }
            if (held_u) {
                mv = c > 0.0 ? -fv / c : 0.0;
            }
            else if (held_v) {
                mu = a > 0.0 ? -fu / a : 0.0;
            }
            else {
                const double det = a * c - b * b;
                if (det <= 0.0) {
                    return false;
                }
                mu = (b * fv - c * fu) / det;
                mv = (b * fu - a * fv) / det;
            }
            const double nu = std::clamp(u + mu, bounds_[0], bounds_[1]);
            const double nv = std::clamp(v + mv, bounds_[2], bounds_[3]);
            const bool still = std::abs(nu - u) <= 1e-10 * du && std::abs(nv - v) <= 1e-10 * dv;
            u = nu;
            v = nv;
            if (still) {
                const bool border = held_u || held_v;
                return !(border && closed_);
            }
        }
        return false;
    }

    void load()
    {
        if (inside_) {
            return;
        }
        surface_ = BRep_Tool::Surface(face_);
        BRepTools::UVBounds(face_, bounds_[0], bounds_[1], bounds_[2], bounds_[3]);
        inside_ = std::make_unique<BRepTopAdaptor_FClass2d>(face_, Precision::PConfusion());
        closed_ = surface_->IsUClosed() || surface_->IsVClosed();
        grid_.reserve(GRID * GRID);
        for (size_t i = 0; i < GRID; ++i) {
            for (size_t j = 0; j < GRID; ++j) {
                grid_.push_back(surface_->Value(
                    bounds_[0] + (bounds_[1] - bounds_[0]) * static_cast<double>(i) / (GRID - 1),
                    bounds_[2] + (bounds_[3] - bounds_[2]) * static_cast<double>(j) / (GRID - 1)
                ));
            }
        }
    }

    static constexpr size_t GRID = 17;

    TopoDS_Face face_;
    double tolerance_;
    Bnd_Box box_;
    occ::handle<Geom_Surface> surface_;
    std::array<double, 4> bounds_ {};
    // whether it meets itself somewhere, so what is over one border may be on
    // it past the other
    bool closed_ = false;
    std::vector<gp_Pnt> grid_;
    std::map<int, std::vector<gp_Pnt>> tried_;
    std::unique_ptr<BRepTopAdaptor_FClass2d> inside_;
    std::unique_ptr<GeomAPI_ProjectPointOnSurf> near_;
};

// What OCCT holds two faces to be one within.
double reachOf(const Skin& a, const Skin& b, double fuzzy)
{
    return std::max(a.tolerance() + b.tolerance() + fuzzy, Precision::Confusion());
}

// Whether every place of `a` tried that is over `b` is on it; how many are.
bool lies(Skin& a, Skin& b, int n, double within, int& on)
{
    Bnd_Box reach = b.box();
    reach.Enlarge(within);
    for (const gp_Pnt& p : a.tried(n)) {
        if (reach.IsOut(p)) {
            continue;
        }
        const std::optional<Skin::Foot> on_b = b.foot(p);
        if (!on_b || !on_b->in) {
            continue;
        }
        if (on_b->distance > within) {
            return false;
        }
        ++on;
    }
    return true;
}

bool lieOnEachOther(Skin& a, Skin& b, double fuzzy)
{
    TopLoc_Location la, lb;
    if (BRep_Tool::Surface(a.face(), la) == BRep_Tool::Surface(b.face(), lb) && la == lb) {
        return true;
    }
    const double within = reachOf(a, b, fuzzy);
    for (const int n : {FEW, MANY}) {
        int on = 0;
        if (!lies(a, b, n, within, on) || !lies(b, a, n, within, on)) {
            return false;
        }
        if (n == MANY) {
            return on >= ENOUGH;
        }
    }
    return false;
}

// Whether what is tried of `a` over `b` is clear of it, all to one side.
bool oneSide(Skin& a, Skin& b, double within)
{
    // two faces cross inside both their boxes, so between places no farther out
    // than one is from the next
    Bnd_Box reach = b.box();
    reach.Enlarge(within + 2.0 * std::sqrt(a.box().SquareExtent()) / MANY);
    int side = 0;
    for (const gp_Pnt& p : a.tried(MANY)) {
        if (reach.IsOut(p)) {
            continue;
        }
        const std::optional<Skin::Foot> foot = b.foot(p);
        if (!foot || !foot->in) {
            continue;
        }
        const int now = foot->side > 0.0 ? 1 : -1;
        if (foot->distance <= within || foot->normal.Magnitude() < 0.5 || (side != 0 && now != side)) {
            return false;
        }
        side = now;
    }
    return true;
}

// How two faces meet, by what of their edges lies on each.
struct Meeting {
    // an edge, or a piece of one, lies on both
    bool share = false;
    // an edge of one goes through or ends on the other, or a vertex of it lies
    // there, away from every edge they share: they cross from there, however
    // near its border
    bool elsewhere = false;
};

Meeting meeting(const BOPDS_DS& ds, int a, int b)
{
    Meeting out;
    if (!ds.HasFaceInfo(a) || !ds.HasFaceInfo(b)) {
        return out;
    }
    const auto real = [&](int v) {
        int same = v;
        return ds.HasShapeSD(v, same) ? same : v;
    };
    const BOPDS_FaceInfo& fa = ds.FaceInfo(a);
    const BOPDS_FaceInfo& fb = ds.FaceInfo(b);
    std::set<int> ends;
    for (const auto* of : {&fa.PaveBlocksOn(), &fa.PaveBlocksIn()}) {
        for (int k = 1; k <= of->Extent(); ++k) {
            const occ::handle<BOPDS_PaveBlock>& piece = (*of)(k);
            if (fb.PaveBlocksOn().Contains(piece) || fb.PaveBlocksIn().Contains(piece)) {
                out.share = true;
                int from = 0, to = 0;
                piece->Indices(from, to);
                ends.insert(real(from));
                ends.insert(real(to));
            }
        }
    }
    if (!out.share) {
        return out;
    }
    std::set<int> on_b;
    for (const auto* of : {&fb.VerticesOn(), &fb.VerticesIn()}) {
        for (NCollection_Map<int>::Iterator v(*of); v.More(); v.Next()) {
            on_b.insert(real(v.Value()));
        }
    }
    for (const auto* of : {&fa.VerticesOn(), &fa.VerticesIn()}) {
        for (NCollection_Map<int>::Iterator v(*of); v.More(); v.Next()) {
            const int at = real(v.Value());
            if (on_b.count(at) != 0 && ends.count(at) == 0) {
                out.elsewhere = true;
                return out;
            }
        }
    }
    return out;
}

}  // namespace

void SkipIterator::Intersect(const occ::handle<IntTools_Context>& context, const bool obb, const double fuzzy)
{
    BOPDS_Iterator::Intersect(context, obb, fuzzy);
    leaveOut(skip_);
}

void SkipIterator::leaveOut(const FacePairs& skip)
{
    const int ff = BOPDS_Tools::TypeToInteger(TopAbs_FACE, TopAbs_FACE);
    NCollection_DynamicArray<BOPDS_Pair>& pairs = myLists(ff);
    std::vector<BOPDS_Pair> kept;
    for (int i = 0; i < pairs.Length(); ++i) {
        int a, b;
        pairs(i).Indices(a, b);
        if (skip.count({std::min(a, b), std::max(a, b)}) == 0) {
            kept.push_back(pairs(i));
        }
    }
    if (static_cast<int>(kept.size()) != pairs.Length()) {
        pairs.Clear();
        for (const BOPDS_Pair& p : kept) {
            pairs.Append(p);
        }
    }
}

bool freeform_apart(const std::vector<TopoDS_Shape>& shapes)
{
    int with = 0;
    for (const TopoDS_Shape& s : shapes) {
        if (s.IsNull()) {
            continue;
        }
        for (TopExp_Explorer x(s, TopAbs_FACE); x.More(); x.Next()) {
            if (freeform(TopoDS::Face(x.Current()))) {
                ++with;
                break;
            }
        }
    }
    return with > 1;
}

void SkinFiller::Init(const Message_ProgressRange& range)
{
    BOPAlgo_PaveFiller::Init(range);
    if (HasErrors()) {
        return;
    }
    delete myIterator;
    static const FacePairs none;
    pairs_ = new SkipIterator(myAllocator, none);
    myIterator = pairs_;
    pairs_->SetRunParallel(myRunParallel);
    pairs_->SetDS(myDS);
    pairs_->Prepare(myContext, myUseOBB, myFuzzyValue);
}

void SkinFiller::PerformFF(const Message_ProgressRange& range)
{
    // the freeform pairs, and what of the edges lies on each of their faces:
    // found by now, from the edges
    std::vector<std::pair<int, int>> pairs;
    NCollection_Map<int> faces;
    std::map<int, bool> kinds;
    const auto isFreeform = [&](int f) {
        const auto [at, first] = kinds.try_emplace(f, false);
        if (first) {
            at->second = freeform(TopoDS::Face(myDS->Shape(f)));
        }
        return at->second;
    };
    for (myIterator->Initialize(TopAbs_FACE, TopAbs_FACE); myIterator->More(); myIterator->Next()) {
        int a, b;
        myIterator->Value(a, b);
        if (isFreeform(a) && isFreeform(b)) {
            pairs.emplace_back(std::min(a, b), std::max(a, b));
            faces.Add(a);
            faces.Add(b);
        }
    }
    myDS->UpdateFaceInfoOn(faces);
    myDS->UpdateFaceInfoIn(faces);
    // two that lie on each other, or meet in an edge, have one on both: only
    // those are looked at, which is few of the pairs whose boxes meet
    std::map<int, Skin> skins;
    const auto skin = [&](int f) -> Skin& {
        return skins.try_emplace(f, TopoDS::Face(myDS->Shape(f))).first->second;
    };
    FacePairs lying, skip;
    for (const std::pair<int, int>& pair : pairs) {
        const Meeting meet = meeting(*myDS, pair.first, pair.second);
        if (!meet.share) {
            continue;
        }
        Skin& a = skin(pair.first);
        Skin& b = skin(pair.second);
        const double within = reachOf(a, b, myFuzzyValue);
        if (lieOnEachOther(a, b, myFuzzyValue)) {
            lying.insert(pair);
            skip.insert(pair);
        }
        else if (!meet.elsewhere && oneSide(a, b, within) && oneSide(b, a, within)) {
            skip.insert(pair);
        }
    }
    pairs_->leaveOut(skip);
    BOPAlgo_PaveFiller::PerformFF(range);
    if (HasErrors()) {
        return;
    }
    // each pair lying on each other as two flat faces in one plane are: they
    // touch, and cross in no curve, so their pieces with the same edges are
    // found to be the one face
    for (const auto& [a, b] : lying) {
        BOPDS_InterfFF& touching = myDS->InterfFF().Appended();
        touching.SetIndices(a, b);
        touching.SetTangentFaces(true);
        touching.Init(0, 0);
    }
}

std::unique_ptr<SkinFiller> skin_filler(
    const std::vector<TopoDS_Shape>& shapes,
    double fuzzy,
    bool parallel,
    bool obb,
    const Message_ProgressRange& range,
    const BOPAlgo_SectionAttribute& curves
)
{
    auto filler = std::make_unique<SkinFiller>();
    NCollection_List<TopoDS_Shape> all;
    for (const TopoDS_Shape& s : shapes) {
        all.Append(s);
    }
    filler->SetArguments(all);
    filler->SetRunParallel(parallel);
    filler->SetNonDestructive(Standard_True);
    filler->SetFuzzyValue(fuzzy);
    filler->SetUseOBB(obb);
    filler->SetSectionAttribute(curves);
    filler->Perform(range);
    return filler;
}

}  // namespace cad_occt
