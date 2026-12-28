// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Cut and the surface tools on bodies, each OCCT's
// call sequence as FreeCAD and the app's kernel make it, with its history
// for naming (src/surfaces_ffi.rs). Sources, FreeCAD 26.3:
// src/Mod/Part/BOPTools/SplitAPI.py (slice), GeneralFuseResult.py
// (splitAggregates, makeSplitPieces), ShapeMerge.py (mergeShells),
// TopoShapeExpansion.cpp (makeElementGeneralFuse 4300, makeElementOffset
// 2521, makeElementDefeaturing 4255, the Shell maker 6171,
// makeElementRuledSurface 2224), FeatureOffset.cpp (Part::Offset),
// AppPartPy.cpp (sort_Edges 195). Where FreeCAD
// is wrong the difference is said at the call.
#include "cad-occt/src/surfaces_ffi.rs.h"
#include "cad-occt/cpp/coincident.h"
#include "cad-occt/cpp/skin.h"
#include "cad-occt/cpp/sound.h"

#include <algorithm>
#include <cmath>
#include <functional>
#include <list>
#include <map>
#include <tuple>
#include <set>
#include <sstream>
#include <memory>
#include <vector>

#include <BOPTools_AlgoTools3D.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_BuilderAlgo.hxx>
#include <BRepAlgoAPI_Defeaturing.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_NurbsConvert.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepFill.hxx>
#include <BRepGProp.hxx>
#include <BRepGProp_Face.hxx>
#include <BRepLib.hxx>
#include <BRepLib_FindSurface.hxx>
#include <BRepLProp_CLProps.hxx>
#include <BRepLProp_SLProps.hxx>
#include <BRepOffsetAPI_MakeFilling.hxx>
#include <BRepOffsetAPI_MakeOffsetShape.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepAdaptor_CompCurve.hxx>
#include <BRepTools.hxx>
#include <BRepTools_History.hxx>
#include <BRepTools_Modification.hxx>
#include <BRepTools_Modifier.hxx>
#include <BRepTools_TrsfModification.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <GCPnts_UniformAbscissa.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <GeomAPI_ExtremaCurveCurve.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <Geom2d_Curve.hxx>
#include <Geom2d_Line.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_Line.hxx>
#include <Geom_Plane.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_OffsetSurface.hxx>
#include <Geom_BezierSurface.hxx>
#include <Geom_SurfaceOfRevolution.hxx>
#include <Geom_SurfaceOfLinearExtrusion.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <TColgp_HArray1OfPnt2d.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <GeomConvert.hxx>
#include <GeomLProp_SLProps.hxx>
#include <GeomLib_IsPlanarSurface.hxx>
#include <GeomProjLib.hxx>
#include <GProp_PEquation.hxx>
#include <Geom_Conic.hxx>
#include <Geom_Curve.hxx>
#include <Geom_Surface.hxx>
#include <IntTools_Context.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_Array2.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <ShapeAnalysis_FreeBounds.hxx>
#include <ShapeAnalysis_FreeBoundsProperties.hxx>
#include <ShapeBuild_ReShape.hxx>
#include <ShapeUpgrade_ShapeDivideContinuity.hxx>
#include <ShapeAnalysis_ShapeTolerance.hxx>
#include <ShapeFix_Edge.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeFix_Shell.hxx>
#include <StdFail_NotDone.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <gp_Ax3.hxx>
#include <gp_GTrsf.hxx>
#include <gp_Mat.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Vec.hxx>
#include <gp_Vec2d.hxx>
#include <TopTools_HSequenceOfShape.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <optional>

namespace cad_occt {

Made extendEdges(const Shape& shape, rust::Slice<const uint32_t> picks, double distance, bool linear, bool joined, bool* joinedAny = nullptr);

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
using AncestorMap = NCollection_IndexedDataMap<
    TopoDS_Shape,
    NCollection_List<TopoDS_Shape>,
    TopTools_ShapeMapHasher>;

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

// A message of the catalogue (cad-words' occt/surfaces.ftl) by its id,
// with the distance it names where it names one, as the Rust side reads it
// (cad_occt::surfaces::said): the app shows it in the user's language.
std::string words(const char* id, const std::string& distance = std::string())
{
    std::string message = std::string("{\"id\":\"") + id + "\"";
    if (!distance.empty()) {
        message += ",\"args\":{\"distance\":\"" + distance + "\"}";
    }
    return message + "}";
}

// A failure in the user's words, a message from `words` (the Rust side shows
// it).
[[noreturn]] void said(const std::string& message)
{
    throw Standard_Failure(("cad: " + message).c_str());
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

// What became of every vertex, edge and face of `input` in an
// algorithm's result (its Modified, Generated and IsDeleted).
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

// The elements of `input` that are in the result as themselves.
void sameIn(const TopoDS_Shape& input, uint32_t inputNo, const Maps& result, Runs& out)
{
    const Maps in(input);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const int j = result.of[k].FindIndex(in.of[k](i));
            if (j > 0) {
                out.link(inputNo, k, i, Same, k, j);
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

TopoDS_Compound compoundOf(const std::vector<TopoDS_Shape>& shapes)
{
    TopoDS_Compound compound;
    BRep_Builder builder;
    builder.MakeCompound(compound);
    for (const TopoDS_Shape& s : shapes) {
        builder.Add(compound, s);
    }
    return compound;
}

TopoDS_Shape oneOrCompound(const std::vector<TopoDS_Shape>& shapes)
{
    if (shapes.size() == 1) {
        return shapes.front();
    }
    return compoundOf(shapes);
}

std::vector<TopoDS_Shape> childrenOf(const TopoDS_Shape& s)
{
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
}

// FreeCAD's BoundBox of a shape: OCCT's quick box, its tolerance gap off
// (TopoShape::getBoundBox).
Bnd_Box boxOf(const TopoDS_Shape& s)
{
    Bnd_Box b;
    BRepBndLib::Add(s, b);
    b.SetGap(0.0);
    return b;
}

double diagonal(const Bnd_Box& b)
{
    return b.IsVoid() ? 0.0 : std::sqrt(b.SquareExtent());
}

// Whether OCCT's threads pay for a general fuse (ops.cpp's worthThreads,
// short): past 64 faces, or a free-form face among them. FreeCAD runs
// every one in parallel; a few planes take longer so.
bool worthThreads(const std::vector<TopoDS_Shape>& all)
{
    int faces = 0;
    for (const TopoDS_Shape& s : all) {
        for (TopExp_Explorer x(s, TopAbs_FACE); x.More(); x.Next()) {
            if (++faces > 64) {
                return true;
            }
            TopLoc_Location l;
            const occ::handle<Geom_Surface>& g = BRep_Tool::Surface(TopoDS::Face(x.Current()), l);
            if (!g.IsNull() && GeomAdaptor_Surface(g).GetType() > GeomAbs_Torus) {
                return true;
            }
        }
    }
    return false;
}

bool isAggregate(TopAbs_ShapeEnum t)
{
    return t == TopAbs_WIRE || t == TopAbs_SHELL || t == TopAbs_COMPSOLID || t == TopAbs_COMPOUND;
}

// ------------------------------------------------------------- shells

// Part.Shell / Part.makeShell (TopoShape's Shell maker): the faces in one
// shell as they are; sewn when that is not a valid shell
// (ShapeUpgrade_ShellSewing: OCCT's sewing at the shape's mean tolerance),
// its history recorded into `sewing` when it sews.
TopoDS_Shape shellOf(const std::vector<TopoDS_Shape>& faces, std::unique_ptr<BRepBuilderAPI_Sewing>* sewing = nullptr, double least = 0.0)
{
    BRep_Builder builder;
    TopoDS_Shell shell;
    builder.MakeShell(shell);
    for (const TopoDS_Shape& f : faces) {
        builder.Add(shell, f);
    }
    BRepCheck_Analyzer check(shell);
    if (check.IsValid()) {
        return shell;
    }
    ShapeAnalysis_ShapeTolerance tolerance;
    const double tol = std::max(tolerance.Tolerance(shell, 0), least);
    auto sew = std::make_unique<BRepBuilderAPI_Sewing>(tol);
    for (TopExp_Explorer x(shell, TopAbs_FACE); x.More(); x.Next()) {
        sew->Add(x.Current());
    }
    sew->Perform();
    const TopoDS_Shape sewn = sew->SewedShape();
    if (sewn.IsNull()) {
        return shell;
    }
    if (sewing) {
        *sewing = std::move(sew);
    }
    return sewn;
}

// What a sewing made of `s` (FreeCAD's MapperSewing): the shape it became,
// else the sub-shape it became, else itself.
TopoDS_Shape sewnOf(const BRepBuilderAPI_Sewing* sew, const TopoDS_Shape& s)
{
    if (!sew) {
        return s;
    }
    try {
        const TopoDS_Shape& m = sew->Modified(s);
        if (!m.IsNull() && !m.IsSame(s)) {
            return m;
        }
        const TopoDS_Shape& sub = sew->ModifiedSubShape(s);
        if (!sub.IsNull() && !sub.IsSame(s)) {
            return sub;
        }
    }
    catch (const Standard_Failure&) {
    }
    return s;
}

// ShapeMerge.splitIntoGroupsBySharing over faces joined by their edges,
// `split` edges joining nothing: groups in FreeCAD's order (a face that
// joins groups makes one of them, put first), each its faces in order.
std::vector<std::vector<TopoDS_Shape>> groupsBySharing(
    const std::vector<TopoDS_Shape>& faces,
    const ShapeMap& split
)
{
    struct Group {
        std::vector<TopoDS_Shape> faces;
        ShapeMap edges;
    };
    std::vector<Group> groups;
    for (const TopoDS_Shape& face : faces) {
        ShapeMap mine;
        for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
            if (!split.Contains(x.Current())) {
                mine.Add(x.Current());
            }
        }
        std::vector<size_t> connected;
        std::vector<size_t> apart;
        for (size_t g = 0; g < groups.size(); ++g) {
            bool joined = false;
            for (int i = 1; i <= mine.Extent(); ++i) {
                if (groups[g].edges.Contains(mine(i))) {
                    joined = true;
                    break;
                }
            }
            (joined ? connected : apart).push_back(g);
        }
        if (connected.size() > 1) {
            Group super;
            for (size_t g : connected) {
                super.faces.insert(super.faces.end(), groups[g].faces.begin(), groups[g].faces.end());
                for (int i = 1; i <= groups[g].edges.Extent(); ++i) {
                    super.edges.Add(groups[g].edges(i));
                }
            }
            std::vector<Group> next;
            next.push_back(std::move(super));
            for (size_t g : apart) {
                next.push_back(std::move(groups[g]));
            }
            groups = std::move(next);
            connected = {0};
        }
        if (!connected.empty()) {
            Group& g = groups[connected.front()];
            g.faces.push_back(face);
            for (int i = 1; i <= mine.Extent(); ++i) {
                g.edges.Add(mine(i));
            }
        }
        else {
            Group g;
            g.faces.push_back(face);
            g.edges = mine;
            groups.push_back(std::move(g));
        }
    }
    std::vector<std::vector<TopoDS_Shape>> out;
    for (Group& g : groups) {
        out.push_back(std::move(g.faces));
    }
    return out;
}

std::vector<TopoDS_Shape> facesOf(const TopoDS_Shape& s)
{
    ShapeMap m;
    TopExp::MapShapes(s, TopAbs_FACE, m);
    std::vector<TopoDS_Shape> out;
    for (int i = 1; i <= m.Extent(); ++i) {
        out.push_back(m(i));
    }
    return out;
}

// ------------------------------------------------------------- the slice

// GeneralFuseResult.makeSplitPieces of a shell: split where its edges meet
// a tool (an edge of more sources than a face beside it), its faces grouped
// by the edges left (mergeShells), each group a shell; the shell itself
// when that makes one.
std::vector<TopoDS_Shape> splitShell(
    const TopoDS_Shape& shell,
    const std::function<size_t(const TopoDS_Shape&)>& sources,
    const AncestorMap& facesOfEdge
)
{
    ShapeMap edges;
    TopExp::MapShapes(shell, TopAbs_EDGE, edges);
    ShapeMap split;
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Shape& joint = edges(i);
        const size_t n = sources(joint);
        if (n <= 1) {
            continue;
        }
        const int k = facesOfEdge.FindIndex(joint);
        if (k <= 0) {
            continue;
        }
        for (const TopoDS_Shape& bit : facesOfEdge(k)) {
            if (sources(bit) < n) {
                split.Add(joint);
                break;
            }
        }
    }
    if (split.IsEmpty()) {
        return {shell};
    }
    const auto groups = groupsBySharing(facesOf(shell), split);
    if (groups.size() <= 1) {
        return {shell};
    }
    std::vector<TopoDS_Shape> out;
    for (const auto& g : groups) {
        out.push_back(shellOf(g));
    }
    return out;
}

// The kernel's features._pieces of what a slice made: its solids when it
// has any, else its shells and the faces not in a shell (compounds opened).
void leavesOf(const TopoDS_Shape& s, std::vector<TopoDS_Shape>& out)
{
    if (s.ShapeType() == TopAbs_COMPOUND) {
        for (TopoDS_Iterator it(s); it.More(); it.Next()) {
            leavesOf(it.Value(), out);
        }
        return;
    }
    out.push_back(s);
}

// The open edges of `s`, each beside one face (a seam is beside its face
// twice), not degenerate: the edges Extend Surface takes.
std::vector<TopoDS_Shape> openEdgesOf(const TopoDS_Shape& s)
{
    AncestorMap m;
    TopExp::MapShapesAndAncestors(s, TopAbs_EDGE, TopAbs_FACE, m);
    std::vector<TopoDS_Shape> out;
    for (int i = 1; i <= m.Extent(); ++i) {
        if (m(i).Extent() == 1 && !BRep_Tool::Degenerated(TopoDS::Edge(m.FindKey(i)))) {
            out.push_back(m.FindKey(i));
        }
    }
    return out;
}

// A body's open edges as one shape, and how far off them a point is still
// on them: twice the tolerance its edges are given, and a little.
struct Rim {
    TopoDS_Compound edges;
    double tolerance = 1e-4;
    bool empty = true;

    explicit Rim(const TopoDS_Shape& s)
    {
        const std::vector<TopoDS_Shape> open = openEdgesOf(s);
        edges = compoundOf(open);
        empty = open.empty();
        for (const TopoDS_Shape& e : open) {
            tolerance = std::max(tolerance, 2.0 * BRep_Tool::Tolerance(TopoDS::Edge(e)) + 1e-4);
        }
    }

    // how far `p` is from them; past every distance when there are none (a
    // solid)
    double from(const gp_Pnt& p) const
    {
        if (empty) {
            return Precision::Infinite();
        }
        BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), edges);
        return d.IsDone() && d.NbSolution() > 0 ? d.Value() : Precision::Infinite();
    }

    // whether `p`, a vertex `within` off its point, is on them
    bool on(const gp_Pnt& p, double within) const
    {
        return from(p) <= tolerance + within;
    }
};

// The ends of the chains `edges` make, each joined to the next where they
// meet, with how far off its point a vertex may be: a closed chain has none.
std::vector<std::pair<gp_Pnt, double>> chainEnds(const std::vector<TopoDS_Shape>& edges)
{
    std::vector<std::pair<gp_Pnt, double>> out;
    if (edges.empty()) {
        return out;
    }
    occ::handle<TopTools_HSequenceOfShape> loose = new TopTools_HSequenceOfShape;
    for (const TopoDS_Shape& e : edges) {
        loose->Append(e);
    }
    occ::handle<TopTools_HSequenceOfShape> wires;
    ShapeAnalysis_FreeBounds::ConnectEdgesToWires(loose, 1e-4, Standard_False, wires);
    for (int i = 1; !wires.IsNull() && i <= wires->Length(); ++i) {
        TopoDS_Vertex a, b;
        TopExp::Vertices(TopoDS::Wire(wires->Value(i)), a, b);
        if (a.IsNull() || b.IsNull() || a.IsSame(b)) {
            continue;
        }
        const gp_Pnt p = BRep_Tool::Pnt(a), q = BRep_Tool::Pnt(b);
        const double ta = BRep_Tool::Tolerance(a), tb = BRep_Tool::Tolerance(b);
        if (p.Distance(q) <= ta + tb + 1e-4) {
            continue;
        }
        out.emplace_back(p, ta);
        out.emplace_back(q, tb);
    }
    return out;
}

// Where a crossing of a body and a surface stops short:
// each end of `crossing` (the edges where they meet) on an open edge of
// the surface and off the body's (a solid has none, so every such end is
// inside it). Such a crossing cuts nothing.
std::vector<gp_Pnt> stoppingShort(const std::vector<TopoDS_Shape>& crossing, const Rim& body, const Rim& surface)
{
    std::vector<gp_Pnt> out;
    for (const auto& [p, tolerance] : chainEnds(crossing)) {
        if (surface.on(p, tolerance) && !body.on(p, tolerance)) {
            out.push_back(p);
        }
    }
    return out;
}

Made merged(Made& carrying);

// `tool` carried on where its crossing with `base` stops short (`ends`), each surface cutting as if carried on past its edges in
// its own surface: Extend Surface's Same Surface (Linear where that cannot
// be built) past the tool's open edges each crossing stops on, just far
// enough that none stops short. The first try a little further than the
// farthest end is from the base's open edges (a part in a thousand of the
// base's size at least; a solid's: a thirty-second of it), each next twice
// as far, as far as the base is across at most: a crossing that then stops
// on another open edge of the tool takes that edge in at the same distance,
// one that stops on an edge the carrying made, the tool's open edge
// nearest it (the face carried on round a corner). Its faces in one surface
// are then made one face (a plane is carried on in strips beside it), so
// the faces it cuts are whole. Its links, the carrying's (`extend_edges`')
// and the merging's after them; none where it cannot be carried on so
// far, so the cut is as it was.
std::optional<Made> carriedOn(const TopoDS_Shape& base, const TopoDS_Shape& tool, const std::vector<gp_Pnt>& ends, const CancelFlag& cancel)
{
    const Rim rim(base);
    const std::vector<TopoDS_Shape> open = openEdgesOf(tool);
    const Rim edges(tool);
    ShapeMap all;
    TopExp::MapShapes(tool, TopAbs_EDGE, all);
    std::vector<bool> chosen(open.size(), false);
    auto distance = [](const gp_Pnt& p, const TopoDS_Shape& e) {
        BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), e);
        return d.IsDone() && d.NbSolution() > 0 ? d.Value() : Precision::Infinite();
    };
    // the tool's open edges `p` is on: whether there were any not yet taken
    auto takeOn = [&](const gp_Pnt& p) {
        bool took = false;
        for (size_t i = 0; i < open.size(); ++i) {
            if (!chosen[i] && distance(p, open[i]) <= edges.tolerance) {
                chosen[i] = true;
                took = true;
            }
        }
        return took;
    };
    const double size = diagonal(boxOf(base));
    double far = 0.0;
    for (const gp_Pnt& p : ends) {
        takeOn(p);
        if (!rim.empty) {
            far = std::max(far, rim.from(p));
        }
    }
    double d = rim.empty ? size / 32.0 : std::max(1.25 * far, 1e-3 * size);
    Shape shape;
    shape.shape = tool;
    for (int tries = 0; tries < 16 && d <= size; ++tries) {
        stopIfCancelled(cancel);
        std::vector<uint32_t> picks;
        for (size_t i = 0; i < open.size(); ++i) {
            if (chosen[i]) {
                picks.push_back(1);
                picks.push_back(static_cast<uint32_t>(all.FindIndex(open[i])));
            }
        }
        if (picks.empty()) {
            return std::nullopt;
        }
        std::optional<Made> made;
        for (const bool linear : {false, true}) {
            try {
                made = extendEdges(shape, rust::Slice<const uint32_t>(picks.data(), picks.size()), d, linear, false);
                break;
            }
            catch (const Standard_Failure&) {
            }
        }
        if (!made) {
            return std::nullopt;
        }
        const TopoDS_Shape& carried = made->shape->shape;
        // carried on, it may lie along a face of the body
        const std::vector<TopoDS_Shape> both {base, carried};
        occ::handle<Progress> meeting = new Progress(cancel);
        const std::unique_ptr<BRepAlgoAPI_Section> crossed = over_skins<BRepAlgoAPI_Section>(
            both, 0.0, false, false, meeting->Start(), BOPAlgo_SectionAttribute(false, false, false)
        );
        stopIfCancelled(cancel);
        BRepAlgoAPI_Section& section = *crossed;
        NCollection_List<TopoDS_Shape> args, tools;
        args.Append(base);
        tools.Append(carried);
        section.SetArguments(args);
        section.SetTools(tools);
        section.SetNonDestructive(Standard_True);
        section.Build();
        if (!section.IsDone()) {
            return std::nullopt;
        }
        std::vector<TopoDS_Shape> crossing;
        for (TopExp_Explorer x(section.Shape(), TopAbs_EDGE); x.More(); x.Next()) {
            crossing.push_back(x.Current());
        }
        const std::vector<gp_Pnt> still = stoppingShort(crossing, rim, Rim(carried));
        if (still.empty()) {
            return merged(*made);
        }
        bool onTheTool = false;
        for (const gp_Pnt& p : still) {
            if (takeOn(p)) {
                onTheTool = true;
                continue;
            }
            size_t nearest = open.size();
            double best = 1.5 * d + edges.tolerance;
            for (size_t i = 0; i < open.size(); ++i) {
                const double at = chosen[i] ? best : distance(p, open[i]);
                if (at < best) {
                    best = at;
                    nearest = i;
                }
            }
            if (nearest < open.size()) {
                chosen[nearest] = true;
            }
        }
        if (!onTheTool) {
            d *= 2.0;
        }
    }
    return std::nullopt;
}

// `carrying` with its faces in one surface made one (the tool as a slice
// cuts by it: a face of the body is cut by one face, not in patches), each
// element of its input linked through the merging to what it is in the
// result; as it is where they cannot be merged.
Made merged(Made& carrying)
{
    const TopoDS_Shape& carried = carrying.shape->shape;
    ShapeUpgrade_UnifySameDomain unify(carried, Standard_True, Standard_True, Standard_False);
    try {
        unify.Build();
    }
    catch (const Standard_Failure&) {
        return std::move(carrying);
    }
    const TopoDS_Shape one = unify.Shape();
    if (one.IsNull() || !BRepCheck_Analyzer(one).IsValid()) {
        return std::move(carrying);
    }
    const occ::handle<BRepTools_History> history = unify.History();
    const Maps via(carried), res(one);
    Runs runs;
    const std::vector<uint32_t>& links = *carrying.links;
    for (size_t x = 0; x + 5 < links.size(); x += 6) {
        const uint32_t k = links[x + 1], rel = links[x + 3], to = links[x + 4];
        if (links[x] != 0 || k > 2 || to != k || (rel != Same && rel != Modified)) {
            continue;
        }
        const int i = static_cast<int>(links[x + 2]);
        const TopoDS_Shape& s = via.of[k](static_cast<int>(links[x + 5]));
        const int same = res.of[k].FindIndex(s);
        if (same > 0) {
            runs.link(0, static_cast<int>(k), i, rel, static_cast<int>(k), same);
            continue;
        }
        if (!history.IsNull()) {
            for (const TopoDS_Shape& m : history->Modified(s)) {
                runs.to(res, 0, static_cast<int>(k), i, Modified, m);
            }
        }
    }
    return made(one, runs);
}

// `history` of an input the algorithm took carried on (`carrying`, made
// from it): each element of `input` through what it is in the carried one,
// so a crossing's edges say which of the input's faces they come from as
// they did before it was carried on.
template<class Algo>
void historyThrough(Algo& algo, const TopoDS_Shape& input, const Made& carrying, uint32_t inputNo, const Maps& result, Runs& out)
{
    const Maps in(input);
    const Maps via(carrying.shape->shape);
    std::vector<std::vector<std::vector<int>>> images(3);
    for (int k = 0; k < 3; ++k) {
        images[k].resize(static_cast<size_t>(in.of[k].Extent()) + 1);
    }
    const std::vector<uint32_t>& links = *carrying.links;
    for (size_t x = 0; x + 5 < links.size(); x += 6) {
        const uint32_t k = links[x + 1], rel = links[x + 3], to = links[x + 4];
        if (links[x] != 0 || k > 2 || to != k || (rel != Same && rel != Modified)) {
            continue;
        }
        const size_t i = links[x + 2];
        if (i < images[k].size()) {
            images[k][i].push_back(static_cast<int>(links[x + 5]));
        }
    }
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            bool gone = false;
            for (const int j : images[k][static_cast<size_t>(i)]) {
                const TopoDS_Shape& s = via.of[k](j);
                const int same = result.of[k].FindIndex(s);
                if (same > 0) {
                    out.link(inputNo, k, i, s.IsSame(in.of[k](i)) ? Same : Modified, k, same);
                }
                for (const TopoDS_Shape& x : algo.Modified(s)) {
                    out.to(result, inputNo, k, i, Modified, x);
                }
                for (const TopoDS_Shape& x : algo.Generated(s)) {
                    out.to(result, inputNo, k, i, Generated, x);
                }
                gone = gone || (same <= 0 && algo.IsDeleted(s));
            }
            if (gone) {
                out.gone(inputNo, k, i);
            }
        }
    }
}

}  // namespace

// FreeCAD's BOPTools.SplitAPI.slice(base, tools, "Split") as the kernel's
// Cut makes it (features.pieces_of, _pieces): the general fuse of the base
// and each tool in a compound of its own (so no piece of a tool joins the
// base's), not fuzzy, the base's images (an aggregate's taken from the
// result, as GeneralFuseResult repairs the map), its shells split where a
// tool meets them, and its pieces: its solids when it has any, else its
// shells and faces. A compound of the pieces, in the slice's order (none
// when the tools miss it); inputs: the base, then each tool.
//
// `apart`: each face of a tool goes in as an argument of its own. The
// general fuse never intersects the sub-shapes of one argument with each
// other (an argument must not interfere with itself), so a sketch's curves
// swept as one shape and crossing each other cut the base as if one of
// them were not there. Faces the
// sweep shares edges between still share them; the history is the tool's.
//
// `reach`: a surface tool whose crossing with the base
// stops short, on the tool's open edge inside the base (off the base's open
// edges; anywhere in a solid), cuts as if carried on past that edge in its
// own surface (`carriedOn`), just far enough; the base is never carried on.
// Fused again with the tools so carried on, the history still the tools'.
// A tool that cannot be carried on so far cuts as it is, and every tool
// does where the slice by the tools carried on cannot be made.
// What is wrong with `pieces` (a compound of them) as the pieces `base` was
// cut into, as a slice holds its own (`pieces_wrong`); "" where nothing is.
rust::String pieces_fault(const Shape& base, const Shape& pieces)
{
    std::vector<TopoDS_Shape> kept;
    for (TopoDS_Iterator it(pieces.shape); it.More(); it.Next()) {
        kept.push_back(it.Value());
    }
    const char* why = pieces_wrong(base.shape, kept, 0.0);
    return rust::String(why ? why : "");
}

std::unique_ptr<KeptPolyhedra> keep_polyhedra()
{
    return std::make_unique<KeptPolyhedra>();
}

void forget_kept()
{
    forget_weights();
#ifdef CAD_KEPT_MEETINGS
    BOPAlgo_KeptMeetings::Clear();
#endif
}

std::size_t kept_meetings()
{
    std::size_t bytes = 0;
#ifdef CAD_KEPT_MEETINGS
    std::size_t pairs = 0;
    BOPAlgo_KeptMeetings::Size(bytes, pairs);
#endif
    return bytes;
}

std::unique_ptr<KeptChecks> keep_checks()
{
    return std::make_unique<KeptChecks>();
}

Made slice_shape(const Shape& base, const Shape& tools, bool apart, bool reach, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    if (base.shape.IsNull()) {
        throw Standard_Failure("Base shape is null");
    }
    const std::vector<TopoDS_Shape> tls = childrenOf(tools.shape);
    if (tls.empty()) {
        throw Standard_Failure("No slicing objects supplied!");
    }
    // each tool carried on where it must be (`reach`), else none
    std::vector<std::optional<Made>> carried(tls.size());
    std::vector<TopoDS_Shape> args;
    auto argsOf = [&]() {
        args = {base.shape};
        for (size_t n = 0; n < tls.size(); ++n) {
            const TopoDS_Shape& t = carried[n] ? carried[n]->shape->shape : tls[n];
            if (apart) {
                ShapeMap faces;
                TopExp::MapShapes(t, TopAbs_FACE, faces);
                if (faces.Extent() > 1) {
                    for (int i = 1; i <= faces.Extent(); ++i) {
                        args.push_back(compoundOf({faces(i)}));
                    }
                    continue;
                }
            }
            args.push_back(compoundOf({t}));
        }
    };
    auto fuse = [&]() {
        occ::handle<Progress> meeting = new Progress(cancel);
        std::unique_ptr<BRepAlgoAPI_BuilderAlgo> gf = over_skins<BRepAlgoAPI_BuilderAlgo>(
            args, 0.0, worthThreads(args), false, meeting->Start()
        );
        stopIfCancelled(cancel);
        NCollection_List<TopoDS_Shape> list;
        for (const TopoDS_Shape& a : args) {
            list.Append(a);
        }
        gf->SetArguments(list);
        gf->SetRunParallel(worthThreads(args));
        gf->SetNonDestructive(Standard_True);
        occ::handle<Progress> progress = new Progress(cancel);
        gf->Build(progress->Start());
        stopIfCancelled(cancel);
        if (!gf->IsDone()) {
            throw Standard_Failure("GeneralFuse failed");
        }
        return gf;
    };
    argsOf();
    std::unique_ptr<BRepAlgoAPI_BuilderAlgo> fused = fuse();
    if (reach) {
        // the edges where the base's faces meet the tools', and each
        // surface tool's crossing with it
        ShapeMap onBase;
        for (TopExp_Explorer x(base.shape, TopAbs_FACE); x.More(); x.Next()) {
            for (const TopoDS_Shape& e : fused->Generated(x.Current())) {
                if (e.ShapeType() == TopAbs_EDGE) {
                    onBase.Add(e);
                }
            }
        }
        const Rim rim(base.shape);
        bool any = false;
        for (size_t n = 0; n < tls.size() && !onBase.IsEmpty(); ++n) {
            const Rim edges(tls[n]);
            if (edges.empty) {
                continue;
            }
            ShapeMap crossing;
            for (TopExp_Explorer x(tls[n], TopAbs_FACE); x.More(); x.Next()) {
                for (const TopoDS_Shape& e : fused->Generated(x.Current())) {
                    if (onBase.Contains(e)) {
                        crossing.Add(e);
                    }
                }
            }
            std::vector<TopoDS_Shape> chain;
            for (int i = 1; i <= crossing.Extent(); ++i) {
                chain.push_back(crossing(i));
            }
            const std::vector<gp_Pnt> ends = stoppingShort(chain, rim, edges);
            if (!ends.empty()) {
                try {
                    carried[n] = carriedOn(base.shape, tls[n], ends, cancel);
                }
                catch (const Standard_Failure&) {
                    carried[n].reset();
                }
                any = any || carried[n].has_value();
            }
        }
        reach = any;
    }
    // the base's pieces from the fuse, named
    auto finish = [&](BRepAlgoAPI_BuilderAlgo& gf) -> Made {
        const TopoDS_Shape result = gf.Shape();
        const std::vector<TopoDS_Shape> pieces = childrenOf(result);
        // each argument's pieces (GeneralFuseResult.parse): its images, or for
        // an aggregate with none the result's next aggregate piece
        std::vector<std::vector<size_t>> ofSource(args.size());
        std::vector<std::vector<size_t>> sourcesOf(pieces.size());
        auto pieceIndex = [&](const TopoDS_Shape& s) -> int {
            for (size_t i = 0; i < pieces.size(); ++i) {
                if (pieces[i].IsSame(s)) {
                    return static_cast<int>(i);
                }
            }
            return -1;
        };
        std::vector<size_t> aggregates;
        for (size_t i = 0; i < pieces.size(); ++i) {
            if (isAggregate(pieces[i].ShapeType())) {
                aggregates.push_back(i);
            }
        }
        size_t nextAggregate = 0;
        for (size_t a = 0; a < args.size(); ++a) {
            for (const TopoDS_Shape& m : gf.Modified(args[a])) {
                const int i = pieceIndex(m);
                if (i >= 0) {
                    ofSource[a].push_back(static_cast<size_t>(i));
                }
            }
            if (isAggregate(args[a].ShapeType())) {
                if (ofSource[a].empty() && nextAggregate < aggregates.size()) {
                    ofSource[a].push_back(aggregates[nextAggregate]);
                }
                ++nextAggregate;
            }
            for (size_t i : ofSource[a]) {
                sourcesOf[i].push_back(a);
            }
        }
        // how many arguments each element of the result comes from
        // (GeneralFuseResult.parse_elements)
        ShapeMap elements;
        std::vector<std::set<size_t>> from;
        for (size_t i = 0; i < pieces.size(); ++i) {
            for (const TopAbs_ShapeEnum kind : {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE, TopAbs_SOLID}) {
                ShapeMap m;
                TopExp::MapShapes(pieces[i], kind, m);
                for (int k = 1; k <= m.Extent(); ++k) {
                    int at = elements.FindIndex(m(k));
                    if (at <= 0) {
                        at = elements.Add(m(k));
                        from.emplace_back();
                    }
                    from[at - 1].insert(sourcesOf[i].begin(), sourcesOf[i].end());
                }
            }
        }
        auto sources = [&](const TopoDS_Shape& s) -> size_t {
            const int at = elements.FindIndex(s);
            return at > 0 ? from[at - 1].size() : 0;
        };
        AncestorMap facesOfEdge;
        TopExp::MapShapesAndAncestors(result, TopAbs_EDGE, TopAbs_FACE, facesOfEdge);
        // the base's pieces, its shells split (splitAggregates, a compound's
        // inside too)
        std::function<void(const TopoDS_Shape&, std::vector<TopoDS_Shape>&)> split =
            [&](const TopoDS_Shape& s, std::vector<TopoDS_Shape>& out) {
                switch (s.ShapeType()) {
                    case TopAbs_SHELL:
                        for (const TopoDS_Shape& p : splitShell(s, sources, facesOfEdge)) {
                            out.push_back(p);
                        }
                        break;
                    case TopAbs_COMPOUND:
                        for (TopoDS_Iterator it(s); it.More(); it.Next()) {
                            split(it.Value(), out);
                        }
                        break;
                    default:
                        out.push_back(s);
                }
            };
        std::vector<TopoDS_Shape> sliced;
        for (size_t i : ofSource[0]) {
            split(pieces[i], sliced);
        }
        // features._pieces: the solids when there are any, else the rest
        std::vector<TopoDS_Shape> kept;
        const TopoDS_Compound all = compoundOf(sliced);
        for (TopExp_Explorer x(all, TopAbs_SOLID); x.More(); x.Next()) {
            kept.push_back(x.Current());
        }
        if (kept.empty()) {
            for (const TopoDS_Shape& s : sliced) {
                leavesOf(s, kept);
            }
        }
        // a solid's pieces close and make it up: OCCT's can leave one with faces
        // gone, its checker passing it
        if (pieces_wrong(base.shape, kept, 0.0)) {
            throw Standard_Failure(UNSOUND);
        }
        const TopoDS_Compound out = compoundOf(kept);
        Runs runs;
        const Maps res(out);
        history(gf, base.shape, 0, res, runs);
        for (size_t n = 0; n < tls.size(); ++n) {
            const uint32_t input = static_cast<uint32_t>(n + 1);
            if (carried[n]) {
                historyThrough(gf, tls[n], *carried[n], input, res, runs);
            }
            else {
                history(gf, tls[n], input, res, runs);
            }
        }
        return made(out, runs);
    };
    // carried on, fused again: where that cannot be made, cut as the tools
    // are, as before (a Cut that built must still build)
    if (reach) {
        try {
            argsOf();
            std::unique_ptr<BRepAlgoAPI_BuilderAlgo> again = fuse();
            return finish(*again);
        }
        catch (const Standard_Failure&) {
            for (std::optional<Made>& c : carried) {
                c.reset();
            }
            argsOf();
        }
    }
    return finish(*fused);
}

// Each child of a compound by its faces, edges and vertices as indices of
// the compound's own maps: per child, its count of faces and their
// indices, then its edges', then its vertices', each in the child's map
// order. What names a piece by the names of the whole it was made in.
std::unique_ptr<std::vector<uint32_t>> child_elements(const Shape& whole)
{
    auto out = std::make_unique<std::vector<uint32_t>>();
    const Maps all(whole.shape);
    for (const TopoDS_Shape& c : childrenOf(whole.shape)) {
        const Maps mine(c);
        for (const int k : {2, 1, 0}) {
            out->push_back(static_cast<uint32_t>(mine.of[k].Extent()));
            for (int i = 1; i <= mine.of[k].Extent(); ++i) {
                const int j = all.of[k].FindIndex(mine.of[k](i));
                if (j <= 0) {
                    throw Standard_Failure("cad-occt: a child's element is not the whole's");
                }
                out->push_back(static_cast<uint32_t>(j));
            }
        }
    }
    return out;
}

namespace {

// ------------------------------------------------------------ geometry

// FreeCAD's Face.ParameterRange (BRepTools::UVBounds).
std::array<double, 4> rangeOf(const TopoDS_Face& f)
{
    double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    return {u0, u1, v0, v1};
}

// FreeCAD's Face.normalAt (BRepGProp_Face: the face's own way, its
// orientation counted), normalized.
gp_Vec normalAt(const TopoDS_Face& f, double u, double v)
{
    BRepGProp_Face prop(f);
    gp_Pnt p;
    gp_Vec n;
    prop.Normal(u, v, p, n);
    const double l = n.Magnitude();
    if (l > 0) {
        n /= l;
    }
    return n;
}

// FreeCAD's Face.valueAt.
gp_Pnt valueAt(const TopoDS_Face& f, double u, double v)
{
    return BRepAdaptor_Surface(f).Value(u, v);
}

// FreeCAD's Face.Surface: the face's surface in the model (its location
// applied).
occ::handle<Geom_Surface> surfaceOf(const TopoDS_Face& f)
{
    TopLoc_Location l;
    occ::handle<Geom_Surface> s = BRep_Tool::Surface(f, l);
    if (s.IsNull()) {
        return s;
    }
    if (!l.IsIdentity()) {
        s = occ::down_cast<Geom_Surface>(s->Transformed(l.Transformation()));
    }
    return s;
}

// FreeCAD's Surface.parameter(p): the nearest point's (u, v), or none.
bool parameterOn(const occ::handle<Geom_Surface>& s, const gp_Pnt& p, double& u, double& v)
{
    GeomAPI_ProjectPointOnSurf proj(p, s);
    if (proj.NbPoints() == 0) {
        return false;
    }
    proj.LowerDistanceParameters(u, v);
    return true;
}

// FreeCAD's Face.isPartOfDomain.
bool inDomain(const TopoDS_Face& f, double u, double v)
{
    BRepTopAdaptor_FClass2d cl(f, Precision::Confusion());
    const TopAbs_State st = cl.Perform(gp_Pnt2d(u, v));
    return st == TopAbs_ON || st == TopAbs_IN;
}

// shape.distToShape(vertex)[0].
double distanceTo(const TopoDS_Shape& s, const gp_Pnt& p)
{
    BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), s);
    if (!d.IsDone() || d.NbSolution() < 1) {
        throw Standard_Failure("cad-occt: no distance");
    }
    return d.Value();
}

gp_Pnt centreOf(const TopoDS_Face& f)
{
    GProp_GProps props;
    BRepGProp::SurfaceProperties(f, props);
    return props.CentreOfMass();
}

// Points inside a face, as its parameters, the best first: the middle of
// its parameters where the face holds it, else its centre of mass brought
// onto it where the face holds that (the kernel's face_arrow), else of a
// grid over its parameters the point farthest from any the face does not
// hold; then, `more`, the farthest inside of each quarter of the grid
// besides. A face the grid's points all miss (a thin ring) is found by
// OCCT's hatching instead. A ring's middle and centre are its hole, and a
// shaft cut through by grooves has its centre on its axis: the kernel's
// arrow, and its check that an offset lands (`lands`), looked there, off
// the face, and refused a ring's offset.
std::vector<gp_Pnt2d> insideOf(const TopoDS_Face& face, bool more)
{
    std::vector<gp_Pnt2d> out;
    const auto r = rangeOf(face);
    BRepTopAdaptor_FClass2d cl(face, Precision::Confusion());
    const auto holds = [&](double u, double v) {
        const TopAbs_State st = cl.Perform(gp_Pnt2d(u, v));
        return st == TopAbs_IN || st == TopAbs_ON;
    };
    const double mu = (r[0] + r[1]) / 2;
    const double mv = (r[2] + r[3]) / 2;
    if (holds(mu, mv)) {
        out.emplace_back(mu, mv);
    }
    else {
        try {
            double u = 0, v = 0;
            if (parameterOn(surfaceOf(face), centreOf(face), u, v) && holds(u, v)) {
                out.emplace_back(u, v);
            }
        }
        catch (const Standard_Failure&) {
        }
    }
    if (!out.empty() && !more) {
        return out;
    }
    // each grid point's depth: the squared steps to the nearest point the
    // face does not hold, or past the grid's edge
    static constexpr int N = 24; // static: read by lambdas (wires.h says why)
    const auto at = [&](int i, int j) {
        return gp_Pnt2d(r[0] + (r[1] - r[0]) * i / N, r[2] + (r[3] - r[2]) * j / N);
    };
    std::vector<std::pair<int, int>> in, outside;
    for (int i = 0; i <= N; ++i) {
        for (int j = 0; j <= N; ++j) {
            (cl.Perform(at(i, j)) == TopAbs_IN ? in : outside).emplace_back(i, j);
        }
    }
    std::vector<int> depth;
    for (const auto& [i, j] : in) {
        int d = std::min({(i + 1) * (i + 1), (N + 1 - i) * (N + 1 - i), (j + 1) * (j + 1), (N + 1 - j) * (N + 1 - j)});
        for (const auto& [a, b] : outside) {
            d = std::min(d, (i - a) * (i - a) + (j - b) * (j - b));
        }
        depth.push_back(d);
    }
    // the deepest point of the grid, or of a quarter of it, its depth
    // there counted to the quarter's own edges too, so that the quarters'
    // points spread over the face rather than crowd its middle
    const auto deepest = [&](int quarter) {
        int best = -1;
        int most = -1;
        for (size_t k = 0; k < in.size(); ++k) {
            const auto [i, j] = in[k];
            int d = depth[k];
            if (quarter >= 0) {
                if ((i * 2 < N) != (quarter % 2 == 0) || (j * 2 < N) != (quarter < 2)) {
                    continue;
                }
                const int di = std::abs(2 * i - N) / 2 + 1;
                const int dj = std::abs(2 * j - N) / 2 + 1;
                d = std::min({d, di * di, dj * dj});
            }
            if (d > most) {
                most = d;
                best = static_cast<int>(k);
            }
        }
        return best;
    };
    if (out.empty()) {
        const int k = deepest(-1);
        if (k >= 0) {
            out.push_back(at(in[static_cast<size_t>(k)].first, in[static_cast<size_t>(k)].second));
        }
    }
    if (in.empty()) {
        // a face narrower than the grid's steps (a thin ring): where lines
        // across it, at a fifth of its parameters apart, first cross it
        // (OCCT's hatching)
        occ::handle<IntTools_Context> context = new IntTools_Context();
        for (int q = 1; q <= 4 && out.size() < (more ? 5u : 1u); ++q) {
            const occ::handle<Geom2d_Line> line =
                new Geom2d_Line(gp_Pnt2d(r[0] + (r[1] - r[0]) * q / 5, r[2]), gp_Dir2d(0, 1));
            gp_Pnt p;
            gp_Pnt2d p2;
            if (BOPTools_AlgoTools3D::PointInFace(face, line, p, p2, context) == 0) {
                out.push_back(p2);
            }
        }
        if (out.empty()) {
            gp_Pnt p;
            gp_Pnt2d p2;
            if (BOPTools_AlgoTools3D::PointInFace(face, p, p2, context) == 0) {
                out.push_back(p2);
            }
        }
        return out;
    }
    if (more) {
        for (int q = 0; q < 4; ++q) {
            const int k = deepest(q);
            if (k >= 0) {
                out.push_back(at(in[static_cast<size_t>(k)].first, in[static_cast<size_t>(k)].second));
            }
        }
    }
    return out;
}

// The kernel's surfacegeom.face_arrow: a face's middle (of its
// parameters, else its centre brought onto it, else the point of it
// farthest inside: `insideOf`) and its normal there.
std::pair<gp_Pnt, gp_Vec> arrowOf(const TopoDS_Face& face)
{
    const auto r = rangeOf(face);
    double u = (r[0] + r[1]) / 2;
    double v = (r[2] + r[3]) / 2;
    try {
        const std::vector<gp_Pnt2d> inside = insideOf(face, false);
        if (!inside.empty()) {
            u = inside.front().X();
            v = inside.front().Y();
        }
    }
    catch (const Standard_Failure&) {
    }
    const gp_Pnt point = valueAt(face, u, v);
    gp_Vec n = normalAt(face, u, v);
    if (std::isnan(n.Magnitude()) || n.Magnitude() < 1e-12) {
        n = gp_Vec(0, 0, 1);
    }
    return {point, n};
}

// ------------------------------------------------------------ offsets

// FreeCAD's makeElementOffset with Part::Offset's settings as the kernel
// sets them (a skin, joined by intersection, no intersection or self
// intersection tests, Precision::Confusion's tolerance), and with `fill`
// its fill: the free bounds' wires lofted to their offsets and sewn with
// the shape and its offset into a solid where they close. The history:
// the shape's own elements as the sewing left them, the offset's and the
// sides' generated from the elements they came from.
Made offsetMade(const TopoDS_Shape& shape, double offset, bool fill, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    if (shape.IsNull()) {
        throw Standard_Failure("Invalid source link");
    }
    if (!std::isfinite(offset)) {
        throw Standard_Failure("cad-occt: an offset that is not a number");
    }
    BRepOffsetAPI_MakeOffsetShape mk;
    occ::handle<Progress> progress = new Progress(cancel);
    mk.PerformByJoin(
        shape,
        offset,
        Precision::Confusion(),
        BRepOffset_Skin,
        Standard_False,
        Standard_False,
        GeomAbs_Intersection,
        Standard_False,
        progress->Start()
    );
    stopIfCancelled(cancel);
    if (!mk.IsDone()) {
        // where its normals cannot be had: a face that comes to a point (a
        // tip or a pole) has no side there to go to, however little
        if (mk.MakeOffset().Error() == BRepOffset_BadNormalsOnGeometry) {
            said(words("occt-surfaces-a-face-comes-to-a-point"));
        }
        throw Standard_Failure("BRepOffsetAPI_MakeOffsetShape not done");
    }
    const TopoDS_Shape res = mk.Shape();
    if (!fill) {
        Runs runs;
        history(mk, shape, 0, Maps(res), runs);
        return made(res, runs);
    }
    ShapeAnalysis_FreeBoundsProperties freeCheck(shape);
    freeCheck.Perform();
    if (freeCheck.NbClosedFreeBounds() < 1) {
        throw Standard_Failure("no closed bounds");
    }
    BRep_Builder builder;
    std::vector<TopoDS_Shape> sides;
    std::vector<std::unique_ptr<BRepOffsetAPI_ThruSections>> lofts;
    for (int index = 1; index <= freeCheck.NbClosedFreeBounds(); ++index) {
        const TopoDS_Wire original = freeCheck.ClosedFreeBound(index)->FreeBound();
        const BRepAlgo_Image& img = mk.MakeOffset().OffsetEdgesFromShapes();
        TopoDS_Wire offsetWire;
        builder.MakeWire(offsetWire);
        ShapeMap edges;
        TopExp::MapShapes(original, TopAbs_EDGE, edges);
        for (int i = 1; i <= edges.Extent(); ++i) {
            const TopoDS_Shape& s = edges(i);
            if (!img.HasImage(s)) {
                throw Standard_Failure("no image for shape");
            }
            int count = 0;
            TopoDS_Edge mapped;
            for (const TopoDS_Shape& x : img.Image(s)) {
                if (x.ShapeType() != TopAbs_EDGE) {
                    continue;
                }
                ++count;
                mapped = TopoDS::Edge(x);
            }
            if (count != 1) {
                throw Standard_Failure(("wrong edge count: " + std::to_string(count)).c_str());
            }
            builder.Add(offsetWire, mapped);
        }
        auto loft = std::make_unique<BRepOffsetAPI_ThruSections>();
        loft->AddWire(original);
        loft->AddWire(offsetWire);
        loft->Build(progress->Start());
        stopIfCancelled(cancel);
        if (!loft->IsDone()) {
            throw Standard_Failure("ThruSections failed");
        }
        sides.push_back(loft->Shape());
        lofts.push_back(std::move(loft));
    }
    const TopoDS_Compound perimeter = compoundOf(sides);
    BRepBuilderAPI_Sewing sew;
    sew.Add(shape);
    sew.Add(perimeter);
    sew.Add(res);
    sew.Perform();
    stopIfCancelled(cancel);
    TopoDS_Shape out = sew.SewedShape();
    if (out.ShapeType() == TopAbs_SHELL && out.Closed()) {
        BRepBuilderAPI_MakeSolid solidMaker(TopoDS::Shell(out));
        if (solidMaker.IsDone()) {
            TopoDS_Solid temp = solidMaker.Solid();
            if (BRepLib::OrientClosedSolid(temp)) {
                out = temp;
            }
        }
    }
    const Maps result(out);
    Runs runs;
    const Maps in(shape);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            const TopoDS_Shape kept = sewnOf(&sew, s);
            const int j = result.of[k].FindIndex(kept);
            if (j > 0) {
                runs.link(0, k, i, kept.IsSame(s) ? Same : Modified, k, j);
            }
            for (const TopoDS_Shape& x : mk.Modified(s)) {
                runs.to(result, 0, k, i, Generated, sewnOf(&sew, x));
            }
            for (const TopoDS_Shape& x : mk.Generated(s)) {
                runs.to(result, 0, k, i, Generated, sewnOf(&sew, x));
            }
            if (k == 1) {
                for (const auto& loft : lofts) {
                    for (const TopoDS_Shape& x : loft->Generated(s)) {
                        runs.to(result, 0, k, i, Generated, sewnOf(&sew, x));
                    }
                }
            }
        }
    }
    return made(out, runs);
}

// The kernel's surfacegeom.lands: whether each of `source`'s faces (a
// spread sample of 64 at most), carried `distance` along its normal from
// a point inside it, lands on a face of `made` facing the same way (a
// solid's: out of it) and as far from where it started. An offset past a
// curve's centre comes back from OCCT turned inside out, not failing. The
// kernel carried each face's middle only, which a ring does not hold;
// each face here is tried from its arrow's point and the points farthest
// inside each quarter of it (`insideOf`), and lands where one of them
// does, since where faces meet in a hollow their offsets are cut back.
bool lands(const TopoDS_Shape& source, const TopoDS_Shape& made, double distance, bool solid)
{
    const double reach = std::max(1e-3, 1e-4 * std::abs(distance));
    const std::vector<TopoDS_Shape> faces = facesOf(source);
    const size_t step = std::max<size_t>(1, faces.size() / 64);
    // each face's box from its geometry: OCCT's quick box of a face on an
    // offset surface is its basis's, which the offset can lie outside,
    // and the kernel's check, with FreeCAD's box, passed over the face it
    // looked for (an offset of a convex fillet outward by more than about
    // the fillet's radius was refused)
    std::vector<std::pair<Bnd_Box, TopoDS_Face>> targets;
    for (const TopoDS_Shape& f : facesOf(made)) {
        Bnd_Box b;
        BRepBndLib::AddOptimal(f, b, Standard_False, Standard_False);
        b.Enlarge(reach);
        targets.emplace_back(b, TopoDS::Face(f));
    }
    // whether the point at (u, v) of `face` lands
    const auto from = [&](const TopoDS_Face& face, double u, double v) {
        const gp_Pnt point = valueAt(face, u, v);
        gp_Vec normal = normalAt(face, u, v);
        if (std::isnan(normal.Magnitude()) || normal.Magnitude() < 1e-12) {
            return false;
        }
        const gp_Pnt carried = point.Translated(normal * distance);
        bool any = false;
        double best = 0.0;
        TopoDS_Face landed;
        BRepExtrema_SupportType support = BRepExtrema_IsVertex;
        double pu = 0, pv = 0;
        const TopoDS_Vertex vertex = BRepBuilderAPI_MakeVertex(carried).Vertex();
        for (const auto& [box, f] : targets) {
            if (box.IsOut(carried)) {
                continue;
            }
            BRepExtrema_DistShapeShape d(f, vertex);
            if (!d.IsDone() || d.NbSolution() < 1) {
                continue;
            }
            if (!any || d.Value() < best) {
                any = true;
                best = d.Value();
                landed = f;
                support = d.SupportTypeShape1(1);
                if (support == BRepExtrema_IsInFace) {
                    d.ParOnFaceS1(1, pu, pv);
                }
            }
        }
        if (!any || best > reach) {
            return false;
        }
        if (support != BRepExtrema_IsInFace) {
            return true;
        }
        const gp_Vec want = normal * ((solid && distance < 0) ? -1.0 : 1.0);
        return normalAt(landed, pu, pv).Dot(want) >= 0.5
            && std::abs(distanceTo(landed, point) - std::abs(distance)) <= reach * 10;
    };
    for (size_t at = 0; at < faces.size(); at += step) {
        try {
            const TopoDS_Face face = TopoDS::Face(faces[at]);
            bool one = false;
            for (const gp_Pnt2d& p : insideOf(face, true)) {
                if (from(face, p.X(), p.Y())) {
                    one = true;
                    break;
                }
            }
            if (!one) {
                return false;
            }
        }
        catch (const Standard_Failure&) {
            return false;
        }
    }
    return true;
}

// Whether each face OCCT's offset of `input` made lies `distance` from the
// surface of the face it came from, on the side the distance's sign says,
// facing the same way: a point inside it (`insideOf`) brought onto that
// surface. An offset past a curve's centre comes back from OCCT turned
// inside out, not failing, and is caught so. The kernel's check (`lands`)
// carried points of the faces given instead, and refused offsets that
// were right where faces meet in a step, whose offsets are cut back and
// grown on (a band standing on a ring: the ring's offset rises past where
// the band's points land).
bool offsetsLand(const TopoDS_Shape& input, BRepOffsetAPI_MakeOffsetShape& mk, double distance)
{
    const double reach = std::max(1e-3, 1e-4 * std::abs(distance));
    for (const TopoDS_Shape& f : facesOf(input)) {
        const TopoDS_Face from = TopoDS::Face(f);
        const occ::handle<Geom_Surface> surface = surfaceOf(from);
        if (surface.IsNull()) {
            return false;
        }
        // OCCT names a face's offset generated from it, not modified
        std::vector<TopoDS_Shape> images;
        for (const TopoDS_Shape& m : mk.Modified(from)) {
            images.push_back(m);
        }
        for (const TopoDS_Shape& m : mk.Generated(from)) {
            images.push_back(m);
        }
        for (const TopoDS_Shape& m : images) {
            if (m.ShapeType() != TopAbs_FACE) {
                continue;
            }
            const TopoDS_Face made = TopoDS::Face(m);
            const std::vector<gp_Pnt2d> inside = insideOf(made, false);
            if (inside.empty()) {
                continue;
            }
            const gp_Pnt q = valueAt(made, inside.front().X(), inside.front().Y());
            double u = 0, v = 0;
            if (!parameterOn(surface, q, u, v)) {
                return false;
            }
            const gp_Vec away(surface->Value(u, v), q);
            const gp_Vec normal = normalAt(from, u, v);
            if (std::abs(away.Magnitude() - std::abs(distance)) > reach * 10) {
                return false;
            }
            if (away.Dot(normal) * (distance < 0 ? -1.0 : 1.0) < 0.5 * away.Magnitude()) {
                return false;
            }
            // past the centre of a curve the offset's own normal turns
            // against its face's: the point there is as far and on the
            // right side, but of a face inside out
            if (normalAt(made, inside.front().X(), inside.front().Y()).Dot(normal) < 0.5) {
                return false;
            }
        }
    }
    return true;
}

// Whether `distance` along `shape`'s faces' normals passes the centre of
// their tightest curve somewhere (on the points `insideOf` gives each):
// an offset turns inside out there.
bool pastTightest(const TopoDS_Shape& shape, double distance)
{
    for (const TopoDS_Shape& f : facesOf(shape)) {
        try {
            const TopoDS_Face face = TopoDS::Face(f);
            const BRepAdaptor_Surface adapt(face);
            // the curvatures are the surface's, signed by its normal (less
            // than 0 curving away from it); the face's normal is reversed
            const double sign = face.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
            for (const gp_Pnt2d& p : insideOf(face, true)) {
                BRepLProp_SLProps props(adapt, p.X(), p.Y(), 2, Precision::Confusion());
                if (!props.IsCurvatureDefined()) {
                    continue;
                }
                for (const double k : {props.MaxCurvature(), props.MinCurvature()}) {
                    if (distance * k * sign >= 1.0 - 1e-9) {
                        return true;
                    }
                }
            }
        }
        catch (const Standard_Failure&) {
        }
    }
    return false;
}

// The kernel's surfacegeom.connected_sets: the faces in sets that share
// edges, each in the faces' order, the sets by their first face.
std::vector<std::vector<size_t>> connectedSets(const std::vector<TopoDS_Shape>& faces)
{
    std::vector<size_t> parent(faces.size());
    for (size_t i = 0; i < faces.size(); ++i) {
        parent[i] = i;
    }
    std::function<size_t(size_t)> root = [&](size_t i) {
        while (parent[i] != i) {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        return i;
    };
    NCollection_IndexedDataMap<TopoDS_Shape, size_t, TopTools_ShapeMapHasher> owner;
    for (size_t i = 0; i < faces.size(); ++i) {
        ShapeMap edges;
        TopExp::MapShapes(faces[i], TopAbs_EDGE, edges);
        for (int e = 1; e <= edges.Extent(); ++e) {
            const int k = owner.FindIndex(edges(e));
            if (k <= 0) {
                owner.Add(edges(e), i);
            }
            else if (owner(k) != i) {
                parent[root(i)] = root(owner(k));
            }
        }
    }
    std::vector<std::vector<size_t>> sets;
    std::map<size_t, size_t> where;
    for (size_t i = 0; i < faces.size(); ++i) {
        const size_t r = root(i);
        auto it = where.find(r);
        if (it == where.end()) {
            where[r] = sets.size();
            sets.emplace_back();
            it = where.find(r);
        }
        sets[it->second].push_back(i);
    }
    return sets;
}

// Faces `faces` (1-based) of `shape`, refused in words where one is not.
std::vector<TopoDS_Shape> picked(const TopoDS_Shape& shape, rust::Slice<const uint32_t> faces)
{
    ShapeMap all;
    TopExp::MapShapes(shape, TopAbs_FACE, all);
    std::vector<TopoDS_Shape> out;
    for (uint32_t i : faces) {
        if (i < 1 || static_cast<int>(i) > all.Extent()) {
            said(words("occt-surfaces-a-face-it-was-given-is"));
        }
        out.push_back(all(static_cast<int>(i)));
    }
    return out;
}

// The kernel's surfacegeom.remaining: the shape's faces that are not
// `removed`, in its order.
std::vector<TopoDS_Shape> remainingOf(const TopoDS_Shape& shape, const std::vector<TopoDS_Shape>& removed)
{
    ShapeMap gone;
    for (const TopoDS_Shape& r : removed) {
        gone.Add(r);
    }
    std::vector<TopoDS_Shape> out;
    for (const TopoDS_Shape& f : facesOf(shape)) {
        if (!gone.Contains(f)) {
            out.push_back(f);
        }
    }
    return out;
}

// The kernel's surfacegeom.shells: one shell a connected set of `faces`.
std::vector<TopoDS_Shape> shellsOf(const std::vector<TopoDS_Shape>& faces)
{
    std::vector<TopoDS_Shape> out;
    for (const auto& set : connectedSets(faces)) {
        std::vector<TopoDS_Shape> group;
        for (size_t i : set) {
            group.push_back(faces[i]);
        }
        out.push_back(shellOf(group));
    }
    return out;
}

// Faces' surfaces swapped for others close to them, the faces and edges
// kept, their tolerances grown by as far as a surface moved: each edge's
// curve on a face carried over to the face's new surface, which has the
// same parameters.
class NewSurfaces: public BRepTools_Modification {
public:
    struct Swap {
        TopoDS_Face face; // as in the shape
        occ::handle<Geom_Surface> surface; // in the face's frame
        double moved; // how far the surface moved at most
    };
    std::vector<Swap> faces;

    bool NewSurface(const TopoDS_Face& F, occ::handle<Geom_Surface>& S, TopLoc_Location& L, double& Tol, bool& RevWires, bool& RevFace) override
    {
        const Swap* s = of(F);
        if (s == nullptr) {
            return false;
        }
        BRep_Tool::Surface(F, L);
        S = s->surface;
        Tol = BRep_Tool::Tolerance(F) + s->moved;
        RevWires = false;
        RevFace = false;
        return true;
    }

    bool NewCurve(const TopoDS_Edge&, occ::handle<Geom_Curve>&, TopLoc_Location&, double&) override { return false; }

    bool NewPoint(const TopoDS_Vertex&, gp_Pnt&, double&) override { return false; }

    // an edge's curve on the face, its tolerance grown by how far the
    // surface under it moved
    bool NewCurve2d(const TopoDS_Edge& E, const TopoDS_Face& F, const TopoDS_Edge&, const TopoDS_Face&, occ::handle<Geom2d_Curve>& C, double& Tol) override
    {
        const Swap* s = of(F);
        if (s == nullptr) {
            return false;
        }
        double first = 0, last = 0;
        C = BRep_Tool::CurveOnSurface(E, F, first, last);
        if (C.IsNull()) {
            return false;
        }
        Tol = BRep_Tool::Tolerance(E) + s->moved;
        return true;
    }

    bool NewParameter(const TopoDS_Vertex&, const TopoDS_Edge&, double&, double&) override { return false; }

    GeomAbs_Shape Continuity(const TopoDS_Edge& E, const TopoDS_Face& F1, const TopoDS_Face& F2, const TopoDS_Edge&, const TopoDS_Face&, const TopoDS_Face&) override
    {
        return BRep_Tool::Continuity(E, F1, F2);
    }

private:
    const Swap* of(const TopoDS_Face& F) const
    {
        for (const Swap& s : faces) {
            if (s.face.IsSame(F)) {
                return &s;
            }
        }
        return nullptr;
    }
};

// A B-spline's knots past C1 taken down to C1 where the surface is smooth
// across them within `tolerance` (OCCT's fillet along a closed edge leaves
// a C0 knot where its walk closed; a chain of Beziers has them at its
// joins), the last first since a knot gone moves the others' indices.
occ::handle<Geom_BSplineSurface> smoothed(const occ::handle<Geom_BSplineSurface>& surface, double tolerance)
{
    occ::handle<Geom_BSplineSurface> s = occ::down_cast<Geom_BSplineSurface>(surface->Copy());
    for (int k = s->NbUKnots() - 1; k >= 2; --k) {
        if (s->UMultiplicity(k) >= s->UDegree()) {
            s->RemoveUKnot(k, s->UDegree() - 1, tolerance);
        }
    }
    for (int k = s->NbVKnots() - 1; k >= 2; --k) {
        if (s->VMultiplicity(k) >= s->VDegree()) {
            s->RemoveVKnot(k, s->VDegree() - 1, tolerance);
        }
    }
    return s;
}

// What `before` became in a modifier's result, each element that changed.
occ::handle<BRepTools_History> historyOf(const TopoDS_Shape& before, const BRepTools_Modifier& modifier)
{
    occ::handle<BRepTools_History> h = new BRepTools_History();
    for (const TopAbs_ShapeEnum kind : {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE}) {
        ShapeMap all;
        TopExp::MapShapes(before, kind, all);
        for (int i = 1; i <= all.Extent(); ++i) {
            const TopoDS_Shape& m = modifier.ModifiedShape(all(i));
            if (!m.IsNull() && !m.IsSame(all(i))) {
                h->AddModified(all(i), m);
            }
        }
    }
    return h;
}

bool anyC0(const TopoDS_Shape& shape)
{
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const occ::handle<Geom_Surface> s = BRep_Tool::Surface(TopoDS::Face(x.Current()));
        if (!s.IsNull() && s->Continuity() == GeomAbs_C0) {
            return true;
        }
    }
    return false;
}

// `shape` as OCCT's offset takes it: no surface C0. OCCT refuses to offset
// a C0 surface (BRepOffset_C0Geometry) and looks at the whole surface, not
// the face, so a face whose B-spline is C0 anywhere was refused, in
// FreeCAD as here before. A B-spline whose C0 knots go down to C1 moving
// it by no more than a ten-thousandth of its face's size (`smoothed`: a
// closed fillet's join is smooth to within a micrometre or so, and the
// sliver its walk can leave at its start goes within its own width) has
// them taken down, the face kept whole, its tolerances grown by as much.
// Splitting it there instead made faces meeting almost tangent, whose
// offsets OCCT joins badly. Any surface still C0 is cut to its face's
// bounds and split where it is still C0 inside them
// (ShapeUpgrade_ShapeDivideContinuity), each piece a face, which the
// offset joins as it joins any faces meeting at an angle. `history`
// takes what changed to what it became (none: nothing did).
TopoDS_Shape offsettable(const TopoDS_Shape& shape, occ::handle<BRepTools_History>& history)
{
    if (!anyC0(shape)) {
        return shape;
    }
    TopoDS_Shape current = shape;
    occ::handle<NewSurfaces> swap = new NewSurfaces();
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face face = TopoDS::Face(x.Current());
        TopLoc_Location l;
        const occ::handle<Geom_BSplineSurface> b = occ::down_cast<Geom_BSplineSurface>(BRep_Tool::Surface(face, l));
        if (b.IsNull() || b->Continuity() != GeomAbs_C0) {
            continue;
        }
        // the least of these it goes down within
        const double tolerance = std::max(BRep_Tool::Tolerance(face), Precision::Confusion());
        const double size = diagonal(boxOf(face));
        for (const double within : {tolerance, 1e-6 * size, 1e-5 * size, 1e-4 * size}) {
            if (within < tolerance) {
                continue;
            }
            const occ::handle<Geom_BSplineSurface> s = smoothed(b, within);
            if (s->Continuity() != GeomAbs_C0) {
                swap->faces.push_back({face, s, within});
                break;
            }
        }
    }
    if (!swap->faces.empty()) {
        BRepTools_Modifier modifier(shape);
        modifier.Perform(swap);
        if (modifier.IsDone()) {
            current = modifier.ModifiedShape(shape);
            BRepLib::UpdateTolerances(current, Standard_False);
            history = historyOf(shape, modifier);
        }
    }
    if (!anyC0(current)) {
        return current;
    }
    ShapeUpgrade_ShapeDivideContinuity divide(current);
    divide.SetTolerance(Precision::Confusion());
    divide.SetSurfaceCriterion(GeomAbs_C1);
    // only the surfaces: OCCT's offset takes C0 curves
    divide.SetBoundaryCriterion(GeomAbs_C0);
    divide.SetPCurveCriterion(GeomAbs_C0);
    if (!divide.Perform()) {
        return current;
    }
    if (history.IsNull()) {
        history = divide.GetContext()->History();
    }
    else {
        history->Merge(divide.GetContext()->History());
    }
    return divide.Result();
}

// What `s`, of the shape before `offsettable`, became.
std::vector<TopoDS_Shape> through(const occ::handle<BRepTools_History>& history, const TopoDS_Shape& s)
{
    if (history.IsNull()) {
        return {s};
    }
    if (history->IsRemoved(s)) {
        return {};
    }
    const NCollection_List<TopoDS_Shape>& m = history->Modified(s);
    if (m.IsEmpty()) {
        return {s};
    }
    return std::vector<TopoDS_Shape>(m.begin(), m.end());
}

// Why OCCT's offset of a shell failed, in the user's words.
std::string offsetRefused(BRepOffset_Error error, double distance)
{
    std::ostringstream w;
    w << std::abs(distance);
    switch (error) {
        case BRepOffset_BadNormalsOnGeometry:
            return words("occt-surfaces-a-face-of-these-comes-to");
        case BRepOffset_NotConnectedShell:
        case BRepOffset_MixedConnectivity:
            return words("occt-surfaces-these-faces-do-not-meet-edge");
        default:
            return words("occt-surfaces-where-these-faces-meet-their-offsets", w.str());
    }
}

// The kernel's surfacegeom._still_there: whether any of `removed` is among
// `faces`, itself or the same geometry (defeaturing that cannot close a gap
// gives back the shape as it was, copied).
bool stillThere(const std::vector<TopoDS_Shape>& faces, const std::vector<TopoDS_Shape>& removed)
{
    ShapeMap gone;
    for (const TopoDS_Shape& r : removed) {
        gone.Add(r);
    }
    for (const TopoDS_Shape& f : faces) {
        if (gone.Contains(f)) {
            return true;
        }
    }
    struct Mark {
        Bnd_Box box;
        GeomAbs_SurfaceType kind;
        double area;
        gp_Pnt centre;
    };
    std::vector<Mark> marks;
    for (const TopoDS_Shape& r : removed) {
        try {
            GProp_GProps props;
            BRepGProp::SurfaceProperties(r, props);
            marks.push_back({boxOf(r), BRepAdaptor_Surface(TopoDS::Face(r)).GetType(), props.Mass(), props.CentreOfMass()});
        }
        catch (const Standard_Failure&) {
        }
    }
    for (const TopoDS_Shape& f : faces) {
        try {
            const Bnd_Box box = boxOf(f);
            double a[6];
            box.Get(a[0], a[1], a[2], a[3], a[4], a[5]);
            for (const Mark& m : marks) {
                double b[6];
                m.box.Get(b[0], b[1], b[2], b[3], b[4], b[5]);
                bool near = true;
                for (int k = 0; k < 6; ++k) {
                    near = near && std::abs(a[k] - b[k]) <= 1e-6;
                }
                if (!near) {
                    continue;
                }
                if (BRepAdaptor_Surface(TopoDS::Face(f)).GetType() != m.kind) {
                    continue;
                }
                GProp_GProps props;
                BRepGProp::SurfaceProperties(f, props);
                if (std::abs(props.Mass() - m.area) <= 1e-6 * std::max(1.0, m.area)
                    && props.CentreOfMass().Distance(m.centre) < 1e-6) {
                    return true;
                }
            }
        }
        catch (const Standard_Failure&) {
        }
    }
    return false;
}

// Part.Solid of a shape's shells (TopoShape::makeElementSolid): one solid
// of them, oriented closed.
TopoDS_Shape solidOf(const TopoDS_Shape& shape)
{
    BRepBuilderAPI_MakeSolid mk;
    int count = 0;
    for (TopExp_Explorer x(shape, TopAbs_SHELL); x.More(); x.Next()) {
        ++count;
        mk.Add(TopoDS::Shell(x.Current()));
    }
    if (count == 0) {
        throw Standard_Failure("No shells or compsolids found in shape");
    }
    if (!mk.IsDone()) {
        throw Standard_Failure("Failed to create a solid in makeElementSolid!");
    }
    TopoDS_Solid solid = TopoDS::Solid(mk.Shape());
    BRepLib::OrientClosedSolid(solid);
    return solid;
}

double volumeOf(const TopoDS_Shape& s)
{
    GProp_GProps props;
    BRepGProp::VolumeProperties(s, props);
    return props.Mass();
}

double areaOf(const TopoDS_Shape& s)
{
    GProp_GProps props;
    BRepGProp::SurfaceProperties(s, props);
    return props.Mass();
}

bool valid(const TopoDS_Shape& s)
{
    return !s.IsNull() && BRepCheck_Analyzer(s).IsValid();
}

// TopoShape::fix(precision, mintol, maxtol): ShapeFix_Shape, and for a
// shell or a face its tools again, as FreeCAD runs them.
TopoDS_Shape fixed(const TopoDS_Shape& shape, double precision, double mintol, double maxtol)
{
    ShapeFix_Shape fix(shape);
    fix.SetPrecision(precision);
    fix.SetMinTolerance(mintol);
    fix.SetMaxTolerance(maxtol);
    fix.Perform();
    switch (shape.ShapeType()) {
        case TopAbs_SOLID:
            fix.FixWireTool()->Perform();
            fix.FixFaceTool()->Perform();
            fix.FixShellTool()->Perform();
            fix.FixSolidTool()->Perform();
            return fix.FixSolidTool()->Shape();
        case TopAbs_SHELL:
            fix.FixWireTool()->Perform();
            fix.FixFaceTool()->Perform();
            fix.FixShellTool()->Perform();
            return fix.FixShellTool()->Shape();
        case TopAbs_FACE:
            fix.FixWireTool()->Perform();
            fix.FixFaceTool()->Perform();
            return fix.Shape();
        case TopAbs_WIRE:
            fix.FixWireTool()->Perform();
            return fix.Shape();
        default:
            return fix.Shape();
    }
}

}  // namespace

// Whether OCCT's offset refuses `shape` for a surface C0 somewhere
// (`offsettable`).
bool has_c0(const Shape& shape)
{
    return anyC0(shape.shape);
}

// `shape` copied and made fit for OCCT's offset (`offsettable`): each face
// whole on a surface made smooth, or the pieces of it. Input 0 is `shape`.
Made offsettable_copy(const Shape& shape)
{
    BRepBuilderAPI_Copy copy(shape.shape);
    occ::handle<BRepTools_History> split;
    const TopoDS_Shape out = offsettable(copy.Shape(), split);
    const Maps in(shape.shape);
    const Maps res(out);
    Runs runs;
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            for (const TopoDS_Shape& c : copy.Modified(in.of[k](i))) {
                for (const TopoDS_Shape& piece : through(split, c)) {
                    runs.to(res, 0, k, i, Modified, piece);
                }
            }
        }
    }
    return made(out, runs);
}

// Part::Offset of a shape as the kernel's Thicken (with `fill`) and Offset
// Surface (without) make it. Input 0 is `shape`.
Made offset_shape(const Shape& shape, double offset, bool fill, const CancelFlag& cancel)
{
    return offsetMade(shape.shape, offset, fill, cancel);
}

bool offset_lands(const Shape& source, const Shape& made, double distance, bool solid)
{
    return lands(source.shape, made.shape, distance, solid);
}

namespace
{
// Where a face is looked at along one of its parameters: in every span its
// surface is smooth over, close to the span's ends too, since a crease lies
// against a seam; with the length each stands for.
std::vector<std::pair<double, double>> places(
    const NCollection_Array1<double>& knots,
    double from,
    double to
)
{
    static const std::vector<double> close
        = {0.002, 0.02, 0.08, 0.2, 0.35, 0.5, 0.65, 0.8, 0.92, 0.98, 0.998};
    static const std::vector<double> few = {0.02, 0.5, 0.98};
    // no more than some 200 along it: a big face answers in milliseconds
    const std::vector<double>& in = knots.Length() <= 19 ? close : few;
    std::vector<std::pair<double, double>> out;
    for (int k = knots.Lower(); k < knots.Upper(); ++k) {
        const double a = std::max(knots(k), from);
        const double b = std::min(knots(k + 1), to);
        if (b - a <= 1e-9 * (to - from)) {
            continue;
        }
        for (size_t i = 0; i < in.size(); ++i) {
            const double low = i == 0 ? 0.0 : 0.5 * (in[i - 1] + in[i]);
            const double high = i + 1 == in.size() ? 1.0 : 0.5 * (in[i] + in[i + 1]);
            out.emplace_back(a + (b - a) * in[i], (b - a) * (high - low));
        }
    }
    return out;
}
}  // namespace

// Where the faces of `shape`, each carried `distance` along its normals, fold
// over themselves: the tightest radius there and about how much
// is folded, mm and mm2; nothing folded is {0, 0}. A point of a surface carried
// past the centre of a curve that bends towards it is folded. Points where a
// surface has no normal to speak of (a pole) are passed over.
std::array<double, 2> offset_folds(const Shape& shape, double distance)
{
    double radius = 0.0;
    double area = 0.0;
    if (shape.shape.IsNull() || !std::isfinite(distance) || distance == 0.0) {
        return {0.0, 0.0};
    }
    for (const TopoDS_Shape& f : facesOf(shape.shape)) {
        try {
            const TopoDS_Face face = TopoDS::Face(f);
            BRepAdaptor_Surface s(face, Standard_False);
            if (s.GetType() == GeomAbs_Plane) {
                continue;
            }
            double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
            BRepTools::UVBounds(face, u0, u1, v0, v1);
            NCollection_Array1<double> uk(1, s.NbUIntervals(GeomAbs_C2) + 1);
            NCollection_Array1<double> vk(1, s.NbVIntervals(GeomAbs_C2) + 1);
            s.UIntervals(uk, GeomAbs_C2);
            s.VIntervals(vk, GeomAbs_C2);
            // a periodic surface's face can run past where its spans end
            uk(uk.Lower()) = std::min(uk(uk.Lower()), u0);
            uk(uk.Upper()) = std::max(uk(uk.Upper()), u1);
            vk(vk.Lower()) = std::min(vk(vk.Lower()), v0);
            vk(vk.Upper()) = std::max(vk(vk.Upper()), v1);
            const double d = face.Orientation() == TopAbs_REVERSED ? -distance : distance;
            const auto across = places(vk, v0, v1);
            std::unique_ptr<BRepTopAdaptor_FClass2d> inside;
            for (const auto& [u, du] : places(uk, u0, u1)) {
                for (const auto& [v, dv] : across) {
                    gp_Pnt p;
                    gp_Vec su, sv, suu, svv, suv;
                    s.D2(u, v, p, su, sv, suu, svv, suv);
                    gp_Vec n = su.Crossed(sv);
                    const double size = n.Magnitude();
                    if (!(size > 1e-6 * su.Magnitude() * sv.Magnitude()) || size < 1e-12) {
                        continue;
                    }
                    n /= size;
                    // the principal curvatures, above zero bending towards n
                    const double e = su.Dot(su), g = sv.Dot(sv), m = su.Dot(sv);
                    const double l = suu.Dot(n), k = suv.Dot(n), o = svv.Dot(n);
                    const double det = size * size;
                    const double mean = (e * o - 2.0 * m * k + g * l) / (2.0 * det);
                    const double gauss = (l * o - k * k) / det;
                    const double apart = std::sqrt(std::max(0.0, mean * mean - gauss));
                    const double most = d > 0 ? mean + apart : mean - apart;
                    if (!(most * d > 1.0 + 1e-6)) {
                        continue;
                    }
                    if (!inside) {
                        inside = std::make_unique<BRepTopAdaptor_FClass2d>(
                            face,
                            Precision::PConfusion()
                        );
                    }
                    if (inside->Perform(gp_Pnt2d(u, v)) == TopAbs_OUT) {
                        continue;
                    }
                    area += std::abs(1.0 - 2.0 * mean * d + gauss * d * d) * size * du * dv;
                    const double tight = 1.0 / std::abs(most);
                    radius = radius == 0.0 ? tight : std::min(radius, tight);
                }
            }
        }
        catch (const Standard_Failure&) {
            // a face that cannot be looked at has nothing to say
        }
    }
    return {radius, area};
}

// A face's middle and normal (the kernel's face_arrow): origin, normal.
std::array<double, 6> face_arrow(const Shape& shape, uint32_t face)
{
    ShapeMap all;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, all);
    if (face < 1 || static_cast<int>(face) > all.Extent()) {
        throw Standard_Failure("cad-occt: no such face");
    }
    const auto [p, n] = arrowOf(TopoDS::Face(all(static_cast<int>(face))));
    return {p.X(), p.Y(), p.Z(), n.X(), n.Y(), n.Z()};
}

// Where a face is, as one polyline the app draws (the kernel's
// surfaceops._outline): FreeCAD's Face.OuterWire.discretize(Number=n), n
// `perEdge` points an edge of the outer wire, evenly along it round in
// order (its edges one after another, not each where the face lists it).
// x, y, z of each point; none where it cannot be said.
std::unique_ptr<std::vector<double>> face_outline(const Shape& shape, uint32_t face, uint32_t perEdge)
{
    auto out = std::make_unique<std::vector<double>>();
    ShapeMap all;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, all);
    if (face < 1 || static_cast<int>(face) > all.Extent()) {
        throw Standard_Failure("cad-occt: no such face");
    }
    const TopoDS_Wire wire = BRepTools::OuterWire(TopoDS::Face(all(static_cast<int>(face))));
    if (wire.IsNull()) {
        return out;
    }
    // edge after edge round the wire, each from its start to its end as
    // the wire runs: every corner one of the points, where
    // points evenly along the whole wire cut across a corner between two
    // of them (a face Split Surface made has its corners anywhere)
    const int steps = std::max(static_cast<int>(perEdge), 1);
    for (BRepTools_WireExplorer x(wire); x.More(); x.Next()) {
        const TopoDS_Edge& e = x.Current();
        if (BRep_Tool::Degenerated(e)) {
            continue;
        }
        const BRepAdaptor_Curve c(e);
        const bool reversed = e.Orientation() == TopAbs_REVERSED;
        const double t0 = reversed ? c.LastParameter() : c.FirstParameter();
        const double t1 = reversed ? c.FirstParameter() : c.LastParameter();
        for (int i = out->empty() ? 0 : 1; i <= steps; ++i) {
            const gp_Pnt p = c.Value(t0 + (t1 - t0) * i / steps);
            out->insert(out->end(), {p.X(), p.Y(), p.Z()});
        }
    }
    return out;
}

// The kernel's Offset Surface (features.OffsetFaces, surfacegeom.offset):
// faces of the bodies (`bodies` a compound, a child a body; `faces` pairs
// of (body, face), 0-based body and 1-based face), a shell a connected set
// of them, each carried `distance` along its faces' normals (none: as it
// is), refused where that turns it inside out. A compound, a child a set;
// input k is body k. Unlike the kernel's, a surface C0 somewhere is
// offset as the C1 pieces of it the face holds (`offsettable`; FreeCAD
// refused it), a ring's offset is checked on the ring (`lands`), and a
// refusal says what OCCT's was rather than always a curve too tight. The
// offset is checked face by face against the face it came from
// (`offsetsLand`), not by where the faces given land, which refused
// offsets cut back and grown on where faces meet.
Made offset_faces(const Shape& bodies, rust::Slice<const uint32_t> faces, double distance, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    if (!std::isfinite(distance)) {
        throw Standard_Failure("cad-occt: an offset that is not a number");
    }
    const std::vector<TopoDS_Shape> owners = childrenOf(bodies.shape);
    std::vector<TopoDS_Shape> chosen;
    for (size_t k = 0; k + 1 < faces.size(); k += 2) {
        if (faces[k] >= owners.size()) {
            said(words("occt-surfaces-a-face-it-was-given-is"));
        }
        const uint32_t i = faces[k + 1];
        for (const TopoDS_Shape& f : picked(owners[faces[k]], rust::Slice<const uint32_t>(&i, 1))) {
            chosen.push_back(f);
        }
    }
    if (chosen.empty()) {
        said(words("occt-surfaces-pick-the-faces-to-offset"));
    }
    std::vector<TopoDS_Shape> out;
    std::vector<std::unique_ptr<BRepOffsetAPI_MakeOffsetShape>> offsets;
    // each offset made of a copy of its shell (the body's own faces, the
    // model's, which other threads read): what an offset writes into its
    // input stays its own; the history reaches the body's faces through it
    std::vector<std::unique_ptr<BRepBuilderAPI_Copy>> copies;
    std::vector<TopoDS_Shape> copied;
    // what offsettable made of each copy
    std::vector<occ::handle<BRepTools_History>> splits;
    for (const TopoDS_Shape& shell : shellsOf(chosen)) {
        if (std::abs(distance) < 1e-9) {
            out.push_back(shell);
            continue;
        }
        auto copy = std::make_unique<BRepBuilderAPI_Copy>(shell);
        occ::handle<BRepTools_History> split;
        const TopoDS_Shape input = offsettable(copy->Shape(), split);
        // shell.makeOffsetShape(distance, 1e-7, join=2): a skin, joined by
        // intersection, sharp where its faces meet
        auto mk = std::make_unique<BRepOffsetAPI_MakeOffsetShape>();
        TopoDS_Shape moved;
        BRepOffset_Error error = BRepOffset_NoError;
        try {
            occ::handle<Progress> progress = new Progress(cancel);
            mk->PerformByJoin(
                input,
                distance,
                1e-7,
                BRepOffset_Skin,
                Standard_False,
                Standard_False,
                GeomAbs_Intersection,
                Standard_False,
                progress->Start()
            );
            stopIfCancelled(cancel);
            if (mk->IsDone()) {
                moved = mk->Shape();
            }
            else {
                error = mk->MakeOffset().Error();
            }
        }
        catch (const Cancelled&) {
            throw;
        }
        catch (const Standard_Failure&) {
            moved = TopoDS_Shape();
            error = BRepOffset_UnknownError;
        }
        std::ostringstream w;
        w << std::abs(distance);
        if (moved.IsNull() || !TopExp_Explorer(moved, TopAbs_FACE).More()) {
            // the kernel said its curve was too tight whatever OCCT said, but
            // a face that comes to a point curves ever tighter towards it, and
            // there no distance offsets
            said(error != BRepOffset_BadNormalsOnGeometry && pastTightest(shell, distance)
                     ? words("occt-surfaces-distance-mm-is-more-than-the", w.str())
                     : offsetRefused(error, distance));
        }
        if (!offsetsLand(input, *mk, distance) || !BRepCheck_Analyzer(moved).IsValid()) {
            said(pastTightest(shell, distance)
                     ? words("occt-surfaces-distance-mm-is-more-than-the", w.str())
                     : words("occt-surfaces-at-distance-mm-the-offsets-of", w.str()));
        }
        out.push_back(moved);
        offsets.push_back(std::move(mk));
        copies.push_back(std::move(copy));
        copied.push_back(shell);
        splits.push_back(split);
    }
    const TopoDS_Compound result = compoundOf(out);
    const Maps res(result);
    Runs runs;
    // each body's faces as they are (a copy at 0), or their offsets: a
    // shell holds (a copy of) the body's own faces, so its offset's
    // history is the body's
    for (size_t b = 0; b < owners.size(); ++b) {
        sameIn(owners[b], static_cast<uint32_t>(b), res, runs);
        const Maps in(owners[b]);
        for (size_t o = 0; o < offsets.size(); ++o) {
            const auto& mk = offsets[o];
            const auto& copy = copies[o];
            const Maps within(copied[o]);
            for (int k = 0; k < 3; ++k) {
                for (int i = 1; i <= in.of[k].Extent(); ++i) {
                    const TopoDS_Shape& x = in.of[k](i);
                    if (within.of[k].FindIndex(x) <= 0) {
                        continue;
                    }
                    for (const TopoDS_Shape& c : copy->Modified(x)) {
                        for (const TopoDS_Shape& piece : through(splits[o], c)) {
                            for (const TopoDS_Shape& m : mk->Modified(piece)) {
                                runs.to(res, static_cast<uint32_t>(b), k, i, Modified, m);
                            }
                            for (const TopoDS_Shape& g : mk->Generated(piece)) {
                                runs.to(res, static_cast<uint32_t>(b), k, i, Generated, g);
                            }
                        }
                    }
                }
            }
        }
    }
    return made(result, runs);
}

// Delete Face's delete (the kernel's surfacegeom.delete): what is left of
// the shape without `faces`, open, a shell a connected set. Input 0 is
// `shape`.
Made delete_faces(const Shape& shape, rust::Slice<const uint32_t> faces)
{
    const std::vector<TopoDS_Shape> removed = picked(shape.shape, faces);
    const std::vector<TopoDS_Shape> rest = remainingOf(shape.shape, removed);
    if (rest.empty()) {
        said(words("occt-surfaces-nothing-would-be-left-keep-at"));
    }
    const TopoDS_Shape out = oneOrCompound(shellsOf(rest));
    Runs runs;
    sameIn(shape.shape, 0, Maps(out), runs);
    return made(out, runs);
}

namespace {

// The shapes an ancestor map lists for `s`, each once: it lists a face
// twice for its seam, an edge once for each face it bounds.
ShapeMap distinctAt(const AncestorMap& map, const TopoDS_Shape& s)
{
    ShapeMap out;
    if (const NCollection_List<TopoDS_Shape>* found = map.Seek(s)) {
        for (const TopoDS_Shape& x : *found) {
            out.Add(x);
        }
    }
    return out;
}

// How often faces use an edge: once at a surface's open edge, twice where
// two faces meet or at a seam.
int usesOf(const AncestorMap& facesOfEdge, const TopoDS_Shape& edge)
{
    const NCollection_List<TopoDS_Shape>* found = facesOfEdge.Seek(edge);
    return found ? found->Extent() : 0;
}

// An edge a cut leaves in a surface: used by one face once, not degenerate.
bool openEdge(const AncestorMap& facesOfEdge, const TopoDS_Shape& edge)
{
    return !BRep_Tool::Degenerated(TopoDS::Edge(edge)) && usesOf(facesOfEdge, edge) == 1;
}

// The edge a cut split into `b` and `a`, whole again: one edge along the
// curve both are pieces of, from b's far end to a's, across the gap the cut
// left between b's end `cutB` and a's `cutA`. Null where they are not
// pieces of one curve. OCCT splits an edge into empty copies of it with
// narrower ranges, so the pieces share its curve and their parameters on
// it; this is an empty copy of b given the whole range, which keeps b's
// curve on every face b is on (`faces`), a seam's on both its sides. A Move
// since gives each piece a copy of the curve of its own, the whole curve
// moved: then a is matched to b's by where it lies on it.
TopoDS_Edge acrossGap(const TopoDS_Edge& b, const TopoDS_Vertex& cutB, const TopoDS_Edge& a, const TopoDS_Vertex& cutA,
                      const ShapeMap& faces)
{
    TopLoc_Location atB, atA;
    double b0 = 0.0, b1 = 0.0, a0 = 0.0, a1 = 0.0;
    const occ::handle<Geom_Curve> curve = BRep_Tool::Curve(b, atB, b0, b1);
    const occ::handle<Geom_Curve> other = BRep_Tool::Curve(a, atA, a0, a1);
    if (curve.IsNull() || other.IsNull()) {
        return {};
    }
    const bool periodic = curve->IsPeriodic();
    const double period = periodic ? curve->Period() : 0.0;
    const double eps = Precision::PConfusion();
    if (!b.IsSame(a) && (curve != other || !atB.IsEqual(atA))) {
        // a's ends and middle on b's curve, in the same direction along it
        const occ::handle<Geom_Curve> mine = BRep_Tool::Curve(b, b0, b1);
        const occ::handle<Geom_Curve> theirs = BRep_Tool::Curve(a, a0, a1);
        const double tol = std::max(BRep_Tool::Tolerance(b), BRep_Tool::Tolerance(a)) + Precision::Confusion();
        double on[3] = {0.0, 0.0, 0.0};
        const double at[3] = {a0, 0.5 * (a0 + a1), a1};
        for (int k = 0; k < 3; ++k) {
            GeomAPI_ProjectPointOnCurve onMine(theirs->Value(at[k]), mine);
            if (onMine.NbPoints() == 0 || onMine.LowerDistance() > tol) {
                return {};
            }
            on[k] = onMine.LowerDistanceParameter();
        }
        if (periodic) {
            const auto past = [&](double from, double x) {
                return from + std::fmod(std::fmod(x - from, period) + period, period);
            };
            on[1] = past(on[0], on[1]);
            on[2] = past(on[0], on[2]);
        }
        if (!(on[0] < on[1] && on[1] < on[2])) {
            return {};
        }
        a0 = on[0];
        a1 = on[2];
    }
    TopoDS_Vertex bFirst, bLast, aFirst, aLast;
    TopExp::Vertices(TopoDS::Edge(b.Oriented(TopAbs_FORWARD)), bFirst, bLast);
    TopExp::Vertices(TopoDS::Edge(a.Oriented(TopAbs_FORWARD)), aFirst, aLast);
    double from = 0.0;
    double to = 0.0;
    TopoDS_Vertex start, end;
    if (b.IsSame(a)) {
        // a closed outline the cut bit into once: its whole curve again
        if (!periodic) {
            return {};
        }
        from = b0;
        to = b0 + period;
        start = bFirst;
        end = bFirst;
    } else if (bLast.IsSame(cutB) && aFirst.IsSame(cutA)) {
        // b runs with the curve into the gap, a on out of it
        if (periodic) {
            const double turns = std::ceil((b1 - eps - a0) / period);
            a0 += turns * period;
            a1 += turns * period;
        }
        if (a0 < b1 - eps) {
            return {};
        }
        from = b0;
        to = a1;
        start = bFirst;
        end = aLast;
    } else if (bFirst.IsSame(cutB) && aLast.IsSame(cutA)) {
        // both run against the curve: a comes before b along it
        if (periodic) {
            const double turns = std::floor((b0 + eps - a1) / period);
            a0 += turns * period;
            a1 += turns * period;
        }
        if (a1 > b0 + eps) {
            return {};
        }
        from = a0;
        to = b1;
        start = aFirst;
        end = bLast;
    } else {
        return {};
    }
    if (periodic ? to - from > period + eps
                 : from < curve->FirstParameter() - eps || to > curve->LastParameter() + eps) {
        return {};
    }
    // and b's curve on each face runs as far: b's own, never trimmed to it
    for (int i = 1; i <= faces.Extent(); ++i) {
        for (const TopAbs_Orientation way : {TopAbs_FORWARD, TopAbs_REVERSED}) {
            double f = 0.0, l = 0.0;
            const occ::handle<Geom2d_Curve> flat = BRep_Tool::CurveOnSurface(TopoDS::Edge(b.Oriented(way)), TopoDS::Face(faces(i)), f, l);
            if (flat.IsNull()
                || (!flat->IsPeriodic() && (from < flat->FirstParameter() - eps || to > flat->LastParameter() + eps))) {
                return {};
            }
        }
    }
    BRep_Builder builder;
    TopoDS_Edge edge = TopoDS::Edge(b.Oriented(TopAbs_FORWARD).EmptyCopied());
    builder.Range(edge, from, to);
    builder.Add(edge, start.Oriented(TopAbs_FORWARD));
    builder.Add(edge, end.Oriented(TopAbs_REVERSED));
    return edge;
}

// The corner a cut took off between `b`, ending at `cutB`, and `a`,
// starting at `cutA`: each run on along its own curve to where the two
// meet, ahead of b's end and behind a's start, as `newB` and `newA` (null
// where one meets the other at its own end already). Only a line, circle
// or ellipse runs on; false where the curves never meet ahead of both, or
// meet off the face's surface.
bool cornerAcross(const TopoDS_Edge& b, const TopoDS_Vertex& cutB, const TopoDS_Edge& a, const TopoDS_Vertex& cutA,
                  const TopoDS_Face& face, TopoDS_Edge& newB, TopoDS_Edge& newA)
{
    const auto basis = [](occ::handle<Geom_Curve> c) {
        while (const occ::handle<Geom_TrimmedCurve> t = occ::down_cast<Geom_TrimmedCurve>(c)) {
            c = t->BasisCurve();
        }
        return c;
    };
    const auto runsOn = [](const occ::handle<Geom_Curve>& c) {
        return !c.IsNull() && (!occ::down_cast<Geom_Line>(c).IsNull() || !occ::down_cast<Geom_Conic>(c).IsNull());
    };
    double b0 = 0.0, b1 = 0.0, a0 = 0.0, a1 = 0.0;
    const occ::handle<Geom_Curve> cb = basis(BRep_Tool::Curve(b, b0, b1));
    const occ::handle<Geom_Curve> ca = basis(BRep_Tool::Curve(a, a0, a1));
    if (!runsOn(cb) || !runsOn(ca)) {
        return false;
    }
    TopoDS_Vertex bFirst, bLast, aFirst, aLast;
    TopExp::Vertices(TopoDS::Edge(b.Oriented(TopAbs_FORWARD)), bFirst, bLast);
    TopExp::Vertices(TopoDS::Edge(a.Oriented(TopAbs_FORWARD)), aFirst, aLast);
    // b runs into the cut with its parameter rising, or falling; a comes out of it
    const bool bRises = bLast.IsSame(cutB);
    const bool aRises = aFirst.IsSame(cutA);
    if ((!bRises && !bFirst.IsSame(cutB)) || (!aRises && !aLast.IsSame(cutA))) {
        return false;
    }
    const double tol = std::max(BRep_Tool::Tolerance(b), BRep_Tool::Tolerance(a)) + Precision::Confusion();
    const double eps = Precision::PConfusion();
    const auto ahead = [&](const occ::handle<Geom_Curve>& c, double gap) {
        return c->IsPeriodic() ? std::fmod(std::fmod(gap, c->Period()) + c->Period(), c->Period()) : gap;
    };
    double tb = 0.0, ta = 0.0, best = Precision::Infinite();
    try {
        GeomAPI_ExtremaCurveCurve meet(cb, ca);
        if (meet.Extrema().IsParallel()) {
            return false;
        }
        for (int i = 1; i <= meet.NbExtrema(); ++i) {
            if (meet.Distance(i) > tol) {
                continue;
            }
            double u = 0.0, v = 0.0;
            meet.Parameters(i, u, v);
            const double gb = ahead(cb, bRises ? u - b1 : b0 - u);
            const double ga = ahead(ca, aRises ? a0 - v : v - a1);
            if (gb < -eps || ga < -eps) {
                continue;
            }
            // b and a each still less than their whole curve
            if ((cb->IsPeriodic() && b1 - b0 + gb > cb->Period() - eps) || (ca->IsPeriodic() && a1 - a0 + ga > ca->Period() - eps)) {
                continue;
            }
            const gp_Pnt q = cb->Value(u);
            const double far = q.Distance(BRep_Tool::Pnt(cutB)) + q.Distance(BRep_Tool::Pnt(cutA));
            if (far < best) {
                best = far;
                tb = bRises ? b1 + gb : b0 - gb;
                ta = aRises ? a0 - ga : a1 + ga;
            }
        }
    } catch (const Standard_Failure&) {
        return false;
    }
    if (Precision::IsInfinite(best)) {
        return false;
    }
    const gp_Pnt q = cb->Value(tb);
    TopLoc_Location at;
    const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(face, at);
    GeomAPI_ProjectPointOnSurf onSurface(q.Transformed(at.Transformation().Inverted()), surface);
    if (!onSurface.IsDone() || onSurface.NbPoints() == 0 || onSurface.LowerDistance() > tol) {
        return false;
    }
    const bool bStays = std::abs(bRises ? tb - b1 : b0 - tb) < eps;
    const bool aStays = std::abs(aRises ? a0 - ta : ta - a1) < eps;
    if (bStays && aStays) {
        return false;
    }
    TopoDS_Vertex corner;
    if (bStays) {
        corner = cutB;
    } else if (aStays) {
        corner = cutA;
    } else {
        BRep_Builder().MakeVertex(corner, q, tol);
    }
    // the piece run on to the corner: along the same curve the same way, so
    // used as the piece was
    const auto runOn = [&](const occ::handle<Geom_Curve>& c, const TopoDS_Vertex& kept, double fromKept, double toCorner) {
        BRepBuilderAPI_MakeEdge make = fromKept < toCorner ? BRepBuilderAPI_MakeEdge(c, kept, corner, fromKept, toCorner)
                                                           : BRepBuilderAPI_MakeEdge(c, corner, kept, toCorner, fromKept);
        if (!make.IsDone()) {
            return TopoDS_Edge();
        }
        TopoDS_Edge edge = make.Edge();
        ShapeFix_Edge fix;
        fix.FixAddPCurve(edge, face, false, tol);
        double first = 0.0, last = 0.0;
        if (BRep_Tool::CurveOnSurface(edge, face, first, last).IsNull()) {
            return TopoDS_Edge();
        }
        fix.FixSameParameter(edge);
        return edge;
    };
    newB = bStays ? TopoDS_Edge() : runOn(cb, bRises ? bFirst : bLast, bRises ? b0 : b1, tb);
    newA = aStays ? TopoDS_Edge() : runOn(ca, aRises ? aLast : aFirst, aRises ? a1 : a0, ta);
    return (bStays || !newB.IsNull()) && (aStays || !newA.IsNull());
}

using Joins = std::vector<std::pair<TopoDS_Shape, TopoDS_Edge>>;

const TopoDS_Edge* joinFor(const Joins& joins, const TopoDS_Shape& edge)
{
    for (const auto& [piece, whole] : joins) {
        if (piece.IsSame(edge)) {
            return &whole;
        }
    }
    return nullptr;
}

// `face` built anew, never changed (the body before the repair shares it):
// without the wires of `gone` and the edges of `cut`, each piece `joins`
// names replaced by its whole edge, used as the piece was.
TopoDS_Shape rebuilt(const TopoDS_Shape& face, const ShapeMap& gone, const ShapeMap& cut, const Joins& joins)
{
    BRep_Builder builder;
    const TopoDS_Shape forward = face.Oriented(TopAbs_FORWARD);
    TopoDS_Shape fresh = forward.EmptyCopied();
    for (TopoDS_Iterator w(forward); w.More(); w.Next()) {
        const TopoDS_Shape& wire = w.Value();
        if (gone.Contains(wire)) {
            continue;
        }
        bool touched = false;
        for (TopoDS_Iterator e(wire); e.More() && !touched; e.Next()) {
            touched = cut.Contains(e.Value()) || joinFor(joins, e.Value()) != nullptr;
        }
        if (!touched) {
            builder.Add(fresh, wire);
            continue;
        }
        TopoDS_Wire again;
        builder.MakeWire(again);
        std::vector<TopoDS_Shape> placed;
        for (TopoDS_Iterator e(wire); e.More(); e.Next()) {
            const TopoDS_Shape& edge = e.Value();
            if (cut.Contains(edge)) {
                continue;
            }
            TopoDS_Shape use = edge;
            if (const TopoDS_Edge* whole = joinFor(joins, edge)) {
                use = whole->Oriented(edge.Orientation());
            }
            // both pieces become one edge, used once each way (a seam both ways)
            if (std::any_of(placed.begin(), placed.end(), [&](const TopoDS_Shape& p) { return p.IsEqual(use); })) {
                continue;
            }
            placed.push_back(use);
            builder.Add(again, use);
        }
        again.Closed(BRep_Tool::IsClosed(again));
        builder.Add(fresh, again);
    }
    fresh.Orientation(face.Orientation());
    return fresh;
}

using Changed = std::function<void(const TopoDS_Shape&, const TopoDS_Shape&)>;

// Where a face's surface ends, in its parameters.
struct Bounds {
    double u0 = 0.0, u1 = 0.0, v0 = 0.0, v1 = 0.0;
    bool endless() const
    {
        return Precision::IsInfinite(u0) || Precision::IsInfinite(u1) || Precision::IsInfinite(v0) || Precision::IsInfinite(v1);
    }
};

// The surface of `face` as far as it goes: a periodic way half a period
// either side of the face's middle, so it ends opposite the face.
Bounds boundsOf(const TopoDS_Face& face)
{
    const occ::handle<Geom_Surface> s = BRep_Tool::Surface(face);
    Bounds b;
    s->Bounds(b.u0, b.u1, b.v0, b.v1);
    double fu0 = 0.0, fu1 = 0.0, fv0 = 0.0, fv1 = 0.0;
    BRepTools::UVBounds(face, fu0, fu1, fv0, fv1);
    if (s->IsUPeriodic()) {
        b.u0 = (fu0 + fu1 - s->UPeriod()) / 2;
        b.u1 = b.u0 + s->UPeriod();
    }
    if (s->IsVPeriodic()) {
        b.v0 = (fv0 + fv1 - s->VPeriod()) / 2;
        b.v1 = b.v0 + s->VPeriod();
    }
    return b;
}

// The curve on `face` of `edge`, as the face runs round it: its point at its
// start or its end, and the way it runs there.
bool runOnFace(const TopoDS_Edge& edge, const TopoDS_Face& face, bool atEnd, gp_Pnt2d& p, gp_Vec2d& way)
{
    double f = 0.0, l = 0.0;
    const occ::handle<Geom2d_Curve> c = BRep_Tool::CurveOnSurface(edge, face, f, l);
    if (c.IsNull()) {
        return false;
    }
    const bool backwards = edge.Orientation() == TopAbs_REVERSED;
    const bool last = atEnd != backwards;
    const double t = last ? l : f;
    c->D1(t, p, way);
    if (way.Magnitude() < 1e-12) {
        // no tangent at its very end: the chord to a point just short of it
        const gp_Pnt2d q = c->Value(last ? l - (l - f) * 1e-4 : f + (l - f) * 1e-4);
        way = last ? gp_Vec2d(q, p) : gp_Vec2d(p, q);
    }
    if (way.Magnitude() < 1e-12) {
        return false;
    }
    if (backwards) {
        way.Reverse();
    }
    way.Normalize();
    return true;
}

// The curve on `face` of `edge` as the face runs round it, `n` + 1 points.
void sampleOnFace(const TopoDS_Edge& edge, const TopoDS_Face& face, int n, std::vector<gp_Pnt2d>& out)
{
    double f = 0.0, l = 0.0;
    const occ::handle<Geom2d_Curve> c = BRep_Tool::CurveOnSurface(edge, face, f, l);
    if (c.IsNull()) {
        return;
    }
    const bool backwards = edge.Orientation() == TopAbs_REVERSED;
    for (int i = 0; i <= n; ++i) {
        const double s = static_cast<double>(i) / n;
        out.push_back(c->Value(backwards ? l + (f - l) * s : f + (l - f) * s));
    }
}

// The area a loop of points in a face's parameters closes, positive
// anticlockwise.
double signedArea(const std::vector<gp_Pnt2d>& loop)
{
    double a = 0.0;
    for (size_t i = 0; i < loop.size(); ++i) {
        const gp_Pnt2d& p = loop[i];
        const gp_Pnt2d& q = loop[(i + 1) % loop.size()];
        a += p.X() * q.Y() - q.X() * p.Y();
    }
    return a / 2;
}

// How far from `p` along `way` (a unit vector) the bounds end; infinite
// where they do not.
double exitOf(const gp_Pnt2d& p, const gp_Vec2d& way, const Bounds& b)
{
    double t = Precision::Infinite();
    const auto side = [&](double x, double d, double lo, double hi) {
        if (d > 1e-12 && !Precision::IsInfinite(hi)) {
            t = std::min(t, std::max(0.0, (hi - x) / d));
        } else if (d < -1e-12 && !Precision::IsInfinite(lo)) {
            t = std::min(t, std::max(0.0, (lo - x) / d));
        }
    };
    side(p.X(), way.X(), b.u0, b.u1);
    side(p.Y(), way.Y(), b.v0, b.v1);
    return t;
}

// The corners of the bounds passed going round their rim from `from` to
// `to` (both on it), up (anticlockwise) or down, in the order passed.
std::vector<gp_Pnt2d> rimBetween(const Bounds& b, const gp_Pnt2d& from, const gp_Pnt2d& to, bool up)
{
    const double w = b.u1 - b.u0, h = b.v1 - b.v0, rim = 2 * (w + h);
    // how far round the rim from (u0, v0), anticlockwise, a point on it lies
    const auto along = [&](const gp_Pnt2d& p) {
        const double d[4] = {std::abs(p.Y() - b.v0), std::abs(p.X() - b.u1), std::abs(p.Y() - b.v1), std::abs(p.X() - b.u0)};
        switch (std::min_element(d, d + 4) - d) {
        case 0:
            return std::clamp(p.X() - b.u0, 0.0, w);
        case 1:
            return w + std::clamp(p.Y() - b.v0, 0.0, h);
        case 2:
            return w + h + std::clamp(b.u1 - p.X(), 0.0, w);
        default:
            return 2 * w + h + std::clamp(b.v1 - p.Y(), 0.0, h);
        }
    };
    const double s0 = along(from), s1 = along(to);
    const auto ahead = [&](double s) { return std::fmod(std::fmod(up ? s - s0 : s0 - s, rim) + rim, rim); };
    const double span = ahead(s1);
    const double at[4] = {0.0, w, w + h, 2 * w + h};
    const gp_Pnt2d corner[4] = {{b.u0, b.v0}, {b.u1, b.v0}, {b.u1, b.v1}, {b.u0, b.v1}};
    const double eps = 1e-9 * rim;
    std::vector<std::pair<double, gp_Pnt2d>> passed;
    for (int k = 0; k < 4; ++k) {
        const double g = ahead(at[k]);
        if (g > eps && g < span - eps) {
            passed.emplace_back(g, corner[k]);
        }
    }
    std::sort(passed.begin(), passed.end(), [](const auto& x, const auto& y) { return x.first < y.first; });
    std::vector<gp_Pnt2d> out;
    for (const auto& p : passed) {
        out.push_back(p.second);
    }
    return out;
}

// Whether the straight line from `from` to `to` crosses the line through
// the points `path`, past where it starts (where it leaves the path).
bool crossesPath(const std::vector<gp_Pnt2d>& path, const gp_Pnt2d& from, const gp_Pnt2d& to)
{
    const gp_Vec2d d(from, to);
    for (size_t i = 0; i + 1 < path.size(); ++i) {
        const gp_Vec2d e(path[i], path[i + 1]);
        const double cross = d.Crossed(e);
        if (std::abs(cross) < 1e-14) {
            continue;
        }
        const gp_Vec2d w(from, path[i]);
        const double t = w.Crossed(e) / cross;
        const double s = w.Crossed(d) / cross;
        if (t > 1e-6 && t <= 1.0 && s >= 0.0 && s <= 1.0) {
            return true;
        }
    }
    return false;
}

// A straight line in `face`'s parameters from `x` to `y`, an edge from `vx`
// to `vy` on the face; degenerate where they are one vertex (a side of the
// surface that is a point, as at a pole).
TopoDS_Edge lineOnFace(const TopoDS_Face& face, const gp_Pnt2d& x, const gp_Pnt2d& y, const TopoDS_Vertex& vx, const TopoDS_Vertex& vy)
{
    const double length = x.Distance(y);
    const occ::handle<Geom2d_Line> line = new Geom2d_Line(x, gp_Dir2d(gp_Vec2d(x, y)));
    BRep_Builder builder;
    TopoDS_Edge edge;
    builder.MakeEdge(edge);
    builder.UpdateEdge(edge, line, face, Precision::Confusion());
    builder.Add(edge, vx.Oriented(TopAbs_FORWARD));
    builder.Add(edge, vy.Oriented(TopAbs_REVERSED));
    builder.Range(edge, 0.0, length);
    const gp_Pnt2d middle((x.XY() + y.XY()) / 2);
    if (vx.IsSame(vy) && BRepAdaptor_Surface(face, Standard_False).Value(middle.X(), middle.Y()).Distance(BRep_Tool::Pnt(vx)) <= Precision::Confusion()) {
        builder.Degenerated(edge, Standard_True);
        return edge;
    }
    BRepLib::BuildCurve3d(edge, Precision::Confusion(), GeomAbs_C1, 14, 10000);
    return edge;
}

// Repair Surface where nothing either side of a cut carries on across it (a
// face trimmed all round, as an offset of a trimmed face is): the face
// carried on in its own surface across the run of picked edges round its
// outer wire that holds `pick`. The edge before the run and the edge after
// it each run on straight in the surface's parameters, the way they leave
// it, until they meet or reach where the surface ends, whose edge then
// closes the face between them. Every edge of the outer wire picked: the
// whole surface. Says why where it cannot.
TopoDS_Shape carriedOn(const TopoDS_Shape& shape, const TopoDS_Face& face, const TopoDS_Shape& pick, const ShapeMap& picks,
                       const AncestorMap& facesOfEdge, const Changed& changed)
{
    const TopoDS_Face forward = TopoDS::Face(face.Oriented(TopAbs_FORWARD));
    const TopoDS_Wire outer = BRepTools::OuterWire(forward);
    std::vector<TopoDS_Edge> ring;
    for (BRepTools_WireExplorer x(outer, forward); x.More(); x.Next()) {
        ring.push_back(x.Current());
    }
    const int n = static_cast<int>(ring.size());
    int at = -1;
    for (int i = 0; i < n && at < 0; ++i) {
        if (ring[static_cast<size_t>(i)].IsSame(pick)) {
            at = i;
        }
    }
    if (at < 0) {
        said(words("occt-surfaces-nothing-either-side-of-that-cut"));
    }
    const auto ringAt = [&](int i) -> const TopoDS_Edge& { return ring[static_cast<size_t>(((i % n) + n) % n)]; };
    const auto picked = [&](int i) { return picks.Contains(ringAt(i)) && openEdge(facesOfEdge, ringAt(i)); };
    // the run: the picks next to `pick` round the wire, either way
    int first = at, last = at;
    while (last - first + 1 < n && picked(first - 1)) {
        --first;
    }
    while (last - first + 1 < n && picked(last + 1)) {
        ++last;
    }
    const bool whole = last - first + 1 == n;
    const Bounds bounds = boundsOf(forward);
    std::vector<gp_Pnt2d> before;
    for (const TopoDS_Edge& e : ring) {
        sampleOnFace(e, forward, 32, before);
    }
    const double area = signedArea(before);
    const BRepAdaptor_Surface surface(forward, Standard_False);
    // the points the run is replaced by, from the end of the edge before it
    // to the start of the edge after it, both those ends included
    std::vector<gp_Pnt2d> chain;
    TopoDS_Vertex cutB, cutA;
    if (whole) {
        if (bounds.endless()) {
            said(words("occt-surfaces-its-surface-has-no-edge-to-fill-to"));
        }
    } else {
        const TopoDS_Edge& b = ringAt(first - 1);
        const TopoDS_Edge& a = ringAt(last + 1);
        cutB = TopExp::LastVertex(b, Standard_True);
        cutA = TopExp::FirstVertex(a, Standard_True);
        gp_Pnt2d pB, pA;
        gp_Vec2d dB, dA;
        if (!runOnFace(b, forward, true, pB, dB) || !runOnFace(a, forward, false, pA, dA)) {
            said(words("occt-surfaces-nothing-either-side-of-that-cut"));
        }
        dA.Reverse();
        // the outer wire without the run, from the edge after it round to
        // the edge before it
        std::vector<gp_Pnt2d> kept;
        for (int i = last + 1; i < first + n; ++i) {
            sampleOnFace(ringAt(i), forward, 32, kept);
        }
        const double outB = exitOf(pB, dB, bounds);
        const double outA = exitOf(pA, dA, bounds);
        // the two run on until they meet, short of where the surface ends
        const double cross = dB.Crossed(dA);
        bool met = false;
        if (std::abs(cross) > 1e-9) {
            const gp_Vec2d w(pB, pA);
            const double t = w.Crossed(dA) / cross;
            const double s = w.Crossed(dB) / cross;
            if (t > 1e-9 && s > 1e-9 && t <= outB + 1e-9 && s <= outA + 1e-9) {
                chain = {pB, pB.Translated(dB * t), pA};
                met = true;
            }
        }
        if (!met) {
            if (Precision::IsInfinite(outB) || Precision::IsInfinite(outA)) {
                said(words("occt-surfaces-its-surface-has-no-edge-to-fill-to"));
            }
            const gp_Pnt2d endB = pB.Translated(dB * outB);
            const gp_Pnt2d endA = pA.Translated(dA * outA);
            // round the surface's edge between them the way that adds to the
            // face: the other way round closes what is left of the surface
            for (bool up : {true, false}) {
                std::vector<gp_Pnt2d> c = {pB, endB};
                for (const gp_Pnt2d& p : rimBetween(bounds, endB, endA, up)) {
                    c.push_back(p);
                }
                c.push_back(endA);
                c.push_back(pA);
                std::vector<gp_Pnt2d> loop = kept;
                loop.insert(loop.end(), c.begin() + 1, c.end() - 1);
                const double grown = signedArea(loop);
                if (grown * area > 0 && std::abs(grown) > std::abs(area)) {
                    chain = c;
                    break;
                }
            }
            if (chain.empty()) {
                // nothing added: the run lies along where the surface ends
                const double w = bounds.u1 - bounds.u0, h = bounds.v1 - bounds.v0;
                const auto onRim = [&](const gp_Pnt2d& p) {
                    const double off = std::min({std::abs(p.X() - bounds.u0), std::abs(p.X() - bounds.u1), std::abs(p.Y() - bounds.v0),
                                                 std::abs(p.Y() - bounds.v1)});
                    return off <= 1e-7 * std::max({1.0, w, h});
                };
                std::vector<gp_Pnt2d> run;
                for (int i = first; i <= last; ++i) {
                    sampleOnFace(ringAt(i), forward, 8, run);
                }
                if (std::all_of(run.begin(), run.end(), onRim)) {
                    said(words("occt-surfaces-that-edge-is-the-edge-of-its-surface"));
                }
                said(words("occt-surfaces-running-its-sides-on-to-meet"));
            }
        }
        // carried on, the edges either side must stay off the face: else the
        // cut is a step, or a piece of a longer one, and the edges next to it
        // are the cut too
        if (crossesPath(kept, chain[0], chain[1]) || crossesPath(kept, chain[chain.size() - 1], chain[chain.size() - 2])) {
            said(words("occt-surfaces-carried-on-the-edges-either-side"));
        }
    }
    // points that are one in the surface's parameters made one
    const double tiny = 1e-9 * std::max(1.0, std::abs(area));
    std::vector<gp_Pnt2d> points;
    for (const gp_Pnt2d& p : chain) {
        if (points.empty() || points.back().Distance(p) > tiny) {
            points.push_back(p);
        }
    }
    // a vertex each, one where two are one point on the surface (a pole)
    std::vector<TopoDS_Vertex> vertices;
    for (size_t i = 0; i < points.size(); ++i) {
        if (i == 0) {
            vertices.push_back(cutB);
            continue;
        }
        if (i + 1 == points.size()) {
            vertices.push_back(cutA);
            continue;
        }
        const gp_Pnt q = surface.Value(points[i].X(), points[i].Y());
        if (!vertices.empty() && BRep_Tool::Pnt(vertices.back()).Distance(q) <= Precision::Confusion()) {
            vertices.push_back(vertices.back());
            continue;
        }
        TopoDS_Vertex v;
        BRep_Builder().MakeVertex(v, q, Precision::Confusion());
        vertices.push_back(v);
    }
    std::vector<TopoDS_Edge> made;
    for (size_t i = 0; i + 1 < points.size(); ++i) {
        made.push_back(lineOnFace(forward, points[i], points[i + 1], vertices[i], vertices[i + 1]));
    }
    // the face anew, never changed (the body before the repair shares it)
    BRep_Builder builder;
    TopoDS_Shape fresh = forward.EmptyCopied();
    TopoDS_Wire again;
    if (whole) {
        // the surface's own face: its seam and its poles as OCCT makes them
        BRepBuilderAPI_MakeFace natural(BRep_Tool::Surface(forward), bounds.u0, bounds.u1, bounds.v0, bounds.v1, Precision::Confusion());
        if (!natural.IsDone()) {
            said(words("occt-surfaces-the-surface-does-not-build-again"));
        }
        again = BRepTools::OuterWire(natural.Face());
    } else {
        builder.MakeWire(again);
        for (int i = last + 1; i < first + n; ++i) {
            builder.Add(again, ringAt(i));
        }
        for (const TopoDS_Edge& e : made) {
            builder.Add(again, e);
        }
        again.Closed(Standard_True);
    }
    builder.Add(fresh, again);
    for (TopoDS_Iterator w(forward); w.More(); w.Next()) {
        if (!w.Value().IsSame(outer)) {
            builder.Add(fresh, w.Value());
        }
    }
    fresh.Orientation(face.Orientation());
    if (areaOf(fresh) <= areaOf(face) + Precision::Confusion()) {
        said(words("occt-surfaces-running-its-sides-on-to-meet"));
    }
    std::vector<TopoDS_Shape> out;
    for (const TopoDS_Shape& f : facesOf(shape)) {
        if (f.IsSame(face)) {
            out.push_back(fresh);
            changed(f, fresh);
        } else {
            out.push_back(f);
        }
    }
    return oneOrCompound(shellsOf(out));
}

// The cut the edge `pick` of `shape` bounds, put back; `changed` hears of
// each face and edge it replaced and with what. Where nothing either side
// of it carries on across it, the face is carried on across the run of
// `picks` round it (`carriedOn`).
TopoDS_Shape repaired(const TopoDS_Shape& shape, const TopoDS_Shape& pick, const ShapeMap& picks, const Changed& changed)
{
    AncestorMap facesOfEdge;
    TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, facesOfEdge);
    if (!openEdge(facesOfEdge, pick)) {
        said(words("occt-surfaces-that-edge-lies-between-two-faces"));
    }
    const TopoDS_Face face = TopoDS::Face(distinctAt(facesOfEdge, pick)(1));
    TopoDS_Shape wire;
    for (TopExp_Explorer w(face, TopAbs_WIRE); w.More() && wire.IsNull(); w.Next()) {
        for (TopExp_Explorer e(w.Current(), TopAbs_EDGE); e.More(); e.Next()) {
            if (e.Current().IsSame(pick)) {
                wire = w.Current();
                break;
            }
        }
    }
    if (wire.IsNull()) {
        said(words("occt-surfaces-an-edge-it-was-given-is"));
    }
    ShapeMap gone;
    ShapeMap cut;
    Joins joins;
    ShapeMap faces;
    bool cornered = false;
    if (!wire.IsSame(BRepTools::OuterWire(face))) {
        // a hole inside the face: its wire goes whole
        for (TopExp_Explorer e(wire, TopAbs_EDGE); e.More(); e.Next()) {
            if (!openEdge(facesOfEdge, e.Current())) {
                said(words("occt-surfaces-that-hole-runs-along-another-face"));
            }
        }
        gone.Add(wire);
        faces.Add(face);
    } else {
        // the run of the cut's edges round the outer wire, the fewest that
        // have pieces of one curve either side of them
        std::vector<TopoDS_Edge> ring;
        for (BRepTools_WireExplorer x(TopoDS::Wire(wire), face); x.More(); x.Next()) {
            ring.push_back(x.Current());
        }
        const int n = static_cast<int>(ring.size());
        int at = -1;
        for (int i = 0; i < n && at < 0; ++i) {
            if (ring[static_cast<size_t>(i)].IsSame(pick)) {
                at = i;
            }
        }
        if (at < 0) {
            said(words("occt-surfaces-an-edge-it-was-given-is"));
        }
        const auto ringAt = [&](int i) -> const TopoDS_Edge& {
            return ring[static_cast<size_t>(((i % n) + n) % n)];
        };
        TopoDS_Edge b, a, whole, newB, newA;
        TopoDS_Vertex cutB, cutA;
        bool corner = false;
        // pieces of one edge round any run first, then a corner: a notch with
        // a step in it has corners inside it that would fill it in part
        for (int pass = 0; pass < 2 && whole.IsNull() && !corner; ++pass) {
            for (int len = 1; len < n && whole.IsNull() && !corner; ++len) {
                for (int s = at - len + 1; s <= at && whole.IsNull() && !corner; ++s) {
                    bool open = true;
                    for (int k = 0; k < len && open; ++k) {
                        open = openEdge(facesOfEdge, ringAt(s + k));
                    }
                    if (!open) {
                        continue;
                    }
                    b = ringAt(s - 1);
                    a = ringAt(s + len);
                    if (b.IsSame(a)) {
                        TopExp::Vertices(TopoDS::Edge(b.Oriented(TopAbs_FORWARD)), cutB, cutA);
                    } else if (!TopExp::CommonVertex(b, ringAt(s), cutB) || !TopExp::CommonVertex(a, ringAt(s + len - 1), cutA)) {
                        continue;
                    }
                    if (pass == 0) {
                        whole = acrossGap(b, cutB, a, cutA, distinctAt(facesOfEdge, b));
                    } else if (!b.IsSame(a) && openEdge(facesOfEdge, b) && openEdge(facesOfEdge, a)) {
                        // a corner the cut took off, its two sides run on to meet again
                        corner = cornerAcross(b, cutB, a, cutA, face, newB, newA);
                    }
                }
            }
        }
        if (whole.IsNull() && !corner) {
            return carriedOn(shape, face, pick, picks, facesOfEdge, changed);
        }
        if (usesOf(facesOfEdge, b) != usesOf(facesOfEdge, a)) {
            said(words("occt-surfaces-the-faces-do-not-join-up"));
        }
        // every edge the cut left, round every face it ran through: from
        // b's end to a's along edges a cut leaves, nothing else meeting them
        AncestorMap edgesOfVertex;
        TopExp::MapShapesAndAncestors(shape, TopAbs_VERTEX, TopAbs_EDGE, edgesOfVertex);
        const auto others = [&](const TopoDS_Shape& vertex, const TopoDS_Shape& but) {
            ShapeMap out;
            const ShapeMap all = distinctAt(edgesOfVertex, vertex);
            for (int i = 1; i <= all.Extent(); ++i) {
                if (!all(i).IsSame(but) && !all(i).IsSame(b) && !all(i).IsSame(a)) {
                    out.Add(all(i));
                }
            }
            return out;
        };
        const char* tangled = "occt-surfaces-that-cut-runs-into-other-edges";
        const ShapeMap leaving = others(cutB, TopoDS_Shape());
        if (leaving.IsEmpty()) {
            said(words(tangled));
        }
        for (int i = 1; i <= leaving.Extent(); ++i) {
            TopoDS_Shape edge = leaving(i);
            TopoDS_Vertex from = cutB;
            for (;;) {
                if (!openEdge(facesOfEdge, edge) || cut.Contains(edge)) {
                    said(words(tangled));
                }
                cut.Add(edge);
                TopoDS_Vertex v1, v2;
                TopExp::Vertices(TopoDS::Edge(edge), v1, v2);
                if (v1.IsSame(v2)) {
                    said(words(tangled));
                }
                const TopoDS_Vertex to = v1.IsSame(from) ? v2 : v1;
                if (to.IsSame(cutA)) {
                    break;
                }
                const ShapeMap next = others(to, edge);
                if (next.Extent() != 1) {
                    said(words(tangled));
                }
                edge = next(1);
                from = to;
            }
        }
        const ShapeMap arriving = others(cutA, TopoDS_Shape());
        for (int i = 1; i <= arriving.Extent(); ++i) {
            if (!cut.Contains(arriving(i))) {
                said(words(tangled));
            }
        }
        for (int i = 1; i <= cut.Extent(); ++i) {
            const ShapeMap on = distinctAt(facesOfEdge, cut(i));
            for (int j = 1; j <= on.Extent(); ++j) {
                faces.Add(on(j));
            }
        }
        const ShapeMap on = distinctAt(facesOfEdge, b);
        for (int j = 1; j <= on.Extent(); ++j) {
            faces.Add(on(j));
        }
        cornered = corner;
        if (corner) {
            if (!newB.IsNull()) {
                joins.emplace_back(b, newB);
            }
            if (!newA.IsNull()) {
                joins.emplace_back(a, newA);
            }
        } else {
            joins.emplace_back(b, whole);
            if (!a.IsSame(b)) {
                joins.emplace_back(a, whole);
            }
        }
    }
    std::vector<TopoDS_Shape> out;
    for (const TopoDS_Shape& f : facesOf(shape)) {
        if (!faces.Contains(f)) {
            out.push_back(f);
            continue;
        }
        const TopoDS_Shape fresh = rebuilt(f, gone, cut, joins);
        if (cornered && areaOf(fresh) <= areaOf(f) + Precision::Confusion()) {
            said(words("occt-surfaces-running-its-sides-on-to-meet"));
        }
        out.push_back(fresh);
        changed(f, fresh);
    }
    const TopoDS_Shape result = oneOrCompound(shellsOf(out));
    if (!joins.empty()) {
        // each new edge used as often as the piece it replaces was: else
        // faces that met along it would now only touch there
        AncestorMap after;
        TopExp::MapShapesAndAncestors(result, TopAbs_EDGE, TopAbs_FACE, after);
        for (const auto& [piece, edge] : joins) {
            if (usesOf(after, edge) != usesOf(facesOfEdge, piece)) {
                said(words("occt-surfaces-the-faces-do-not-join-up"));
            }
        }
        for (const auto& [piece, edge] : joins) {
            changed(piece, edge);
        }
    }
    return result;
}

}  // namespace

// Repair Surface (a delete of a cut's edges):
// each cut an edge of `edges` (1-based) bounds put back, its faces as their
// surfaces were before it. A hole inside a face, a wire not its outer one,
// goes whole. A notch, or a hole across where faces meet, bit into an edge
// it split in two: its edges round the face, between two pieces of one
// curve, go, and the pieces are one edge again across the gap, every face
// the cut ran through given it (a seam's two faces, a tube's seam on both
// its sides). A cut's edges bound one face each (a surface's: a solid's
// edges each bound two). Faces are built anew, never changed: the body
// before the repair shares them. Input 0 is `shape`.
Made remove_holes(const Shape& shape, rust::Slice<const uint32_t> edges)
{
    ShapeMap allEdges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, allEdges);
    std::vector<TopoDS_Shape> picks;
    ShapeMap pickSet;
    for (uint32_t i : edges) {
        if (i < 1 || static_cast<int>(i) > allEdges.Extent()) {
            said(words("occt-surfaces-an-edge-it-was-given-is"));
        }
        picks.push_back(allEdges(static_cast<int>(i)));
        pickSet.Add(allEdges(static_cast<int>(i)));
    }
    // what each of the input's faces and edges that a repair replaced is now
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> became;
    const Changed changed = [&](const TopoDS_Shape& old, const TopoDS_Shape& fresh) {
        bool again = false;
        for (auto& [first, now] : became) {
            if (now.IsSame(old)) {
                now = fresh;
                again = true;
            }
        }
        if (!again) {
            became.emplace_back(old, fresh);
        }
    };
    TopoDS_Shape out = shape.shape;
    for (const TopoDS_Shape& pick : picks) {
        ShapeMap present;
        TopExp::MapShapes(out, TopAbs_EDGE, present);
        // another pick's cut, put back already
        if (!present.Contains(pick)) {
            continue;
        }
        out = repaired(out, pick, pickSet, changed);
    }
    if (!valid(out)) {
        said(words("occt-surfaces-the-surface-does-not-build-again"));
    }
    const Maps in(shape.shape);
    const Maps result(out);
    Runs runs;
    sameIn(shape.shape, 0, result, runs);
    ShapeMap followed[3];
    for (const auto& [old, fresh] : became) {
        const int k = kindIndex(old.ShapeType());
        if (k < 0) {
            continue;
        }
        const int i = in.of[k].FindIndex(old);
        if (i > 0 && result.of[k].FindIndex(fresh) > 0) {
            runs.to(result, 0, k, i, Modified, fresh);
            followed[k].Add(old);
        }
    }
    // the cut's edges and the vertices it left: gone
    for (int k = 0; k < 2; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            if (result.of[k].FindIndex(s) <= 0 && !followed[k].Contains(s)) {
                runs.gone(0, k, i);
            }
        }
    }
    return made(out, runs);
}

// Delete Face's patch (surfacegeom.patch): the faces round the gap grown
// to close it, OCCT's defeaturing as FreeCAD's makeElementDefeaturing runs
// it; a closed surface filled first and given back as its shells. Input 0
// is `shape`.
Made patch_faces(const Shape& shape, rust::Slice<const uint32_t> faces, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    const std::vector<TopoDS_Shape> removed = picked(shape.shape, faces);
    TopoDS_Shape solid = shape.shape;
    const bool surface = !TopExp_Explorer(shape.shape, TopAbs_SOLID).More();
    if (surface) {
        std::vector<TopoDS_Shape> closed;
        int shells = 0;
        for (TopExp_Explorer x(shape.shape, TopAbs_SHELL); x.More(); x.Next()) {
            ++shells;
            if (BRep_Tool::IsClosed(x.Current())) {
                closed.push_back(x.Current());
            }
        }
        if (closed.empty() || static_cast<int>(closed.size()) != shells) {
            said(words("occt-surfaces-delete-and-patch-grows-the-faces"));
        }
        std::vector<TopoDS_Shape> solids;
        for (const TopoDS_Shape& s : closed) {
            solids.push_back(solidOf(s));
        }
        solid = oneOrCompound(solids);
    }
    TopoDS_Shape out;
    std::unique_ptr<BRepAlgoAPI_Defeaturing> defeat;
    try {
        defeat = std::make_unique<BRepAlgoAPI_Defeaturing>();
        defeat->SetRunParallel(Standard_True);
        defeat->SetToFillHistory(Standard_True);
        defeat->SetShape(solid);
        for (const TopoDS_Shape& f : removed) {
            defeat->AddFaceToRemove(f);
        }
        occ::handle<Progress> progress = new Progress(cancel);
        defeat->Build(progress->Start());
        stopIfCancelled(cancel);
        if (defeat->IsDone()) {
            out = defeat->Shape();
        }
    }
    catch (const Cancelled&) {
        throw;
    }
    catch (const Standard_Failure&) {
        out = TopoDS_Shape();
    }
    if (out.IsNull() || !valid(out) || stillThere(facesOf(out), removed)) {
        said(words("occt-surfaces-the-faces-round-it-cannot-grow"));
    }
    std::vector<TopoDS_Shape> parts;
    for (TopExp_Explorer x(out, surface ? TopAbs_SHELL : TopAbs_SOLID); x.More(); x.Next()) {
        parts.push_back(x.Current());
    }
    const TopoDS_Shape result = parts.empty() ? out : oneOrCompound(parts);
    Runs runs;
    history(*defeat, shape.shape, 0, Maps(result), runs);
    return made(result, runs);
}

namespace {

// ------------------------------------------------------------ edges

double firstOf(const TopoDS_Edge& e)
{
    return BRepAdaptor_Curve(e).FirstParameter();
}

double lastOf(const TopoDS_Edge& e)
{
    return BRepAdaptor_Curve(e).LastParameter();
}

// FreeCAD's Edge.valueAt.
gp_Pnt edgeAt(const TopoDS_Edge& e, double u)
{
    return BRepAdaptor_Curve(e).Value(u);
}

// FreeCAD's Edge.tangentAt: the curve's unit tangent (its own way, the
// edge's orientation not counted).
gp_Vec tangentAt(const TopoDS_Edge& e, double u)
{
    BRepAdaptor_Curve adapt(e);
    BRepLProp_CLProps prop(adapt, u, 2, Precision::Confusion());
    if (!prop.IsTangentDefined()) {
        throw Standard_Failure("Tangent not defined at this position!");
    }
    gp_Dir d;
    prop.Tangent(d);
    return gp_Vec(d);
}

double lengthOf(const TopoDS_Edge& e)
{
    GProp_GProps props;
    BRepGProp::LinearProperties(e, props);
    return props.Mass();
}

// FreeCAD's Shape.isClosed of an edge or a wire (BRep_Tool::IsClosed).
bool closedEdge(const TopoDS_Shape& e)
{
    return BRep_Tool::IsClosed(e);
}

std::vector<double> samplesOf(const TopoDS_Edge& e, int n)
{
    const double a = firstOf(e);
    const double b = lastOf(e);
    std::vector<double> out;
    for (int i = 0; i < n; ++i) {
        out.push_back(a + (b - a) * i / (n - 1));
    }
    return out;
}

// AppPartPy.cpp's sort_Edges: edges joined end to end from the first,
// each next one that meets an end (reversed as a new edge where it meets
// back to front); what is left once it closes or nothing meets stays in
// `edges`.
std::vector<TopoDS_Edge> sortEdges(double tol3d, std::list<TopoDS_Edge>& edges)
{
    tol3d = tol3d * tol3d;
    struct EdgePoints {
        gp_Pnt v1, v2;
        std::list<TopoDS_Edge>::iterator it;
        TopoDS_Edge edge;
    };
    std::list<EdgePoints> points;
    for (auto it = edges.begin(); it != edges.end(); ++it) {
        EdgePoints ep;
        TopExp_Explorer xp(*it, TopAbs_VERTEX);
        ep.v1 = BRep_Tool::Pnt(TopoDS::Vertex(xp.Current()));
        xp.Next();
        ep.v2 = BRep_Tool::Pnt(TopoDS::Vertex(xp.Current()));
        ep.it = it;
        ep.edge = *it;
        points.push_back(ep);
    }
    if (points.empty()) {
        return {};
    }
    std::list<TopoDS_Edge> sorted;
    gp_Pnt first = points.front().v1;
    gp_Pnt last = points.front().v2;
    sorted.push_back(points.front().edge);
    edges.erase(points.front().it);
    points.erase(points.begin());
    auto reversedOf = [](const TopoDS_Edge& e) -> TopoDS_Edge {
        double f = 0, l = 0;
        TopoDS_Edge edge = e;
        BRepLib::BuildCurves3d(edge);
        const occ::handle<Geom_Curve>& curve = BRep_Tool::Curve(edge, f, l);
        if (curve.IsNull()) {
            return TopoDS_Edge();
        }
        const double rf = curve->ReversedParameter(f);
        const double rl = curve->ReversedParameter(l);
        return BRepBuilderAPI_MakeEdge(curve->Reversed(), rl, rf);
    };
    while (!points.empty()) {
        auto p = points.begin();
        for (; p != points.end(); ++p) {
            if (p->v1.SquareDistance(last) <= tol3d) {
                last = p->v2;
                sorted.push_back(p->edge);
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
            if (p->v2.SquareDistance(first) <= tol3d) {
                first = p->v1;
                sorted.push_front(p->edge);
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
            if (p->v2.SquareDistance(last) <= tol3d) {
                last = p->v1;
                const TopoDS_Edge r = reversedOf(p->edge);
                if (!r.IsNull()) {
                    sorted.push_back(r);
                }
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
            if (p->v1.SquareDistance(first) <= tol3d) {
                first = p->v2;
                const TopoDS_Edge r = reversedOf(p->edge);
                if (!r.IsNull()) {
                    sorted.push_front(r);
                }
                edges.erase(p->it);
                points.erase(p);
                p = points.begin();
                break;
            }
        }
        if (p == points.end() || last.SquareDistance(first) <= tol3d) {
            break;
        }
    }
    return std::vector<TopoDS_Edge>(sorted.begin(), sorted.end());
}

// Part.Wire(edges): BRepBuilderAPI_MakeWire of them in order.
TopoDS_Wire wireOf(const std::vector<TopoDS_Edge>& edges)
{
    BRepBuilderAPI_MakeWire mk;
    for (const TopoDS_Edge& e : edges) {
        mk.Add(e);
    }
    return mk.Wire();
}

// ------------------------------------------------------------ the fill

// The kernel's surfacegeom._gap_edges: each removed face's edges no other
// removed face has, not its seams, in the order first met.
std::vector<TopoDS_Edge> gapEdges(const std::vector<TopoDS_Shape>& removed)
{
    NCollection_IndexedDataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> count;
    std::vector<TopoDS_Edge> edges;
    for (const TopoDS_Shape& f : removed) {
        const TopoDS_Face face = TopoDS::Face(f);
        ShapeMap mine;
        TopExp::MapShapes(face, TopAbs_EDGE, mine);
        for (int i = 1; i <= mine.Extent(); ++i) {
            const TopoDS_Edge& e = TopoDS::Edge(mine(i));
            if (BRep_Tool::IsClosed(e, face)) {
                continue;
            }
            const int k = count.FindIndex(e);
            if (k <= 0) {
                count.Add(e, 1);
                edges.push_back(e);
            }
            else {
                count(k) += 1;
            }
        }
    }
    std::vector<TopoDS_Edge> out;
    for (const TopoDS_Edge& e : edges) {
        if (count.FindFromKey(e) == 1) {
            out.push_back(e);
        }
    }
    return out;
}

// The way an edge runs at `at` in the face it was taken from
// (surfacegeom._runs).
gp_Vec runsAt(const TopoDS_Edge& e, double at)
{
    const gp_Vec t = tangentAt(e, at);
    return e.Orientation() == TopAbs_FORWARD ? t : -t;
}

// surfacegeom._facing: a fill turned to face the way the faces round the
// gap do (two faces of a closed shell run opposite ways along the edge
// they share), matched by place.
TopoDS_Shape facing(TopoDS_Shape patch, const std::vector<TopoDS_Edge>& along)
{
    ShapeMap edges;
    TopExp::MapShapes(patch, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Edge& edge = TopoDS::Edge(edges(i));
        const double mid = (firstOf(edge) + lastOf(edge)) / 2;
        const gp_Pnt p = edgeAt(edge, mid);
        for (const TopoDS_Edge& other : along) {
            Bnd_Box box = boxOf(other);
            box.Enlarge(1e-4);
            if (box.IsOut(p) || distanceTo(other, p) > 1e-4) {
                continue;
            }
            double f = 0, l = 0;
            const occ::handle<Geom_Curve> curve = BRep_Tool::Curve(other, f, l);
            double u = 0;
            if (!curve.IsNull()) {
                TopLoc_Location loc;
                occ::handle<Geom_Curve> c = BRep_Tool::Curve(other, loc, f, l);
                if (!loc.IsIdentity()) {
                    c = occ::down_cast<Geom_Curve>(c->Transformed(loc.Transformation()));
                }
                GeomAPI_ProjectPointOnCurve proj(p, c);
                if (proj.NbPoints() > 0) {
                    u = proj.LowerDistanceParameter();
                }
            }
            if (runsAt(edge, mid).Dot(runsAt(other, u)) > 0) {
                patch.Reverse();
            }
            return patch;
        }
    }
    return patch;
}

// surfacegeom._flat_fill: a loop that lies in a plane filled by it (exact,
// where a plate only comes near), or none.
TopoDS_Shape flatFill(const std::vector<TopoDS_Edge>& loop)
{
    try {
        std::list<TopoDS_Edge> edges(loop.begin(), loop.end());
        const TopoDS_Wire wire = wireOf(sortEdges(Precision::Confusion(), edges));
        if (!BRep_Tool::IsClosed(wire)) {
            return TopoDS_Shape();
        }
        BRepLib_FindSurface finder(BRepBuilderAPI_Copy(wire).Shape(), Precision::Confusion(), Standard_True);
        if (!finder.Found()) {
            return TopoDS_Shape();
        }
        BRepBuilderAPI_MakeFace mk(wire);
        if (!mk.IsDone()) {
            return TopoDS_Shape();
        }
        const TopoDS_Face face = mk.Face();
        if (valid(face) && areaOf(face) > 1e-12) {
            return face;
        }
    }
    catch (const Standard_Failure&) {
    }
    return TopoDS_Shape();
}

// surfacegeom.solid_of: the solid a closed shell bounds, fixed once if it
// is not valid, turned out.
TopoDS_Shape solidOfShell(const TopoDS_Shape& shell)
{
    TopoDS_Shape solid = solidOf(shell);
    if (!valid(solid)) {
        const TopoDS_Shape copy = BRepBuilderAPI_Copy(shell).Shape();
        solid = solidOf(fixed(copy, 1e-7, 1e-7, 1e-7));
    }
    if (volumeOf(solid) < 0) {
        solid.Reverse();
    }
    if (!valid(solid)) {
        said(words("occt-surfaces-the-fill-does-not-close-the"));
    }
    return solid;
}

}  // namespace

// Delete Face's fill (surfacegeom.fill): the gap the faces leave filled, a
// plane where a loop lies in one (not tangent), else OCCT's plate filling
// as the Fill tool's, tangent to the faces round it or meeting them; one
// shell with what is left, a solid again when it closes and the shape was
// one. Input 0 is `shape`.
Made fill_faces(const Shape& shape, rust::Slice<const uint32_t> faces, bool tangent)
{
    const std::vector<TopoDS_Shape> removed = picked(shape.shape, faces);
    const std::vector<TopoDS_Shape> rest = remainingOf(shape.shape, removed);
    if (rest.empty()) {
        said(words("occt-surfaces-nothing-would-be-left-to-fill"));
    }
    const std::vector<TopoDS_Edge> gaps = gapEdges(removed);
    if (gaps.empty()) {
        said(words("occt-surfaces-the-faces-leave-no-gap-to"));
    }
    ShapeMap keys;
    for (const TopoDS_Edge& e : gaps) {
        keys.Add(e);
    }
    NCollection_IndexedDataMap<TopoDS_Shape, TopoDS_Shape, TopTools_ShapeMapHasher> beside;
    std::vector<TopoDS_Edge> along;
    for (const TopoDS_Shape& f : rest) {
        ShapeMap mine;
        TopExp::MapShapes(f, TopAbs_EDGE, mine);
        for (int i = 1; i <= mine.Extent(); ++i) {
            if (keys.Contains(mine(i))) {
                if (!beside.Contains(mine(i))) {
                    beside.Add(mine(i), f);
                }
                along.push_back(TopoDS::Edge(mine(i)));
            }
        }
    }
    std::vector<TopoDS_Shape> patches;
    std::list<TopoDS_Edge> left(gaps.begin(), gaps.end());
    while (!left.empty()) {
        const std::vector<TopoDS_Edge> loop = sortEdges(Precision::Confusion(), left);
        const TopoDS_Shape flat = tangent ? TopoDS_Shape() : flatFill(loop);
        if (!flat.IsNull()) {
            patches.push_back(facing(flat, along));
            continue;
        }
        TopoDS_Shape face;
        try {
            BRepOffsetAPI_MakeFilling filling;
            for (const TopoDS_Edge& e : loop) {
                const int k = beside.FindIndex(e);
                if (k > 0) {
                    filling.Add(e, TopoDS::Face(beside(k)), GeomAbs_G1, Standard_True);
                }
                else {
                    filling.Add(e, GeomAbs_C0, Standard_True);
                }
            }
            filling.Build();
            const TopoDS_Shape got = filling.Shape();
            TopExp_Explorer x(got, TopAbs_FACE);
            if (x.More()) {
                face = x.Current();
                if (!valid(face)) {
                    face = fixed(face, 1e-7, 1e-7, 1e-7);
                }
            }
        }
        catch (const Standard_Failure&) {
            face = TopoDS_Shape();
        }
        if (face.IsNull() || !valid(face)) {
            said(words("occt-surfaces-the-gap-does-not-fill-its"));
        }
        patches.push_back(facing(face, along));
    }
    std::vector<TopoDS_Shape> all = rest;
    all.insert(all.end(), patches.begin(), patches.end());
    std::unique_ptr<BRepBuilderAPI_Sewing> sewing;
    TopoDS_Shape whole = shellOf(all, &sewing);
    if (TopExp_Explorer(shape.shape, TopAbs_SOLID).More()) {
        bool closed = TopExp_Explorer(whole, TopAbs_SHELL).More();
        for (TopExp_Explorer x(whole, TopAbs_SHELL); x.More(); x.Next()) {
            closed = closed && BRep_Tool::IsClosed(x.Current());
        }
        if (!closed) {
            said(words("occt-surfaces-the-fill-does-not-close-the-2"));
        }
        whole = solidOfShell(whole);
    }
    const Maps res(whole);
    Runs runs;
    const Maps in(shape.shape);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            const TopoDS_Shape kept = sewnOf(sewing.get(), s);
            const int j = res.of[k].FindIndex(kept);
            if (j > 0) {
                runs.link(0, k, i, kept.IsSame(s) ? Same : Modified, k, j);
            }
        }
    }
    return made(whole, runs);
}

namespace {

// ------------------------------------------------------------ extend

struct Sided {
    TopoDS_Edge edge;
    TopoDS_Face face;
    // the side of the face's parameters the edge lies along: u (0) or v
    // (1), its first or last, and the edge's span the other way
    int direction = 0;
    bool first = true;
    double lo = 0, hi = 0;
};

// The kernel's _edge_faces: each edge of a shape and the faces it bounds,
// the edge as that face has it.
struct EdgeFaces {
    ShapeMap edges;
    std::vector<std::vector<std::pair<TopoDS_Edge, TopoDS_Face>>> uses;

    explicit EdgeFaces(const TopoDS_Shape& shape)
    {
        for (const TopoDS_Shape& f : facesOf(shape)) {
            ShapeMap mine;
            TopExp::MapShapes(f, TopAbs_EDGE, mine);
            for (int i = 1; i <= mine.Extent(); ++i) {
                int k = edges.FindIndex(mine(i));
                if (k <= 0) {
                    k = edges.Add(mine(i));
                    uses.emplace_back();
                }
                uses[k - 1].emplace_back(TopoDS::Edge(mine(i)), TopoDS::Face(f));
            }
        }
    }

    size_t count(const TopoDS_Shape& e) const
    {
        const int k = edges.FindIndex(e);
        return k > 0 ? uses[k - 1].size() : 0;
    }

    // the one face beside an open edge (not degenerated, not a seam)
    bool open(const TopoDS_Shape& e, std::pair<TopoDS_Edge, TopoDS_Face>& out) const
    {
        const int k = edges.FindIndex(e);
        if (k <= 0 || uses[k - 1].size() != 1) {
            return false;
        }
        const auto& u = uses[k - 1].front();
        if (BRep_Tool::Degenerated(u.first) || BRep_Tool::IsClosed(u.first, u.second)) {
            return false;
        }
        out = u;
        return true;
    }
};

// surfacegeom.outward: the way out of a face across an edge at `at`:
// square to the edge, along the face's tangent plane, outward.
gp_Vec outwardAt(const TopoDS_Edge& edge, const TopoDS_Face& face, double at)
{
    const gp_Pnt p = edgeAt(edge, at);
    const gp_Vec t = tangentAt(edge, at);
    const occ::handle<Geom_Surface> srf = surfaceOf(face);
    double u = 0, v = 0;
    if (!parameterOn(srf, p, u, v)) {
        throw Standard_Failure("cad-occt: no projection");
    }
    const gp_Vec n = normalAt(face, u, v);
    gp_Vec c = n.Crossed(t);
    if (c.Magnitude() < 1e-12) {
        said(words("occt-surfaces-the-surface-folds-at-that-edge"));
    }
    c.Normalize();
    // a face lies left of its edges as it runs them, its normal up. The
    // kernel's trial a step off the edge, below, is for an edge the face
    // does not run either way: on an offset's freeform rim, its projection
    // put a point inside the face outside it, and the surface was carried
    // on inward
    for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
        if (!x.Current().IsSame(edge)) {
            continue;
        }
        if (x.Current().Orientation() == TopAbs_FORWARD) {
            return -c;
        }
        if (x.Current().Orientation() == TopAbs_REVERSED) {
            return c;
        }
    }
    const double step = std::max(1e-4, 1e-3 * diagonal(boxOf(face)));
    const gp_Pnt q = p.Translated(c * step);
    bool inside = false;
    try {
        double qu = 0, qv = 0;
        if (parameterOn(srf, q, qu, qv)) {
            inside = inDomain(face, qu, qv) && distanceTo(face, q) < step * 0.5;
        }
    }
    catch (const Standard_Failure&) {
        inside = false;
    }
    return inside ? -c : c;
}

// surfacegeom.ways_out: outward at each of `params`, cheaply (the place on
// the surface from the edge's own curve on the face, the side that is out
// tested once at the edge's middle).
std::vector<gp_Vec> waysOut(const TopoDS_Edge& edge, const TopoDS_Face& face, const std::vector<double>& params)
{
    double f = 0, l = 0;
    occ::handle<Geom2d_Curve> on;
    try {
        on = BRep_Tool::CurveOnSurface(edge, face, f, l);
    }
    catch (const Standard_Failure&) {
        on.Nullify();
    }
    const occ::handle<Geom_Surface> srf = surfaceOf(face);
    auto across = [&](double at) {
        double u = 0, v = 0;
        if (!on.IsNull()) {
            const gp_Pnt2d uv = on->Value(at);
            u = uv.X();
            v = uv.Y();
        }
        else if (!parameterOn(srf, edgeAt(edge, at), u, v)) {
            throw Standard_Failure("cad-occt: no projection");
        }
        gp_Vec c = normalAt(face, u, v).Crossed(tangentAt(edge, at));
        if (c.Magnitude() < 1e-12) {
            said(words("occt-surfaces-the-surface-folds-at-that-edge"));
        }
        c.Normalize();
        return c;
    };
    const double mid = (firstOf(edge) + lastOf(edge)) / 2;
    const double sign = across(mid).Dot(outwardAt(edge, face, mid)) > 0 ? 1.0 : -1.0;
    std::vector<gp_Vec> out;
    for (double at : params) {
        out.push_back(across(at) * sign);
    }
    return out;
}

// makeElementRuledSurface of two edges, its automatic orientation, made
// of copies of them: BRepFill::Face builds its face of the very edges it
// is given, writing its curves on them into the body's own edge (a shape
// other threads read), and the strip then shares the edge it grows from,
// so Part.Shell's check finds nothing to sew and the strip keeps the way
// BRepFill made it, against the face it carries on (a disc's rim made a
// ring facing down from a disc facing up, which no Thicken could fill).
// Apart, as FreeCAD's comes out, the shell is sewn, one way round.
TopoDS_Shape ruled(TopoDS_Edge e1, TopoDS_Edge e2)
{
    e1 = TopoDS::Edge(BRepBuilderAPI_Copy(e1).Shape());
    e2 = TopoDS::Edge(BRepBuilderAPI_Copy(e2).Shape());
    BRepAdaptor_Curve a1(e1);
    BRepAdaptor_Curve a2(e2);
    gp_Pnt p1 = a1.Value(0.9 * a1.FirstParameter() + 0.1 * a1.LastParameter());
    gp_Pnt p2 = a1.Value(0.1 * a1.FirstParameter() + 0.9 * a1.LastParameter());
    if (e1.Orientation() == TopAbs_REVERSED) {
        std::swap(p1, p2);
    }
    gp_Pnt p3 = a2.Value(0.9 * a2.FirstParameter() + 0.1 * a2.LastParameter());
    gp_Pnt p4 = a2.Value(0.1 * a2.FirstParameter() + 0.9 * a2.LastParameter());
    if (e2.Orientation() == TopAbs_REVERSED) {
        std::swap(p3, p4);
    }
    const gp_Vec n1 = gp_Vec(p1, p2).Crossed(gp_Vec(p1, p3));
    const gp_Vec n2 = gp_Vec(p4, p3).Crossed(gp_Vec(p4, p2));
    if (n1.Dot(n2) < 0) {
        e2 = TopoDS::Edge(e2.Reversed());
    }
    return BRepFill::Face(e1, e2).Located(TopLoc_Location());
}

// surfacegeom.linear_strip: the edge carried `distance` straight on along
// the surface's tangent across it, a ruled surface between them (on a
// plane, a face of the plane). Its far edge's ends moved by `first` and
// `last` (at the edge's first and last parameters, onto where a knitted
// face's strip ends too), less and less along it.
TopoDS_Shape linearStrip(const TopoDS_Edge& edge, const TopoDS_Face& face, double distance, const gp_Vec& first = gp_Vec(),
                         const gp_Vec& last = gp_Vec())
{
    std::vector<double> params = samplesOf(edge, 9);
    std::vector<gp_Vec> ways = waysOut(edge, face, params);
    const bool moved = first.Magnitude() > 1e-12 || last.Magnitude() > 1e-12;
    bool straight = !moved;
    for (const gp_Vec& w : ways) {
        straight = straight && (w - ways[0]).Magnitude() < 1e-9;
    }
    TopoDS_Edge far;
    if (straight) {
        gp_Trsf t;
        t.SetTranslation(ways[0] * distance);
        far = TopoDS::Edge(edge.Moved(TopLoc_Location(t)));
    }
    else {
        const int n = std::max(16, std::min(96, static_cast<int>(lengthOf(edge) / std::max(distance, 1e-3) * 4)));
        params = samplesOf(edge, n);
        ways = waysOut(edge, face, params);
        const double f = params.front(), l = params.back();
        occ::handle<NCollection_HArray1<gp_Pnt>> points = new NCollection_HArray1<gp_Pnt>(1, n);
        for (int i = 0; i < n; ++i) {
            const double t = l > f ? (params[i] - f) / (l - f) : 0.0;
            points->SetValue(i + 1, edgeAt(edge, params[i]).Translated(ways[i] * distance + first * (1 - t) + last * t));
        }
        GeomAPI_Interpolate interp(points, Standard_False, Precision::Approximation());
        interp.Perform();
        if (!interp.IsDone()) {
            throw Standard_Failure("cad-occt: the strip's far edge does not interpolate");
        }
        far = BRepBuilderAPI_MakeEdge(interp.Curve());
    }
    if (BRepAdaptor_Surface(face).GetType() == GeomAbs_Plane && !closedEdge(edge)) {
        try {
            const TopoDS_Edge e0 = BRepBuilderAPI_MakeEdge(edgeAt(edge, firstOf(edge)), edgeAt(far, firstOf(far)));
            const TopoDS_Edge e1 = BRepBuilderAPI_MakeEdge(edgeAt(edge, lastOf(edge)), edgeAt(far, lastOf(far)));
            std::list<TopoDS_Edge> four {edge, e0, far, e1};
            BRepBuilderAPI_MakeFace mk(wireOf(sortEdges(Precision::Confusion(), four)));
            if (mk.IsDone()) {
                const TopoDS_Face strip = mk.Face();
                if (valid(strip) && areaOf(strip) > 1e-12) {
                    return strip;
                }
            }
        }
        catch (const Standard_Failure&) {
        }
    }
    return ruled(edge, far);
}

TopoDS_Shape polygonFace(const std::vector<gp_Pnt>& pts)
{
    BRepBuilderAPI_MakePolygon poly;
    for (const gp_Pnt& p : pts) {
        poly.Add(p);
    }
    return BRepBuilderAPI_MakeFace(poly.Wire()).Face();
}

// surfacegeom.linear_corners: where two picked edges meet at a corner of
// the surface, the parallelogram between their strips; refused where the
// surface turns into the corner (the strips would cross). None at `knits`,
// where two knitted faces' strips end on one line.
std::vector<TopoDS_Shape> linearCorners(const std::vector<std::pair<TopoDS_Edge, TopoDS_Face>>& picks, double distance,
                                        const std::vector<gp_Pnt>& knits = {})
{
    struct End {
        gp_Pnt p;
        gp_Vec way;
        gp_Vec along;
        size_t edge;
    };
    std::vector<End> ends;
    for (size_t i = 0; i < picks.size(); ++i) {
        const auto& [edge, face] = picks[i];
        const double f = firstOf(edge);
        const double l = lastOf(edge);
        const std::vector<gp_Vec> ways = waysOut(edge, face, {f, l});
        ends.push_back({edgeAt(edge, f), ways[0], tangentAt(edge, f), i});
        ends.push_back({edgeAt(edge, l), ways[1], tangentAt(edge, l) * -1.0, i});
    }
    std::vector<TopoDS_Shape> out;
    for (size_t a = 0; a < ends.size(); ++a) {
        for (size_t b = a + 1; b < ends.size(); ++b) {
            const End& x = ends[a];
            const End& y = ends[b];
            if (x.edge == y.edge || x.p.Distance(y.p) > 1e-5) {
                continue;
            }
            if (std::any_of(knits.begin(), knits.end(), [&](const gp_Pnt& k) { return k.Distance(x.p) <= 1e-5; })) {
                continue;
            }
            if (x.way.Crossed(y.way).Magnitude() < 1e-6) {
                continue;
            }
            if (x.way.Dot(y.along) > 1e-6 || y.way.Dot(x.along) > 1e-6) {
                said(words("occt-surfaces-two-of-these-edges-meet-in"));
            }
            const gp_Pnt p1 = x.p.Translated(x.way * distance);
            const gp_Pnt p3 = x.p.Translated(y.way * distance);
            out.push_back(polygonFace({x.p, p1, p1.Translated(y.way * distance), p3, x.p}));
        }
    }
    return out;
}

// surfacegeom._side: which side of the face's parameter range an edge lies
// along (u or v, first or last, and its span the other way), or none (a
// trimmed edge).
bool sideOf(const TopoDS_Face& face, const TopoDS_Edge& edge, Sided& out)
{
    const auto r = rangeOf(face);
    const double u0 = r[0], u1 = r[1], v0 = r[2], v1 = r[3];
    const occ::handle<Geom_Surface> srf = surfaceOf(face);
    const double tolU = 1e-7 * std::max(1.0, std::abs(u1 - u0)) + 1e-9;
    const double tolV = 1e-7 * std::max(1.0, std::abs(v1 - v0)) + 1e-9;
    std::vector<double> us, vs;
    for (double s : samplesOf(edge, 7)) {
        double u = 0, v = 0;
        try {
            if (!parameterOn(srf, edgeAt(edge, s), u, v)) {
                return false;
            }
        }
        catch (const Standard_Failure&) {
            return false;
        }
        us.push_back(u);
        vs.push_back(v);
    }
    const double periodU = srf->IsUPeriodic() ? srf->UPeriod() : 0.0;
    const double periodV = srf->IsVPeriodic() ? srf->VPeriod() : 0.0;
    const bool closed = closedEdge(edge);
    auto at = [](const std::vector<double>& values, double bound, double tol, double period) {
        for (double x : values) {
            double d = x - bound;
            if (period > 0) {
                d = std::fmod(d + period / 2, period);
                if (d < 0) {
                    d += period;
                }
                d -= period / 2;
            }
            if (std::abs(d) > tol * 100) {
                return false;
            }
        }
        return true;
    };
    auto span = [&](std::vector<double> values, double period, double lo, double hi) {
        if (period > 0 && closed) {
            return std::make_pair(lo, hi);
        }
        if (period > 0) {
            for (double& x : values) {
                if (x < lo - 1e-9) {
                    x = lo + std::fmod(x - lo, period);
                    if (x < lo) {
                        x += period;
                    }
                }
            }
        }
        const double least = *std::min_element(values.begin(), values.end());
        const double most = *std::max_element(values.begin(), values.end());
        // all the way round a surface that closes but is not periodic (a
        // loft): the edge's two ends are one point, on the seam, read at
        // either end of the range as rounding has it. Both read at the same
        // one, the span stopped a sample short of the seam and the extension
        // had a gap there, on one computer and not on another
        if (closed && most - least < (hi - lo) * (1.0 - 1e-6)) {
            return std::make_pair(lo, hi);
        }
        return std::make_pair(least, most);
    };
    out.edge = edge;
    out.face = face;
    if (at(us, u0, tolU, periodU)) {
        out.direction = 0;
        out.first = true;
        std::tie(out.lo, out.hi) = span(vs, periodV, v0, v1);
        return true;
    }
    if (at(us, u1, tolU, periodU)) {
        out.direction = 0;
        out.first = false;
        std::tie(out.lo, out.hi) = span(vs, periodV, v0, v1);
        return true;
    }
    if (at(vs, v0, tolV, periodV)) {
        out.direction = 1;
        out.first = true;
        std::tie(out.lo, out.hi) = span(us, periodU, u0, u1);
        return true;
    }
    if (at(vs, v1, tolV, periodV)) {
        out.direction = 1;
        out.first = false;
        std::tie(out.lo, out.hi) = span(us, periodU, u0, u1);
        return true;
    }
    return false;
}

// surfacegeom._rate: mm the surface goes a unit of its `direction`
// parameter at the edge's middle.
double rateOf(const TopoDS_Face& face, const TopoDS_Edge& edge, int direction)
{
    const gp_Pnt mid = edgeAt(edge, (firstOf(edge) + lastOf(edge)) / 2);
    double u = 0, v = 0;
    if (!parameterOn(surfaceOf(face), mid, u, v)) {
        throw Standard_Failure("cad-occt: no projection");
    }
    BRepAdaptor_Surface adapt(face);
    BRepLProp_SLProps prop(adapt, u, v, 1, Precision::Confusion());
    const double rate = (direction == 0 ? prop.D1U() : prop.D1V()).Magnitude();
    if (rate < 1e-12) {
        said(words("occt-surfaces-the-surface-does-not-go-on"));
    }
    return rate;
}

// surfacegeom._face: a face of `srf` over the range, refused where it has
// no area.
TopoDS_Shape faceOn(const occ::handle<Geom_Surface>& srf, double u0, double u1, double v0, double v1)
{
    BRepBuilderAPI_MakeFace mk(srf, u0, u1, v0, v1, Precision::Confusion());
    if (!mk.IsDone()) {
        said(words("occt-surfaces-the-extension-has-no-area-extend"));
    }
    const TopoDS_Face f = mk.Face();
    if (f.IsNull() || areaOf(f) < 1e-12) {
        said(words("occt-surfaces-the-extension-has-no-area-extend"));
    }
    return f;
}

// surfacegeom._bezier_carried: a B-spline with its first or last span in
// u carried `du` further, exactly (the span made a Bezier, its control
// points carried by de Casteljau in homogeneous form, the end knot moved).
occ::handle<Geom_BSplineSurface> bezierCarried(occ::handle<Geom_BSplineSurface> s, bool first, double du)
{
    const int p = s->UDegree();
    if (s->NbUKnots() > 2) {
        const double inner = first ? s->UKnot(2) : s->UKnot(s->NbUKnots() - 1);
        s->InsertUKnot(inner, p, 1e-12, Standard_True);
    }
    const int nk = s->NbUKnots();
    NCollection_Array1<double> knots(1, nk);
    NCollection_Array1<int> umults(1, nk);
    for (int i = 1; i <= nk; ++i) {
        knots(i) = s->UKnot(i);
        umults(i) = s->UMultiplicity(i);
    }
    const int nu = s->NbUPoles();
    const int nv = s->NbVPoles();
    NCollection_Array2<gp_Pnt> poles(1, nu, 1, nv);
    NCollection_Array2<double> weights(1, nu, 1, nv);
    for (int i = 1; i <= nu; ++i) {
        for (int j = 1; j <= nv; ++j) {
            poles(i, j) = s->Pole(i, j);
            weights(i, j) = s->Weight(i, j);
        }
    }
    std::vector<int> rows;
    if (first) {
        for (int r = 0; r <= p; ++r) {
            rows.push_back(r + 1);
        }
    }
    else {
        for (int r = nu - p - 1; r < nu; ++r) {
            rows.push_back(r + 1);
        }
    }
    const double lo = first ? knots(1) : knots(nk - 1);
    const double hi = first ? knots(2) : knots(nk);
    const double spanLen = hi - lo;
    const double t = first ? -du / spanLen : 1.0 + du / spanLen;
    for (int j = 1; j <= nv; ++j) {
        std::vector<std::vector<std::array<double, 4>>> levels;
        std::vector<std::array<double, 4>> q;
        for (int i : rows) {
            const gp_Pnt& pp = poles(i, j);
            const double w = weights(i, j);
            q.push_back({pp.X() * w, pp.Y() * w, pp.Z() * w, w});
        }
        levels.push_back(q);
        for (int r = 1; r <= p; ++r) {
            const auto& prev = levels.back();
            std::vector<std::array<double, 4>> next;
            for (size_t i = 0; i + 1 < prev.size(); ++i) {
                std::array<double, 4> x {};
                for (int k = 0; k < 4; ++k) {
                    x[k] = (1 - t) * prev[i][k] + t * prev[i + 1][k];
                }
                next.push_back(x);
            }
            levels.push_back(next);
        }
        std::vector<std::array<double, 4>> fresh;
        for (int r = 0; r <= p; ++r) {
            fresh.push_back(first ? levels[p - r][r] : levels[r][0]);
        }
        for (size_t k = 0; k < rows.size(); ++k) {
            const auto& x = fresh[k];
            if (x[3] <= 0) {
                said(words("occt-surfaces-carried-that-far-the-surface-folds"));
            }
            poles(rows[k], j) = gp_Pnt(x[0] / x[3], x[1] / x[3], x[2] / x[3]);
            weights(rows[k], j) = x[3];
        }
    }
    if (first) {
        knots(1) = knots(1) - du;
    }
    else {
        knots(nk) = knots(nk) + du;
    }
    const int nvk = s->NbVKnots();
    NCollection_Array1<double> vknots(1, nvk);
    NCollection_Array1<int> vmults(1, nvk);
    for (int i = 1; i <= nvk; ++i) {
        vknots(i) = s->VKnot(i);
        vmults(i) = s->VMultiplicity(i);
    }
    return new Geom_BSplineSurface(poles, weights, knots, vknots, umults, vmults, p, s->VDegree(), Standard_False, s->IsVPeriodic());
}

// surfacegeom.carry_on: a B-spline carried on past its `direction` side,
// the first or the last, `distance` mm along the surface where the other
// parameter is `at`: its end span's own polynomial carried on.
occ::handle<Geom_BSplineSurface> carryOn(const occ::handle<Geom_BSplineSurface>& srf, int direction, bool first, double distance, double at)
{
    occ::handle<Geom_BSplineSurface> s = occ::down_cast<Geom_BSplineSurface>(srf->Copy());
    if (direction == 1) {
        s->ExchangeUV();
    }
    if (s->IsUPeriodic()) {
        said(words("occt-surfaces-same-surface-cannot-carry-on-a"));
    }
    const double a = s->UKnot(1);
    const double b = s->UKnot(s->NbUKnots());
    const double end = first ? a : b;
    auto point = [&](double du) { return s->Value(first ? end - du : end + du, at); };
    auto length = [&](double du) {
        const int n = 32;
        double sum = 0;
        gp_Pnt prev = point(0);
        for (int i = 1; i <= n; ++i) {
            const gp_Pnt next = point(du * i / n);
            sum += prev.Distance(next);
            prev = next;
        }
        return sum;
    };
    const double h = 1e-6 * std::max(1.0, b - a);
    const double rate = point(h).Distance(point(0.0)) / h;
    if (rate < 1e-12) {
        said(words("occt-surfaces-the-surface-does-not-go-on"));
    }
    double du = distance / rate;
    for (int i = 0; i < 6; ++i) {
        const double got = length(du);
        if (got < 1e-12) {
            break;
        }
        if (std::abs(got - distance) < 1e-7 * std::max(1.0, distance)) {
            break;
        }
        du *= distance / got;
    }
    occ::handle<Geom_BSplineSurface> out = bezierCarried(s, first, du);
    if (direction == 1) {
        out->ExchangeUV();
    }
    return out;
}

bool analytic(GeomAbs_SurfaceType t)
{
    return t == GeomAbs_Plane || t == GeomAbs_Cylinder || t == GeomAbs_Cone || t == GeomAbs_Sphere || t == GeomAbs_Torus;
}

// surfacegeom.same_strips: the face's own surface carried on past each of
// its sided edges, and its corners where two meet; an analytic surface
// over a wider range of its parameters, any other carried on exactly as
// itself (a face that is not a B-spline made one first). Returns the faces
// it adds; `replaced` is set to a freeform face standing alone, replaced
// by one face of it all.
std::vector<TopoDS_Shape> sameStrips(TopoDS_Face face, std::vector<Sided> sided, double distance, bool alone, TopoDS_Shape& replaced)
{
    occ::handle<Geom_Surface> base = surfaceOf(face);
    double lo_u = 0, hi_u = 0, lo_v = 0, hi_v = 0;
    std::array<double, 4> r = rangeOf(face);
    if (analytic(BRepAdaptor_Surface(face).GetType())) {
        std::map<std::pair<int, bool>, double> grow;
        for (const Sided& s : sided) {
            grow[{s.direction, s.first}] = distance / rateOf(face, s.edge, s.direction);
        }
        auto g = [&](int d, bool f) {
            auto it = grow.find({d, f});
            return it == grow.end() ? 0.0 : it->second;
        };
        lo_u = r[0] - g(0, true);
        hi_u = r[1] + g(0, false);
        lo_v = r[2] - g(1, true);
        hi_v = r[3] + g(1, false);
        if (base->IsUPeriodic() && hi_u - lo_u > base->UPeriod() + 1e-9) {
            said(words("occt-surfaces-extended-that-far-the-surface-would"));
        }
        if (base->IsVPeriodic() && hi_v - lo_v > base->VPeriod() + 1e-9) {
            said(words("occt-surfaces-extended-that-far-the-surface-would"));
        }
    }
    else {
        // _freeform: a B-spline's own, any other made one, its sides found
        // again on it; each side at its surface's own bound
        TopoDS_Face nurbs = face;
        occ::handle<Geom_BSplineSurface> bs = occ::down_cast<Geom_BSplineSurface>(base);
        if (bs.IsNull()) {
            try {
                BRepBuilderAPI_NurbsConvert convert(face);
                TopExp_Explorer x(convert.Shape(), TopAbs_FACE);
                if (!x.More()) {
                    throw Standard_Failure("no face");
                }
                nurbs = TopoDS::Face(x.Current());
            }
            catch (const Standard_Failure&) {
                said(words("occt-surfaces-same-surface-cannot-carry-this-kind"));
            }
            std::vector<Sided> found;
            for (const Sided& s : sided) {
                Sided again;
                if (!sideOf(nurbs, s.edge, again)) {
                    said(words("occt-surfaces-same-surface-cannot-carry-this-kind"));
                }
                found.push_back(again);
            }
            sided = found;
            bs = occ::down_cast<Geom_BSplineSurface>(surfaceOf(nurbs));
            if (bs.IsNull()) {
                said(words("occt-surfaces-same-surface-cannot-carry-this-kind"));
            }
        }
        bs = occ::down_cast<Geom_BSplineSurface>(bs->Copy());
        double k0 = 0, k1 = 0, l0 = 0, l1 = 0;
        bs->Bounds(k0, k1, l0, l1);
        r = rangeOf(nurbs);
        for (const Sided& s : sided) {
            const double mine = s.direction == 0 ? (s.first ? r[0] : r[1]) : (s.first ? r[2] : r[3]);
            const double own = s.direction == 0 ? (s.first ? k0 : k1) : (s.first ? l0 : l1);
            if (std::abs(mine - own) > 1e-7 * std::max(1.0, std::abs(k1 - k0) + std::abs(l1 - l0))) {
                // trimmed inside its surface: grown in it instead (`grownAcross`)
                throw Standard_Failure("cad-occt: a side inside its surface");
            }
        }
        face = nurbs;
        // each side once, however many edges it has: carried on from the
        // middle of them
        std::map<std::pair<int, bool>, std::pair<double, double>> sides;
        std::vector<std::pair<int, bool>> order;
        for (const Sided& s : sided) {
            const auto key = std::make_pair(s.direction, s.first);
            auto it = sides.find(key);
            if (it == sides.end()) {
                sides[key] = {s.lo, s.hi};
                order.push_back(key);
            }
            else {
                it->second = {std::min(it->second.first, s.lo), std::max(it->second.second, s.hi)};
            }
        }
        for (const auto& key : order) {
            const auto& [a, b] = sides[key];
            bs = carryOn(bs, key.first, key.second, distance, (a + b) / 2.0);
        }
        bs->Bounds(lo_u, hi_u, lo_v, hi_v);
        base = bs;
        if (alone) {
            replaced = face;
            return {faceOn(base, lo_u, hi_u, lo_v, hi_v)};
        }
    }
    const double u0 = r[0], u1 = r[1], v0 = r[2], v1 = r[3];
    std::vector<TopoDS_Shape> strips;
    for (const Sided& s : sided) {
        if (s.direction == 0) {
            const double a = s.first ? lo_u : u1;
            const double b = s.first ? u0 : hi_u;
            strips.push_back(faceOn(base, a, b, s.lo, s.hi));
        }
        else {
            const double a = s.first ? lo_v : v1;
            const double b = s.first ? v0 : hi_v;
            strips.push_back(faceOn(base, s.lo, s.hi, a, b));
        }
    }
    // corners where an extended u side meets an extended v side
    std::set<std::pair<int, bool>> grown;
    for (const Sided& s : sided) {
        grown.insert({s.direction, s.first});
    }
    for (const auto& [du, fu] : grown) {
        if (du != 0) {
            continue;
        }
        for (const auto& [dv, fv] : grown) {
            if (dv != 1) {
                continue;
            }
            const double vEnd = fv ? v0 : v1;
            const double uEnd = fu ? u0 : u1;
            bool reachU = false;
            bool reachV = false;
            for (const Sided& s : sided) {
                if (s.direction == 0 && s.first == fu) {
                    reachU = reachU || std::abs((fv ? s.lo : s.hi) - vEnd) < 1e-7 * std::max(1.0, std::abs(v1 - v0));
                }
                if (s.direction == 1 && s.first == fv) {
                    reachV = reachV || std::abs((fu ? s.lo : s.hi) - uEnd) < 1e-7 * std::max(1.0, std::abs(u1 - u0));
                }
            }
            if (!(reachU && reachV)) {
                continue;
            }
            const double ua = fu ? lo_u : u1;
            const double ub = fu ? u0 : hi_u;
            const double va = fv ? lo_v : v1;
            const double vb = fv ? v0 : hi_v;
            strips.push_back(faceOn(base, ua, ub, va, vb));
        }
    }
    return strips;
}

// ------------------------------------------ Same Surface, any open edge

// Whether `face` is the whole of its surface as far as that goes: one
// wire, every edge along a side of its parameters, those the surface's own
// bounds (all the way round where it is periodic). Only there is one face
// of the surface carried on (`sameStrips`, a face alone) the face grown,
// nothing of it dropped (a face trimmed elsewhere lost its
// trims).
bool fillsItsSurface(const TopoDS_Face& face)
{
    int wires = 0;
    for (TopExp_Explorer w(face, TopAbs_WIRE); w.More(); w.Next()) {
        ++wires;
    }
    if (wires != 1) {
        return false;
    }
    for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge e = TopoDS::Edge(x.Current());
        if (BRep_Tool::Degenerated(e) || BRep_Tool::IsClosed(e, face)) {
            continue;
        }
        Sided side;
        if (!sideOf(face, e, side)) {
            return false;
        }
    }
    const occ::handle<Geom_Surface> srf = surfaceOf(face);
    double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
    srf->Bounds(u0, u1, v0, v1);
    const auto r = rangeOf(face);
    const auto fills = [](double lo, double hi, double own0, double own1, bool periodic, double period) {
        const double tol = 1e-7 * std::max(1.0, std::abs(hi - lo));
        if (periodic) {
            return std::abs((hi - lo) - period) <= tol;
        }
        return std::abs(lo - own0) <= tol && std::abs(hi - own1) <= tol;
    };
    return fills(r[0], r[1], u0, u1, srf->IsUPeriodic(), srf->IsUPeriodic() ? srf->UPeriod() : 0.0)
        && fills(r[2], r[3], v0, v1, srf->IsVPeriodic(), srf->IsVPeriodic() ? srf->VPeriod() : 0.0);
}

// `curve` carried on exactly as itself to take in `lo` to `hi` of its
// parameter, which stays as it was: a B-spline's end spans carried on as a
// surface's are (`bezierCarried`, on a strip of it), a trimmed curve's
// basis. `curve` where it reaches already; null where it cannot.
occ::handle<Geom_Curve> curveReaching(const occ::handle<Geom_Curve>& curve, double lo, double hi)
{
    const double f = curve->FirstParameter();
    const double l = curve->LastParameter();
    const double tol = 1e-9 * std::max(1.0, hi - lo);
    const bool low = !curve->IsPeriodic() && lo < f - tol;
    const bool high = !curve->IsPeriodic() && hi > l + tol;
    if (!low && !high) {
        return curve;
    }
    const occ::handle<Geom_TrimmedCurve> trimmed = occ::down_cast<Geom_TrimmedCurve>(curve);
    if (!trimmed.IsNull()) {
        return curveReaching(trimmed->BasisCurve(), lo, hi);
    }
    occ::handle<Geom_BSplineCurve> bc = occ::down_cast<Geom_BSplineCurve>(curve);
    if (bc.IsNull() && !occ::down_cast<Geom_BezierCurve>(curve).IsNull()) {
        bc = GeomConvert::CurveToBSplineCurve(curve);
    }
    if (bc.IsNull()) {
        return nullptr;
    }
    const int n = bc->NbPoles();
    NCollection_Array2<gp_Pnt> poles(1, n, 1, 2);
    NCollection_Array2<double> weights(1, n, 1, 2);
    for (int i = 1; i <= n; ++i) {
        for (int j = 1; j <= 2; ++j) {
            poles(i, j) = bc->Pole(i);
            weights(i, j) = bc->Weight(i);
        }
    }
    NCollection_Array1<double> uknots(1, bc->NbKnots());
    NCollection_Array1<int> umults(1, bc->NbKnots());
    for (int i = 1; i <= bc->NbKnots(); ++i) {
        uknots(i) = bc->Knot(i);
        umults(i) = bc->Multiplicity(i);
    }
    NCollection_Array1<double> vknots(1, 2);
    NCollection_Array1<int> vmults(1, 2);
    vknots(1) = 0.0;
    vknots(2) = 1.0;
    vmults(1) = 2;
    vmults(2) = 2;
    occ::handle<Geom_BSplineSurface> strip = new Geom_BSplineSurface(poles, weights, uknots, vknots, umults, vmults, bc->Degree(), 1);
    if (low) {
        strip = bezierCarried(strip, true, (f - lo) * 1.25);
    }
    if (high) {
        strip = bezierCarried(strip, false, (hi - l) * 1.25);
    }
    return strip->VIso(0.0);
}

// `srf` carried on exactly as itself past its own bounds to take in `want`,
// its parameters unchanged, so every curve on it stays where it was: a
// B-spline's end spans carried on (`bezierCarried`, a quarter further than
// asked), an offset surface's basis, a trimmed surface's, a surface of
// revolution's or extrusion's curve. `srf` itself where it reaches
// already; null where it cannot be carried on.
occ::handle<Geom_Surface> reaching(const occ::handle<Geom_Surface>& srf, const Bounds& want)
{
    double u0 = 0, u1 = 0, v0 = 0, v1 = 0;
    srf->Bounds(u0, u1, v0, v1);
    const double tolU = 1e-9 * std::max(1.0, want.u1 - want.u0);
    const double tolV = 1e-9 * std::max(1.0, want.v1 - want.v0);
    const bool lowU = !srf->IsUPeriodic() && want.u0 < u0 - tolU;
    const bool highU = !srf->IsUPeriodic() && want.u1 > u1 + tolU;
    const bool lowV = !srf->IsVPeriodic() && want.v0 < v0 - tolV;
    const bool highV = !srf->IsVPeriodic() && want.v1 > v1 + tolV;
    if (!lowU && !highU && !lowV && !highV) {
        return srf;
    }
    const occ::handle<Geom_OffsetSurface> offset = occ::down_cast<Geom_OffsetSurface>(srf);
    if (!offset.IsNull()) {
        const occ::handle<Geom_Surface> basis = reaching(offset->BasisSurface(), want);
        if (basis.IsNull()) {
            return nullptr;
        }
        try {
            return new Geom_OffsetSurface(basis, offset->Offset(), Standard_True);
        }
        catch (const Standard_Failure&) {
            return nullptr;
        }
    }
    const occ::handle<Geom_RectangularTrimmedSurface> trimmed = occ::down_cast<Geom_RectangularTrimmedSurface>(srf);
    if (!trimmed.IsNull()) {
        return reaching(trimmed->BasisSurface(), want);
    }
    // round its axis (u) as far as its curve goes (v)
    const occ::handle<Geom_SurfaceOfRevolution> turned = occ::down_cast<Geom_SurfaceOfRevolution>(srf);
    if (!turned.IsNull()) {
        if (lowU || highU) {
            return nullptr;
        }
        const occ::handle<Geom_Curve> c = curveReaching(turned->BasisCurve(), want.v0, want.v1);
        if (c.IsNull()) {
            return nullptr;
        }
        return new Geom_SurfaceOfRevolution(c, turned->Axis());
    }
    // along its curve (u) as far as it goes, endless the other way (v)
    const occ::handle<Geom_SurfaceOfLinearExtrusion> swept = occ::down_cast<Geom_SurfaceOfLinearExtrusion>(srf);
    if (!swept.IsNull()) {
        if (lowV || highV) {
            return nullptr;
        }
        const occ::handle<Geom_Curve> c = curveReaching(swept->BasisCurve(), want.u0, want.u1);
        if (c.IsNull()) {
            return nullptr;
        }
        return new Geom_SurfaceOfLinearExtrusion(c, swept->Direction());
    }
    occ::handle<Geom_BSplineSurface> bs = occ::down_cast<Geom_BSplineSurface>(srf);
    if (bs.IsNull() && !occ::down_cast<Geom_BezierSurface>(srf).IsNull()) {
        bs = GeomConvert::SurfaceToBSplineSurface(srf);
    }
    if (bs.IsNull()) {
        return nullptr;
    }
    bs = occ::down_cast<Geom_BSplineSurface>(bs->Copy());
    const auto carry = [&](bool inU, bool first, double by) {
        if (!inU) {
            bs->ExchangeUV();
        }
        bs = bezierCarried(bs, first, by * 1.25);
        if (!inU) {
            bs->ExchangeUV();
        }
    };
    if (lowU) {
        carry(true, true, u0 - want.u0);
    }
    if (highU) {
        carry(true, false, want.u1 - u1);
    }
    if (lowV) {
        carry(false, true, v0 - want.v0);
    }
    if (highV) {
        carry(false, false, want.v1 - v1);
    }
    return bs;
}

// The way in `srf`'s parameters at `p` that goes `way` (along the surface,
// in space), scaled to a millimetre a unit there.
gp_Vec2d paramWay(const occ::handle<Geom_Surface>& srf, const gp_Pnt2d& p, const gp_Vec& way)
{
    gp_Pnt x;
    gp_Vec du, dv;
    srf->D1(p.X(), p.Y(), x, du, dv);
    const double e = du.Dot(du), f = du.Dot(dv), g = dv.Dot(dv);
    const double det = e * g - f * f;
    if (!(det > 1e-24 * std::max(1.0, e * g))) {
        said(words("occt-surfaces-the-surface-does-not-go-on"));
    }
    const double wu = way.Dot(du), wv = way.Dot(dv);
    gp_Vec2d d((g * wu - f * wv) / det, (e * wv - f * wu) / det);
    const double rate = (du * d.X() + dv * d.Y()).Magnitude();
    if (rate < 1e-12) {
        said(words("occt-surfaces-the-surface-does-not-go-on"));
    }
    return d / rate;
}

// From `p`, `distance` mm across `srf` on a straight line in its parameters
// leaving the way `way` goes: where it ends, its length measured on the
// surface.
gp_Pnt2d walked(const occ::handle<Geom_Surface>& srf, const gp_Pnt2d& p, const gp_Vec& way, double distance)
{
    const gp_Vec2d d = paramWay(srf, p, way);
    const gp_Pnt start = srf->Value(p.X(), p.Y());
    const auto length = [&](double t) {
        const int n = 32;
        double sum = 0;
        gp_Pnt prev = start;
        for (int i = 1; i <= n; ++i) {
            const gp_Pnt2d q = p.Translated(d * (t * i / n));
            const gp_Pnt next = srf->Value(q.X(), q.Y());
            sum += prev.Distance(next);
            prev = next;
        }
        return sum;
    };
    double t = distance;
    for (int i = 0; i < 8; ++i) {
        const double got = length(t);
        if (got < 1e-12 || std::abs(got - distance) < 1e-7 * std::max(1.0, distance)) {
            break;
        }
        t *= distance / got;
    }
    return p.Translated(d * t);
}

// Whether the segments a1-a2 and b1-b2 cross, not counting where one only
// touches the other's end.
bool segmentsCross(const gp_Pnt2d& a1, const gp_Pnt2d& a2, const gp_Pnt2d& b1, const gp_Pnt2d& b2, gp_Pnt2d* at = nullptr)
{
    const gp_Vec2d d(a1, a2), e(b1, b2), w(a1, b1);
    const double den = d.Crossed(e);
    if (std::abs(den) < 1e-300) {
        return false;
    }
    const double t = w.Crossed(e) / den;
    const double s = w.Crossed(d) / den;
    const double eps = 1e-9;
    if (t > eps && t < 1 - eps && s > eps && s < 1 - eps) {
        if (at) {
            *at = gp_Pnt2d(a1.XY() + d.XY() * t);
        }
        return true;
    }
    return false;
}

// A curve in `face`'s parameters through `points`, an edge from `vx` to
// `vy` on the face.
TopoDS_Edge curveOnFace(const TopoDS_Face& face, const std::vector<gp_Pnt2d>& points, const TopoDS_Vertex& vx, const TopoDS_Vertex& vy)
{
    if (points.size() < 3) {
        return lineOnFace(face, points.front(), points.back(), vx, vy);
    }
    occ::handle<TColgp_HArray1OfPnt2d> through = new TColgp_HArray1OfPnt2d(1, static_cast<int>(points.size()));
    for (size_t i = 0; i < points.size(); ++i) {
        through->SetValue(static_cast<int>(i) + 1, points[i]);
    }
    Geom2dAPI_Interpolate interp(through, Standard_False, 1e-12);
    interp.Perform();
    if (!interp.IsDone()) {
        said(words("occt-surfaces-same-surface-cannot-build-that"));
    }
    const occ::handle<Geom2d_BSplineCurve> curve = interp.Curve();
    BRep_Builder builder;
    TopoDS_Edge edge;
    builder.MakeEdge(edge);
    builder.UpdateEdge(edge, curve, face, Precision::Confusion());
    builder.Add(edge, vx.Oriented(TopAbs_FORWARD));
    builder.Add(edge, vy.Oriented(TopAbs_REVERSED));
    builder.Range(edge, curve->FirstParameter(), curve->LastParameter());
    BRepLib::BuildCurve3d(edge, Precision::Confusion(), GeomAbs_C1, 14, 10000);
    return edge;
}

// A seam carried on: the edge from `vx` at `x` to `vy` at `y`, along the
// line where a face meets itself round its periodic surface, its curve on
// the face both there and `shift` (a period) on, as a seam's are: the face
// uses it once each way.
TopoDS_Edge seamOnFace(const TopoDS_Face& face, const gp_Pnt2d& x, const gp_Pnt2d& y, const gp_Vec2d& shift, const TopoDS_Vertex& vx,
                       const TopoDS_Vertex& vy)
{
    const double length = x.Distance(y);
    const gp_Dir2d way(gp_Vec2d(x, y));
    const occ::handle<Geom2d_Line> here = new Geom2d_Line(x, way);
    const occ::handle<Geom2d_Line> there = new Geom2d_Line(x.Translated(shift), way);
    BRep_Builder builder;
    TopoDS_Edge edge;
    builder.MakeEdge(edge);
    builder.UpdateEdge(edge, here, there, face, Precision::Confusion());
    builder.Add(edge, vx.Oriented(TopAbs_FORWARD));
    builder.Add(edge, vy.Oriented(TopAbs_REVERSED));
    builder.Range(edge, 0.0, length);
    BRepLib::BuildCurve3d(edge, Precision::Confusion(), GeomAbs_C1, 14, 10000);
    return edge;
}

// ----------------------------------- knitted faces extended together

// Where two faces knitted along an edge are both extended past the open
// edges they end at, at the vertex the knit ends at: the
// knit carried on past it, one edge both extensions end at, so the two go
// on meeting as the faces did. Grown each on its own, their new edges left
// the vertex each its own way and the extensions parted, one running over
// the other and the other short of it.
struct Bound {
    // the vertex the knit ends at; the knit carried on from it, an edge to
    // `far`, which both faces' extensions share
    TopoDS_Vertex at;
    TopoDS_Vertex far;
    TopoDS_Edge edge;
    // on this face: the edge's curve in its surface's parameters, over the
    // edge's own; its points from `at` to `far`, then on past `far` (where
    // the face's new edge may cross it)
    occ::handle<Geom2d_Curve> pcurve;
    std::vector<gp_Pnt2d> uv;
    std::vector<gp_Pnt2d> past;
};

// A vertex two faces' picked open edges meet at, where an edge they are
// knitted along ends: the knit, and each face with its open edge there.
struct Knit {
    TopoDS_Vertex at;
    TopoDS_Edge inner;
    std::array<TopoDS_Face, 2> faces;
    std::array<TopoDS_Edge, 2> edges;
};

// The knits the picks (`chosen`, open edges as their faces have them) end
// at: a vertex exactly two picked open edges meet at, of two faces, where
// exactly one inner edge of the shell ends, those two faces' alone.
std::vector<Knit> knitsOf(const TopoDS_Shape& shape, const EdgeFaces& uses, const std::vector<std::pair<TopoDS_Edge, TopoDS_Face>>& chosen)
{
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> around;
    TopExp::MapShapesAndAncestors(shape, TopAbs_VERTEX, TopAbs_EDGE, around);
    const auto endsAt = [](const TopoDS_Edge& e, const TopoDS_Vertex& v) {
        TopoDS_Vertex a, b;
        TopExp::Vertices(e, a, b);
        return (!a.IsNull() && a.IsSame(v)) || (!b.IsNull() && b.IsSame(v));
    };
    std::vector<Knit> out;
    ShapeMap done;
    for (const auto& pick : chosen) {
        TopoDS_Vertex ends[2];
        TopExp::Vertices(pick.first, ends[0], ends[1]);
        for (const TopoDS_Vertex& v : ends) {
            if (v.IsNull() || done.Contains(v)) {
                continue;
            }
            done.Add(v);
            std::vector<const std::pair<TopoDS_Edge, TopoDS_Face>*> here;
            for (const auto& other : chosen) {
                if (endsAt(other.first, v)) {
                    here.push_back(&other);
                }
            }
            const int k = around.FindIndex(v);
            if (here.size() != 2 || here[0]->second.IsSame(here[1]->second) || k <= 0) {
                continue;
            }
            TopoDS_Edge inner;
            int inners = 0;
            bool theirs = false;
            ShapeMap seen;
            for (NCollection_List<TopoDS_Shape>::Iterator it(around(k)); it.More(); it.Next()) {
                const TopoDS_Edge e = TopoDS::Edge(it.Value());
                if (seen.Contains(e) || BRep_Tool::Degenerated(e) || uses.count(e) < 2) {
                    continue;
                }
                seen.Add(e);
                ++inners;
                const auto& faces = uses.uses[static_cast<size_t>(uses.edges.FindIndex(e) - 1)];
                TopoDS_Vertex a, b;
                TopExp::Vertices(e, a, b);
                const auto is = [&](size_t i, size_t j) { return faces[i].second.IsSame(here[j]->second); };
                theirs = faces.size() == 2 && !a.IsNull() && !a.IsSame(b) && ((is(0, 0) && is(1, 1)) || (is(0, 1) && is(1, 0)));
                inner = e;
            }
            if (inners == 1 && theirs) {
                out.push_back({v, inner, {here[0]->second, here[1]->second}, {here[0]->first, here[1]->first}});
            }
        }
    }
    return out;
}

// `knit`'s way on past its vertex, and the way out of each face across its
// open edge there: false where the knit's curve does not go on.
bool waysAt(const Knit& knit, gp_Vec& on, std::array<gp_Vec, 2>& way)
{
    double f = 0, l = 0;
    TopLoc_Location loc;
    const occ::handle<Geom_Curve> along = BRep_Tool::Curve(knit.inner, loc, f, l);
    if (along.IsNull()) {
        return false;
    }
    const double at = BRep_Tool::Parameter(knit.at, knit.inner);
    gp_Pnt p;
    gp_Vec d;
    along->D1(at, p, d);
    if (d.Magnitude() < 1e-12) {
        return false;
    }
    d.Transform(loc.Transformation());
    on = (std::abs(at - l) < std::abs(at - f) ? d : -d).Normalized();
    for (size_t i = 0; i < 2; ++i) {
        way[i] = outwardAt(knit.edges[i], knit.faces[i], BRep_Tool::Parameter(knit.at, knit.edges[i]));
    }
    return true;
}

// Where `a` and `b` cross on the plane where `w` · x is `level`, from `onA`
// on `a` and `onB` on `b` (Newton's, near enough to start): false where it
// does not settle.
bool crossingOn(const occ::handle<Geom_Surface>& a, const occ::handle<Geom_Surface>& b, const gp_Vec& w, double level, gp_Pnt2d& onA,
                gp_Pnt2d& onB, double tol)
{
    for (int i = 0; i < 40; ++i) {
        gp_Pnt pa, pb;
        gp_Vec au, av, bu, bv;
        a->D1(onA.X(), onA.Y(), pa, au, av);
        b->D1(onB.X(), onB.Y(), pb, bu, bv);
        const gp_Vec gap(pb, pa);
        const double off = gp_Vec(pa.XYZ()).Dot(w) - level;
        if (gap.Magnitude() < tol && std::abs(off) < tol) {
            return true;
        }
        double m[4][5] = {
            {au.X(), av.X(), -bu.X(), -bv.X(), -gap.X()},
            {au.Y(), av.Y(), -bu.Y(), -bv.Y(), -gap.Y()},
            {au.Z(), av.Z(), -bu.Z(), -bv.Z(), -gap.Z()},
            {au.Dot(w), av.Dot(w), 0.0, 0.0, -off},
        };
        double scale = 0;
        for (const auto& row : m) {
            for (int k = 0; k < 4; ++k) {
                scale = std::max(scale, std::abs(row[k]));
            }
        }
        for (int col = 0; col < 4; ++col) {
            int best = col;
            for (int row = col + 1; row < 4; ++row) {
                if (std::abs(m[row][col]) > std::abs(m[best][col])) {
                    best = row;
                }
            }
            if (!(std::abs(m[best][col]) > 1e-12 * scale)) {
                return false;
            }
            std::swap(m[col], m[best]);
            for (int row = col + 1; row < 4; ++row) {
                const double f = m[row][col] / m[col][col];
                for (int k = col; k < 5; ++k) {
                    m[row][k] -= f * m[col][k];
                }
            }
        }
        double d[4];
        for (int row = 3; row >= 0; --row) {
            double s = m[row][4];
            for (int k = row + 1; k < 4; ++k) {
                s -= m[row][k] * d[k];
            }
            d[row] = s / m[row][row];
        }
        onA.SetCoord(onA.X() + d[0], onA.Y() + d[1]);
        onB.SetCoord(onB.X() + d[2], onB.Y() + d[3]);
    }
    return false;
}

// The point of `srf` nearest `q`, from `uv` (Newton's, near enough to
// start): false where it does not settle.
bool nearestOn(const occ::handle<Geom_Surface>& srf, const gp_Pnt& q, gp_Pnt2d& uv)
{
    for (int i = 0; i < 60; ++i) {
        gp_Pnt p;
        gp_Vec su, sv;
        srf->D1(uv.X(), uv.Y(), p, su, sv);
        const gp_Vec r(p, q);
        const double a = su.Dot(su), b = su.Dot(sv), c = sv.Dot(sv);
        const double det = a * c - b * b;
        if (!(det > 1e-24 * std::max(1.0, a * c))) {
            return false;
        }
        const double du = (c * r.Dot(su) - b * r.Dot(sv)) / det;
        const double dv = (a * r.Dot(sv) - b * r.Dot(su)) / det;
        uv.SetCoord(uv.X() + du, uv.Y() + dv);
        if ((su * du + sv * dv).Magnitude() < 1e-10) {
            return true;
        }
    }
    return false;
}

// `knit` carried on past its vertex as far as its faces' extensions go,
// `distance` out the way between theirs: where the faces meet at an angle,
// along where their surfaces (carried on as themselves) cross; where they
// meet smoothly, the knit's own curve carried on and laid on both, which
// must stay together there. Its bound on each face; false where it needs
// none (two planes square to it: their own strips meet along it) or cannot
// be carried on so, each face then grown on its own.
bool carriedKnit(const Knit& knit, double distance, std::array<Bound, 2>& out)
{
    gp_Vec on;
    std::array<gp_Vec, 2> way;
    if (!waysAt(knit, on, way)) {
        return false;
    }
    gp_Vec w = way[0] + way[1];
    if (w.Magnitude() < 1e-6) {
        return false;
    }
    w.Normalize();
    const double c = on.Dot(w);
    if (c < 0.3) {
        return false;
    }
    // each face's surface carried on past the face as far as the knit goes,
    // and the vertex on it
    std::array<occ::handle<Geom_Surface>, 2> srf;
    std::array<gp_Pnt2d, 2> uv0;
    bool planes = true;
    for (size_t i = 0; i < 2; ++i) {
        const TopoDS_Face& face = knit.faces[i];
        double a = 0, b = 0;
        const occ::handle<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(knit.edges[i], face, a, b);
        if (pc.IsNull()) {
            return false;
        }
        uv0[i] = pc->Value(BRep_Tool::Parameter(knit.at, knit.edges[i], face));
        planes = planes && BRepAdaptor_Surface(face).GetType() == GeomAbs_Plane;
        TopLoc_Location loc;
        const occ::handle<Geom_Surface> own = BRep_Tool::Surface(face, loc);
        gp_Pnt p;
        gp_Vec su, sv;
        own->D1(uv0[i].X(), uv0[i].Y(), p, su, sv);
        if (su.Magnitude() < 1e-12 || sv.Magnitude() < 1e-12) {
            return false;
        }
        // room for the march (half as far again as its end, along the knit)
        // and for the face's own way out, as `grownAcross` asks for it: only
        // where it goes, since a B-spline carried far past every side folds
        const occ::handle<Geom_Surface> here =
            loc.IsIdentity() ? own : occ::down_cast<Geom_Surface>(own->Transformed(loc.Transformation()));
        const auto r = rangeOf(face);
        Bounds want {r[0], r[1], r[2], r[3]};
        for (const gp_Pnt2d& q : {uv0[i].Translated(paramWay(here, uv0[i], on) * (2.0 * distance / c)),
                                  uv0[i].Translated(paramWay(here, uv0[i], way[i]) * (1.5 * distance))}) {
            want.u0 = std::min(want.u0, q.X());
            want.u1 = std::max(want.u1, q.X());
            want.v0 = std::min(want.v0, q.Y());
            want.v1 = std::max(want.v1, q.Y());
        }
        const occ::handle<Geom_Surface> room = reaching(own, want);
        if (room.IsNull()) {
            return false;
        }
        srf[i] = loc.IsIdentity() ? room : occ::down_cast<Geom_Surface>(room->Transformed(loc.Transformation()));
    }
    if (planes && (on - way[0]).Magnitude() < 1e-9 && (on - way[1]).Magnitude() < 1e-9) {
        return false;
    }
    const auto normal = [&](size_t i) {
        gp_Pnt p;
        gp_Vec su, sv;
        srf[i]->D1(uv0[i].X(), uv0[i].Y(), p, su, sv);
        const gp_Vec n = su.Crossed(sv);
        return n.Magnitude() > 1e-300 ? n.Normalized() : n;
    };
    const bool angled = normal(0).Crossed(normal(1)).Magnitude() > std::sin(3.0 * M_PI / 180.0);
    // its points at a level a step further out each, the way between the
    // faces' ways out: `steps` to its end, `extra` on past it
    const int steps = 24, extra = 12;
    const double h = distance / steps;
    const gp_Pnt start = BRep_Tool::Pnt(knit.at);
    const double level0 = gp_Vec(start.XYZ()).Dot(w);
    const double scale = std::max({1.0, distance, std::abs(start.X()), std::abs(start.Y()), std::abs(start.Z())});
    const double tol = 1e-9 * scale;
    const double apart = std::max(1e-3, 2 * BRep_Tool::Tolerance(knit.inner));
    std::vector<gp_Pnt> pts;
    std::array<std::vector<gp_Pnt2d>, 2> uvs;
    const auto march = [&](bool crossing) {
        pts.assign(1, start);
        uvs[0].assign(1, uv0[0]);
        uvs[1].assign(1, uv0[1]);
        // a smooth knit: its own curve, carried on as itself (else straight
        // on), `t` along it from the vertex
        occ::handle<Geom_Curve> curve;
        double t = 0;
        if (!crossing) {
            double f = 0, l = 0;
            TopLoc_Location loc;
            occ::handle<Geom_Curve> own = BRep_Tool::Curve(knit.inner, loc, f, l);
            t = BRep_Tool::Parameter(knit.at, knit.inner);
            const bool last = std::abs(t - l) < std::abs(t - f);
            const double speed = own->DN(t, 1).Magnitude();
            if (speed > 1e-12) {
                const double dt = 2.0 * distance / (c * speed);
                curve = curveReaching(own, last ? f : f - dt, last ? l + dt : l);
            }
            if (!curve.IsNull() && !loc.IsIdentity()) {
                curve = occ::down_cast<Geom_Curve>(curve->Transformed(loc.Transformation()));
            }
            if (curve.IsNull()) {
                curve = new Geom_Line(start, gp_Dir(on));
                t = 0;
            }
        }
        for (int k = 1; k <= steps + extra; ++k) {
            const double level = level0 + h * k;
            std::array<gp_Pnt2d, 2> next;
            for (size_t i = 0; i < 2; ++i) {
                const auto& u = uvs[i];
                next[i] = u.size() >= 2 ? u.back().Translated(gp_Vec2d(u[u.size() - 2], u.back()))
                                        : u.back().Translated(paramWay(srf[i], u.back(), on) * (h / c));
            }
            gp_Pnt at;
            bool ok = false;
            if (crossing) {
                ok = crossingOn(srf[0], srf[1], w, level, next[0], next[1], tol);
                at = srf[0]->Value(next[0].X(), next[0].Y());
            }
            else {
                // the knit's curve at the level, laid on both
                for (int i = 0; i < 40 && !ok; ++i) {
                    gp_Pnt p;
                    gp_Vec d;
                    curve->D1(t, p, d);
                    const double off = gp_Vec(p.XYZ()).Dot(w) - level;
                    const double rate = d.Dot(w);
                    if (std::abs(off) < tol) {
                        ok = true;
                    }
                    else if (std::abs(rate) < 1e-12) {
                        break;
                    }
                    else {
                        t -= off / rate;
                    }
                }
                if (ok) {
                    const gp_Pnt q = curve->Value(t);
                    ok = nearestOn(srf[0], q, next[0]) && nearestOn(srf[1], q, next[1]);
                    const gp_Pnt pa = srf[0]->Value(next[0].X(), next[0].Y());
                    const gp_Pnt pb = srf[1]->Value(next[1].X(), next[1].Y());
                    ok = ok && pa.Distance(pb) <= apart;
                    at = gp_Pnt((pa.XYZ() + pb.XYZ()) / 2);
                }
            }
            ok = ok && at.Distance(pts.back()) < 4 * h / c;
            if (!ok) {
                // its own end is needed; past it, only as far as it goes
                return k > steps;
            }
            pts.push_back(at);
            uvs[0].push_back(next[0]);
            uvs[1].push_back(next[1]);
        }
        return true;
    };
    // at an angle, where they cross; else as the knit's own curve while
    // the surfaces stay together, and where they part (tangent at the
    // knit, curving apart past it) where they cross after all
    if (!((angled && march(true)) || march(false) || (!angled && march(true)))) {
        return false;
    }
    // one curve through its points to its end, on each face too, over the
    // same parameters (its length so far at each point)
    const int n = steps + 1;
    occ::handle<NCollection_HArray1<gp_Pnt>> points = new NCollection_HArray1<gp_Pnt>(1, n);
    occ::handle<NCollection_HArray1<double>> params = new NCollection_HArray1<double>(1, n);
    double length = 0;
    for (int i = 0; i < n; ++i) {
        length += i > 0 ? pts[static_cast<size_t>(i)].Distance(pts[static_cast<size_t>(i - 1)]) : 0.0;
        points->SetValue(i + 1, pts[static_cast<size_t>(i)]);
        params->SetValue(i + 1, length);
    }
    GeomAPI_Interpolate space(points, params, Standard_False, Precision::Confusion());
    space.Perform();
    if (!space.IsDone()) {
        return false;
    }
    const occ::handle<Geom_Curve> curve = space.Curve();
    std::array<occ::handle<Geom2d_Curve>, 2> onFace;
    for (size_t i = 0; i < 2; ++i) {
        occ::handle<NCollection_HArray1<gp_Pnt2d>> through = new NCollection_HArray1<gp_Pnt2d>(1, n);
        for (int k = 0; k < n; ++k) {
            through->SetValue(k + 1, uvs[i][static_cast<size_t>(k)]);
        }
        Geom2dAPI_Interpolate flat(through, params, Standard_False, Precision::PConfusion());
        flat.Perform();
        if (!flat.IsDone()) {
            return false;
        }
        onFace[i] = flat.Curve();
    }
    // its tolerance: as far as the curve and its curves on the faces part
    double dev = 0;
    for (int k = 0; k <= 8 * steps; ++k) {
        const double at = length * k / (8 * steps);
        const gp_Pnt p = curve->Value(at);
        for (size_t i = 0; i < 2; ++i) {
            const gp_Pnt2d q = onFace[i]->Value(at);
            dev = std::max(dev, p.Distance(srf[i]->Value(q.X(), q.Y())));
        }
    }
    const double tolerance = std::max(Precision::Confusion(), 1.5 * dev);
    BRep_Builder builder;
    TopoDS_Vertex far;
    builder.MakeVertex(far, pts[static_cast<size_t>(n - 1)], tolerance);
    TopoDS_Edge edge;
    builder.MakeEdge(edge, curve, tolerance);
    builder.Add(edge, knit.at.Oriented(TopAbs_FORWARD));
    builder.Add(edge, far.Oriented(TopAbs_REVERSED));
    builder.Range(edge, 0.0, length);
    for (size_t i = 0; i < 2; ++i) {
        out[i].at = knit.at;
        out[i].far = far;
        out[i].edge = edge;
        out[i].pcurve = onFace[i];
        out[i].uv.assign(uvs[i].begin(), uvs[i].begin() + n);
        out[i].past.assign(uvs[i].begin() + (n - 1), uvs[i].end());
    }
    return true;
}

// A run's new edge, as points from its start (`pts`), ended at the knit
// carried on (`bound`) on this face: cut where it crosses it, or carried on
// straight back from its start to it; what is left to the bound's end then
// taken up along the edge, less the further from it.
std::vector<gp_Pnt2d> boundedStart(const std::vector<gp_Pnt2d>& pts, const Bound& bound)
{
    std::vector<gp_Pnt2d> knit = bound.uv;
    if (!bound.past.empty()) {
        knit.insert(knit.end(), bound.past.begin() + 1, bound.past.end());
    }
    const gp_Pnt2d end = bound.uv.back();
    std::vector<gp_Pnt2d> out = pts;
    if (pts.size() >= 2) {
        double reach = pts[0].Distance(end);
        for (size_t i = 1; i < knit.size(); ++i) {
            reach += knit[i - 1].Distance(knit[i]);
        }
        const gp_Vec2d back(pts[1], pts[0]);
        std::vector<gp_Pnt2d> line;
        if (back.Magnitude() > 1e-300) {
            line.push_back(pts[0].Translated(back.Normalized() * (2 * reach)));
        }
        line.insert(line.end(), pts.begin(), pts.end());
        // the first crossing from its start, in its first half
        const size_t half = std::max<size_t>(2, (line.size() + 1) / 2);
        bool crossed = false;
        for (size_t j = 0; j + 1 < half && !crossed; ++j) {
            for (size_t i = 0; i + 1 < knit.size() && !crossed; ++i) {
                gp_Pnt2d x;
                if (segmentsCross(line[j], line[j + 1], knit[i], knit[i + 1], &x)) {
                    out.assign(1, x);
                    out.insert(out.end(), line.begin() + static_cast<long>(j) + 1, line.end());
                    crossed = true;
                }
            }
        }
    }
    const gp_Vec2d left(out.front(), end);
    std::vector<double> along(out.size(), 0.0);
    for (size_t i = 1; i < out.size(); ++i) {
        along[i] = along[i - 1] + out[i - 1].Distance(out[i]);
    }
    const double total = along.back();
    for (size_t i = 0; i < out.size(); ++i) {
        out[i].Translate(left * (total > 0 ? 1.0 - along[i] / total : 1.0));
    }
    out.front() = end;
    return out;
}

// The same at its end.
std::vector<gp_Pnt2d> boundedEnd(const std::vector<gp_Pnt2d>& pts, const Bound& bound)
{
    std::vector<gp_Pnt2d> out = boundedStart(std::vector<gp_Pnt2d>(pts.rbegin(), pts.rend()), bound);
    return std::vector<gp_Pnt2d>(out.rbegin(), out.rend());
}

// Same Surface past any open edge: `face` grown `distance`
// mm across each run of the `picked` edges round its wires, in its own
// surface, carried on as itself where the face reaches past where the
// surface ends (`reaching`). Each picked edge's points go out square to it
// along the surface; a run's ends go straight out from its first and last
// vertices, as Linear's do; where two picked edges meet at a corner their
// new edges are carried on to meet, and where the new edge crosses itself
// the loop is cut out. A run that ends beside a seam (a face round its
// periodic surface: a tube) is cut off at the seam's line, the seam carried
// on to meet it. A run that ends at a knit carried on (`bounds`, its
// vertex) ends on its edge instead. The face is built anew,
// one face, every edge not picked kept as it was.
TopoDS_Face grownAcross(const TopoDS_Face& face, const ShapeMap& picked, double distance, const std::vector<const Bound*>& bounds = {})
{
    const TopoDS_Face forward = TopoDS::Face(face.Oriented(TopAbs_FORWARD));
    TopLoc_Location loc;
    const occ::handle<Geom_Surface> own = BRep_Tool::Surface(forward, loc);
    const auto placed = [&](const occ::handle<Geom_Surface>& s) {
        return loc.IsIdentity() ? s : occ::down_cast<Geom_Surface>(s->Transformed(loc.Transformation()));
    };
    // each picked edge: its points on the face, as the face runs it, and the
    // way out of the face at each
    struct Piece {
        TopoDS_Edge edge;
        std::vector<gp_Pnt2d> at;
        std::vector<gp_Vec> way;
        std::vector<gp_Pnt2d> far;
    };
    struct Run {
        std::vector<Piece> pieces;
        bool closed = false;
        int first = 0;
        // its new edges, as points: each a straight line or a curve
        std::vector<std::vector<gp_Pnt2d>> made;
        // it goes all the way round the face, from beside a seam back to
        // it: its first and last new edges are the seam carried on, one
        // edge, its curves on the face `shift` apart
        bool seamed = false;
        gp_Vec2d shift;
        // where it starts or ends beside a seam and the seam is carried on
        // up to it: the seam's coordinate (1 u, 2 v; 0 none) and its value;
        // the run whose seam piece it shares (beside the same seam the other
        // side of it, at the same vertex; itself where it goes all the way
        // round), its first piece the seam made, its `shift` the period over
        int startC = 0, endC = 0;
        double startS = 0, endS = 0;
        int pairedFrom = -1, pairedTo = -1;
        // where it starts or ends at a knit carried on: that edge its first
        // or last new edge
        const Bound* startBound = nullptr;
        const Bound* endBound = nullptr;
    };
    struct Ring {
        TopoDS_Shape wire;
        std::vector<TopoDS_Edge> edges;
        std::vector<int> runAt;
        std::vector<Run> runs;
    };
    std::vector<Ring> rings;
    for (TopoDS_Iterator w(forward); w.More(); w.Next()) {
        if (w.Value().ShapeType() != TopAbs_WIRE) {
            continue;
        }
        Ring ring;
        ring.wire = w.Value();
        for (BRepTools_WireExplorer x(TopoDS::Wire(w.Value()), forward); x.More(); x.Next()) {
            ring.edges.push_back(x.Current());
        }
        const int n = static_cast<int>(ring.edges.size());
        ring.runAt.assign(static_cast<size_t>(n), -1);
        const auto isPicked = [&](int i) { return picked.Contains(ring.edges[static_cast<size_t>(((i % n) + n) % n)]); };
        int count = 0;
        for (int i = 0; i < n; ++i) {
            count += isPicked(i) ? 1 : 0;
        }
        if (count == n && n > 0) {
            Run run;
            run.closed = true;
            for (int i = 0; i < n; ++i) {
                run.pieces.push_back({ring.edges[static_cast<size_t>(i)], {}, {}, {}});
                ring.runAt[static_cast<size_t>(i)] = 0;
            }
            ring.runs.push_back(run);
        }
        else if (count > 0) {
            for (int i = 0; i < n; ++i) {
                if (!isPicked(i) || isPicked(i - 1)) {
                    continue;
                }
                Run run;
                run.first = i;
                for (int k = i; isPicked(k); ++k) {
                    const int at = ((k % n) + n) % n;
                    run.pieces.push_back({ring.edges[static_cast<size_t>(at)], {}, {}, {}});
                    ring.runAt[static_cast<size_t>(at)] = static_cast<int>(ring.runs.size());
                }
                ring.runs.push_back(run);
            }
        }
        rings.push_back(ring);
    }
    const auto boundAt = [&](const TopoDS_Vertex& v) -> const Bound* {
        for (const Bound* b : bounds) {
            if (b->at.IsSame(v)) {
                return b;
            }
        }
        return nullptr;
    };
    for (Ring& ring : rings) {
        for (Run& run : ring.runs) {
            if (!run.closed) {
                run.startBound = boundAt(TopExp::FirstVertex(run.pieces.front().edge, Standard_True));
                run.endBound = boundAt(TopExp::LastVertex(run.pieces.back().edge, Standard_True));
            }
        }
    }
    // the points of each picked edge, and where each goes out to at first
    // reckoning: the surface carried on to take those in (half as far again)
    const occ::handle<Geom_Surface> here = placed(own);
    const auto r = rangeOf(forward);
    Bounds want {r[0], r[1], r[2], r[3]};
    const auto take = [&](const gp_Pnt2d& q) {
        want.u0 = std::min(want.u0, q.X());
        want.u1 = std::max(want.u1, q.X());
        want.v0 = std::min(want.v0, q.Y());
        want.v1 = std::max(want.v1, q.Y());
    };
    for (Ring& ring : rings) {
        for (Run& run : ring.runs) {
            for (Piece& piece : run.pieces) {
                double f = 0, l = 0;
                const occ::handle<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(piece.edge, forward, f, l);
                if (pc.IsNull()) {
                    said(words("occt-surfaces-same-surface-cannot-build-that"));
                }
                const bool back = piece.edge.Orientation() == TopAbs_REVERSED;
                const int n = std::max(16, std::min(96, static_cast<int>(lengthOf(piece.edge) / std::max(distance, 1e-3) * 4)));
                for (int i = 0; i <= n; ++i) {
                    const double t = back ? l + (f - l) * i / n : f + (l - f) * i / n;
                    const gp_Pnt2d p = pc->Value(t);
                    const gp_Vec w = outwardAt(piece.edge, forward, t);
                    piece.at.push_back(p);
                    piece.way.push_back(w);
                    take(p.Translated(paramWay(here, p, w) * (distance * 1.5)));
                }
            }
        }
    }
    for (const Bound* b : bounds) {
        for (const gp_Pnt2d& q : b->uv) {
            take(q);
        }
    }
    occ::handle<Geom_Surface> room = reaching(own, want);
    if (room.IsNull()) {
        said(words("occt-surfaces-same-surface-cannot-carry-this-kind"));
    }
    occ::handle<Geom_Surface> roomHere = placed(room);
    for (int attempt = 0;; ++attempt) {
        bool inside = true;
        double ru0 = 0, ru1 = 0, rv0 = 0, rv1 = 0;
        roomHere->Bounds(ru0, ru1, rv0, rv1);
        for (Ring& ring : rings) {
            for (Run& run : ring.runs) {
                for (Piece& piece : run.pieces) {
                    piece.far.clear();
                    for (size_t i = 0; i < piece.at.size(); ++i) {
                        const gp_Pnt2d q = walked(roomHere, piece.at[i], piece.way[i], distance);
                        piece.far.push_back(q);
                        const bool outU = !roomHere->IsUPeriodic() && (q.X() < ru0 || q.X() > ru1);
                        const bool outV = !roomHere->IsVPeriodic() && (q.Y() < rv0 || q.Y() > rv1);
                        if (outU || outV) {
                            inside = false;
                            take(q.Translated(gp_Vec2d(piece.at[i], q) * 0.5));
                        }
                    }
                }
            }
        }
        if (inside) {
            break;
        }
        if (attempt > 0) {
            said(words("occt-surfaces-same-surface-cannot-build-that"));
        }
        room = reaching(own, want);
        if (room.IsNull()) {
            said(words("occt-surfaces-same-surface-cannot-carry-this-kind"));
        }
        roomHere = placed(room);
    }
    const char* runsInto = "occt-surfaces-extended-that-far-it-runs-into";
    const auto at3d = [&](const gp_Pnt2d& q) { return roomHere->Value(q.X(), q.Y()); };
    // where a run starts or ends beside a seam of the face (where it meets
    // itself round a periodic surface): the coordinate the seam holds (1 u,
    // 2 v) and its value there, the seam's curve a line of it through the
    // run's end
    struct SeamEnd {
        bool on = false;
        int c = 1;
        double s = 0;
    };
    const auto seamBeside = [&](const Ring& ring, int i, const gp_Pnt2d& end) {
        SeamEnd seam;
        const int n = static_cast<int>(ring.edges.size());
        const size_t at = static_cast<size_t>(((i % n) + n) % n);
        if (ring.runAt[at] >= 0 || !BRep_Tool::IsClosed(ring.edges[at], forward)) {
            return seam;
        }
        double f = 0, l = 0;
        const occ::handle<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(ring.edges[at], forward, f, l);
        if (pc.IsNull()) {
            return seam;
        }
        for (int c = 1; c <= 2; ++c) {
            const double s = pc->Value(f).Coord(c);
            const double tol = 1e-9 * std::max(1.0, std::abs(s));
            bool along = std::abs(end.Coord(c) - s) <= 1e3 * tol;
            for (int k = 1; k <= 8 && along; ++k) {
                along = std::abs(pc->Value(f + (l - f) * k / 8).Coord(c) - s) <= tol;
            }
            if (along) {
                seam.on = true;
                seam.c = c;
                seam.s = s;
                return seam;
            }
        }
        return seam;
    };
    // a run's new edge as points, from where it meets a seam's line on the
    // side the face is (`side`, along the seam's coordinate): cut off where
    // it crosses into the face, else carried on back to it; none where it
    // does neither
    const auto fromSeam = [&](const std::vector<gp_Pnt2d>& pts, const SeamEnd& seam, double side) {
        std::vector<gp_Pnt2d> out;
        const auto inside = [&](const gp_Pnt2d& q) { return (q.Coord(seam.c) - seam.s) * side; };
        if (pts.size() < 2) {
            return out;
        }
        if (inside(pts[0]) < 0) {
            for (size_t j = 0; j + 1 < pts.size(); ++j) {
                if (inside(pts[j + 1]) >= 0) {
                    const double t = inside(pts[j]) / (inside(pts[j]) - inside(pts[j + 1]));
                    gp_Pnt2d x(pts[j].XY() + (pts[j + 1].XY() - pts[j].XY()) * t);
                    x.SetCoord(seam.c, seam.s);
                    out.push_back(x);
                    out.insert(out.end(), pts.begin() + static_cast<long>(j) + 1, pts.end());
                    return out;
                }
            }
            return out;
        }
        const gp_Vec2d back(pts[1], pts[0]);
        const double towards = -back.Coord(seam.c) * side;
        if (towards <= 1e-12 * back.Magnitude()) {
            return out;
        }
        gp_Pnt2d x(pts[0].XY() + back.XY() * (inside(pts[0]) / towards));
        x.SetCoord(seam.c, seam.s);
        if (at3d(x).Distance(at3d(pts[0])) > 3 * distance) {
            return out;
        }
        out.push_back(x);
        out.insert(out.end(), pts.begin(), pts.end());
        return out;
    };
    for (Ring& ring : rings) {
        for (Run& run : ring.runs) {
            const size_t n = run.pieces.size();
            const size_t joins = run.closed ? n : n - 1;
            // the run's new edge round, as one line of points: out from its
            // first vertex, along each picked edge's points carried out, and
            // where two picked edges meet at a corner the face turns round
            // (convex), their new edges carried on to meet; back to its last
            // vertex
            std::vector<gp_Pnt2d> line;
            const auto add = [&](const gp_Pnt2d& q) {
                if (line.empty() || at3d(line.back()).Distance(at3d(q)) > 1e-7 * std::max(1.0, distance)) {
                    line.push_back(q);
                }
            };
            for (size_t k = 0; k < n; ++k) {
                const Piece& p1 = run.pieces[k];
                for (const gp_Pnt2d& q : p1.far) {
                    add(q);
                }
                if (k >= joins) {
                    continue;
                }
                const Piece& p2 = run.pieces[(k + 1) % n];
                // which way the face turns there, in its parameters: left
                // round it (the face's outer side runs anticlockwise) is
                // convex
                const size_t e = p1.at.size() - 1;
                const gp_Vec2d t1(p1.at[e - 1], p1.at[e]);
                const gp_Vec2d t2(p2.at[0], p2.at[1]);
                const gp_Pnt2d a = p1.far.back();
                const gp_Pnt2d b = p2.far.front();
                if (t1.Crossed(t2) <= 0 || at3d(a).Distance(at3d(b)) < 1e-7 * std::max(1.0, distance)) {
                    continue;
                }
                const gp_Vec2d da(p1.far[p1.far.size() - 2], a);
                const gp_Vec2d db(b, p2.far[1]);
                const double den = da.Crossed(db);
                if (std::abs(den) > 1e-300) {
                    // where they meet: on past the first's end (`sa` along
                    // it) and before the second's start (`sb` along it from
                    // there, back); a corner sharper than that is cut across
                    const gp_Vec2d w(a, b);
                    const double sa = w.Crossed(db) / den;
                    const double sb = w.Crossed(da) / den;
                    const gp_Pnt2d m(a.XY() + da.XY() * sa);
                    if (sa > 0 && sb < 0 && at3d(m).Distance(at3d(p1.at.back())) <= 3 * distance) {
                        add(m);
                    }
                }
            }
            // its ends: back to the first and last vertices, straight out;
            // beside a seam, the seam carried on to meet it
            bool seamStart = false, seamEnd = false;
            gp_Pnt2d seamFirst, seamLast;
            if (run.closed) {
                add(line.front());
            }
            else {
                const gp_Pnt2d from = run.pieces.front().at.front();
                const gp_Pnt2d to = run.pieces.back().at.back();
                const SeamEnd s0 = seamBeside(ring, run.first - 1, from);
                const SeamEnd s1 = seamBeside(ring, run.first + static_cast<int>(n), to);
                const gp_Vec2d shift(from, to);
                const int c = s0.c;
                const double period = !s0.on ? 0.0
                    : c == 1 ? (roomHere->IsUPeriodic() ? roomHere->UPeriod() : 0.0)
                             : (roomHere->IsVPeriodic() ? roomHere->VPeriod() : 0.0);
                const bool round = s0.on && s1.on && s1.c == c && period > 0
                    && TopExp::FirstVertex(run.pieces.front().edge, Standard_True)
                           .IsSame(TopExp::LastVertex(run.pieces.back().edge, Standard_True))
                    && std::abs(std::abs(shift.Coord(c)) - period) <= 1e-6 * period && std::abs(shift.Coord(3 - c)) <= 1e-6 * period;
                std::vector<gp_Pnt2d> ended;
                const auto push = [&](const gp_Pnt2d& q) {
                    if (ended.empty() || at3d(ended.back()).Distance(at3d(q)) > 1e-7 * std::max(1.0, distance)) {
                        ended.push_back(q);
                    }
                };
                if (round && line.size() >= 2) {
                    // all the way round: the line a period on either side, cut
                    // where it crosses into the face nearest its start, and a
                    // period on from there
                    const double side = shift.Coord(c) > 0 ? 1.0 : -1.0;
                    const auto inside = [&](const gp_Pnt2d& q) { return (q.Coord(c) - s0.s) * side; };
                    const size_t m = line.size();
                    std::vector<gp_Pnt2d> ext;
                    for (int k = -1; k <= 1; ++k) {
                        for (const gp_Pnt2d& q : line) {
                            ext.push_back(q.Translated(shift * k));
                        }
                    }
                    size_t best = ext.size();
                    const auto off = [&](size_t j) { return j > m - 1 ? j - (m - 1) : (m - 1) - j; };
                    for (size_t j = 0; j + m + 1 < ext.size(); ++j) {
                        if (inside(ext[j]) < 0 && inside(ext[j + 1]) >= 0 && (best == ext.size() || off(j) < off(best))) {
                            best = j;
                        }
                    }
                    if (best < ext.size()) {
                        const double t = inside(ext[best]) / (inside(ext[best]) - inside(ext[best + 1]));
                        gp_Pnt2d x0(ext[best].XY() + (ext[best + 1].XY() - ext[best].XY()) * t);
                        x0.SetCoord(c, s0.s);
                        push(from);
                        push(x0);
                        for (size_t j = best + 1; j <= best + m; ++j) {
                            push(ext[j]);
                        }
                        push(x0.Translated(shift));
                        push(to);
                        run.seamed = true;
                        run.shift = shift;
                        run.startC = run.endC = c;
                        run.startS = s0.s;
                        run.endS = s0.s + shift.Coord(c);
                        seamStart = seamEnd = true;
                        seamFirst = x0;
                        seamLast = x0.Translated(shift);
                    }
                }
                if (!run.seamed) {
                    // beside a seam at one end: cut off at the seam's line
                    std::vector<gp_Pnt2d> pts = line;
                    const auto sideOf = [&](const SeamEnd& seam, const Piece& piece) {
                        const double d = piece.at[piece.at.size() / 2].Coord(seam.c) - seam.s;
                        return std::abs(d) <= 1e-12 ? 0.0 : (d > 0 ? 1.0 : -1.0);
                    };
                    const double side0 = s0.on ? sideOf(s0, run.pieces.front()) : 0.0;
                    if (side0 != 0.0) {
                        std::vector<gp_Pnt2d> cut = fromSeam(pts, s0, side0);
                        if (!cut.empty()) {
                            pts = cut;
                            seamStart = true;
                            seamFirst = pts.front();
                            run.startC = s0.c;
                            run.startS = s0.s;
                        }
                    }
                    const double side1 = s1.on ? sideOf(s1, run.pieces.back()) : 0.0;
                    if (side1 != 0.0) {
                        std::vector<gp_Pnt2d> back(pts.rbegin(), pts.rend());
                        std::vector<gp_Pnt2d> cut = fromSeam(back, s1, side1);
                        if (!cut.empty()) {
                            pts.assign(cut.rbegin(), cut.rend());
                            seamEnd = true;
                            seamLast = pts.back();
                            run.endC = s1.c;
                            run.endS = s1.s;
                        }
                    }
                    // at a knit carried on, ended on it
                    if (run.startBound) {
                        pts = boundedStart(pts, *run.startBound);
                    }
                    if (run.endBound) {
                        pts = boundedEnd(pts, *run.endBound);
                    }
                    if (!run.startBound) {
                        push(from);
                    }
                    for (const gp_Pnt2d& q : pts) {
                        push(q);
                    }
                    if (!run.endBound) {
                        push(to);
                    }
                }
                line = ended;
            }
            // where it crosses itself (a picked edge curved tighter than the
            // distance, the new edges of a corner the face turns into), the
            // loop between cut out: the part between the crossing for a run
            // whose ends are held at its vertices; the smaller of the two
            // loops for a whole wire, whose line starts anywhere round it
            for (bool again = true; again;) {
                again = false;
                for (size_t i = 0; i + 3 < line.size() && !again; ++i) {
                    for (size_t j = line.size() - 2; j >= i + 2 && !again; --j) {
                        gp_Pnt2d x;
                        if (!segmentsCross(line[i], line[i + 1], line[j], line[j + 1], &x)) {
                            continue;
                        }
                        std::vector<gp_Pnt2d> inner {x};
                        inner.insert(inner.end(), line.begin() + static_cast<long>(i) + 1, line.begin() + static_cast<long>(j) + 1);
                        std::vector<gp_Pnt2d> outer {x};
                        outer.insert(outer.end(), line.begin() + static_cast<long>(j) + 1, line.end() - (run.closed ? 1 : 0));
                        outer.insert(outer.end(), line.begin() + (run.closed ? 1 : 0), line.begin() + static_cast<long>(i) + 1);
                        if (run.closed && std::abs(signedArea(inner)) > std::abs(signedArea(outer))) {
                            line = inner;
                            line.push_back(x);
                        }
                        else if (run.closed) {
                            line = outer;
                            line.push_back(x);
                        }
                        else {
                            std::vector<gp_Pnt2d> cut(line.begin(), line.begin() + static_cast<long>(i) + 1);
                            cut.push_back(x);
                            cut.insert(cut.end(), line.begin() + static_cast<long>(j) + 1, line.end());
                            line = cut;
                        }
                        again = true;
                    }
                }
            }
            const bool bounded = run.startBound || run.endBound;
            if (line.size() < (run.closed ? 4u : bounded ? 2u : 3u)) {
                said(words(runsInto));
            }
            // a seam carried on is an edge of its own, a straight line along
            // it, where a loop cut out has left it be
            seamStart = seamStart && line.size() >= 4 && line[1].IsEqual(seamFirst, 0.0);
            seamEnd = seamEnd && line.size() >= 4 && line[line.size() - 2].IsEqual(seamLast, 0.0);
            run.seamed = run.seamed && seamStart && seamEnd;
            run.startC = seamStart ? run.startC : 0;
            run.endC = seamEnd ? run.endC : 0;
            // its edges: the line broken where it turns sharply, each a
            // straight line or a curve through its points
            std::vector<std::vector<gp_Pnt2d>>& made = run.made;
            made.push_back({line[0]});
            for (size_t i = 1; i < line.size(); ++i) {
                made.back().push_back(line[i]);
                if (i + 1 == line.size()) {
                    break;
                }
                const gp_Vec d1(at3d(line[i - 1]), at3d(line[i]));
                const gp_Vec d2(at3d(line[i]), at3d(line[i + 1]));
                const bool atSeam = (seamStart && i == 1) || (seamEnd && i + 2 == line.size());
                if (atSeam || (d1.Magnitude() > 1e-12 && d2.Magnitude() > 1e-12 && d1.Angle(d2) > 20.0 * M_PI / 180.0)) {
                    made.push_back({line[i]});
                }
            }
            // a knit carried on is the first or last edge
            if (run.startBound) {
                made.insert(made.begin(), run.startBound->uv);
            }
            if (run.endBound) {
                made.emplace_back(run.endBound->uv.rbegin(), run.endBound->uv.rend());
            }
            run.seamed = run.seamed && made.size() >= 3;
            if (made.size() < 2) {
                run.startC = run.endC = 0;
            }
        }
    }
    // two runs beside one seam from either side, at one vertex: their seam
    // pieces are one seam carried on, to the same height, halfway between
    // where each would take it (as a run all the way round is with itself)
    for (Ring& ring : rings) {
        for (size_t x = 0; x < ring.runs.size(); ++x) {
            Run& rx = ring.runs[x];
            if (rx.seamed) {
                rx.pairedFrom = rx.pairedTo = static_cast<int>(x);
            }
        }
        for (size_t x = 0; x < ring.runs.size(); ++x) {
            Run& rx = ring.runs[x];
            if (rx.seamed || rx.endC == 0 || rx.pairedTo >= 0) {
                continue;
            }
            const int c = rx.endC;
            const bool periodic = c == 1 ? roomHere->IsUPeriodic() : roomHere->IsVPeriodic();
            const double period = !periodic ? 0.0 : c == 1 ? roomHere->UPeriod() : roomHere->VPeriod();
            const TopoDS_Vertex at = TopExp::LastVertex(rx.pieces.back().edge, Standard_True);
            for (size_t y = 0; y < ring.runs.size() && period > 0; ++y) {
                Run& ry = ring.runs[y];
                if (y == x || ry.seamed || ry.startC != c || ry.pairedFrom >= 0
                    || !TopExp::FirstVertex(ry.pieces.front().edge, Standard_True).IsSame(at)
                    || std::abs(std::abs(rx.endS - ry.startS) - period) > 1e-6 * period) {
                    continue;
                }
                gp_Pnt2d& a = rx.made.back().front();
                gp_Pnt2d& b = ry.made.front().back();
                const double h = 0.5 * (a.Coord(3 - c) + b.Coord(3 - c));
                a.SetCoord(3 - c, h);
                b.SetCoord(3 - c, h);
                rx.made[rx.made.size() - 2].back() = a;
                ry.made[1].front() = b;
                rx.pairedTo = static_cast<int>(y);
                ry.pairedFrom = static_cast<int>(x);
                ry.shift = c == 1 ? gp_Vec2d(rx.endS - ry.startS, 0.0) : gp_Vec2d(0.0, rx.endS - ry.startS);
                break;
            }
        }
    }
    // nothing new crosses an edge kept, another new one, or itself
    std::vector<std::vector<gp_Pnt2d>> kept;
    for (const Ring& ring : rings) {
        for (size_t i = 0; i < ring.edges.size(); ++i) {
            if (ring.runAt[i] < 0) {
                std::vector<gp_Pnt2d> pts;
                sampleOnFace(ring.edges[i], forward, 24, pts);
                kept.push_back(pts);
            }
        }
    }
    std::vector<std::vector<gp_Pnt2d>> fresh;
    for (const Ring& ring : rings) {
        for (const Run& run : ring.runs) {
            for (const auto& pts : run.made) {
                fresh.push_back(pts);
            }
        }
    }
    const auto crosses = [](const std::vector<gp_Pnt2d>& a, const std::vector<gp_Pnt2d>& b) {
        for (size_t i = 0; i + 1 < a.size(); ++i) {
            for (size_t j = 0; j + 1 < b.size(); ++j) {
                if (segmentsCross(a[i], a[i + 1], b[j], b[j + 1])) {
                    return true;
                }
            }
        }
        return false;
    };
    for (size_t i = 0; i < fresh.size(); ++i) {
        for (const auto& k : kept) {
            if (crosses(fresh[i], k)) {
                said(words(runsInto));
            }
        }
        for (size_t j = i; j < fresh.size(); ++j) {
            if (i == j) {
                // itself: segments not next to each other
                for (size_t a = 0; a + 1 < fresh[i].size(); ++a) {
                    for (size_t b = a + 2; b + 1 < fresh[i].size(); ++b) {
                        if (segmentsCross(fresh[i][a], fresh[i][a + 1], fresh[i][b], fresh[i][b + 1])) {
                            said(words(runsInto));
                        }
                    }
                }
            }
            else if (crosses(fresh[i], fresh[j])) {
                said(words(runsInto));
            }
        }
    }
    // all the way round a periodic surface: it would go onto itself; a face
    // already round it, past the seam it meets itself at
    {
        const bool roundU = room->IsUPeriodic() && r[1] - r[0] > room->UPeriod() - 1e-9;
        const bool roundV = room->IsVPeriodic() && r[3] - r[2] > room->VPeriod() - 1e-9;
        const double slack = 1e-9;
        for (const auto& k : fresh) {
            for (const gp_Pnt2d& q : k) {
                if ((roundU && (q.X() < r[0] - slack || q.X() > r[1] + slack)) || (roundV && (q.Y() < r[2] - slack || q.Y() > r[3] + slack))) {
                    said(words("occt-surfaces-extended-that-far-the-surface-would"));
                }
            }
        }
        double u0 = Precision::Infinite(), u1 = -Precision::Infinite(), v0 = u0, v1 = u1;
        const auto span = [&](const std::vector<gp_Pnt2d>& pts) {
            for (const gp_Pnt2d& q : pts) {
                u0 = std::min(u0, q.X());
                u1 = std::max(u1, q.X());
                v0 = std::min(v0, q.Y());
                v1 = std::max(v1, q.Y());
            }
        };
        for (const auto& k : kept) {
            span(k);
        }
        for (const auto& k : fresh) {
            span(k);
        }
        if ((room->IsUPeriodic() && !roundU && u1 - u0 > room->UPeriod() - 1e-9)
            || (room->IsVPeriodic() && !roundV && v1 - v0 > room->VPeriod() - 1e-9)) {
            said(words("occt-surfaces-extended-that-far-the-surface-would"));
        }
    }
    // the face anew, on the surface carried on where it had to be; the edges
    // it keeps given their curves on that
    BRep_Builder builder;
    TopoDS_Face grown;
    if (room == own) {
        grown = TopoDS::Face(forward.EmptyCopied());
    }
    else {
        builder.MakeFace(grown, room, loc, BRep_Tool::Tolerance(forward));
        for (TopExp_Explorer x(forward, TopAbs_EDGE); x.More(); x.Next()) {
            const TopoDS_Edge e = TopoDS::Edge(x.Current());
            if (picked.Contains(e)) {
                continue;
            }
            double f = 0, l = 0;
            if (BRep_Tool::IsClosed(e, forward)) {
                const TopoDS_Edge ef = TopoDS::Edge(e.Oriented(TopAbs_FORWARD));
                const TopoDS_Edge er = TopoDS::Edge(e.Oriented(TopAbs_REVERSED));
                const occ::handle<Geom2d_Curve> c1 = BRep_Tool::CurveOnSurface(ef, forward, f, l);
                const occ::handle<Geom2d_Curve> c2 = BRep_Tool::CurveOnSurface(er, forward, f, l);
                builder.UpdateEdge(ef, c1, c2, grown, BRep_Tool::Tolerance(e));
            }
            else {
                const occ::handle<Geom2d_Curve> c = BRep_Tool::CurveOnSurface(e, forward, f, l);
                builder.UpdateEdge(e, c, grown, BRep_Tool::Tolerance(e));
            }
        }
    }
    for (Ring& ring : rings) {
        if (ring.runs.empty()) {
            builder.Add(grown, ring.wire);
            continue;
        }
        // each run's new edges, its ends at the vertices it leaves the wire
        // at; a seam carried on made once, from the start of the run after
        // it, and used back the other way at the end of the run before it
        const size_t runs = ring.runs.size();
        std::vector<std::vector<TopoDS_Vertex>> vertices(runs);
        for (size_t r = 0; r < runs; ++r) {
            const Run& run = ring.runs[r];
            const size_t n = run.made.size();
            std::vector<TopoDS_Vertex>& v = vertices[r];
            v.resize(n + 1);
            if (run.closed) {
                const gp_Pnt2d q = run.made.front().front();
                builder.MakeVertex(v[0], roomHere->Value(q.X(), q.Y()), Precision::Confusion());
                v[n] = v[0];
            }
            else {
                v[0] = TopExp::FirstVertex(run.pieces.front().edge, Standard_True);
                v[n] = TopExp::LastVertex(run.pieces.back().edge, Standard_True);
            }
            for (size_t k = 1; k < n; ++k) {
                if (k == 1 && run.startBound) {
                    v[k] = run.startBound->far;
                    continue;
                }
                if (k + 1 == n && run.endBound) {
                    v[k] = run.endBound->far;
                    continue;
                }
                const gp_Pnt2d q = run.made[k].front();
                builder.MakeVertex(v[k], roomHere->Value(q.X(), q.Y()), Precision::Confusion());
            }
        }
        for (size_t r = 0; r < runs; ++r) {
            const int to = ring.runs[r].pairedTo;
            if (to >= 0) {
                vertices[r][ring.runs[r].made.size() - 1] = vertices[static_cast<size_t>(to)][1];
            }
        }
        std::vector<TopoDS_Edge> seams(runs);
        for (size_t r = 0; r < runs; ++r) {
            const Run& run = ring.runs[r];
            if (run.pairedFrom >= 0) {
                seams[r] = seamOnFace(grown, run.made[0].front(), run.made[0].back(), run.shift, vertices[r][0], vertices[r][1]);
            }
        }
        std::vector<std::vector<TopoDS_Edge>> runEdges;
        for (size_t r = 0; r < runs; ++r) {
            const Run& run = ring.runs[r];
            const size_t n = run.made.size();
            std::vector<TopoDS_Edge> edges;
            for (size_t k = 0; k < n; ++k) {
                // a knit carried on: its one edge, given its curve on this face
                const Bound* bound = k == 0 ? run.startBound : k + 1 == n ? run.endBound : nullptr;
                if (bound) {
                    builder.UpdateEdge(bound->edge, bound->pcurve, grown, BRep_Tool::Tolerance(bound->edge));
                    edges.push_back(TopoDS::Edge(bound->edge.Oriented(k == 0 ? TopAbs_FORWARD : TopAbs_REVERSED)));
                }
                else if (k == 0 && run.pairedFrom >= 0) {
                    edges.push_back(seams[r]);
                }
                else if (k + 1 == n && run.pairedTo >= 0) {
                    edges.push_back(TopoDS::Edge(seams[static_cast<size_t>(run.pairedTo)].Reversed()));
                }
                else {
                    edges.push_back(curveOnFace(grown, run.made[k], vertices[r][k], vertices[r][k + 1]));
                }
            }
            runEdges.push_back(edges);
        }
        TopoDS_Wire again;
        builder.MakeWire(again);
        const int n = static_cast<int>(ring.edges.size());
        if (ring.runs.size() == 1 && ring.runs.front().closed) {
            for (const TopoDS_Edge& e : runEdges.front()) {
                builder.Add(again, e);
            }
        }
        else {
            for (int i = 0; i < n; ++i) {
                const int at = ring.runAt[static_cast<size_t>(i)];
                if (at < 0) {
                    builder.Add(again, ring.edges[static_cast<size_t>(i)]);
                }
                else if (ring.runs[static_cast<size_t>(at)].first == i) {
                    for (const TopoDS_Edge& e : runEdges[static_cast<size_t>(at)]) {
                        builder.Add(again, e);
                    }
                }
            }
        }
        again.Closed(Standard_True);
        builder.Add(grown, again);
    }
    grown.Orientation(face.Orientation());
    if (!valid(grown) || areaOf(grown) <= areaOf(face) + Precision::Confusion()) {
        said(words("occt-surfaces-same-surface-cannot-build-that"));
    }
    return grown;
}

}  // namespace

// Extend Surface (the kernel's surfacegeom.extend): a surface grown
// `distance` mm past the open edges `picks` name ((kind, index) pairs: 1
// an edge, 2 a face, each 1-based; a face all its open edges), Linear or
// Same Surface, the extensions sewn to it into one shell (before the
// refine that makes each one face with the face it carries on, which the
// caller runs). Two faces knitted along an edge, both extended where it
// ends, are carried on along it together; where that cannot
// be built, each grown on its own, as before. Input 0 is `shape`.
Made extend_edges(const Shape& shape, rust::Slice<const uint32_t> picks, double distance, bool linear)
{
    bool knitted = false;
    try {
        return extendEdges(shape, picks, distance, linear, true, &knitted);
    }
    catch (const Standard_Failure&) {
        if (!knitted) {
            throw;
        }
    }
    return extendEdges(shape, picks, distance, linear, false);
}

// The same, knitted faces carried on together or (`joined` false, as Cut
// carries a surface on) each on its own; `joinedAny` set where any was.
Made extendEdges(const Shape& shape, rust::Slice<const uint32_t> picks, double distance, bool linear, bool joined, bool* joinedAny)
{
    bool knitted = false;
    struct Tell {
        bool& knitted;
        bool* to;
        ~Tell()
        {
            if (to) {
                *to = knitted;
            }
        }
    } tell {knitted, joinedAny};
    if (!(distance > 1e-9) || !std::isfinite(distance)) {
        said(words("occt-surfaces-type-how-far-it-extends"));
    }
    const EdgeFaces uses(shape.shape);
    ShapeMap allFaces, allEdges;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, allFaces);
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, allEdges);
    std::vector<std::pair<TopoDS_Edge, TopoDS_Face>> chosen;
    ShapeMap seen;
    for (size_t k = 0; k + 1 < picks.size(); k += 2) {
        const uint32_t kind = picks[k];
        const int index = static_cast<int>(picks[k + 1]);
        std::vector<std::pair<TopoDS_Edge, TopoDS_Face>> found;
        if (kind == 2) {
            if (index < 1 || index > allFaces.Extent()) {
                said(words("occt-surfaces-an-edge-it-was-given-is"));
            }
            ShapeMap mine;
            TopExp::MapShapes(allFaces(index), TopAbs_EDGE, mine);
            for (int i = 1; i <= mine.Extent(); ++i) {
                std::pair<TopoDS_Edge, TopoDS_Face> o;
                if (uses.open(mine(i), o)) {
                    found.push_back(o);
                }
            }
            if (found.empty()) {
                said(words("occt-surfaces-that-face-has-no-open-edge"));
            }
        }
        else {
            if (index < 1 || index > allEdges.Extent()) {
                said(words("occt-surfaces-an-edge-it-was-given-is"));
            }
            std::pair<TopoDS_Edge, TopoDS_Face> o;
            if (!uses.open(allEdges(index), o)) {
                said(words("occt-surfaces-extend-surface-takes-open-edges-where"));
            }
            found.push_back(o);
        }
        for (const auto& o : found) {
            if (!seen.Contains(o.first)) {
                seen.Add(o.first);
                chosen.push_back(o);
            }
        }
    }
    if (chosen.empty()) {
        said(words("occt-surfaces-pick-the-edges-to-extend"));
    }
    std::vector<TopoDS_Shape> strips;
    ShapeMap replaced;
    // the least tolerance the extensions are sewn at
    double least = 0.0;
    // each face grown anew in its own surface, and the face it grows
    std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> regrown;
    const std::vector<Knit> knits = joined ? knitsOf(shape.shape, uses, chosen) : std::vector<Knit> {};
    if (linear) {
        // at a knit, both strips end on one straight line on from it, the
        // way the knit goes, `distance` out the way between theirs: each
        // strip's far edge moved onto its end there
        struct Moved {
            TopoDS_Vertex at;
            TopoDS_Shape edge;
            gp_Vec by;
        };
        std::vector<Moved> moved;
        std::vector<gp_Pnt> met;
        for (const Knit& knit : knits) {
            // where it cannot be (its curve does not go on, or goes on almost
            // along the edges extended), each strip as it is
            gp_Vec on;
            std::array<gp_Vec, 2> way;
            try {
                if (!waysAt(knit, on, way)) {
                    continue;
                }
            }
            catch (const Standard_Failure&) {
                continue;
            }
            gp_Vec w = way[0] + way[1];
            const double c = w.Magnitude() > 1e-6 ? on.Dot(w.Normalized()) : 0.0;
            if (c < 0.3) {
                continue;
            }
            // from where each edge itself ends there (within the vertex's
            // tolerance of it), so both far edges end on the one point
            const gp_Pnt v = BRep_Tool::Pnt(knit.at);
            const gp_Pnt end = v.Translated(on * (distance / c));
            std::array<gp_Vec, 2> by;
            for (size_t i = 0; i < 2; ++i) {
                const gp_Pnt own = edgeAt(knit.edges[i], BRep_Tool::Parameter(knit.at, knit.edges[i]));
                by[i] = gp_Vec(own.Translated(way[i] * distance), end);
            }
            // both going out along the knit already (planes square to it)
            if (by[0].Magnitude() < 1e-9 && by[1].Magnitude() < 1e-9) {
                continue;
            }
            for (size_t i = 0; i < 2; ++i) {
                moved.push_back({knit.at, knit.edges[i], by[i]});
            }
            met.push_back(v);
            // the two strips' sides from it sewn as one, however far apart
            // the edges end within its tolerance
            least = std::max(least, 2.5 * BRep_Tool::Tolerance(knit.at));
        }
        knitted = !moved.empty();
        const auto shiftAt = [&](const TopoDS_Edge& edge, bool first) {
            for (const Moved& m : moved) {
                if (!m.edge.IsSame(edge)) {
                    continue;
                }
                const double at = BRep_Tool::Parameter(m.at, edge);
                const bool isFirst = std::abs(at - firstOf(edge)) < std::abs(at - lastOf(edge));
                if (isFirst == first) {
                    return m.by;
                }
            }
            return gp_Vec();
        };
        for (const auto& [edge, face] : chosen) {
            strips.push_back(linearStrip(edge, face, distance, shiftAt(edge, true), shiftAt(edge, false)));
        }
        for (const TopoDS_Shape& c : linearCorners(chosen, distance, met)) {
            strips.push_back(c);
        }
    }
    else {
        // each knit carried on, its bound on each of its faces
        std::list<std::pair<TopoDS_Face, Bound>> bounds;
        for (const Knit& knit : knits) {
            std::array<Bound, 2> two;
            bool carried = false;
            try {
                carried = carriedKnit(knit, distance, two);
            }
            catch (const Standard_Failure&) {
                carried = false;
            }
            if (carried) {
                bounds.emplace_back(knit.faces[0], two[0]);
                bounds.emplace_back(knit.faces[1], two[1]);
            }
        }
        knitted = !bounds.empty();
        const auto boundsOf = [&](const TopoDS_Shape& face) {
            std::vector<const Bound*> out;
            for (const auto& [f, b] : bounds) {
                if (f.IsSame(face)) {
                    out.push_back(&b);
                }
            }
            return out;
        };
        // each face with its picks: those along a side of its parameters, and
        // all of them
        struct OnFace {
            TopoDS_Face face;
            std::vector<Sided> sided;
            ShapeMap edges;
            bool trimmed = false;
        };
        std::vector<OnFace> byFace;
        for (const auto& pick : chosen) {
            const TopoDS_Edge& edge = pick.first;
            const TopoDS_Face& face = pick.second;
            Sided s;
            const bool along = sideOf(face, edge, s);
            const bool plane = BRepAdaptor_Surface(face).GetType() == GeomAbs_Plane;
            if (!along && plane && boundsOf(face).empty()) {
                // a plane carried on past any edge is the Linear strip
                strips.push_back(linearStrip(edge, face, distance));
                continue;
            }
            auto it = std::find_if(byFace.begin(), byFace.end(), [&](const auto& x) { return x.face.IsSame(face); });
            if (it == byFace.end()) {
                byFace.push_back({face, {}, {}, false});
                it = byFace.end() - 1;
            }
            it->edges.Add(edge);
            if (along) {
                it->sided.push_back(s);
            }
            else {
                it->trimmed = true;
            }
        }
        for (OnFace& on : byFace) {
            bool alone = true;
            ShapeMap mine;
            TopExp::MapShapes(on.face, TopAbs_EDGE, mine);
            for (int i = 1; i <= mine.Extent(); ++i) {
                alone = alone && uses.count(mine(i)) <= 1;
            }
            const GeomAbs_SurfaceType type = BRepAdaptor_Surface(on.face).GetType();
            const std::vector<const Bound*> atKnits = boundsOf(on.face);
            // its sides carried on as strips of its surface, as before, where
            // that is the face grown: else, or where they cannot be, the face
            // grown across its picks in its own surface; and
            // where it ends at a knit carried on, which strips cannot end at
            if (atKnits.empty() && !on.trimmed && (type == GeomAbs_Plane || analytic(type) || !alone || fillsItsSurface(on.face))) {
                std::vector<TopoDS_Shape> made;
                TopoDS_Shape gone;
                bool built = false;
                try {
                    made = sameStrips(on.face, on.sided, distance, alone, gone);
                    built = true;
                }
                catch (const Standard_Failure&) {
                    if (type == GeomAbs_Plane) {
                        throw;
                    }
                }
                if (built) {
                    strips.insert(strips.end(), made.begin(), made.end());
                    if (!gone.IsNull()) {
                        replaced.Add(on.face);
                    }
                    continue;
                }
            }
            const TopoDS_Face grown = grownAcross(on.face, on.edges, distance, atKnits);
            strips.push_back(grown);
            replaced.Add(on.face);
            regrown.emplace_back(on.face, grown);
        }
    }
    std::vector<TopoDS_Shape> all;
    for (const TopoDS_Shape& f : facesOf(shape.shape)) {
        if (!replaced.Contains(f)) {
            all.push_back(f);
        }
    }
    all.insert(all.end(), strips.begin(), strips.end());
    std::unique_ptr<BRepBuilderAPI_Sewing> sewing;
    const TopoDS_Shape whole = shellOf(all, &sewing, least);
    const Maps res(whole);
    Runs runs;
    const Maps in(shape.shape);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            const TopoDS_Shape kept = sewnOf(sewing.get(), s);
            const int j = res.of[k].FindIndex(kept);
            if (j > 0) {
                runs.link(0, k, i, kept.IsSame(s) ? Same : Modified, k, j);
            }
        }
    }
    for (const auto& [was, grown] : regrown) {
        const int i = in.of[2].FindIndex(was);
        const int j = res.of[2].FindIndex(sewnOf(sewing.get(), grown));
        if (i > 0 && j > 0) {
            runs.link(0, 2, i, Modified, 2, j);
        }
    }
    return made(whole, runs);
}

// Where an Extend's handle starts and the way it points (surfacegeom.handle):
// an open edge's middle and the way out of its face.
std::array<double, 6> edge_handle(const Shape& shape, uint32_t edge)
{
    ShapeMap allEdges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, allEdges);
    if (edge < 1 || static_cast<int>(edge) > allEdges.Extent()) {
        throw Standard_Failure("cad-occt: no such edge");
    }
    const EdgeFaces uses(shape.shape);
    std::pair<TopoDS_Edge, TopoDS_Face> o;
    if (!uses.open(allEdges(static_cast<int>(edge)), o)) {
        throw Standard_Failure("cad-occt: not an open edge");
    }
    const double mid = (firstOf(o.first) + lastOf(o.first)) / 2;
    const gp_Pnt p = edgeAt(o.first, mid);
    const gp_Vec w = outwardAt(o.first, o.second, mid);
    return {p.X(), p.Y(), p.Z(), w.X(), w.Y(), w.Z()};
}

// Which side of a tool's face the piece it cut lies on, by the way into the
// piece where the cut made its face, or its open edge (a surface's piece):
// 1 in front of the tool's face, -1 behind it, 0 where the two only touch.
int32_t side_of(const Shape& piece, bool face, uint32_t index, const Shape& tool, uint32_t tool_face)
{
    ShapeMap of;
    TopExp::MapShapes(piece.shape, face ? TopAbs_FACE : TopAbs_EDGE, of);
    ShapeMap tools;
    TopExp::MapShapes(tool.shape, TopAbs_FACE, tools);
    if (index < 1 || static_cast<int>(index) > of.Extent() || tool_face < 1
        || static_cast<int>(tool_face) > tools.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    gp_Pnt at;
    gp_Vec out;
    if (face) {
        // as the piece has it: a map keeps the first orientation it met,
        // and a solid's faces are met once each
        std::tie(at, out) = arrowOf(TopoDS::Face(of(static_cast<int>(index))));
    }
    else {
        const EdgeFaces uses(piece.shape);
        std::pair<TopoDS_Edge, TopoDS_Face> o;
        if (!uses.open(of(static_cast<int>(index)), o)) {
            return 0;
        }
        const double mid = (firstOf(o.first) + lastOf(o.first)) / 2;
        at = edgeAt(o.first, mid);
        out = outwardAt(o.first, o.second, mid);
    }
    const TopoDS_Face by = TopoDS::Face(tools(static_cast<int>(tool_face)));
    double u = 0, v = 0;
    if (!parameterOn(surfaceOf(by), at, u, v)) {
        return 0;
    }
    const double way = -out.Dot(normalAt(by, u, v));
    if (std::isnan(way) || std::abs(way) < 1e-3) {
        return 0;
    }
    return way > 0 ? 1 : -1;
}

// A shape's open edges (an edge one face bounds, not degenerated, not a
// seam), 1-based in its edge map.
std::unique_ptr<std::vector<uint32_t>> open_edges(const Shape& shape)
{
    auto out = std::make_unique<std::vector<uint32_t>>();
    const EdgeFaces uses(shape.shape);
    ShapeMap allEdges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, allEdges);
    for (int i = 1; i <= allEdges.Extent(); ++i) {
        std::pair<TopoDS_Edge, TopoDS_Face> o;
        if (uses.open(allEdges(i), o)) {
            out->push_back(static_cast<uint32_t>(i));
        }
    }
    return out;
}

// ------------------------------------------------------- Split Surface

namespace {

// A curve of a sketch that ends on its own (Split Surface's Extend): where,
// the way straight on out of it, and the curve (1-based in the curves'
// edge map).
struct FreeEnd {
    gp_Pnt at;
    gp_Vec out;
    int edge;
};

// The ends of `curves` no other curve goes on from: a vertex only one edge
// ends at (a closed edge ends at its vertex twice), each with the way out
// of its curve there, in the plane square to `n`.
std::vector<FreeEnd> freeEnds(const TopoDS_Shape& curves, const gp_Vec& n)
{
    ShapeMap edges;
    TopExp::MapShapes(curves, TopAbs_EDGE, edges);
    ShapeMap vertices;
    std::vector<int> uses;
    std::vector<FreeEnd> last;
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Edge e = TopoDS::Edge(edges(i));
        if (BRep_Tool::Degenerated(e)) {
            continue;
        }
        TopoDS_Vertex first, second;
        TopExp::Vertices(e, first, second);
        if (first.IsNull() || second.IsNull()) {
            continue;
        }
        const BRepAdaptor_Curve c(e);
        const double t0 = c.FirstParameter();
        const double t1 = c.LastParameter();
        for (int side = 0; side < 2; ++side) {
            const TopoDS_Vertex& v = side == 0 ? first : second;
            const double t = side == 0 ? t0 : t1;
            gp_Pnt p;
            gp_Vec d;
            c.D1(t, p, d);
            gp_Vec out = side == 0 ? -d : d;
            if (d.Magnitude() < 1e-9) {
                // a curve that starts still: the way from a point just in
                const double in = side == 0 ? t0 + 1e-3 * (t1 - t0) : t1 - 1e-3 * (t1 - t0);
                out = gp_Vec(c.Value(in), p);
            }
            out -= n * out.Dot(n);
            int k = vertices.FindIndex(v);
            if (k <= 0) {
                k = vertices.Add(v);
                uses.push_back(0);
                last.push_back({BRep_Tool::Pnt(v), gp_Vec(), i});
            }
            uses[k - 1] += 1;
            if (out.Magnitude() > 1e-12) {
                last[k - 1] = {BRep_Tool::Pnt(v), out.Normalized(), i};
            }
        }
    }
    std::vector<FreeEnd> free;
    for (size_t k = 0; k < uses.size(); ++k) {
        if (uses[k] == 1 && last[k].out.Magnitude() > 0.5) {
            free.push_back(last[k]);
        }
    }
    return free;
}

// The largest tolerance of `s`'s edges and vertices.
double toleranceOf(const TopoDS_Shape& s)
{
    double t = Precision::Confusion();
    for (TopExp_Explorer x(s, TopAbs_EDGE); x.More(); x.Next()) {
        t = std::max(t, BRep_Tool::Tolerance(TopoDS::Edge(x.Current())));
    }
    for (TopExp_Explorer x(s, TopAbs_VERTEX); x.More(); x.Next()) {
        t = std::max(t, BRep_Tool::Tolerance(TopoDS::Vertex(x.Current())));
    }
    return t;
}

// Whether vertex `v` touches `s` (within both's tolerances).
bool touches(const TopoDS_Vertex& v, const TopoDS_Shape& s, double tol)
{
    if (s.IsNull()) {
        return false;
    }
    BRepExtrema_DistShapeShape d(v, s);
    return d.IsDone() && d.Value() <= BRep_Tool::Tolerance(v) + tol + 1e-7;
}

// How many ends of `edges`' edges each of their vertices is (a closed edge
// is two at its vertex).
void endsAt(const std::vector<TopoDS_Shape>& edges, ShapeMap& vertices, std::vector<int>& count)
{
    for (const TopoDS_Shape& s : edges) {
        const TopoDS_Edge e = TopoDS::Edge(s);
        if (BRep_Tool::Degenerated(e)) {
            continue;
        }
        TopoDS_Vertex a, b;
        TopExp::Vertices(e, a, b);
        for (const TopoDS_Vertex& v : {a, b}) {
            if (v.IsNull()) {
                continue;
            }
            int k = vertices.FindIndex(v);
            if (k <= 0) {
                k = vertices.Add(v);
                count.push_back(0);
            }
            count[k - 1] += 1;
        }
    }
}

// Where the curves on the faces stop inside them: an end of one of
// `edges` on no edge of the faces (`boundary`) and on no other of `edges`
// (a curve that ends on another splits as it is).
std::vector<gp_Pnt> looseEnds(const std::vector<TopoDS_Shape>& edges, const TopoDS_Shape& boundary)
{
    ShapeMap vertices;
    std::vector<int> count;
    endsAt(edges, vertices, count);
    const double atBoundary = toleranceOf(boundary);
    std::vector<gp_Pnt> out;
    for (int k = 1; k <= vertices.Extent(); ++k) {
        if (count[k - 1] != 1) {
            continue;
        }
        const TopoDS_Vertex v = TopoDS::Vertex(vertices(k));
        if (touches(v, boundary, atBoundary)) {
            continue;
        }
        std::vector<TopoDS_Shape> others;
        for (const TopoDS_Shape& e : edges) {
            TopoDS_Vertex a, b;
            TopExp::Vertices(TopoDS::Edge(e), a, b);
            if (!v.IsSame(a) && !v.IsSame(b)) {
                others.push_back(e);
            }
        }
        if (!others.empty()) {
            const TopoDS_Compound rest = compoundOf(others);
            if (touches(v, rest, toleranceOf(rest))) {
                continue;
            }
        }
        out.push_back(BRep_Tool::Pnt(v));
    }
    return out;
}

// Whether a face of `shape` holds an edge that stops inside it: a vertex
// only one of the face's edges ends at.
bool looseIn(const TopoDS_Shape& shape)
{
    for (TopExp_Explorer f(shape, TopAbs_FACE); f.More(); f.Next()) {
        ShapeMap edges;
        TopExp::MapShapes(f.Current(), TopAbs_EDGE, edges);
        std::vector<TopoDS_Shape> list;
        for (int i = 1; i <= edges.Extent(); ++i) {
            list.push_back(edges(i));
        }
        ShapeMap vertices;
        std::vector<int> count;
        endsAt(list, vertices, count);
        for (int c : count) {
            if (c == 1) {
                return true;
            }
        }
    }
    return false;
}

// The edges of `section` reached from where it touches `start`, along
// them through the vertices they share.
std::vector<TopoDS_Shape> runFrom(const TopoDS_Shape& section, const gp_Pnt& start, double tol)
{
    AncestorMap edgesOf;
    TopExp::MapShapesAndAncestors(section, TopAbs_VERTEX, TopAbs_EDGE, edgesOf);
    std::vector<int> todo;
    for (int i = 1; i <= edgesOf.Extent(); ++i) {
        const TopoDS_Vertex v = TopoDS::Vertex(edgesOf.FindKey(i));
        if (BRep_Tool::Pnt(v).Distance(start) <= tol + BRep_Tool::Tolerance(v)) {
            todo.push_back(i);
        }
    }
    ShapeMap seenVertices;
    ShapeMap seenEdges;
    std::vector<TopoDS_Shape> out;
    while (!todo.empty()) {
        const int i = todo.back();
        todo.pop_back();
        const TopoDS_Shape& v = edgesOf.FindKey(i);
        if (seenVertices.Contains(v)) {
            continue;
        }
        seenVertices.Add(v);
        for (const TopoDS_Shape& e : edgesOf(i)) {
            if (seenEdges.Contains(e)) {
                continue;
            }
            seenEdges.Add(e);
            out.push_back(e);
            TopoDS_Vertex a, b;
            TopExp::Vertices(TopoDS::Edge(e), a, b);
            for (const TopoDS_Vertex& w : {a, b}) {
                const int j = w.IsNull() ? 0 : edgesOf.FindIndex(w);
                if (j > 0 && !seenVertices.Contains(w)) {
                    todo.push_back(j);
                }
            }
        }
    }
    return out;
}

// One tool edge of a split: it, the curve it lies under (1-based in the
// curves' edges) and the face it lies on (in the shape's faces).
struct Splitting {
    TopoDS_Shape edge;
    int curve;
    int face;
};

// Where `sweep` crosses `region`, approximated (a swept spline crossing a
// surface is otherwise a polyline): each edge with the face of `region`
// it lies on, and the face of the sweep it lies on.
struct Crossed {
    TopoDS_Shape edge;
    TopoDS_Shape face;
    TopoDS_Shape swept;
};

std::vector<Crossed> crossingOf(
    const TopoDS_Shape& region,
    const TopoDS_Shape& sweep,
    const CancelFlag& cancel,
    TopoDS_Shape& whole
)
{
    // a wall made from the curve swept lies on the sweep
    const std::vector<TopoDS_Shape> both {region, sweep};
    occ::handle<Progress> meeting = new Progress(cancel);
    const std::unique_ptr<BRepAlgoAPI_Section> crossed = over_skins<BRepAlgoAPI_Section>(
        both, 0.0, worthThreads({region}), false, meeting->Start(), BOPAlgo_SectionAttribute(true, true, false)
    );
    stopIfCancelled(cancel);
    BRepAlgoAPI_Section& section = *crossed;
    NCollection_List<TopoDS_Shape> args, tools;
    args.Append(region);
    tools.Append(sweep);
    section.SetArguments(args);
    section.SetTools(tools);
    section.Approximation(Standard_True);
    section.ComputePCurveOn1(Standard_True);
    section.SetNonDestructive(Standard_True);
    section.SetRunParallel(worthThreads({region}));
    occ::handle<Progress> progress = new Progress(cancel);
    section.Build(progress->Start());
    stopIfCancelled(cancel);
    if (!section.IsDone()) {
        said(words("occt-surfaces-the-curves-could-not-be-swept"));
    }
    whole = section.Shape();
    std::vector<Crossed> out;
    ShapeMap edges;
    TopExp::MapShapes(whole, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        Crossed c {edges(i), TopoDS_Shape(), TopoDS_Shape()};
        section.HasAncestorFaceOn1(c.edge, c.face);
        section.HasAncestorFaceOn2(c.edge, c.swept);
        out.push_back(c);
    }
    return out;
}

}  // namespace

// Split Surface (Split Line by projection):
// faces `faces` (1-based) of `shape` split where `curves` (a sketch's,
// on a plane square to `normal`), swept square to their plane through the
// faces and past them, cross them. The shape stays one: a solid one solid,
// a shell one shell, with more faces. Refused: curves that miss the faces;
// a face picked that no curve splits; a curve that stops inside a face,
// unless `extend`, which carries each such end straight on along the way
// its curve leaves it, swept the same, to where it leaves the faces
// picked, and refuses an end that cannot be (it runs into a curve, its own
// or another's, before it gets there). Inputs: 0 `shape`, 1 `curves`; each
// new edge is generated by the curve it lies under and the face it lies
// on.
Made split_faces(
    const Shape& shape,
    rust::Slice<const uint32_t> faces,
    const Shape& curves,
    std::array<double, 3> normal,
    bool extend,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (shape.shape.IsNull() || curves.shape.IsNull()) {
        throw Standard_Failure("Input shape is null.");
    }
    gp_Vec n(normal[0], normal[1], normal[2]);
    if (n.Magnitude() < 1e-12) {
        throw Standard_Failure("cad-occt: no way to sweep the curves");
    }
    n.Normalize();
    const std::vector<TopoDS_Shape> chosen = picked(shape.shape, faces);
    if (chosen.empty()) {
        said(words("occt-surfaces-pick-the-faces-to-split"));
    }
    TopExp_Explorer anyVertex(curves.shape, TopAbs_VERTEX);
    if (!anyVertex.More()) {
        said(words("occt-surfaces-that-sketch-has-no-curves-to"));
    }
    const gp_Pnt origin = BRep_Tool::Pnt(TopoDS::Vertex(anyVertex.Current()));
    const TopoDS_Compound region = compoundOf(chosen);
    const Maps in(shape.shape);

    // the sweep: from past the faces on one side of the plane to past them
    // on the other, wherever the plane is
    const Bnd_Box box = boxOf(region);
    const double diag = diagonal(box);
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    double low = 1e300;
    double high = -1e300;
    for (const double x : {x0, x1}) {
        for (const double y : {y0, y1}) {
            for (const double z : {z0, z1}) {
                const double s = gp_Vec(origin, gp_Pnt(x, y, z)).Dot(n);
                low = std::min(low, s);
                high = std::max(high, s);
            }
        }
    }
    const double margin = 1.0 + 0.1 * diag;
    low -= margin;
    high += margin;
    gp_Trsf down;
    down.SetTranslation(n * low);
    const TopLoc_Location there(down);
    auto swept = [&](const TopoDS_Shape& s) {
        return BRepPrimAPI_MakePrism(s.Moved(there), n * (high - low));
    };

    // each curve's sweep, and the curve it was swept from
    ShapeMap curveEdges;
    TopExp::MapShapes(curves.shape, TopAbs_EDGE, curveEdges);
    BRepPrimAPI_MakePrism sweep = swept(curves.shape);
    const TopoDS_Shape sweepShape = sweep.Shape();
    if (!sweep.IsDone() || sweepShape.IsNull()) {
        said(words("occt-surfaces-the-sketchs-curves-cannot-be-swept"));
    }
    ShapeMap sweptFaces;
    std::vector<int> sweptFrom;
    for (int i = 1; i <= curveEdges.Extent(); ++i) {
        for (const TopoDS_Shape& f : sweep.Generated(curveEdges(i).Moved(there))) {
            if (f.ShapeType() == TopAbs_FACE && !sweptFaces.Contains(f)) {
                sweptFaces.Add(f);
                sweptFrom.push_back(i);
            }
        }
    }
    auto curveOf = [&](const TopoDS_Shape& f) {
        const int k = f.IsNull() ? 0 : sweptFaces.FindIndex(f);
        return k > 0 ? sweptFrom[k - 1] : 0;
    };

    TopoDS_Shape crossings;
    const std::vector<Crossed> crossed = crossingOf(region, sweepShape, cancel, crossings);
    if (crossed.empty()) {
        said(words("occt-surfaces-the-curves-miss-the-faces-swept"));
    }
    std::vector<Splitting> tools;
    std::vector<TopoDS_Shape> drawn;
    for (const Crossed& c : crossed) {
        tools.push_back({c.edge, curveOf(c.swept), c.face.IsNull() ? 0 : in.of[2].FindIndex(c.face)});
        drawn.push_back(c.edge);
    }

    // where a curve stops inside a face
    std::vector<TopoDS_Shape> rims;
    {
        ShapeMap m;
        TopExp::MapShapes(region, TopAbs_EDGE, m);
        for (int i = 1; i <= m.Extent(); ++i) {
            rims.push_back(m(i));
        }
    }
    const TopoDS_Compound boundary = compoundOf(rims);
    const std::vector<gp_Pnt> loose = looseEnds(drawn, boundary);
    if (!loose.empty() && !extend) {
        said(words("occt-surfaces-a-curve-stops-inside-a-face"));
    }
    if (!loose.empty()) {
        const std::vector<FreeEnd> ends = freeEnds(curves.shape, n);
        const double near = 1e-5 + toleranceOf(crossings);
        double cx0, cy0, cz0, cx1, cy1, cz1;
        box.Get(cx0, cy0, cz0, cx1, cy1, cz1);
        const gp_Pnt middle((cx0 + cx1) / 2, (cy0 + cy1) / 2, (cz0 + cz1) / 2);
        std::vector<TopoDS_Shape> taken = drawn;
        for (const gp_Pnt& p : loose) {
            stopIfCancelled(cancel);
            const FreeEnd* end = nullptr;
            for (const FreeEnd& e : ends) {
                gp_Vec d(e.at, p);
                d -= n * d.Dot(n);
                if (d.Magnitude() <= near) {
                    end = &e;
                    break;
                }
            }
            if (end == nullptr) {
                said(words("occt-surfaces-a-curves-end-cannot-be-carried"));
            }
            // straight on, far enough to leave the faces wherever it starts
            const double reach = 2 * diag + end->at.Distance(middle) + 10.0;
            const TopoDS_Edge on =
                BRepBuilderAPI_MakeEdge(end->at, end->at.Translated(end->out * reach)).Edge();
            BRepPrimAPI_MakePrism onSwept = swept(on);
            const TopoDS_Shape onShape = onSwept.Shape();
            if (!onSwept.IsDone() || onShape.IsNull()) {
                said(words("occt-surfaces-a-curves-end-cannot-be-carried"));
            }
            TopoDS_Shape onCrossings;
            const std::vector<Crossed> onCrossed = crossingOf(region, onShape, cancel, onCrossings);
            const std::vector<TopoDS_Shape> run = runFrom(onCrossings, p, near);
            if (run.empty()) {
                said(words("occt-surfaces-a-curves-end-cannot-be-carried"));
            }
            // it may meet the curves only where it starts
            const TopoDS_Compound mine = compoundOf(run);
            const TopoDS_Compound rest = compoundOf(taken);
            BRepExtrema_DistShapeShape meets(mine, rest);
            const double contact = near + toleranceOf(mine) + toleranceOf(rest);
            if (meets.IsDone() && meets.Value() <= contact) {
                for (int k = 1; k <= meets.NbSolution(); ++k) {
                    if (meets.PointOnShape1(k).Distance(p) > 10 * contact) {
                        said(words("occt-surfaces-carried-on-straight-a-curves-end"));
                    }
                }
            }
            ShapeMap inRun;
            for (const TopoDS_Shape& e : run) {
                inRun.Add(e);
            }
            for (const Crossed& c : onCrossed) {
                if (inRun.Contains(c.edge)) {
                    tools.push_back({c.edge, end->edge, c.face.IsNull() ? 0 : in.of[2].FindIndex(c.face)});
                    taken.push_back(c.edge);
                }
            }
        }
    }

    // the shape split by every curve on its faces, each a tool of its own
    // so curves that cross split each other
    stopIfCancelled(cancel);
    NCollection_List<TopoDS_Shape> args, toolList;
    args.Append(shape.shape);
    for (const Splitting& t : tools) {
        toolList.Append(t.edge);
    }
    BRepAlgoAPI_Splitter split;
    split.SetArguments(args);
    split.SetTools(toolList);
    split.SetNonDestructive(Standard_True);
    split.SetRunParallel(worthThreads({shape.shape}));
    occ::handle<Progress> progress = new Progress(cancel);
    split.Build(progress->Start());
    stopIfCancelled(cancel);
    if (!split.IsDone()) {
        said(words("occt-surfaces-the-faces-could-not-be-split"));
    }
    TopoDS_Shape out = split.Shape();
    if (shape.shape.ShapeType() != TopAbs_COMPOUND) {
        const std::vector<TopoDS_Shape> kids = childrenOf(out);
        if (kids.size() == 1) {
            out = kids.front();
        }
    }
    for (const TopoDS_Shape& f : chosen) {
        int pieces = 0;
        for (const TopoDS_Shape& x : split.Modified(f)) {
            if (x.ShapeType() == TopAbs_FACE) {
                ++pieces;
            }
        }
        if (pieces < 2) {
            said(words("occt-surfaces-the-curves-do-not-split-every"));
        }
    }
    if (looseIn(out) && !looseIn(shape.shape)) {
        said(
            extend ? words("occt-surfaces-a-curves-end-cannot-be-carried")
                   : words("occt-surfaces-a-curve-stops-inside-a-face")
        );
    }
    if (!valid(out)) {
        said(words("occt-surfaces-the-faces-split-by-the-curves"));
    }

    const Maps res(out);
    Runs runs;
    history(split, shape.shape, 0, res, runs);
    for (const Splitting& t : tools) {
        std::vector<TopoDS_Shape> images;
        for (const TopoDS_Shape& x : split.Modified(t.edge)) {
            images.push_back(x);
        }
        if (images.empty() && res.of[1].Contains(t.edge)) {
            images.push_back(t.edge);
        }
        for (const TopoDS_Shape& x : images) {
            if (t.curve > 0) {
                runs.to(res, 1, 1, t.curve, Generated, x);
            }
            if (t.face > 0) {
                runs.to(res, 0, 2, t.face, Generated, x);
            }
        }
    }
    // a closed curve's own vertex, where it lands inside a face, is made from
    // it: where a face breaks the curve's image in pieces (a freeform face, at
    // its knot lines, which move as it changes) the pieces are told apart by
    // which way round they run from it, wherever the face goes; else they
    // were told apart by place alone, and a reference to one was lost once
    // the face changed shape
    const Maps cm(curves.shape);
    ShapeMap linked;
    for (const Splitting& t : tools) {
        if (t.curve <= 0) {
            continue;
        }
        TopoDS_Vertex first, last;
        TopExp::Vertices(TopoDS::Edge(curveEdges(t.curve)), first, last);
        if (first.IsNull() || !first.IsSame(last)) {
            continue;
        }
        const int own = cm.of[0].FindIndex(first);
        if (own <= 0) {
            continue;
        }
        const gp_Pnt at = BRep_Tool::Pnt(first);
        std::vector<TopoDS_Shape> images;
        for (const TopoDS_Shape& x : split.Modified(t.edge)) {
            images.push_back(x);
        }
        if (images.empty() && res.of[1].Contains(t.edge)) {
            images.push_back(t.edge);
        }
        for (const TopoDS_Shape& x : images) {
            for (TopExp_Explorer v(x, TopAbs_VERTEX); v.More(); v.Next()) {
                const TopoDS_Vertex vx = TopoDS::Vertex(v.Current());
                if (linked.Contains(vx) || !res.of[0].Contains(vx)) {
                    continue;
                }
                gp_Vec d(at, BRep_Tool::Pnt(vx));
                d -= n * d.Dot(n);
                const double tol = BRep_Tool::Tolerance(vx) + Precision::Confusion();
                if (d.Magnitude() > tol) {
                    continue;
                }
                // on a face's edge it is that edge's already
                BRepExtrema_DistShapeShape rim(vx, boundary);
                if (rim.IsDone() && rim.Value() <= tol + toleranceOf(boundary)) {
                    continue;
                }
                linked.Add(vx);
                runs.to(res, 1, 0, own, Generated, vx);
            }
        }
    }
    return made(out, runs);
}


// ------------------------------------------------------------ Move Face

namespace {

// Face modelling: faces or edges of a body
// moved, turned or scaled by an affine map, their edges and vertices with
// them, and the faces round them following, the topology kept (OCCT's
// modifier, as its transform and its draft are made). A face round them
// keeps its surface where its new edges still lie on it (a side stretched
// along itself, a hole's wall lengthened), else, where it was flat, is made
// flat again through them; a straight edge from them to a vertex that stays
// runs straight between its ends. Everything is worked out before the
// modifier runs (`faceMove`), so its calls only look up; what cannot follow
// is refused there, in words. A similarity (moved, turned, scaled alike
// every way) moves what it moves as OCCT's transform does, curved faces
// keeping their own kind and parameters; any other map (scaled by X, Y and
// Z apart) makes a moved face a plane or a B-spline, refused for a curved
// face that closes on itself.
class FaceMove: public BRepTools_Modification {
public:
    struct NewEdge {
        occ::handle<Geom_Curve> curve; // in the shape's frame; null where degenerated
        double first = 0;
        double last = 0;
        double oldFirst = 0;
        double oldLast = 0;
        bool rigid = false; // moved by the similarity: the transform's own
    };
    struct NewFace {
        occ::handle<Geom_Surface> surface; // in the shape's frame, new or kept
        bool replaced = false; // a surface of its own (else kept)
        bool rigid = false; // moved by the similarity: the transform's own
    };

    FaceMove(const gp_GTrsf& map, const occ::handle<BRepTools_TrsfModification>& rigid)
        : map(map), rigid(rigid)
    {}

    const gp_GTrsf map;
    // the similarity's, where the map is one
    const occ::handle<BRepTools_TrsfModification> rigid;
    NCollection_DataMap<TopoDS_Shape, NewEdge, TopTools_ShapeMapHasher> edges;
    NCollection_DataMap<TopoDS_Shape, NewFace, TopTools_ShapeMapHasher> faces;
    // the vertices moved
    ShapeMap vertices;
    // an edge whose curve would not go onto a face of it
    bool lost = false;

    gp_Pnt mapped(const gp_Pnt& p) const
    {
        gp_XYZ x = p.XYZ();
        map.Transforms(x);
        return gp_Pnt(x);
    }

    bool NewSurface(const TopoDS_Face& F, occ::handle<Geom_Surface>& S, TopLoc_Location& L, double& Tol, bool& RevWires, bool& RevFace) override
    {
        const NewFace* f = faces.Seek(F);
        if (f == nullptr) {
            return false;
        }
        if (f->rigid) {
            return rigid->NewSurface(F, S, L, Tol, RevWires, RevFace);
        }
        if (!f->replaced) {
            return false;
        }
        S = f->surface;
        L = TopLoc_Location();
        Tol = BRep_Tool::Tolerance(F);
        RevWires = false;
        RevFace = false;
        return true;
    }

    bool NewCurve(const TopoDS_Edge& E, occ::handle<Geom_Curve>& C, TopLoc_Location& L, double& Tol) override
    {
        const NewEdge* e = edges.Seek(E);
        if (e == nullptr) {
            return false;
        }
        if (e->rigid) {
            return rigid->NewCurve(E, C, L, Tol);
        }
        C = e->curve;
        L = TopLoc_Location();
        Tol = BRep_Tool::Tolerance(E);
        return true;
    }

    bool NewPoint(const TopoDS_Vertex& V, gp_Pnt& P, double& Tol) override
    {
        if (!vertices.Contains(V)) {
            return false;
        }
        if (!rigid.IsNull()) {
            return rigid->NewPoint(V, P, Tol);
        }
        P = mapped(BRep_Tool::Pnt(V));
        Tol = BRep_Tool::Tolerance(V);
        return true;
    }

    // a curved face moved by the similarity: the transform's own, which
    // keeps its parameters (a seam's two sides apart); any other: the edge's
    // new curve put onto the face's surface, on a closed surface where the
    // face had it
    bool NewCurve2d(const TopoDS_Edge& E, const TopoDS_Face& F, const TopoDS_Edge& NewE, const TopoDS_Face& NewF, occ::handle<Geom2d_Curve>& C, double& Tol) override
    {
        const NewEdge* e = edges.Seek(E);
        const NewFace* f = faces.Seek(F);
        // an edge that stays on a face that keeps its surface keeps its curve
        if (e == nullptr && (f == nullptr || (!f->replaced && !f->rigid))) {
            return false;
        }
        if (f != nullptr && f->rigid && GeomAdaptor_Surface(f->surface).GetType() != GeomAbs_Plane) {
            return rigid->NewCurve2d(E, F, NewE, NewF, C, Tol);
        }
        const occ::handle<Geom_Surface> S = f != nullptr ? f->surface : BRep_Tool::Surface(F);
        occ::handle<Geom_Curve> curve;
        double first = 0, last = 0;
        if (e != nullptr) {
            curve = e->curve;
            first = e->first;
            last = e->last;
        }
        else if (!BRep_Tool::Degenerated(E)) {
            curve = BRep_Tool::Curve(E, first, last);
        }
        if (curve.IsNull() || S.IsNull()) {
            lost = true;
            return false;
        }
        double tol = Precision::Confusion();
        occ::handle<Geom2d_Curve> c = GeomProjLib::Curve2d(curve, first, last, S, tol);
        if (c.IsNull()) {
            lost = true;
            return false;
        }
        if (S->IsUPeriodic() || S->IsVPeriodic()) {
            double of = 0, ol = 0;
            const occ::handle<Geom2d_Curve> old = BRep_Tool::CurveOnSurface(E, F, of, ol);
            if (!old.IsNull()) {
                const gp_Pnt2d a = old->Value(0.5 * (of + ol));
                const gp_Pnt2d b = c->Value(0.5 * (first + last));
                const double du = S->IsUPeriodic() ? std::round((a.X() - b.X()) / S->UPeriod()) * S->UPeriod() : 0.0;
                const double dv = S->IsVPeriodic() ? std::round((a.Y() - b.Y()) / S->VPeriod()) * S->VPeriod() : 0.0;
                if (du != 0.0 || dv != 0.0) {
                    c->Translate(gp_Vec2d(du, dv));
                }
            }
        }
        C = c;
        Tol = std::max(BRep_Tool::Tolerance(E), tol);
        return true;
    }

    // a vertex at an end of a new curve: that end; inside it: where it lands
    bool NewParameter(const TopoDS_Vertex& V, const TopoDS_Edge& E, double& P, double& Tol) override
    {
        const NewEdge* e = edges.Seek(E);
        if (e == nullptr || V.IsNull()) {
            return false;
        }
        if (e->rigid) {
            return rigid->NewParameter(V, E, P, Tol);
        }
        Tol = BRep_Tool::Tolerance(V);
        const double old = BRep_Tool::Parameter(V, E);
        const TopAbs_Orientation o = V.Orientation();
        if (o == TopAbs_FORWARD || o == TopAbs_REVERSED) {
            P = std::abs(old - e->oldFirst) <= std::abs(old - e->oldLast) ? e->first : e->last;
            return true;
        }
        const gp_Pnt at = vertices.Contains(V) ? mapped(BRep_Tool::Pnt(V)) : BRep_Tool::Pnt(V);
        GeomAPI_ProjectPointOnCurve on(at, e->curve, e->first, e->last);
        P = on.NbPoints() > 0 ? on.LowerDistanceParameter() : old;
        return true;
    }

    // what two faces moved together keep, else no more than touching
    GeomAbs_Shape Continuity(const TopoDS_Edge& E, const TopoDS_Face& F1, const TopoDS_Face& F2, const TopoDS_Edge&, const TopoDS_Face&, const TopoDS_Face&) override
    {
        const NewFace* a = faces.Seek(F1);
        const NewFace* b = faces.Seek(F2);
        const bool together = a != nullptr && b != nullptr && a->rigid && b->rigid;
        const bool untouched = a == nullptr && b == nullptr && !edges.IsBound(E);
        return together || untouched ? BRep_Tool::Continuity(E, F1, F2) : GeomAbs_C0;
    }
};

// The modifier's history: each element as itself or what it became.
struct ModifierHistory {
    const BRepTools_Modifier& modifier;

    std::vector<TopoDS_Shape> Modified(const TopoDS_Shape& s) const
    {
        const TopoDS_Shape& m = modifier.ModifiedShape(s);
        if (m.IsNull() || m.IsSame(s)) {
            return {};
        }
        return {m};
    }

    std::vector<TopoDS_Shape> Generated(const TopoDS_Shape&) const { return {}; }

    bool IsDeleted(const TopoDS_Shape&) const { return false; }
};

// The normal a surface's parameters give it (∂u × ∂v), which a face's
// orientation is read against, at the middle of `face`.
bool naturalNormal(const TopoDS_Face& face, const occ::handle<Geom_Surface>& s, gp_Dir& out)
{
    double u1 = 0, u2 = 0, v1 = 0, v2 = 0;
    BRepTools::UVBounds(face, u1, u2, v1, v2);
    GeomLProp_SLProps props(s, 0.5 * (u1 + u2), 0.5 * (v1 + v2), 1, Precision::Confusion());
    if (!props.IsNormalDefined()) {
        return false;
    }
    out = props.Normal();
    return true;
}

// A plane through `at` square to `n`, its X as near `x` as it can be.
occ::handle<Geom_Plane> planeAt(const gp_Pnt& at, const gp_Dir& n, const gp_Vec& x)
{
    const gp_Vec along = x - gp_Vec(n) * x.Dot(gp_Vec(n));
    if (along.Magnitude() < 1e-9) {
        return new Geom_Plane(gp_Ax3(at, n));
    }
    return new Geom_Plane(gp_Ax3(at, n, gp_Dir(along)));
}

// A moved face's surface under a map that is not a similarity: a plane
// stays one (refused where it goes flat into a line); a curved face that
// does not close on itself is a B-spline, mapped pole by pole (an affine
// map's image of a B-spline is exactly the B-spline of its poles' images),
// and a plane where it went flat (scaled to 0 square to it).
occ::handle<Geom_Surface> mappedSurface(const TopoDS_Face& face, const occ::handle<Geom_Surface>& s, const FaceMove& move, double tol)
{
    const gp_Mat& linear = move.map.VectorialPart();
    if (GeomAdaptor_Surface(s).GetType() == GeomAbs_Plane) {
        const gp_Ax3 ax = GeomAdaptor_Surface(s).Plane().Position();
        const gp_XYZ x = ax.XDirection().XYZ().Multiplied(linear);
        const gp_XYZ y = ax.YDirection().XYZ().Multiplied(linear);
        // its parameters' normal (X x Y, whichever way its frame turns) the
        // image of the old one's
        const gp_XYZ n = x.Crossed(y);
        if (x.Modulus() < 1e-9 || y.Modulus() < 1e-9 || n.Modulus() < 1e-9 * x.Modulus() * y.Modulus()) {
            said(words("occt-surfaces-a-face-would-be-squashed-into"));
        }
        return planeAt(move.mapped(ax.Location()), gp_Dir(n), gp_Vec(x));
    }
    for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
        if (BRep_Tool::IsClosed(TopoDS::Edge(x.Current()), face)) {
            said(words("occt-surfaces-a-curved-face-that-closes-on"));
        }
    }
    double u1 = 0, u2 = 0, v1 = 0, v2 = 0;
    BRepTools::UVBounds(face, u1, u2, v1, v2);
    double b1 = 0, b2 = 0, b3 = 0, b4 = 0;
    s->Bounds(b1, b2, b3, b4);
    if (!s->IsUPeriodic()) {
        u1 = std::max(u1, b1);
        u2 = std::min(u2, b2);
    }
    if (!s->IsVPeriodic()) {
        v1 = std::max(v1, b3);
        v2 = std::min(v2, b4);
    }
    occ::handle<Geom_BSplineSurface> bs = GeomConvert::SurfaceToBSplineSurface(new Geom_RectangularTrimmedSurface(s, u1, u2, v1, v2));
    if (bs.IsNull()) {
        said(words("occt-surfaces-this-face-does-not-scale-by"));
    }
    bs = occ::down_cast<Geom_BSplineSurface>(bs->Copy());
    for (int i = 1; i <= bs->NbUPoles(); ++i) {
        for (int j = 1; j <= bs->NbVPoles(); ++j) {
            bs->SetPole(i, j, move.mapped(bs->Pole(i, j)));
        }
    }
    GeomLib_IsPlanarSurface planar(bs, tol);
    if (!planar.IsPlanar()) {
        return bs;
    }
    const gp_Pln pl = planar.Plan();
    gp_Dir n = pl.Axis().Direction();
    GeomLProp_SLProps props(bs, 0.5 * (bs->UKnot(1) + bs->UKnot(bs->NbUKnots())), 0.5 * (bs->VKnot(1) + bs->VKnot(bs->NbVKnots())), 1, Precision::Confusion());
    if (props.IsNormalDefined() && props.Normal().Dot(n) < 0) {
        n.Reverse();
    }
    return planeAt(pl.Location(), n, gp_Vec(pl.XAxis().Direction()));
}

// Where a face round the moved ones goes: kept where its new edges lie on
// its surface, made flat again through them where it was flat, refused
// where it would have to bend.
void follow(const TopoDS_Face& face, FaceMove& move, double tol)
{
    const occ::handle<Geom_Surface> s = BRep_Tool::Surface(face);
    std::vector<gp_Pnt> moved, all;
    bool changed = false;
    for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge& e = TopoDS::Edge(x.Current());
        const FaceMove::NewEdge* n = move.edges.Seek(e);
        changed = changed || n != nullptr;
        occ::handle<Geom_Curve> c;
        double f = 0, l = 0;
        if (n != nullptr) {
            c = n->curve;
            f = n->first;
            l = n->last;
        }
        else if (!BRep_Tool::Degenerated(e)) {
            c = BRep_Tool::Curve(e, f, l);
        }
        if (c.IsNull()) {
            continue;
        }
        for (int k = 0; k <= 8; ++k) {
            const gp_Pnt p = c->Value(f + (l - f) * k / 8.0);
            all.push_back(p);
            if (n != nullptr) {
                moved.push_back(p);
            }
        }
    }
    if (!changed) {
        return;
    }
    FaceMove::NewFace nf;
    bool holds = true;
    for (const gp_Pnt& p : moved) {
        GeomAPI_ProjectPointOnSurf on(p, s);
        if (on.NbPoints() == 0 || on.LowerDistance() > tol) {
            holds = false;
            break;
        }
    }
    if (holds) {
        nf.surface = s;
        move.faces.Bind(face, nf);
        return;
    }
    const bool flat = GeomAdaptor_Surface(s).GetType() == GeomAbs_Plane || GeomLib_IsPlanarSurface(s, tol).IsPlanar();
    if (!flat) {
        said(words("occt-surfaces-a-curved-face-round-it-would"));
    }
    NCollection_Array1<gp_Pnt> points(1, static_cast<int>(all.size()));
    for (size_t k = 0; k < all.size(); ++k) {
        points.SetValue(static_cast<int>(k) + 1, all[k]);
    }
    const GProp_PEquation fit(points, tol);
    if (fit.IsPoint() || fit.IsLinear()) {
        said(words("occt-surfaces-a-face-round-it-would-be"));
    }
    if (!fit.IsPlanar()) {
        said(words("occt-surfaces-a-flat-face-round-it-would"));
    }
    const gp_Pln pl = fit.Plane();
    gp_Dir n = pl.Axis().Direction();
    gp_Dir before;
    gp_Vec x(pl.XAxis().Direction());
    if (naturalNormal(face, s, before)) {
        if (n.Dot(before) < 0) {
            n.Reverse();
        }
        double u1 = 0, u2 = 0, v1 = 0, v2 = 0;
        BRepTools::UVBounds(face, u1, u2, v1, v2);
        gp_Pnt p;
        gp_Vec du, dv;
        s->D1(0.5 * (u1 + u2), 0.5 * (v1 + v2), p, du, dv);
        x = du;
    }
    nf.surface = planeAt(pl.Location(), n, x);
    nf.replaced = true;
    move.faces.Bind(face, nf);
}

// Works out a Move Face: what moves, how, and what follows; refused in
// words where something cannot follow.
occ::handle<FaceMove> faceMove(const TopoDS_Shape& shape, rust::Slice<const uint32_t> picks, const std::array<double, 12>& m)
{
    for (const double v : m) {
        if (!std::isfinite(v)) {
            said(words("occt-surfaces-its-move-is-not-a-number"));
        }
    }
    gp_GTrsf map;
    for (int r = 0; r < 3; ++r) {
        for (int c = 0; c < 4; ++c) {
            map.SetValue(r + 1, c + 1, m[4 * r + c]);
        }
    }
    const gp_Mat& linear = map.VectorialPart();
    const double det = linear.Determinant();
    if (det < -1e-12) {
        said(words("occt-surfaces-it-would-turn-the-faces-inside"));
    }
    // a similarity: its columns square to each other and as long
    bool similar = det > 1e-12;
    if (similar) {
        const gp_XYZ c1 = linear.Column(1), c2 = linear.Column(2), c3 = linear.Column(3);
        const double s2 = c1.SquareModulus();
        const double t = 1e-9 * s2;
        similar = std::abs(c2.SquareModulus() - s2) < t && std::abs(c3.SquareModulus() - s2) < t && std::abs(c1.Dot(c2)) < t && std::abs(c1.Dot(c3)) < t && std::abs(c2.Dot(c3)) < t;
    }
    gp_Trsf trsf;
    occ::handle<BRepTools_TrsfModification> rigid;
    if (similar) {
        trsf.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11]);
        rigid = new BRepTools_TrsfModification(trsf);
    }
    occ::handle<FaceMove> move = new FaceMove(map, rigid);
    ShapeMap allFaces, allEdges;
    TopExp::MapShapes(shape, TopAbs_FACE, allFaces);
    TopExp::MapShapes(shape, TopAbs_EDGE, allEdges);
    ShapeMap movedFaces, movedEdges;
    for (size_t k = 0; k + 1 < picks.size(); k += 2) {
        const uint32_t kind = picks[k];
        const int index = static_cast<int>(picks[k + 1]);
        if (kind == 2) {
            if (index < 1 || index > allFaces.Extent()) {
                said(words("occt-surfaces-a-face-it-was-given-is"));
            }
            movedFaces.Add(allFaces(index));
            TopExp::MapShapes(allFaces(index), TopAbs_EDGE, movedEdges);
        }
        else {
            if (index < 1 || index > allEdges.Extent()) {
                said(words("occt-surfaces-an-edge-it-was-given-is"));
            }
            movedEdges.Add(allEdges(index));
        }
    }
    if (movedEdges.IsEmpty()) {
        said(words("occt-surfaces-pick-the-faces-or-edges-to"));
    }
    for (int i = 1; i <= movedEdges.Extent(); ++i) {
        TopExp::MapShapes(movedEdges(i), TopAbs_VERTEX, move->vertices);
    }
    const double size = std::max(diagonal(boxOf(shape)), 1.0);
    const double tol = std::max(1e-6, 1e-8 * size);
    // the edges: moved with them (theirs, or both ends moved), else
    // stretched from them
    for (int i = 1; i <= allEdges.Extent(); ++i) {
        const TopoDS_Edge edge = TopoDS::Edge(allEdges(i));
        TopoDS_Vertex v1, v2;
        TopExp::Vertices(edge, v1, v2);
        const bool m1 = !v1.IsNull() && move->vertices.Contains(v1);
        const bool m2 = !v2.IsNull() && move->vertices.Contains(v2);
        const bool whole = movedEdges.Contains(edge) || ((m1 || v1.IsNull()) && (m2 || v2.IsNull()) && (m1 || m2));
        if (!whole && !m1 && !m2) {
            continue;
        }
        FaceMove::NewEdge e;
        const bool degenerated = BRep_Tool::Degenerated(edge);
        double f = 0, l = 0;
        occ::handle<Geom_Curve> c;
        if (degenerated) {
            BRep_Tool::Range(edge, f, l);
        }
        else {
            c = BRep_Tool::Curve(edge, f, l);
            if (c.IsNull()) {
                said(words("occt-surfaces-an-edge-of-it-has-no"));
            }
        }
        e.oldFirst = f;
        e.oldLast = l;
        const bool straight = !degenerated && BRepAdaptor_Curve(edge).GetType() == GeomAbs_Line;
        if (whole && similar) {
            e.rigid = true;
            if (!degenerated) {
                e.curve = occ::down_cast<Geom_Curve>(c->Transformed(trsf));
                e.first = c->TransformedParameter(f, trsf);
                e.last = c->TransformedParameter(l, trsf);
            }
        }
        else if (whole && straight) {
            const gp_Pnt a = move->mapped(c->Value(f));
            const gp_Pnt b = move->mapped(c->Value(l));
            const double d = a.Distance(b);
            if (d < tol) {
                said(words("occt-surfaces-an-edge-would-be-squashed-to"));
            }
            e.curve = new Geom_Line(a, gp_Dir(gp_Vec(a, b)));
            e.last = d;
        }
        else if (whole) {
            if (degenerated) {
                said(words("occt-surfaces-a-curved-face-that-closes-to"));
            }
            occ::handle<Geom_BSplineCurve> bs = GeomConvert::CurveToBSplineCurve(new Geom_TrimmedCurve(c, f, l));
            if (bs.IsNull()) {
                said(words("occt-surfaces-an-edge-of-it-does-not"));
            }
            bs = occ::down_cast<Geom_BSplineCurve>(bs->Copy());
            for (int k = 1; k <= bs->NbPoles(); ++k) {
                bs->SetPole(k, move->mapped(bs->Pole(k)));
            }
            e.curve = bs;
            e.first = bs->FirstParameter();
            e.last = bs->LastParameter();
        }
        else {
            if (!straight) {
                said(words("occt-surfaces-an-edge-running-from-it-is"));
            }
            const gp_Pnt a = m1 ? move->mapped(BRep_Tool::Pnt(v1)) : BRep_Tool::Pnt(v1);
            const gp_Pnt b = m2 ? move->mapped(BRep_Tool::Pnt(v2)) : BRep_Tool::Pnt(v2);
            const double d = a.Distance(b);
            if (d < tol) {
                said(words("occt-surfaces-an-edge-running-from-it-would"));
            }
            e.curve = new Geom_Line(a, gp_Dir(gp_Vec(a, b)));
            e.last = d;
        }
        move->edges.Bind(edge, e);
    }
    // the faces: moved, or following
    for (int i = 1; i <= allFaces.Extent(); ++i) {
        const TopoDS_Face face = TopoDS::Face(allFaces(i));
        if (!movedFaces.Contains(face)) {
            follow(face, *move, tol);
            continue;
        }
        const occ::handle<Geom_Surface> s = BRep_Tool::Surface(face);
        FaceMove::NewFace nf;
        if (similar) {
            nf.rigid = true;
            nf.surface = occ::down_cast<Geom_Surface>(s->Transformed(trsf));
        }
        else {
            nf.replaced = true;
            nf.surface = mappedSurface(face, s, *move, tol);
        }
        move->faces.Bind(face, nf);
    }
    return move;
}

}  // namespace

// Move Face (face modelling): the faces and
// edges `picks` names (kind, index pairs: 2 a face, 1 an edge, 1-based) of
// `shape` moved by `matrix` (3x4, row by row), the faces round them
// following (`FaceMove`). Refused in words where they cannot; checked, and
// a solid refused turned inside out. Input 0 is `shape`, which it may write
// into (its edges' parameters made the same again): the caller's own copy.
Made move_faces(const Shape& shape, rust::Slice<const uint32_t> picks, std::array<double, 12> matrix)
{
    const occ::handle<FaceMove> move = faceMove(shape.shape, picks, matrix);
    BRepTools_Modifier modifier(shape.shape);
    modifier.Perform(move);
    if (!modifier.IsDone()) {
        said(words("occt-surfaces-the-faces-round-it-cannot-follow"));
    }
    if (move->lost) {
        said(words("occt-surfaces-an-edge-would-leave-a-face"));
    }
    const TopoDS_Shape out = modifier.ModifiedShape(shape.shape);
    // the new edges' curves on their faces made to run with their own
    ShapeMap before;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, before);
    BRep_Builder builder;
    for (TopExp_Explorer x(out, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge& e = TopoDS::Edge(x.Current());
        if (!before.Contains(e)) {
            builder.SameParameter(e, Standard_False);
            BRepLib::SameParameter(e, 1e-5);
        }
    }
    BRepLib::UpdateTolerances(out, Standard_False);
    if (!valid(out)) {
        said(words("occt-surfaces-it-would-not-make-a-valid"));
    }
    if (TopExp_Explorer(shape.shape, TopAbs_SOLID).More() && !(volumeOf(out) > 0)) {
        said(words("occt-surfaces-it-would-turn-the-body-inside"));
    }
    Runs runs;
    ModifierHistory h{modifier};
    history(h, shape.shape, 0, Maps(out), runs);
    return made(out, runs);
}

// skin.h's.
occ::handle<Geom_Surface> surfaceReaching(const occ::handle<Geom_Surface>& surface, double u0, double u1, double v0, double v1)
{
    return reaching(surface, Bounds {u0, u1, v0, v1});
}

namespace {

// Which of `shape`'s faces (1-based) `chosen` are.
std::vector<bool> amongFaces(const TopoDS_Shape& shape, rust::Slice<const uint32_t> chosen)
{
    ShapeMap faces;
    TopExp::MapShapes(shape, TopAbs_FACE, faces);
    std::vector<bool> out(static_cast<size_t>(faces.Extent()) + 1, false);
    for (const TopoDS_Shape& f : picked(shape, chosen)) {
        out[static_cast<size_t>(faces.FindIndex(f))] = true;
    }
    return out;
}

}  // namespace

bool crease_lost(const Shape& solid, rust::Slice<const uint32_t> opened)
{
    return creaseLost(solid.shape, amongFaces(solid.shape, opened));
}

// Shell's walls' inside (skin.h): the faces of `solid` but those `opened`
// (1-based) offset `distance` together, joined along lines walked from the
// edges they share and carried on `reach` or more past the faces opened, one
// sheet sewn within `tolerance`. Input 0 is `solid`.
Made mitred_skin(
    const Shape& solid,
    rust::Slice<const uint32_t> opened,
    double distance,
    double reach,
    double tolerance,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (!std::isfinite(distance) || !std::isfinite(reach) || std::abs(distance) < 1e-9 || reach < 0) {
        throw Standard_Failure("cad-occt: an offset that is not a number");
    }
    const Skin skin = skinAlongEdges(solid.shape, amongFaces(solid.shape, opened), distance, reach, [&] { stopIfCancelled(cancel); });
    BRepBuilderAPI_Sewing sew(tolerance);
    for (const auto& [from, face] : skin.faces) {
        sew.Add(face);
    }
    occ::handle<Progress> progress = new Progress(cancel);
    sew.Perform(progress->Start());
    stopIfCancelled(cancel);
    const TopoDS_Shape sewn = sew.SewedShape();
    if (sewn.IsNull()) {
        throw Standard_Failure("cad-occt: the offsets do not sew");
    }
    const Maps result(sewn);
    Runs runs;
    // an edge two offsets share is generated once, by the edge it lies beside
    std::set<std::pair<int, int>> linked;
    const auto link = [&](int kind, int from, const TopoDS_Shape& to) {
        for (TopExp_Explorer x(to, KINDS[kind]); x.More(); x.Next()) {
            const int j = result.of[kind].FindIndex(x.Current());
            if (j > 0 && (kind != 1 || linked.insert({from, j}).second)) {
                runs.link(0, kind, from, Generated, kind, j);
            }
        }
    };
    for (const auto& [from, face] : skin.faces) {
        for (const int f : from) {
            link(2, f, sewnOf(&sew, face));
        }
    }
    for (const auto& [from, edge] : skin.edges) {
        link(1, from, sewnOf(&sew, edge));
    }
    return made(sewn, runs);
}

}  // namespace cad_occt
