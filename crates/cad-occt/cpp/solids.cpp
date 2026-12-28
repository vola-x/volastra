// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Solid features after the core, each OCCT's call sequence as FreeCAD
// makes it, with its history for naming (src/solids_ffi.rs). FreeCAD's
// sources, 26.3: src/Mod/Part/App/ExtrusionHelper.cpp (makeElementDraft,
// createTaperedPrismOffset), BRepOffsetAPI_MakeOffsetFix.cpp (its single
// edge trick), TopoShapeExpansion.cpp (splitWires 5570, makeElementOffset
// 2521, makeElementThickSolid 3078, makeElementDraft 4930),
// PartFeatures.cpp (Part::Thickness 431), PartDesign FeatureDraft.cpp.
// Where FreeCAD is wrong the difference is said at the call.
#include "cad-occt/src/solids_ffi.rs.h"
#include "cad-occt/cpp/coincident.h"
#include "cad-occt/cpp/booleans.h"

#include <algorithm>
#include <cmath>
#include <functional>
#include <list>
#include <vector>

#include <BOPTools_AlgoTools3D.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepFill.hxx>
#include <BRepLib.hxx>
#include <GCE2d_MakeSegment.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_Curve.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <GeomConvert.hxx>
#include <GeomConvert_ApproxCurve.hxx>
#include <GeomConvert_CompCurveToBSplineCurve.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <ShapeFix_Face.hxx>
#include <ShapeFix_Solid.hxx>
#include <TColgp_HArray1OfPnt.hxx>
#include <TColgp_HArray1OfPnt2d.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <gp_Ax3.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <ElSLib.hxx>
#include <Geom_Plane.hxx>
#include <IntTools_Context.hxx>
#include <gp_Pnt2d.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <OSD_Parallel.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepLProp_SLProps.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <gp_Lin.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepOffsetAPI_DraftAngle.hxx>
#include <BRepOffsetAPI_MakeOffset.hxx>
#include <BRepOffsetAPI_MakeOffsetShape.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRepOffset_Analyse.hxx>
#include <BRepOffset_Interval.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepTools.hxx>
#include <BRep_Tool.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <BRep_Builder.hxx>
#include <Geom_Circle.hxx>
#include <Geom_Line.hxx>
#include <Bnd_Box.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <ShapeFix_Wire.hxx>
#include <StdFail_NotDone.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>

namespace cad_occt {

namespace {

// OCCT's own threads for its parallel work, as FreeCAD runs it (its
// makeElementBoolean sets them before every boolean, so its process has
// them from its first): TBB's, which OCCT takes unless told, made a
// parallel cut two to three times slower than the serial one here, and
// OCCT's a third faster (a drafted plate's hole cut).
// Set once, when the bridge loads, so no operation's speed depends on
// which ran before it.
const bool OCCT_THREADS = [] {
    OSD_Parallel::SetUseOcctThreads(Standard_True);
    return true;
}();

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

// ops.cpp's relations (cad-occt's Relation).
enum : uint32_t { Same = 0, Modified = 1, Generated = 2, First = 3, Last = 4, Image = 5 };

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

int kindIndex(TopAbs_ShapeEnum type)
{
    switch (type) {
        case TopAbs_VERTEX:
            return 0;
        case TopAbs_EDGE:
            return 1;
        case TopAbs_FACE:
            return 2;
        default:
            return -1;
    }
}

const TopAbs_ShapeEnum KINDS[3] = {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE};

struct Maps {
    ShapeMap of[3];
    explicit Maps(const TopoDS_Shape& s)
    {
        if (!s.IsNull()) {
            for (int k = 0; k < 3; ++k) {
                TopExp::MapShapes(s, KINDS[k], of[k]);
            }
        }
    }
};

struct Runs {
    std::vector<uint32_t> links;
    std::vector<uint32_t> deleted;

    void link(uint32_t input, int kind, int from, uint32_t relation, int toKind, int to)
    {
        links.insert(links.end(), {
            input,
            static_cast<uint32_t>(kind),
            static_cast<uint32_t>(from),
            relation,
            static_cast<uint32_t>(toKind),
            static_cast<uint32_t>(to)
        });
    }

    void to(const Maps& result, uint32_t input, int kind, int from, uint32_t relation, const TopoDS_Shape& to)
    {
        if (to.IsNull()) {
            return;
        }
        const int k = kindIndex(to.ShapeType());
        if (k < 0) {
            return;
        }
        const int j = result.of[k].FindIndex(to);
        if (j > 0) {
            link(input, kind, from, relation, k, j);
        }
    }

    void gone(uint32_t input, int kind, int index)
    {
        deleted.insert(deleted.end(), {input, static_cast<uint32_t>(kind), static_cast<uint32_t>(index)});
    }
};

template<class Algo>
void history(Algo& algo, const TopoDS_Shape& input, uint32_t inputNo, const Maps& result, Runs& out)
{
    const Maps in(input);
    for (int k = 0; k < 3; ++k) {
        const ShapeMap& m = in.of[k];
        for (int i = 1; i <= m.Extent(); ++i) {
            const TopoDS_Shape& s = m(i);
            const int same = result.of[k].FindIndex(s);
            if (same > 0) {
                out.link(inputNo, k, i, Same, k, same);
            }
            for (const TopoDS_Shape& x : algo.Modified(s)) {
                out.to(result, inputNo, k, i, Modified, x);
            }
            for (const TopoDS_Shape& x : algo.Generated(s)) {
                out.to(result, inputNo, k, i, Generated, x);
            }
            if (same <= 0 && algo.IsDeleted(s)) {
                out.gone(inputNo, k, i);
            }
        }
    }
}

Made made(const TopoDS_Shape& shape, Runs& runs)
{
    Made out;
    out.shape = std::make_unique<Shape>();
    out.shape->shape = shape;
    out.links = std::make_unique<std::vector<uint32_t>>(std::move(runs.links));
    out.deleted = std::make_unique<std::vector<uint32_t>>(std::move(runs.deleted));
    return out;
}

TopoDS_Shape oneOrCompound(const std::vector<TopoDS_Shape>& shapes)
{
    if (shapes.size() == 1) {
        return shapes.front();
    }
    TopoDS_Compound compound;
    BRep_Builder builder;
    builder.MakeCompound(compound);
    for (const TopoDS_Shape& s : shapes) {
        builder.Add(compound, s);
    }
    return compound;
}

gp_Pnt pnt(const std::array<double, 3>& p)
{
    return gp_Pnt(p[0], p[1], p[2]);
}

bool finite(const std::array<double, 3>& p)
{
    return std::isfinite(p[0]) && std::isfinite(p[1]) && std::isfinite(p[2]);
}

// FCBRepAlgoAPIHelper::setAutoFuzzy, as ops.cpp's booleans have it: the
// boolean fuzzy factor FreeCAD's Part sets at its start, 10 by default
// (AppPart.cpp:614), times the size of everything taking part.
double autoFuzzy(const std::vector<TopoDS_Shape>& all)
{
    Bnd_Box bounds;
    for (const TopoDS_Shape& s : all) {
        BRepBndLib::Add(s, bounds);
    }
    if (bounds.IsVoid()) {
        return 0.0;
    }
    return 10.0 * std::sqrt(bounds.SquareExtent()) * Precision::Confusion();
}

// ---------------------------------------------------------- the draft

// Where each element of a draft's intermediate shapes came from: an edge
// or a face of the profile (input 0), by kind and index, and how.
struct Origin {
    int kind;
    int index;
    uint32_t relation;
};

using Origins = std::vector<std::pair<TopoDS_Shape, Origin>>;

// `wire` (an offset of a profile) with each run of its edges offset from one
// profile edge made one edge, a B-spline of the run's curves joined end to
// end between the run's own end vertices; `offsetOf` said again for the
// edges made. BRepOffsetAPI_MakeOffset splits a free-form edge's offset
// where the profile's medial axis branches, and a ruled loft through the
// pieces made a side face per piece, five control point curves drafted
// making ten to fifteen faces where undrafted they made five. Only a free-form profile edge's run: a line's or a
// circle's offset is one again, kept as the line or circle it is. A run that
// does not join (a piece that is no curve GeomConvert takes, ends apart)
// stays as it was.
TopoDS_Wire oneEdgePerSource(
    const TopoDS_Wire& wire,
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>>& offsetOf
)
{
    std::vector<std::pair<TopoDS_Edge, TopoDS_Shape>> ordered;
    for (BRepTools_WireExplorer x(wire); x.More(); x.Next()) {
        TopoDS_Shape src;
        for (const auto& [g, s] : offsetOf) {
            if (g.IsSame(x.Current())) {
                src = s;
                break;
            }
        }
        ordered.emplace_back(x.Current(), src);
    }
    const size_t n = ordered.size();
    if (n < 2) {
        return wire;
    }
    auto same = [&](size_t a, size_t b) {
        const TopoDS_Shape& x = ordered[a % n].second;
        const TopoDS_Shape& y = ordered[b % n].second;
        return !x.IsNull() && !y.IsNull() && x.IsSame(y);
    };
    // start where a run starts, so none wraps round a closed wire's end
    size_t start = 0;
    while (start < n && same(start + n - 1, start)) {
        ++start;
    }
    if (start == n) {
        return wire;
    }
    BRepBuilderAPI_MakeWire mkWire;
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> said;
    bool merged = false;
    for (size_t k = 0; k < n;) {
        size_t end = k + 1;
        while (end < n && same(start + end - 1, start + end)) {
            ++end;
        }
        std::vector<TopoDS_Edge> run;
        for (size_t j = k; j < end; ++j) {
            run.push_back(ordered[(start + j) % n].first);
        }
        const TopoDS_Shape src = ordered[(start + k) % n].second;
        const bool freeform = !src.IsNull() && src.ShapeType() == TopAbs_EDGE && [&] {
            const GeomAbs_CurveType t = BRepAdaptor_Curve(TopoDS::Edge(src)).GetType();
            return t == GeomAbs_BSplineCurve || t == GeomAbs_BezierCurve
                || t == GeomAbs_OffsetCurve || t == GeomAbs_OtherCurve;
        }();
        TopoDS_Edge made;
        if (run.size() > 1 && freeform) {
            try {
                GeomConvert_CompCurveToBSplineCurve joined;
                bool ok = true;
                for (const TopoDS_Edge& e : run) {
                    double f = 0.0, l = 0.0;
                    const Handle(Geom_Curve) c = BRep_Tool::Curve(e, f, l);
                    if (c.IsNull()) {
                        ok = false;
                        break;
                    }
                    const Handle(Geom_TrimmedCurve) piece = new Geom_TrimmedCurve(c, f, l);
                    Handle(Geom_BSplineCurve) b;
                    try {
                        b = GeomConvert::CurveToBSplineCurve(piece);
                    }
                    catch (const Standard_Failure&) {
                        GeomConvert_ApproxCurve approx(piece, 1e-7, GeomAbs_C2, 200, 14);
                        if (approx.HasResult()) {
                            b = approx.Curve();
                        }
                    }
                    if (b.IsNull()) {
                        ok = false;
                        break;
                    }
                    if (e.Orientation() == TopAbs_REVERSED) {
                        b->Reverse();
                    }
                    const TopoDS_Vertex at = TopExp::FirstVertex(e, Standard_True);
                    if (!joined.Add(b, 2.0 * BRep_Tool::Tolerance(at) + Precision::Confusion())) {
                        ok = false;
                        break;
                    }
                }
                if (ok) {
                    BRepBuilderAPI_MakeEdge edge(
                        joined.BSplineCurve(),
                        TopExp::FirstVertex(run.front(), Standard_True),
                        TopExp::LastVertex(run.back(), Standard_True)
                    );
                    if (edge.IsDone()) {
                        made = edge.Edge();
                    }
                }
            }
            catch (const Standard_Failure&) {
                made.Nullify();
            }
        }
        if (made.IsNull()) {
            for (const TopoDS_Edge& e : run) {
                mkWire.Add(e);
                if (!src.IsNull()) {
                    said.emplace_back(e, src);
                }
            }
        }
        else {
            mkWire.Add(made);
            said.emplace_back(made, src);
            merged = true;
        }
        k = end;
    }
    if (!merged || !mkWire.IsDone()) {
        return wire;
    }
    offsetOf = said;
    TopoDS_Wire out = mkWire.Wire();
    out.Orientation(wire.Orientation());
    return out;
}

// ExtrusionHelper::createTaperedPrismOffset, with BRepOffsetAPI_MakeOffsetFix's
// trick for a wire of one edge (its location taken off before the offset
// and put back after: OCCT offsets a located single edge wrongly). The
// offset wire's edges, each with the profile edge it was offset from.
TopoDS_Wire taperedOffset(
    const TopoDS_Wire& source,
    const gp_Vec& translation,
    double offset,
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>>& offsetOf
)
{
    gp_Trsf move;
    move.SetTranslation(translation);
    const TopLoc_Location loc(move);
    const TopoDS_Wire moved = TopoDS::Wire(source.Moved(loc));
    // the moved wire's edges in order, each with its source edge
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> movedOf;
    {
        TopExp_Explorer a(source, TopAbs_EDGE);
        TopExp_Explorer b(moved, TopAbs_EDGE);
        for (; a.More() && b.More(); a.Next(), b.Next()) {
            movedOf.emplace_back(b.Current(), a.Current());
        }
    }
    if (std::abs(offset) <= Precision::Confusion()) {
        offsetOf = movedOf;
        return moved;
    }
    int edges = 0;
    for (TopExp_Explorer x(moved, TopAbs_EDGE); x.More(); x.Next()) {
        ++edges;
    }
    TopoDS_Wire spine = moved;
    TopLoc_Location edgeLocation;
    TopoDS_Shape bareEdge;
    if (edges == 1) {
        BRepBuilderAPI_MakeWire mkWire;
        TopExp_Explorer x(moved, TopAbs_EDGE);
        TopoDS_Edge edge = TopoDS::Edge(x.Current());
        edgeLocation = edge.Location();
        edge.Location(TopLoc_Location());
        bareEdge = edge;
        mkWire.Add(edge);
        spine = mkWire.Wire();
        spine.Orientation(moved.Orientation());
    }
    BRepOffsetAPI_MakeOffset make;
    make.Init(GeomAbs_Arc);
    make.Init(GeomAbs_Intersection);
    make.AddWire(spine);
    make.Perform(offset);
    if (!make.IsDone()) {
        throw Standard_Failure("Extrusion: Offset could not be created");
    }
    TopoDS_Shape result = make.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Extrusion: end face of tapered extrusion is empty");
    }
    // the offset of a single edge put back where the edge was
    if (edges == 1) {
        std::vector<TopoDS_Shape> back;
        NCollection_List<TopoDS_Shape> made = make.Generated(bareEdge);
        for (TopExp_Explorer v(bareEdge, TopAbs_VERTEX); v.More(); v.Next()) {
            for (const TopoDS_Shape& g : make.Generated(v.Current())) {
                made.Append(g);
            }
        }
        ShapeMap inResult;
        TopExp::MapShapes(result, TopAbs_EDGE, inResult);
        BRepBuilderAPI_MakeWire mkWire;
        for (const TopoDS_Shape& g : made) {
            if (g.ShapeType() == TopAbs_EDGE && inResult.Contains(g)) {
                TopoDS_Shape placed = g.Moved(edgeLocation);
                mkWire.Add(TopoDS::Edge(placed));
                offsetOf.emplace_back(placed, movedOf.front().second);
            }
        }
        if (!mkWire.IsDone()) {
            throw Standard_Failure("Extrusion: end face of tapered extrusion is empty");
        }
        return mkWire.Wire();
    }
    const TopAbs_ShapeEnum type = result.ShapeType();
    TopoDS_Wire wire;
    if (type == TopAbs_WIRE) {
        wire = TopoDS::Wire(result);
    }
    else if (type == TopAbs_EDGE) {
        wire = BRepBuilderAPI_MakeWire(TopoDS::Edge(result)).Wire();
    }
    else {
        // a compound: the angle is too large for the profile
        throw Standard_Failure("Extrusion: end face of tapered extrusion is empty");
    }
    for (const auto& [m, src] : movedOf) {
        for (const TopoDS_Shape& g : make.Generated(m)) {
            if (g.ShapeType() == TopAbs_EDGE) {
                offsetOf.emplace_back(g, src);
            }
        }
    }
    return oneEdgePerSource(wire, offsetOf);
}

// ExtrusionHelper::makeElementDraft of one wire: the wire put in order
// (ShapeFix_Wire), then a ruled loft through its offsets back and forward
// and itself between them, a solid or (a surface extrude's, Solid off)
// its sides alone. Each lateral face with the profile edges it was swept
// from; the loft's two end faces with the face given (First, Last).
TopoDS_Shape draftWire(
    const TopoDS_Wire& wire,
    const gp_Dir& dir,
    double lengthFwd,
    double lengthRev,
    double angleFwd,
    double angleRev,
    const ShapeMap& profileEdges,
    int faceIndex,
    Origins& origins,
    bool solid = true
)
{
    const double distanceFwd = std::tan(angleFwd) * lengthFwd;
    const double distanceRev = std::tan(angleRev) * lengthRev;
    const gp_Vec vecFwd = gp_Vec(dir) * lengthFwd;
    const gp_Vec vecRev = gp_Vec(dir.Reversed()) * lengthRev;
    const bool bFwd = std::abs(lengthFwd) > Precision::Confusion();
    const bool bRev = std::abs(lengthRev) > Precision::Confusion();
    const bool bMid = !bFwd || !bRev || lengthFwd * lengthRev > 0.0;

    ShapeFix_Wire fix;
    fix.Load(wire);
    fix.FixReorder();
    fix.FixConnected();
    fix.FixClosed();
    const TopoDS_Wire source = fix.Wire();
    // the fixed wire's edges, each with the profile edge it is (the fix
    // may rebuild an edge: its place in the wire says which)
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> sourceOf;
    {
        std::vector<TopoDS_Shape> given;
        for (TopExp_Explorer x(wire, TopAbs_EDGE); x.More(); x.Next()) {
            given.push_back(x.Current());
        }
        size_t k = 0;
        for (TopExp_Explorer x(source, TopAbs_EDGE); x.More(); x.Next(), ++k) {
            TopoDS_Shape from;
            for (const TopoDS_Shape& g : given) {
                if (g.IsSame(x.Current())) {
                    from = g;
                    break;
                }
            }
            if (from.IsNull() && k < given.size()) {
                from = given[k];
            }
            sourceOf.emplace_back(x.Current(), from);
        }
    }
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> sectionEdges;
    std::list<TopoDS_Wire> sections;
    if (bRev) {
        std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> of;
        sections.push_back(taperedOffset(source, vecRev, distanceRev, of));
        for (const auto& [e, s] : of) {
            for (const auto& [fixed, given] : sourceOf) {
                if (fixed.IsSame(s)) {
                    sectionEdges.emplace_back(e, given);
                }
            }
        }
    }
    if (bMid) {
        sections.push_back(source);
        for (const auto& p : sourceOf) {
            sectionEdges.push_back(p);
        }
    }
    if (bFwd) {
        std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> of;
        sections.push_back(taperedOffset(source, vecFwd, distanceFwd, of));
        for (const auto& [e, s] : of) {
            for (const auto& [fixed, given] : sourceOf) {
                if (fixed.IsSame(s)) {
                    sectionEdges.emplace_back(e, given);
                }
            }
        }
    }
    BRepOffsetAPI_ThruSections loft(solid ? Standard_True : Standard_False, Standard_True);
    for (const TopoDS_Wire& w : sections) {
        loft.AddWire(w);
    }
    loft.Build();
    if (!loft.IsDone()) {
        throw Standard_Failure("Extrusion: Loft could not be built");
    }
    const TopoDS_Shape result = loft.Shape();
    for (const auto& [e, given] : sectionEdges) {
        const int at = given.IsNull() ? 0 : profileEdges.FindIndex(given);
        if (at <= 0) {
            continue;
        }
        for (const TopoDS_Shape& f : loft.Generated(e)) {
            if (f.ShapeType() == TopAbs_FACE) {
                origins.emplace_back(f, Origin {1, at, Generated});
            }
        }
    }
    if (faceIndex > 0) {
        if (!loft.FirstShape().IsNull()) {
            origins.emplace_back(loft.FirstShape(), Origin {2, faceIndex, First});
        }
        if (!loft.LastShape().IsNull()) {
            origins.emplace_back(loft.LastShape(), Origin {2, faceIndex, Last});
        }
    }
    return result;
}

// Splits a face's wires into its outer one and the others, each FORWARD
// (TopoShape::splitWires with ReorientForward): a wire of one edge is
// made again round the edge turned FORWARD, as BRepFill_OffsetWire reads
// a circle's side from its edge alone.
void splitWires(const TopoDS_Face& face, TopoDS_Wire& outer, std::vector<TopoDS_Wire>& inner)
{
    const TopoDS_Wire outerWire = BRepTools::OuterWire(face);
    if (outerWire.IsNull()) {
        throw Standard_Failure("Missing outer wire");
    }
    auto forward = [](const TopoDS_Wire& w) -> TopoDS_Wire {
        int n = 0;
        TopoDS_Shape edge;
        for (TopExp_Explorer x(w, TopAbs_EDGE); x.More(); x.Next()) {
            ++n;
            edge = x.Current();
        }
        if (n == 1) {
            if (edge.Orientation() == TopAbs_FORWARD && w.Orientation() == TopAbs_FORWARD) {
                return w;
            }
            if (edge.Orientation() != TopAbs_FORWARD) {
                edge = edge.Oriented(TopAbs_FORWARD);
            }
            return BRepBuilderAPI_MakeWire(TopoDS::Edge(edge)).Wire();
        }
        if (w.Orientation() != TopAbs_FORWARD) {
            return TopoDS::Wire(w.Oriented(TopAbs_FORWARD));
        }
        return w;
    };
    for (TopExp_Explorer x(face, TopAbs_WIRE); x.More(); x.Next()) {
        const TopoDS_Wire w = TopoDS::Wire(x.Current());
        if (w.IsSame(outerWire)) {
            outer = forward(w);
        }
        else {
            inner.push_back(forward(w));
        }
    }
}

// Whether a solid has a concave edge (its faces meeting at more than a
// half turn inside the material) other than one bounding a face of
// `opened`: where an inward offset's faces part, the joins differ.
bool concaveAway(const TopoDS_Shape& solid, const NCollection_List<TopoDS_Shape>& opened)
{
    ShapeMap rim;
    for (const TopoDS_Shape& f : opened) {
        TopExp::MapShapes(f, TopAbs_EDGE, rim);
    }
    BRepOffset_Analyse analyse(solid, Precision::Angular());
    ShapeMap edges;
    TopExp::MapShapes(solid, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Edge& e = TopoDS::Edge(edges(i));
        if (rim.Contains(e) || BRep_Tool::Degenerated(e)) {
            continue;
        }
        for (const BRepOffset_Interval& interval : analyse.Type(e)) {
            if (interval.Type() == ChFiDS_Concave) {
                return true;
            }
        }
    }
    return false;
}

// Whether OCCT's arc join is the one to try first for an inward offset of
// a body with no concave edge (where it makes the walls the intersection
// join does): a body of a dozen faces or fewer, all planes and analytic
// curved faces, some of them curved, no cone's face ending in a tip. There
// the intersection join costs up to twice the arc's (a pipe elbow's walls:
// 31 ms, 15.6 by arc). Elsewhere it does not pay: on free-form faces (a
// ruled draft's) the arc join is the slower, on planes alone they take
// turns, on many faces the look for concave edges costs more than it
// saves (half a millisecond on 24), and at a cone's tip the arc join
// throws.
bool arcFirstSuits(const TopoDS_Shape& solid)
{
    bool curved = false;
    int count = 0;
    for (TopExp_Explorer x(solid, TopAbs_FACE); x.More(); x.Next()) {
        if (++count > 12) {
            return false;
        }
        const TopoDS_Face& face = TopoDS::Face(x.Current());
        TopLoc_Location l;
        const occ::handle<Geom_Surface>& g = BRep_Tool::Surface(face, l);
        if (g.IsNull()) {
            return false;
        }
        switch (GeomAdaptor_Surface(g).GetType()) {
            case GeomAbs_Plane:
                break;
            case GeomAbs_Cone:
                for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
                    if (BRep_Tool::Degenerated(TopoDS::Edge(e.Current()))) {
                        return false;
                    }
                }
                curved = true;
                break;
            case GeomAbs_Cylinder:
            case GeomAbs_Sphere:
            case GeomAbs_Torus:
                curved = true;
                break;
            default:
                return false;
        }
    }
    return curved;
}

// ------------------------------------------- a profile's crossing loops

// A box's six numbers, grown by `by`.
struct Box6 {
    double lo[3];
    double hi[3];

    static bool of(const TopoDS_Shape& s, double by, Box6& out)
    {
        Bnd_Box b;
        BRepBndLib::Add(s, b);
        if (b.IsVoid()) {
            return false;
        }
        b.Get(out.lo[0], out.lo[1], out.lo[2], out.hi[0], out.hi[1], out.hi[2]);
        for (int k = 0; k < 3; ++k) {
            out.lo[k] -= by;
            out.hi[k] += by;
        }
        return true;
    }

    bool meets(const Box6& o) const
    {
        for (int k = 0; k < 3; ++k) {
            if (o.lo[k] > hi[k] || lo[k] > o.hi[k]) {
                return false;
            }
        }
        return true;
    }

    bool holds(const Box6& o) const
    {
        for (int k = 0; k < 3; ++k) {
            if (o.lo[k] < lo[k] || o.hi[k] > hi[k]) {
                return false;
            }
        }
        return true;
    }

    bool holds(const gp_Pnt& p) const
    {
        const double x[3] = {p.X(), p.Y(), p.Z()};
        for (int k = 0; k < 3; ++k) {
            if (x[k] < lo[k] || x[k] > hi[k]) {
                return false;
            }
        }
        return true;
    }
};

// How near a point is to a loop's curve to be on it, and how much the
// boxes of curves that may meet are grown.
constexpr double MEETS = 1e-6;

// One closed loop of a profile on its plane: the area it goes round, for
// whether a point is inside it, and its box.
struct Loop {
    TopoDS_Wire wire;
    TopoDS_Face disc;
    Box6 box;
};

TopAbs_State stateIn(const Loop& loop, const gp_Pln& plane, const gp_Pnt& p)
{
    double u = 0, v = 0;
    ElSLib::Parameters(plane, p, u, v);
    return BRepClass_FaceClassifier(loop.disc, gp_Pnt2d(u, v), MEETS).State();
}

// The point at the middle of an edge's range.
gp_Pnt middleOf(const TopoDS_Edge& e)
{
    BRepAdaptor_Curve c(e);
    return c.Value(0.5 * (c.FirstParameter() + c.LastParameter()));
}

// The pieces of `split` (a plane split by a profile's loops, every edge a
// tool of its own: `edges`, closed wires) that the profile covers, as the
// Bull's-eye face maker means a profile, wherever its loops meet or cross: a loop that lies inside another (touching it, or
// running along it, but never crossing it: every piece the split cut it
// into in or on the other, one in) is a hole of it, a loop inside two an
// island, and so on; a piece is in the profile where the outlines round
// it outnumber the holes. Loops that do not meet give the face maker's
// faces; outlines that cross give their union, holes that cross take
// their union away (FreeCAD's face maker gives overlapping faces, or a
// face with holes across its edge, and the extrude a solid that overlaps
// itself).
std::vector<TopoDS_Shape> profilePieces(BRepAlgoAPI_Splitter& split, const TopoDS_Shape& edges, const gp_Pln& plane)
{
    std::vector<Loop> loops;
    std::vector<std::vector<gp_Pnt>> middles;
    for (TopExp_Explorer x(edges, TopAbs_WIRE); x.More(); x.Next()) {
        Loop loop;
        loop.wire = TopoDS::Wire(x.Current());
        if (!BRep_Tool::IsClosed(loop.wire)) {
            throw Standard_Failure("Wire is not closed.");
        }
        BRepBuilderAPI_MakeFace disc(plane, loop.wire, /*Inside=*/Standard_True);
        if (!disc.IsDone()) {
            throw Standard_Failure("cad-occt: a loop of the profile makes no face");
        }
        loop.disc = disc.Face();
        if (!Box6::of(loop.wire, MEETS, loop.box)) {
            continue;
        }
        // where the split cut the loop: each piece wholly in, out of or on
        // any other loop
        std::vector<gp_Pnt> mids;
        for (TopExp_Explorer e(loop.wire, TopAbs_EDGE); e.More(); e.Next()) {
            const auto& pieces = split.Modified(e.Current());
            if (pieces.IsEmpty()) {
                mids.push_back(middleOf(TopoDS::Edge(e.Current())));
            }
            for (const TopoDS_Shape& p : pieces) {
                if (p.ShapeType() == TopAbs_EDGE) {
                    mids.push_back(middleOf(TopoDS::Edge(p)));
                }
            }
        }
        loops.push_back(loop);
        middles.push_back(mids);
    }
    if (loops.empty()) {
        throw Standard_Failure("The profile has no closed wire.");
    }
    // how many loops each lies inside: even an outline, odd a hole
    std::vector<int> sign(loops.size(), 1);
    for (size_t i = 0; i < loops.size(); ++i) {
        int depth = 0;
        for (size_t j = 0; j < loops.size(); ++j) {
            if (i == j || !loops[j].box.holds(loops[i].box)) {
                continue;
            }
            bool in = false, out = false;
            for (const gp_Pnt& p : middles[i]) {
                const TopAbs_State s = stateIn(loops[j], plane, p);
                if (s == TopAbs_OUT) {
                    out = true;
                    break;
                }
                in = in || s == TopAbs_IN;
            }
            if (in && !out) {
                ++depth;
            }
        }
        sign[i] = depth % 2 == 0 ? 1 : -1;
    }
    std::vector<TopoDS_Shape> kept;
    const occ::handle<IntTools_Context> context = new IntTools_Context();
    for (TopExp_Explorer x(split.Shape(), TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face piece = TopoDS::Face(x.Current());
        gp_Pnt p;
        gp_Pnt2d uv;
        if (BOPTools_AlgoTools3D::PointInFace(piece, p, uv, context) != 0) {
            throw Standard_Failure("cad-occt: a region of the profile has no point inside it");
        }
        int winding = 0;
        for (size_t i = 0; i < loops.size(); ++i) {
            if (loops[i].box.holds(p) && stateIn(loops[i], plane, p) == TopAbs_IN) {
                winding += sign[i];
            }
        }
        if (winding > 0) {
            kept.push_back(piece);
        }
    }
    return kept;
}

}  // namespace

double max_tolerance(const Shape& shape)
{
    if (shape.shape.IsNull()) {
        return 0.0;
    }
    return std::max(
        {BRep_Tool::MaxTolerance(shape.shape, TopAbs_VERTEX), BRep_Tool::MaxTolerance(shape.shape, TopAbs_EDGE),
         BRep_Tool::MaxTolerance(shape.shape, TopAbs_FACE)}
    );
}

bool loops_cross(const Shape& wires)
{
    if (wires.shape.IsNull()) {
        return false;
    }
    // every edge with its loop and box, swept along x: the pairs whose
    // boxes meet measured (a plate of many holes has its outline's long
    // edges near few of them), the edges a loop runs through one after
    // the other never
    struct Item {
        TopoDS_Edge edge;
        int loop;
        Box6 box;
    };
    std::vector<Item> items;
    int loop = 0;
    for (TopExp_Explorer w(wires.shape, TopAbs_WIRE); w.More(); w.Next(), ++loop) {
        for (TopExp_Explorer e(w.Current(), TopAbs_EDGE); e.More(); e.Next()) {
            const TopoDS_Edge edge = TopoDS::Edge(e.Current());
            Item item {edge, loop, {}};
            if (BRep_Tool::Degenerated(edge) || !Box6::of(edge, MEETS, item.box)) {
                continue;
            }
            items.push_back(item);
        }
    }
    std::sort(items.begin(), items.end(), [](const Item& a, const Item& b) {
        return a.box.lo[0] < b.box.lo[0];
    });
    for (size_t a = 0; a < items.size(); ++a) {
        for (size_t b = a + 1; b < items.size() && items[b].box.lo[0] <= items[a].box.hi[0]; ++b) {
            const Item& p = items[a];
            const Item& q = items[b];
            if (!p.box.meets(q.box) || p.edge.IsSame(q.edge)) {
                continue;
            }
            TopoDS_Vertex common;
            if (TopExp::CommonVertex(p.edge, q.edge, common)) {
                if (p.loop == q.loop) {
                    continue;
                }
                return true;
            }
            // within their tolerances, as OCCT's own interferences: a
            // profile a micrometre thin is no loop that meets itself
            const double tol = std::max(
                BRep_Tool::Tolerance(p.edge) + BRep_Tool::Tolerance(q.edge),
                Precision::Confusion()
            );
            BRepExtrema_DistShapeShape d(p.edge, q.edge, Extrema_ExtFlag_MIN);
            if (d.IsDone() && d.Value() <= tol) {
                return true;
            }
        }
    }
    return false;
}

Made sub_shape_made(const Shape& shape, uint8_t kind, uint32_t index, bool copy)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    if (kind > 2) {
        throw Standard_Failure("cad-occt: no such kind of element");
    }
    const Maps in(shape.shape);
    if (index < 1 || static_cast<int>(index) > in.of[kind].Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    const TopoDS_Shape sub = in.of[kind](static_cast<int>(index));
    if (!copy) {
        const Maps res(sub);
        Runs runs;
        for (int k = 0; k < 3; ++k) {
            for (int j = 1; j <= res.of[k].Extent(); ++j) {
                const int i = in.of[k].FindIndex(res.of[k](j));
                if (i > 0) {
                    runs.link(0, k, i, Same, k, j);
                }
            }
        }
        return made(sub, runs);
    }
    // a copy of its own (a SubShapeBinder's): its edges carry their own
    // face's curves alone, not the body's other faces' (an operation on
    // it, and the check of what it makes, never read the body's), each
    // element still its source's
    BRepBuilderAPI_Copy copier(sub, Standard_True, Standard_False);
    const TopoDS_Shape result = copier.Shape();
    const Maps here(sub);
    const Maps res(result);
    Runs runs;
    for (int k = 0; k < 3; ++k) {
        for (int j = 1; j <= here.of[k].Extent(); ++j) {
            const TopoDS_Shape& e = here.of[k](j);
            const int i = in.of[k].FindIndex(e);
            if (i > 0) {
                runs.to(res, 0, k, i, Same, copier.ModifiedShape(e));
            }
        }
    }
    return made(result, runs);
}

Made split_face_by_edges(
    const Shape& face,
    const Shape& edges,
    rust::Slice<const double> keep_points,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (face.shape.IsNull() || edges.shape.IsNull()) {
        throw Standard_Failure("Input shape is null.");
    }
    // the kernel's regions: `plane.generalFuse(edges)`, every edge a tool
    // of its own, so edges that cross are split where they cross (OCCT
    // never intersects one argument's sub-shapes with each other)
    NCollection_List<TopoDS_Shape> args;
    args.Append(face.shape);
    NCollection_List<TopoDS_Shape> tools;
    std::vector<TopoDS_Shape> all {face.shape};
    for (TopExp_Explorer x(edges.shape, TopAbs_EDGE); x.More(); x.Next()) {
        tools.Append(x.Current());
        all.push_back(x.Current());
    }
    if (tools.IsEmpty()) {
        throw Standard_Failure("cad-occt: nothing to split by");
    }
    // exactly, as Part's generalFuse splits (no fuzzy value: a sketch's
    // curves meet exactly, and a fuzzy split leaves the regions' edges
    // with its tolerance, which every check of a solid made of them pays)
    BRepAlgoAPI_Splitter split;
    split.SetArguments(args);
    split.SetTools(tools);
    split.SetNonDestructive(Standard_True);
    occ::handle<Progress> progress = new Progress(cancel);
    split.Build(progress->Start());
    stopIfCancelled(cancel);
    if (!split.IsDone()) {
        throw Standard_Failure("cad-occt: the plane could not be split by the curves");
    }
    std::vector<TopoDS_Shape> kept;
    const size_t n = keep_points.size() / 3;
    if (n == 0) {
        // no points: the regions the loops make a profile of
        TopExp_Explorer first(face.shape, TopAbs_FACE);
        if (!first.More()) {
            throw Standard_Failure("cad-occt: nothing to split");
        }
        const occ::handle<Geom_Plane> plane =
            occ::down_cast<Geom_Plane>(BRep_Tool::Surface(TopoDS::Face(first.Current())));
        if (plane.IsNull()) {
            throw Standard_Failure("cad-occt: a profile's regions are on a plane");
        }
        kept = profilePieces(split, edges.shape, plane->Pln());
    }
    for (TopExp_Explorer x(split.Shape(), TopAbs_FACE); x.More() && n > 0; x.Next()) {
        for (size_t i = 0; i < n; ++i) {
            const gp_Pnt p(keep_points[3 * i], keep_points[3 * i + 1], keep_points[3 * i + 2]);
            BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), x.Current());
            if (d.IsDone() && d.Value() < 1e-6) {
                kept.push_back(x.Current());
                break;
            }
        }
    }
    if (kept.empty()) {
        throw Standard_Failure("cad-occt: no region holds the points");
    }
    // the regions copied clean of the split's other pieces (their edges'
    // curves and tolerances as the regions' own): a solid made of them is
    // checked in a tenth of the time
    const TopoDS_Shape pieces = oneOrCompound(kept);
    BRepBuilderAPI_Copy copier(pieces, Standard_True, Standard_False);
    const TopoDS_Shape result = copier.Shape();
    const Maps res(result);
    const Maps mid(pieces);
    Runs runs;
    // the split's history, carried through the copy
    Runs through;
    history(split, face.shape, 0, mid, through);
    history(split, edges.shape, 1, mid, through);
    for (size_t k = 0; k + 5 < through.links.size(); k += 6) {
        const uint32_t* l = &through.links[k];
        const TopoDS_Shape& at = mid.of[l[4]](static_cast<int>(l[5]));
        runs.to(res, l[0], static_cast<int>(l[1]), static_cast<int>(l[2]), l[3], copier.ModifiedShape(at));
    }
    runs.deleted = through.deleted;
    return made(result, runs);
}

Made draft_prism(
    const Shape& profile,
    std::array<double, 3> direction,
    double length_fwd,
    double length_rev,
    double angle_fwd,
    double angle_rev,
    bool inner_inverted,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (profile.shape.IsNull()) {
        throw Standard_Failure("Not a valid shape");
    }
    for (const double x : {direction[0], direction[1], direction[2], length_fwd, length_rev, angle_fwd, angle_rev}) {
        if (!std::isfinite(x)) {
            throw Standard_Failure("cad-occt: an extrusion that is not a number");
        }
    }
    const gp_Vec d(direction[0], direction[1], direction[2]);
    if (d.Magnitude() < Precision::Confusion()) {
        throw Standard_Failure("Direction is zero-length");
    }
    if (std::abs(length_fwd + length_rev) < Precision::Confusion()) {
        throw Standard_Failure("Total length of extrusion is zero.");
    }
    const double limit = M_PI * 0.5 - Precision::Angular();
    if (std::abs(angle_fwd) > limit || std::abs(angle_rev) > limit) {
        throw Standard_Failure("Magnitude of taper angle matches or exceeds 90 degrees. That is too much.");
    }
    const gp_Dir dir(d);
    const Maps in(profile.shape);
    Origins origins;
    std::vector<TopoDS_Shape> drafts;
    // what each face's hole lofts were cut by, for the history: the cuts
    std::vector<std::unique_ptr<BRepAlgoAPI_Cut>> cuts;
    std::vector<std::vector<TopoDS_Shape>> cutInputs;
    for (TopExp_Explorer x(profile.shape, TopAbs_FACE); x.More(); x.Next()) {
        stopIfCancelled(cancel);
        const TopoDS_Face face = TopoDS::Face(x.Current());
        const int faceIndex = in.of[2].FindIndex(face);
        TopoDS_Wire outer;
        std::vector<TopoDS_Wire> inner;
        splitWires(face, outer, inner);
        const size_t before = origins.size();
        TopoDS_Shape outerLoft =
            draftWire(outer, dir, length_fwd, length_rev, angle_fwd, angle_rev, in.of[1], faceIndex, origins);
        if (inner.empty()) {
            drafts.push_back(outerLoft);
            continue;
        }
        // the outer loft's two end faces, for whether each hole still
        // opens in them once the holes are cut
        std::vector<TopoDS_Shape> ends;
        for (size_t k = before; k < origins.size(); ++k) {
            if (origins[k].second.kind == 2) {
                ends.push_back(origins[k].first);
            }
        }
        // inner wires lofted into solids of their own, the taper turned
        // the other way (InnerWireTaper::Inverted, Part::Extrusion's for
        // what is made now), and cut from the outer one
        const double innerFwd = inner_inverted ? -angle_fwd : angle_fwd;
        const double innerRev = inner_inverted ? -angle_rev : angle_rev;
        std::vector<TopoDS_Shape> holes;
        for (const TopoDS_Wire& w : inner) {
            holes.push_back(draftWire(w, dir, length_fwd, length_rev, innerFwd, innerRev, in.of[1], 0, origins));
        }
        std::vector<TopoDS_Shape> all {outerLoft};
        all.insert(all.end(), holes.begin(), holes.end());
        const double fuzzy = autoFuzzy(all);
        occ::handle<Progress> meeting = new Progress(cancel);
        std::unique_ptr<BRepAlgoAPI_Cut> cut =
            over_skins<BRepAlgoAPI_Cut>(all, fuzzy, true, true, meeting->Start());
        stopIfCancelled(cancel);
        NCollection_List<TopoDS_Shape> args;
        args.Append(outerLoft);
        NCollection_List<TopoDS_Shape> tools;
        for (const TopoDS_Shape& h : holes) {
            tools.Append(h);
        }
        cut->SetArguments(args);
        cut->SetTools(tools);
        // FreeCAD's booleans run in parallel (FCBRepAlgoAPI_BooleanOperation)
        cut->SetRunParallel(Standard_True);
        cut->SetUseOBB(Standard_True);
        cut->SetNonDestructive(Standard_True);
        cut->SetFuzzyValue(fuzzy);
        occ::handle<Progress> progress = new Progress(cancel);
        cut->Build(progress->Start());
        stopIfCancelled(cancel);
        if (!cut->IsDone()) {
            throw Standard_Failure("Extrusion: Final cut out failed");
        }
        // a hole leaning out while its outline leans in (or the other way)
        // meets the outline at an end, or passes it: the cut then makes a
        // solid of what is left of the loft, valid and nothing like the
        // profile drafted (FreeCAD builds it). Each
        // end face cut keeps its outline and every hole, one face of 1 +
        // holes wires, where the holes stay inside the outline
        for (const TopoDS_Shape& end : ends) {
            const auto& images = cut->Modified(end);
            int faces = 0;
            int wires = 0;
            for (const TopoDS_Shape& f : images) {
                if (f.ShapeType() != TopAbs_FACE) {
                    continue;
                }
                ++faces;
                for (TopExp_Explorer w(f, TopAbs_WIRE); w.More(); w.Next()) {
                    ++wires;
                }
            }
            if (faces != 1 || wires != static_cast<int>(1 + holes.size())) {
                throw Standard_Failure("cad-occt: a hole of the drafted profile grows past its outline");
            }
        }
        drafts.push_back(cut->Shape());
        cutInputs.push_back(all);
        cuts.push_back(std::move(cut));
    }
    if (drafts.empty()) {
        throw Standard_Failure("Drafting shape failed");
    }
    const TopoDS_Shape result = oneOrCompound(drafts);
    const Maps res(result);
    Runs runs;
    for (const auto& [shape, from] : origins) {
        // where the loft's face is now: itself, or what a hole's cut made
        // of it
        const int k = kindIndex(shape.ShapeType());
        if (k < 0) {
            continue;
        }
        if (res.of[k].FindIndex(shape) > 0) {
            runs.to(res, 0, from.kind, from.index, from.relation, shape);
            continue;
        }
        for (const auto& cut : cuts) {
            for (const TopoDS_Shape& m : cut->Modified(shape)) {
                runs.to(res, 0, from.kind, from.index, from.relation, m);
            }
        }
    }
    return made(result, runs);
}

// ExtrusionHelper::makeElementDraft of curves (Part::Extrusion with Solid
// off: a surface extrude drafted, as the kernel's `_set_ends` tapers it):
// each wire of `profile` lofted, ruled and not solid, through its offsets
// back and forward and itself; a compound's shapes each in turn, as
// FreeCAD recurses into them, and anything but a wire refused in its
// words. The sides only: no ends. Input 0 is `profile`.
Made draft_sheet(
    const Shape& profile,
    std::array<double, 3> direction,
    double length_fwd,
    double length_rev,
    double angle_fwd,
    double angle_rev,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (profile.shape.IsNull()) {
        throw Standard_Failure("Not a valid shape");
    }
    for (const double x : {direction[0], direction[1], direction[2], length_fwd, length_rev, angle_fwd, angle_rev}) {
        if (!std::isfinite(x)) {
            throw Standard_Failure("cad-occt: an extrusion that is not a number");
        }
    }
    const gp_Vec d(direction[0], direction[1], direction[2]);
    if (d.Magnitude() < Precision::Confusion()) {
        throw Standard_Failure("Direction is zero-length");
    }
    if (std::abs(length_fwd + length_rev) < Precision::Confusion()) {
        throw Standard_Failure("Total length of extrusion is zero.");
    }
    const double limit = M_PI * 0.5 - Precision::Angular();
    if (std::abs(angle_fwd) > limit || std::abs(angle_rev) > limit) {
        throw Standard_Failure("Magnitude of taper angle matches or exceeds 90 degrees. That is too much.");
    }
    const gp_Dir dir(d);
    const Maps in(profile.shape);
    Origins origins;
    std::vector<TopoDS_Shape> drafts;
    std::vector<TopoDS_Shape> todo {profile.shape};
    while (!todo.empty()) {
        stopIfCancelled(cancel);
        const TopoDS_Shape s = todo.front();
        todo.erase(todo.begin());
        if (s.ShapeType() == TopAbs_WIRE) {
            drafts.push_back(draftWire(
                TopoDS::Wire(s), dir, length_fwd, length_rev, angle_fwd, angle_rev, in.of[1], 0, origins, false
            ));
        }
        else if (s.ShapeType() == TopAbs_COMPOUND) {
            // its shapes in order, before what follows it (FreeCAD's
            // recursion, depth first)
            std::vector<TopoDS_Shape> inside;
            for (TopoDS_Iterator it(s); it.More(); it.Next()) {
                inside.push_back(it.Value());
            }
            todo.insert(todo.begin(), inside.begin(), inside.end());
        }
        else {
            throw Standard_Failure("Only a wire or a face is supported");
        }
    }
    if (drafts.empty()) {
        throw Standard_Failure("Drafting shape failed");
    }
    const TopoDS_Shape result = oneOrCompound(drafts);
    const Maps res(result);
    Runs runs;
    for (const auto& [shape, from] : origins) {
        const int k = kindIndex(shape.ShapeType());
        if (k >= 0 && res.of[k].FindIndex(shape) > 0) {
            runs.to(res, 0, from.kind, from.index, from.relation, shape);
        }
    }
    return made(result, runs);
}

Made offset_face(const Shape& face, double offset)
{
    if (face.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    if (!std::isfinite(offset)) {
        throw Standard_Failure("cad-occt: an offset that is not a number");
    }
    // TopoShape::makeOffsetShape(offset, 1e-7): a skin, arcs at the joins
    BRepOffsetAPI_MakeOffsetShape make;
    make.PerformByJoin(face.shape, offset, 1e-7, BRepOffset_Skin, Standard_False, Standard_False, GeomAbs_Arc);
    if (!make.IsDone()) {
        throw Standard_Failure("BRepOffsetAPI_MakeOffsetShape not done");
    }
    const TopoDS_Shape result = make.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    Runs runs;
    history(make, face.shape, 0, Maps(result), runs);
    return made(result, runs);
}

std::array<double, 6> face_near(const Shape& face, std::array<double, 3> point)
{
    if (face.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    if (!finite(point)) {
        throw Standard_Failure("cad-occt: a point that is not a number");
    }
    TopExp_Explorer x(face.shape, TopAbs_FACE);
    if (!x.More()) {
        throw Standard_Failure("cad-occt: no face");
    }
    // the face nearest the point, and its normal there (Python's
    // face.distToShape(vertex), then face.normalAt(face.Surface.parameter(at)))
    const TopoDS_Face f = TopoDS::Face(x.Current());
    BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(pnt(point)).Vertex(), f);
    if (!d.IsDone() || d.NbSolution() < 1) {
        throw Standard_Failure("cad-occt: no point of the face is nearest");
    }
    const gp_Pnt at = d.PointOnShape2(1);
    double u = 0.0;
    double v = 0.0;
    if (d.SupportTypeShape2(1) == BRepExtrema_IsInFace) {
        d.ParOnFaceS2(1, u, v);
    }
    else {
        BRepAdaptor_Surface s(f);
        u = 0.5 * (s.FirstUParameter() + s.LastUParameter());
        v = 0.5 * (s.FirstVParameter() + s.LastVParameter());
        GeomAPI_ProjectPointOnSurf project(at, BRep_Tool::Surface(f));
        if (project.NbPoints() > 0) {
            project.LowerDistanceParameters(u, v);
        }
    }
    BRepAdaptor_Surface s(f);
    BRepLProp_SLProps props(s, u, v, 1, Precision::Confusion());
    if (!props.IsNormalDefined()) {
        throw Standard_Failure("cad-occt: the face has no normal there");
    }
    gp_Dir n = props.Normal();
    if (f.Orientation() == TopAbs_REVERSED) {
        n.Reverse();
    }
    return {at.X(), at.Y(), at.Z(), n.X(), n.Y(), n.Z()};
}

// The faces of `shape` (1-based) that bend more tightly than `radius` at a
// point of a grid of five by five over their parameters: round away from the
// material (`convex`: a round on an outside edge, its offset into the
// material turned inside out past its axis), else round into it. A face's
// normal out of the material is its surface's, turned where the face is
// reversed, and a principal curvature below zero along it bends away.
rust::Vec<uint32_t> faces_tighter_than(const Shape& shape, double radius, bool convex)
{
    rust::Vec<uint32_t> out;
    if (shape.shape.IsNull() || !(radius > 0) || !std::isfinite(radius)) {
        return out;
    }
    const double limit = 1.0 / radius;
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    const int n = 5;
    for (int i = 1; i <= faces.Extent(); ++i) {
        const TopoDS_Face face = TopoDS::Face(faces(i));
        try {
            BRepAdaptor_Surface s(face, Standard_False);
            if (s.GetType() == GeomAbs_Plane) {
                continue;
            }
            double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
            BRepTools::UVBounds(face, u0, u1, v0, v1);
            const double way = face.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
            bool tight = false;
            for (int a = 0; a < n && !tight; ++a) {
                for (int b = 0; b < n && !tight; ++b) {
                    const double u = u0 + (u1 - u0) * (a + 0.5) / n;
                    const double v = v0 + (v1 - v0) * (b + 0.5) / n;
                    BRepLProp_SLProps props(s, u, v, 2, Precision::Confusion());
                    if (!props.IsCurvatureDefined()) {
                        continue;
                    }
                    for (const double k : {props.MaxCurvature(), props.MinCurvature()}) {
                        const double bend = k * way;
                        if (convex ? bend < -limit : bend > limit) {
                            tight = true;
                        }
                    }
                }
            }
            if (tight) {
                out.push_back(static_cast<uint32_t>(i));
            }
        }
        catch (const Standard_Failure&) {
        }
    }
    return out;
}

Made thick_solid(
    const Shape& shape,
    rust::Slice<const uint32_t> faces,
    double offset,
    bool intersection_join,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Null shape");
    }
    if (faces.empty()) {
        throw Standard_Failure("Null input shape");
    }
    if (!std::isfinite(offset)) {
        throw Standard_Failure("cad-occt: a thickness that is not a number");
    }
    int solids = 0;
    for (TopExp_Explorer x(shape.shape, TopAbs_SOLID); x.More(); x.Next()) {
        ++solids;
    }
    if (solids != 1) {
        throw Standard_Failure("Source shape is not single solid.");
    }
    const double tol = Precision::Confusion();
    // makeElementThickSolid: an offset this small is the shape itself
    if (std::abs(offset) <= 2 * tol) {
        Runs runs;
        const Maps in(shape.shape);
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                runs.link(0, k, i, Same, k, i);
            }
        }
        return made(shape.shape, runs);
    }
    ShapeMap faceMap;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faceMap);
    NCollection_List<TopoDS_Shape> remove;
    for (const uint32_t f : faces) {
        if (f < 1 || static_cast<int>(f) > faceMap.Extent()) {
            throw Standard_Failure("face does not belong to the shape");
        }
        remove.Append(faceMap(static_cast<int>(f)));
    }
    auto thick = [&](BRepOffsetAPI_MakeThickSolid& make, GeomAbs_JoinType join) {
        occ::handle<Progress> progress = new Progress(cancel);
        make.MakeThickSolidByJoin(
            shape.shape,
            remove,
            offset,
            tol,
            BRepOffset_Skin,
            Standard_False,
            Standard_False,
            join,
            Standard_False,
            progress->Start()
        );
        stopIfCancelled(cancel);
    };
    // walls inside a body with no concave edge but where a face is
    // opened: an inward offset's faces part only at concave edges, so the
    // arc join makes the walls the intersection join does. OCCT's
    // intersection join is not done where rounds meet the faces they
    // round (a block with its top edges rounded, its bottom open; FreeCAD
    // refuses it too), and takes up to twice the
    // arc's time on a small body of analytic curved faces (`arcFirstSuits`): there the arc join is tried first, and
    // where it throws or is not done, the intersection; elsewhere the arc
    // after the intersection, where that is not done.
    const bool inward = intersection_join && offset < 0;
    const bool arcFirst = inward && arcFirstSuits(shape.shape) && !concaveAway(shape.shape, remove);
    BRepOffsetAPI_MakeThickSolid make;
    BRepOffsetAPI_MakeThickSolid again;
    BRepOffsetAPI_MakeThickSolid* done = &make;
    if (arcFirst) {
        bool built = false;
        try {
            thick(make, GeomAbs_Arc);
            built = make.IsDone();
        } catch (const Standard_Failure&) {
        }
        if (!built) {
            thick(again, GeomAbs_Intersection);
            done = &again;
        }
    } else {
        thick(make, intersection_join ? GeomAbs_Intersection : GeomAbs_Arc);
        if (!make.IsDone() && inward && !concaveAway(shape.shape, remove)) {
            thick(again, GeomAbs_Arc);
            done = &again;
        }
    }
    if (!done->IsDone()) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    BRepOffsetAPI_MakeThickSolid& make_ = *done;
    const TopoDS_Shape result = make_.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    Runs runs;
    history(make_, shape.shape, 0, Maps(result), runs);
    return made(result, runs);
}

Made draft_faces(
    const Shape& shape,
    rust::Slice<const uint32_t> faces,
    std::array<double, 3> pull,
    double angle,
    std::array<double, 3> plane_origin,
    std::array<double, 3> plane_normal,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Null shape");
    }
    if (faces.empty()) {
        throw Standard_Failure("no faces can be used");
    }
    if (!finite(pull) || !finite(plane_origin) || !finite(plane_normal) || !std::isfinite(angle)) {
        throw Standard_Failure("cad-occt: a draft that is not a number");
    }
    const gp_Vec p(pull[0], pull[1], pull[2]);
    const gp_Vec n(plane_normal[0], plane_normal[1], plane_normal[2]);
    if (p.Magnitude() < Precision::Confusion() || n.Magnitude() < Precision::Confusion()) {
        throw Standard_Failure("cad-occt: a draft of no direction");
    }
    const gp_Dir pullDirection(p);
    const gp_Pln neutral(pnt(plane_origin), gp_Dir(n));
    ShapeMap faceMap;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faceMap);
    BRepOffsetAPI_DraftAngle make;
    make.Init(shape.shape);
    for (const uint32_t f : faces) {
        if (f < 1 || static_cast<int>(f) > faceMap.Extent()) {
            throw Standard_Failure("cad-occt: no such face");
        }
        make.Add(TopoDS::Face(faceMap(static_cast<int>(f))), pullDirection, angle, neutral);
        // FreeCAD drops a face it cannot add and goes on when the draft is
        // reversed (makeElementDraft's `retry` is the feature's Reversed,
        // FeatureDraft.cpp:318, TopoShapeExpansion.cpp:4955): the draft
        // then leaves that face as it was, silently. Here it is refused,
        // saying which.
        if (!make.AddDone()) {
            throw Standard_Failure(
                ("cad-occt: face " + std::to_string(f) + " cannot be drafted").c_str()
            );
        }
    }
    occ::handle<Progress> progress = new Progress(cancel);
    make.Build(progress->Start());
    stopIfCancelled(cancel);
    if (!make.IsDone()) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    TopoDS_Shape result = make.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    // Feature::getSolid: the first solid, put right side out
    TopExp_Explorer solid(result, TopAbs_SOLID);
    if (solid.More()) {
        TopoDS_Shape s = solid.Current();
        BRepClass3d_SolidClassifier classify(s);
        classify.PerformInfinitePoint(Precision::Confusion());
        if (classify.State() == TopAbs_IN) {
            s.Reverse();
        }
        result = s;
    }
    Runs runs;
    history(make, shape.shape, 0, Maps(result), runs);
    // BRepOffsetAPI_DraftAngle reports a drafted face (and its edges) as
    // generated by the face it was, not modified: one face of the input
    // become one face of the result is that face, tilted, and keeps its id
    // (a fillet on a drafted side, a sketch on it, follow it)
    std::vector<int> made_of[3];
    const Maps in(shape.shape);
    for (int k = 0; k < 3; ++k) {
        made_of[k].assign(in.of[k].Extent() + 1, 0);
    }
    for (size_t r = 0; r + 5 < runs.links.size(); r += 6) {
        const uint32_t* l = &runs.links[r];
        if (l[0] == 0 && l[1] == l[4] && (l[3] == Generated || l[3] == Modified) && l[1] < 3) {
            ++made_of[l[1]][l[2]];
        }
    }
    for (size_t r = 0; r + 5 < runs.links.size(); r += 6) {
        uint32_t* l = &runs.links[r];
        if (l[0] == 0 && l[1] == l[4] && l[3] == Generated && l[1] < 3 && made_of[l[1]][l[2]] == 1) {
            l[3] = Modified;
        }
    }
    return made(result, runs);
}

// PartDesign::Hole's hole before it is placed (FeatureHole.cpp, execute
// 1859-2041): its half profile in the plane of `x` and `z`, `profile`'s
// (x, z) pairs, each joined to the next by a straight edge and the last
// back to the first (BRepBuilderAPI_MakeWire), made a face
// (BRepBuilderAPI_MakeFace) and turned a whole turn about z through the
// origin (BRepPrimAPI_MakeRevol). Its holes are named afresh where they
// go: no history.
Made hole_proto(rust::Slice<const double> profile, std::array<double, 3> z, std::array<double, 3> x)
{
    if (profile.size() < 6 || profile.size() % 2 != 0) {
        throw Standard_Failure("cad-occt: a hole's profile of too few points");
    }
    for (const double v : profile) {
        if (!std::isfinite(v)) {
            throw Standard_Failure("cad-occt: a hole that is not a number");
        }
    }
    if (!finite(z) || !finite(x)) {
        throw Standard_Failure("cad-occt: a hole that is not a number");
    }
    const gp_Vec zDir(z[0], z[1], z[2]);
    const gp_Vec xDir(x[0], x[1], x[2]);
    if (zDir.Magnitude() < Precision::Confusion() || xDir.Magnitude() < Precision::Confusion()) {
        throw Standard_Failure("cad-occt: a hole of no direction");
    }
    const size_t n = profile.size() / 2;
    auto at = [&](size_t k) { return gp_Pnt((profile[2 * k] * xDir + profile[2 * k + 1] * zDir).XYZ()); };
    const gp_Pnt firstPoint = at(0);
    gp_Pnt lastPoint = firstPoint;
    BRepBuilderAPI_MakeWire mkWire;
    for (size_t k = 1; k < n; ++k) {
        const gp_Pnt newPoint = at(k);
        mkWire.Add(BRepBuilderAPI_MakeEdge(lastPoint, newPoint));
        lastPoint = newPoint;
    }
    mkWire.Add(BRepBuilderAPI_MakeEdge(lastPoint, firstPoint));
    const TopoDS_Wire wire = mkWire.Wire();
    const TopoDS_Face face = BRepBuilderAPI_MakeFace(wire);
    BRepPrimAPI_MakeRevol revol(face, gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(zDir)), 2.0 * M_PI);
    if (!revol.IsDone()) {
        throw Standard_Failure("Hole error: Could not revolve sketch");
    }
    const TopoDS_Shape proto = revol.Shape();
    if (proto.IsNull()) {
        throw Standard_Failure("Hole error: Resulting shape is empty");
    }
    Runs runs;
    return made(proto, runs);
}

// A solid between two coaxial cylinders, bounded by a closed loop of curves in
// their own coordinates, (angle, height): what a Normal Cut takes out of a bend. Each curve is two points, a straight line there and so an
// exact helix, or several, interpolated; the same curve on each cylinder, its wall
// the ruled surface between them, whose lines are radial: square to a sheet between
// those cylinders. The loop runs anticlockwise in (angle, height). `exact`: a line along
// the axis is that line and one square to it that circle, where they would be curves
// fitted to them: a sheet's flat is read across the lines a bend starts and ends at.
Made wrapped_solid(
    std::array<double, 3> location,
    std::array<double, 3> axis,
    std::array<double, 3> x,
    double inner,
    double outer,
    rust::Slice<const uint32_t> counts,
    rust::Slice<const double> uv,
    bool exact)
{
    if (!finite(location) || !finite(axis) || !finite(x) || !std::isfinite(inner) || !std::isfinite(outer)
        || inner <= 0.0 || outer <= inner || counts.empty()) {
        throw Standard_Failure("cad-occt: a wrapped solid that is not a shape");
    }
    const gp_Ax3 frame(gp_Pnt(location[0], location[1], location[2]), gp_Dir(axis[0], axis[1], axis[2]),
                       gp_Dir(x[0], x[1], x[2]));
    Handle(Geom_CylindricalSurface) within = new Geom_CylindricalSurface(frame, inner);
    Handle(Geom_CylindricalSurface) beyond = new Geom_CylindricalSurface(frame, outer);
    BRepBuilderAPI_MakeWire wireIn, wireOut;
    BRepBuilderAPI_Sewing sewing(1.0e-6);
    // the line or the circle a straight one in (angle, height) is on a cylinder, its
    // parameters the straight one's; none where it is a helix
    auto straight = [&](double radius, const double* p) -> Handle(Geom_Curve) {
        const gp_Vec z(frame.Direction());
        const gp_Vec out = gp_Vec(frame.XDirection()) * std::cos(p[0]) + gp_Vec(frame.YDirection()) * std::sin(p[0]);
        const gp_Pnt level = frame.Location().Translated(z * p[1]);
        const double du = p[2] - p[0], dv = p[3] - p[1];
        if (std::abs(du) * outer < 1.0e-9 && std::abs(dv) > 1.0e-9) {
            return new Geom_Line(level.Translated(out * radius), gp_Dir(dv > 0 ? z : -z));
        }
        if (std::abs(dv) < 1.0e-9 && std::abs(du) > 1.0e-9) {
            return new Geom_Circle(gp_Ax2(level, gp_Dir(du > 0 ? z : -z), gp_Dir(out)), radius);
        }
        return nullptr;
    };
    size_t at = 0;
    for (const uint32_t count : counts) {
        if (count < 2 || at + 2 * count > uv.size()) {
            throw Standard_Failure("cad-occt: a wrapped solid's curve of too few points");
        }
        Handle(Geom2d_Curve) curve;
        if (count == 2) {
            curve = GCE2d_MakeSegment(gp_Pnt2d(uv[at], uv[at + 1]), gp_Pnt2d(uv[at + 2], uv[at + 3])).Value();
        } else {
            Handle(TColgp_HArray1OfPnt2d) points = new TColgp_HArray1OfPnt2d(1, static_cast<int>(count));
            for (uint32_t i = 0; i < count; ++i) {
                points->SetValue(static_cast<int>(i) + 1, gp_Pnt2d(uv[at + 2 * i], uv[at + 2 * i + 1]));
            }
            Geom2dAPI_Interpolate through(points, Standard_False, 1.0e-9);
            through.Perform();
            if (!through.IsDone()) {
                throw Standard_Failure("cad-occt: a wrapped solid's curve could not be drawn");
            }
            curve = through.Curve();
        }
        TopoDS_Edge in = BRepBuilderAPI_MakeEdge(curve, within);
        TopoDS_Edge out = BRepBuilderAPI_MakeEdge(curve, beyond);
        const Handle(Geom_Curve) lineIn = exact && count == 2 ? straight(inner, &uv[at]) : nullptr;
        const Handle(Geom_Curve) lineOut = exact && count == 2 ? straight(outer, &uv[at]) : nullptr;
        if (!lineIn.IsNull() && !lineOut.IsNull()) {
            BRep_Builder builder;
            builder.UpdateEdge(in, lineIn, 1.0e-7);
            builder.UpdateEdge(out, lineOut, 1.0e-7);
        } else {
            BRepLib::BuildCurve3d(in, 1.0e-7);
            BRepLib::BuildCurve3d(out, 1.0e-7);
        }
        at += 2 * count;
        wireIn.Add(in);
        wireOut.Add(out);
        sewing.Add(BRepFill::Face(in, out));
    }
    if (!wireIn.IsDone() || !wireOut.IsDone()) {
        throw Standard_Failure("cad-occt: a wrapped solid's loop does not close");
    }
    auto cap = [&](const Handle(Geom_CylindricalSurface)& surface, const TopoDS_Wire& wire) {
        BRepBuilderAPI_MakeFace face(surface, wire, Standard_True);
        if (!face.IsDone()) {
            throw Standard_Failure("cad-occt: a wrapped solid's end could not be made");
        }
        ShapeFix_Face fix(face.Face());
        fix.FixOrientation();
        fix.Perform();
        return fix.Face();
    };
    sewing.Add(cap(within, wireIn.Wire()));
    sewing.Add(cap(beyond, wireOut.Wire()));
    sewing.Perform();
    const TopoDS_Shape sewn = sewing.SewedShape();
    TopoDS_Shell shell;
    for (TopExp_Explorer e(sewn, TopAbs_SHELL); e.More(); e.Next()) {
        shell = TopoDS::Shell(e.Current());
        break;
    }
    if (shell.IsNull()) {
        throw Standard_Failure("cad-occt: a wrapped solid's walls do not close");
    }
    ShapeFix_Solid fix;
    TopoDS_Solid solid = fix.SolidFromShell(shell);
    BRepClass3d_SolidClassifier classify(solid);
    classify.PerformInfinitePoint(1.0e-7);
    if (classify.State() == TopAbs_IN) {
        solid.Reverse();
    }
    Runs runs;
    return made(solid, runs);
}

// An edge through points in order: a curve that lies flat as no line or arc.
Made edge_through(rust::Slice<const double> points)
{
    if (points.size() < 6 || points.size() % 3 != 0) {
        throw Standard_Failure("cad-occt: an edge through too few points");
    }
    const int n = static_cast<int>(points.size() / 3);
    Handle(TColgp_HArray1OfPnt) at = new TColgp_HArray1OfPnt(1, n);
    for (int i = 0; i < n; ++i) {
        at->SetValue(i + 1, gp_Pnt(points[3 * i], points[3 * i + 1], points[3 * i + 2]));
    }
    GeomAPI_Interpolate through(at, Standard_False, 1.0e-9);
    through.Perform();
    if (!through.IsDone()) {
        throw Standard_Failure("cad-occt: an edge that could not be drawn");
    }
    const TopoDS_Edge edge = BRepBuilderAPI_MakeEdge(through.Curve());
    Runs runs;
    return made(edge, runs);
}

// PartDesign's boolean (TopoShape::makeElementBoolean with the feature's
// FuzzyTolerance, 0 by default: TopoShapeExpansion.cpp's, the compound of
// tools expanded so each is a tool of its own; non-destructive, no fuzzy
// value, FCBRepAlgoAPI's default constructor). Part's booleans set a
// fuzzy value from the shapes' size (ops.cpp's boolean_op); PartDesign's
// do not. Inputs are the arguments' children, then the tools as one (their
// compound, its elements numbered as in it).
Made boolean_plain(uint8_t op, const Shape& arguments, const Shape& tools, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    auto children = [](const TopoDS_Shape& s) {
        std::vector<TopoDS_Shape> out;
        if (s.IsNull()) {
            return out;
        }
        if (s.ShapeType() != TopAbs_COMPOUND) {
            out.push_back(s);
            return out;
        }
        for (TopoDS_Iterator it(s); it.More(); it.Next()) {
            out.push_back(it.Value());
        }
        return out;
    };
    const std::vector<TopoDS_Shape> args = children(arguments.shape);
    const std::vector<TopoDS_Shape> tls = children(tools.shape);
    if (args.empty()) {
        throw Standard_Failure("Base shape is null");
    }
    if (tls.empty()) {
        throw Standard_Failure("Tool shape is null");
    }
    NCollection_List<TopoDS_Shape> a;
    NCollection_List<TopoDS_Shape> t;
    for (const TopoDS_Shape& s : args) {
        a.Append(s);
    }
    for (const TopoDS_Shape& s : tls) {
        t.Append(s);
    }
    std::vector<TopoDS_Shape> all = args;
    all.insert(all.end(), tls.begin(), tls.end());
    std::vector<double> weighed;
    const BooleanMade algo = trusted_boolean(op, args, tls, 0.0, [&](double fuzzy, bool swap) {
        BooleanMade algo;
        occ::handle<Progress> meeting = new Progress(cancel);
        const auto over = [&](auto kind) -> BooleanMade {
            using Algo = typename decltype(kind)::type;
            return over_skins<Algo>(all, fuzzy, true, false, meeting->Start());
        };
        switch (op) {
            case 0:
                algo = over(Of<BRepAlgoAPI_Fuse> {});
                break;
            case 1:
                algo = over(Of<BRepAlgoAPI_Cut> {});
                break;
            case 2:
                algo = over(Of<BRepAlgoAPI_Common> {});
                break;
            default:
                throw Standard_Failure("cad-occt: no such boolean");
        }
        algo->SetArguments(swap ? t : a);
        algo->SetTools(swap ? a : t);
        // FreeCAD's makeElementBoolean runs every boolean in parallel: a hole
        // through a curved face takes a third of the time it takes serially,
        // though both have a few faces
        algo->SetRunParallel(Standard_True);
        algo->SetNonDestructive(Standard_True);
        if (fuzzy > 0.0) {
            algo->SetFuzzyValue(fuzzy);
        }
        occ::handle<Progress> progress = new Progress(cancel);
        algo->Build(progress->Start());
        stopIfCancelled(cancel);
        if (!algo->IsDone()) {
            throw Standard_Failure("Boolean operation failed");
        }
        return algo;
    }, weighed);
    const TopoDS_Shape result = algo->Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    const Maps res(result);
    Runs runs;
    uint32_t input = 0;
    for (const TopoDS_Shape& s : args) {
        history(*algo, s, input++, res, runs);
    }
    // the tools one input, their compound: as many as a pattern makes,
    // past what a history's input numbers hold
    history(*algo, tools.shape, input, res, runs);
    Made out = made(result, runs);
    if (!weighed.empty()) {
        out.weighed = std::make_unique<std::vector<double>>(std::move(weighed));
    }
    return out;
}

// Whether the segment from `a` to `b` crosses or touches `shape`'s faces
// (IntCurvesFace_ShapeIntersector, within 1e-6): the kernel's line tests
// (distToShape under 1e-6) where they hit, at a fraction of the cost.
bool line_hits(const Shape& shape, std::array<double, 3> a, std::array<double, 3> b)
{
    if (shape.shape.IsNull() || !finite(a) || !finite(b)) {
        return false;
    }
    const gp_Vec d(pnt(a), pnt(b));
    const double length = d.Magnitude();
    if (length < Precision::Confusion()) {
        return false;
    }
    IntCurvesFace_ShapeIntersector x;
    x.Load(shape.shape, 1e-6);
    x.Perform(gp_Lin(pnt(a), gp_Dir(d)), 0.0, length);
    return x.IsDone() && x.NbPnt() > 0;
}

// Part::Cut of `base` by a compound of tools, as FreeCAD makes it
// (FeaturePartCut.cpp: FCBRepAlgoAPI_Cut(base, tool), a fuzzy value from
// both shapes' size, in parallel, non-destructive; a compound tool's
// shapes, flattened, fused first and the base cut by what that makes:
// FCBRepAlgoAPI_BooleanOperation's RecursiveCutFusedTools). What a
// pattern's copies that cut take (the kernel's Part::Cut of the body by
// its compound of copies). Inputs: 0 the base, 1 the tools' compound,
// each of its elements followed through the fuse and the cut.
Made part_cut(const Shape& base, const Shape& tools, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    if (base.shape.IsNull()) {
        throw Standard_Failure("Base shape is null");
    }
    if (tools.shape.IsNull()) {
        throw Standard_Failure("Tool shape is null");
    }
    std::vector<TopoDS_Shape> parts;
    std::function<void(const TopoDS_Shape&)> flatten = [&](const TopoDS_Shape& c) {
        for (TopoDS_Iterator it(c); it.More(); it.Next()) {
            if (it.Value().ShapeType() == TopAbs_COMPOUND) {
                flatten(it.Value());
            }
            else {
                parts.push_back(it.Value());
            }
        }
    };
    if (tools.shape.ShapeType() == TopAbs_COMPOUND) {
        flatten(tools.shape);
    }
    else {
        parts.push_back(tools.shape);
    }
    if (parts.empty()) {
        throw Standard_Failure("Tool shape is null");
    }
    const double fuzzy = autoFuzzy({base.shape, tools.shape});
    std::unique_ptr<BRepAlgoAPI_Fuse> fuse;
    std::vector<TopoDS_Shape> cutting = parts;
    if (parts.size() >= 2) {
        occ::handle<Progress> meeting = new Progress(cancel);
        fuse = over_skins<BRepAlgoAPI_Fuse>(parts, fuzzy, true, true, meeting->Start());
        stopIfCancelled(cancel);
        NCollection_List<TopoDS_Shape> a;
        NCollection_List<TopoDS_Shape> t;
        a.Append(parts.front());
        for (size_t k = 1; k < parts.size(); ++k) {
            t.Append(parts[k]);
        }
        fuse->SetArguments(a);
        fuse->SetTools(t);
        fuse->SetRunParallel(Standard_True);
        fuse->SetUseOBB(Standard_True);
        fuse->SetNonDestructive(Standard_True);
        fuse->SetFuzzyValue(fuzzy);
        occ::handle<Progress> progress = new Progress(cancel);
        fuse->Build(progress->Start());
        stopIfCancelled(cancel);
        if (!fuse->IsDone()) {
            throw Standard_Failure("Boolean operation failed");
        }
        cutting.clear();
        const TopoDS_Shape fused = fuse->Shape();
        if (fused.ShapeType() == TopAbs_COMPOUND) {
            std::function<void(const TopoDS_Shape&)> add = [&](const TopoDS_Shape& c) {
                for (TopoDS_Iterator it(c); it.More(); it.Next()) {
                    if (it.Value().ShapeType() == TopAbs_COMPOUND) {
                        add(it.Value());
                    }
                    else {
                        cutting.push_back(it.Value());
                    }
                }
            };
            add(fused);
        }
        else {
            cutting.push_back(fused);
        }
    }
    std::vector<TopoDS_Shape> all {base.shape};
    all.insert(all.end(), cutting.begin(), cutting.end());
    occ::handle<Progress> meeting = new Progress(cancel);
    const std::unique_ptr<BRepAlgoAPI_Cut> made_cut =
        over_skins<BRepAlgoAPI_Cut>(all, fuzzy, true, true, meeting->Start());
    stopIfCancelled(cancel);
    BRepAlgoAPI_Cut& cut = *made_cut;
    NCollection_List<TopoDS_Shape> a;
    NCollection_List<TopoDS_Shape> t;
    a.Append(base.shape);
    for (const TopoDS_Shape& x : cutting) {
        t.Append(x);
    }
    cut.SetArguments(a);
    cut.SetTools(t);
    cut.SetRunParallel(Standard_True);
    // oriented boxes: copies turned off the axes (a pattern round a tilted
    // axis) no longer meet in their axis-aligned boxes, so their faces are
    // not intersected for nothing; the same result, a third of the time. FreeCAD's booleans leave them off.
    cut.SetUseOBB(Standard_True);
    cut.SetNonDestructive(Standard_True);
    cut.SetFuzzyValue(fuzzy);
    occ::handle<Progress> progress = new Progress(cancel);
    cut.Build(progress->Start());
    stopIfCancelled(cancel);
    if (!cut.IsDone()) {
        throw Standard_Failure("Boolean operation failed");
    }
    const TopoDS_Shape result = cut.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    const Maps res(result);
    Runs runs;
    history(cut, base.shape, 0, res, runs);
    // the tools' elements: into the fuse, then into the cut
    const Maps in(tools.shape);
    const Maps fusedMaps(fuse ? fuse->Shape() : TopoDS_Shape());
    auto join = [](uint32_t a, uint32_t b) {
        if (a == Generated || b == Generated) {
            return static_cast<uint32_t>(Generated);
        }
        return (a == Same && b == Same) ? static_cast<uint32_t>(Same) : static_cast<uint32_t>(Modified);
    };
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            std::vector<std::pair<TopoDS_Shape, uint32_t>> mid;
            if (!fuse) {
                mid.emplace_back(s, Same);
            }
            else {
                if (fusedMaps.of[k].FindIndex(s) > 0) {
                    mid.emplace_back(s, Same);
                }
                for (const TopoDS_Shape& x : fuse->Modified(s)) {
                    mid.emplace_back(x, Modified);
                }
                for (const TopoDS_Shape& x : fuse->Generated(s)) {
                    mid.emplace_back(x, Generated);
                }
            }
            const size_t before = runs.links.size();
            for (const auto& [m, r] : mid) {
                const int mk = kindIndex(m.ShapeType());
                if (mk < 0) {
                    continue;
                }
                const int same = res.of[mk].FindIndex(m);
                if (same > 0) {
                    runs.link(1, k, i, join(r, Same), mk, same);
                }
                for (const TopoDS_Shape& x : cut.Modified(m)) {
                    runs.to(res, 1, k, i, join(r, Modified), x);
                }
                for (const TopoDS_Shape& x : cut.Generated(m)) {
                    runs.to(res, 1, k, i, Generated, x);
                }
            }
            if (runs.links.size() == before) {
                runs.gone(1, k, i);
            }
        }
    }
    return made(result, runs);
}

// `shape` moved by a rigid motion (a turn and a shift): the same shape at
// another place, its elements in the same order (makeElementTransform's
// move; no history: each element is the one at its place in the source,
// which is what naming a moved copy needs). A mirror or a scale is
// refused (they copy, ops.cpp's transform_shape).
std::unique_ptr<Shape> moved_shape(const Shape& shape, std::array<double, 12> m)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    for (const double x : m) {
        if (!std::isfinite(x)) {
            throw Standard_Failure("cad-occt: a transform that is not a number");
        }
    }
    gp_Trsf t;
    t.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11]);
    if (t.IsNegative() || std::abs(std::abs(t.ScaleFactor()) - 1) > Precision::Confusion()) {
        throw Standard_Failure("cad-occt: not a rigid motion");
    }
    // one place, not a chain: `Moved` puts the move in
    // front of the shape's own place, a list one longer at every move, which
    // OCCT walks for every edge's curve on a face (a body moved 600 times in
    // Free mode, each kept by the Base, took a tenth of a second to box). The
    // chain's own product, as OCCT evaluates it, made one location: the same
    // transform to the bit.
    const TopLoc_Location chained = TopLoc_Location(t) * shape.shape.Location();
    auto out = std::make_unique<Shape>();
    out->shape = shape.shape.Located(TopLoc_Location(chained.Transformation()));
    return out;
}

}  // namespace cad_occt
