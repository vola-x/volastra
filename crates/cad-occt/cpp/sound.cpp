// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A boolean held to what it was made of.
//
// Where two bodies meet along a line or graze each other (a swept tube that
// starts on the axis of a post of its own diameter, two thick plates that meet
// along a knuckle), OCCT finds no curve or half of one, and what it then makes
// is a valid solid with a body, or a part of one, gone: its checker passes it
// and nothing says so. What can be told without it:
//
// - a result's solids close, where what they are made of did: each edge is
//   used as often one way as the other (`closes`), told by the topology, not
//   by integrating over the faces, which finds a hole in every gap a sewn
//   solid's tolerances close;
// - an add is no less than the greatest of its bodies and no more than them
//   all; a cut takes no more than its tools are, and adds nothing; what is in
//   common is no more than either;
// - each body's own pieces make it up, all weighed about one point, so the
//   strips between faces a tolerance apart come to the same in each;
// - a face that is gone was inside another body (an add), or outside (what is
//   in common), and one that stayed was not.
//
// The last is asked at points, a few of them where nothing looks odd. Every
// volume is held to with its own doubt (`Weight::doubt`, what its faces leave
// open times how far it reaches): next to nothing for a solid whole, so there
// a body lost is told to a part in a million; for one sewn from faces a
// tolerance apart, what the gaps can come to, which a slice through them can
// leave open in its pieces by thousands of mm3. Less than that lost from such
// a solid a boolean tells by its faces alone, and a slice not at all.
#include "cad-occt/cpp/sound.h"

#include <algorithm>
#include <cmath>
#include <exception>

#include <BOPAlgo_Builder.hxx>
#include <BRepBndLib.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepTools.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <Extrema_SurfaceGrid.hxx>
#include <Geom_Surface.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <NCollection_Map.hxx>
#include <OSD_Parallel.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

// How many places of it are looked at where nothing looks odd, of each side.
constexpr int FEW = 8;
// And where something does.
constexpr int MANY = 160;

Bnd_Box boxOf(const TopoDS_Shape& s)
{
    Bnd_Box box;
    BRepBndLib::Add(s, box, Standard_False);
    return box;
}

// The middle of a box.
gp_XYZ middleOf(const Bnd_Box& box)
{
    if (box.IsVoid()) {
        return gp_XYZ(0.0, 0.0, 0.0);
    }
    return (box.CornerMin().XYZ() + box.CornerMax().XYZ()) * 0.5;
}

// Whether a solid's faces close and agree which way is out: each edge, but a
// degenerate one, used as often one way as the other. A face gone leaves its
// edges used once; a face turned the wrong way has its edges used the same
// way twice; a seam is used both ways by its own face. Exact, and blind to
// the gaps a sewn solid's tolerances close, which are no hole: an integral
// over the faces finds them one, by a few parts in a million.
bool closes(const TopoDS_Shape& solid)
{
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> uses;
    for (TopExp_Explorer x(solid, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge& edge = TopoDS::Edge(x.Current());
        const TopAbs_Orientation way = edge.Orientation();
        if (BRep_Tool::Degenerated(edge) || (way != TopAbs_FORWARD && way != TopAbs_REVERSED)) {
            continue;
        }
        const int one = way == TopAbs_FORWARD ? 1 : -1;
        if (int* n = uses.ChangeSeek(edge)) {
            *n += one;
        }
        else {
            uses.Bind(edge, one);
        }
    }
    for (NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher>::Iterator i(uses); i.More(); i.Next()) {
        if (i.Value() != 0) {
            return false;
        }
    }
    return true;
}

struct Solid {
    TopoDS_Shape shape;
    Bnd_Box box;
    Weight weight;
    size_t side = 0;
    std::unique_ptr<BRepClass3d_SolidClassifier> classifier;

    // Whether a point is near enough to be asked after.
    bool by(const gp_Pnt& p, double near) const
    {
        Bnd_Box reach = box;
        reach.Enlarge(near);
        return !reach.IsOut(p);
    }

    bool closed() const
    {
        return weight.volume > 0.0 && closes(shape);
    }

    // Whether `p` is in it, out of it, or within `near` of its faces.
    TopAbs_State at(const gp_Pnt& p, double near)
    {
        if (!by(p, near)) {
            return TopAbs_OUT;
        }
        if (!classifier) {
            classifier = std::make_unique<BRepClass3d_SolidClassifier>(shape);
        }
        classifier->Perform(p, near);
        return classifier->State();
    }

    // `at`, asked again either side of `p` before it is believed: OCCT's
    // classifier can call a point lying on a face IN at any tolerance, where
    // its ray runs along the face (a Normal Cut's panel piece flush with the
    // wall its bend piece left). IN on one side and OUT on
    // another, a face is within reach: ON, it cannot be told.
    TopAbs_State atCarefully(const gp_Pnt& p, double near)
    {
        const TopAbs_State s = at(p, near);
        if ((s != TopAbs_IN && s != TopAbs_OUT) || !by(p, near)) {
            return s;
        }
        // a face `near` away at any slant crosses one of the six steps
        const double reach = 2.0 * near;
        for (int axis = 1; axis <= 3; ++axis) {
            for (const double sign : {-1.0, 1.0}) {
                gp_XYZ step(0.0, 0.0, 0.0);
                step.SetCoord(axis, sign * reach);
                const TopAbs_State t = at(gp_Pnt(p.XYZ() + step), 1e-3 * near);
                if ((t == TopAbs_IN || t == TopAbs_OUT) && t != s) {
                    return TopAbs_ON;
                }
            }
        }
        return s;
    }
};

// Points inside a face, at most `most`.
std::vector<gp_Pnt> pointsIn(const TopoDS_Face& face, int most)
{
    std::vector<gp_Pnt> out;
    TopLoc_Location loc;
    const occ::handle<Geom_Surface> s = BRep_Tool::Surface(face, loc);
    if (s.IsNull()) {
        return out;
    }
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    if (!(u1 > u0) || !(v1 > v0)) {
        return out;
    }
    BRepTopAdaptor_FClass2d in(face, Precision::PConfusion());
    const gp_Trsf move = loc.Transformation();
    // the middle first, then a grid off it and off the middles of the sides
    const int side = most <= 2 ? 3 : most <= 9 ? 5 : 9;
    std::vector<std::pair<int, int>> order;
    for (int i = 0; i < side; ++i) {
        for (int j = 0; j < side; ++j) {
            order.emplace_back(i, j);
        }
    }
    const int mid = side / 2;
    std::sort(order.begin(), order.end(), [mid](const auto& a, const auto& b) {
        const auto far = [mid](const std::pair<int, int>& c) {
            return std::abs(c.first - mid) + std::abs(c.second - mid);
        };
        return far(a) < far(b);
    });
    for (const auto& [i, j] : order) {
        if (static_cast<int>(out.size()) >= most) {
            break;
        }
        const double u = u0 + (u1 - u0) * (i + 0.5 + 0.017 * j) / (side + 0.2);
        const double v = v0 + (v1 - v0) * (j + 0.5 + 0.013 * i) / (side + 0.2);
        if (in.Perform(gp_Pnt2d(u, v)) != TopAbs_IN) {
            continue;
        }
        gp_Pnt p = s->Value(u, v);
        p.Transform(move);
        out.push_back(p);
    }
    return out;
}

std::vector<TopoDS_Shape> solidsIn(const TopoDS_Shape& s)
{
    std::vector<TopoDS_Shape> out;
    for (TopExp_Explorer x(s, TopAbs_SOLID); x.More(); x.Next()) {
        out.push_back(x.Current());
    }
    return out;
}

// Whether a shape is solids and nothing besides.
bool onlySolids(const TopoDS_Shape& s)
{
    return TopExp_Explorer(s, TopAbs_SOLID).More()
        && !TopExp_Explorer(s, TopAbs_FACE, TopAbs_SOLID).More()
        && !TopExp_Explorer(s, TopAbs_EDGE, TopAbs_FACE).More()
        && !TopExp_Explorer(s, TopAbs_VERTEX, TopAbs_EDGE).More();
}

}  // namespace

struct Sound::Parts {
    // the grids points are projected on their faces from, made once for the
    // boolean and what holds it to its parts (OCCT's patch 0061)
    Extrema_SurfaceGrid::KeepOpen grids;
    uint8_t op = 0;
    // the arguments' solids and then the tools', the two sides
    std::vector<Solid> solids;
    // every one closed, and nothing else among them
    bool whole = true;
    // what weighs them and what is made of them, about the middle of them all
    std::unique_ptr<Weigher> weigher;
    // the last result's volume and doubt (`Sound::weighed`)
    std::vector<double> result;

    // What each of `shapes` weighs, throwing where the first that cannot be
    // weighed would have.
    std::vector<Weight> weigh(const std::vector<TopoDS_Shape>& shapes)
    {
        std::vector<std::exception_ptr> failed;
        std::vector<Weight> out = weigher->of(shapes, failed);
        for (const std::exception_ptr& f : failed) {
            if (f) {
                std::rethrow_exception(f);
            }
        }
        return out;
    }

    // Whether `p`, on a face of solid `own`, is in one of another: of those
    // the other side, or of any other (`any`); asked either side of it where
    // `careful` (`Solid::atCarefully`).
    TopAbs_State inOthers(
        size_t own,
        const gp_Pnt& p,
        double near,
        bool any,
        bool mine,
        bool careful = false
    )
    {
        TopAbs_State found = TopAbs_OUT;
        for (size_t k = 0; k < solids.size(); ++k) {
            if (k == own) {
                continue;
            }
            const bool same = solids[k].side == solids[own].side;
            if (!any && same != mine) {
                continue;
            }
            const TopAbs_State s = careful ? solids[k].atCarefully(p, near) : solids[k].at(p, near);
            if (s == TopAbs_IN) {
                return s;
            }
            if (s != TopAbs_OUT) {
                found = TopAbs_ON;
            }
        }
        return found;
    }

    // Whether a point of a face of solid `own` should be on the result;
    // ON: it cannot be told.
    TopAbs_State belongs(size_t own, const gp_Pnt& p, double near, bool careful = false)
    {
        const bool tool = solids[own].side == 1;
        if (op == 0) {
            const TopAbs_State s = inOthers(own, p, near, true, false, careful);
            return s == TopAbs_IN ? TopAbs_OUT : s == TopAbs_OUT ? TopAbs_IN : TopAbs_ON;
        }
        // inside another of its own side, it is no face of what they make
        const TopAbs_State own_side = inOthers(own, p, near, false, true, careful);
        if (own_side != TopAbs_OUT) {
            return own_side == TopAbs_IN ? TopAbs_OUT : TopAbs_ON;
        }
        const TopAbs_State s = inOthers(own, p, near, false, false, careful);
        if (s == TopAbs_ON || s == TopAbs_UNKNOWN) {
            return TopAbs_ON;
        }
        // in common, and a cut's tool's: inside the other side. A cut body's
        // own: outside
        const bool inside = op == 2 || tool;
        return (s == TopAbs_IN) == inside ? TopAbs_IN : TopAbs_OUT;
    }
};

Sound::Sound(
    uint8_t op,
    const std::vector<TopoDS_Shape>& args,
    const std::vector<TopoDS_Shape>& tools
): parts_(std::make_unique<Parts>())
{
    parts_->op = op;
    for (size_t side = 0; side < 2; ++side) {
        for (const TopoDS_Shape& s : side == 0 ? args : tools) {
            if (!onlySolids(s)) {
                parts_->whole = false;
            }
            // solids of one argument that meet: OCCT does not intersect an
            // argument with itself, and what it makes of them is no add of
            // them (a pattern's copies that overlap, kept as one body)
            const size_t first = parts_->solids.size();
            for (const TopoDS_Shape& solid : solidsIn(s)) {
                const Bnd_Box box = boxOf(solid);
                for (size_t j = first; j < parts_->solids.size(); ++j) {
                    if (!parts_->solids[j].box.IsOut(box)) {
                        parts_->whole = false;
                    }
                }
                Solid one;
                one.shape = solid;
                one.box = box;
                one.side = side;
                parts_->solids.push_back(std::move(one));
            }
        }
    }
    Bnd_Box all;
    for (const Solid& one : parts_->solids) {
        all.Add(one.box);
    }
    parts_->weigher = std::make_unique<Weigher>(middleOf(all));
    std::vector<TopoDS_Shape> shapes;
    for (const Solid& one : parts_->solids) {
        shapes.push_back(one.shape);
    }
    const std::vector<Weight> weights = parts_->weigh(shapes);
    for (size_t k = 0; k < weights.size(); ++k) {
        Solid& one = parts_->solids[k];
        one.weight = weights[k];
        if (!one.closed()) {
            parts_->whole = false;
        }
    }
}

Sound::~Sound() = default;

std::vector<double> Sound::weighed() const
{
    if (parts_->result.empty()) {
        return {};
    }
    double volume = 0.0, doubt = 0.0;
    for (const Solid& s : parts_->solids) {
        if (s.side == 0) {
            volume += s.weight.volume;
            doubt += s.weight.doubt;
        }
    }
    return {volume, doubt, parts_->result[0], parts_->result[1]};
}

const char* Sound::wrong(BRepAlgoAPI_BuilderAlgo& algo, double fuzzy, bool closely)
{
    Parts& all = *parts_;
    all.result.clear();
    if (!all.whole || all.solids.empty()) {
        return nullptr;
    }
    const TopoDS_Shape result = algo.Shape();
    if (result.IsNull()) {
        return nullptr;
    }
    const auto input = [&](size_t k) -> const TopoDS_Shape& { return all.solids[k].shape; };

    double volume = 0.0, area = 0.0, doubt = 0.0;
    const std::vector<TopoDS_Shape> made = solidsIn(result);
    for (const TopoDS_Shape& s : made) {
        if (!closes(s)) {
            return "its faces do not close";
        }
    }
    for (const Weight& w : all.weigh(made)) {
        volume += w.volume;
        area += w.area;
        doubt += w.doubt;
    }
    all.result = {volume, doubt};
    // what its edges' tolerances can hide, and what the gaps a sewing closed
    // can come to
    double side[2] = {0.0, 0.0}, most = 0.0, faces = 0.0;
    for (const Solid& s : all.solids) {
        side[s.side] += s.weight.volume;
        most = std::max(most, s.weight.volume);
        faces += s.weight.area;
        doubt += s.weight.doubt;
    }
    const double near = std::max(1e-5, 4.0 * fuzzy);
    const double slack = 1e-6 * (side[0] + side[1]) + near * (faces + area) + doubt;
    switch (all.op) {
        case 0:
            if (volume < most - slack || volume > side[0] + side[1] + slack) {
                return "its volume is none an add can come to";
            }
            break;
        case 1:
            if (volume > side[0] + slack || volume < side[0] - side[1] - slack) {
                return "its volume is none a cut can come to";
            }
            break;
        default:
            if (volume > std::min(side[0], side[1]) + slack) {
                return "its volume is none two bodies can have in common";
            }
    }

    // each body's pieces make it up: looked at once something was wrong, as
    // weighing them all takes as long as the rest
    const BOPAlgo_PBuilder builder = closely ? algo.Builder() : nullptr;
    if (builder) {
        for (size_t k = 0; k < all.solids.size(); ++k) {
            const NCollection_List<TopoDS_Shape>* images = builder->Images().Seek(input(k));
            if (!images || images->IsEmpty()) {
                continue;
            }
            double sum = 0.0, skin = 0.0, unsure = 0.0;
            std::vector<TopoDS_Shape> pieces;
            for (const TopoDS_Shape& i : *images) {
                if (i.ShapeType() != TopAbs_SOLID) {
                    sum = -1.0;
                    break;
                }
                pieces.push_back(i);
            }
            if (sum < 0.0) {
                continue;
            }
            for (const Weight& w : all.weigh(pieces)) {
                sum += w.volume;
                skin += w.area;
                unsure += w.doubt;
            }
            const Weight& w = all.solids[k].weight;
            if (std::abs(sum - w.volume)
                > 1e-6 * w.volume + near * (w.area + skin) + w.doubt + unsure) {
                return "a body's pieces do not make it up";
            }
        }
    }

    // what is gone and what stayed, at points: what stayed only where what
    // they came to says they share nothing, or something was wrong before
    const bool apart = all.op == 0   ? volume > side[0] + side[1] - slack
                       : all.op == 1 ? volume > side[0] - slack
                                     : volume < slack;
    NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> there;
    for (TopExp_Explorer x(result, TopAbs_FACE); x.More(); x.Next()) {
        there.Add(x.Current());
    }
    const auto onIt = [&there](const TopoDS_Shape& f) {
        return there.Contains(f) || there.Contains(f.Reversed());
    };
    const double off = 10.0 * near;
    int left[2] = {closely ? MANY : FEW, closely ? MANY : FEW};
    const int each = closely ? 9 : 2;
    // whether a place of a face of solid `k` is as it should be
    const auto right = [&](size_t k, const gp_Pnt& p, bool on) {
        bool asked = false;
        for (size_t j = 0; j < all.solids.size() && !asked; ++j) {
            asked = j != k && all.solids[j].by(p, off);
        }
        if (asked) {
            --left[all.solids[k].side];
        }
        const auto fits = [on](TopAbs_State should) {
            return should == TopAbs_ON || should == TopAbs_UNKNOWN || on == (should == TopAbs_IN);
        };
        // asked again either side of it before it is held against the result
        return fits(all.belongs(k, p, off)) || fits(all.belongs(k, p, off, true));
    };
    // what is gone: less of it, and each place of it tells more
    for (size_t k = 0; k < all.solids.size(); ++k) {
        ShapeMap before;
        TopExp::MapShapes(input(k), TopAbs_FACE, before);
        for (int i = 1; i <= before.Extent() && left[all.solids[k].side] > 0; ++i) {
            if (!algo.Modified(before(i)).IsEmpty() || onIt(before(i))) {
                continue;
            }
            for (const gp_Pnt& p : pointsIn(TopoDS::Face(before(i)), each)) {
                if (!right(k, p, false)) {
                    return "a face that should be there is gone";
                }
            }
        }
    }
    if (!apart && !closely) {
        return nullptr;
    }
    left[0] = left[1] = closely ? MANY : 2 * FEW;
    for (size_t k = 0; k < all.solids.size(); ++k) {
        Bnd_Box reach;
        for (size_t j = 0; j < all.solids.size(); ++j) {
            if (j != k) {
                reach.Add(all.solids[j].box);
            }
        }
        reach.Enlarge(off);
        ShapeMap before;
        TopExp::MapShapes(input(k), TopAbs_FACE, before);
        std::vector<TopoDS_Face> stayed;
        for (int i = 1; i <= before.Extent(); ++i) {
            const NCollection_List<TopoDS_Shape>& images = algo.Modified(before(i));
            if (images.IsEmpty()) {
                if (onIt(before(i))) {
                    stayed.push_back(TopoDS::Face(before(i)));
                }
                continue;
            }
            for (const TopoDS_Shape& m : images) {
                if (m.ShapeType() == TopAbs_FACE && onIt(m)) {
                    stayed.push_back(TopoDS::Face(m));
                }
            }
        }
        for (const TopoDS_Face& f : stayed) {
            if (left[all.solids[k].side] <= 0) {
                break;
            }
            if (boxOf(f).IsOut(reach)) {
                continue;
            }
            for (const gp_Pnt& p : pointsIn(f, closely ? 9 : 4)) {
                if (!right(k, p, true)) {
                    return "a face that should be gone is there";
                }
            }
        }
    }
    return nullptr;
}

const char* pieces_wrong(
    const TopoDS_Shape& base,
    const std::vector<TopoDS_Shape>& pieces,
    double fuzzy
)
{
    if (!onlySolids(base) || pieces.empty()) {
        return nullptr;
    }
    // the whole and its pieces weighed about one point
    const gp_XYZ about = middleOf(boxOf(base));
    // every solid, the whole's first and then each piece's in turn, weighed
    // and its faces checked side by side, then taken in that order below: the
    // same sums, so the same answer, as one after another (much of a Cut of many bodies went in weighing them on one thread)
    std::vector<TopoDS_Shape> solids = solidsIn(base);
    const size_t inBase = solids.size();
    std::vector<char> plain(pieces.size(), 0);
    std::vector<size_t> pieceOf;
    for (size_t i = 0; i < pieces.size(); ++i) {
        plain[i] = onlySolids(pieces[i]);
        if (!plain[i]) {
            continue;
        }
        for (const TopoDS_Shape& s : solidsIn(pieces[i])) {
            solids.push_back(s);
            pieceOf.push_back(i);
        }
    }
    std::vector<char> closed(solids.size(), 0);
    std::vector<std::exception_ptr> weighing, checking(solids.size());
    OSD_Parallel::For(0, static_cast<int>(solids.size()), [&](int k) {
        try {
            closed[k] = closes(solids[k]);
        } catch (...) {
            checking[k] = std::current_exception();
        }
    });
    Weigher weigher(about);
    const std::vector<Weight> weights = weigher.of(solids, weighing);
    // as one after another: what each step asked, in its order, a failure
    // where it came
    const auto weight = [&](size_t k) -> const Weight& {
        if (weighing[k]) {
            std::rethrow_exception(weighing[k]);
        }
        return weights[k];
    };
    const auto closesAt = [&](size_t k) {
        if (checking[k]) {
            std::rethrow_exception(checking[k]);
        }
        return closed[k] != 0;
    };
    double volume = 0.0, area = 0.0, doubt = 0.0;
    for (size_t k = 0; k < inBase; ++k) {
        const Weight& w = weight(k);
        if (!(w.volume > 0.0) || !closesAt(k)) {
            return nullptr;
        }
        volume += w.volume;
        area += w.area;
        doubt += w.doubt;
    }
    double sum = 0.0, skin = 0.0;
    size_t k = inBase;
    for (size_t i = 0; i < pieces.size(); ++i) {
        if (!plain[i]) {
            return nullptr;
        }
        for (; k < solids.size() && pieceOf[k - inBase] == i; ++k) {
            if (!closesAt(k)) {
                return "a piece's faces do not close";
            }
            const Weight& w = weight(k);
            sum += w.volume;
            skin += w.area;
            doubt += w.doubt;
        }
    }
    const double near = std::max(1e-5, 4.0 * fuzzy);
    if (std::abs(sum - volume) > 1e-6 * volume + near * (area + skin) + doubt) {
        return "its pieces do not make it up";
    }
    return nullptr;
}

}  // namespace cad_occt
