// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The triangles made of faces lately, kept for the next mesh (kept_faces.h).
#include "kept_faces.h"

#include <cstring>
#include <iterator>
#include <list>
#include <mutex>
#include <unordered_map>
#include <utility>

#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Geom_Surface.hxx>
#include <IMeshData_Curve.hxx>
#include <IMeshData_Edge.hxx>
#include <IMeshData_PCurve.hxx>
#include <IMeshData_Wire.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Face.hxx>
#include <gp_Trsf.hxx>

namespace cad_occt {

void FaceKey::put(double v)
{
    uint64_t bits = 0;
    std::memcpy(&bits, &v, sizeof bits);
    put(bits);
}

void FaceKey::put(const void* from, size_t bytes)
{
    put(uint64_t(bytes));
    const auto* at = static_cast<const uint8_t*>(from);
    for (; bytes >= sizeof(uint64_t); bytes -= sizeof(uint64_t), at += sizeof(uint64_t)) {
        uint64_t word = 0;
        std::memcpy(&word, at, sizeof word);
        put(word);
    }
    if (bytes > 0) {
        uint64_t word = 0;
        std::memcpy(&word, at, bytes);
        put(word);
    }
}

namespace {

// Bytes kept at most: a brake disc of 200,000 triangles is 25 MB.
constexpr size_t KEPT_FACES = size_t(48) << 20;

// What a kept face takes beside its numbers, roughly: the objects, their
// blocks' heads, the table's entry.
constexpr size_t EACH = 600;

struct Entry {
    FaceKey key;
    std::shared_ptr<const KeptFace> face;
    size_t bytes = 0;
};

struct KeyHash {
    size_t operator()(const FaceKey& k) const { return size_t(k.a); }
};

// The faces, the one used last first, and where each is among them. Each face
// put in lets go of as many as it needs room for and no more: letting go of a
// quarter at once kept the mesh waiting on the one thread that did it.
struct Store {
    std::mutex lock;
    std::list<Entry> faces;
    std::unordered_map<FaceKey, std::list<Entry>::iterator, KeyHash> at;
    size_t bytes = 0;
};

Store& store()
{
    static Store s;
    return s;
}

void putPlace(FaceKey& key, const TopLoc_Location& at)
{
    if (at.IsIdentity()) {
        key.put(uint64_t(0));
        return;
    }
    const gp_Trsf t = at.Transformation();
    key.put(uint64_t(1) + uint64_t(t.Form()));
    key.put(t.ScaleFactor());
    for (int row = 1; row <= 3; ++row) {
        for (int column = 1; column <= 4; ++column) {
            key.put(t.Value(row, column));
        }
    }
}

// Each point of each edge of the face, wire by wire: its node, which the
// face's algorithm numbers (`BRepMesh_BaseMeshAlgo::initDataStructure`).
template<class Each>
void eachNode(const IMeshData::IFaceHandle& face, const Each& each)
{
    for (int w = 0; w < face->WiresNb(); ++w) {
        const IMeshData::IWireHandle& wire = face->GetWire(w);
        for (int e = 0; e < wire->EdgesNb(); ++e) {
            const IMeshData::IEdgePtr& edge = wire->GetEdge(e);
            for (IMeshData::ListOfInteger::Iterator it(edge->GetPCurves(face.get())); it.More(); it.Next()) {
                const IMeshData::IPCurveHandle& pcurve = edge->GetPCurve(it.Value());
                for (int i = 0; i < pcurve->ParametersNb(); ++i) {
                    each(pcurve->GetIndex(i));
                }
            }
        }
    }
}

}  // namespace

FaceKey face_key(const IMeshData::IFaceHandle& face, const IMeshTools_Parameters& params, uint64_t asked)
try {
    FaceKey key;
    const TopoDS_Face& f = face->GetFace();
    // points inside the face go into its triangles, their places read from
    // the vertices themselves
    if (TopExp_Explorer(f, TopAbs_VERTEX, TopAbs_EDGE).More()) {
        return key;
    }
    TopLoc_Location at;
    const occ::handle<Geom_Surface>& surface = BRep_Tool::Surface(f, at);
    thread_local std::vector<uint8_t> numbers;
    if (surface.IsNull() || !surface_numbers(surface, numbers)) {
        return key;
    }

    key.put(asked);
    key.put(uint64_t(params.MeshAlgo));
    for (double v : {params.Angle, params.Deflection, params.AngleInterior, params.DeflectionInterior, params.MinSize}) {
        key.put(v);
    }
    uint64_t flags = 0;
    for (bool v : {params.InParallel, params.Relative, params.InternalVerticesMode, params.ControlSurfaceDeflection,
                   params.EnableControlSurfaceDeflectionAllSurfaces, params.CleanModel, params.AdjustMinSize,
                   params.ForceFaceDeflection, params.AllowQualityDecrease}) {
        flags = flags << 1 | uint64_t(v);
    }
    key.put(flags);

    key.put(numbers.data(), numbers.size());
    putPlace(key, at);
    // the nodes are kept as they are before the face is placed
    putPlace(key, f.Location());
    key.put(uint64_t(f.Orientation()));
    key.put(BRep_Tool::Tolerance(f));
    key.put(face->GetDeflection());
    key.put(uint64_t(face->GetStatusMask()));

    key.put(uint64_t(face->WiresNb()));
    for (int w = 0; w < face->WiresNb(); ++w) {
        const IMeshData::IWireHandle& wire = face->GetWire(w);
        key.put(uint64_t(wire->GetStatusMask()));
        key.put(uint64_t(wire->EdgesNb()));
        for (int e = 0; e < wire->EdgesNb(); ++e) {
            const IMeshData::IEdgePtr& edge = wire->GetEdge(e);
            key.put(uint64_t(wire->GetEdgeOrientation(e)));
            const IMeshData::ICurveHandle& curve = edge->GetCurve();
            key.put(uint64_t(curve->ParametersNb()));
            for (int i = 0; i < curve->ParametersNb(); ++i) {
                const gp_Pnt& p = curve->GetPoint(i);
                key.put(p.X());
                key.put(p.Y());
                key.put(p.Z());
            }
            const IMeshData::ListOfInteger& on = edge->GetPCurves(face.get());
            key.put(uint64_t(on.Extent()));
            for (IMeshData::ListOfInteger::Iterator it(on); it.More(); it.Next()) {
                const IMeshData::IPCurveHandle& pcurve = edge->GetPCurve(it.Value());
                key.put(uint64_t(pcurve->GetOrientation()));
                key.put(uint64_t(pcurve->ParametersNb()));
                for (int i = 0; i < pcurve->ParametersNb(); ++i) {
                    const gp_Pnt2d& p = pcurve->GetPoint(i);
                    key.put(p.X());
                    key.put(p.Y());
                }
            }
        }
    }
    key.known = true;
    return key;
}
catch (...) {
    // meshed as if it were not known; its algorithm says what is wrong
    return FaceKey();
}

std::shared_ptr<const KeptFace> kept_face(const FaceKey& key)
{
    if (!key.known) {
        return nullptr;
    }
    Store& s = store();
    const std::lock_guard<std::mutex> hold(s.lock);
    const auto found = s.at.find(key);
    if (found == s.at.end()) {
        return nullptr;
    }
    s.faces.splice(s.faces.begin(), s.faces, found->second);
    return found->second->face;
}

void give_face(const KeptFace& kept, const IMeshData::IFaceHandle& face)
{
    BRep_Builder().UpdateFace(face->GetFace(), kept.mesh);
    face->SetDeflection(kept.deflection);
    size_t next = 0;
    eachNode(face, [&](int& node) { node = kept.nodes[next++]; });
}

void keep_face(
    const FaceKey& key,
    const IMeshData::IFaceHandle& face,
    std::shared_ptr<const Corners> corners,
    bool mended
)
{
    if (!key.known) {
        return;
    }
    TopLoc_Location at;
    const occ::handle<Poly_Triangulation> mesh = BRep_Tool::Triangulation(face->GetFace(), at);
    if (mesh.IsNull()) {
        return;
    }
    auto kept = std::make_shared<KeptFace>();
    kept->mesh = mesh;
    kept->corners = std::move(corners);
    kept->deflection = face->GetDeflection();
    kept->mended = mended;
    eachNode(face, [&](int& node) { kept->nodes.push_back(node); });
    kept->nodes.shrink_to_fit();

    std::list<Entry> one(1);
    Entry& entry = one.front();
    entry.key = key;
    entry.bytes = EACH + size_t(mesh->NbNodes()) * (sizeof(gp_Pnt) + sizeof(gp_Pnt2d))
                + size_t(mesh->NbTriangles()) * sizeof(Poly_Triangle) + kept->nodes.size() * sizeof(int);
    if (kept->corners != nullptr) {
        entry.bytes += (kept->corners->positions.capacity() + kept->corners->normals.capacity()) * sizeof(float);
    }
    if (entry.bytes > KEPT_FACES / 2) {
        return;
    }
    entry.face = std::move(kept);

    // freed once the lock is let go
    std::list<Entry> gone;
    Store& s = store();
    const std::lock_guard<std::mutex> hold(s.lock);
    if (!s.at.emplace(key, one.begin()).second) {
        return;
    }
    s.bytes += entry.bytes;
    s.faces.splice(s.faces.begin(), one);
    while (s.bytes > KEPT_FACES) {
        const auto last = std::prev(s.faces.end());
        s.bytes -= last->bytes;
        s.at.erase(last->key);
        gone.splice(gone.begin(), s.faces, last);
    }
}

void forget_faces()
{
    // freed once the lock is let go
    std::list<Entry> gone;
    Store& s = store();
    const std::lock_guard<std::mutex> hold(s.lock);
    gone.swap(s.faces);
    s.at.clear();
    s.bytes = 0;
}

size_t kept_face_bytes()
{
    Store& s = store();
    const std::lock_guard<std::mutex> hold(s.lock);
    return s.bytes;
}

}  // namespace cad_occt
