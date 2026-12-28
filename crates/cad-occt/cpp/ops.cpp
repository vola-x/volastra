// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The modelling operations of the bridge, each OCCT's call sequence as
// FreeCAD makes it, with its history for naming. FreeCAD's sources,
// 26.3: src/Mod/Part/App/FCBRepAlgoAPI_BooleanOperation.cpp (booleans:
// parallel, non-destructive, the automatic fuzzy value),
// FeaturePartBoolean.cpp and FeaturePartFuse.cpp (Cut, MultiFuse, the
// check of the result), TopoShapeExpansion.cpp (makeElementTransform
// 3490, makeElementMirror 4056, makeElementFillet 4153,
// makeElementChamfer 4185, makeElementRevolve 4859, makeElementRefine
// 5092, makeElementOffset2D 2740), FeatureChamfer.cpp (a chamfer's face:
// the edge's first face). Where FreeCAD is wrong the difference is said
// at the call.
#include "cad-occt/src/ops_ffi.rs.h"
#include "cad-occt/cpp/booleans.h"
#include "cad-occt/cpp/blend.h"
#include "cad-occt/cpp/coincident.h"
#include "cad-occt/cpp/props.h"
#include "cad-occt/cpp/sound.h"

#include <optional>
#include <cstring>
#include <cstdio>
#include <cstdlib>
#include <cmath>
#include <functional>
#include <sstream>
#include <chrono>
#include <vector>
#include <atomic>

#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Extrema_ExtPC.hxx>
#include <BRep_TVertex.hxx>
#include <BRep_TEdge.hxx>
#include <BRepLProp_SLProps.hxx>
#include <Geom2dAdaptor_Curve.hxx>
#include <Adaptor3d_CurveOnSurface.hxx>
#include <BRepLib_ValidateEdge.hxx>
#include <Bnd_Box2d.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <BndLib_Add2dCurve.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepLib.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_BooleanOperation.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_GTransform.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <gp_GTrsf.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepExtrema_DistanceSS.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <OSD_Parallel.hxx>
#include <BRepGProp.hxx>
#include <ChFi3d.hxx>
#include <GProp_GProps.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <ChFi3d_FilletShape.hxx>
#include <TopLoc_Location.hxx>
#include <gp_Ax3.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <ElSLib.hxx>
#include <ShapeFix_Edge.hxx>
#include <BRepLib_FindSurface.hxx>
#include <BRepOffsetAPI_MakeOffset.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRepTools.hxx>
#include <BRepTools_History.hxx>
#include <BRepTopAdaptor_TopolTool.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <Bnd_Box.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomAPI_IntCS.hxx>
#include <Geom_Line.hxx>
#include <limits>
#include <memory>
#include <GeomAdaptor_Surface.hxx>
#include <GeomConvert.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_Surface.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <BRepSweep_Revol.hxx>
#include <ShapeBuild_ReShape.hxx>
#include <ShapeCustom.hxx>
#include <ShapeCustom_DirectModification.hxx>
#include <BRepTools_Modifier.hxx>
#include <NCollection_DataMap.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeFix_Face.hxx>
#include <ShapeFix_Wire.hxx>
#include <ShapeAnalysis_Edge.hxx>
#include <ShapeAnalysis_FreeBounds.hxx>
#include <BRepTools_ReShape.hxx>
#include <NCollection_HSequence.hxx>
#include <algorithm>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <list>
#include "wires.h"
#include <gp_Ax1.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
using AncestorMap = NCollection_IndexedDataMap<
    TopoDS_Shape,
    NCollection_List<TopoDS_Shape>,
    TopTools_ShapeMapHasher>;

// How an output element came from an input one (cad-occt's Relation).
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

// How long each step of a fillet took, on stderr where CAD_FILLET_TIMES
// asks: where a slow fillet's time goes, without a profiler.
class FilletClock {
public:
    void step(const char* what)
    {
        if (!on_) {
            return;
        }
        const auto now = std::chrono::steady_clock::now();
        std::fprintf(
            stderr, "fillet: %-34s %9.1f ms\n", what,
            std::chrono::duration<double, std::milli>(now - last_).count());
        last_ = now;
    }

private:
    bool on_ = std::getenv("CAD_FILLET_TIMES") != nullptr;
    std::chrono::steady_clock::time_point last_ = std::chrono::steady_clock::now();
};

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

// An operation's history as the Rust side reads it.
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

    // a link to `to`, wherever it is in the result (nothing when it is
    // not there, or not a vertex, edge or face)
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
// algorithm's result (BRepBuilderAPI_MakeShape's history).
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

// The same from a BRepTools_History (ShapeUpgrade_UnifySameDomain's).
void historyOf(const occ::handle<BRepTools_History>& h, const TopoDS_Shape& input, uint32_t inputNo, const Maps& result, Runs& out)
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
            if (h.IsNull()) {
                continue;
            }
            for (const TopoDS_Shape& x : h->Modified(s)) {
                out.to(result, inputNo, k, i, Modified, x);
            }
            for (const TopoDS_Shape& x : h->Generated(s)) {
                out.to(result, inputNo, k, i, Generated, x);
            }
            if (same <= 0 && h->IsRemoved(s)) {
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

// Whether a boolean is worth OCCT's threads. Starting them costs more
// than they save on small work (a fuse of two blocks takes 1.1 ms serial,
// 1.6 ms parallel; a sphere and its image 0.40 and
// 0.78; bosses apart along a plate 3.6 and 4.2), so they run past 64
// faces, as the checker's parallel mode does, and where the faces'
// intersections are hard: a free-form face (a drafted extrude's ruled
// sides fused with its body: 18.7 ms serial, 8.9 parallel), cones, spheres or tori among four shapes or more
// (revolved cones round a flange: 13.9 and 7.0), or
// cylinders among four shapes or more that meet one another (bosses
// touching round a ring: 48 and 23). FreeCAD runs
// every boolean in parallel.
bool worthThreads(const std::vector<TopoDS_Shape>& args, const std::vector<TopoDS_Shape>& tls)
{
    const bool several = args.size() + tls.size() >= 4;
    int faces = 0;
    bool cylinders = false;
    for (const auto* list : {&args, &tls}) {
        for (const TopoDS_Shape& s : *list) {
            for (TopExp_Explorer x(s, TopAbs_FACE); x.More(); x.Next()) {
                if (++faces > 64) {
                    return true;
                }
                TopLoc_Location l;
                const occ::handle<Geom_Surface>& g = BRep_Tool::Surface(TopoDS::Face(x.Current()), l);
                if (g.IsNull()) {
                    continue;
                }
                const GeomAbs_SurfaceType type = GeomAdaptor_Surface(g).GetType();
                if (type > GeomAbs_Torus || (several && type > GeomAbs_Cylinder)) {
                    return true;
                }
                cylinders = cylinders || type == GeomAbs_Cylinder;
            }
        }
    }
    if (!several || !cylinders) {
        return false;
    }
    // cylinders and planes alone: worth them where the shapes meet one
    // another (bosses touching round a ring), not where each meets only
    // the body (bosses apart along it)
    for (const auto* list : {&args, &tls}) {
        std::vector<Bnd_Box> boxes;
        for (const TopoDS_Shape& s : *list) {
            Bnd_Box b;
            BRepBndLib::Add(s, b, Standard_False);
            for (const Bnd_Box& o : boxes) {
                if (!o.IsOut(b)) {
                    return true;
                }
            }
            boxes.push_back(b);
        }
    }
    return false;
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

// FreeCAD's boolean fuzzy factor: Part::FuzzyHelper's, which Part sets
// at its start from the BooleanFuzzy preference, 10 by default
// (AppPart.cpp:614; FuzzyHelper's own 1.0 is never what a boolean sees).
// At 1 the engine left a copy 2e-5 from a plate's end uncut and three of
// four holes 5e-5 into each other in a row out.
constexpr double BOOLEAN_FUZZY = 10.0;

// FCBRepAlgoAPIHelper::setAutoFuzzy: the boolean fuzzy factor times the
// size of everything taking part, times OCCT's confusion tolerance.
double autoFuzzy(const std::vector<TopoDS_Shape>& a, const std::vector<TopoDS_Shape>& b)
{
    Bnd_Box bounds;
    for (const TopoDS_Shape& s : a) {
        BRepBndLib::Add(s, bounds);
    }
    for (const TopoDS_Shape& s : b) {
        BRepBndLib::Add(s, bounds);
    }
    if (bounds.IsVoid()) {
        return 0.0;
    }
    return BOOLEAN_FUZZY * std::sqrt(bounds.SquareExtent()) * Precision::Confusion();
}

NCollection_List<TopoDS_Shape> listOf(const std::vector<TopoDS_Shape>& v)
{
    NCollection_List<TopoDS_Shape> out;
    for (const TopoDS_Shape& s : v) {
        out.Append(s);
    }
    return out;
}

gp_Pnt pnt(const std::array<double, 3>& p)
{
    return gp_Pnt(p[0], p[1], p[2]);
}

// TopoShape::fixSolidOrientation: a solid the refine turned inside out
// put right (its inside holding the point at infinity).
TopoDS_Shape fixSolidOrientation(const TopoDS_Shape& s)
{
    if (s.IsNull()) {
        return s;
    }
    if (s.ShapeType() == TopAbs_SOLID) {
        BRepClass3d_SolidClassifier classify(s);
        classify.PerformInfinitePoint(Precision::Confusion());
        if (classify.State() == TopAbs_IN) {
            return s.Reversed();
        }
        return s;
    }
    if (s.ShapeType() == TopAbs_COMPOUND || s.ShapeType() == TopAbs_COMPSOLID) {
        bool changed = false;
        std::vector<TopoDS_Shape> kids;
        for (TopoDS_Iterator it(s); it.More(); it.Next()) {
            TopoDS_Shape fixed = fixSolidOrientation(it.Value());
            changed |= !fixed.IsEqual(it.Value());
            kids.push_back(fixed);
        }
        if (changed) {
            TopoDS_Compound compound;
            BRep_Builder builder;
            builder.MakeCompound(compound);
            for (const TopoDS_Shape& k : kids) {
                builder.Add(compound, k);
            }
            return compound;
        }
    }
    return s;
}

// A copy of `g` on which a face may cross the seam: a periodic surface's
// copy, or a closed one's made periodic (a loft's of closed profiles is a
// B-spline closed round them but not periodic); null where
// it cannot be made so.
occ::handle<Geom_Surface> seamlessCopy(const occ::handle<Geom_Surface>& g)
{
    occ::handle<Geom_Surface> copy = occ::down_cast<Geom_Surface>(g->Copy());
    const bool u = copy->IsUClosed() && !copy->IsUPeriodic();
    const bool v = copy->IsVClosed() && !copy->IsVPeriodic();
    if (!u && !v) {
        return copy;
    }
    try {
        occ::handle<Geom_BSplineSurface> b = occ::down_cast<Geom_BSplineSurface>(copy);
        if (b.IsNull()) {
            b = GeomConvert::SurfaceToBSplineSurface(copy);
        }
        if (b.IsNull()) {
            return nullptr;
        }
        if (u && b->IsUClosed() && !b->IsUPeriodic()) {
            b->SetUPeriodic();
        }
        if (v && b->IsVClosed() && !b->IsVPeriodic()) {
            b->SetVPeriodic();
        }
        return b;
    }
    catch (const Standard_Failure&) {
        return nullptr;
    }
}

// Faces of one closed surface that meet only at its seam, which
// UnifySameDomain leaves apart: a hole's wall opened by a side or by a
// neighbouring hole is a strip across the bore's seam, made two faces there
// by the boolean; so is a groove cut by a loft of
// closed profiles where it keeps the loft's seam, and a revolve's, a
// sphere's, a cone's or a torus's strip (a seam is no edge
// of what a body is made of, whatever made the surface). FreeCAD's refine
// makes a cylinder's one (modelRefine.cpp, FaceTypedCylinder::buildFace):
// their boundary less the seam made a face on the surface (`seamlessCopy`)
// and fixed as its fixFace fixes one, put in place of the two, recorded in
// `history`. A pair that shares more than the seam (walls touching along a
// line: the line stays an edge of both), whose face would need edges of its
// own, or does not come out valid and of both their areas, is left as it
// was.
TopoDS_Shape mergeAcrossSeams(const TopoDS_Shape& shape, const occ::handle<BRepTools_History>& history)
{
    // the faces of closed surfaces alone (a refine's every shape passes
    // here: a shape of one such face or none costs a look at its faces)
    TopoDS_Compound closed;
    BRep_Builder builder;
    builder.MakeCompound(closed);
    int count = 0;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        TopLoc_Location l;
        const occ::handle<Geom_Surface>& g = BRep_Tool::Surface(TopoDS::Face(x.Current()), l);
        if (!g.IsNull() && (g->IsUClosed() || g->IsVClosed())) {
            builder.Add(closed, x.Current());
            ++count;
        }
    }
    if (count < 2) {
        return shape;
    }
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapesAndUniqueAncestors(closed, TopAbs_EDGE, TopAbs_FACE, faces);
    BRepTools_ReShape reshape;
    occ::handle<BRepTools_History> step = new BRepTools_History;
    ShapeMap merged;
    bool any = false;
    for (int i = 1; i <= faces.Extent(); ++i) {
        const TopoDS_Edge seam = TopoDS::Edge(faces.FindKey(i));
        const NCollection_List<TopoDS_Shape>& around = faces(i);
        if (around.Size() != 2) {
            continue;
        }
        const TopoDS_Face f1 = TopoDS::Face(around.First());
        const TopoDS_Face f2 = TopoDS::Face(around.Last());
        if (f1.IsSame(f2) || merged.Contains(f1) || merged.Contains(f2)) {
            continue;
        }
        TopLoc_Location l1, l2;
        const occ::handle<Geom_Surface> s1 = BRep_Tool::Surface(f1, l1);
        const occ::handle<Geom_Surface> s2 = BRep_Tool::Surface(f2, l2);
        if (s1.IsNull() || s1 != s2 || !l1.IsEqual(l2) || f1.Orientation() != f2.Orientation()
            || !BRep_Tool::IsClosed(seam, f1)) {
            continue;
        }
        // the seam the only edge they share; their other edges the boundary
        ShapeMap e1, boundary;
        TopExp::MapShapes(f1, TopAbs_EDGE, e1);
        occ::handle<NCollection_HSequence<TopoDS_Shape>> edges = new NCollection_HSequence<TopoDS_Shape>();
        bool shareMore = false;
        for (const TopoDS_Face& f : {f1, f2}) {
            for (TopExp_Explorer x(f.Oriented(TopAbs_FORWARD), TopAbs_EDGE); x.More(); x.Next()) {
                const TopoDS_Shape& e = x.Current();
                if (e.IsSame(seam)) {
                    continue;
                }
                if (f.IsSame(f2) && e1.Contains(e)) {
                    shareMore = true;
                }
                edges->Append(e);
                boundary.Add(e);
            }
        }
        if (shareMore) {
            continue;
        }
        occ::handle<NCollection_HSequence<TopoDS_Shape>> wires;
        ShapeAnalysis_FreeBounds::ConnectEdgesToWires(edges, Precision::Confusion(), Standard_True, wires);
        if (wires.IsNull() || wires->IsEmpty()) {
            continue;
        }
        // the largest first (FreeCAD's WireSort): the outer one
        std::vector<TopoDS_Wire> ws;
        for (int k = 1; k <= wires->Length(); ++k) {
            ws.push_back(TopoDS::Wire(wires->Value(k)));
        }
        std::stable_sort(ws.begin(), ws.end(), [](const TopoDS_Wire& a, const TopoDS_Wire& b) {
            Bnd_Box ba, bb;
            BRepBndLib::Add(a, ba);
            BRepBndLib::Add(b, bb);
            return ba.SquareExtent() > bb.SquareExtent();
        });
        TopoDS_Face face;
        try {
            // on a copy of the surface where the faces are (its location
            // applied), periodic: the edges' curves on the faces' own
            // surface, which the fix shifts by the period to cross the
            // seam, are theirs until the faces are replaced, and a pair
            // left as it was must keep them
            const occ::handle<Geom_Surface> surface = seamlessCopy(BRep_Tool::Surface(f1));
            if (surface.IsNull()) {
                continue;
            }
            BRepBuilderAPI_MakeFace make(surface, ws.front());
            if (!make.IsDone()) {
                continue;
            }
            for (size_t k = 1; k < ws.size(); ++k) {
                make.Add(ws[k]);
            }
            if (!make.IsDone()) {
                continue;
            }
            // FreeCAD's fixFace (modelRefine.cpp:488)
            ShapeFix_Face fix(make.Face());
            fix.SetContext(new ShapeBuild_ReShape());
            fix.Perform();
            fix.FixMissingSeam();
            fix.SetContext(new ShapeBuild_ReShape());
            fix.Perform();
            fix.FixOrientation();
            fix.SetContext(new ShapeBuild_ReShape());
            fix.Perform();
            if (fix.Status(ShapeExtend_FAIL)) {
                continue;
            }
            face = fix.Face();
        }
        catch (const Standard_Failure&) {
            continue;
        }
        if (face.IsNull() || !BRepCheck_Analyzer(face).IsValid()) {
            continue;
        }
        // its edges the faces' own, so the shell stays joined
        ShapeMap made;
        TopExp::MapShapes(face, TopAbs_EDGE, made);
        bool same = made.Extent() == boundary.Extent();
        for (int k = 1; k <= made.Extent() && same; ++k) {
            same = boundary.Contains(made(k));
        }
        if (!same) {
            continue;
        }
        GProp_GProps a, b, m;
        BRepGProp::SurfaceProperties(f1, a);
        BRepGProp::SurfaceProperties(f2, b);
        BRepGProp::SurfaceProperties(face, m);
        const double want = a.Mass() + b.Mass();
        if (std::abs(m.Mass() - want) > 1e-9 * std::max(1.0, want)) {
            continue;
        }
        // the face as f1 is in the shell: made on the surface's own side
        const TopoDS_Shape put = f1.Orientation() == TopAbs_REVERSED ? face.Reversed() : TopoDS_Shape(face);
        reshape.Replace(f1, put);
        reshape.Remove(f2);
        step->AddModified(f1, face);
        step->AddModified(f2, face);
        step->Remove(seam);
        merged.Add(f1);
        merged.Add(f2);
        any = true;
    }
    if (!any) {
        return shape;
    }
    const TopoDS_Shape result = reshape.Apply(shape);
    history->Merge(step);
    return result;
}

// TopoShape::isClosed for what refine is asked of: every solid's shells
// closed, a shell closed.
bool closedShape(const TopoDS_Shape& s)
{
    if (s.IsNull()) {
        return false;
    }
    bool any = false;
    for (TopExp_Explorer x(s, TopAbs_SHELL); x.More(); x.Next()) {
        any = true;
        if (!BRep_Tool::IsClosed(x.Current())) {
            return false;
        }
    }
    return any;
}

// A fillet or chamfer OCCT calls done can still be broken (a pocket's corners
// on a cone): its checker has the last word, as it has on a
// boolean's result, which costs a few percent of the build. What it was given
// failing the checker already (an imported part) says nothing of the dress-up,
// so that is looked at only here, on the way to refusing.
void refuseIfBroken(const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    if (BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid()
        || !BRepCheck_Analyzer(base, Standard_True, Standard_True).IsValid()) {
        return;
    }
    throw StdFail_NotDone("The result is not a valid solid");
}

// A fillet's face on a cylinder or a cone whose wire closes in space but
// not on the face: OCCT put the surface's seam (u = 0, the
// same place as u = 2pi) along one of the face's edges, a fillet's line of
// contact, so the curves on the face (pcurves) of the edges starting there
// start on one side of the seam or the other as it happens, and a corner's
// end edge runs 0 to -3pi/2 where it runs 0 to pi/2 (a fillet along a short
// line meeting fillets along arcs at both its ends). The face's surface is
// turned about its axis so the seam lies opposite the face, in place, and
// its edges' pcurves are worked out again by projection, which has one
// answer once no edge lies on the seam. Only faces OCCT made whose edges are
// all its own too: the base's shapes are shared and never changed. Whether
// any face was turned.
bool repairTurnedPcurves(const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    ShapeMap baseShapes;
    TopExp::MapShapes(base, TopAbs_EDGE, baseShapes);
    TopExp::MapShapes(base, TopAbs_FACE, baseShapes);
    BRepCheck_Analyzer an(result, Standard_True, Standard_True);
    bool any = false;
    for (TopExp_Explorer fx(result, TopAbs_FACE); fx.More(); fx.Next()) {
        const TopoDS_Face& f = TopoDS::Face(fx.Current());
        if (an.IsValid(f) || baseShapes.Contains(f)) {
            continue;
        }
        TopLoc_Location at;
        const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(f, at);
        const occ::handle<Geom_CylindricalSurface> cylinder =
            occ::down_cast<Geom_CylindricalSurface>(surface);
        const occ::handle<Geom_ConicalSurface> cone = occ::down_cast<Geom_ConicalSurface>(surface);
        if (cylinder.IsNull() && cone.IsNull()) {
            continue;
        }
        ShapeMap edges;
        TopExp::MapShapes(f, TopAbs_EDGE, edges);
        bool own = true;
        for (int i = 1; i <= edges.Extent() && own; ++i) {
            const TopoDS_Edge& e = TopoDS::Edge(edges(i));
            // a seam edge: the face goes right round, nothing to turn
            own = !baseShapes.Contains(e) && !BRep_Tool::IsClosed(e, f)
                  && !BRep_Tool::Degenerated(e);
        }
        if (!own) {
            continue;
        }
        // where the face is about the axis: its edges' middles' mean way
        const gp_Trsf toSurface = at.Transformation().Inverted();
        double sx = 0.0;
        double sy = 0.0;
        for (int i = 1; i <= edges.Extent(); ++i) {
            BRepAdaptor_Curve c(TopoDS::Edge(edges(i)));
            gp_Pnt m = c.Value(0.5 * (c.FirstParameter() + c.LastParameter()));
            m.Transform(toSurface);
            double u = 0.0;
            double v = 0.0;
            if (!cylinder.IsNull()) {
                ElSLib::Parameters(cylinder->Cylinder(), m, u, v);
            } else {
                ElSLib::Parameters(cone->Cone(), m, u, v);
            }
            sx += std::cos(u);
            sy += std::sin(u);
        }
        if (std::hypot(sx, sy) < 1e-9) {
            continue;
        }
        const gp_Ax3 frame = !cylinder.IsNull() ? cylinder->Position() : cone->Position();
        // the seam opposite the face: u = 0 turned to where u was mean + pi
        // (the other way round in a left-handed frame, where u turns so)
        const double opposite = std::atan2(sy, sx) + M_PI;
        const gp_Ax3 turned = frame.Rotated(frame.Axis(), frame.Direct() ? opposite : -opposite);
        occ::handle<Geom_Surface> now;
        if (!cylinder.IsNull()) {
            now = new Geom_CylindricalSurface(turned, cylinder->Radius());
        } else {
            now = new Geom_ConicalSurface(turned, cone->SemiAngle(), cone->RefRadius());
        }
        ShapeFix_Edge fix;
        for (int i = 1; i <= edges.Extent(); ++i) {
            fix.FixRemovePCurve(TopoDS::Edge(edges(i)), f);
        }
        BRep_Builder().UpdateFace(f, now, at, BRep_Tool::Tolerance(f));
        for (int i = 1; i <= edges.Extent(); ++i) {
            const TopoDS_Edge& e = TopoDS::Edge(edges(i));
            fix.FixAddPCurve(e, f, Standard_False, BRep_Tool::Tolerance(e));
        }
        any = true;
    }
    return any;
}

// OCCT's own edges of a fillet's result made same-parameter where a face it
// made fails the checker: an edge whose curve on a face
// strays from its curve in space by more than the tolerance OCCT stamped on
// it, so the face's wire does not close on the face as the checker reads it
// and the face reads as turned inside out, or as having no inside. It was
// met where a round runs round a free-form body's base and ends against a
// face it trims: the result is the right solid (its volume what the round
// takes away) and was refused. Only the edges OCCT made are touched (the
// base's are shared and never changed), in place, so every shape keeps its
// identity and the history from `make` still holds. Whether any changed; the
// checker has the last word after it, and every check a fillet is held to
// after that.
bool repairOwnEdges(const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    ShapeMap baseShapes;
    TopExp::MapShapes(base, TopAbs_EDGE, baseShapes);
    TopExp::MapShapes(base, TopAbs_FACE, baseShapes);
    BRepCheck_Analyzer an(result, Standard_True, Standard_True);
    int mended = 0;
    int broken = 0;
    for (TopExp_Explorer fx(result, TopAbs_FACE); fx.More(); fx.Next()) {
        const TopoDS_Face& f = TopoDS::Face(fx.Current());
        if (an.IsValid(f) || baseShapes.Contains(f)) {
            continue;
        }
        ++broken;
        for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
            const TopoDS_Edge& e = TopoDS::Edge(ex.Current());
            double off = 0.0;
            if (!baseShapes.Contains(e) && !BRep_Tool::Degenerated(e)
                && ShapeAnalysis_Edge().CheckSameParameter(e, f, off, 23)) {
                ShapeFix_Edge().FixSameParameter(e);
                ++mended;
            }
        }
    }
    if (broken > 0 && std::getenv("CAD_FILLET_TIMES") != nullptr) {
        std::fprintf(
            stderr, "fillet: %d face(s) of its own fail the checker: %d edge(s) made same-parameter\n",
            broken, mended
        );
    }
    return mended > 0;
}

// OCCT's fillet result, broken in a way the repairs above know, mended in
// place: whether it is valid now.
bool mendFillet(const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    auto valid = [&]() { return BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid(); };
    if (repairTurnedPcurves(base, result) && valid()) {
        return true;
    }
    return repairOwnEdges(base, result) && valid();
}

// The loosest edge or vertex of `result` that `base` does not have: what a
// fillet's own geometry is held to. OCCT's fillet can leave an edge it could not
// approximate (where two of its own surfaces meet tangentially, an
// ill-conditioned intersection) a curve hundreds of millimetres long with a
// tolerance as large, which its checker then passes.
double loosestNew(const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    ShapeMap baseShapes;
    TopExp::MapShapes(base, TopAbs_EDGE, baseShapes);
    TopExp::MapShapes(base, TopAbs_VERTEX, baseShapes);
    double most = 0.0;
    for (TopExp_Explorer x(result, TopAbs_EDGE); x.More(); x.Next()) {
        if (!baseShapes.Contains(x.Current())) {
            most = std::max(most, BRep_Tool::Tolerance(TopoDS::Edge(x.Current())));
        }
    }
    for (TopExp_Explorer x(result, TopAbs_VERTEX); x.More(); x.Next()) {
        if (!baseShapes.Contains(x.Current())) {
            most = std::max(most, BRep_Tool::Tolerance(TopoDS::Vertex(x.Current())));
        }
    }
    return most;
}

// How far edge `e`'s curve really strays from its curves on its faces: the
// largest distance between them along it (BRepLib_ValidateEdge, as OCCT's
// checker measures it, exactly), where its tolerance only says at most.
// With `pace` false, how far apart they lie, however each runs along.
double edgeStray(const TopoDS_Edge& e, const TopoDS_Shape& in, bool pace = true)
{
    if (BRep_Tool::Degenerated(e)) {
        return 0.0;
    }
    double most = 0.0;
    const occ::handle<BRepAdaptor_Curve> curve = new BRepAdaptor_Curve(e);
    AncestorMap faces;
    TopExp::MapShapesAndAncestors(in, TopAbs_EDGE, TopAbs_FACE, faces);
    const int at = faces.FindIndex(e);
    if (at == 0) {
        return 0.0;
    }
    for (const TopoDS_Shape& shape : faces(at)) {
        const TopoDS_Face& f = TopoDS::Face(shape);
        double a, b;
        const occ::handle<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(e, f, a, b);
        if (pc.IsNull()) {
            continue;
        }
        TopLoc_Location loc;
        const occ::handle<Geom_Surface> sf = BRep_Tool::Surface(f, loc);
        occ::handle<Geom_Surface> placed = sf;
        if (!loc.IsIdentity()) {
            placed = occ::down_cast<Geom_Surface>(sf->Transformed(loc.Transformation()));
        }
        const occ::handle<Adaptor3d_CurveOnSurface> on = new Adaptor3d_CurveOnSurface(
            new Geom2dAdaptor_Curve(pc, a, b), new GeomAdaptor_Surface(placed));
        BRepLib_ValidateEdge check(curve, on, pace && BRep_Tool::SameParameter(e));
        check.SetExactMethod(pace);
        check.Process();
        if (check.IsDone()) {
            most = std::max(most, check.GetMaxDistance());
        }
    }
    return most;
}

// How loose a fillet's own edges may be: a hundredth of the smallest radius it
// was asked, and never under OCCT's own 3D approximation's (1e-4) by much.
double looseLimit(rust::Slice<const double> start_radii, rust::Slice<const double> end_radii)
{
    double least = std::numeric_limits<double>::infinity();
    for (double r : start_radii) {
        least = std::min(least, r);
    }
    for (double r : end_radii) {
        least = std::min(least, r);
    }
    return std::max(1e-3, 1e-2 * least);
}


// Whether face `f`'s curves run further round its periodic surface than the
// surface goes round: its bounds in a periodic direction wider than the period
// by more than a hundredth of it (`wrapped_faces`).
bool isWrapped(const TopoDS_Face& f)
{
    TopLoc_Location at;
    const occ::handle<Geom_Surface> s = BRep_Tool::Surface(f, at);
    if (s.IsNull() || (!s->IsUPeriodic() && !s->IsVPeriodic())) {
        return false;
    }
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    return (s->IsUPeriodic() && u1 - u0 > s->UPeriod() * 1.01)
           || (s->IsVPeriodic() && v1 - v0 > s->VPeriod() * 1.01);
}

// Whether a face of `result` that `base` does not have is wrapped.
bool anyNewWrapped(const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    ShapeMap baseFaces;
    TopExp::MapShapes(base, TopAbs_FACE, baseFaces);
    for (TopExp_Explorer fx(result, TopAbs_FACE); fx.More(); fx.Next()) {
        if (!baseFaces.Contains(fx.Current()) && isWrapped(TopoDS::Face(fx.Current()))) {
            return true;
        }
    }
    return false;
}

// How far short of its face's size a pole may lie from the other shape for
// OCCT's result to be doubted: a hundredth of a sphere's radius.
constexpr double POLE_NEAR = 3e-3;

// The solids of `shapes`.
std::vector<TopoDS_Shape> solidsOf(const std::vector<TopoDS_Shape>& shapes)
{
    std::vector<TopoDS_Shape> out;
    for (const TopoDS_Shape& s : shapes) {
        for (TopExp_Explorer e(s, TopAbs_SOLID); e.More(); e.Next()) {
            out.push_back(e.Current());
        }
    }
    return out;
}

// Whether a pole of a face of `a` (where a sphere's or a revolve's meridians
// meet, a degenerated edge) lies close by a face of `b`. Few parts have a pole,
// so this costs a walk over the edges and little more.
bool hasPoleBy(const std::vector<TopoDS_Shape>& a, const std::vector<TopoDS_Shape>& b)
{
    std::vector<std::pair<TopoDS_Vertex, double>> poles;
    for (const TopoDS_Shape& s : a) {
        for (TopExp_Explorer f(s, TopAbs_FACE); f.More(); f.Next()) {
            for (TopExp_Explorer e(f.Current(), TopAbs_EDGE); e.More(); e.Next()) {
                const TopoDS_Edge& edge = TopoDS::Edge(e.Current());
                if (!BRep_Tool::Degenerated(edge)) {
                    continue;
                }
                const TopoDS_Vertex pole = TopExp::FirstVertex(edge);
                Bnd_Box box;
                BRepBndLib::Add(f.Current(), box);
                if (!pole.IsNull() && !box.IsVoid()) {
                    poles.emplace_back(pole, POLE_NEAR * std::sqrt(box.SquareExtent()));
                }
            }
        }
    }
    if (poles.empty()) {
        return false;
    }
    BRep_Builder builder;
    TopoDS_Compound faces;
    builder.MakeCompound(faces);
    bool any = false;
    for (const TopoDS_Shape& s : b) {
        for (TopExp_Explorer e(s, TopAbs_FACE); e.More(); e.Next()) {
            builder.Add(faces, e.Current());
            any = true;
        }
    }
    if (!any) {
        return false;
    }
    for (const auto& [pole, near] : poles) {
        BRepExtrema_DistShapeShape distance(pole, faces);
        if (distance.IsDone() && distance.Value() <= near) {
            return true;
        }
    }
    return false;
}

// Points spread evenly through a box, as many as each boolean asks after: a
// wrong cut near a pole is off by most of the solid.
constexpr int BOOLEAN_SAMPLES = 128;

double halton(int index, int base)
{
    double f = 1.0;
    double r = 0.0;
    for (int i = index; i > 0; i /= base) {
        f /= base;
        r += f * (i % base);
    }
    return r;
}

// Whether a point lies in any of some solids, or on one of them.
class InSolids {
public:
    explicit InSolids(const std::vector<TopoDS_Shape>& solids)
    {
        for (const TopoDS_Shape& s : solids) {
            classifiers_.push_back(std::make_unique<BRepClass3d_SolidClassifier>(s));
        }
    }

    TopAbs_State at(const gp_Pnt& p)
    {
        for (const auto& c : classifiers_) {
            c->Perform(p, 1e-6);
            const TopAbs_State state = c->State();
            if (state == TopAbs_IN || state == TopAbs_ON) {
                return state;
            }
        }
        return TopAbs_OUT;
    }

private:
    std::vector<std::unique_ptr<BRepClass3d_SolidClassifier>> classifiers_;
};

// Whether `result` holds what boolean `op` (0 fuse, 1 cut, 2 common) of
// `args` and `tls` holds, at points spread through what it can hold. Points
// on a face of any of them say nothing. Inputs that are not solids hold
// nothing to ask after.
bool holdsWhatItShould(
    uint8_t op,
    const std::vector<TopoDS_Shape>& args,
    const std::vector<TopoDS_Shape>& tls,
    const TopoDS_Shape& result
)
{
    const std::vector<TopoDS_Shape> a = solidsOf(args);
    const std::vector<TopoDS_Shape> b = solidsOf(tls);
    if (a.empty() || b.empty()) {
        return true;
    }
    Bnd_Box box;
    for (const TopoDS_Shape& s : a) {
        BRepBndLib::Add(s, box);
    }
    if (op == 0) {
        for (const TopoDS_Shape& s : b) {
            BRepBndLib::Add(s, box);
        }
    }
    if (box.IsVoid()) {
        return true;
    }
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    InSolids inA(a);
    InSolids inB(b);
    InSolids inResult(solidsOf({result}));
    for (int i = 1; i <= BOOLEAN_SAMPLES; ++i) {
        const gp_Pnt p(
            x0 + (x1 - x0) * halton(i, 2),
            y0 + (y1 - y0) * halton(i, 3),
            z0 + (z1 - z0) * halton(i, 5)
        );
        const TopAbs_State sa = inA.at(p);
        const TopAbs_State sb = inB.at(p);
        const TopAbs_State sr = inResult.at(p);
        if (sa == TopAbs_ON || sb == TopAbs_ON || sr == TopAbs_ON) {
            continue;
        }
        const bool ina = sa == TopAbs_IN;
        const bool inb = sb == TopAbs_IN;
        const bool should = op == 0 ? (ina || inb) : op == 1 ? (ina && !inb) : (ina && inb);
        if (should != (sr == TopAbs_IN)) {
            return false;
        }
    }
    return true;
}

// The boolean `build` makes, held to what it is made of (sound.cpp), and tried at other fuzzy values where it is not that:
// whether OCCT finds where two bodies graze each other falls with it. A curve
// passing a pole by a hair swings half a turn of longitude in that hair, and
// there its checker passes a solid split wrongly, or an empty one, even for a
// plane: there it is held to what it should hold everywhere,
// and is valid. None valid: the first that holds the right thing, for the
// caller's check to refuse as it does any other. None of that: refused here,
// never a wrong solid.
BooleanMade trusted(
    uint8_t op,
    const std::vector<TopoDS_Shape>& args,
    const std::vector<TopoDS_Shape>& tls,
    double fuzzy,
    const std::function<BooleanMade(double, bool)>& build,
    std::vector<double>& weighed
)
{
    Sound sound(op, args, tls);
    const bool pole = hasPoleBy(args, tls) || hasPoleBy(tls, args);
    if (!pole) {
        BooleanMade first = build(fuzzy, false);
        if (!sound.wrong(*first, fuzzy, false)) {
            weighed = sound.weighed();
            return first;
        }
    }
    // an add or a common the other way round finds another way through what
    // they share (two thick plates along a knuckle)
    const double scale = fuzzy > 0.0 ? fuzzy : autoFuzzy(args, tls);
    const double tries[] = {fuzzy, scale * 0.01, scale, 0.0, scale * 10.0, scale * 0.1};
    std::vector<std::pair<double, bool>> order;
    for (const double at : tries) {
        order.emplace_back(at, false);
        if (op != 1) {
            order.emplace_back(at, true);
        }
    }
    BooleanMade right;
    for (const auto& [at, swap] : order) {
        if (!pole && at == fuzzy && !swap) {
            continue;
        }
        BooleanMade algo;
        try {
            algo = build(at, swap);
        }
        catch (const Standard_Failure&) {
            continue;
        }
        const TopoDS_Shape result = algo->Shape();
        if (result.IsNull() || (pole && !holdsWhatItShould(op, args, tls, result))
            || sound.wrong(*algo, at, true)) {
            continue;
        }
        if (BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid()) {
            return algo;
        }
        if (!right) {
            right = std::move(algo);
        }
    }
    if (right) {
        return right;
    }
    throw Standard_Failure(UNSOUND);
}

}  // namespace

BooleanMade trusted_boolean(
    uint8_t op,
    const std::vector<TopoDS_Shape>& args,
    const std::vector<TopoDS_Shape>& tools,
    double fuzzy,
    const std::function<BooleanMade(double, bool)>& build,
    std::vector<double>& weighed
)
{
    return trusted(op, args, tools, fuzzy, build, weighed);
}

Made transform_shape(const Shape& shape, std::array<double, 12> m, bool image)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    // a matrix that is no number makes geometry of NaN that OCCT returns
    // as a shape
    for (const double x : m) {
        if (!std::isfinite(x)) {
            throw Standard_Failure("cad-occt: a transform that is not a number");
        }
    }
    gp_Trsf t;
    t.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11]);
    // makeElementTransform: a copy where the transform turns the shape
    // inside out or scales it, else the same shape moved
    const bool copy = t.IsNegative() || std::abs(std::abs(t.ScaleFactor()) - 1) > Precision::Confusion();
    const uint32_t relation = image ? Image : Modified;
    Runs runs;
    const Maps in(shape.shape);
    if (copy) {
        BRepBuilderAPI_Transform make(shape.shape, t, Standard_True);
        const TopoDS_Shape result = make.Shape();
        const Maps out(result);
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                runs.to(out, 0, k, i, relation, make.ModifiedShape(in.of[k](i)));
            }
        }
        return made(result, runs);
    }
    // one place, not a chain: `Moved` puts the move in
    // front of the shape's own place, a list one longer at every move, which
    // OCCT walks for every edge's curve on a face (a body moved 600 times in
    // Free mode, each kept by the Base, took a tenth of a second to box). The
    // chain's own product, as OCCT evaluates it, made one location: the same
    // transform to the bit.
    const TopLoc_Location chained = TopLoc_Location(t) * shape.shape.Location();
    const TopoDS_Shape result = shape.shape.Located(TopLoc_Location(chained.Transformation()));
    const Maps out(result);
    for (int k = 0; k < 3; ++k) {
        if (out.of[k].Extent() != in.of[k].Extent()) {
            throw Standard_Failure("cad-occt: a moved shape has other elements");
        }
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            runs.link(0, k, i, relation, k, i);
        }
    }
    return made(result, runs);
}

// `shape` scaled about `centre` by each axis's factor (Scale): alike every way a similarity
// (BRepBuilderAPI_Transform, the geometry kept as it is: a cylinder stays one), else an affinity
// (BRepBuilderAPI_GTransform, the surfaces made B-splines where an axis stretches them). A copy
// either way, each element modified from its source's.
Made scale_shape(
    const Shape& shape,
    std::array<double, 3> centre,
    std::array<double, 3> factors,
    std::array<double, 9> frame)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Null input shape");
    }
    for (const double x : factors) {
        if (!std::isfinite(x) || x <= Precision::Confusion()) {
            throw Standard_Failure("cad-occt: a scale factor of none or less");
        }
    }
    for (const double x : centre) {
        if (!std::isfinite(x)) {
            throw Standard_Failure("cad-occt: a scale's centre that is not a number");
        }
    }
    const gp_Pnt c(centre[0], centre[1], centre[2]);
    const double eps = 1e-12;
    const bool uniform =
        std::abs(factors[0] - factors[1]) < eps && std::abs(factors[0] - factors[2]) < eps;
    Runs runs;
    const Maps in(shape.shape);
    auto history = [&](const TopoDS_Shape& result, auto& make) {
        const Maps out(result);
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                runs.to(out, 0, k, i, Modified, make.ModifiedShape(in.of[k](i)));
            }
        }
        return made(result, runs);
    };
    if (uniform) {
        gp_Trsf t;
        t.SetScale(c, factors[0]);
        BRepBuilderAPI_Transform make(shape.shape, t, Standard_True);
        return history(make.Shape(), make);
    }
    // x' = c + M (x - c), M = sum of f_k a_k a_k^T along the frame's axes
    // a_k (its rows; the world's, the factors on the diagonal), c - M c the
    // shift
    double m[3][3] = {{0, 0, 0}, {0, 0, 0}, {0, 0, 0}};
    for (int k = 0; k < 3; ++k) {
        for (int i = 0; i < 3; ++i) {
            for (int j = 0; j < 3; ++j) {
                m[i][j] += factors[k] * frame[3 * k + i] * frame[3 * k + j];
            }
        }
    }
    gp_GTrsf g;
    for (int i = 0; i < 3; ++i) {
        for (int j = 0; j < 3; ++j) {
            g.SetValue(i + 1, j + 1, m[i][j]);
        }
    }
    const double cc[3] = {c.X(), c.Y(), c.Z()};
    double shift[3];
    for (int i = 0; i < 3; ++i) {
        shift[i] = cc[i] - (m[i][0] * cc[0] + m[i][1] * cc[1] + m[i][2] * cc[2]);
    }
    g.SetTranslationPart(gp_XYZ(shift[0], shift[1], shift[2]));
    BRepBuilderAPI_GTransform make(shape.shape, g, Standard_True);
    if (!make.IsDone()) {
        throw Standard_Failure("cad-occt: the shape could not be scaled");
    }
    return history(make.Shape(), make);
}

Made boolean_op(uint8_t op, const Shape& arguments, const Shape& tools, const CancelFlag& cancel)
{
    stopIfCancelled(cancel);
    const std::vector<TopoDS_Shape> args = childrenOf(arguments.shape);
    const std::vector<TopoDS_Shape> tls = childrenOf(tools.shape);
    if (args.empty()) {
        throw Standard_Failure("Base shape is null");
    }
    if (tls.empty()) {
        throw Standard_Failure("Tool shape is null");
    }
    std::vector<double> weighed;
    std::vector<TopoDS_Shape> all = args;
    all.insert(all.end(), tls.begin(), tls.end());
    const BooleanMade algo = trusted(op, args, tls, autoFuzzy(args, tls), [&](double fuzzy, bool swap) {
        BooleanMade algo;
        occ::handle<Progress> meeting = new Progress(cancel);
        const bool parallel = worthThreads(args, tls);
        const auto over = [&](auto kind) -> BooleanMade {
            using Algo = typename decltype(kind)::type;
            return over_skins<Algo>(all, fuzzy, parallel, false, meeting->Start());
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
        algo->SetArguments(listOf(swap ? tls : args));
        algo->SetTools(listOf(swap ? args : tls));
        stopIfCancelled(cancel);
        algo->SetRunParallel(parallel);
        algo->SetNonDestructive(Standard_True);
        algo->SetFuzzyValue(fuzzy);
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
    for (const TopoDS_Shape& s : tls) {
        history(*algo, s, input++, res, runs);
    }
    Made out = made(result, runs);
    if (!weighed.empty()) {
        out.weighed = std::make_unique<std::vector<double>>(std::move(weighed));
    }
    return out;
}

// The fuse of solids whose boxes are apart: their compound, every element
// itself, as BRepAlgoAPI_Fuse leaves solids that cannot meet, without
// intersecting them. Inputs are numbered as the
// boolean's: the arguments' children, then the tools'.
Made compound_made(const Shape& arguments, const Shape& tools)
{
    std::vector<TopoDS_Shape> all = childrenOf(arguments.shape);
    for (const TopoDS_Shape& s : childrenOf(tools.shape)) {
        all.push_back(s);
    }
    if (all.empty()) {
        throw Standard_Failure("Base shape is null");
    }
    TopoDS_Compound compound;
    BRep_Builder builder;
    builder.MakeCompound(compound);
    for (const TopoDS_Shape& s : all) {
        builder.Add(compound, s);
    }
    const Maps res(compound);
    Runs runs;
    uint32_t input = 0;
    for (const TopoDS_Shape& s : all) {
        const Maps in(s);
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                const int j = res.of[k].FindIndex(in.of[k](i));
                if (j > 0) {
                    runs.link(input, k, i, Same, k, j);
                }
            }
        }
        ++input;
    }
    return made(compound, runs);
}

Made refine_shape(const Shape& shape)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Cannot remove splitter from empty shape");
    }
    Runs runs;
    const Maps in(shape.shape);
    // makeElementRefine's fall back: the input as it was (each element the same)
    auto unchanged = [&]() {
        Runs same;
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                same.link(0, k, i, Same, k, i);
            }
        }
        return made(shape.shape, same);
    };
    const bool closed = closedShape(shape.shape);
    try {
        // OCCT's UnifySameDomain in place of FreeCAD's FaceUniter
        // (modelRefine.cpp): faces on one surface and edges on one curve
        // merged, with a history (FreeCAD's MultiFuse keeps the fuse's
        // names on the refined shape, FeaturePartFuse.cpp:157)
        ShapeUpgrade_UnifySameDomain unify(shape.shape, Standard_True, Standard_True, Standard_False);
        unify.Build();
        occ::handle<BRepTools_History> h = new BRepTools_History;
        h->Merge(unify.History());
        TopoDS_Shape result = fixSolidOrientation(mergeAcrossSeams(unify.Shape(), h));
        if (result.IsNull() || closedShape(result) != closed) {
            return unchanged();
        }
        const Maps res(result);
        historyOf(h, shape.shape, 0, res, runs);
        return made(result, runs);
    }
    catch (const Standard_Failure&) {
        return unchanged();
    }
}

// The two edges meeting at each of `points` (x, y, z) made one, where they
// alone meet there, between the same faces, one carrying on smoothly into the
// other. The refine joins lines and circles but leaves splines apart, since
// it must not join every pair of them in a body; here the places are given.
// Input 0 is `shape`; the shape as it was where nothing joins, or where the
// joined shape is not sound.
Made join_edges_at(const Shape& shape, rust::Slice<const double> points)
{
    // how far the two edges' directions may differ and still be one line
    constexpr double smooth = 2e-3;
    const Maps in(shape.shape);
    auto unchanged = [&]() {
        Runs same;
        for (int k = 0; k < 3; ++k) {
            for (int i = 1; i <= in.of[k].Extent(); ++i) {
                same.link(0, k, i, Same, k, i);
            }
        }
        return made(shape.shape, same);
    };
    try {
        NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> edgesAt;
        TopExp::MapShapesAndUniqueAncestors(shape.shape, TopAbs_VERTEX, TopAbs_EDGE, edgesAt);
        NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> facesOf;
        TopExp::MapShapesAndUniqueAncestors(shape.shape, TopAbs_EDGE, TopAbs_FACE, facesOf);
        const auto sameFaces = [&](const TopoDS_Shape& a, const TopoDS_Shape& b) {
            const auto& of = facesOf.FindFromKey(a);
            const auto& with = facesOf.FindFromKey(b);
            if (of.IsEmpty() || of.Extent() != with.Extent()) {
                return false;
            }
            for (const TopoDS_Shape& f : of) {
                bool there = false;
                for (const TopoDS_Shape& g : with) {
                    there = there || f.IsSame(g);
                }
                if (!there) {
                    return false;
                }
            }
            return true;
        };
        // the way an edge leaves its end at `v`, along it
        const auto leaves = [](const TopoDS_Edge& e, const TopoDS_Vertex& v, gp_Vec& way) {
            const BRepAdaptor_Curve c(e);
            const bool first = TopExp::FirstVertex(e).IsSame(v);
            gp_Pnt p;
            c.D1(first ? c.FirstParameter() : c.LastParameter(), p, way);
            if (!first) {
                way.Reverse();
            }
            return way.Magnitude() > gp::Resolution();
        };
        NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> keep;
        NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> joining;
        int joints = 0;
        for (int i = 1; i <= edgesAt.Extent(); ++i) {
            const TopoDS_Vertex v = TopoDS::Vertex(edgesAt.FindKey(i));
            const gp_Pnt at = BRep_Tool::Pnt(v);
            bool asked = false;
            for (size_t k = 0; k + 2 < points.size(); k += 3) {
                const double off = at.Distance(gp_Pnt(points[k], points[k + 1], points[k + 2]));
                asked = asked || off <= std::max(1e-5, BRep_Tool::Tolerance(v));
            }
            const auto& meet = edgesAt(i);
            bool joins = asked && meet.Extent() == 2;
            if (joins) {
                const TopoDS_Edge a = TopoDS::Edge(meet.First());
                const TopoDS_Edge b = TopoDS::Edge(meet.Last());
                gp_Vec u, w;
                joins = !BRep_Tool::Degenerated(a) && !BRep_Tool::Degenerated(b)
                    && !TopExp::FirstVertex(a).IsSame(TopExp::LastVertex(a))
                    && !TopExp::FirstVertex(b).IsSame(TopExp::LastVertex(b)) && sameFaces(a, b)
                    && leaves(a, v, u) && leaves(b, v, w) && u.Angle(w.Reversed()) <= smooth;
                if (joins) {
                    joining.Add(a);
                    joining.Add(b);
                    ++joints;
                }
            }
            if (!joins) {
                keep.Add(v);
            }
        }
        if (joints == 0) {
            return unchanged();
        }
        // UnifySameDomain joins splines with splines alone
        BRep_Builder builder;
        for (int i = 1; i <= joining.Extent(); ++i) {
            const TopoDS_Edge e = TopoDS::Edge(joining(i));
            TopLoc_Location where;
            double first = 0.0;
            double last = 0.0;
            const occ::handle<Geom_Curve> c = BRep_Tool::Curve(e, where, first, last);
            if (c.IsNull()) {
                return unchanged();
            }
            if (c->IsKind(STANDARD_TYPE(Geom_BSplineCurve)) || c->IsKind(STANDARD_TYPE(Geom_BezierCurve))) {
                continue;
            }
            const occ::handle<Geom_BSplineCurve> as =
                GeomConvert::CurveToBSplineCurve(new Geom_TrimmedCurve(c, first, last));
            const double tolerance = BRep_Tool::Tolerance(e);
            builder.UpdateEdge(e, as, where, tolerance);
            builder.Range(e, as->FirstParameter(), as->LastParameter(), Standard_True);
            builder.SameParameter(e, Standard_False);
            BRepLib::SameParameter(e, tolerance);
        }
        ShapeUpgrade_UnifySameDomain unify(shape.shape, Standard_True, Standard_False, Standard_True);
        unify.SetAngularTolerance(smooth);
        unify.KeepShapes(keep);
        unify.Build();
        const TopoDS_Shape result = unify.Shape();
        if (result.IsNull()) {
            return unchanged();
        }
        const Maps res(result);
        // each joint gone and nothing else, no edge looser for it
        double was = 0.0;
        double now = 0.0;
        for (int i = 1; i <= in.of[1].Extent(); ++i) {
            was = std::max(was, BRep_Tool::Tolerance(TopoDS::Edge(in.of[1](i))));
        }
        for (int i = 1; i <= res.of[1].Extent(); ++i) {
            now = std::max(now, BRep_Tool::Tolerance(TopoDS::Edge(res.of[1](i))));
        }
        if (res.of[2].Extent() != in.of[2].Extent() || res.of[1].Extent() != in.of[1].Extent() - joints
            || now > std::max(2.0 * was, 1e-4)) {
            return unchanged();
        }
        Runs runs;
        historyOf(unify.History(), shape.shape, 0, res, runs);
        return made(result, runs);
    }
    catch (const Standard_Failure&) {
        return unchanged();
    }
}

// The refine of a shape whose faces lie on surfaces of both hands (a body
// fused with its mirror image: the image's cylinders are left-handed).
// UnifySameDomain does not merge faces of one cylinder whose frames are of
// opposite hands, yet merges the edges they share with merged neighbours,
// and leaves an invalid solid. Every face is put on a
// right-handed surface first (ShapeCustom's DirectModification), then
// unified; the history runs through both steps.
Made refine_shape_direct(const Shape& shape)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Cannot remove splitter from empty shape");
    }
    occ::handle<ShapeCustom_DirectModification> direct = new ShapeCustom_DirectModification;
    NCollection_DataMap<TopoDS_Shape, TopoDS_Shape, TopTools_ShapeMapHasher> context;
    BRepTools_Modifier modifier;
    const TopoDS_Shape turned = ShapeCustom::ApplyModifier(shape.shape, direct, context, modifier);
    if (turned.IsNull()) {
        throw Standard_Failure("cad-occt: the faces could not be made right-handed");
    }
    occ::handle<BRepTools_History> h = new BRepTools_History;
    const Maps in(shape.shape);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            TopoDS_Shape m;
            try {
                m = modifier.ModifiedShape(s);
            }
            catch (const Standard_Failure&) {
                continue;
            }
            if (!m.IsNull() && !m.IsSame(s)) {
                h->AddModified(s, m);
            }
        }
    }
    ShapeUpgrade_UnifySameDomain unify(turned, Standard_True, Standard_True, Standard_False);
    unify.Build();
    h->Merge(unify.History());
    const TopoDS_Shape result = fixSolidOrientation(mergeAcrossSeams(unify.Shape(), h));
    if (result.IsNull()) {
        throw Standard_Failure("cad-occt: the refine made nothing");
    }
    Runs runs;
    const Maps res(result);
    historyOf(h, shape.shape, 0, res, runs);
    return made(result, runs);
}

// How far an edge's curves may lie apart for `mend_paces` to mend it: what a
// surface is held to its edges by.
constexpr double LIES_TOGETHER = 1e-2;

// A result the checker refuses only for how an edge of it runs: the edge's curve in space and its curve on a face lie
// together, but one runs ahead of the other by more than the edge's tolerance,
// or their ranges differ where the edge says they are one. A boolean leaves the
// first where it cuts across an edge made of several joined into one (a surface
// trimmed by another, its rim one closed curve), whose pieces run at very
// different paces: the piece kept is given the tolerance of where the curves
// lie. The sewing of a thickened surface's sides leaves the second. Each such
// edge of a face that fails is made to run at one pace, and what that leaves is
// said by its tolerance and its vertices'. On a copy, as a result shares its
// inputs' edges; each element linked to its own. Refused where the curves lie
// apart, which is no matter of pace, and where there is nothing to mend.
Made mend_paces(const Shape& shape)
{
    if (shape.shape.IsNull()) {
        throw Standard_Failure("cad-occt: no shape to mend");
    }
    BRepBuilderAPI_Copy copy(shape.shape, Standard_True, Standard_False);
    const TopoDS_Shape result = copy.Shape();
    BRepCheck_Analyzer an(result, Standard_True, Standard_True);
    const BRep_Builder builder;
    ShapeMap done;
    int mended = 0;
    for (TopExp_Explorer fx(result, TopAbs_FACE); fx.More(); fx.Next()) {
        if (an.IsValid(fx.Current())) {
            continue;
        }
        for (TopExp_Explorer ex(fx.Current(), TopAbs_EDGE); ex.More(); ex.Next()) {
            const TopoDS_Edge& e = TopoDS::Edge(ex.Current());
            if (BRep_Tool::Degenerated(e) || done.Contains(e)) {
                continue;
            }
            done.Add(e);
            if (an.IsValid(e) && edgeStray(e, result) <= BRep_Tool::Tolerance(e)) {
                continue;
            }
            if (edgeStray(e, result, false) > LIES_TOGETHER) {
                throw Standard_Failure("cad-occt: an edge's curves lie apart");
            }
            builder.SameRange(e, Standard_False);
            builder.SameParameter(e, Standard_False);
            BRepLib::SameParameter(e, 1e-5);
            const double left = 1.001 * edgeStray(e, result);
            if (left > BRep_Tool::Tolerance(e)) {
                builder.UpdateEdge(e, left);
            }
            for (TopExp_Explorer vx(e, TopAbs_VERTEX); vx.More(); vx.Next()) {
                builder.UpdateVertex(TopoDS::Vertex(vx.Current()), BRep_Tool::Tolerance(e));
            }
            ++mended;
        }
    }
    if (mended == 0) {
        throw Standard_Failure("cad-occt: no edge to mend");
    }
    Runs runs;
    const Maps in(shape.shape);
    const Maps res(result);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const int j = res.of[k].FindIndex(copy.ModifiedShape(in.of[k](i)));
            if (j > 0) {
                runs.link(0, k, i, Same, k, j);
            }
        }
    }
    return made(result, runs);
}

// How far apart the two faces beside edge `e` really are along it: its curve
// on one face against its curve on the other, at 33 points (what a gap the
// faces leave, where `edgeStray` measures the edge's own curve against each).
// None for an edge with one face, or a seam.
double facesApart(const TopoDS_Edge& e, const TopoDS_Shape& in)
{
    if (BRep_Tool::Degenerated(e)) {
        return 0.0;
    }
    AncestorMap faces;
    TopExp::MapShapesAndAncestors(in, TopAbs_EDGE, TopAbs_FACE, faces);
    const int at = faces.FindIndex(e);
    if (at == 0) {
        return 0.0;
    }
    std::vector<TopoDS_Face> two;
    for (const TopoDS_Shape& f : faces(at)) {
        if (std::none_of(two.begin(), two.end(), [&](const TopoDS_Face& g) { return g.IsSame(f); })) {
            two.push_back(TopoDS::Face(f));
        }
    }
    if (two.size() != 2) {
        return 0.0;
    }
    double most = 0.0;
    for (int k = 0; k <= 32; ++k) {
        gp_Pnt p[2];
        for (int i = 0; i < 2; ++i) {
            double a, b;
            const occ::handle<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(e, two[i], a, b);
            if (pc.IsNull()) {
                return 0.0;
            }
            const gp_Pnt2d uv = pc->Value(a + (b - a) * k / 32.0);
            p[i] = BRepAdaptor_Surface(two[i], Standard_False).Value(uv.X(), uv.Y());
        }
        most = std::max(most, p[0].Distance(p[1]));
    }
    return most;
}

// A fillet's own edges looser than `limit`, each measured (`edgeStray`): where
// every one truly lies within it, its tolerance made what it measures (a
// tenth more) and each of its vertices the result alone has made what its
// edges there need (each edge's tolerance, and how far the vertex is from
// each curve's end), and true; else false, nothing changed. OCCT stamps an
// approximated edge with a tolerance up to ten times what its curves really
// stray: such a result is sound, only said loosely. What the
// result shares with the base is never changed.
bool tightenLoose(const TopoDS_Shape& base, const TopoDS_Shape& result, double limit)
{
    ShapeMap baseShapes;
    TopExp::MapShapes(base, TopAbs_EDGE, baseShapes);
    TopExp::MapShapes(base, TopAbs_VERTEX, baseShapes);
    std::vector<std::pair<TopoDS_Edge, double>> loose;
    ShapeMap edges;
    TopExp::MapShapes(result, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Edge& e = TopoDS::Edge(edges(i));
        if (baseShapes.Contains(e) || BRep_Tool::Tolerance(e) <= limit) {
            continue;
        }
        const double stray = edgeStray(e, result);
        if (!(stray <= limit / 1.1)) {
            return false;
        }
        loose.emplace_back(e, std::max(1.1 * stray, Precision::Confusion()));
    }
    for (const auto& [e, tol] : loose) {
        occ::down_cast<BRep_TEdge>(e.TShape())->Tolerance(tol);
    }
    // each vertex of a tightened edge the result alone has: what every edge
    // meeting there needs of it
    AncestorMap vertexEdges;
    TopExp::MapShapesAndAncestors(result, TopAbs_VERTEX, TopAbs_EDGE, vertexEdges);
    AncestorMap edgeFaces;
    TopExp::MapShapesAndAncestors(result, TopAbs_EDGE, TopAbs_FACE, edgeFaces);
    ShapeMap done;
    for (const auto& [e, tol] : loose) {
        for (TopExp_Explorer vx(e, TopAbs_VERTEX); vx.More(); vx.Next()) {
            const TopoDS_Vertex& v = TopoDS::Vertex(vx.Current());
            if (baseShapes.Contains(v) || done.Contains(v)) {
                continue;
            }
            done.Add(v);
            const gp_Pnt p = BRep_Tool::Pnt(v);
            double need = Precision::Confusion();
            const int at = vertexEdges.FindIndex(v);
            for (const TopoDS_Shape& es : vertexEdges(at)) {
                const TopoDS_Edge& ev = TopoDS::Edge(es);
                need = std::max(need, BRep_Tool::Tolerance(ev));
                if (BRep_Tool::Degenerated(ev)) {
                    continue;
                }
                const double t = BRep_Tool::Parameter(v, ev);
                need = std::max(need, 1.1 * BRepAdaptor_Curve(ev).Value(t).Distance(p));
                const int ef = edgeFaces.FindIndex(ev);
                if (ef == 0) {
                    continue;
                }
                for (const TopoDS_Shape& fs : edgeFaces(ef)) {
                    const TopoDS_Face& f = TopoDS::Face(fs);
                    const double tf = BRep_Tool::Parameter(v, ev, f);
                    need = std::max(need, 1.1 * BRepAdaptor_Curve(ev, f).Value(tf).Distance(p));
                }
            }
            occ::down_cast<BRep_TVertex>(v.TShape())->Tolerance(need);
        }
    }
    return true;
}

// How far apart a fillet's faces may be where no way builds it sound, and it is
// built all the same, approximate: a tenth of the smallest radius (a fillet
// that works over one refused for being a few percent off). OCCT's own fillet
// of a near-tangent polygon's top parts from the side faces by the radius times
// the sine of the kink (5.2% at 3°), of a sphere's rim by 3 to 8.8% (the fillet
// matrix); one that parts by 19% also reshaped the part far from its edges and
// is refused for that.
constexpr double APPROX_GAP = 0.1;

double roughLimit(rust::Slice<const double> start_radii, rust::Slice<const double> end_radii)
{
    double least = std::numeric_limits<double>::infinity();
    for (double r : start_radii) {
        least = std::min(least, r);
    }
    for (double r : end_radii) {
        least = std::min(least, r);
    }
    return std::max(1e-3, APPROX_GAP * least);
}

// Whether `result`, not sound, is near enough to be built approximate: every
// edge it has and `base` lacks keeps its two faces within `limit` of each
// other and its own curve within it of both (its tolerance then made what it
// measures, `tightenLoose`), and it is valid so. Nothing changed where not.
bool roughWithin(const TopoDS_Shape& base, const TopoDS_Shape& result, double limit)
{
    ShapeMap baseEdges;
    TopExp::MapShapes(base, TopAbs_EDGE, baseEdges);
    for (TopExp_Explorer x(result, TopAbs_EDGE); x.More(); x.Next()) {
        if (!baseEdges.Contains(x.Current()) && facesApart(TopoDS::Edge(x.Current()), result) > limit) {
            return false;
        }
    }
    return tightenLoose(base, result, limit)
        && BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid();
}

std::vector<TopoDS_Edge> contourEdges(BRepFilletAPI_MakeFillet& make);

// Whether `result`'s volume moved from `base`'s the way the edges `rounded`
// say it must: down where every one is convex, up where every
// one is concave (true where they are mixed, or `base` is no solid). OCCT's
// fillet run on through corners it took for smooth comes out valid, near and
// drawn right, its volume measured larger than the part's as if the round
// were added (a prism of 720 sides): not near enough.
bool volumeMovesRight(const std::vector<TopoDS_Edge>& rounded, const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    // a sheet's volume is no measure of anything
    if (!TopExp_Explorer(base, TopAbs_SOLID).More()) {
        return true;
    }
    AncestorMap faces;
    TopExp::MapShapesAndAncestors(base, TopAbs_EDGE, TopAbs_FACE, faces);
    int convex = 0, concave = 0, other = 0;
    for (const TopoDS_Edge& e : rounded) {
        const int at = faces.FindIndex(e);
        if (at == 0 || faces(at).Extent() != 2) {
            ++other;
            continue;
        }
        switch (ChFi3d::DefineConnectType(
            e, TopoDS::Face(faces(at).First()), TopoDS::Face(faces(at).Last()), 1.0e-6, false)) {
        case ChFiDS_Convex:
            ++convex;
            break;
        case ChFiDS_Concave:
            ++concave;
            break;
        default:
            ++other;
        }
    }
    if (other > 0 || (convex > 0) == (concave > 0)) {
        return true;
    }
    GProp_GProps before, after;
    BRepGProp::VolumeProperties(base, before);
    BRepGProp::VolumeProperties(result, after);
    return convex > 0 ? after.Mass() < before.Mass() : after.Mass() > before.Mass();
}

// Face `f`'s normal (out of its solid) where edge `e`'s curve on it is at `t`.
bool normalOn(const TopoDS_Face& f, const TopoDS_Edge& e, double t, gp_Dir& n)
{
    double a, b;
    const occ::handle<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(e, f, a, b);
    if (pc.IsNull()) {
        return false;
    }
    const gp_Pnt2d uv = pc->Value(t);
    BRepAdaptor_Surface s(f, Standard_False);
    BRepLProp_SLProps props(s, uv.X(), uv.Y(), 1, Precision::Confusion());
    if (!props.IsNormalDefined()) {
        return false;
    }
    n = props.Normal();
    if (f.Orientation() == TopAbs_REVERSED) {
        n.Reverse();
    }
    return true;
}

// The widest angle (radians) at which a face the fillet made meets a face it
// rolls on (one beside an edge of its contour, or what the fillet left of it),
// sampled along the edges they share: a fillet is tangent to its supports, and
// one OCCT builds with a radius the geometry cannot take (a round turning
// tighter than the corner it rolls round) meets them at a degree or more while
// its checker passes it.
// (`spines` the edges rounded; `made` what says the faces generated from them
// and what the faces beside them were modified into: OCCT's fillet, or the
// history of the app's own.)
template<class History>
double supportAngleOf(
    const std::vector<TopoDS_Edge>& spines,
    History& make,
    const TopoDS_Shape& base,
    const TopoDS_Shape& result
)
{
    AncestorMap baseFaces;
    TopExp::MapShapesAndAncestors(base, TopAbs_EDGE, TopAbs_FACE, baseFaces);
    ShapeMap resultFaces;
    TopExp::MapShapes(result, TopAbs_FACE, resultFaces);
    double widest = 0.0;
    {
        for (const TopoDS_Edge& spine : spines) {
            const int at = baseFaces.FindIndex(spine);
            if (at == 0) {
                continue;
            }
            // what the fillet left of the faces beside it
            std::vector<TopoDS_Face> supports;
            for (const TopoDS_Shape& f : baseFaces(at)) {
                if (resultFaces.Contains(f)) {
                    supports.push_back(TopoDS::Face(f));
                }
                for (const TopoDS_Shape& m : make.Modified(f)) {
                    if (m.ShapeType() == TopAbs_FACE && resultFaces.Contains(m)) {
                        supports.push_back(TopoDS::Face(m));
                    }
                }
            }
            for (const TopoDS_Shape& g : make.Generated(spine)) {
                if (g.ShapeType() != TopAbs_FACE || !resultFaces.Contains(g)) {
                    continue;
                }
                const TopoDS_Face& made = TopoDS::Face(resultFaces(resultFaces.FindIndex(g)));
                ShapeMap own;
                TopExp::MapShapes(made, TopAbs_EDGE, own);
                for (const TopoDS_Face& sf : supports) {
                    const TopoDS_Face& support = TopoDS::Face(resultFaces(resultFaces.FindIndex(sf)));
                    for (TopExp_Explorer x(support, TopAbs_EDGE); x.More(); x.Next()) {
                        const TopoDS_Edge& e = TopoDS::Edge(x.Current());
                        if (!own.Contains(e) || BRep_Tool::Degenerated(e)) {
                            continue;
                        }
                        double a, b;
                        BRep_Tool::Range(e, a, b);
                        for (int k = 1; k <= 5; ++k) {
                            const double t = a + (b - a) * k / 6.0;
                            gp_Dir n1, n2;
                            if (normalOn(made, e, t, n1) && normalOn(support, e, t, n2)) {
                                widest = std::max(widest, n1.Angle(n2));
                            }
                        }
                    }
                }
            }
        }
    }
    return widest;
}

double supportAngle(BRepFilletAPI_MakeFillet& make, const TopoDS_Shape& base, const TopoDS_Shape& result)
{
    return supportAngleOf(contourEdges(make), make, base, result);
}

// How far `p` is from edge `e`'s curve, exactly (its ends included).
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

// How far a round of `radius` on edge `e` of `base` reaches along its faces,
// at most. A ball of the radius touching two flat faces that
// meet at an angle α touches each r·cot(α/2) from their edge, which is r at a
// right angle and past three radii under some 37°: a slot's or a cutout's
// sharp corner. α is π less the angle between the faces' outward normals, the
// same for a convex edge (α the solid's) and a concave one (α the gap's).
// Taken at 9 places along the edge, the sharpest, with half again for faces
// that curve; three radii and a tenth of a millimetre at least (the fillet
// matrix's own reach). An edge without two faces of its own keeps the least.
double reachAlong(const TopoDS_Edge& e, double radius, const AncestorMap& facesOf)
{
    const double least = 3.0 * radius + 0.1;
    const int index = facesOf.FindIndex(e);
    if (index == 0 || facesOf(index).Extent() != 2 || facesOf(index).First().IsSame(facesOf(index).Last())) {
        return least;
    }
    double a = 0.0, b = 0.0;
    BRep_Tool::Range(e, a, b);
    double widest = 0.0;
    for (int k = 0; k <= 8; ++k) {
        const double t = a + (b - a) * k / 8.0;
        gp_Vec normal[2];
        int n = 0;
        for (const TopoDS_Shape& f : facesOf(index)) {
            const TopoDS_Face& face = TopoDS::Face(f);
            double fa, fb;
            const occ::handle<Geom2d_Curve> on = BRep_Tool::CurveOnSurface(e, face, fa, fb);
            if (on.IsNull()) {
                return least;
            }
            const gp_Pnt2d uv = on->Value(t);
            gp_Pnt p;
            gp_Vec du, dv;
            BRepAdaptor_Surface(face, Standard_False).D1(uv.X(), uv.Y(), p, du, dv);
            gp_Vec v = du.Crossed(dv);
            if (!(v.Magnitude() > 1e-12)) {
                break;
            }
            v.Normalize();
            normal[n++] = face.Orientation() == TopAbs_REVERSED ? -v : v;
        }
        if (n != 2) {
            continue;
        }
        // (cot(α/2) = tan(φ/2), φ the angle between the outward normals; a
        // face folded back on the other, φ = π, is held to a hundred radii)
        const double phi = normal[0].Angle(normal[1]);
        widest = std::max(widest, std::min(std::tan(0.5 * phi), 100.0));
    }
    return std::max(least, 1.5 * widest * radius + 0.1);
}

// How far from tangent a fillet may meet its supports: a fifth of a degree,
// some twenty times what sound fillets come to and a sixth of what the impossible ones OCCT built did (1.27°).
constexpr double SUPPORT_ANGLE = 0.2 * M_PI / 180.0;

// Whether a place on a round lies where the ball that made it touches two faces
// of the part: what a fillet of one radius is, wherever it
// reaches. For the places `localTo` finds further from the edges than a round
// reaches square to them. A round is not cut off where its edge ends but where
// the ball leaves the faces it rolls on: past a face the edge runs out on at a
// slant it goes on for the radius times the cotangent of that slant, ten radii
// and more on a hull, and onto the faces that carry the first two on smoothly.
class RollingBall
{
public:
    // `radius` the one radius of the whole fillet, 0 where it has several
    // (nothing is then on the ball).
    RollingBall(
        const TopoDS_Shape& base,
        double radius,
        const TopoDS_Shape& result,
        const occ::handle<BRepTools_History>& h
    )
        : radius(radius)
    {
        if (!(radius > 0.0) || h.IsNull()) {
            return;
        }
        TopExp::MapShapesAndAncestors(result, TopAbs_EDGE, TopAbs_FACE, beside);
        for (const TopAbs_ShapeEnum kind : {TopAbs_EDGE, TopAbs_VERTEX}) {
            ShapeMap from;
            TopExp::MapShapes(base, kind, from);
            for (int i = 1; i <= from.Extent(); ++i) {
                for (const TopoDS_Shape& f : h->Generated(from(i))) {
                    if (f.ShapeType() == TopAbs_FACE) {
                        rounds.Add(f);
                    }
                }
            }
        }
    }

    // How far the ball at `t` of `e`, an edge of the result, is from touching
    // two of the faces a round `e` bounds meets smoothly, of such rounds the
    // nearest; infinite where it bounds none.
    double off(const TopoDS_Edge& e, double t, const gp_Pnt& p)
    {
        double least = std::numeric_limits<double>::infinity();
        const int at = rounds.IsEmpty() ? 0 : beside.FindIndex(e);
        if (at == 0) {
            return least;
        }
        for (const TopoDS_Shape& f : beside(at)) {
            gp_Dir n;
            if (!rounds.Contains(f) || !normalOn(TopoDS::Face(f), e, t, n)) {
                continue;
            }
            const std::vector<occ::handle<Geom_Surface>>& sides = sidesOf(TopoDS::Face(f));
            for (const double way : {radius, -radius}) {
                const gp_Pnt centre = p.Translated(gp_Vec(n) * way);
                // how far each side is from touching the ball, and where
                std::vector<std::pair<double, gp_Pnt>> touched;
                for (const occ::handle<Geom_Surface>& side : sides) {
                    gp_Pnt on;
                    const double d = toSurface(centre, side, on);
                    touched.emplace_back(std::abs(d - radius), on);
                }
                // the best two that touch it at places apart (a face and what
                // carries it on smoothly touch it at one)
                for (size_t a = 0; a < touched.size(); ++a) {
                    for (size_t b = a + 1; b < touched.size(); ++b) {
                        if (touched[a].second.Distance(touched[b].second) > 0.02 * radius) {
                            least = std::min(least, std::max(touched[a].first, touched[b].first));
                        }
                    }
                }
            }
        }
        return least;
    }

private:
    // The surfaces of the part's own faces that the round `f` meets smoothly.
    const std::vector<occ::handle<Geom_Surface>>& sidesOf(const TopoDS_Face& f)
    {
        if (!sides.Contains(f)) {
            std::vector<occ::handle<Geom_Surface>> found;
            for (TopExp_Explorer x(f, TopAbs_EDGE); x.More(); x.Next()) {
                const TopoDS_Edge& e = TopoDS::Edge(x.Current());
                const int at = beside.FindIndex(e);
                if (at == 0 || BRep_Tool::Degenerated(e)) {
                    continue;
                }
                double a, b;
                BRep_Tool::Range(e, a, b);
                for (const TopoDS_Shape& o : beside(at)) {
                    gp_Dir here, there;
                    if (!rounds.Contains(o) && normalOn(f, e, 0.5 * (a + b), here)
                        && normalOn(TopoDS::Face(o), e, 0.5 * (a + b), there) && here.Angle(there) <= SUPPORT_ANGLE) {
                        found.push_back(BRep_Tool::Surface(TopoDS::Face(o)));
                    }
                }
            }
            sides.Add(f, found);
        }
        return sides.FindFromKey(f);
    }

    // How far `p` is from `surface`, and the place of it nearest, on its
    // borders too: a round ends where the ball touches one, and what is
    // nearest there is no extremum inside it.
    static double toSurface(const gp_Pnt& p, const occ::handle<Geom_Surface>& surface, gp_Pnt& on)
    {
        double least = std::numeric_limits<double>::infinity();
        const auto take = [&](const gp_Pnt& q) {
            const double d = p.Distance(q);
            if (d < least) {
                least = d;
                on = q;
            }
        };
        GeomAPI_ProjectPointOnSurf nearest(p, surface);
        if (nearest.NbPoints() > 0) {
            take(nearest.NearestPoint());
        }
        double u1, u2, v1, v2;
        surface->Bounds(u1, u2, v1, v2);
        const auto border = [&](const occ::handle<Geom_Curve>& c) {
            for (const double t : {c->FirstParameter(), c->LastParameter()}) {
                if (!Precision::IsInfinite(t)) {
                    take(c->Value(t));
                }
            }
            GeomAPI_ProjectPointOnCurve foot(p, c);
            if (foot.NbPoints() > 0) {
                take(foot.NearestPoint());
            }
        };
        if (!surface->IsUPeriodic() && !Precision::IsInfinite(u1) && !Precision::IsInfinite(u2)) {
            border(surface->UIso(u1));
            border(surface->UIso(u2));
        }
        if (!surface->IsVPeriodic() && !Precision::IsInfinite(v1) && !Precision::IsInfinite(v2)) {
            border(surface->VIso(v1));
            border(surface->VIso(v2));
        }
        return least;
    }

    double radius;
    // the faces each edge of the result bounds, the rounds among them, and what
    // each round looked at meets smoothly
    AncestorMap beside;
    ShapeMap rounds;
    NCollection_IndexedDataMap<TopoDS_Shape, std::vector<occ::handle<Geom_Surface>>, TopTools_ShapeMapHasher> sides;
};

// The one radius of a fillet; 0 where it has several.
double oneRadius(rust::Slice<const double> start_radii, rust::Slice<const double> end_radii)
{
    const double r = start_radii.empty() ? 0.0 : start_radii[0];
    for (const rust::Slice<const double>& radii : {start_radii, end_radii}) {
        for (double x : radii) {
            if (std::abs(x - r) > 1e-9) {
                return 0.0;
            }
        }
    }
    return r;
}

// Whether the fillet stays where it rounds: every edge the
// result has and `base` does not, where it lies further than its reach from
// the edges rounded (`rounded`, of the base; each edge's reach for a round of
// `radius`, `reachAlong`), lies on the base edge it is what is left of (`h`'s
// Modified: a face's edge cut short by the round). An edge the fillet made out
// of reach, or a base edge it moved there (a corner's end reshaping a side
// face all the way down), is wrong, though valid and tangent. Each rounded
// edge is taken as a polyline of 64 pieces (the reach is ample for its
// chords), each new edge at 9 points. With `one` the fillet's one radius (else
// 0), a round may reach on past its edges' ends too: straight on as far as it
// takes to leave the part (`goes_on_past`), and anywhere its ball touches two
// of the part's faces (`RollingBall`).
bool localTo(
    const TopoDS_Shape& base,
    const TopoDS_Shape& result,
    const std::vector<TopoDS_Edge>& rounded,
    double radius,
    double one,
    const occ::handle<BRepTools_History>& h
)
{
    AncestorMap facesOf;
    TopExp::MapShapesAndAncestors(base, TopAbs_EDGE, TopAbs_FACE, facesOf);
    std::optional<RollingBall> ball;
    // each rounded edge's pieces, with the box they reach
    struct Run {
        Bnd_Box box;
        std::vector<std::pair<gp_Pnt, gp_Pnt>> pieces;
        double reach;
    };
    std::vector<Run> runs;
    for (const TopoDS_Edge& e : rounded) {
        if (BRep_Tool::Degenerated(e)) {
            continue;
        }
        Run run;
        run.reach = reachAlong(e, radius, facesOf);
        BRepAdaptor_Curve c(e);
        const double a = c.FirstParameter();
        const double b = c.LastParameter();
        gp_Pnt last = c.Value(a);
        run.box.Add(last);
        for (int k = 1; k <= 64; ++k) {
            const gp_Pnt p = c.Value(a + (b - a) * k / 64.0);
            run.pieces.emplace_back(last, p);
            run.box.Add(p);
            last = p;
        }
        run.box.Enlarge(run.reach);
        runs.push_back(std::move(run));
    }
    // and, where a round may run on past its edges' ends, as far as it goes
    // straight on from each before it leaves the part
    if (one > 0.0) {
        AncestorMap facesAt;
        TopExp::MapShapesAndAncestors(base, TopAbs_VERTEX, TopAbs_FACE, facesAt);
        for (const TopoDS_Edge& e : rounded) {
            const int beside = BRep_Tool::Degenerated(e) ? 0 : facesOf.FindIndex(e);
            if (beside == 0 || facesOf(beside).Extent() != 2) {
                continue;
            }
            const TopoDS_Face& f0 = TopoDS::Face(facesOf(beside).First());
            const TopoDS_Face& f1 = TopoDS::Face(facesOf(beside).Last());
            const BRepAdaptor_Curve c(e);
            const bool convex = ChFi3d::DefineConnectType(e, f0, f1, 1.0e-6, false) == ChFiDS_Convex;
            for (const bool last : {false, true}) {
                const TopoDS_Vertex v = last ? TopExp::LastVertex(e) : TopExp::FirstVertex(e);
                const int at = v.IsNull() ? 0 : facesAt.FindIndex(v);
                const double t = last ? c.LastParameter() : c.FirstParameter();
                gp_Pnt end;
                gp_Vec along;
                c.D1(t, end, along);
                gp_Dir n0, n1;
                if (at == 0 || !(along.Magnitude() > 1e-12) || !normalOn(f0, e, t, n0) || !normalOn(f1, e, t, n1)
                    || !(1.0 + n0.Dot(n1) > 1e-6)) {
                    continue;
                }
                along = along.Normalized() * (last ? 1.0 : -1.0);
                // (the ball there, the radius inside both faces of a convex
                // edge and outside both of a concave one)
                const double in = convex ? -one : one;
                const gp_Vec centre = (gp_Vec(n0) + gp_Vec(n1)) * (in / (1.0 + n0.Dot(n1)));
                const gp_Pnt contacts[2] = {
                    end.Translated(centre - gp_Vec(n0) * in), end.Translated(centre - gp_Vec(n1) * in)
                };
                const double past = goes_on_past(end, along, contacts, facesAt(at), f0, f1, one);
                if (past > 0.0) {
                    Run run;
                    run.reach = reachAlong(e, radius, facesOf);
                    run.pieces.emplace_back(end, end.Translated(along * past));
                    run.box.Add(end);
                    run.box.Add(run.pieces.back().second);
                    run.box.Enlarge(run.reach);
                    runs.push_back(std::move(run));
                }
            }
        }
    }
    if (runs.empty()) {
        return true;
    }
    auto near = [&](const gp_Pnt& p) {
        for (const Run& run : runs) {
            if (run.box.IsOut(p)) {
                continue;
            }
            for (const auto& [a, b] : run.pieces) {
                const gp_Vec ab(a, b);
                const gp_Vec ap(a, p);
                const double len2 = ab.SquareMagnitude();
                const double t = len2 > 0.0 ? std::clamp(ap.Dot(ab) / len2, 0.0, 1.0) : 0.0;
                if (p.Distance(a.Translated(ab * t)) <= run.reach) {
                    return true;
                }
            }
        }
        return false;
    };
    ShapeMap baseEdges;
    TopExp::MapShapes(base, TopAbs_EDGE, baseEdges);
    // what each new edge is left of
    NCollection_IndexedDataMap<TopoDS_Shape, std::vector<TopoDS_Edge>, TopTools_ShapeMapHasher> of;
    if (!h.IsNull()) {
        for (int i = 1; i <= baseEdges.Extent(); ++i) {
            for (const TopoDS_Shape& x : h->Modified(baseEdges(i))) {
                if (x.ShapeType() != TopAbs_EDGE) {
                    continue;
                }
                if (!of.Contains(x)) {
                    of.Add(x, {});
                }
                of.ChangeFromKey(x).push_back(TopoDS::Edge(baseEdges(i)));
            }
        }
    }
    ShapeMap edges;
    TopExp::MapShapes(result, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Edge& e = TopoDS::Edge(edges(i));
        if (baseEdges.Contains(e) || BRep_Tool::Degenerated(e)) {
            continue;
        }
        const std::vector<TopoDS_Edge>* sources = of.Contains(e) ? &of.FindFromKey(e) : nullptr;
        const double tol = 1e-4 + 2.0 * BRep_Tool::Tolerance(e);
        BRepAdaptor_Curve c(e);
        const double a = c.FirstParameter();
        const double b = c.LastParameter();
        for (int k = 0; k <= 8; ++k) {
            const double t = a + (b - a) * k / 8.0;
            const gp_Pnt p = c.Value(t);
            if (near(p)) {
                continue;
            }
            bool onSource = false;
            if (sources != nullptr) {
                for (const TopoDS_Edge& src : *sources) {
                    if (offEdge(p, src) <= tol + BRep_Tool::Tolerance(src)) {
                        onSource = true;
                        break;
                    }
                }
            }
            // or on the ball: a round that runs on past the end of its edge
            double offBall = 0.0;
            if (!onSource) {
                if (!ball) {
                    ball.emplace(base, one, result, h);
                }
                offBall = ball->off(e, t, p);
                if (offBall <= 1e-4 + 1e-3 * one) {
                    if (std::getenv("CAD_FILLET_TIMES") != nullptr) {
                        std::fprintf(stderr, "fillet:   out of reach on the ball: edge %d, place %d, %.2e off\n", i, k, offBall);
                    }
                    continue;
                }
            }
            if (!onSource) {
                // (for looking at a case: CAD_FILLET_TIMES)
                if (std::getenv("CAD_FILLET_TIMES") != nullptr) {
                    double least = std::numeric_limits<double>::infinity();
                    int nearest = 0;
                    for (int j = 1; j <= baseEdges.Extent(); ++j) {
                        const TopoDS_Edge& src = TopoDS::Edge(baseEdges(j));
                        const double off = BRep_Tool::Degenerated(src) ? least : offEdge(p, src);
                        if (off < least) {
                            least = off;
                            nearest = j;
                        }
                    }
                    double sourceOff = -1.0;
                    if (sources != nullptr) {
                        sourceOff = offEdge(p, sources->front());
                    }
                    std::fprintf(
                        stderr,
                        "fillet:   changed out of reach: edge %d of the result (%g to %g, tolerance %.1e) at %.6f %.6f %.6f"
                        " (place %d of 8), %s, %.3e off it; %.3e off the base's edge %d, the nearest; %.2e off the ball\n",
                        i, a, b, BRep_Tool::Tolerance(e), p.X(), p.Y(), p.Z(), k,
                        sources == nullptr ? "of no edge known" : "of an edge of the base", sourceOff, least, nearest, offBall);
                }
                return false;
            }
        }
    }
    return true;
}

// A fillet's widest radius, which `localTo` measures each edge's reach by.
double widestOf(rust::Slice<const double> start_radii, rust::Slice<const double> end_radii)
{
    double most = 0.0;
    for (double r : start_radii) {
        most = std::max(most, r);
    }
    for (double r : end_radii) {
        most = std::max(most, r);
    }
    return most;
}

// Whether a fillet that reaches further from its edges than a round does square
// to them (not `localTo`) is right to: every place of it out there on the ball
// (`RollingBall`), and its volume moved the way it must.
bool runsOnRight(
    const TopoDS_Shape& base,
    const TopoDS_Shape& result,
    const std::vector<TopoDS_Edge>& rounded,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii,
    const occ::handle<BRepTools_History>& h
)
{
    const double one = oneRadius(start_radii, end_radii);
    return one > 0.0 && localTo(base, result, rounded, widestOf(start_radii, end_radii), one, h)
        && volumeMovesRight(rounded, base, result);
}

// The edges a fillet's contours round, of the shape it builds on.
std::vector<TopoDS_Edge> contourEdges(BRepFilletAPI_MakeFillet& make)
{
    std::vector<TopoDS_Edge> out;
    for (int ic = 1; ic <= make.NbContours(); ++ic) {
        for (int j = 1; j <= make.NbEdges(ic); ++j) {
            out.push_back(make.Edge(ic, j));
        }
    }
    return out;
}

// How a fillet is built: OCCT's settings, which Part::Fillet leaves as they
// are, then tighter approximations when what those make fails the checker
// even after `repairTurnedPcurves` (the blends where a fillet
// along a line meets fillets along arcs are approximated, and tighter ones
// close where OCCT's own fall short). Two at most, so a radius that truly
// does not fit is refused after two builds; two more at OCCT's own tangent
// angle only where that angle changes the contours or their corners
// (`tangencyMatters`).
struct FilletWay {
    // ChFi3d_Builder::SetParams' tolerances after the angular one: none
    // where OCCT's own (1e-4, 1e-5, 1e-4, 1e-5, 1e-3) are kept
    bool params;
    double tesp, t2d, tapp3d, tapp2d, fleche;
};

constexpr FilletWay FILLET_WAYS[] = {
    {false, 0, 0, 0, 0, 0},
    {true, 1e-5, 1e-6, 1e-5, 1e-6, 1e-4},
};

// OCCT's own angle under which ChFi3d takes two faces for tangent, a tenth of a
// radian, where the app's OCCT takes a hundredth (patch 0020)
// so that a round no longer runs through a polygon's corners as if they were
// smooth. The same test says where a contour stops and how its end is built:
// at a hundredth an edge that meets a seam turning by a degree or two (a cap
// meant tangent to the face beside it, a fold in a top) no longer runs on
// across it, and its round must end at a corner whose third edge is almost
// flat, which OCCT cannot build. A fillet or chamfer that
// builds nothing at a hundredth is tried again at OCCT's own tenth (patch 0024
// sets the angle per thread), held to the same checks, so what OCCT built
// before 0020 builds as it did, and what builds at a hundredth builds as it
// does.
constexpr double OCCT_TANGENT_ANGLE = 0.1;

// ChFi3d's tangent angle on this thread set for a scope and put back however
// the scope ends (a failure, a stop).
struct TangentAngleFor {
    explicit TangentAngleFor(double angle) : was(ChFi3d::TangentAngle()) { ChFi3d::SetTangentAngle(angle); }
    ~TangentAngleFor() { ChFi3d::SetTangentAngle(was); }
    TangentAngleFor(const TangentAngleFor&) = delete;
    TangentAngleFor& operator=(const TangentAngleFor&) = delete;
    double was;
};

// Whether OCCT's fillet or chamfer of `asked` (edges of `base`) can come out
// otherwise at OCCT's own tangent angle than at the thread's: the contours it
// makes of them differ, or an edge at a vertex of one of them is tangent at one
// angle and not the other (where a round ends, its corner is built by which
// edges there are tangent). Where neither, trying again at a tenth would only
// repeat the failure, so a radius that does not fit is refused as fast as it
// was. A chamfer's contours are made as a fillet's are. Anything OCCT throws
// says yes.
bool tangencyMatters(const TopoDS_Shape& base, const std::vector<TopoDS_Edge>& asked)
{
    using Contour = NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher>;
    try {
        auto contoursAt = [&](double angle) {
            const TangentAngleFor at(angle);
            BRepFilletAPI_MakeFillet make(base);
            for (const TopoDS_Edge& e : asked) {
                make.Add(1.0, e);
            }
            std::vector<Contour> out(static_cast<size_t>(make.NbContours()));
            for (int ic = 1; ic <= make.NbContours(); ++ic) {
                for (int ie = 1; ie <= make.NbEdges(ic); ++ie) {
                    out[static_cast<size_t>(ic - 1)].Add(make.Edge(ic, ie));
                }
            }
            return out;
        };
        const std::vector<Contour> here = contoursAt(ChFi3d::TangentAngle());
        const std::vector<Contour> stock = contoursAt(OCCT_TANGENT_ANGLE);
        if (here.size() != stock.size()) {
            return true;
        }
        for (const Contour& c : here) {
            const auto same = std::find_if(stock.begin(), stock.end(), [&c](const Contour& d) {
                if (d.Extent() != c.Extent()) {
                    return false;
                }
                for (Contour::Iterator i(c); i.More(); i.Next()) {
                    if (!d.Contains(i.Value())) {
                        return false;
                    }
                }
                return true;
            });
            if (same == stock.end()) {
                return true;
            }
        }
        AncestorMap facesOf;
        TopExp::MapShapesAndAncestors(base, TopAbs_EDGE, TopAbs_FACE, facesOf);
        AncestorMap edgesAt;
        TopExp::MapShapesAndAncestors(base, TopAbs_VERTEX, TopAbs_EDGE, edgesAt);
        Contour seen;
        for (const Contour& c : here) {
            for (Contour::Iterator i(c); i.More(); i.Next()) {
                for (TopExp_Explorer vx(i.Value(), TopAbs_VERTEX); vx.More(); vx.Next()) {
                    const int at = edgesAt.FindIndex(vx.Current());
                    if (at == 0) {
                        continue;
                    }
                    for (const TopoDS_Shape& x : edgesAt(at)) {
                        if (!seen.Add(x) || BRep_Tool::Degenerated(TopoDS::Edge(x))) {
                            continue;
                        }
                        const int fx = facesOf.FindIndex(x);
                        if (fx == 0 || facesOf(fx).Extent() != 2 || facesOf(fx).First().IsSame(facesOf(fx).Last())) {
                            continue;
                        }
                        const TopoDS_Edge& e = TopoDS::Edge(x);
                        const TopoDS_Face& f1 = TopoDS::Face(facesOf(fx).First());
                        const TopoDS_Face& f2 = TopoDS::Face(facesOf(fx).Last());
                        const bool tight = ChFi3d::IsTangentFaces(e, f1, f2);
                        const TangentAngleFor tenth(OCCT_TANGENT_ANGLE);
                        if (ChFi3d::IsTangentFaces(e, f1, f2) != tight) {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }
    catch (const Standard_Failure&) {
        return true;
    }
}

// The contours OCCT makes of `edges` (1-based into `map`, of `shape`): each
// the indices into `edges` of the edges it holds, in the order they come.
std::vector<std::vector<size_t>> contoursOf(
    const TopoDS_Shape& shape,
    const ShapeMap& map,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii
)
{
    BRepFilletAPI_MakeFillet make(shape);
    for (size_t i = 0; i < edges.size(); ++i) {
        make.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(static_cast<int>(edges[i]))));
    }
    std::vector<std::vector<size_t>> out;
    std::vector<int> seen;
    for (size_t i = 0; i < edges.size(); ++i) {
        const int c = make.Contour(TopoDS::Edge(map(static_cast<int>(edges[i]))));
        const auto at = std::find(seen.begin(), seen.end(), c);
        if (at == seen.end()) {
            seen.push_back(c);
            out.push_back({i});
        } else {
            out[static_cast<size_t>(at - seen.begin())].push_back(i);
        }
    }
    return out;
}

// An edge a fillet's result has and its base does not, at its middle and its
// two ends: what `leftOf` tells against an edge of the base.
struct NewEdge {
    TopoDS_Edge edge;
    gp_Pnt at[3];
    gp_Vec way[3];
};

// The edges of `in` that the base does not have (`baseEdges`: the base's).
std::vector<NewEdge> newEdgesOf(const TopoDS_Shape& in, const ShapeMap& baseEdges)
{
    std::vector<NewEdge> out;
    ShapeMap edges;
    TopExp::MapShapes(in, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Edge& x = TopoDS::Edge(edges(i));
        if (baseEdges.Contains(x) || BRep_Tool::Degenerated(x)) {
            continue;
        }
        NewEdge piece;
        piece.edge = x;
        const BRepAdaptor_Curve c(x);
        const double a = c.FirstParameter();
        const double b = c.LastParameter();
        int k = 0;
        for (const double part : {0.5, 0.0, 1.0}) {
            c.D1(a + (b - a) * part, piece.at[k], piece.way[k]);
            ++k;
        }
        out.push_back(piece);
    }
    return out;
}

// Those of `pieces` that lie along `e`, an edge of the base: what a fillet
// beside it left of it. OCCT's fillet says what became of a face, and of an
// edge only what it rounds: an edge it cuts short, where a round beside it
// ends on one of its faces, is a new edge that nothing says is the old one's.
// Each is at its middle and its ends on `e`'s curve within its tolerance, and
// runs the way `e` does there.
std::vector<TopoDS_Edge> leftOf(const TopoDS_Edge& e, const std::vector<NewEdge>& pieces)
{
    std::vector<TopoDS_Edge> out;
    if (BRep_Tool::Degenerated(e) || pieces.empty()) {
        return out;
    }
    Bnd_Box reach;
    BRepBndLib::Add(e, reach);
    reach.Enlarge(1e-5);
    std::optional<BRepAdaptor_Curve> whole;
    for (const NewEdge& piece : pieces) {
        if (reach.IsOut(piece.at[0]) || reach.IsOut(piece.at[1]) || reach.IsOut(piece.at[2])) {
            continue;
        }
        if (!whole) {
            whole.emplace(e);
        }
        const double within = 1e-6 + BRep_Tool::Tolerance(piece.edge) + BRep_Tool::Tolerance(e);
        bool on = true;
        for (int k = 0; k < 3 && on; ++k) {
            Extrema_ExtPC nearest(piece.at[k], *whole, whole->FirstParameter(), whole->LastParameter());
            double least = std::numeric_limits<double>::infinity();
            double where = 0.0;
            if (nearest.IsDone()) {
                for (int j = 1; j <= nearest.NbExt(); ++j) {
                    if (nearest.SquareDistance(j) < least) {
                        least = nearest.SquareDistance(j);
                        where = nearest.Point(j).Parameter();
                    }
                }
            }
            // (an end of the piece at an end of the edge is no extremum
            // inside it)
            for (const double end : {whole->FirstParameter(), whole->LastParameter()}) {
                const double d = whole->Value(end).SquareDistance(piece.at[k]);
                if (d < least) {
                    least = d;
                    where = end;
                }
            }
            if (!(std::sqrt(least) <= within)) {
                on = false;
                break;
            }
            gp_Pnt there;
            gp_Vec along;
            whole->D1(where, there, along);
            const gp_Vec& way = piece.way[k];
            if (way.Magnitude() > 1e-12 && along.Magnitude() > 1e-12
                && way.Normalized().Crossed(along.Normalized()).Magnitude() > 0.05) {
                on = false;
            }
        }
        if (on) {
            out.push_back(piece.edge);
        }
    }
    return out;
}

// Whether an edge asked to be rounded (`asked`, of `base`, whose edges
// `baseEdges` are) is still an edge of `result` somewhere: the edge itself,
// or what is left of it (`leftOf`), at a place where its two faces turn by
// more than five degrees (an edge that fades into a smooth join is no edge
// there, and no round). A fillet that leaves an edge out is valid, tangent
// where it does round and changes nothing far away, so it passed every other
// check: the contours one after another left eight of a boss's eighteen
// edges sharp, found again by name on what the contours before had made and
// not there by it.
bool leftSharp(
    const TopoDS_Shape& base,
    const ShapeMap& baseEdges,
    const std::vector<TopoDS_Edge>& asked,
    const TopoDS_Shape& result
)
{
    ShapeMap now;
    TopExp::MapShapes(result, TopAbs_EDGE, now);
    const std::vector<NewEdge> pieces = newEdgesOf(result, baseEdges);
    // (the base's faces beside each edge: asked for only where something is
    // left of one)
    std::optional<AncestorMap> beside;
    // whether the base's two faces turn at the place of `e` nearest `at`
    auto sharpAt = [&](const TopoDS_Edge& e, const gp_Pnt& at) {
        if (!beside) {
            beside.emplace();
            TopExp::MapShapesAndAncestors(base, TopAbs_EDGE, TopAbs_FACE, *beside);
        }
        const int index = beside->FindIndex(e);
        if (index == 0 || (*beside)(index).Extent() != 2 || (*beside)(index).First().IsSame((*beside)(index).Last())) {
            return false;
        }
        const BRepAdaptor_Curve whole(e);
        Extrema_ExtPC nearest(at, whole, whole.FirstParameter(), whole.LastParameter());
        double t = 0.5 * (whole.FirstParameter() + whole.LastParameter());
        if (nearest.IsDone() && nearest.NbExt() > 0) {
            int best = 1;
            for (int j = 2; j <= nearest.NbExt(); ++j) {
                if (nearest.SquareDistance(j) < nearest.SquareDistance(best)) {
                    best = j;
                }
            }
            t = nearest.Point(best).Parameter();
        }
        gp_Vec normal[2];
        int k = 0;
        for (const TopoDS_Shape& f : (*beside)(index)) {
            const TopoDS_Face& face = TopoDS::Face(f);
            double a, b;
            const occ::handle<Geom2d_Curve> on = BRep_Tool::CurveOnSurface(e, face, a, b);
            if (on.IsNull()) {
                return false;
            }
            const gp_Pnt2d uv = on->Value(t);
            gp_Pnt p;
            gp_Vec du, dv;
            BRepAdaptor_Surface(face, Standard_False).D1(uv.X(), uv.Y(), p, du, dv);
            normal[k] = du.Crossed(dv);
            if (!(normal[k].Magnitude() > 1e-12)) {
                return false;
            }
            normal[k].Normalize();
            ++k;
        }
        // (the lesser of the angle and its supplement: which way each normal
        // points is not asked)
        return normal[0].Crossed(normal[1]).Magnitude() > std::sin(5.0 * M_PI / 180.0);
    };
    for (const TopoDS_Edge& e : asked) {
        if (BRep_Tool::Degenerated(e)) {
            continue;
        }
        std::vector<TopoDS_Edge> left;
        if (now.Contains(e)) {
            left.push_back(e);
        } else {
            left = leftOf(e, pieces);
        }
        for (const TopoDS_Edge& x : left) {
            const BRepAdaptor_Curve piece(x);
            const double a = piece.FirstParameter();
            const double b = piece.LastParameter();
            for (const double k : {0.5, 0.25, 0.75}) {
                if (sharpAt(e, piece.Value(a + (b - a) * k))) {
                    return true;
                }
            }
        }
    }
    return false;
}

// The edges asked to be rounded (1-based into `map`).
std::vector<TopoDS_Edge> askedEdges(const ShapeMap& map, rust::Slice<const uint32_t> edges)
{
    std::vector<TopoDS_Edge> out;
    for (size_t i = 0; i < edges.size(); ++i) {
        out.push_back(TopoDS::Edge(map(static_cast<int>(edges[i]))));
    }
    return out;
}

// The fillet built a contour at a time, where building them
// together failed or was refused: each contour's edges, found again on what
// the contours before it made (the edge itself, or what they left of it), are
// rounded on that, so where two contours meet the later stripe ends on the
// earlier one's faces instead of OCCT closing a corner between them, which is
// where it fails or comes out wrong (a two-stripe corner across tangent
// surfaces). Each step checked as a whole build is (valid, tangent to what it
// rolls on); the history from `base` to the result in `h`. Throws where a step
// does not build, and where there is a single contour (nothing to gain).
TopoDS_Shape filletContourByContour(
    const TopoDS_Shape& base,
    const ShapeMap& map,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii,
    const CancelFlag& cancel,
    occ::handle<BRepTools_History>& h,
    bool& ranOn
)
{
    const std::vector<std::vector<size_t>> contours =
        contoursOf(base, map, edges, start_radii, end_radii);
    if (contours.size() < 2) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    std::vector<TopoDS_Edge> rounded;
    {
        BRepFilletAPI_MakeFillet all(base);
        for (size_t i = 0; i < edges.size(); ++i) {
            all.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(static_cast<int>(edges[i]))));
        }
        rounded = contourEdges(all);
    }
    TopoDS_Shape current = base;
    for (const std::vector<size_t>& contour : contours) {
        stopIfCancelled(cancel);
        ShapeMap now;
        TopExp::MapShapes(current, TopAbs_EDGE, now);
        // (the edges the contours before made, taken once where one is asked for)
        std::optional<std::vector<NewEdge>> pieces;
        BRepFilletAPI_MakeFillet make(current);
        int added = 0;
        for (size_t i : contour) {
            const TopoDS_Shape& e = map(static_cast<int>(edges[i]));
            std::vector<TopoDS_Shape> found;
            if (now.Contains(e)) {
                found.push_back(e);
            } else if (!h.IsNull()) {
                for (const TopoDS_Shape& x : h->Modified(e)) {
                    if (x.ShapeType() == TopAbs_EDGE && now.Contains(x)) {
                        found.push_back(x);
                    }
                }
                // (OCCT says of no edge that a round beside it cut it short:
                // what is left of it is found by where it lies)
                if (found.empty()) {
                    if (!pieces) {
                        pieces = newEdgesOf(current, map);
                    }
                    for (const TopoDS_Edge& x : leftOf(TopoDS::Edge(e), *pieces)) {
                        found.push_back(x);
                    }
                }
            }
            for (const TopoDS_Shape& x : found) {
                make.Add(start_radii[i], end_radii[i], TopoDS::Edge(x));
                ++added;
            }
        }
        if (added == 0) {
            // what the contours before it rounded took it away
            continue;
        }
        occ::handle<Progress> progress = new Progress(cancel);
        make.Build(progress->Start());
        stopIfCancelled(cancel);
        if (!make.IsDone() || make.Shape().IsNull()) {
            throw StdFail_NotDone("BRep_API: command not done");
        }
        const TopoDS_Shape next = make.Shape();
        const bool broken = !BRepCheck_Analyzer(next, Standard_True, Standard_True).IsValid();
        if ((broken && !mendFillet(current, next)) || supportAngle(make, current, next) > SUPPORT_ANGLE
            || (broken && !volumeMovesRight(contourEdges(make), current, next))) {
            throw StdFail_NotDone("The result is not a valid solid");
        }
        NCollection_List<TopoDS_Shape> arguments;
        arguments.Append(current);
        occ::handle<BRepTools_History> step = new BRepTools_History(arguments, make);
        if (h.IsNull()) {
            h = step;
        } else {
            h->Merge(step);
        }
        current = next;
    }
    ranOn = !localTo(base, current, rounded, widestOf(start_radii, end_radii), 0.0, h);
    if ((ranOn && !runsOnRight(base, current, rounded, start_radii, end_radii, h))
        || leftSharp(base, map, askedEdges(map, edges), current)) {
        throw StdFail_NotDone("The result is not a valid solid");
    }
    return current;
}

// the app's own fillet of these edges (blend.cpp), held to
// what OCCT's result is held to: valid, no face wrapped, its own edges as
// tight as it was built to, tangent to the faces it rolls on, nothing changed
// far from the edges rounded. One radius an edge, the contours OCCT makes of
// the edges (so the edges carried along are the same). Throws where it does
// not build, or builds what the checks refuse.
Made ownFillet(
    const Shape& base,
    const ShapeMap& map,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii,
    const CancelFlag& cancel,
    bool further,
    bool& ranOn
)
{
    for (size_t i = 0; i < edges.size(); ++i) {
        if (std::abs(start_radii[i] - end_radii[i]) > 1e-12) {
            throw StdFail_NotDone("blend: a radius that changes along its edge is not built yet");
        }
    }
    std::vector<BlendEdge> list;
    std::vector<TopoDS_Edge> rounded;
    {
        BRepFilletAPI_MakeFillet all(base.shape);
        for (size_t i = 0; i < edges.size(); ++i) {
            all.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(static_cast<int>(edges[i]))));
        }
        for (int ic = 1; ic <= all.NbContours(); ++ic) {
            double radius = 0.0;
            for (size_t i = 0; i < edges.size(); ++i) {
                if (all.Contour(TopoDS::Edge(map(static_cast<int>(edges[i])))) != ic) {
                    continue;
                }
                if (radius > 0.0 && std::abs(radius - start_radii[i]) > 1e-12) {
                    throw StdFail_NotDone("blend: a radius that changes along a contour is not built yet");
                }
                radius = start_radii[i];
            }
            for (int j = 1; j <= all.NbEdges(ic); ++j) {
                list.push_back({all.Edge(ic, j), radius});
                rounded.push_back(all.Edge(ic, j));
            }
        }
        // an edge picked that OCCT put in no contour (one that ends at a
        // sphere's pole beside another picked there)
        for (size_t i = 0; i < edges.size(); ++i) {
            const TopoDS_Edge& e = TopoDS::Edge(map(static_cast<int>(edges[i])));
            // (the pole itself, an edge without length, rounds nothing)
            bool have = BRep_Tool::Degenerated(e);
            for (const TopoDS_Edge& r : rounded) {
                have = have || r.IsSame(e);
            }
            if (!have) {
                list.push_back({e, start_radii[i]});
                rounded.push_back(e);
            }
        }
    }
    Blended built = blend_edges(base.shape, list, cancel, further);
    const TopoDS_Shape& result = built.shape;
    if (anyNewWrapped(base.shape, result)) {
        throw StdFail_NotDone("blend: a face of it runs further round its surface than it goes");
    }
    const double limit = looseLimit(start_radii, end_radii);
    if (loosestNew(base.shape, result) > limit
        && !(tightenLoose(base.shape, result, limit)
             && BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid())) {
        throw StdFail_NotDone("blend: its own edges are loose");
    }
    if (supportAngleOf(rounded, *built.history, base.shape, result) > SUPPORT_ANGLE) {
        throw StdFail_NotDone("blend: it is not tangent to the faces it rolls on");
    }
    ranOn = !localTo(base.shape, result, rounded, widestOf(start_radii, end_radii), 0.0, built.history);
    if (ranOn && !runsOnRight(base.shape, result, rounded, start_radii, end_radii, built.history)) {
        throw StdFail_NotDone("blend: it changed the part far from the edges it rounds");
    }
    if (leftSharp(base.shape, map, askedEdges(map, edges), result)) {
        throw StdFail_NotDone("blend: an edge it was asked to round is still sharp");
    }
    Runs runs;
    const Maps to(result);
    historyOf(built.history, base.shape, 0, to, runs);
    // the first and last pieces of a round made in pieces round a closed
    // edge, said as a sweep's start and end are (`Blended::ends`): generated
    // from the one edge and bounded alike, they are otherwise told apart only
    // by where they lie, which a radius moves
    if (!built.ends.IsEmpty()) {
        for (size_t at = 0; at + 5 < runs.links.size(); at += 6) {
            if (runs.links[at + 3] != Generated || runs.links[at + 4] != 2) {
                continue;
            }
            const int* end = built.ends.Seek(to.of[2](static_cast<int>(runs.links[at + 5])));
            if (end != nullptr && *end != 0) {
                runs.links[at + 3] = *end == 1 ? First : Last;
            }
        }
    }
    return made(result, runs);
}

// CAD_BLEND, for looking at the app's own fillet: `first` tries it
// before OCCT's, `off` never tries it; anything else, after OCCT's ways.
int ownFilletOrder()
{
    const char* said = std::getenv("CAD_BLEND");
    if (said == nullptr) {
        return 0;
    }
    return std::strcmp(said, "first") == 0 ? 1 : std::strcmp(said, "off") == 0 ? -1 : 0;
}

// Whether a round of these edges, or of the edges that run on from them
// smoothly, runs out to a point somewhere: an edge at one end of which the
// two faces beside it meet smoothly, as the seam between two earlier rounds
// does where it reaches the face both are tangent to (a block's top rounded,
// then its vertical edges: each runs on up a seam to the top's corner). There
// the ball's two lines of contact close on each other and the round ends in
// a point. OCCT walks such an edge as any other and builds a face that is
// tangent to both sides but not the ball's: measured against the ball's true
// surface (the body's opening by the ball) it is 0.6% of the radius off where
// the radius is half the earlier rounds', 4% off where it is nearly theirs,
// it cannot walk it at all where it is theirs or more, and none of that shows
// in what its result is held to. The app's own blend builds these to the
// ball, so it is tried first for them.
bool runsOutSomewhere(const Shape& base, const ShapeMap& map, rust::Slice<const uint32_t> edges)
{
    AncestorMap facesOf;
    TopExp::MapShapesAndAncestors(base.shape, TopAbs_EDGE, TopAbs_FACE, facesOf);
    AncestorMap edgesAt;
    TopExp::MapShapesAndAncestors(base.shape, TopAbs_VERTEX, TopAbs_EDGE, edgesAt);
    // the angle between the two faces' normals at `t` along the edge, or -1
    auto between = [](const TopoDS_Edge& e, const TopoDS_Face f[2], double t) {
        gp_Vec n[2];
        for (int i = 0; i < 2; ++i) {
            double a, b;
            const occ::handle<Geom2d_Curve> on = BRep_Tool::CurveOnSurface(e, f[i], a, b);
            const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(f[i]);
            if (on.IsNull() || surface.IsNull()) {
                return -1.0;
            }
            const gp_Pnt2d uv = on->Value(t);
            gp_Pnt at;
            gp_Vec su, sv;
            surface->D1(uv.X(), uv.Y(), at, su, sv);
            n[i] = su.Crossed(sv);
            if (!(n[i].Magnitude() > 1e-12)) {
                return -1.0;
            }
            if (f[i].Orientation() == TopAbs_REVERSED) {
                n[i].Reverse();
            }
        }
        return n[0].Angle(n[1]);
    };
    std::vector<TopoDS_Edge> todo;
    for (size_t i = 0; i < edges.size(); ++i) {
        todo.push_back(TopoDS::Edge(map(static_cast<int>(edges[i]))));
    }
    NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> seen;
    while (!todo.empty() && seen.Extent() < 4096) {
        const TopoDS_Edge e = todo.back();
        todo.pop_back();
        if (!seen.Add(e) || BRep_Tool::Degenerated(e)) {
            continue;
        }
        const int at = facesOf.FindIndex(e);
        if (at == 0 || facesOf(at).Extent() != 2) {
            continue;
        }
        const TopoDS_Face f[2] = {TopoDS::Face(facesOf(at).First()), TopoDS::Face(facesOf(at).Last())};
        if (f[0].IsSame(f[1])) {
            continue;
        }
        const BRepAdaptor_Curve curve(e);
        const double a = curve.FirstParameter();
        const double b = curve.LastParameter();
        const double middle = between(e, f, 0.5 * (a + b));
        if (middle > 1e-2) {
            for (const double t : {a, b}) {
                const double here = between(e, f, t);
                if (here >= 0.0 && here < 1e-4) {
                    return true;
                }
            }
        }
        // the edges that run on from its ends smoothly
        for (const double t : {a, b}) {
            gp_Pnt p;
            gp_Vec d;
            curve.D1(t, p, d);
            if (!(d.Magnitude() > 1e-12)) {
                continue;
            }
            for (TopExp_Explorer vx(e, TopAbs_VERTEX); vx.More(); vx.Next()) {
                const TopoDS_Vertex v = TopoDS::Vertex(vx.Current());
                const int where = edgesAt.FindIndex(v);
                if (where == 0 || BRep_Tool::Pnt(v).Distance(p) > 10.0 * BRep_Tool::Tolerance(v) + 1e-7) {
                    continue;
                }
                for (const TopoDS_Shape& other : edgesAt(where)) {
                    const TopoDS_Edge x = TopoDS::Edge(other);
                    if (x.IsSame(e) || seen.Contains(x) || BRep_Tool::Degenerated(x)) {
                        continue;
                    }
                    const BRepAdaptor_Curve next(x);
                    for (const double s : {next.FirstParameter(), next.LastParameter()}) {
                        gp_Pnt q;
                        gp_Vec dx;
                        next.D1(s, q, dx);
                        if (q.Distance(p) < 10.0 * BRep_Tool::Tolerance(v) + 1e-7 && dx.Magnitude() > 1e-12
                            && std::abs(d.Normalized().Dot(dx.Normalized())) > 1.0 - 1e-6) {
                            todo.push_back(x);
                        }
                    }
                }
            }
        }
    }
    return false;
}

// Says why the app's own fillet did not build, where CAD_BLEND_LOG asks.
void ownFilletSaid(const Standard_Failure& e)
{
    if (std::getenv("CAD_BLEND_LOG") != nullptr) {
        std::fprintf(stderr, "blend: not built: %s\n", e.what());
    }
}

// What OCCT's fillet and chamfer are built on: a copy of
// `given`'s topology, its geometry the same objects. ChFi3d writes the
// tolerances it needs into the vertices and edges of the shape it is given,
// in place, whether it builds or not, and repairs made on its result reach
// whatever the result shares with it. A body shares those with the feature
// before it, so a fillet tried, refused or undone left that body looser than
// it was (a wedge's vertex from 1e-7 to 1.3e-3 mm at a 3 mm round), and it
// built differently after. The copy keeps every map's order, so an index
// into the given shape's edges or faces names the same one in the copy, and
// the history read against the copy is the given shape's.
Shape untouched(const Shape& given)
{
    if (given.shape.IsNull()) {
        return Shape{given.shape};
    }
    return Shape{BRepBuilderAPI_Copy(given.shape, Standard_False, Standard_False).Shape()};
}

Made fillet_edges(
    const Shape& given,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii,
    const CancelFlag& cancel
)
{
    const Shape base = untouched(given);
    stopIfCancelled(cancel);
    if (base.shape.IsNull()) {
        throw Standard_Failure("No object linked");
    }
    if (edges.size() != start_radii.size() || edges.size() != end_radii.size()) {
        throw Standard_Failure("cad-occt: an edge without its radius");
    }
    if (edges.empty()) {
        throw Standard_Failure("Null input shape");
    }
    FilletClock clock;
    // every way tried walks the same faces: each face's classifier and sample
    // count made once for all of them (patches 0045, 0046)
    const BRepTopAdaptor_KeptFaces kept;
    ShapeMap map;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, map);
    for (size_t i = 0; i < edges.size(); ++i) {
        const int index = static_cast<int>(edges[i]);
        if (index < 1 || index > map.Extent()) {
            throw Standard_Failure("Invalid edge link");
        }
    }
    // what the base fails already (an imported part) says nothing of the
    // fillet: its result is then taken as OCCT makes it (`refuseIfBroken`)
    bool baseValid = false;
    bool baseChecked = false;
    // the first way's failure is the one said, if none builds
    std::string first;
    // the first result near enough to build approximate (`roughWithin`),
    // taken where no way and no contour at a time builds it sound
    std::optional<Made> rough;
    // the first sound one that reaches further than a round does square to its
    // edges, taken where nothing at all builds otherwise
    std::optional<Made> ranOn;
    const int own = ownFilletOrder();
    // whether the own blend was tried first, and not to be tried again
    bool ownTried = false;
    const bool runsOut = own == 0 && runsOutSomewhere(base, map, edges);
    clock.step("runs out somewhere");
    if (own > 0 || runsOut) {
        ownTried = true;
        try {
            bool far = false;
            Made out = ownFillet(base, map, edges, start_radii, end_radii, cancel, false, far);
            if (!far) {
                return out;
            }
            ranOn = std::move(out);
        }
        catch (const Standard_Failure& e) {
            stopIfCancelled(cancel);
            ownFilletSaid(e);
        }
    }
    // OCCT's fillet in each of its ways, at the thread's tangent angle: the
    // first that builds sound
    auto ways = [&]() -> std::optional<Made> {
        for (const FilletWay& way : FILLET_WAYS) {
            stopIfCancelled(cancel);
            // (CAD_FILLET_TIGHT, for looking: OCCT's tighter way alone, to
            // see which way its own approximation leans)
            if (!way.params && std::getenv("CAD_FILLET_TIGHT") != nullptr) {
                continue;
            }
            BRepFilletAPI_MakeFillet make(base.shape);
            if (way.params) {
                // the angular tolerance ChFi3d_FilBuilder's constructor gives
                make.SetParams(1.0e-2, way.tesp, way.t2d, way.tapp3d, way.tapp2d, way.fleche);
            }
            for (size_t i = 0; i < edges.size(); ++i) {
                // Part::Fillet: a radius at each end; an edge in a tangent chain
                // already added adds nothing (OCCT rounds the whole chain)
                make.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(static_cast<int>(edges[i]))));
            }
            TopoDS_Shape result;
            try {
                occ::handle<Progress> progress = new Progress(cancel);
                make.Build(progress->Start());
                clock.step(way.params ? "occt build (tight)" : "occt build");
                stopIfCancelled(cancel);
                if (!make.IsDone()) {
                    throw StdFail_NotDone("BRep_API: command not done");
                }
                result = make.Shape();
                if (result.IsNull()) {
                    throw Standard_Failure("Resulting shape is null");
                }
                const bool valid = BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid();
                clock.step("checker");
                bool mended = false;
                if (!valid) {
                    if (!baseChecked) {
                        baseValid = BRepCheck_Analyzer(base.shape, Standard_True, Standard_True).IsValid();
                        baseChecked = true;
                    }
                    if (baseValid && !mendFillet(base.shape, result)) {
                        throw StdFail_NotDone("The result is not a valid solid");
                    }
                    mended = baseValid;
                    clock.step("mended");
                }
                // what OCCT's checker passes and is wrong all the same: a face whose curves run the long way round its
                // surface; an edge of its own whose curves truly stray further
                // than it was built to (one only stamped loose is said as tight
                // as it is); a fillet not tangent to what it rolls on
                if (anyNewWrapped(base.shape, result)) {
                    throw StdFail_NotDone("The result is not a valid solid");
                }
                clock.step("wrapped");
                const double limit = looseLimit(start_radii, end_radii);
                bool approximate = false;
                // anything of its own looser than it was built to, its edges or
                // its corners: its volume is checked too (`volumeMovesRight`)
                bool loose = false;
                if (loosestNew(base.shape, result) > limit) {
                    loose = true;
                    if (tightenLoose(base.shape, result, limit)) {
                        if (!BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid()) {
                            throw StdFail_NotDone("The result is not a valid solid");
                        }
                    } else if (rough || !roughWithin(base.shape, result, roughLimit(start_radii, end_radii))) {
                        throw StdFail_NotDone("The result is not a valid solid");
                    } else {
                        approximate = true;
                    }
                }
                clock.step(loose ? "loose (tightened)" : "loose");
                NCollection_List<TopoDS_Shape> arguments;
                arguments.Append(base.shape);
                const occ::handle<BRepTools_History> h = new BRepTools_History(arguments, make);
                clock.step("history");
                const bool tangent = !(supportAngle(make, base.shape, result) > SUPPORT_ANGLE);
                clock.step("support angle");
                const bool local =
                    tangent && localTo(base.shape, result, contourEdges(make), widestOf(start_radii, end_radii), 0.0, h);
                clock.step("local");
                // one that runs on past its edges' ends, and is right to: for
                // where nothing else builds, so what built before builds as it did
                if (tangent && !local && !approximate && !ranOn
                    && runsOnRight(base.shape, result, contourEdges(make), start_radii, end_radii, h)
                    && !leftSharp(base.shape, map, askedEdges(map, edges), result)) {
                    Runs runs;
                    history(make, base.shape, 0, Maps(result), runs);
                    ranOn = made(result, runs);
                    clock.step("runs on past its edges' ends");
                }
                const bool sharp = local && leftSharp(base.shape, map, askedEdges(map, edges), result);
                clock.step("left sharp");
                if (!tangent || !local || sharp) {
                    throw StdFail_NotDone("The result is not a valid solid");
                }
                // a result mended is held to its volume too: valid is not
                // the same as right
                if ((loose || mended) && !volumeMovesRight(contourEdges(make), base.shape, result)) {
                    throw StdFail_NotDone("The result is not a valid solid");
                }
                if (approximate) {
                    Runs runs;
                    history(make, base.shape, 0, Maps(result), runs);
                    rough = made(result, runs);
                    continue;
                }
            }
            catch (const Standard_Failure& e) {
                clock.step(e.what());
                if (std::getenv("CAD_FILLET_TIMES") != nullptr) {
                    std::fprintf(stderr, "fillet:   %d contour(s), faulty:", make.NbContours());
                    for (int i = 1; i <= make.NbFaultyContours(); ++i) {
                        // (none, where the contour was dropped as it failed)
                        if (make.FaultyContour(i) < 1 || make.FaultyContour(i) > make.NbContours()) {
                            continue;
                        }
                        std::fprintf(
                            stderr, " %d/%d", make.FaultyContour(i), static_cast<int>(make.StripeStatus(make.FaultyContour(i))));
                    }
                    std::fprintf(stderr, "; corners not closed: %d\n", make.NbFaultyVertices());
                }
                stopIfCancelled(cancel);
                if (first.empty()) {
                    first = e.what();
                }
                continue;
            }
            Runs runs;
            history(make, base.shape, 0, Maps(result), runs);
            Made out = made(result, runs);
            clock.step("named");
            return out;
        }
        return std::nullopt;
    };
    // the contours one after another, held to what a
    // whole build is held to
    auto contours = [&]() -> std::optional<Made> {
        try {
            occ::handle<BRepTools_History> h;
            bool far = false;
            TopoDS_Shape result =
                filletContourByContour(base.shape, map, edges, start_radii, end_radii, cancel, h, far);
            const double limit = looseLimit(start_radii, end_radii);
            if (!anyNewWrapped(base.shape, result)
                && (loosestNew(base.shape, result) <= limit
                    || (tightenLoose(base.shape, result, limit)
                        && BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid()))) {
                Runs runs;
                historyOf(h, base.shape, 0, Maps(result), runs);
                clock.step("contours: built");
                if (!far) {
                    return made(result, runs);
                }
                if (!ranOn) {
                    ranOn = made(result, runs);
                }
            }
        }
        catch (const Standard_Failure&) {
            stopIfCancelled(cancel);
        }
        clock.step("contours: none");
        return std::nullopt;
    };
    if (std::optional<Made> m = ways()) {
        return std::move(*m);
    }
    if (std::optional<Made> m = contours()) {
        return std::move(*m);
    }
    // OCCT's again at its own tangent angle: a contour
    // that ends at a seam turning by a degree or two runs on across it, as
    // OCCT built it before patch 0020
    const bool matters = tangencyMatters(base.shape, askedEdges(map, edges));
    clock.step(matters ? "tangency matters" : "tangency does not matter");
    if (matters) {
        const TangentAngleFor stock(OCCT_TANGENT_ANGLE);
        if (std::optional<Made> m = ways()) {
            return std::move(*m);
        }
        if (std::optional<Made> m = contours()) {
            return std::move(*m);
        }
    }
    // the app's own, where OCCT's builds nothing sound
    if (own == 0 && !ownTried) {
        try {
            bool far = false;
            Made out = ownFillet(base, map, edges, start_radii, end_radii, cancel, false, far);
            clock.step("own blend: built");
            if (!far) {
                return out;
            }
            if (!ranOn) {
                ranOn = std::move(out);
            }
        }
        catch (const Standard_Failure& e) {
            clock.step("own blend: none");
            stopIfCancelled(cancel);
            ownFilletSaid(e);
        }
    }
    if (rough) {
        return std::move(*rough);
    }
    if (ranOn) {
        return std::move(*ranOn);
    }
    // and last the own blend's further tries (`blend_edges`), which would
    // otherwise come before what is built above
    if (own >= 0) {
        try {
            bool far = false;
            Made out = ownFillet(base, map, edges, start_radii, end_radii, cancel, true, far);
            clock.step("own blend, further: built");
            return out;
        }
        catch (const Standard_Failure& e) {
            clock.step("own blend, further: none");
            stopIfCancelled(cancel);
            ownFilletSaid(e);
        }
    }
    throw StdFail_NotDone(first.empty() ? "BRep_API: command not done" : first.c_str());
}

// What OCCT's fillet says of one build with its own settings (the first of
// FILLET_WAYS), for the fillet matrix: the contours it made
// of the edges, those it could not walk and why, the corners it could not
// close, and whether what it built passes the checker. ChFi3d_Builder::Compute
// walks each contour (a stripe), then closes each corner, then puts the faces
// together: the first that fails says where it stopped. Never a result, and
// nothing repaired: what fillet_edges makes of the same edges is its own.
FilletReport fillet_report(
    const Shape& given,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii
)
{
    const Shape base = untouched(given);
    FilletReport report;
    report.stage = 5;
    report.partial = false;
    if (base.shape.IsNull() || edges.empty() || edges.size() != start_radii.size()
        || edges.size() != end_radii.size()) {
        report.message = "nothing to round";
        return report;
    }
    ShapeMap map;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, map);
    BRepFilletAPI_MakeFillet make(base.shape);
    try {
        for (size_t i = 0; i < edges.size(); ++i) {
            const int index = static_cast<int>(edges[i]);
            if (index < 1 || index > map.Extent()) {
                report.message = "Invalid edge link";
                return report;
            }
            make.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(index)));
        }
    }
    catch (const Standard_Failure& e) {
        report.message = e.what();
        return report;
    }
    bool threw = false;
    try {
        make.Build();
    }
    catch (const Standard_Failure& e) {
        threw = true;
        report.message = e.what();
    }
    for (int ic = 1; ic <= make.NbContours(); ++ic) {
        report.contours.push_back(static_cast<uint32_t>(make.NbEdges(ic)));
        for (int j = 1; j <= make.NbEdges(ic); ++j) {
            report.contours.push_back(static_cast<uint32_t>(map.FindIndex(make.Edge(ic, j))));
        }
    }
    for (int i = 1; i <= make.NbFaultyContours(); ++i) {
        const int ic = make.FaultyContour(i);
        // (none, where the contour was dropped as it failed: OCCT follows a
        // null one if asked how it went)
        if (ic < 1 || ic > make.NbContours()) {
            continue;
        }
        report.faulty.push_back(static_cast<uint32_t>(ic));
        report.faulty.push_back(static_cast<uint32_t>(make.StripeStatus(ic)));
    }
    for (int i = 1; i <= make.NbFaultyVertices(); ++i) {
        const gp_Pnt p = BRep_Tool::Pnt(make.FaultyVertex(i));
        report.vertices.push_back(p.X());
        report.vertices.push_back(p.Y());
        report.vertices.push_back(p.Z());
    }
    report.partial = make.HasResult();
    if (!threw && make.IsDone() && !make.Shape().IsNull()) {
        report.stage =
            BRepCheck_Analyzer(make.Shape(), Standard_True, Standard_True).IsValid() ? 0 : 4;
    } else if (make.NbFaultyContours() > 0) {
        report.stage = 1;
    } else if (make.NbFaultyVertices() > 0) {
        report.stage = 2;
    } else {
        report.stage = 3;
    }
    return report;
}

// The faces of `shape` (1-based) whose curves run further round a periodic
// surface than the surface goes round: wider in a periodic direction than its
// period, by more than a hundredth of it. OCCT's fillet can
// leave an end curve running the long way round its cylinder or torus, the
// wire closing only modulo the period: its checker passes such a face, whose
// area, volume and mesh are then wrong.
rust::Vec<uint32_t> wrapped_faces(const Shape& shape)
{
    rust::Vec<uint32_t> out;
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    for (int i = 1; i <= faces.Extent(); ++i) {
        const TopoDS_Face& f = TopoDS::Face(faces(i));
        TopLoc_Location at;
        const occ::handle<Geom_Surface> s = BRep_Tool::Surface(f, at);
        if (s.IsNull() || (!s->IsUPeriodic() && !s->IsVPeriodic())) {
            continue;
        }
        double u0, u1, v0, v1;
        BRepTools::UVBounds(f, u0, u1, v0, v1);
        const bool wide_u = s->IsUPeriodic() && u1 - u0 > s->UPeriod() * 1.01;
        const bool wide_v = s->IsVPeriodic() && v1 - v0 > s->VPeriod() * 1.01;
        if (wide_u || wide_v) {
            out.push_back(static_cast<uint32_t>(i));
        }
    }
    return out;
}

// Each edge of `result` that `base` does not have, looser than `limit`: its
// index (1-based), its tolerance, and how far its curves really stray
// (`edgeStray`), as runs of three (for looking inside).
rust::Vec<double> loose_edges(const Shape& base, const Shape& result, double limit)
{
    rust::Vec<double> out;
    ShapeMap baseEdges;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, baseEdges);
    ShapeMap edges;
    TopExp::MapShapes(result.shape, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) {
        const TopoDS_Edge& e = TopoDS::Edge(edges(i));
        if (baseEdges.Contains(e) || BRep_Tool::Tolerance(e) <= limit) {
            continue;
        }
        out.push_back(i);
        out.push_back(BRep_Tool::Tolerance(e));
        out.push_back(edgeStray(e, result.shape));
    }
    return out;
}

// One try of OCCT's fillet with these settings, for finding which build
// best: `params` SetParams' six (none: OCCT's own), `shape`
// 0 rational (OCCT's), 1 quasi-angular, 2 polynomial. Answers [built and
// valid 0 / built, not valid 1 / not built 2, the loosest new edge's
// tolerance, the farthest a new edge's curves really stray, wrapped faces,
// seconds, the support angle in degrees, 1 local / 0 not, the widest gap
// between a new edge's two faces (`facesApart`), the first again after
// `mendFillet`'s repairs].
rust::Vec<double> fillet_try(
    const Shape& given,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii,
    rust::Slice<const double> params,
    uint8_t shape
)
{
    const Shape base = untouched(given);
    rust::Vec<double> out;
    const auto t0 = std::chrono::steady_clock::now();
    ShapeMap map;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, map);
    BRepFilletAPI_MakeFillet make(
        base.shape,
        shape == 1 ? ChFi3d_QuasiAngular : shape == 2 ? ChFi3d_Polynomial : ChFi3d_Rational);
    if (params.size() == 6) {
        make.SetParams(params[0], params[1], params[2], params[3], params[4], params[5]);
    }
    double stage = 2.0, loosest = 0.0, stray = 0.0, wrapped = 0.0;
    double angle = 0.0, local = 1.0, gap = 0.0, mended = 2.0;
    try {
        for (size_t i = 0; i < edges.size(); ++i) {
            make.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(static_cast<int>(edges[i]))));
        }
        make.Build();
        if (make.IsDone() && !make.Shape().IsNull()) {
            const TopoDS_Shape result = make.Shape();
            stage = BRepCheck_Analyzer(result, Standard_True, Standard_True).IsValid() ? 0.0 : 1.0;
            mended = stage;
            if (stage == 1.0 && mendFillet(base.shape, result)) {
                mended = 0.0;
            }
            loosest = loosestNew(base.shape, result);
            ShapeMap baseEdges;
            TopExp::MapShapes(base.shape, TopAbs_EDGE, baseEdges);
            for (TopExp_Explorer x(result, TopAbs_EDGE); x.More(); x.Next()) {
                if (!baseEdges.Contains(x.Current())) {
                    stray = std::max(stray, edgeStray(TopoDS::Edge(x.Current()), result));
                    gap = std::max(gap, facesApart(TopoDS::Edge(x.Current()), result));
                }
            }
            for (TopExp_Explorer x(result, TopAbs_FACE); x.More(); x.Next()) {
                if (isWrapped(TopoDS::Face(x.Current()))) {
                    wrapped += 1.0;
                }
            }
            angle = supportAngle(make, base.shape, result) * 180.0 / M_PI;
            NCollection_List<TopoDS_Shape> arguments;
            arguments.Append(base.shape);
            const occ::handle<BRepTools_History> h = new BRepTools_History(arguments, make);
            local = localTo(base.shape, result, contourEdges(make), widestOf(start_radii, end_radii), 0.0, h) ? 1.0
                : runsOnRight(base.shape, result, contourEdges(make), start_radii, end_radii, h)              ? 2.0
                                                                                                              : 0.0;
        }
    }
    catch (const Standard_Failure&) {
        stage = 2.0;
    }
    out.push_back(stage);
    out.push_back(loosest);
    out.push_back(stray);
    out.push_back(wrapped);
    out.push_back(std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count());
    out.push_back(angle);
    out.push_back(local);
    out.push_back(gap);
    out.push_back(mended);
    return out;
}

// OCCT's fillet alone, its own settings, nothing checked or mended: for looking
// at what it makes. Throws as it throws.
std::unique_ptr<Shape> fillet_occt(
    const Shape& given,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii
)
{
    const Shape base = untouched(given);
    ShapeMap map;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, map);
    BRepFilletAPI_MakeFillet make(base.shape);
    for (size_t i = 0; i < edges.size(); ++i) {
        make.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(static_cast<int>(edges[i]))));
    }
    make.Build();
    if (!make.IsDone()) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    return std::make_unique<Shape>(Shape{make.Shape()});
}

// The faces of what OCCT's fillet alone builds (as `fillet_occt`, built again:
// the same faces in the same order) that it says its edges and vertices made,
// 1-based: what the fillet made of a result it refused, for looking at it.
rust::Vec<uint32_t> fillet_occt_made(
    const Shape& given,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> start_radii,
    rust::Slice<const double> end_radii
)
{
    const Shape base = untouched(given);
    ShapeMap map;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, map);
    BRepFilletAPI_MakeFillet make(base.shape);
    for (size_t i = 0; i < edges.size(); ++i) {
        make.Add(start_radii[i], end_radii[i], TopoDS::Edge(map(static_cast<int>(edges[i]))));
    }
    make.Build();
    if (!make.IsDone()) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    ShapeMap faces;
    TopExp::MapShapes(make.Shape(), TopAbs_FACE, faces);
    rust::Vec<uint32_t> out;
    auto take = [&](TopAbs_ShapeEnum kind) {
        ShapeMap from;
        TopExp::MapShapes(base.shape, kind, from);
        for (int i = 1; i <= from.Extent(); ++i) {
            for (const TopoDS_Shape& g : make.Generated(from(i))) {
                const int at = g.ShapeType() == TopAbs_FACE ? faces.FindIndex(g) : 0;
                if (at > 0 && std::find(out.begin(), out.end(), static_cast<uint32_t>(at)) == out.end()) {
                    out.push_back(static_cast<uint32_t>(at));
                }
            }
        }
    };
    take(TopAbs_EDGE);
    take(TopAbs_VERTEX);
    return out;
}

// The repairs fillet_edges makes, made on `result` in place (its faces
// `base` does not have): 1 the turned pcurves (2b10), 2 the wrapped faces;
// whether it changed anything.
bool fillet_mend(const Shape& base, const Shape& result, uint8_t which)
{
    if (which == 1) {
        return repairTurnedPcurves(base.shape, result.shape);
    }
    return false;
}

// Face `face` (1-based) of `shape` in its surface's parameters, for looking at
// a fillet's faces: its bounds, the surface's periods, and each
// edge of each wire in order with its curve on the face's ends.
rust::String face_uv_dump(const Shape& shape, uint32_t face)
{
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    if (face < 1 || static_cast<int>(face) > faces.Extent()) {
        return rust::String("no such face");
    }
    const TopoDS_Face& f = TopoDS::Face(faces(static_cast<int>(face)));
    std::ostringstream out;
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    const occ::handle<Geom_Surface> s = BRep_Tool::Surface(f);
    out << "bounds u [" << u0 << ", " << u1 << "] v [" << v0 << ", " << v1 << "]";
    if (s->IsUPeriodic()) {
        out << " u period " << s->UPeriod();
    }
    if (s->IsVPeriodic()) {
        out << " v period " << s->VPeriod();
    }
    out << (f.Orientation() == TopAbs_REVERSED ? " reversed" : "") << "\n";
    for (TopExp_Explorer w(f, TopAbs_WIRE); w.More(); w.Next()) {
        out << "  wire\n";
        for (BRepTools_WireExplorer x(TopoDS::Wire(w.Current()), f); x.More(); x.Next()) {
            const TopoDS_Edge& e = x.Current();
            double a, b;
            const occ::handle<Geom2d_Curve> c = BRep_Tool::CurveOnSurface(e, f, a, b);
            if (c.IsNull()) {
                out << "    (no pcurve)\n";
                continue;
            }
            gp_Pnt2d p = c->Value(e.Orientation() == TopAbs_REVERSED ? b : a);
            gp_Pnt2d q = c->Value(e.Orientation() == TopAbs_REVERSED ? a : b);
            Bnd_Box2d box;
            BndLib_Add2dCurve::Add(c, a, b, 0.0, box);
            double bx0 = 0, by0 = 0, bx1 = 0, by1 = 0;
            if (!box.IsVoid()) {
                box.Get(bx0, by0, bx1, by1);
            }
            BRepAdaptor_Curve curve(e);
            const double length = GCPnts_AbscissaPoint::Length(curve);
            out << "    (" << p.X() << ", " << p.Y() << ") -> (" << q.X() << ", " << q.Y() << ")"
                << (BRep_Tool::IsClosed(e, f) ? " seam" : "") << " 2d " << c->DynamicType()->Name()
                << " [" << a << ", " << b << "] box u [" << bx0 << ", " << bx1 << "] v [" << by0
                << ", " << by1 << "] 3d " << curve.GetType() << " length " << length << " tol "
                << BRep_Tool::Tolerance(e) << "\n";
        }
    }
    return rust::String(out.str());
}

Made chamfer_edges(
    const Shape& given,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const uint32_t> faces,
    rust::Slice<const double> first,
    rust::Slice<const double> second,
    bool angle,
    const CancelFlag& cancel
)
{
    const Shape base = untouched(given);
    // each face's classifier and sample count made once for every way tried
    // (patches 0045, 0046)
    const BRepTopAdaptor_KeptFaces kept;
    stopIfCancelled(cancel);
    if (base.shape.IsNull()) {
        throw Standard_Failure("No object linked");
    }
    if (edges.size() != faces.size() || edges.size() != first.size() || edges.size() != second.size()) {
        throw Standard_Failure("cad-occt: an edge without its sizes");
    }
    if (edges.empty()) {
        throw Standard_Failure("Null input shape");
    }
    ShapeMap edgeMap, faceMap;
    TopExp::MapShapes(base.shape, TopAbs_EDGE, edgeMap);
    TopExp::MapShapes(base.shape, TopAbs_FACE, faceMap);
    AncestorMap edgeFaces;
    TopExp::MapShapesAndAncestors(base.shape, TopAbs_EDGE, TopAbs_FACE, edgeFaces);
    // each edge and the face its first distance is on
    std::vector<std::pair<TopoDS_Edge, TopoDS_Face>> asked;
    for (size_t i = 0; i < edges.size(); ++i) {
        const int index = static_cast<int>(edges[i]);
        if (index < 1 || index > edgeMap.Extent()) {
            throw Standard_Failure("Invalid edge link");
        }
        const TopoDS_Edge& edge = TopoDS::Edge(edgeMap(index));
        if (BRep_Tool::Degenerated(edge)) {
            throw Standard_Failure("chamfer edge is degenerated");
        }
        // the face the first distance is on: the one asked, else the
        // edge's first face, as Part::Chamfer takes it
        TopoDS_Face face;
        if (faces[i] > 0) {
            if (static_cast<int>(faces[i]) > faceMap.Extent()) {
                throw Standard_Failure("cad-occt: no such face");
            }
            face = TopoDS::Face(faceMap(static_cast<int>(faces[i])));
        }
        else {
            const int k = edgeFaces.FindIndex(edge);
            if (k <= 0 || edgeFaces(k).IsEmpty()) {
                throw Standard_Failure("chamfer edge has no adjacent face");
            }
            face = TopoDS::Face(edgeFaces(k).First());
        }
        asked.emplace_back(edge, face);
    }
    auto build = [&]() -> Made {
        BRepFilletAPI_MakeChamfer make(base.shape);
        for (size_t i = 0; i < asked.size(); ++i) {
            if (angle) {
                make.AddDA(first[i], second[i], asked[i].first, asked[i].second);
            }
            else {
                make.Add(first[i], second[i], asked[i].first, asked[i].second);
            }
        }
        occ::handle<Progress> progress = new Progress(cancel);
        make.Build(progress->Start());
        stopIfCancelled(cancel);
        if (!make.IsDone()) {
            throw StdFail_NotDone("BRep_API: command not done");
        }
        const TopoDS_Shape result = make.Shape();
        if (result.IsNull()) {
            throw Standard_Failure("Resulting shape is null");
        }
        refuseIfBroken(base.shape, result);
        Runs runs;
        history(make, base.shape, 0, Maps(result), runs);
        return made(result, runs);
    };
    try {
        return build();
    }
    catch (const Standard_Failure&) {
        stopIfCancelled(cancel);
        // again at OCCT's own tangent angle, as a fillet is,
        // where that angle can change it: what fails is said as the first try
        // failed
        std::vector<TopoDS_Edge> along;
        for (const auto& pair : asked) {
            along.push_back(pair.first);
        }
        if (tangencyMatters(base.shape, along)) {
            try {
                const TangentAngleFor stock(OCCT_TANGENT_ANGLE);
                return build();
            }
            catch (const Standard_Failure&) {
                stopIfCancelled(cancel);
            }
        }
        throw;
    }
}

Made revolve_shape(
    const Shape& profile,
    std::array<double, 3> point,
    std::array<double, 3> direction,
    double angle,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (profile.shape.IsNull()) {
        throw Standard_Failure("Cannot revolve null shape");
    }
    if (profile.shape.Infinite()) {
        throw Standard_Failure("Cannot revolve infinite shape");
    }
    for (const double x : {point[0], point[1], point[2], direction[0], direction[1], direction[2], angle}) {
        if (!std::isfinite(x)) {
            throw Standard_Failure("cad-occt: a revolution that is not a number");
        }
    }
    const gp_Vec d(direction[0], direction[1], direction[2]);
    if (d.Magnitude() < Precision::Confusion()) {
        throw Standard_Failure("cad-occt: an axis of no direction");
    }
    const gp_Ax1 axis(pnt(point), gp_Dir(d));
    BRepPrimAPI_MakeRevol make(profile.shape, axis, angle, Standard_False);
    if (!make.IsDone()) {
        throw StdFail_NotDone("BRep_API: command not done");
    }
    const TopoDS_Shape result = make.Shape();
    if (result.IsNull()) {
        throw Standard_Failure("Resulting shape is null");
    }
    Runs runs;
    const Maps res(result);
    history(make, profile.shape, 0, res, runs);
    // the start and end copies of the profile's elements (one and the
    // same when it turns all the way round)
    const Maps in(profile.shape);
    for (int k = 0; k < 3; ++k) {
        for (int i = 1; i <= in.of[k].Extent(); ++i) {
            const TopoDS_Shape& s = in.of[k](i);
            runs.to(res, 0, k, i, First, make.FirstShape(s));
            runs.to(res, 0, k, i, Last, make.LastShape(s));
        }
    }
    // A whole turn: OCCT reports nothing generated by an edge square to
    // the axis, though its sweep made the disc or ring it turns into
    // (a partial turn reports it). Asked of the sweep itself, the face is
    // generated by its edge either way, so its id does not hang on
    // whether the turn closes. Shape() builds nothing
    // here: the whole sweep is built.
    auto& sweep = const_cast<BRepSweep_Revol&>(make.Revol());
    for (int i = 1; i <= in.of[1].Extent(); ++i) {
        const TopoDS_Shape& e = in.of[1](i);
        if (make.Generated(e).IsEmpty()) {
            runs.to(res, 0, 1, i, Generated, sweep.Shape(e));
        }
    }
    stopIfCancelled(cancel);
    return made(result, runs);
}

Made split_keep(
    const Shape& shape,
    const Shape& tools,
    rust::Slice<const double> keep_points,
    const CancelFlag& cancel
)
{
    stopIfCancelled(cancel);
    if (shape.shape.IsNull()) {
        throw Standard_Failure("Input shape is null.");
    }
    const std::vector<TopoDS_Shape> args {shape.shape};
    const std::vector<TopoDS_Shape> tls = childrenOf(tools.shape);
    if (tls.empty()) {
        throw Standard_Failure("cad-occt: nothing to split by");
    }
    // BOPTools.SplitAPI.slice's "Split" mode: the general fuse's splitter
    const double fuzzy = autoFuzzy(args, tls);
    std::vector<TopoDS_Shape> all = args;
    all.insert(all.end(), tls.begin(), tls.end());
    occ::handle<Progress> meeting = new Progress(cancel);
    const std::unique_ptr<BRepAlgoAPI_Splitter> splitting =
        over_skins<BRepAlgoAPI_Splitter>(all, fuzzy, worthThreads(args, tls), false, meeting->Start());
    stopIfCancelled(cancel);
    BRepAlgoAPI_Splitter& split = *splitting;
    split.SetArguments(listOf(args));
    split.SetTools(listOf(tls));
    split.SetRunParallel(worthThreads(args, tls));
    split.SetNonDestructive(Standard_True);
    split.SetFuzzyValue(fuzzy);
    occ::handle<Progress> progress = new Progress(cancel);
    split.Build(progress->Start());
    stopIfCancelled(cancel);
    if (!split.IsDone()) {
        throw Standard_Failure("It could not be cut back to where it ends");
    }
    // the pieces holding a point (solids; faces for a surface)
    const bool solids = TopExp_Explorer(shape.shape, TopAbs_SOLID).More();
    std::vector<TopoDS_Shape> kept;
    const size_t n = keep_points.size() / 3;
    for (TopExp_Explorer x(split.Shape(), solids ? TopAbs_SOLID : TopAbs_FACE); x.More(); x.Next()) {
        for (size_t i = 0; i < n; ++i) {
            const gp_Pnt p(keep_points[3 * i], keep_points[3 * i + 1], keep_points[3 * i + 2]);
            bool in = false;
            if (solids) {
                BRepClass3d_SolidClassifier classify(x.Current(), p, Precision::Confusion());
                in = classify.State() == TopAbs_IN;
            }
            else {
                BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), x.Current());
                in = d.IsDone() && d.Value() < 1e-6;
            }
            if (in) {
                kept.push_back(x.Current());
                break;
            }
        }
    }
    if (kept.empty()) {
        throw Standard_Failure("cad-occt: no piece holds the profile");
    }
    const TopoDS_Shape result = oneOrCompound(kept);
    const Maps res(result);
    Runs runs;
    history(split, shape.shape, 0, res, runs);
    uint32_t input = 1;
    for (const TopoDS_Shape& s : tls) {
        history(split, s, input++, res, runs);
    }
    return made(result, runs);
}

Made offset_2d(const Shape& shape, double distance, bool intersection, bool fill)
{
    // makeElementOffset2D, for what a thin wall needs: a planar face's (or
    // faces') wires offset together and made faces again on their plane;
    // an open wire offset to one side and, with `fill`, closed to it by
    // its two ends into a face
    if (shape.shape.IsNull()) {
        throw Standard_Failure("makeOffset2D: input shape is null!");
    }
    if (!std::isfinite(distance)) {
        throw Standard_Failure("cad-occt: an offset that is not a number");
    }
    const GeomAbs_JoinType join = intersection ? GeomAbs_Intersection : GeomAbs_Arc;
    std::vector<TopoDS_Wire> wires;
    bool haveFaces = false;
    bool haveWires = false;
    for (const TopoDS_Shape& s : childrenOf(shape.shape)) {
        switch (s.ShapeType()) {
            case TopAbs_FACE:
                for (TopExp_Explorer x(s, TopAbs_WIRE); x.More(); x.Next()) {
                    wires.push_back(TopoDS::Wire(x.Current()));
                }
                haveFaces = true;
                break;
            case TopAbs_WIRE:
                wires.push_back(TopoDS::Wire(s));
                haveWires = true;
                break;
            case TopAbs_EDGE:
                wires.push_back(BRepBuilderAPI_MakeWire(TopoDS::Edge(s)).Wire());
                haveWires = true;
                break;
            default:
                throw Standard_Failure(
                    "makeOffset2D: input shape is not an edge, wire or face or compound of those."
                );
        }
    }
    if (haveWires && haveFaces) {
        throw Standard_Failure("makeOffset2D: collective offset of a mix of wires and faces is not supported");
    }
    if (wires.empty()) {
        throw Standard_Failure("makeOffset2D: input shape is null!");
    }
    const bool open = haveWires && fill;
    if (std::abs(distance) <= Precision::Confusion()) {
        throw Standard_Failure("makeOffset2D: offset distance is zero. Can't fill offset.");
    }
    std::unique_ptr<BRepOffsetAPI_MakeOffset> made2D;
    std::vector<TopoDS_Wire> offsetWires;
    auto run = [&](double by) {
        made2D = std::make_unique<BRepOffsetAPI_MakeOffset>();
        made2D->Init(join, open);
        for (const TopoDS_Wire& w : wires) {
            made2D->AddWire(w);
        }
        made2D->Perform(by);
        if (!made2D->IsDone() || made2D->Shape().IsNull()) {
            throw Standard_Failure("makeOffset2D: result of offsetting is null!");
        }
        offsetWires.clear();
        for (TopExp_Explorer x(made2D->Shape(), TopAbs_WIRE); x.More(); x.Next()) {
            offsetWires.push_back(TopoDS::Wire(x.Current()));
        }
        if (offsetWires.empty()) {
            throw Standard_Failure("makeOffset2D: offset result has no wires.");
        }
    };
    if (!haveFaces) {
        run(distance);
    }
    else {
        // OCCT offsets a lone circle by which way its own plane faces, so on
        // a plane that faces the other way outward came out inward, and a
        // thin wall there was nothing. A face grown has more area and one
        // shrunk less: where it has not, the other way is the one asked for.
        auto areaOf = [](const TopoDS_Shape& s) {
            GProp_GProps g;
            BRepGProp::SurfaceProperties(s, g);
            return std::abs(g.Mass());
        };
        const double before = areaOf(shape.shape);
        auto right = [&]() {
            TopoDS_Compound all;
            BRep_Builder builder;
            builder.MakeCompound(all);
            for (const TopoDS_Wire& w : offsetWires) {
                builder.Add(all, w);
            }
            Shape in;
            in.shape = all;
            return (areaOf(make_faces(in).shape->shape) - before) * distance > 0;
        };
        bool turn = false;
        try {
            run(distance);
            turn = !right();
        }
        catch (const Standard_Failure&) {
            // the wrong way may be further in than the face is wide
            run(-distance);
            if (!right()) {
                throw;
            }
        }
        if (turn) {
            run(-distance);
            if (!right()) {
                run(distance);
            }
        }
    }
    BRepOffsetAPI_MakeOffset& offset = *made2D;
    Runs runs;
    // faces of `all`'s closed wires (the Bull's-eye maker, on a copy), and
    // where each of `all`'s edges went in them
    ShapeMap allEdges;
    std::vector<int> into;  // `all`'s edge i + 1 is the result's edge into[i]
    auto facesOf = [&](const TopoDS_Shape& all) {
        Shape in;
        in.shape = all;
        OpOutput faces = make_faces(in);
        TopExp::MapShapes(all, TopAbs_EDGE, allEdges);
        into.assign(allEdges.Extent(), 0);
        for (const Link& l : faces.links) {
            if (l.from_kind == 1 && l.to_kind == 1 && l.relation == Modified && l.from >= 1
                && static_cast<int>(l.from) <= allEdges.Extent()) {
                into[l.from - 1] = static_cast<int>(l.to);
            }
        }
        return faces.shape->shape;
    };
    auto compoundOf = [](const std::vector<TopoDS_Wire>& ws) {
        TopoDS_Compound all;
        BRep_Builder builder;
        builder.MakeCompound(all);
        for (const TopoDS_Wire& w : ws) {
            builder.Add(all, w);
        }
        return all;
    };
    TopoDS_Shape result;
    if (haveFaces) {
        // the offset wires made faces on the plane (holes nested)
        result = facesOf(compoundOf(offsetWires));
    }
    else if (!fill) {
        result = offsetWires.size() == 1 ? TopoDS_Shape(offsetWires.front())
                                         : TopoDS_Shape(compoundOf(offsetWires));
        TopExp::MapShapes(result, TopAbs_EDGE, allEdges);
        into.resize(allEdges.Extent());
        for (int i = 1; i <= allEdges.Extent(); ++i) {
            into[i - 1] = i;
        }
    }
    else {
        if (wires.size() != 1 || offsetWires.size() != 1) {
            throw Standard_Failure(
                "makeOffset2D: collective offset with filling of multiple wires is not supported yet."
            );
        }
        if (BRep_Tool::IsClosed(wires.front())) {
            // a closed wire and its offset: the ring between them
            result = facesOf(compoundOf({wires.front(), offsetWires.front()}));
        }
        else {
            TopoDS_Wire w1 = wires.front();
            TopoDS_Wire w2 = offsetWires.front();
            auto ends = [](const TopoDS_Wire& w, TopoDS_Vertex& a, TopoDS_Vertex& b) {
                BRepTools_WireExplorer xp(w);
                a = xp.CurrentVertex();
                for (; xp.More(); xp.Next()) {
                }
                b = xp.CurrentVertex();
            };
            TopoDS_Vertex v1, v2, v3, v4;
            ends(w1, v1, v2);
            ends(w2, v3, v4);
            if (v1.IsNull() || v2.IsNull() || v3.IsNull() || v4.IsNull()) {
                throw Standard_Failure("makeOffset2D: an open wire without its ends");
            }
            const double d = std::abs(distance);
            auto at = [](const TopoDS_Vertex& a, const TopoDS_Vertex& b) {
                return BRep_Tool::Pnt(a).Distance(BRep_Tool::Pnt(b));
            };
            if (std::abs(at(v2, v3) - d) <= BRep_Tool::Tolerance(v2) + BRep_Tool::Tolerance(v3)) {
                w2.Reverse();
                std::swap(v3, v4);
                v3.Reverse();
                v4.Reverse();
            }
            else if (std::abs(at(v2, v4) - d) > BRep_Tool::Tolerance(v2) + BRep_Tool::Tolerance(v4)) {
                throw Standard_Failure("makeOffset2D: fill offset: failed to establish open vertex relationship.");
            }
            BRepBuilderAPI_MakeWire make;
            for (BRepTools_WireExplorer it(w1); it.More(); it.Next()) {
                make.Add(it.Current());
            }
            make.Add(BRepBuilderAPI_MakeEdge(v2, v4).Edge());
            w2.Reverse();
            for (BRepTools_WireExplorer it(w2); it.More(); it.Next()) {
                make.Add(it.Current());
            }
            make.Add(BRepBuilderAPI_MakeEdge(v3, v1).Edge());
            if (!make.IsDone()) {
                throw Standard_Failure("makeOffset2D: the band does not close");
            }
            result = facesOf(make.Wire());
        }
    }
    // the profile's own edges where they are kept; the offset curves,
    // each generated by the profile's curve it parallels
    const Maps in(shape.shape);
    auto there = [&](const TopoDS_Shape& e) {
        const int j = allEdges.FindIndex(e);
        return j > 0 ? into[j - 1] : 0;
    };
    for (int i = 1; i <= in.of[1].Extent(); ++i) {
        const TopoDS_Shape& e = in.of[1](i);
        if (const int j = there(e)) {
            runs.link(0, 1, i, Modified, 1, j);
        }
        for (const TopoDS_Shape& x : offset.Generated(e)) {
            for (TopExp_Explorer y(x, TopAbs_EDGE); y.More(); y.Next()) {
                if (const int j = there(y.Current())) {
                    runs.link(0, 1, i, Generated, 1, j);
                }
            }
        }
    }
    return made(result, runs);
}

Made join_wires(const Shape& edges)
{
    // SketchObject::buildShape's makeElementWires: each edge in the
    // sketch's order, joined end to end into as few wires as it makes
    std::vector<std::pair<int, TopoDS_Edge>> all;
    int n = 0;
    for (const TopoDS_Shape& s : childrenOf(edges.shape)) {
        ++n;
        if (s.ShapeType() != TopAbs_EDGE) {
            throw Standard_Failure("cad-occt: a sketch's curve that is no edge");
        }
        all.emplace_back(n, TopoDS::Edge(s));
    }
    const JoinedEdges joined = joinEdges(all);
    std::vector<TopoDS_Shape> wires;
    for (const TopoDS_Wire& w : joined.wires) {
        wires.push_back(fixedWire(w));
    }
    Runs runs;
    if (wires.empty()) {
        return made(TopoDS_Shape(), runs);
    }
    const TopoDS_Shape result = oneOrCompound(wires);
    // each edge of the result found among the placed ones by a map, not a
    // search of them all
    NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> from;
    for (const auto& [edge, number] : joined.placed) {
        if (!from.IsBound(edge)) {
            from.Bind(edge, number);
        }
    }
    ShapeMap out;
    TopExp::MapShapes(result, TopAbs_EDGE, out);
    for (int j = 1; j <= out.Extent(); ++j) {
        if (const int* number = from.Seek(out(j))) {
            runs.link(0, 1, *number, Modified, 1, j);
        }
    }
    return made(result, runs);
}

bool check_valid(const Shape& shape, bool parallel)
{
    if (shape.shape.IsNull()) {
        return false;
    }
    BRepCheck_Analyzer check(shape.shape, Standard_True, parallel);
    return check.IsValid();
}

std::array<double, 2> shape_weighed_roughly(const Shape& shape)
{
    std::vector<TopoDS_Shape> solids;
    for (TopExp_Explorer x(shape.shape, TopAbs_SOLID); x.More(); x.Next()) {
        solids.push_back(x.Current());
    }
    if (solids.empty()) {
        return {0.0, 0.0};
    }
    Bnd_Box box;
    BRepBndLib::AddClose(shape.shape, box);
    const gp_XYZ about
        = box.IsVoid() ? gp_XYZ() : (box.CornerMin().XYZ() + box.CornerMax().XYZ()) * 0.5;
    std::vector<std::exception_ptr> failed;
    double total = 0.0, doubt = 0.0;
    for (const Weight& w : Weigher(about).of(solids, failed)) {
        total += w.volume;
        doubt += w.doubt;
    }
    for (const std::exception_ptr& f : failed) {
        if (f) {
            std::rethrow_exception(f);
        }
    }
    return {total, doubt};
}

std::array<double, 2> shape_weighed(const Shape& shape)
{
    if (shape.shape.IsNull()) {
        return {0.0, 0.0};
    }
    // solid by solid: one inside out is not taken from the rest; and how far
    // each may be off for what its faces leave open (`Weight::doubt`)
    double total = 0.0, doubt = 0.0;
    bool solid = false;
    for (TopExp_Explorer x(shape.shape, TopAbs_SOLID); x.More(); x.Next()) {
        const Weight w = volumeWeight(x.Current());
        total += w.volume;
        doubt += w.doubt;
        solid = true;
    }
    if (!solid) {
        const Weight w = volumeWeight(shape.shape);
        return {w.volume, w.doubt};
    }
    return {total, doubt};
}

std::array<double, 3> solid_closure(const Shape& shape)
{
    std::array<double, 3> worst {0.0, 0.0, 0.0};
    if (shape.shape.IsNull()) {
        return worst;
    }
    for (TopExp_Explorer x(shape.shape, TopAbs_SOLID); x.More(); x.Next()) {
        const Weight w = volumeWeight(x.Current());
        if (w.open * std::max(worst[1], 1e-300) >= worst[0] * w.area) {
            worst = {w.open, w.area, w.volume};
        }
    }
    return worst;
}

double shape_distance(const Shape& a, const Shape& b)
{
    if (a.shape.IsNull() || b.shape.IsNull()) {
        throw Standard_Failure("cad-occt: a distance to nothing");
    }
    // on threads, as `nearest_points`: a feature that adds asks it of every
    // body near it, half a second and more for freeform ones apart, and five
    // times as soon on threads, to the same distance
    BRepExtrema_DistShapeShape d;
    d.SetMultiThread(Standard_True);
    d.LoadS1(a.shape);
    d.LoadS2(b.shape);
    d.Perform();
    if (!d.IsDone()) {
        throw Standard_Failure("cad-occt: the distance could not be measured");
    }
    return d.Value();
}

namespace {

bool solidOf(const TopoDS_Shape& s)
{
    return s.ShapeType() == TopAbs_SOLID || s.ShapeType() == TopAbs_COMPSOLID;
}

// A solid's boundary alone, in a compound of its children (a solid's
// shells, a compsolid's solids): the same faces, edges and vertices, in the
// same order, which BRepExtrema measures between without asking first
// whether either is inside the other (it does that for a solid or a
// compsolid only).
TopoDS_Shape boundaryOf(const TopoDS_Shape& s)
{
    if (!solidOf(s)) {
        return s;
    }
    TopoDS_Compound c;
    BRep_Builder b;
    b.MakeCompound(c);
    for (TopoDS_Iterator it(s); it.More(); it.Next()) {
        b.Add(c, it.Value());
    }
    return c;
}

// Whether a vertex of `other` is inside `solid`, as BRepExtrema's solid
// treatment asks it (each vertex classified at 0.001, IN meaning inside):
// only the vertices within the solid's box are classified, for none outside
// it can be inside, and the first one inside answers.
bool vertexInside(const TopoDS_Shape& solid, const TopoDS_Shape& other)
{
    // BRepExtrema's own tolerance (BRepExtrema_DistShapeShape.cxx,
    // TreatmentFunctor)
    const double tolerance = 0.001;
    Bnd_Box box;
    BRepBndLib::Add(solid, box, /*useTriangulation=*/false);
    if (box.IsVoid()) {
        return false;
    }
    box.Enlarge(tolerance);
    ShapeMap vertices;
    TopExp::MapShapes(other, TopAbs_VERTEX, vertices);
    std::unique_ptr<BRepClass3d_SolidClassifier> classifier;
    // a solid turned inside out holds what is far from it: every vertex is
    // asked then, as BRepExtrema asks them
    int inverted = -1;
    for (int i = 1; i <= vertices.Extent(); ++i) {
        const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(vertices(i)));
        if (!classifier) {
            classifier = std::make_unique<BRepClass3d_SolidClassifier>(solid);
        }
        if (box.IsOut(p)) {
            if (inverted < 0) {
                classifier->PerformInfinitePoint(tolerance);
                inverted = classifier->State() == TopAbs_IN ? 1 : 0;
            }
            if (inverted == 0) {
                continue;
            }
        }
        classifier->Perform(p, tolerance);
        if (classifier->State() == TopAbs_IN) {
            return true;
        }
    }
    return false;
}

}  // namespace

namespace {

// Whether some vertex, edge or face of `a` comes within `tolerance` of one of
// `b`: what `BRepExtrema_DistShapeShape(a, b).Value() < tolerance` answers,
// sooner. That measures the least distance between the two, every pair of
// their elements whose boxes are nearer than the least distance found so far,
// starting from that between their first vertices: between a part and a body
// beside it, millimetres apart, every pair of their faces and edges was
// measured (with a global search on each pair of freeform curves), though
// only whether they are within
// the tolerance was asked (most of a pattern's time where its copies sit near
// other bodies). Here every pair starts from the tolerance
// itself: BRepExtrema_DistanceSS, the same measure of one pair, passes over a
// pair whose boxes are farther apart than it (as the whole measure passes over
// those farther than its least distance), and the first pair within it
// answers. The same pairs, measured the same way, so the same answer: the
// least distance is under the tolerance exactly where one pair's is. A pair
// with an edge is passed over too where the boxes its curve lies in
// (`hullBoxes`) are all farther apart than the tolerance: its measure, of
// points of those curves, could find nothing nearer (where it was most of what
// was left, a global search for each pair of freeform edges side by side).
// The boxes an edge's curve lies in, each tighter than the edge's own box: of
// a B-spline, each span's, the box of the poles that span is made of (a span
// lies inside the convex hull of its poles, weights being positive); of a
// Bezier curve, the box of its poles; placed as the edge is and grown by its
// tolerance. None where its curve is of another kind (its box is all there is).
std::vector<Bnd_Box> hullBoxes(const TopoDS_Edge& edge)
{
    std::vector<Bnd_Box> out;
    TopLoc_Location loc;
    double first = 0.0, last = 0.0;
    occ::handle<Geom_Curve> curve = BRep_Tool::Curve(edge, loc, first, last);
    while (!curve.IsNull()) {
        const occ::handle<Geom_TrimmedCurve> trimmed = occ::down_cast<Geom_TrimmedCurve>(curve);
        if (trimmed.IsNull()) {
            break;
        }
        curve = trimmed->BasisCurve();
    }
    if (curve.IsNull()) {
        return out;
    }
    const gp_Trsf place = loc.Transformation();
    const double grow = BRep_Tool::Tolerance(edge);
    const auto boxOf = [&](const NCollection_Array1<gp_Pnt>& poles, int from, int to) {
        Bnd_Box box;
        for (int i = from; i <= to; ++i) {
            box.Add(poles(i).Transformed(place));
        }
        box.Enlarge(grow);
        return box;
    };
    if (const occ::handle<Geom_BezierCurve> bezier = occ::down_cast<Geom_BezierCurve>(curve);
        !bezier.IsNull()) {
        const NCollection_Array1<gp_Pnt>& poles = bezier->Poles();
        out.push_back(boxOf(poles, poles.Lower(), poles.Upper()));
        return out;
    }
    const occ::handle<Geom_BSplineCurve> spline = occ::down_cast<Geom_BSplineCurve>(curve);
    if (spline.IsNull()) {
        return out;
    }
    const NCollection_Array1<gp_Pnt>& poles = spline->Poles();
    // a periodic one's poles wrap round: all of them, its curve's hull
    if (spline->IsPeriodic()) {
        out.push_back(boxOf(poles, poles.Lower(), poles.Upper()));
        return out;
    }
    // span j (between flat knots j and j + 1, counted from 1) is made of
    // poles j - degree to j; those the edge's range reaches, ends included
    const NCollection_Array1<double>& flat = spline->KnotSequence();
    const int degree = spline->Degree();
    const int count = poles.Length();
    const double eps = Precision::PConfusion();
    if (first < flat(flat.Lower()) - eps || last > flat(flat.Upper()) + eps) {
        return out;
    }
    for (int j = degree + 1; j <= count; ++j) {
        const double from = flat(flat.Lower() + j - 1);
        const double to = flat(flat.Lower() + j);
        if (!(to > from) || to < first - eps || from > last + eps) {
            continue;
        }
        out.push_back(boxOf(poles, poles.Lower() + j - degree - 1, poles.Lower() + j - 1));
    }
    return out;
}

bool boundariesWithin(const TopoDS_Shape& a, const TopoDS_Shape& b, double tolerance)
{
    // BRepExtrema's decomposition and boxes (BRepExtrema_DistShapeShape.cxx,
    // Decomposition, BoxCalculation)
    struct Elements {
        ShapeMap map[3];
        std::vector<Bnd_Box> box[3];
        Bnd_Box whole;
        // each edge's tighter boxes (`hullBoxes`), empty where it has none
        std::vector<std::vector<Bnd_Box>> hull;
        // the elements whose boxes are within the tolerance of the other's
        // whole box: no other can be within it of anything of the other
        std::vector<int> near[3];
    };
    const auto elements = [](const TopoDS_Shape& s) {
        Elements e;
        const TopAbs_ShapeEnum kinds[3] = {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_FACE};
        for (int k = 0; k < 3; ++k) {
            TopExp::MapShapes(s, kinds[k], e.map[k]);
            e.box[k].resize(static_cast<size_t>(e.map[k].Extent()));
            for (int i = 1; i <= e.map[k].Extent(); ++i) {
                Bnd_Box& box = e.box[k][static_cast<size_t>(i - 1)];
                BRepBndLib::Add(e.map[k](i), box);
                e.whole.Add(box);
            }
        }
        e.hull.resize(e.box[1].size());
        for (int i = 1; i <= e.map[1].Extent(); ++i) {
            e.hull[static_cast<size_t>(i - 1)] = hullBoxes(TopoDS::Edge(e.map[1](i)));
        }
        return e;
    };
    // whether element `i` of kind `k` of `e` may come within the tolerance of
    // `other`: its box does, and, an edge with tighter boxes, one of them does
    const auto reaches = [&](const Elements& e, int k, int i, const Bnd_Box& other) {
        if (e.box[k][static_cast<size_t>(i)].Distance(other) - tolerance > Precision::Confusion()) {
            return false;
        }
        if (k != 1 || e.hull[static_cast<size_t>(i)].empty()) {
            return true;
        }
        for (const Bnd_Box& h : e.hull[static_cast<size_t>(i)]) {
            if (h.Distance(other) - tolerance <= Precision::Confusion()) {
                return true;
            }
        }
        return false;
    };
    Elements ea = elements(a), eb = elements(b);
    const double eps = Precision::Confusion();
    const auto near = [&](Elements& e, const Bnd_Box& other) {
        for (int k = 0; k < 3; ++k) {
            for (size_t i = 0; i < e.box[k].size(); ++i) {
                const Bnd_Box& box = e.box[k][i];
                if (!box.IsVoid() && !other.IsVoid() && box.Distance(other) - tolerance <= eps) {
                    e.near[k].push_back(static_cast<int>(i));
                }
            }
        }
    };
    near(ea, eb.whole);
    near(eb, ea.whole);
    // the pairs whose boxes are within the tolerance, in BRepExtrema's order
    // of kinds (vertices first, which answer most touches at once)
    struct Pair {
        int ka, ia, kb, ib;
    };
    std::vector<Pair> pairs;
    const int order[9][2] = {{0, 0}, {0, 1}, {1, 0}, {0, 2}, {2, 0}, {1, 1}, {1, 2}, {2, 1}, {2, 2}};
    for (const auto& [ka, kb] : order) {
        for (const int i : ea.near[ka]) {
            const Bnd_Box& ba = ea.box[ka][static_cast<size_t>(i)];
            for (const int j : eb.near[kb]) {
                const Bnd_Box& bb = eb.box[kb][static_cast<size_t>(j)];
                if (ba.Distance(bb) - tolerance > eps || !reaches(ea, ka, i, bb)
                    || !reaches(eb, kb, j, ba)) {
                    continue;
                }
                // two edges with tighter boxes: two of them within it
                if (ka == 1 && kb == 1 && !ea.hull[static_cast<size_t>(i)].empty()
                    && !eb.hull[static_cast<size_t>(j)].empty()) {
                    bool meet = false;
                    for (const Bnd_Box& ha : ea.hull[static_cast<size_t>(i)]) {
                        for (const Bnd_Box& hb : eb.hull[static_cast<size_t>(j)]) {
                            if (ha.Distance(hb) - tolerance <= eps) {
                                meet = true;
                                break;
                            }
                        }
                        if (meet) {
                            break;
                        }
                    }
                    if (!meet) {
                        continue;
                    }
                }
                pairs.push_back({ka, i, kb, j});
            }
        }
    }
    if (pairs.empty()) {
        return false;
    }
    std::atomic<bool> found {false};
    std::atomic<bool> failed {false};
    OSD_Parallel::For(0, static_cast<int>(pairs.size()), [&](int n) {
        if (found.load(std::memory_order_relaxed)) {
            return;
        }
        const Pair& p = pairs[static_cast<size_t>(n)];
        try {
            // its reference a step past the tolerance: it keeps a distance
            // under the reference less its step, or within the step of it,
            // so at a tolerance of the step itself a touch, 0, was neither
            const BRepExtrema_DistanceSS one(
                ea.map[p.ka](p.ia + 1),
                eb.map[p.kb](p.ib + 1),
                ea.box[p.ka][static_cast<size_t>(p.ia)],
                eb.box[p.kb][static_cast<size_t>(p.ib)],
                tolerance + eps,
                eps
            );
            if (one.IsDone() && one.DistValue() < tolerance) {
                found.store(true, std::memory_order_relaxed);
            }
        } catch (...) {
            failed.store(true, std::memory_order_relaxed);
        }
    });
    if (found.load()) {
        return true;
    }
    if (failed.load()) {
        throw Standard_Failure("cad-occt: the distance could not be measured");
    }
    return false;
}

}  // namespace

// Whether two shapes come within `tolerance` of each other, as
// `shape_distance(a, b) < tolerance` answers it, sooner: BRepExtrema's
// distance first classifies every vertex of each solid against the other
// (most of a pattern's time: thousands of a body's vertices
// against each small copy, every one far outside it), then measures
// between their boundaries. Here their boundaries are measured first, and
// only as far as the tolerance (`boundariesWithin`), which answers at once
// where they touch and where they are apart; only where they do not touch is
// each solid asked whether it holds a vertex of the other, and only of the
// vertices inside its box. The same answer for the same shapes: a vertex
// inside, or boundaries within the tolerance.
bool shapes_touch(const Shape& a, const Shape& b, double tolerance)
{
    if (a.shape.IsNull() || b.shape.IsNull()) {
        throw Standard_Failure("cad-occt: a distance to nothing");
    }
    if (boundariesWithin(boundaryOf(a.shape), boundaryOf(b.shape), tolerance)) {
        return true;
    }
    if (solidOf(a.shape) && vertexInside(a.shape, b.shape)) {
        return true;
    }
    return solidOf(b.shape) && vertexInside(b.shape, a.shape);
}

// The shortest distance between two shapes and the first pair of points it
// is between, as FreeCAD's `Shape.distToShape` measures it
// (TopoShapePyImp.cpp:2397-2449): BRepExtrema at Precision::Confusion,
// on threads, solution 1 of its list.
std::array<double, 7> nearest_points(const Shape& a, const Shape& b)
{
    if (a.shape.IsNull() || b.shape.IsNull()) {
        throw Standard_Failure("cad-occt: a distance to nothing");
    }
    BRepExtrema_DistShapeShape d;
    d.SetDeflection(Precision::Confusion());
    d.SetMultiThread(true);
    d.LoadS1(a.shape);
    d.LoadS2(b.shape);
    d.Perform();
    if (!d.IsDone() || d.NbSolution() < 1) {
        throw Standard_Failure("cad-occt: the distance could not be measured");
    }
    const gp_Pnt p = d.PointOnShape1(1);
    const gp_Pnt q = d.PointOnShape2(1);
    return {d.Value(), p.X(), p.Y(), p.Z(), q.X(), q.Y(), q.Z()};
}

std::unique_ptr<std::vector<double>> point_distances(const Shape& shape, rust::Slice<const double> points)
{
    auto out = std::make_unique<std::vector<double>>();
    const size_t n = points.size() / 3;
    out->reserve(n);
    for (size_t i = 0; i < n; ++i) {
        const gp_Pnt p(points[3 * i], points[3 * i + 1], points[3 * i + 2]);
        BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), shape.shape);
        out->push_back(d.IsDone() ? d.Value() : -1.0);
    }
    return out;
}

uint8_t classify_point(const Shape& shape, std::array<double, 3> point, double tolerance)
{
    if (shape.shape.IsNull()) {
        return 1;
    }
    BRepClass3d_SolidClassifier classify(shape.shape, pnt(point), tolerance);
    return static_cast<uint8_t>(classify.State());
}

std::unique_ptr<std::vector<double>> sample_points(const Shape& shape, uint32_t per_edge, uint32_t per_face)
{
    auto out = std::make_unique<std::vector<double>>();
    auto push = [&](const gp_Pnt& p) {
        out->push_back(p.X());
        out->push_back(p.Y());
        out->push_back(p.Z());
    };
    ShapeMap faces, edges;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    for (int i = 1; i <= faces.Extent() && per_face > 0; ++i) {
        const TopoDS_Face& face = TopoDS::Face(faces(i));
        BRepAdaptor_Surface surface(face);
        double u0, u1, v0, v1;
        BRepTools::UVBounds(face, u0, u1, v0, v1);
        BRepClass_FaceClassifier classify;
        for (uint32_t a = 0; a < per_face; ++a) {
            for (uint32_t b = 0; b < per_face; ++b) {
                const double u = u0 + (u1 - u0) * (a + 0.5) / per_face;
                const double v = v0 + (v1 - v0) * (b + 0.5) / per_face;
                classify.Perform(face, gp_Pnt2d(u, v), Precision::Confusion());
                if (classify.State() == TopAbs_IN) {
                    push(surface.Value(u, v));
                }
            }
        }
    }
    for (int i = 1; i <= edges.Extent() && per_edge > 0; ++i) {
        const TopoDS_Edge& edge = TopoDS::Edge(edges(i));
        if (BRep_Tool::Degenerated(edge)) {
            continue;
        }
        BRepAdaptor_Curve curve(edge);
        const double f = curve.FirstParameter();
        const double l = curve.LastParameter();
        for (uint32_t a = 0; a < per_edge; ++a) {
            push(curve.Value(f + (l - f) * (a + 0.5) / per_edge));
        }
    }
    return out;
}

std::unique_ptr<std::vector<double>> edge_points(const Shape& shape, uint32_t edge, uint32_t count)
{
    ShapeMap edges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    if (edge < 1 || static_cast<int>(edge) > edges.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    auto out = std::make_unique<std::vector<double>>();
    const TopoDS_Edge& e = TopoDS::Edge(edges(static_cast<int>(edge)));
    if (BRep_Tool::Degenerated(e)) {
        return out;
    }
    BRepAdaptor_Curve curve(e);
    const double f = curve.FirstParameter();
    const double l = curve.LastParameter();
    const uint32_t n = count < 2 ? 2 : count;
    for (uint32_t a = 0; a < n; ++a) {
        const gp_Pnt p = curve.Value(f + (l - f) * a / (n - 1));
        out->push_back(p.X());
        out->push_back(p.Y());
        out->push_back(p.Z());
    }
    return out;
}

std::unique_ptr<Shape> read_brep_text(rust::Str text)
{
    std::istringstream in(std::string(text.data(), text.size()));
    auto out = std::make_unique<Shape>();
    BRep_Builder builder;
    BRepTools::Read(out->shape, in, builder);
    if (out->shape.IsNull()) {
        throw Standard_Failure("cad-occt: no shape in that BRep");
    }
    return out;
}

rust::String write_brep_text(const Shape& shape)
{
    std::ostringstream out;
    BRepTools::Write(shape.shape, out);
    return rust::String(out.str());
}

std::unique_ptr<Shape> plane_face(std::array<double, 3> origin, std::array<double, 3> normal, double half)
{
    const gp_Vec n(normal[0], normal[1], normal[2]);
    if (n.Magnitude() < Precision::Confusion()) {
        throw Standard_Failure("cad-occt: a plane of no normal");
    }
    const gp_Pln plane(pnt(origin), gp_Dir(n));
    auto out = std::make_unique<Shape>();
    out->shape = BRepBuilderAPI_MakeFace(plane, -half, half, -half, half).Face();
    return out;
}

std::unique_ptr<Shape> face_extended(
    const Shape& shape,
    uint32_t face,
    double reach,
    std::array<double, 3> toward,
    std::array<double, 3> way
)
{
    // extrudeends._extended: an analytic surface over a wider range of its
    // parameters, a quarter turn each way from the face's middle at most
    // where it closes round; any other face as it is
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    if (face < 1 || static_cast<int>(face) > faces.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    const TopoDS_Face& f = TopoDS::Face(faces(static_cast<int>(face)));
    auto out = std::make_unique<Shape>();
    out->shape = f;
    BRepAdaptor_Surface adaptor(f);
    const GeomAbs_SurfaceType type = adaptor.GetType();
    if (type != GeomAbs_Plane && type != GeomAbs_Cylinder && type != GeomAbs_Cone
        && type != GeomAbs_Sphere && type != GeomAbs_Torus) {
        return out;
    }
    occ::handle<Geom_Surface> surface = BRep_Tool::Surface(f);
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    double um = 0.5 * (u0 + u1);
    double vm = 0.5 * (v0 + v1);
    // a parameter's millimetres along the face's middle
    auto along = [&](bool u) {
        const int n = 16;
        double len = 0;
        gp_Pnt prev = u ? adaptor.Value(u0, vm) : adaptor.Value(um, v0);
        for (int i = 1; i <= n; ++i) {
            const double t = i / double(n);
            const gp_Pnt p = u ? adaptor.Value(u0 + (u1 - u0) * t, vm) : adaptor.Value(um, v0 + (v1 - v0) * t);
            len += prev.Distance(p);
            prev = p;
        }
        return len;
    };
    const double lu = along(true);
    const double lv = along(false);
    double du = lu > 1e-9 ? reach * (u1 - u0) / lu : 0.0;
    double dv = lv > 1e-9 ? reach * (v1 - v0) / lv : 0.0;
    double lo_u = u0 - du, hi_u = u1 + du, lo_v = v0 - dv, hi_v = v1 + dv;
    double b0, b1, b2, b3;
    surface->Bounds(b0, b1, b2, b3);
    // a surface that closes round is carried on a quarter turn each way
    // from where it faces the profile (the kernel's `_extended` takes the
    // face's middle, which on a whole turn is wherever its seam put it:
    // the half it kept can miss the profile)
    // where the sweep from `toward` along `way` first meets it, else the
    // point of it nearest `toward`: a bore's wall round the profile is
    // nearest everywhere, or on the side the sweep leaves
    if (surface->IsUPeriodic() || surface->IsVPeriodic()) {
        const gp_Pnt from(toward[0], toward[1], toward[2]);
        bool hit = false;
        double pu = 0, pv = 0;
        const gp_Vec w(way[0], way[1], way[2]);
        if (w.Magnitude() > Precision::Confusion()) {
            GeomAPI_IntCS meet(new Geom_Line(from, gp_Dir(w)), surface);
            if (meet.IsDone()) {
                double best = std::numeric_limits<double>::infinity();
                for (int k = 1; k <= meet.NbPoints(); ++k) {
                    double u = 0, v = 0, t = 0;
                    meet.Parameters(k, u, v, t);
                    if (t > Precision::Confusion() && t < best) {
                        best = t;
                        pu = u;
                        pv = v;
                        hit = true;
                    }
                }
            }
        }
        if (!hit) {
            GeomAPI_ProjectPointOnSurf project(from, surface);
            if (project.NbPoints() > 0) {
                project.LowerDistanceParameters(pu, pv);
                hit = true;
            }
        }
        if (hit) {
            if (surface->IsUPeriodic()) {
                um = pu;
            }
            if (surface->IsVPeriodic()) {
                vm = pv;
            }
        }
    }
    if (surface->IsUPeriodic()) {
        const double quarter = surface->UPeriod() / 4;
        lo_u = std::max(lo_u, um - quarter);
        hi_u = std::min(hi_u, um + quarter);
    }
    else {
        lo_u = std::max(lo_u, b0);
        hi_u = std::min(hi_u, b1);
    }
    if (surface->IsVPeriodic()) {
        const double quarter = surface->VPeriod() / 4;
        lo_v = std::max(lo_v, vm - quarter);
        hi_v = std::min(hi_v, vm + quarter);
    }
    else {
        lo_v = std::max(lo_v, b2);
        hi_v = std::min(hi_v, b3);
    }
    BRepBuilderAPI_MakeFace make(surface, lo_u, hi_u, lo_v, hi_v, Precision::Confusion());
    if (make.IsDone()) {
        out->shape = make.Face();
    }
    return out;
}

}  // namespace cad_occt
