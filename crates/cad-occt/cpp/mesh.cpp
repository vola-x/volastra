// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Meshing, ported from the app's FreeCAD:
//
// - `Part.meshFaces` (patch 0006, src/Mod/Part/App/AppPartPy.cpp): the same
//   BRepMesh call, the same corners and normals face by face (`drawnFace`);
// - `Shape.tessellate` (TopoShape::getFaces, Tools::getTriangulation,
//   BRepMesh.cpp's getFacesFromDomains and MergeVertex): the faces' points
//   merged into one mesh, what the app's STL and 3MF exports write
//   (`Meshed::merged`);
// - the edges as Edge.discretize(Deflection=) gives them
//   (TopoShapeEdgePyImp.cpp: GCPnts_UniformDeflection) and the vertices, as
//   the kernel's tessellate.py packs them; for drawing, a chord that strays
//   further than the tolerance from its curve halved until none does
//   (`within`, FreeCAD's left a B-spline seam's chords
//   400 tolerances off), nor turns more than the faces' do (`turn`).
//
// With shared edges (the engine's, not FreeCAD's), the faces
// Velarium draws are handed over on the points BRepMesh gave each edge they
// share with the rest (`mesh_rest` keeps them from its model,
// `shared_spline_faces` builds the loops on them), so the two meet at the
// same points.
//
// What differs from FreeCAD is how, never what:
//
// - a private copy of the shape's topology is meshed, so triangles are
//   never written into a shape another thread may read, and a mesh never
//   depends on what an earlier call left in the shape;
// - OCCT's own stages run one after another (`InParallel` off), and the
//   face stage, most of the work, runs its faces on Rust's thread pool
//   (`run_faces`): OCCT's parallel mode wakes its own pool's every thread
//   at each of its stages and waits for the last, twice as slow as one
//   thread on a small body when the machine is busy, and two pools would
//   fight over the cores. The face stage is OCCT's (BRepMesh_FaceDiscret:
//   each face's algorithm from the same factory, run the same way), so
//   the triangles are the same;
// - a face is packed by the face stage's worker right after meshing it,
//   while other faces are still meshed (`MeshOptions::pack`): the packing
//   is no longer a tail after the slowest face; one the stage did not
//   pack, and an edge, by whichever thread asks (`Meshed` is read only
//   once made).
#include "cad-occt/src/ffi.rs.h"

#include "kept_faces.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <exception>
#include <istream>
#include <memory>
#include <set>
#include <streambuf>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepMesh_Context.hxx>
#include <BRepMesh_DelabellaMeshAlgoFactory.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepMesh_MeshAlgoFactory.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <BinTools.hxx>
#include <BinTools_ShapeSet.hxx>
#include <Bnd_Box.hxx>
#include <CSLib.hxx>
#include <GCPnts_UniformAbscissa.hxx>
#include <GCPnts_TangentialDeflection.hxx>
#include <GCPnts_UniformDeflection.hxx>
#include <Geom2dAdaptor_Curve.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_BezierCurve.hxx>
#include <Geom2d_Circle.hxx>
#include <Geom2d_Ellipse.hxx>
#include <Geom2d_Hyperbola.hxx>
#include <Geom2d_Line.hxx>
#include <Geom2d_Parabola.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <GeomLProp_SLProps.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_OffsetSurface.hxx>
#include <Geom_Plane.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_SphericalSurface.hxx>
#include <Geom_Surface.hxx>
#include <Geom_ToroidalSurface.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <IMeshData_Curve.hxx>
#include <IMeshData_Edge.hxx>
#include <IMeshData_Face.hxx>
#include <IMeshData_Wire.hxx>
#include <IMeshData_Model.hxx>
#include <IMeshData_PCurve.hxx>
#include <IMeshTools_MeshAlgo.hxx>
#include <IMeshTools_MeshAlgoFactory.hxx>
#include <IMeshTools_ModelAlgo.hxx>
#include <IMeshTools_Parameters.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_List.hxx>
#include <NCollection_Map.hxx>
#include <OSD_Parallel.hxx>
#include <Poly_Triangulation.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_TShape.hxx>

namespace cad_occt {

namespace {

class MeshProgress: public Message_ProgressIndicator {
public:
    explicit MeshProgress(const CancelFlag& flag)
        : flag_(flag)
    {}

protected:
    bool UserBreak() override { return flag_.check(); }
    void Show(const Message_ProgressScope&, const bool) override {}

private:
    const CancelFlag& flag_;
};

// Part::Tools::getNormal (Tools.cpp:736-784), its fallback where a
// derivative vanishes.
void toolsNormal(
    const occ::handle<Geom_Surface>& surface,
    double u,
    double v,
    double tol,
    gp_Dir& dir,
    bool& done
)
{
    GeomLProp_SLProps prop(surface, u, v, 1, tol);
    double u1, u2, v1, v2;
    surface->Bounds(u1, u2, v1, v2);
    if (prop.D1U().Magnitude() > tol && prop.D1V().Magnitude() > tol && prop.IsNormalDefined()) {
        dir = prop.Normal();
        done = true;
        return;
    }
    CSLib_NormalStatus status;
    bool found = false;
    CSLib::Normal(prop.D1U(), prop.D1V(), prop.D2U(), prop.D2V(), prop.DUV(), tol, found, status, dir);
    done = found;
    if (status == CSLib_D1NuIsNull) {
        if (std::abs(v2 - v) < tol) {
            dir.Reverse();
        }
    }
    else if (status == CSLib_D1NvIsNull || status == CSLib_D1NuIsParallelD1Nv) {
        if (std::abs(u2 - u) < tol) {
            dir.Reverse();
        }
    }
}

// patch 0006's surfaceNormal
bool surfaceNormal(
    GeomLProp_SLProps& props,
    const occ::handle<Geom_Surface>& surface,
    double u,
    double v,
    gp_Dir& normal
)
{
    const double tol = Precision::Confusion();
    if (props.D1U().Magnitude() > tol && props.D1V().Magnitude() > tol && props.IsNormalDefined()) {
        normal = props.Normal();
        return true;
    }
    bool done = false;
    toolsNormal(surface, u, v, tol, normal, done);
    return done;
}

// A face of this many nodes or more has its nodes' normals worked out
// on OCCT's pool, so many nodes a task: the surface's derivatives at each
// node are most of the packing, a twentieth of a big curved face's mesh,
// and that face alone is the critical path of a body it dominates (a
// swept pipe: 13 of 240 ms). Each node's normal is
// its own, so the bytes are the same.
constexpr int NORMALS_A_TASK = 1024;
constexpr int NORMALS_IN_PARALLEL = 4 * NORMALS_A_TASK;

// patch 0006's drawnFace: the face's triangles, each corner's place and
// normal (the surface's at its node, on the side the triangle is wound
// to; the triangle's own where the surface has none). Triangles with two
// corners on one place are left out.
void drawnFace(const TopoDS_Face& face, std::vector<float>& positions, std::vector<float>& normals)
{
    TopLoc_Location loc;
    occ::handle<Poly_Triangulation> mesh = BRep_Tool::Triangulation(face, loc);
    if (mesh.IsNull()) {
        return;
    }
    const int nodes = mesh->NbNodes();
    std::vector<gp_Pnt> points(nodes);
    const gp_Trsf place = loc.Transformation();
    for (int i = 1; i <= nodes; ++i) {
        gp_Pnt p = mesh->Node(i);
        if (!loc.IsIdentity()) {
            p.Transform(place);
        }
        points[i - 1] = p;
    }

    std::vector<gp_XYZ> smooth(nodes, gp_XYZ(0.0, 0.0, 0.0));
    TopLoc_Location surfaceLoc;
    occ::handle<Geom_Surface> surface = BRep_Tool::Surface(face, surfaceLoc);
    if (!surface.IsNull()) {
        const gp_Trsf surfacePlace = surfaceLoc.Transformation();
        if (mesh->HasUVNodes()) {
            // the nodes of task `k`, each normal set by itself alone
            // (SetParameters works the derivatives out afresh)
            const auto task = [&](int k) {
                GeomLProp_SLProps props(surface, 1, Precision::Confusion());
                const int last = std::min(nodes, (k + 1) * NORMALS_A_TASK);
                for (int i = k * NORMALS_A_TASK + 1; i <= last; ++i) {
                    const gp_Pnt2d uv = mesh->UVNode(i);
                    try {
                        props.SetParameters(uv.X(), uv.Y());
                        gp_Dir n;
                        if (!surfaceNormal(props, surface, uv.X(), uv.Y(), n)) {
                            continue;
                        }
                        if (!surfaceLoc.IsIdentity()) {
                            n.Transform(surfacePlace);
                        }
                        smooth[i - 1] = n.XYZ();
                    }
                    catch (const Standard_Failure&) {
                    }
                }
            };
            const int tasks = (nodes + NORMALS_A_TASK - 1) / NORMALS_A_TASK;
            if (nodes >= NORMALS_IN_PARALLEL) {
                OSD_Parallel::For(0, tasks, task);
            }
            else {
                for (int k = 0; k < tasks; ++k) {
                    task(k);
                }
            }
        }
        else {
            occ::handle<Geom_Surface> placed = surface;
            if (!surfaceLoc.IsIdentity()) {
                placed = occ::down_cast<Geom_Surface>(surface->Transformed(surfacePlace));
            }
            for (int i = 0; i < nodes; ++i) {
                try {
                    GeomAPI_ProjectPointOnSurf onSurface(points[i], placed);
                    if (onSurface.NbPoints() == 0) {
                        continue;
                    }
                    double u {}, v {};
                    onSurface.LowerDistanceParameters(u, v);
                    GeomLProp_SLProps props(placed, u, v, 1, Precision::Confusion());
                    gp_Dir n;
                    if (surfaceNormal(props, placed, u, v, n)) {
                        smooth[i] = n.XYZ();
                    }
                }
                catch (const Standard_Failure&) {
                }
            }
        }
    }

    const bool forward = face.Orientation() == TopAbs_FORWARD;
    const double same = Precision::Confusion();
    const int triangles = mesh->NbTriangles();
    positions.reserve(positions.size() + 9 * triangles);
    normals.reserve(normals.size() + 9 * triangles);
    for (int t = 1; t <= triangles; ++t) {
        int n[3];
        mesh->Triangle(t).Get(n[0], n[1], n[2]);
        if (!forward) {
            std::swap(n[0], n[1]);
        }
        const gp_Pnt& a = points[n[0] - 1];
        const gp_Pnt& b = points[n[1] - 1];
        const gp_Pnt& c = points[n[2] - 1];
        if (a.Distance(b) <= same || b.Distance(c) <= same || c.Distance(a) <= same) {
            continue;
        }
        const gp_XYZ across = (b.XYZ() - a.XYZ()).Crossed(c.XYZ() - a.XYZ());
        const double length = across.Modulus();
        const gp_XYZ flat = length > 0.0 ? across / length : gp_XYZ(0.0, 0.0, 1.0);
        for (int k : n) {
            const gp_Pnt& p = points[k - 1];
            positions.push_back(float(p.X()));
            positions.push_back(float(p.Y()));
            positions.push_back(float(p.Z()));
            gp_XYZ normal = smooth[k - 1];
            if (normal.SquareModulus() < 0.25) {
                normal = flat;
            }
            else if (normal.Dot(flat) < 0.0) {
                normal.Reverse();
            }
            normals.push_back(float(normal.X()));
            normals.push_back(float(normal.Y()));
            normals.push_back(float(normal.Z()));
        }
    }
}

// A copy of `s`'s topology for meshing to write into: every vertex,
// edge and face a new one (shared where `s` shares them), their geometry
// the same objects. BRepBuilderAPI_Copy does the same through OCCT's
// modification framework, a tenth of the mesh's time on a small body; the
// empty copies OCCT's own TShapes make (EmptyCopy: geometry kept,
// triangles and polygons never) built into the same tree are enough.
TopoDS_Shape topologyCopy(
    const TopoDS_Shape& s,
    NCollection_DataMap<const TopoDS_TShape*, occ::handle<TopoDS_TShape>>& made
)
{
    const TopoDS_TShape* key = s.TShape().get();
    TopoDS_Shape out = s;
    if (const occ::handle<TopoDS_TShape>* done = made.Seek(key)) {
        out.TShape(*done);
        return out;
    }
    // built bare (no location, forward): TopoDS_Builder::Add would put a
    // child in with the inverse of its parent's location and orientation,
    // and the children go in as `s` holds them, relative already
    TopoDS_Shape fresh = s.EmptyCopied();
    fresh.Location(TopLoc_Location(), Standard_False);
    fresh.Orientation(TopAbs_FORWARD);
    BRep_Builder builder;
    for (TopoDS_Iterator it(s, /*cumOri=*/Standard_False, /*cumLoc=*/Standard_False); it.More(); it.Next()) {
        builder.Add(fresh, topologyCopy(it.Value(), made));
    }
    fresh.Closed(s.Closed());
    fresh.Checked(s.Checked());
    fresh.Orientable(s.Orientable());
    fresh.Infinite(s.Infinite());
    fresh.Convex(s.Convex());
    made.Bind(key, fresh.TShape());
    out.TShape(fresh.TShape());
    return out;
}

// How much work a face's meshing is, roughly, to start the biggest first:
// what bounds it (its edges' points, already placed by the edge stage),
// and how far across it is in tolerances, a freeform surface's many times
// a plane's (BRepMesh fills a curved face with nodes until it is within
// the tolerance, a plane only joins its boundary).
double faceWork(const IMeshData::IFaceHandle& face, double deflection)
{
    int nodes = 0;
    Bnd_Box box;
    for (int w = 0; w < face->WiresNb(); ++w) {
        const IMeshData::IWireHandle& wire = face->GetWire(w);
        for (int e = 0; e < wire->EdgesNb(); ++e) {
            const IMeshData::ICurveHandle& curve = wire->GetEdge(e)->GetCurve();
            if (curve.IsNull()) {
                continue;
            }
            const int n = curve->ParametersNb();
            nodes += n;
            for (int k = 0; k < n; k += std::max(1, n / 8)) {
                box.Add(curve->GetPoint(k));
            }
        }
    }
    double across = 0.0;
    if (!box.IsVoid()) {
        across = std::sqrt(box.SquareExtent()) / std::max(deflection, 1e-6);
    }
    double weight = 0.0;
    switch (face->GetSurface()->GetType()) {
        case GeomAbs_Plane:
            weight = 0.0;
            break;
        case GeomAbs_Cylinder:
        case GeomAbs_Cone:
        case GeomAbs_Sphere:
        case GeomAbs_Torus:
            weight = 1.0;
            break;
        default:
            weight = 8.0;
            break;
    }
    return double(nodes) + weight * across;
}

// A plane's triangles in its parameters against the area its wires
// enclose there: the area they wind round each way, and the wires' own. Unknown where the triangles have no parameters.
struct Cover {
    double enclosed = 0.0;
    double forward = 0.0;
    double backward = 0.0;
    bool known = false;
};

Cover coverOf(const IMeshData::IFaceHandle& face)
{
    Cover out;
    TopLoc_Location loc;
    const occ::handle<Poly_Triangulation> mesh = BRep_Tool::Triangulation(face->GetFace(), loc);
    if (mesh.IsNull() || !mesh->HasUVNodes() || mesh->NbTriangles() == 0) {
        return out;
    }
    // the wires' links as the algorithm made them (an edge's pcurve points
    // in its own order, the link turned where the wire runs it reversed),
    // their shoelace about one of their points; a wire it left out
    // (crossing itself) left out here too
    bool first = true;
    gp_XY origin;
    for (int w = 0; w < face->WiresNb(); ++w) {
        const IMeshData::IWireHandle& wire = face->GetWire(w);
        if (wire->IsSet(IMeshData_SelfIntersectingWire)) {
            continue;
        }
        for (int e = 0; e < wire->EdgesNb(); ++e) {
            const TopAbs_Orientation way = wire->GetEdgeOrientation(e);
            if (way != TopAbs_FORWARD && way != TopAbs_REVERSED) {
                continue;
            }
            const IMeshData::IPCurveHandle& pcurve = wire->GetEdge(e)->GetPCurve(face.get(), way);
            if (pcurve.IsNull()) {
                return out;
            }
            for (int i = 0; i + 1 < pcurve->ParametersNb(); ++i) {
                if (first) {
                    origin = pcurve->GetPoint(i).XY();
                    first = false;
                }
                const gp_XY a = pcurve->GetPoint(i).XY() - origin;
                const gp_XY b = pcurve->GetPoint(i + 1).XY() - origin;
                const double twice = a.Crossed(b);
                out.enclosed += way == TopAbs_FORWARD ? 0.5 * twice : -0.5 * twice;
            }
        }
    }
    for (int t = 1; t <= mesh->NbTriangles(); ++t) {
        int n1, n2, n3;
        mesh->Triangle(t).Get(n1, n2, n3);
        const gp_XY a = mesh->UVNode(n1).XY();
        const double area = 0.5 * (mesh->UVNode(n2).XY() - a).Crossed(mesh->UVNode(n3).XY() - a);
        (area >= 0.0 ? out.forward : out.backward) += std::abs(area);
    }
    out.known = true;
    return out;
}

// Whether a plane's triangles cover the area its wires enclose once:
// all wound one way, as much as the wires enclose (to a part in a
// thousand million: the sums' roundings are a millionth of that). Watson's
// Delaunay of a polygon with needle-shaped notches overlaps itself there,
// and the solid's mesh is open. Whatever cannot be
// judged passes.
bool coversOnce(const Cover& c)
{
    const double whole = std::abs(c.enclosed);
    if (!c.known || !(whole > 0.0)) {
        return true;
    }
    const double slack = 1e-9 * whole;
    return std::min(c.forward, c.backward) <= slack && std::abs(std::abs(c.forward - c.backward) - whole) <= slack;
}

// Whether the triangles of a face whose wires touch (`meshTouching`) cover
// what its wires enclose: none turned back, none more than the wires
// enclose, and at least 99 parts in a hundred of it. What the algorithms
// make of a face whose wires touch covers a little less than the wires
// enclose, by more than `coversOnce` allows; a face whose wires cross
// covers some of it twice or turned back. Unlike `coversOnce`, what cannot
// be judged fails: the face stays as OCCT left it.
bool coversTouching(const Cover& c)
{
    const double whole = std::abs(c.enclosed);
    if (!c.known || !(whole > 0.0)) {
        return false;
    }
    const double slack = 1e-6 * whole;
    return std::min(c.forward, c.backward) <= slack && std::abs(c.forward - c.backward) <= whole + slack
        && std::abs(c.forward - c.backward) >= 0.99 * whole;
}

// The face stage's work for one face: BRepMesh_FaceDiscret's (OCCT 8.0.1,
// its `process` and its functor's progress ranges), so each face is
// meshed by the algorithm the same factory gives for its surface, with
// the same parameters, as OCCT's own stage meshes it. The faces are given
// biggest first (Rust's workers take them in turn from a shared counter,
// as OSD's pool takes them), so the slowest face starts at once and
// nothing waits behind it. With `packs`, each face meshed is packed there
// and then, as Part.meshFaces packs it (drawnFace): its algorithm has
// committed its triangles, and no later stage changes them. With `keeps`,
// a face whose algorithm would read what one meshed lately read takes that
// one's triangles (kept_faces.h), which no later stage may then write into.
class FaceWork final: public FaceJob {
public:
    FaceWork(
        const occ::handle<IMeshData_Model>& model,
        const IMeshTools_Parameters& params,
        const occ::handle<IMeshTools_MeshAlgoFactory>& factory,
        const Message_ProgressRange& range,
        std::vector<PackedFace>* packs,
        const occ::handle<IMeshTools_MeshAlgoFactory>& repair,
        std::vector<const TopoDS_TShape*>* mends,
        bool keeps
    )
        : model_(model)
        , params_(params)
        , factory_(factory)
        , scope_(range, "Face Discret", std::max(model->FacesNb(), 1))
        , packs_(packs)
        , repair_(repair)
        , mends_(mends)
        , keeps_(keeps)
    {
        const int n = model->FacesNb();
        if (packs_ != nullptr) {
            packs_->assign(size_t(std::max(n, 0)), PackedFace());
        }
        if (mends_ != nullptr) {
            mends_->assign(size_t(std::max(n, 0)), nullptr);
        }
        ranges_.reserve(n);
        for (int i = 0; i < n; ++i) {
            ranges_.push_back(scope_.Next());
        }
        order_.resize(n);
        std::vector<double> work(n);
        double total = 0.0, biggest = 0.0;
        for (int i = 0; i < n; ++i) {
            order_[i] = i;
            work[i] = faceWork(model->GetFace(i), params.Deflection);
            total += work[i];
            biggest = std::max(biggest, work[i]);
        }
        std::stable_sort(order_.begin(), order_.end(), [&](int a, int b) { return work[a] > work[b]; });
        // as many workers as the work keeps busy beside its biggest face
        // (and one more for the estimates' sake): a thread woken for
        // nothing costs more than a small face. The estimates are rough (a
        // big plane's Delaunay weighs as much as a curved face), so a body
        // of many faces gets a worker for every four at least.
        const size_t byWork = biggest > 0.0 ? size_t(std::ceil(total / biggest)) + 1 : size_t(n);
        workers_ = std::max<size_t>(1, std::min(std::max(byWork, size_t(n) / 4), size_t(n)));
    }

    size_t count() const override { return order_.size(); }
    size_t workers() const override { return workers_; }

    // the k-th face, biggest first
    void face(size_t k) const override
    {
        if (k < order_.size()) {
            one(size_t(order_[k]));
        }
    }

private:
    void one(size_t index) const
    {
        if (!scope_.More()) {
            return;
        }
        const IMeshData::IFaceHandle& face = model_->GetFace(int(index));
        if (face->IsSet(IMeshData_Reused)) {
            return;
        }
        // a face the healer gave up on, meshed again where the repair can
        const bool touching = face->IsSet(IMeshData_Failure);
        if (touching && !meshTouching(face)) {
            return;
        }
        try {
            bool mended = touching;
            FaceKey key;
            const int before = face->GetStatusMask();
            if (!touching) {
                if (keeps_) {
                    key = face_key(face, params_, uint64_t(!repair_.IsNull()) | uint64_t(packs_ != nullptr) << 1);
                    if (const std::shared_ptr<const KeptFace> kept = kept_face(key)) {
                        give_face(*kept, face);
                        finish(index, face, kept->corners, kept->mended);
                        return;
                    }
                }
                Message_ProgressScope one(ranges_[index], nullptr, 1);
                occ::handle<IMeshTools_MeshAlgo> algo =
                    factory_->GetAlgo(face->GetSurface()->GetType(), params_);
                if (algo.IsNull()) {
                    face->SetStatus(IMeshData_Failure);
                    return;
                }
                const Message_ProgressRange range = one.Next();
                if (!range.More()) {
                    face->SetStatus(IMeshData_UserBreak);
                    return;
                }
                algo->Perform(face, params_, range);
                mended = !repair_.IsNull() && mendPlane(face);
            }
            std::shared_ptr<Corners> corners;
            if (packs_ != nullptr && !face->IsSet(IMeshData_Failure) && !face->IsSet(IMeshData_UserBreak)) {
                corners = std::make_shared<Corners>();
                drawnFace(face->GetFace(), corners->positions, corners->normals);
            }
            // stopped, an algorithm commits the triangles it had and says
            // nothing of it: not kept once a stop is asked, as no stop is
            // taken back
            if (key.known && face->GetStatusMask() == before && scope_.More()) {
                keep_face(key, face, corners, mended);
            }
            finish(index, face, std::move(corners), mended);
        }
        catch (...) {
            face->SetStatus(IMeshData_Failure);
            if (packs_ != nullptr) {
                (*packs_)[index] = PackedFace();
            }
        }
    }

    // The face's triangles as they are packed, and whether the repair made them.
    void finish(size_t index, const IMeshData::IFaceHandle& face, std::shared_ptr<const Corners> corners, bool mended)
        const
    {
        if (mended && mends_ != nullptr) {
            (*mends_)[index] = face->GetFace().TShape().get();
        }
        if (packs_ != nullptr && corners != nullptr) {
            PackedFace& packed = (*packs_)[index];
            packed.face = face->GetFace();
            packed.corners = std::move(corners);
        }
    }

    // A plane Watson's Delaunay covered other than once meshed again by
    // OCCT's Delabella (a constrained Delaunay in exact predicates), kept
    // where it covers the plane once; else Watson's, FreeCAD's, again. Whether Delabella's was kept.
    bool mendPlane(const IMeshData::IFaceHandle& face) const
    {
        if (face->GetSurface()->GetType() != GeomAbs_Plane || face->IsSet(IMeshData_Failure)
            || face->IsSet(IMeshData_UserBreak) || coversOnce(coverOf(face))) {
            return false;
        }
        const int before = face->GetStatusMask();
        const occ::handle<IMeshTools_MeshAlgo> again = repair_->GetAlgo(GeomAbs_Plane, params_);
        if (!again.IsNull()) {
            try {
                again->Perform(face, params_, Message_ProgressRange());
                if (!face->IsSet(IMeshData_Failure) && coversOnce(coverOf(face))) {
                    return true;
                }
            }
            catch (...) {
            }
        }
        face->UnsetStatus(IMeshData_Status(face->GetStatusMask() & ~before));
        const occ::handle<IMeshTools_MeshAlgo> watson = factory_->GetAlgo(GeomAbs_Plane, params_);
        if (!watson.IsNull()) {
            watson->Perform(face, params_, Message_ProgressRange());
        }
        return false;
    }

    // A face OCCT's healer left with no triangles because a wire touches
    // or crosses itself or another once its edges are made points
    // (BRepMesh_ModelHealer: the face SelfIntersectingWire and Failure,
    // after refining those edges five times), so the view showed a hole in
    // the solid: meshed regardless, by Watson's Delaunay then Delabella's,
    // and kept where its triangles cover what its wires enclose
    // (`coversTouching`). A wire that meets another or itself at a vertex
    // is such a face: valid, and OCCT's checker refuses it whatever the
    // tolerance (a body added to another ending exactly on an edge of the
    // face it stands on). A face whose wires truly cross
    // covers some of its area twice or turned back and stays without
    // triangles, as before. Whether it was meshed.
    bool meshTouching(const IMeshData::IFaceHandle& face) const
    {
        if (repair_.IsNull() || !face->IsSet(IMeshData_SelfIntersectingWire)
            || face->IsSet(IMeshData_UserBreak)) {
            return false;
        }
        const int before = face->GetStatusMask();
        for (const occ::handle<IMeshTools_MeshAlgoFactory>& factory : {factory_, repair_}) {
            face->UnsetStatus(IMeshData_Status(face->GetStatusMask()));
            const occ::handle<IMeshTools_MeshAlgo> algo = factory->GetAlgo(face->GetSurface()->GetType(), params_);
            if (algo.IsNull()) {
                continue;
            }
            try {
                algo->Perform(face, params_, Message_ProgressRange());
                if (!face->IsSet(IMeshData_Failure) && coversTouching(coverOf(face))) {
                    return true;
                }
            }
            catch (...) {
            }
        }
        BRep_Builder().UpdateFace(face->GetFace(), occ::handle<Poly_Triangulation>());
        face->UnsetStatus(IMeshData_Status(face->GetStatusMask()));
        face->SetStatus(IMeshData_Status(before));
        return false;
    }

    occ::handle<IMeshData_Model> model_;
    IMeshTools_Parameters params_;
    occ::handle<IMeshTools_MeshAlgoFactory> factory_;
    Message_ProgressScope scope_;
    std::vector<Message_ProgressRange> ranges_;
    std::vector<int> order_;
    size_t workers_ = 1;
    // one a model face, each written by the worker meshing that face alone
    std::vector<PackedFace>* packs_;
    // Delabella's factory, where a plane covered other than once is meshed
    // again; none: FreeCAD's triangles whatever they are
    occ::handle<IMeshTools_MeshAlgoFactory> repair_;
    // the faces meshed again, one a model face
    std::vector<const TopoDS_TShape*>* mends_;
    bool keeps_;
};

// The face stage, its faces run by Rust's workers (`run_faces`, as many
// workers as faces, at most the pool's), or one after another.
class FaceStage final: public IMeshTools_ModelAlgo {
public:
    FaceStage(
        bool parallel,
        std::vector<PackedFace>* packs,
        bool repair,
        std::vector<const TopoDS_TShape*>* mends,
        bool keeps
    )
        : factory_(new BRepMesh_MeshAlgoFactory())
        , parallel_(parallel)
        , packs_(packs)
        , mends_(mends)
        , keeps_(keeps)
    {
        if (repair) {
            repair_ = new BRepMesh_DelabellaMeshAlgoFactory();
        }
    }

protected:
    bool performInternal(
        const occ::handle<IMeshData_Model>& model,
        const IMeshTools_Parameters& params,
        const Message_ProgressRange& range
    ) override
    {
        if (model.IsNull()) {
            return false;
        }
        const FaceWork work(model, params, factory_, range, packs_, repair_, mends_, keeps_);
        const size_t faces = size_t(model->FacesNb());
        run_faces(work, faces, parallel_ && faces > 1);
        return true;
    }

private:
    occ::handle<IMeshTools_MeshAlgoFactory> factory_;
    bool parallel_;
    std::vector<PackedFace>* packs_;
    occ::handle<IMeshTools_MeshAlgoFactory> repair_;
    std::vector<const TopoDS_TShape*>* mends_;
    bool keeps_;
};

// BRepMesh's context with OCCT's own stages run one after another, or on
// OCCT's pool (its `InParallel`, as FreeCAD runs them), stage by stage:
// IMeshTools_Context's own calls, each with its parameters' InParallel
// set as asked. The face stage is ours (FaceStage).
class Context final: public BRepMesh_Context {
public:
    explicit Context(bool stagesInParallel)
        : BRepMesh_Context(IMeshTools_MeshAlgoType_Watson)
        , parallel_(stagesInParallel)
    {}

    // Keeps, once the faces are meshed, where BRepMesh put its points
    // along each edge `wanted` holds (their TShapes), face by face, in
    // `along` (mesh_rest).
    void keep(
        const NCollection_Map<const TopoDS_TShape*>* wanted,
        std::map<std::pair<const TopoDS_TShape*, const TopoDS_TShape*>, EdgeNodes>* along
    )
    {
        wanted_ = wanted;
        along_ = along;
    }

    bool DiscretizeEdges() override
    {
        if (GetModel().IsNull() || GetEdgeDiscret().IsNull()) {
            return false;
        }
        return GetEdgeDiscret()->Perform(GetModel(), staged(), Message_ProgressRange());
    }

    bool HealModel() override { return stage(GetModelHealer()); }
    bool PreProcessModel() override
    {
        const bool done = stage(GetPreProcessor());
        if (done) {
            seamsOnTheirSides(*GetModel());
        }
        return done;
    }
    bool PostProcessModel() override
    {
        if (along_ != nullptr && !GetModel().IsNull()) {
            keepAlong(*GetModel());
        }
        return stage(GetPostProcessor());
    }

private:
    // The points OCCT put on a cone's seam, each on its own side of the seam.
    // Its BRepMesh_ModelPreProcessor (SeamEdgeAmplifier) takes a side's pcurve
    // for the other's where the side's last point is further from it than
    // 1e-7: and so it is where the edge met there ends a little off the seam
    // (a fillet's, by under a millionth), whose point the seam's end is given. Each
    // side then had the other's points between its own ends, and the wall was
    // drawn, and an STL written, with triangles straight across the solid. A seam runs along the cone: a point belongs to the side
    // that begins at the nearer u.
    static void seamsOnTheirSides(const IMeshData_Model& model)
    {
        for (int f = 0; f < model.FacesNb(); ++f) {
            const IMeshData::IFaceHandle& face = model.GetFace(f);
            if (face->GetSurface()->GetType() != GeomAbs_Cone || face->IsSet(IMeshData_Failure)
                || face->WiresNb() == 0) {
                continue;
            }
            const IMeshData::IWireHandle& wire = face->GetWire(0);
            for (int e = 0; e < wire->EdgesNb(); ++e) {
                const IMeshData::IEdgePtr& edge = wire->GetEdge(e);
                const IMeshData::IPCurveHandle& one = edge->GetPCurve(face.get(), TopAbs_FORWARD);
                const IMeshData::IPCurveHandle& other = edge->GetPCurve(face.get(), TopAbs_REVERSED);
                if (one.IsNull() || other.IsNull() || one == other
                    || one->ParametersNb() != other->ParametersNb()) {
                    continue;
                }
                const double u = one->GetPoint(0).X();
                for (int i = 1; i + 1 < one->ParametersNb(); ++i) {
                    gp_Pnt2d& a = one->GetPoint(i);
                    gp_Pnt2d& b = other->GetPoint(i);
                    if (std::abs(a.X() - u) > std::abs(b.X() - u)) {
                        std::swap(a, b);
                    }
                }
            }
        }
    }

    // Each meshed face's points along the edges wanted: the edge's
    // parameters (its curve's, which the face's own pcurve shares) and the
    // nodes the face's algorithm gave them (initDataStructure's GetIndex:
    // a frontier node keeps its number among the triangulation's nodes). A
    // wire BRepMesh found crossing itself is left out of the face's
    // triangles, and so here.
    void keepAlong(const IMeshData_Model& model)
    {
        for (int f = 0; f < model.FacesNb(); ++f) {
            const IMeshData::IFaceHandle& face = model.GetFace(f);
            if (face->IsSet(IMeshData_Failure) || face->IsSet(IMeshData_UserBreak)
                || face->IsSet(IMeshData_Reused)) {
                continue;
            }
            const TopoDS_TShape* faceKey = face->GetFace().TShape().get();
            for (int w = 0; w < face->WiresNb(); ++w) {
                const IMeshData::IWireHandle& wire = face->GetWire(w);
                if (wire->IsSet(IMeshData_SelfIntersectingWire)) {
                    continue;
                }
                for (int e = 0; e < wire->EdgesNb(); ++e) {
                    const IMeshData::IEdgePtr& edge = wire->GetEdge(e);
                    const TopoDS_TShape* edgeKey = edge->GetEdge().TShape().get();
                    if (!wanted_->Contains(edgeKey)) {
                        continue;
                    }
                    const IMeshData::ICurveHandle& curve = edge->GetCurve();
                    const IMeshData::IPCurveHandle& pcurve =
                        edge->GetPCurve(face.get(), wire->GetEdgeOrientation(e));
                    const int n = pcurve->ParametersNb();
                    if (n < 2 || curve->ParametersNb() != n) {
                        continue;
                    }
                    EdgeNodes nodes;
                    nodes.params.reserve(size_t(n));
                    nodes.nodes.reserve(size_t(n));
                    for (int i = 0; i < n; ++i) {
                        nodes.params.push_back(curve->GetParameter(i));
                        nodes.nodes.push_back(pcurve->GetIndex(i));
                    }
                    (*along_)[{faceKey, edgeKey}] = std::move(nodes);
                }
            }
        }
    }

    const NCollection_Map<const TopoDS_TShape*>* wanted_ = nullptr;
    std::map<std::pair<const TopoDS_TShape*, const TopoDS_TShape*>, EdgeNodes>* along_ = nullptr;

    IMeshTools_Parameters staged() const
    {
        IMeshTools_Parameters p = GetParameters();
        p.InParallel = parallel_;
        return p;
    }

    bool stage(const occ::handle<IMeshTools_ModelAlgo>& algo)
    {
        if (GetModel().IsNull()) {
            return false;
        }
        return algo.IsNull() ? true : algo->Perform(GetModel(), staged(), Message_ProgressRange());
    }

    bool parallel_;
};

// Tools::getTriangulation's points and triangles of a face, FreeCAD's
// TopoShape::getDomains' Domain: none for a face without triangles.
struct Domain {
    std::vector<gp_XYZ> points;
    std::vector<std::array<uint32_t, 3>> facets;
};

void triangulationOf(const TopoDS_Face& face, Domain& domain)
{
    TopLoc_Location loc;
    occ::handle<Poly_Triangulation> tria = BRep_Tool::Triangulation(face, loc);
    if (tria.IsNull()) {
        return;
    }
    gp_Trsf transf;
    bool identity = true;
    if (!loc.IsIdentity()) {
        identity = false;
        transf = loc.Transformation();
    }
    const TopAbs_Orientation orient = face.Orientation();
    const int nodes = tria->NbNodes();
    const int triangles = tria->NbTriangles();
    domain.points.reserve(nodes);
    domain.facets.reserve(triangles);
    for (int i = 1; i <= nodes; i++) {
        gp_Pnt p = tria->Node(i);
        if (!identity) {
            p.Transform(transf);
        }
        domain.points.push_back(p.XYZ());
    }
    for (int i = 1; i <= triangles; i++) {
        int n1, n2, n3;
        tria->Triangle(i).Get(n1, n2, n3);
        --n1;
        --n2;
        --n3;
        if (orient != TopAbs_FORWARD) {
            std::swap(n1, n2);
        }
        domain.facets.push_back({uint32_t(n1), uint32_t(n2), uint32_t(n3)});
    }
}

// BRepMesh.cpp's MeshVertex: points equal only where every coordinate is.
struct MeshVertex {
    gp_XYZ p;
    std::size_t i = 0;

    bool operator<(const MeshVertex& v) const
    {
        if (p.X() != v.p.X()) {
            return p.X() < v.p.X();
        }
        if (p.Y() != v.p.Y()) {
            return p.Y() < v.p.Y();
        }
        if (p.Z() != v.p.Z()) {
            return p.Z() < v.p.Z();
        }
        return false;
    }
};

using Facet = std::array<uint32_t, 3>;

// BRepMesh.cpp's MergeVertex, line for line: points closer than
// `tolerance` in every coordinate taken as one, found by a sort with a
// comparison that is not an order (two points within the tolerance of a
// third need not be within it of each other), so which one stands for a
// cluster is whatever libc++'s std::sort leaves first. The same sort
// (libc++ 21's sort.h is libc++ 23's, FreeCAD's build's) gives the same
// answer.
class MergeVertex {
public:
    MergeVertex(std::vector<gp_XYZ> points, std::vector<Facet> faces, double tolerance)
        : points_ {std::move(points)}
        , faces_ {std::move(faces)}
        , tolerance_ {tolerance}
    {
        mapPointIndex_.resize(points_.size());
        for (std::size_t k = 0; k < mapPointIndex_.size(); ++k) {
            mapPointIndex_[k] = k;
        }
        check();
    }

    bool hasDuplicatedPoints() const { return duplicatedPoints_ > 0; }

    void mergeDuplicatedPoints()
    {
        if (!hasDuplicatedPoints()) {
            return;
        }
        for (auto& face : faces_) {
            for (auto& k : face) {
                k = uint32_t(int(mapPointIndex_[k]));
            }
        }
        std::vector<std::size_t> degree(points_.size());
        for (const auto& face : faces_) {
            degree[face[0]]++;
            degree[face[1]]++;
            degree[face[2]]++;
        }
        std::vector<std::size_t> decrements(points_.size());
        std::size_t decr = 0;
        for (std::size_t pos = 0; pos < points_.size(); pos++) {
            decrements[pos] = decr;
            if (degree[pos] == 0) {
                decr++;
            }
        }
        for (auto& face : faces_) {
            for (auto& k : face) {
                k -= uint32_t(int(decrements[k]));
            }
        }
        std::vector<gp_XYZ> kept;
        kept.reserve(points_.size() - duplicatedPoints_);
        for (std::size_t pos = 0; pos < points_.size(); ++pos) {
            if (degree[pos] > 0) {
                kept.push_back(points_[pos]);
            }
        }
        points_.swap(kept);
        mapPointIndex_.clear();
        duplicatedPoints_ = 0;
    }

    std::vector<gp_XYZ>& points() { return points_; }
    std::vector<Facet>& facets() { return faces_; }

private:
    void check()
    {
        using VertexIterator = std::vector<gp_XYZ>::const_iterator;
        const double tol3d = tolerance_;
        auto vertexLess = [tol3d](const VertexIterator& v1, const VertexIterator& v2) {
            if (std::fabs(v1->X() - v2->X()) >= tol3d) {
                return v1->X() < v2->X();
            }
            if (std::fabs(v1->Y() - v2->Y()) >= tol3d) {
                return v1->Y() < v2->Y();
            }
            if (std::fabs(v1->Z() - v2->Z()) >= tol3d) {
                return v1->Z() < v2->Z();
            }
            return false;
        };
        auto vertexEqual = [&](const VertexIterator& v1, const VertexIterator& v2) {
            if (vertexLess(v1, v2)) {
                return false;
            }
            if (vertexLess(v2, v1)) {
                return false;
            }
            return true;
        };
        std::vector<VertexIterator> vertices;
        vertices.reserve(points_.size());
        for (auto it = points_.cbegin(); it != points_.cend(); ++it) {
            vertices.push_back(it);
        }
        std::sort(vertices.begin(), vertices.end(), vertexLess);
        auto next = vertices.begin();
        while (next != vertices.end()) {
            next = std::adjacent_find(next, vertices.end(), vertexEqual);
            if (next != vertices.end()) {
                auto first = next;
                const std::size_t first_index = *first - points_.cbegin();
                ++next;
                while (next != vertices.end() && vertexEqual(*first, *next)) {
                    const std::size_t next_index = *next - points_.cbegin();
                    mapPointIndex_[next_index] = first_index;
                    ++duplicatedPoints_;
                    ++next;
                }
            }
        }
    }

    std::vector<gp_XYZ> points_;
    std::vector<Facet> faces_;
    double tolerance_ = 0.0;
    std::size_t duplicatedPoints_ = 0;
    std::vector<std::size_t> mapPointIndex_;
};

}  // namespace

namespace {

const MeshedPart& partOf(const Meshed& m, uint32_t part)
{
    if (part >= m.parts.size()) {
        throw Standard_Failure("cad-occt: no such part of what was meshed");
    }
    return m.parts[part];
}

}  // namespace

uint32_t Meshed::part_count() const
{
    return uint32_t(parts.size());
}

uint32_t Meshed::face_count(uint32_t part) const
{
    return part < parts.size() ? uint32_t(parts[part].faces.Extent()) : 0;
}

uint32_t Meshed::edge_count(uint32_t part) const
{
    return part < parts.size() ? uint32_t(parts[part].edges.Extent()) : 0;
}

FaceMesh Meshed::pack_face(uint32_t part, uint32_t face) const
{
    const MeshedPart& p = partOf(*this, part);
    FaceMesh out {};
    out.positions = std::make_unique<std::vector<float>>();
    out.normals = std::make_unique<std::vector<float>>();
    if (int(face) >= p.faces.Extent()) {
        throw Standard_Failure("cad-occt: no such face");
    }
    if (face_packed(part, face)) {
        const PackedFace& packed = packs[size_t(p.packed[face])];
        *out.positions = packed.corners->positions;
        *out.normals = packed.corners->normals;
        return out;
    }
    drawnFace(TopoDS::Face(p.faces(int(face) + 1)), *out.positions, *out.normals);
    return out;
}

bool Meshed::face_mended(uint32_t part, uint32_t face) const
{
    return part < parts.size() && face < parts[part].mended.size() && parts[part].mended[face];
}

bool Meshed::face_packed(uint32_t part, uint32_t face) const
{
    return part < parts.size() && face < parts[part].packed.size() && parts[part].packed[face] >= 0;
}

namespace {

const std::vector<float>& noFloats()
{
    static const std::vector<float> none;
    return none;
}

}  // namespace

const std::vector<float>& Meshed::packed_positions(uint32_t part, uint32_t face) const
{
    return face_packed(part, face) ? packs[size_t(parts[part].packed[face])].corners->positions : noFloats();
}

const std::vector<float>& Meshed::packed_normals(uint32_t part, uint32_t face) const
{
    return face_packed(part, face) ? packs[size_t(parts[part].packed[face])].corners->normals : noFloats();
}

namespace {

// How far `p` is from the segment `a`-`b`.
double toSegment(const gp_Pnt& p, const gp_Pnt& a, const gp_Pnt& b)
{
    const gp_XYZ ab = b.XYZ() - a.XYZ();
    const gp_XYZ ap = p.XYZ() - a.XYZ();
    const double length = ab.SquareModulus();
    if (!(length > 0.0)) {
        return ap.Modulus();
    }
    const double t = std::clamp(ap.Dot(ab) / length, 0.0, 1.0);
    return (ap - ab * t).Modulus();
}

// Halvings of a chord at most: a curve of finite turning comes within any
// tolerance long before (a chord 2^-16 of a span), and a broken one
// (a parameter running back on itself) cannot hold the polyline up.
constexpr int MOST_HALVINGS = 16;

// How far a drawn edge may stray from its curve, and turn from one chord to
// the next (radians, 0: as it will).
struct Strays {
    double limit;
    double turn = 0.0;

    // Whether a chord `length` long whose curve is `worst` from it is too
    // far off. A curve turning `a` over a chord bows out from it by a / 8 of
    // its length, so a circle has as many sides whatever its size: 0.05 mm
    // alone gave a 6 mm screw head eighteen. A corner within
    // the edge turns as much however short the chord: past a fiftieth of the
    // tolerance nobody sees it.
    bool past(double worst, double length) const
    {
        return worst > limit || (turn > 0.0 && worst > limit / 50.0 && worst > length * turn / 8.0);
    }
};

// The points to put between `p0` (at `t0`) and `p1` (at `t1`), in order,
// so that no chord strays further than `strays` lets it from the curve: the
// curve's places at a quarter, the middle and three quarters of the
// chord's parameter measured from it, and the chord halved at its middle
// where one is further, each half the same; with
// `ts`, each one's parameter too.
void halve(
    const BRepAdaptor_Curve& curve,
    const Strays& strays,
    double t0,
    const gp_Pnt& p0,
    double t1,
    const gp_Pnt& p1,
    int depth,
    std::vector<gp_Pnt>& out,
    std::vector<double>* ts = nullptr
)
{
    const double tm = 0.5 * (t0 + t1);
    if (depth >= MOST_HALVINGS || !(t0 < tm && tm < t1)) {
        return;
    }
    const gp_Pnt middle = curve.Value(tm);
    const double length = p0.Distance(p1);
    double worst = toSegment(middle, p0, p1);
    if (!strays.past(worst, length)) {
        worst = std::max(
            toSegment(curve.Value(t0 + 0.25 * (t1 - t0)), p0, p1),
            toSegment(curve.Value(t0 + 0.75 * (t1 - t0)), p0, p1)
        );
    }
    if (!strays.past(worst, length)) {
        return;
    }
    halve(curve, strays, t0, p0, tm, middle, depth + 1, out, ts);
    out.push_back(middle);
    if (ts != nullptr) {
        ts->push_back(tm);
    }
    halve(curve, strays, tm, middle, t1, p1, depth + 1, out, ts);
}

// The polyline an edge is drawn by at `deflection`; `within`, no chord
// turning more than `turn` (radians, 0: as it will).
std::unique_ptr<std::vector<float>> polylineOf(
    const TopoDS_Edge& edge,
    double deflection,
    bool within,
    double turn
)
{
    auto out = std::make_unique<std::vector<float>>();
    const double along = std::max(deflection, 1e-4);
    std::vector<gp_Pnt> points;
    // each point's parameter on the curve
    std::vector<double> params;
    try {
        BRepAdaptor_Curve curve(edge);
        GCPnts_UniformDeflection discretizer(curve, along, curve.FirstParameter(), curve.LastParameter());
        if (discretizer.IsDone() && discretizer.NbPoints() > 0) {
            for (int k = 1; k <= discretizer.NbPoints(); ++k) {
                points.push_back(discretizer.Value(k));
                params.push_back(discretizer.Parameter(k));
            }
        }
        else {
            throw Standard_Failure("Discretization of edge failed");
        }
    }
    catch (const Standard_Failure&) {
        points.clear();
        params.clear();
        try {
            BRepAdaptor_Curve curve(edge);
            points.push_back(curve.Value(curve.FirstParameter()));
            points.push_back(curve.Value(curve.LastParameter()));
            params = {curve.FirstParameter(), curve.LastParameter()};
        }
        catch (const Standard_Failure&) {
            points.clear();
            params.clear();
        }
    }
    // a degenerated edge is its vertex: FreeCAD's points can lie elsewhere,
    // BRepAdaptor_Curve taking the first curve on a surface the edge has,
    // which can be one on a surface it no longer bounds (a sphere stretched
    // by a GTransform keeps its poles' curves on the sphere it was, 4 mm
    // short of the poles): where one is further than the tolerance from
    // the vertex, every point is the vertex
    if (within && BRep_Tool::Degenerated(edge)) {
        const TopoDS_Vertex v = TopExp::FirstVertex(edge, /*CumOri=*/Standard_False);
        if (!v.IsNull()) {
            const gp_Pnt at = BRep_Tool::Pnt(v);
            const bool off =
                std::any_of(points.begin(), points.end(), [&](const gp_Pnt& q) { return q.Distance(at) > along; });
            if (off) {
                std::fill(points.begin(), points.end(), at);
            }
        }
    }
    // FreeCAD's points kept, each chord that strays halved: the limit a
    // hair over the tolerance, so a chord GCPnts sized to it exactly (a
    // circle's) is not halved for a rounding
    else if (within && points.size() >= 2) {
        try {
            BRepAdaptor_Curve curve(edge);
            const Strays strays {along * (1.0 + 1e-9), turn};
            std::vector<gp_Pnt> kept;
            kept.reserve(points.size());
            for (size_t k = 0; k + 1 < points.size(); ++k) {
                kept.push_back(points[k]);
                halve(curve, strays, params[k], points[k], params[k + 1], points[k + 1], 0, kept);
            }
            kept.push_back(points.back());
            points.swap(kept);
        }
        catch (const Standard_Failure&) {
            // the curve cannot be asked between its points: FreeCAD's
        }
    }
    out->reserve(3 * points.size());
    for (const gp_Pnt& pt : points) {
        out->push_back(float(pt.X()));
        out->push_back(float(pt.Y()));
        out->push_back(float(pt.Z()));
    }
    return out;
}

}  // namespace

std::unique_ptr<std::vector<float>> Meshed::edge_polyline(
    uint32_t part,
    uint32_t index,
    double deflection,
    bool within,
    double turn
) const
{
    const MeshedPart& p = partOf(*this, part);
    if (int(index) >= p.edges.Extent()) {
        throw Standard_Failure("cad-occt: no such edge");
    }
    return polylineOf(TopoDS::Edge(p.edges(int(index) + 1)), deflection, within, turn);
}

// One edge of a shape as the mesh draws it, not meshing the shape: where a
// pick is, known again by the app against what the view shows.
std::unique_ptr<std::vector<float>> edge_drawn(const Shape& shape, uint32_t edge, double deflection, double turn)
{
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> edges;
    TopExp::MapShapes(shape.shape, TopAbs_EDGE, edges);
    if (edge < 1 || static_cast<int>(edge) > edges.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    return polylineOf(TopoDS::Edge(edges(static_cast<int>(edge))), deflection, true, turn);
}

std::unique_ptr<std::vector<float>> Meshed::vertex_positions(uint32_t part) const
{
    auto out = std::make_unique<std::vector<float>>();
    if (part >= parts.size()) {
        return out;
    }
    const MeshedPart& p = parts[part];
    out->reserve(3 * p.vertices.Extent());
    for (int i = 1; i <= p.vertices.Extent(); ++i) {
        const gp_Pnt pt = BRep_Tool::Pnt(TopoDS::Vertex(p.vertices(i)));
        out->push_back(float(pt.X()));
        out->push_back(float(pt.Y()));
        out->push_back(float(pt.Z()));
    }
    return out;
}

// a meshed shape's box is its mesh's, as FreeCAD's BoundBox gives it
MeshBounds Meshed::bounds(uint32_t part) const
{
    const MeshedPart& p = partOf(*this, part);
    MeshBounds out {};
    out.empty = true;
    if (p.shape.IsNull()) {
        return out;
    }
    Bnd_Box box;
    BRepBndLib::Add(p.shape, box);
    box.SetGap(0.0);
    if (box.IsVoid()) {
        return out;
    }
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    out.low = {x0, y0, z0};
    out.high = {x1, y1, z1};
    out.empty = false;
    return out;
}

MergedMesh Meshed::merged(uint32_t part) const
{
    const MeshedPart& p = partOf(*this, part);
    // TopoShape::getDomains: every face the explorer meets (a face shared
    // by two shells twice), one domain each, empty where it has no mesh
    std::vector<Domain> domains;
    for (TopExp_Explorer xp(p.shape, TopAbs_FACE); xp.More(); xp.Next()) {
        domains.emplace_back();
        triangulationOf(TopoDS::Face(xp.Current()), domains.back());
    }
    // BRepMesh::getFacesFromDomains: points equal to the bit taken as one,
    // numbered as first met; a triangle with two corners on one left out
    std::size_t total = 0;
    for (const auto& d : domains) {
        total += d.facets.size();
    }
    std::vector<Facet> faces;
    faces.reserve(total);
    std::set<MeshVertex> vertices;
    auto addVertex = [&vertices](const gp_XYZ& pnt, uint32_t& pointIndex) {
        MeshVertex vertex {pnt, vertices.size()};
        auto it = vertices.insert(vertex);
        pointIndex = uint32_t(it.first->i);
    };
    for (const auto& domain : domains) {
        for (const Facet& df : domain.facets) {
            Facet face;
            addVertex(domain.points[df[0]], face[0]);
            addVertex(domain.points[df[1]], face[1]);
            addVertex(domain.points[df[2]], face[2]);
            if (face[0] != face[1] && face[1] != face[2] && face[2] != face[0]) {
                faces.push_back(face);
            }
        }
    }
    std::vector<gp_XYZ> points(vertices.size());
    for (const auto& vertex : vertices) {
        points[vertex.i] = vertex.p;
    }
    MergeVertex merge(std::move(points), std::move(faces), Precision::Confusion());
    merge.mergeDuplicatedPoints();

    MergedMesh out {};
    out.points = std::make_unique<std::vector<double>>();
    out.facets = std::make_unique<std::vector<uint32_t>>();
    out.points->reserve(3 * merge.points().size());
    for (const gp_XYZ& pt : merge.points()) {
        out.points->push_back(pt.X());
        out.points->push_back(pt.Y());
        out.points->push_back(pt.Z());
    }
    out.facets->reserve(3 * merge.facets().size());
    for (const Facet& f : merge.facets()) {
        out.facets->push_back(f[0]);
        out.facets->push_back(f[1]);
        out.facets->push_back(f[2]);
    }
    return out;
}

namespace {

// mesh_shape's work: a private copy of `shape` meshed into `out`. With
// `wanted` (the TShapes of edges of the shape), where BRepMesh put its
// points along each of them is kept too (Meshed::along), and the copy's
// TShapes by the shape's (Meshed::copies): mesh_rest's.
void meshInto(
    const TopoDS_Shape& shape,
    const MeshOptions& options,
    const CancelFlag& cancel,
    const NCollection_Map<const TopoDS_TShape*>* wanted,
    Meshed& out
)
{
    // a private copy of the topology, which meshing writes its triangles
    // into: the shape itself is never written into. Its geometry (curves,
    // surfaces) is only read, so it is shared rather than copied; what the
    // parts share is copied once, and meshed once.
    NCollection_DataMap<const TopoDS_TShape*, occ::handle<TopoDS_TShape>> made;
    const TopoDS_Shape copy = topologyCopy(shape, made);

    // Part.meshFaces' parameters (its BRepMesh_IncrementalMesh(shape,
    // tolerance, false, angle, true)): the rest OCCT's defaults, the face
    // stage ours, OCCT's own stages as asked: on its pool from as many
    // faces, or as many wires (its healer checks a face's wires for
    // crossings in parallel: a plate of 200 holes, one face, healed in 33
    // ms on one thread and 6 on the pool)
    int faces = 0;
    for (TopExp_Explorer xp(copy, TopAbs_FACE); xp.More() && faces < int(options.stages_from); xp.Next()) {
        ++faces;
    }
    int wires = 0;
    for (TopExp_Explorer xp(copy, TopAbs_WIRE); xp.More() && wires < int(options.stages_from); xp.Next()) {
        ++wires;
    }
    const bool stages = options.stages == 1
                     || (options.stages == 2
                         && (faces >= int(options.stages_from) || wires >= int(options.stages_from)));
    BRepMesh_IncrementalMesh mesher;
    mesher.SetShape(copy);
    IMeshTools_Parameters& params = mesher.ChangeParameters();
    params.Deflection = options.deflection;
    params.Angle = options.angular;
    params.Relative = false;
    params.InParallel = false;
    // the Watson algorithm FreeCAD meshes with (OCCT's default unless the
    // process's CSF_MeshAlgo says otherwise: no process-wide setting here)
    params.MeshAlgo = IMeshTools_MeshAlgoType_Watson;
    occ::handle<MeshProgress> progress = new MeshProgress(cancel);
    occ::handle<Context> context = new Context(stages);
    // the post-processor (below) writes into the faces' triangles, which are
    // then no other mesh's
    const bool freeEdges = TopExp_Explorer(copy, TopAbs_EDGE, TopAbs_FACE).More();
    context->SetFaceDiscret(new FaceStage(
        options.faces_in_parallel,
        options.pack ? &out.packs : nullptr,
        options.repair,
        &out.mends,
        options.keep && !freeEdges
    ));
    // OCCT's post-processor commits the edges' polygons (3D ones for free
    // edges, polygons on triangulation for the rest) and estimates each
    // face's deflection; each face's triangles are committed by its own
    // algorithm in the face stage. With no free edge, nothing read here
    // needs it (the faces, the merged points, the box of the faces'
    // nodes): a tenth of a body's time, and every byte is the
    // same without it. A free edge's box is its 3D polygon's.
    if (!freeEdges) {
        context->SetPostProcessor(occ::handle<IMeshTools_ModelAlgo>());
    }
    // the edges wanted, by their copies: where the face stage put their
    // points, face by face
    NCollection_Map<const TopoDS_TShape*> copied;
    if (wanted != nullptr) {
        for (NCollection_Map<const TopoDS_TShape*>::Iterator it(*wanted); it.More(); it.Next()) {
            if (const occ::handle<TopoDS_TShape>* c = made.Seek(it.Key())) {
                copied.Add(c->get());
            }
        }
        context->keep(&copied, &out.along);
    }
    mesher.Perform(context, progress->Start());
    if (cancel.is_cancelled()) {
        throw Cancelled();
    }

    auto add = [&out](const TopoDS_Shape& s) {
        out.parts.emplace_back();
        MeshedPart& p = out.parts.back();
        p.shape = s;
        TopExp::MapShapes(s, TopAbs_FACE, p.faces);
        TopExp::MapShapes(s, TopAbs_EDGE, p.edges);
        TopExp::MapShapes(s, TopAbs_VERTEX, p.vertices);
    };
    if (options.parts) {
        for (TopoDS_Iterator it(copy); it.More(); it.Next()) {
            add(it.Value());
        }
    }
    else {
        add(copy);
    }
    // the faces the repair meshed again: their triangles are their
    // TShape's, wherever a part has it
    if (options.repair) {
        NCollection_Map<const TopoDS_TShape*> mended;
        for (const TopoDS_TShape* t : out.mends) {
            if (t != nullptr) {
                mended.Add(t);
            }
        }
        for (MeshedPart& p : out.parts) {
            p.mended.assign(size_t(p.faces.Extent()), false);
            for (int f = 1; f <= p.faces.Extent(); ++f) {
                p.mended[size_t(f - 1)] = mended.Contains(p.faces(f).TShape().get());
            }
        }
    }
    // each part's face takes what the face stage packed where it is the
    // face BRepMesh met (BRepMesh meshes a face once, at the first place
    // it meets it: one shared under another place, or turned the other
    // way, is packed when asked)
    if (options.pack) {
        NCollection_DataMap<const TopoDS_TShape*, int> byFace;
        for (size_t i = 0; i < out.packs.size(); ++i) {
            if (out.packs[i].corners != nullptr) {
                byFace.Bind(out.packs[i].face.TShape().get(), int(i));
            }
        }
        for (MeshedPart& p : out.parts) {
            p.packed.assign(size_t(p.faces.Extent()), -1);
            for (int f = 1; f <= p.faces.Extent(); ++f) {
                const TopoDS_Shape& face = p.faces(f);
                if (const int* i = byFace.Seek(face.TShape().get())) {
                    if (out.packs[size_t(*i)].face.IsEqual(face)) {
                        p.packed[size_t(f - 1)] = *i;
                    }
                }
            }
        }
    }
    if (wanted != nullptr) {
        out.copies.Exchange(made);
    }
}

}  // namespace

std::unique_ptr<Meshed> mesh_shape(const Shape& shape, const MeshOptions& options, const CancelFlag& cancel)
{
    auto out = std::make_unique<Meshed>();
    if (shape.shape.IsNull()) {
        return out;
    }
    if (!(options.deflection > 0.0)) {
        throw Standard_Failure("tolerance must be positive");
    }
    if (cancel.is_cancelled()) {
        throw Cancelled();
    }
    meshInto(shape.shape, options, cancel, nullptr, *out);
    return out;
}

double mesh_work(const Shape& shape, double deflection)
{
    double work = 0.0;
    const double d = std::max(deflection, 1e-6);
    for (TopExp_Explorer xp(shape.shape, TopAbs_FACE); xp.More(); xp.Next()) {
        const TopoDS_Face& face = TopoDS::Face(xp.Current());
        Bnd_Box box;
        for (TopExp_Explorer v(face, TopAbs_VERTEX); v.More(); v.Next()) {
            box.Add(BRep_Tool::Pnt(TopoDS::Vertex(v.Current())));
        }
        const double across = box.IsVoid() ? 1.0 : std::max(std::sqrt(box.SquareExtent()) / d, 1.0);
        TopLoc_Location loc;
        const occ::handle<Geom_Surface> surface = BRep_Tool::Surface(face, loc);
        double weight = 8.0;
        if (!surface.IsNull()) {
            const occ::handle<Standard_Type>& type = surface->DynamicType();
            if (type == STANDARD_TYPE(Geom_Plane)) {
                weight = 0.05;
            }
            else if (type == STANDARD_TYPE(Geom_CylindricalSurface) || type == STANDARD_TYPE(Geom_ConicalSurface)
                     || type == STANDARD_TYPE(Geom_SphericalSurface)
                     || type == STANDARD_TYPE(Geom_ToroidalSurface)) {
                weight = 1.0;
            }
        }
        work += 1.0 + weight * across;
    }
    return work;
}

namespace {

// tessellate.py's VELARIUM_SPANS and VELARIUM_ACROSS
constexpr int VELARIUM_SPANS = 8;
constexpr double VELARIUM_ACROSS = 100.0;

// A curve on a surface FreeCAD's `face.curveOnSurface` gives back
// (Geometry2d.cpp's makeFromCurve2d): the rest it answers None for.
bool freecadCurve2d(const occ::handle<Geom2d_Curve>& c)
{
    return c->IsKind(STANDARD_TYPE(Geom2d_Parabola)) || c->IsKind(STANDARD_TYPE(Geom2d_Hyperbola))
        || c->IsKind(STANDARD_TYPE(Geom2d_Ellipse)) || c->IsKind(STANDARD_TYPE(Geom2d_Circle))
        || c->IsKind(STANDARD_TYPE(Geom2d_Line)) || c->IsKind(STANDARD_TYPE(Geom2d_BSplineCurve))
        || c->IsKind(STANDARD_TYPE(Geom2d_BezierCurve)) || c->IsKind(STANDARD_TYPE(Geom2d_TrimmedCurve));
}

// `work(k)` for each k below `count`, on Rust's workers with `parallel`
// (`run_faces`), one for every `share` of them; what one throws goes on
// from here once all are done.
template<typename Work>
class Turns final: public FaceJob {
public:
    Turns(size_t count, size_t share, const Work& work)
        : count_(count)
        , share_(share)
        , work_(work)
        , thrown_(count)
    {
    }

    size_t count() const override { return count_; }
    size_t workers() const override { return 1 + count_ / share_; }

    void face(size_t k) const override
    {
        try {
            work_(k);
        }
        catch (...) {
            thrown_[k] = std::current_exception();
        }
    }

    void rethrow() const
    {
        for (const std::exception_ptr& e : thrown_) {
            if (e) {
                std::rethrow_exception(e);
            }
        }
    }

private:
    size_t count_;
    size_t share_;
    const Work& work_;
    mutable std::vector<std::exception_ptr> thrown_;
};

template<typename Work>
void inTurn(size_t count, size_t share, bool parallel, const Work& work)
{
    const Turns<Work> turns(count, share, work);
    run_faces(turns, count, parallel && count > 1);
    turns.rethrow();
}

// The points along an edge every face beside it is meshed with, in order along it: each one's parameter and place.
struct Along {
    std::vector<double> params;
    std::vector<gp_Pnt> points;
};

// Each loop point's place beside the loops (trimOf), and whether it is one
// of its edge's own (Along), not one put between them for the face's trim.
struct Placed {
    std::vector<std::vector<gp_Pnt>> points;
    std::vector<std::vector<char>> shared;
};

// The points an edge's faces share along it: where a face
// `rest` meshed (mesh_rest) is beside it, the ones BRepMesh gave that face
// there, each where that face's triangles have it (drawnFace's place);
// else ones made once for every face along it, as its polyline is drawn
// (Meshed::edge_polyline's, within the tolerance), and beside a torus or a
// sphere turning no more than BRepMesh's edges at the angle asked too
// (as the polyline is drawn, a fillet's sphere and torus
// met in two chords a quarter turn at 0.3 mm, a band across the corner, and
// a lone sphere's rim strayed past the tolerance), its ends its vertices as
// BRepMesh's are.
class SharedEdges {
public:
    SharedEdges(
        const TopoDS_Shape& shape,
        double deflection,
        double angular,
        const NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>& faces,
        const std::vector<bool>& spline,
        const Meshed& rest
    )
        : deflection_(deflection)
        , angular_(angular)
        , faces_(faces)
        , spline_(spline)
        , rest_(rest)
    {
        TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, beside_);
    }

    // Every edge of the faces `which` (map order, 0-based) made now, side by
    // side with `parallel`: the faces then followed side by side only read
    // them.
    void make(rust::Slice<const uint32_t> which, bool parallel)
    {
        NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> wanted;
        for (uint32_t k : which) {
            if (k < uint32_t(faces_.Extent())) {
                TopExp::MapShapes(faces_(int(k) + 1), TopAbs_EDGE, wanted);
            }
        }
        std::vector<Along> made(size_t(wanted.Extent()));
        inTurn(made.size(), 4, parallel, [&](size_t k) { made[k] = of(TopoDS::Edge(wanted(int(k) + 1))); });
        for (size_t k = 0; k < made.size(); ++k) {
            made_.Bind(wanted(int(k) + 1), std::move(made[k]));
        }
    }

    // `edge`'s points (as a face holds it: its place, either way round);
    // false where it has none
    bool along(const TopoDS_Edge& edge, Along& out) const
    {
        const Along* known = made_.Seek(edge);
        out = known != nullptr ? *known : of(edge);
        return !out.params.empty();
    }

    // the faces sharing an edge with `face` (map order, 0-based)
    std::vector<uint32_t> neighbours(const TopoDS_Face& face) const
    {
        std::set<uint32_t> out;
        for (TopExp_Explorer xp(face, TopAbs_EDGE); xp.More(); xp.Next()) {
            if (const NCollection_List<TopoDS_Shape>* faces = beside_.Seek(xp.Current())) {
                for (NCollection_List<TopoDS_Shape>::Iterator it(*faces); it.More(); it.Next()) {
                    const int index = faces_.FindIndex(it.Value());
                    if (index > 0 && !it.Value().IsSame(face)) {
                        out.insert(uint32_t(index - 1));
                    }
                }
            }
        }
        return {out.begin(), out.end()};
    }

private:
    // `edge`'s points, in order along it; none where it has none
    Along of(const TopoDS_Edge& edge) const
    {
        Along a;
        if (!meshed(edge, a) && !own(edge, a)) {
            a = Along();
        }
        if (a.params.size() >= 2 && a.params.front() > a.params.back()) {
            std::reverse(a.params.begin(), a.params.end());
            std::reverse(a.points.begin(), a.points.end());
        }
        return a;
    }

    // BRepMesh's points for a face beside `edge` that it meshed
    bool meshed(const TopoDS_Edge& edge, Along& out) const
    {
        const NCollection_List<TopoDS_Shape>* faces = beside_.Seek(edge);
        const occ::handle<TopoDS_TShape>* edgeCopy = rest_.copies.Seek(edge.TShape().get());
        if (faces == nullptr || edgeCopy == nullptr) {
            return false;
        }
        for (NCollection_List<TopoDS_Shape>::Iterator it(*faces); it.More(); it.Next()) {
            const int index = faces_.FindIndex(it.Value());
            if (index == 0 || spline_[size_t(index - 1)]) {
                continue;
            }
            const occ::handle<TopoDS_TShape>* faceCopy = rest_.copies.Seek(it.Value().TShape().get());
            if (faceCopy == nullptr) {
                continue;
            }
            const auto found = rest_.along.find({faceCopy->get(), edgeCopy->get()});
            if (found == rest_.along.end()) {
                continue;
            }
            // the face as the copy holds it, where it is: its triangles'
            // nodes placed as drawnFace places them, to the bit
            TopoDS_Face placed = TopoDS::Face(it.Value());
            placed.TShape(*faceCopy);
            TopLoc_Location loc;
            const occ::handle<Poly_Triangulation> mesh = BRep_Tool::Triangulation(placed, loc);
            if (mesh.IsNull()) {
                continue;
            }
            const gp_Trsf place = loc.Transformation();
            const EdgeNodes& nodes = found->second;
            Along a;
            bool whole = true;
            for (size_t i = 0; i < nodes.nodes.size() && whole; ++i) {
                const int n = nodes.nodes[i];
                if (n < 1 || n > mesh->NbNodes()) {
                    whole = false;
                    break;
                }
                gp_Pnt p = mesh->Node(n);
                if (!loc.IsIdentity()) {
                    p.Transform(place);
                }
                a.params.push_back(nodes.params[i]);
                a.points.push_back(p);
            }
            if (whole && a.params.size() >= 2) {
                out = std::move(a);
                return true;
            }
        }
        return false;
    }

    // whether a face along `edge` is on a torus or a sphere (Velarium's
    // with `tori`)
    bool besideRound(const TopoDS_Edge& edge) const
    {
        const NCollection_List<TopoDS_Shape>* faces = beside_.Seek(edge);
        if (faces == nullptr) {
            return false;
        }
        for (NCollection_List<TopoDS_Shape>::Iterator it(*faces); it.More(); it.Next()) {
            const GeomAbs_SurfaceType type = BRepAdaptor_Surface(TopoDS::Face(it.Value())).GetType();
            if (type == GeomAbs_Torus || type == GeomAbs_Sphere) {
                return true;
            }
        }
        return false;
    }

    // points made for every face along `edge`
    bool own(const TopoDS_Edge& edge, Along& out) const
    {
        const double along = std::max(deflection_, 1e-4);
        TopoDS_Vertex first, last;
        TopExp::Vertices(edge, first, last);
        if (BRep_Tool::Degenerated(edge)) {
            double t0 = 0.0, t1 = 0.0;
            BRep_Tool::Range(edge, t0, t1);
            if (first.IsNull() || !(t0 < t1)) {
                return false;
            }
            const gp_Pnt at = BRep_Tool::Pnt(first);
            out.params = {t0, t1};
            out.points = {at, at};
            return true;
        }
        try {
            BRepAdaptor_Curve curve(edge);
            std::vector<double> ts;
            std::vector<gp_Pnt> ps;
            if (besideRound(edge)) {
                // BRepMesh_CurveTessellator's: the angle and the tolerance
                GCPnts_TangentialDeflection discretizer(
                    curve, curve.FirstParameter(), curve.LastParameter(), angular_, along, 2);
                for (int k = 1; k <= discretizer.NbPoints(); ++k) {
                    ts.push_back(discretizer.Parameter(k));
                    ps.push_back(discretizer.Value(k));
                }
            }
            else {
                GCPnts_UniformDeflection discretizer(curve, along, curve.FirstParameter(), curve.LastParameter());
                if (discretizer.IsDone()) {
                    for (int k = 1; k <= discretizer.NbPoints(); ++k) {
                        ts.push_back(discretizer.Parameter(k));
                        ps.push_back(discretizer.Value(k));
                    }
                }
            }
            if (ts.size() < 2) {
                return false;
            }
            const Strays strays {along * (1.0 + 1e-9)};
            Along a;
            for (size_t k = 0; k < ts.size(); ++k) {
                const double t = ts[k];
                const gp_Pnt p = ps[k];
                if (k > 0) {
                    // copies: halve adds to the vectors they are in
                    const double t0 = a.params.back();
                    const gp_Pnt p0 = a.points.back();
                    halve(curve, strays, t0, p0, t, p, 0, a.points, &a.params);
                }
                a.params.push_back(t);
                a.points.push_back(p);
            }
            if (!first.IsNull()) {
                a.points.front() = BRep_Tool::Pnt(first);
            }
            if (!last.IsNull()) {
                a.points.back() = BRep_Tool::Pnt(last);
            }
            out = std::move(a);
            return true;
        }
        catch (const Standard_Failure&) {
            return false;
        }
    }

    double deflection_;
    double angular_;
    const NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>& faces_;
    const std::vector<bool>& spline_;
    const Meshed& rest_;
    NCollection_IndexedDataMap<TopoDS_Shape, NCollection_List<TopoDS_Shape>, TopTools_ShapeMapHasher> beside_;
    NCollection_DataMap<TopoDS_Shape, Along, TopTools_ShapeMapHasher> made_;
};

// An edge's points in a face's loop: the ones its faces share (`a`), and
// between them the face's own for its trim (`own`, parameters on the
// edge, in order), each on the straight line between the shared ones
// either side, as the face beside it has its edge.
void between(
    const Along& a,
    const std::vector<double>& own,
    std::vector<double>& ts,
    std::vector<gp_Pnt>& at,
    std::vector<char>& shared
)
{
    const size_t n = a.params.size();
    const double near = 1e-9 * std::abs(a.params.back() - a.params.front());
    size_t k = 0;
    for (size_t i = 0; i < n; ++i) {
        ts.push_back(a.params[i]);
        at.push_back(a.points[i]);
        shared.push_back(1);
        if (i + 1 == n) {
            break;
        }
        const double t0 = a.params[i], t1 = a.params[i + 1];
        while (k < own.size() && own[k] <= t0 + near) {
            ++k;
        }
        for (; k < own.size() && own[k] < t1 - near; ++k) {
            const double s = (own[k] - t0) / (t1 - t0);
            const gp_Pnt p(a.points[i].XYZ() + s * (a.points[i + 1].XYZ() - a.points[i].XYZ()));
            // none on one place with a shared one (as near as Velarium's
            // and drawnFace's two corners on one place)
            if (p.Distance(a.points[i]) <= 10.0 * Precision::Confusion()
                || p.Distance(a.points[i + 1]) <= 10.0 * Precision::Confusion()) {
                continue;
            }
            ts.push_back(own[k]);
            at.push_back(p);
            shared.push_back(0);
        }
    }
}

// The loops that trim `face` on its surface `srf`, as velarium.py's
// `_trim` finds them through FreeCAD's API: each wire (`face.Wires`) its
// edges in turn (`wire.OrderedEdges`: BRepTools_WireExplorer without the
// face), each edge its curve on the face (`face.curveOnSurface`) at twice
// as many points as its own discretizing at the tolerance and two more
// (`Edge.discretize(Deflection=)`, 8 where that fails), spaced evenly by
// length (`Curve2d.discretize(Number=)`: GCPnts_UniformAbscissa), turned
// where the edge is; each edge running on from where the last ended, its
// first point left out. False where the kernel's gives None (or raises).
// With `edges`, each edge's points the ones its faces
// share, the face's own put between them, and each point's place in
// `placed`.
// `span` is the surface's widest parameter range (a net's), the loops'
// ends a millionth of it apart at most; with `lenient` (the engine's own
// faces), or where the surface puts them no further apart
// than their vertex's tolerance (a fillet's sphere whose loose edges' curves
// on it end 2.6e-5 apart, the vertex's tolerance 2.7e-4 mm).
bool trimOf(const TopoDS_Face& face, double span, double tolerance, bool lenient,
            std::vector<std::vector<gp_XY>>& loops, const SharedEdges* edges = nullptr, Placed* placed = nullptr)
{
    const double near = 1e-6 * span;
    std::unique_ptr<BRepAdaptor_Surface> surface;
    // whether two loop points `a` and `b` meeting at the vertex `edges`
    // share are one as the surface places them
    const auto meet = [&](const gp_XY& a, const gp_XY& b, const TopoDS_Edge& before, const TopoDS_Edge& after) {
        // never a whole turn round: the same place in 3D a period apart
        if (!lenient || std::hypot(a.X() - b.X(), a.Y() - b.Y()) > 1e-3 * span) {
            return false;
        }
        TopoDS_Vertex v;
        if (!TopExp::CommonVertex(before, after, v)) {
            return false;
        }
        if (surface == nullptr) {
            surface = std::make_unique<BRepAdaptor_Surface>(face);
        }
        return surface->Value(a.X(), a.Y()).Distance(surface->Value(b.X(), b.Y())) <= BRep_Tool::Tolerance(v);
    };
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> wires;
    TopExp::MapShapes(face, TopAbs_WIRE, wires);
    for (int w = 1; w <= wires.Extent(); ++w) {
        std::vector<gp_XY> ring;
        std::vector<gp_Pnt> ringAt;
        std::vector<char> ringShared;
        TopoDS_Edge before;
        for (BRepTools_WireExplorer xp(TopoDS::Wire(wires(w))); xp.More(); xp.Next()) {
            const TopoDS_Edge& edge = xp.Current();
            double first = 0.0, last = 0.0;
            const occ::handle<Geom2d_Curve> pcurve = BRep_Tool::CurveOnSurface(edge, face, first, last);
            if (pcurve.IsNull() || !freecadCurve2d(pcurve)) {
                return false;
            }
            int count = 8;
            try {
                BRepAdaptor_Curve curve(edge);
                GCPnts_UniformDeflection along(curve, tolerance, curve.FirstParameter(), curve.LastParameter());
                if (along.IsDone() && along.NbPoints() > 0) {
                    count = 2 * along.NbPoints() + 2;
                }
            }
            catch (const Standard_Failure&) {
            }
            const occ::handle<Geom2d_Curve> copy = occ::down_cast<Geom2d_Curve>(pcurve->Copy());
            Geom2dAdaptor_Curve adapt(copy);
            GCPnts_UniformAbscissa even;
            even.Initialize(adapt, std::max(count, 4), first, last);
            if (!even.IsDone() || even.NbPoints() <= 0) {
                return false;
            }
            std::vector<double> ts;
            ts.reserve(size_t(even.NbPoints()));
            for (int k = 1; k <= even.NbPoints(); ++k) {
                ts.push_back(even.Parameter(k));
            }
            std::vector<gp_Pnt> at;
            std::vector<char> shared;
            if (edges != nullptr) {
                Along a;
                if (!edges->along(edge, a)) {
                    return false;
                }
                std::vector<double> own;
                own.swap(ts);
                between(a, own, ts, at, shared);
            }
            std::vector<gp_XY> points;
            points.reserve(ts.size());
            for (double t : ts) {
                points.push_back(adapt.Value(t).XY());
            }
            if (edge.Orientation() == TopAbs_REVERSED) {
                std::reverse(points.begin(), points.end());
                std::reverse(at.begin(), at.end());
                std::reverse(shared.begin(), shared.end());
            }
            if (!ring.empty()) {
                if (std::hypot(points[0].X() - ring.back().X(), points[0].Y() - ring.back().Y()) > near
                    && !meet(ring.back(), points[0], before, edge)) {
                    return false;
                }
                points.erase(points.begin());
                if (edges != nullptr) {
                    at.erase(at.begin());
                    shared.erase(shared.begin());
                }
            }
            ring.insert(ring.end(), points.begin(), points.end());
            ringAt.insert(ringAt.end(), at.begin(), at.end());
            ringShared.insert(ringShared.end(), shared.begin(), shared.end());
            before = edge;
        }
        if (ring.size() < 3) {
            return false;
        }
        loops.push_back(std::move(ring));
        if (placed != nullptr) {
            placed->points.push_back(std::move(ringAt));
            placed->shared.push_back(std::move(ringShared));
        }
    }
    return true;
}

// Each loop moved by whole periods into `net`'s span where its middle
// lies outside.
void intoSpan(const occ::handle<Geom_BSplineSurface>& net, std::vector<std::vector<gp_XY>>& loops)
{
    double u0, u1, v0, v1;
    net->Bounds(u0, u1, v0, v1);
    const double near = 1e-6 * std::max(u1 - u0, v1 - v0);
    const double spans[2][2] = {{u0, u1}, {v0, v1}};
    for (std::vector<gp_XY>& ring : loops) {
        for (int axis = 0; axis < 2; ++axis) {
            double lo = ring[0].Coord(axis + 1), hi = lo;
            for (const gp_XY& p : ring) {
                lo = std::min(lo, p.Coord(axis + 1));
                hi = std::max(hi, p.Coord(axis + 1));
            }
            const double mid = 0.5 * (lo + hi);
            const double from = spans[axis][0], to = spans[axis][1];
            if (from - near <= mid && mid <= to + near) {
                continue;
            }
            const double period = to - from;
            const double shift = -std::floor((mid - from) / period) * period;
            for (gp_XY& p : ring) {
                p.SetCoord(axis + 1, p.Coord(axis + 1) + shift);
            }
        }
    }
}

// Begins periodic `net`'s span in `axis` (0 u, 1 v) in the gap the face
// trimmed by `loops` leaves round the period, at the knot nearest the
// gap's middle (one inserted there where none is in the gap), so that
// made non-periodic it holds the whole face. A face across where the span
// began (refine's one face of two across a closed surface's seam) lay partly outside it, and Velarium left that part
// unmeshed: holes beside the old seam. A face within one span, whole
// periods on, leaves it as it was; false where the face leaves no gap.
bool spanAround(const occ::handle<Geom_BSplineSurface>& net, int axis,
                const std::vector<std::vector<gp_XY>>& loops)
{
    const bool u = axis == 0;
    const auto count = [&] { return u ? net->NbUKnots() : net->NbVKnots(); };
    const auto knot = [&](int i) { return u ? net->UKnot(i) : net->VKnot(i); };
    const double first = knot(1);
    const double period = knot(count()) - first;
    const double near = 1e-9 * period;
    // the widest loop's: the outer one, which holds the others
    double lo = 0.0, hi = -1.0;
    for (const std::vector<gp_XY>& ring : loops) {
        double a = ring[0].Coord(axis + 1), b = a;
        for (const gp_XY& p : ring) {
            a = std::min(a, p.Coord(axis + 1));
            b = std::max(b, p.Coord(axis + 1));
        }
        if (b - a > hi - lo) {
            lo = a;
            hi = b;
        }
    }
    const double start = first + std::floor((lo - first + near) / period) * period;
    if (hi <= start + period + near) {
        return true;
    }
    const double gap = period - (hi - lo);
    if (gap <= 2.0 * near) {
        return false;
    }
    // how far past the face's end a parameter is, round the period
    const auto past = [&](double x) { return x - hi - std::floor((x - hi) / period) * period; };
    int best = 0;
    for (int i = 1; i < count(); ++i) {
        const double t = past(knot(i));
        if (t > near && t < gap - near
            && (best == 0 || std::abs(t - 0.5 * gap) < std::abs(past(knot(best)) - 0.5 * gap))) {
            best = i;
        }
    }
    if (best == 0) {
        const double middle = hi + 0.5 * gap;
        const double at = middle - std::floor((middle - first) / period) * period;
        if (u) {
            net->InsertUKnot(at, 1, near);
        }
        else {
            net->InsertVKnot(at, 1, near);
        }
        for (int i = 1; i <= count() && best == 0; ++i) {
            if (std::abs(knot(i) - at) <= near) {
                best = i;
            }
        }
        if (best == 0) {
            return false;
        }
    }
    if (u) {
        net->SetUOrigin(best);
    }
    else {
        net->SetVOrigin(best);
    }
    return true;
}

// tessellate.py's _ours and velarium.py's mesh_face up to the call: false
// where Velarium is not asked (another surface, few spans and small) or
// the kernel gives up before asking it. With `edges`, the loops' points
// along each edge the ones its faces share, and their places.
// tessellate.py's _ours: a face on a B-spline surface of 8 knot spans or
// more, or 100 tolerances across; its surface, the face's place applied.
// The B-spline under an offset face (an Offset Surface's, Thicken's: OCCT's
// Geom_OffsetSurface keeps its basis's parameters), the face's place
// applied, and how far the face is from it along its normal; null where the
// basis is not a B-spline. `BRep_Tool::Surface` transforms a copy as OCCT
// transforms an offset surface (the basis moved, the distance times the
// scale), so the two are what the face's points are worked from.
occ::handle<Geom_BSplineSurface> offsetBasis(const TopoDS_Face& face, double& offset)
{
    occ::handle<Geom_Surface> s = BRep_Tool::Surface(face);
    for (occ::handle<Geom_RectangularTrimmedSurface> t = occ::down_cast<Geom_RectangularTrimmedSurface>(s);
         !t.IsNull(); t = occ::down_cast<Geom_RectangularTrimmedSurface>(s)) {
        s = t->BasisSurface();
    }
    const occ::handle<Geom_OffsetSurface> o = occ::down_cast<Geom_OffsetSurface>(s);
    if (o.IsNull()) {
        return nullptr;
    }
    occ::handle<Geom_Surface> b = o->BasisSurface();
    for (occ::handle<Geom_RectangularTrimmedSurface> t = occ::down_cast<Geom_RectangularTrimmedSurface>(b);
         !t.IsNull(); t = occ::down_cast<Geom_RectangularTrimmedSurface>(b)) {
        b = t->BasisSurface();
    }
    offset = o->Offset();
    return occ::down_cast<Geom_BSplineSurface>(b);
}

// Whether Velarium meshes `face`: on a B-spline of VELARIUM_SPANS spans or
// VELARIUM_ACROSS tolerances across; with `offsets`, an offset of one too
// (the engine's: OCCT's mesher spent half a second on a wing skin's
// offset), `srf` then the basis and `offset` how far the face is from it
// (0 on a B-spline itself).
bool oursFace(const TopoDS_Face& face, double deflection, occ::handle<Geom_BSplineSurface>& srf,
              bool offsets = false, double* offset = nullptr)
{
    // `face.Surface`: the adaptor's B-spline, the face's place applied
    BRepAdaptor_Surface adapt(face);
    if (offset != nullptr) {
        *offset = 0.0;
    }
    if (adapt.GetType() == GeomAbs_BSplineSurface) {
        srf = adapt.BSpline();
    }
    else if (offsets && adapt.GetType() == GeomAbs_OffsetSurface) {
        double d = 0.0;
        srf = offsetBasis(face, d);
        if (!(std::abs(d) > 0.0) || !std::isfinite(d)) {
            return false;
        }
        if (offset != nullptr) {
            *offset = d;
        }
    }
    else {
        return false;
    }
    if (srf.IsNull()) {
        return false;
    }
    if ((srf->NbUKnots() - 1) * (srf->NbVKnots() - 1) >= VELARIUM_SPANS) {
        return true;
    }
    // `face.BoundBox.DiagonalLength` (TopoShape::getBoundBox, BoundBox3d's)
    Bnd_Box box;
    BRepBndLib::Add(face, box);
    box.SetGap(0.0);
    if (box.IsVoid()) {
        return false;
    }
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    const double diagonal =
        std::sqrt(((x1 - x0) * (x1 - x0)) + ((y1 - y0) * (y1 - y0)) + ((z1 - z0) * (z1 - z0)));
    return diagonal >= VELARIUM_ACROSS * deflection;
}

// The torus or sphere `face` is on, its place applied, where it is on one:
// a fillet's, round a curved edge or at a corner, as
// SplineFaceData holds it (kind 4 a torus, 3 a sphere; its frame and
// radii). OCCT's mesher grids every torus some sixty by sixty whatever its
// size (BRepMesh_TorusRangeSplitter holds a cell's sides within five to one
// of each other), eight thousand triangles a face, three quarters of the
// fillet matrix's meshing, and a rounded box's corner a thousand;
// Velarium cuts each as its curvature asks.
bool elementaryOf(const TopoDS_Face& face, SplineFaceData* out)
{
    BRepAdaptor_Surface adapt(face);
    gp_Ax3 at;
    uint8_t kind = 0;
    double r1 = 0.0, r2 = 0.0;
    if (adapt.GetType() == GeomAbs_Torus) {
        const gp_Torus torus = adapt.Torus();
        at = torus.Position();
        kind = 4;
        r1 = torus.MajorRadius();
        r2 = torus.MinorRadius();
    }
    else if (adapt.GetType() == GeomAbs_Sphere) {
        const gp_Sphere sphere = adapt.Sphere();
        at = sphere.Position();
        kind = 3;
        r1 = sphere.Radius();
    }
    else {
        return false;
    }
    if (!(r1 > 0.0) || (kind == 4 && !(r2 > 0.0))) {
        return false;
    }
    if (out != nullptr) {
        const gp_Pnt& o = at.Location();
        const gp_Dir& x = at.XDirection();
        const gp_Dir& y = at.YDirection();
        const gp_Dir& z = at.Direction();
        const double frame[12] = {o.X(), o.Y(), o.Z(), x.X(), x.Y(), x.Z(),
                                  y.X(), y.Y(), y.Z(), z.X(), z.Y(), z.Z()};
        for (size_t k = 0; k < 12; ++k) {
            out->frame[k] = frame[k];
        }
        out->kind = kind;
        out->r1 = r1;
        out->r2 = r2;
    }
    return true;
}

// Whether `face` is Velarium's to mesh: oursFace's, or with `tori` on a
// torus or a sphere whose trim can be followed. A face given back once the
// faces beside it took points of their own along the edges between (a
// sphere whose trim did not close) was meshed by BRepMesh on its own
// points there, and the drawing was open along them.
bool takenFace(const TopoDS_Face& face, double deflection, bool offsets, bool tori)
{
    occ::handle<Geom_BSplineSurface> srf;
    if (oursFace(face, deflection, srf, offsets)) {
        return true;
    }
    if (!tori || !elementaryOf(face, nullptr)) {
        return false;
    }
    std::vector<std::vector<gp_XY>> loops;
    return trimOf(face, 2.0 * M_PI, deflection, true, loops);
}

// The loops, and with `placed` their points' places, into `out`.
void packLoops(const std::vector<std::vector<gp_XY>>& loops, const Placed& placed, SplineFaceData& out)
{
    for (const std::vector<gp_XY>& ring : loops) {
        out.loop_points.push_back(uint32_t(ring.size()));
        for (const gp_XY& p : ring) {
            out.loops.push_back(p.X());
            out.loops.push_back(p.Y());
        }
    }
    for (size_t k = 0; k < placed.points.size(); ++k) {
        for (size_t i = 0; i < placed.points[k].size(); ++i) {
            const gp_Pnt& p = placed.points[k][i];
            out.points.push_back(p.X());
            out.points.push_back(p.Y());
            out.points.push_back(p.Z());
            out.shared.push_back(uint8_t(placed.shared[k][i]));
        }
    }
}

// A face on a torus or sphere as Velarium takes it: the surface itself, in
// its own parameters (the pcurves' with no change: its points are worked
// where the loops are, whole turns on or not).
bool elementaryFace(const TopoDS_Face& face, double deflection, SplineFaceData& out, const SharedEdges* edges)
{
    if (!elementaryOf(face, &out)) {
        return false;
    }
    std::vector<std::vector<gp_XY>> loops;
    Placed placed;
    if (!trimOf(face, 2.0 * M_PI, deflection, true, loops, edges, edges != nullptr ? &placed : nullptr)) {
        out.kind = 0;
        return false;
    }
    packLoops(loops, placed, out);
    out.reversed = face.Orientation() == TopAbs_REVERSED;
    out.offset = 0.0;
    return true;
}

bool splineFace(const TopoDS_Face& face, double deflection, bool offsets, bool tori, SplineFaceData& out,
                const SharedEdges* edges = nullptr)
{
    occ::handle<Geom_BSplineSurface> srf;
    double offset = 0.0;
    try {
        if (!oursFace(face, deflection, srf, offsets, &offset)) {
            return tori && elementaryFace(face, deflection, out, edges);
        }
        std::vector<std::vector<gp_XY>> loops;
        Placed placed;
        double u0, u1, v0, v1;
        srf->Bounds(u0, u1, v0, v1);
        if (!trimOf(face, std::max(u1 - u0, v1 - v0), deflection, false, loops, edges,
                    edges != nullptr ? &placed : nullptr)) {
            return false;
        }
        occ::handle<Geom_BSplineSurface> net = srf;
        if (srf->IsUPeriodic() || srf->IsVPeriodic()) {
            net = occ::down_cast<Geom_BSplineSurface>(srf->Copy());
            if (net->IsUPeriodic()) {
                if (!spanAround(net, 0, loops)) {
                    return false;
                }
                net->SetUNotPeriodic();
            }
            if (net->IsVPeriodic()) {
                if (!spanAround(net, 1, loops)) {
                    return false;
                }
                net->SetVNotPeriodic();
            }
        }
        intoSpan(net, loops);
        out.degree_u = uint32_t(net->UDegree());
        out.degree_v = uint32_t(net->VDegree());
        for (int i = 1; i <= net->NbUKnots(); ++i) {
            for (int m = 0; m < net->UMultiplicity(i); ++m) {
                out.knots_u.push_back(net->UKnot(i));
            }
        }
        for (int j = 1; j <= net->NbVKnots(); ++j) {
            for (int m = 0; m < net->VMultiplicity(j); ++m) {
                out.knots_v.push_back(net->VKnot(j));
            }
        }
        const bool rational = net->IsURational() || net->IsVRational();
        for (int i = 1; i <= net->NbUPoles(); ++i) {
            for (int j = 1; j <= net->NbVPoles(); ++j) {
                const gp_Pnt& p = net->Pole(i, j);
                out.poles.push_back(p.X());
                out.poles.push_back(p.Y());
                out.poles.push_back(p.Z());
                if (rational) {
                    out.weights.push_back(net->Weight(i, j));
                }
            }
        }
        packLoops(loops, placed, out);
        out.reversed = face.Orientation() == TopAbs_REVERSED;
        out.offset = offset;
        return true;
    }
    catch (const Standard_Failure&) {
        return false;
    }
}

}  // namespace

rust::Vec<SplineFaceData> spline_faces(const Shape& shape, double deflection, bool offsets, bool tori)
{
    rust::Vec<SplineFaceData> out;
    if (shape.shape.IsNull() || !(deflection > 0.0)) {
        return out;
    }
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    for (int i = 1; i <= faces.Extent(); ++i) {
        SplineFaceData data {};
        if (splineFace(TopoDS::Face(faces(i)), deflection, offsets, tori, data)) {
            data.face = uint32_t(i - 1);
            out.push_back(std::move(data));
        }
    }
    return out;
}

std::unique_ptr<Meshed> mesh_rest(
    const Shape& shape,
    rust::Slice<const uint32_t> skip,
    const MeshOptions& options,
    const CancelFlag& cancel
)
{
    auto out = std::make_unique<Meshed>();
    if (shape.shape.IsNull()) {
        return out;
    }
    if (!(options.deflection > 0.0)) {
        throw Standard_Failure("tolerance must be positive");
    }
    if (cancel.is_cancelled()) {
        throw Cancelled();
    }
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    std::vector<bool> left(size_t(faces.Extent()), false);
    for (uint32_t k : skip) {
        if (k < left.size()) {
            left[k] = true;
        }
    }
    // faces_but's compound, and the edges of the faces left out
    BRep_Builder builder;
    TopoDS_Compound compound;
    builder.MakeCompound(compound);
    NCollection_Map<const TopoDS_TShape*> wanted;
    for (int i = 1; i <= faces.Extent(); ++i) {
        if (!left[size_t(i - 1)]) {
            builder.Add(compound, faces(i));
            continue;
        }
        for (TopExp_Explorer xp(faces(i), TopAbs_EDGE); xp.More(); xp.Next()) {
            wanted.Add(xp.Current().TShape().get());
        }
    }
    meshInto(compound, options, cancel, &wanted, *out);
    return out;
}

rust::Vec<SplineFaceData> shared_spline_faces(
    const Shape& shape,
    double deflection,
    double angular,
    rust::Slice<const uint32_t> which,
    const Meshed& rest,
    bool offsets,
    bool tori,
    bool parallel
)
{
    rust::Vec<SplineFaceData> out;
    if (shape.shape.IsNull() || !(deflection > 0.0)) {
        return out;
    }
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    std::vector<bool> spline(size_t(faces.Extent()), false);
    for (uint32_t k : which) {
        if (k < spline.size()) {
            spline[k] = true;
        }
    }
    SharedEdges edges(shape.shape, deflection, angular, faces, spline, rest);
    // each face's trim followed side by side: its curves on the surface
    // spaced evenly by length took a third of a big assembly's meshing, one
    // face after another
    edges.make(which, parallel);
    std::vector<std::unique_ptr<SplineFaceData>> made(which.size());
    inTurn(made.size(), 1, parallel, [&](size_t i) {
        const uint32_t k = which[i];
        if (k >= spline.size()) {
            return;
        }
        const TopoDS_Face& face = TopoDS::Face(faces(int(k) + 1));
        auto data = std::make_unique<SplineFaceData>();
        if (splineFace(face, deflection, offsets, tori, *data, &edges)) {
            data->face = k;
            for (uint32_t n : edges.neighbours(face)) {
                data->neighbours.push_back(n);
            }
            made[i] = std::move(data);
        }
    });
    for (std::unique_ptr<SplineFaceData>& data : made) {
        if (data != nullptr) {
            out.push_back(std::move(*data));
        }
    }
    return out;
}

rust::Vec<uint32_t> spline_candidates(const Shape& shape, double deflection, bool offsets, bool tori, bool parallel)
{
    rust::Vec<uint32_t> out;
    if (shape.shape.IsNull() || !(deflection > 0.0)) {
        return out;
    }
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    std::vector<char> taken(size_t(faces.Extent()), 0);
    inTurn(taken.size(), 8, parallel, [&](size_t k) {
        try {
            taken[k] = takenFace(TopoDS::Face(faces(int(k) + 1)), deflection, offsets, tori) ? 1 : 0;
        }
        catch (const Standard_Failure&) {
        }
    });
    for (size_t k = 0; k < taken.size(); ++k) {
        if (taken[k]) {
            out.push_back(uint32_t(k));
        }
    }
    return out;
}

std::unique_ptr<Shape> faces_but(const Shape& shape, rust::Slice<const uint32_t> skip)
{
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    std::vector<bool> left(size_t(faces.Extent()), false);
    for (uint32_t k : skip) {
        if (k < left.size()) {
            left[k] = true;
        }
    }
    BRep_Builder builder;
    TopoDS_Compound compound;
    builder.MakeCompound(compound);
    for (int i = 1; i <= faces.Extent(); ++i) {
        if (!left[size_t(i - 1)]) {
            builder.Add(compound, faces(i));
        }
    }
    auto out = std::make_unique<Shape>();
    out->shape = compound;
    return out;
}

std::unique_ptr<Meshed> index_shape(const Shape& shape)
{
    auto out = std::make_unique<Meshed>();
    if (shape.shape.IsNull()) {
        return out;
    }
    out->parts.emplace_back();
    MeshedPart& p = out->parts.back();
    p.shape = shape.shape;
    TopExp::MapShapes(p.shape, TopAbs_FACE, p.faces);
    TopExp::MapShapes(p.shape, TopAbs_EDGE, p.edges);
    TopExp::MapShapes(p.shape, TopAbs_VERTEX, p.vertices);
    return out;
}

uint32_t Meshed::triangle_count(uint32_t part) const
{
    if (part >= parts.size()) {
        return 0;
    }
    const MeshedPart& p = parts[part];
    uint64_t n = 0;
    for (int i = 1; i <= p.faces.Extent(); ++i) {
        TopLoc_Location loc;
        const occ::handle<Poly_Triangulation> t = BRep_Tool::Triangulation(TopoDS::Face(p.faces(i)), loc);
        if (!t.IsNull()) {
            n += uint64_t(t->NbTriangles());
        }
    }
    return uint32_t(std::min<uint64_t>(n, UINT32_MAX));
}

std::unique_ptr<Shape> read_freecad_binary(rust::Slice<const uint8_t> bytes)
{
    struct SliceBuf: std::streambuf {
        SliceBuf(const uint8_t* data, size_t size)
        {
            char* p = reinterpret_cast<char*>(const_cast<uint8_t*>(data));
            setg(p, p, p + size);
        }
    };
    SliceBuf buf(bytes.data(), bytes.size());
    std::istream in(&buf);
    // TopoShape::importBinary
    BinTools_ShapeSet set;
    set.Read(in);
    int shapeId = 0, locId = 0, orient = 0;
    BinTools::GetInteger(in, shapeId);
    if (in.fail() || shapeId <= 0 || shapeId > set.NbShapes()) {
        throw Standard_Failure("cad-occt: not a shape in FreeCAD's binary BRep");
    }
    BinTools::GetInteger(in, locId);
    BinTools::GetInteger(in, orient);
    if (in.fail()) {
        throw Standard_Failure("cad-occt: the shape's bytes end too soon");
    }
    auto out = std::make_unique<Shape>();
    out->shape = set.Shape(shapeId);
    out->shape.Location(set.Locations().Location(locId));
    out->shape.Orientation(static_cast<TopAbs_Orientation>(orient));
    return out;
}

}  // namespace cad_occt
