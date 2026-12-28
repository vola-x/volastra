// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT: the
// only code of the app's engine that knows OCCT. Rust reaches it through
// cxx (src/ffi.rs). Coarse calls on opaque shapes: every call that fails
// throws, and the trycatch below turns whatever OCCT threw into the
// Rust side's Err with OCCT's own type and words.
#pragma once

#include <array>
#include <atomic>
#include <cstdint>
#include <exception>
#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include <NCollection_DataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Standard_Failure.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shape.hxx>
#include <TopoDS_TShape.hxx>

namespace rust {
namespace behavior {
// What the bridge says when OCCT throws: OCCT 8's Standard_Failure is a
// std::exception, but its type ("StdFail_NotDone") says more than its
// message alone ("BRep_API: command not done"), so it is kept.
template <typename Try, typename Fail>
static void trycatch(Try&& func, Fail&& fail) noexcept try {
    func();
}
catch (const Standard_Failure& e) {
    std::string message = std::string(e.ExceptionType()) + ": " + e.what();
    fail(message.c_str());
}
catch (const std::exception& e) {
    fail(e.what());
}
catch (...) {
    fail("an unknown C++ exception");
}
}  // namespace behavior
}  // namespace rust

#include "rust/cxx.h"

namespace cad_occt {

// Shared structs, defined by the generated header (src/ffi.rs.h).
struct Curve3;
struct Wires;
struct Link;
struct Gone;
struct OpOutput;
struct FaceInfo;
struct EdgeInfo;
struct Topology;
struct MassProps;
struct FaceMesh;
struct MergedMesh;
struct MeshBounds;
struct MeshOptions;
struct SplineFaceData;

// A TopoDS_Shape held by value: copying it shares its geometry.
struct Shape {
    TopoDS_Shape shape;

    bool is_null() const;
    uint8_t shape_type() const;
};

// A task's cancel token as OCCT sees it (the bridge's progress
// indicator asks `check` in UserBreak). Its methods are const: it is
// shared between the task that runs and whoever cancels it.
class CancelFlag {
public:
    void cancel() const;
    bool is_cancelled() const;
    void cancel_after(int64_t checks) const;
    int64_t checks() const;
    // UserBreak's question: counts it, and cancels when `cancel_after`
    // said so.
    bool check() const;

private:
    mutable std::atomic<bool> cancelled_ {false};
    mutable std::atomic<int64_t> remaining_ {-1};
    mutable std::atomic<int64_t> asked_ {0};
};

// The failure an operation stopped by its cancel flag throws.
class Cancelled : public std::exception {
public:
    const char* what() const noexcept override { return "Cancelled"; }
};

std::shared_ptr<CancelFlag> new_cancel_flag();

std::unique_ptr<Shape> null_shape();
std::unique_ptr<Shape> copy_shape(const Shape& shape);
bool is_same(const Shape& a, const Shape& b);
bool is_equal(const Shape& a, const Shape& b);
std::unique_ptr<Shape> new_compound();
void compound_add(Shape& compound, const Shape& part);
std::unique_ptr<Shape> sub_shape(const Shape& shape, uint8_t kind, uint32_t index);
uint32_t count(const Shape& shape, uint8_t kind);
rust::Vec<double> tolerances(const Shape& shape, uint8_t kind);
uint32_t child_count(const Shape& shape);
std::unique_ptr<Shape> child(const Shape& shape, uint32_t index);

// A shape about to be written: how many bytes it takes, then the bytes, put
// straight where they are kept (`binary.cpp`).
class Writing {
public:
    explicit Writing(const Shape& shape);
    ~Writing();
    size_t size() const;
    // Writes all of them at `to`, which has room for `room`: its `size`.
    // False where the shape changed since they were counted (`Changed`), to
    // be started again.
    bool write(uint8_t* to, size_t room);

private:
    struct Made;
    std::unique_ptr<Made> made_;
};
std::unique_ptr<Writing> start_writing(const Shape& shape);
// What a shape says of itself, as `start_writing` writes it less what others
// did to it (`Writer`'s `all`); empty where that cannot be told.
std::unique_ptr<std::vector<uint8_t>> write_itself(const Shape& shape);
std::unique_ptr<Shape> read_binary(rust::Slice<const uint8_t> bytes);
// What is written, by OCCT's own BinTools (`binary.cpp`).
std::unique_ptr<std::vector<uint8_t>> write_binary_occt(const Shape& shape);

Topology describe(const Shape& shape);
MassProps mass_properties(const Shape& shape);
// mass_properties' box alone (TopoShape::getBoundBox): low, then high.
std::array<double, 6> quick_box(const Shape& shape);
MassProps weigh(const Shape& shape);
MassProps weigh_measured(const Shape& shape);
bool is_valid(const Shape& shape);
std::array<double, 4> face_props(const Shape& shape, uint32_t face);
std::array<double, 4> face_measure(const Shape& shape, uint32_t face);
std::array<double, 16> cylinder_extent(const Shape& shape, uint32_t face);
// Which of `points` (x, y, z each) `shape` hides from who looks at it from
// the way `toward` points: a face of it is met on the way there.
rust::Vec<uint8_t> hides_points(const Shape& shape,
                                rust::Slice<const double> points,
                                std::array<double, 3> toward);

Wires sketch_wires(rust::Slice<const Curve3> curves);
OpOutput make_faces(const Shape& wires);
OpOutput prism(const Shape& profile, std::array<double, 3> vector, const CancelFlag& cancel);
OpOutput fillet(
    const Shape& base,
    rust::Slice<const uint32_t> edges,
    rust::Slice<const double> radii,
    const CancelFlag& cancel
);

// Lets go of the triangles made of faces lately (kept_faces.h).
void forget_faces();

// How many bytes of them are kept, about.
std::size_t kept_face_bytes();

// Meshing's face stage (mesh.cpp): its faces, biggest first, which Rust
// meshes on its thread pool or one after another (`run_faces`). `face`
// never throws: a face that fails is marked failed, as OCCT's own face
// stage marks it.
class FaceJob {
public:
    virtual ~FaceJob() = default;
    virtual size_t count() const = 0;
    // how many threads its faces keep busy, by its estimates
    virtual size_t workers() const = 0;
    virtual void face(size_t k) const = 0;
};

// One shape of what was meshed together (a part's body): its private
// copy, meshed, and its faces, edges and vertices in its own map order.
struct MeshedPart {
    TopoDS_Shape shape;
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> edges;
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> vertices;
    // each face's packing done in the face stage (an index into
    // Meshed::packs), or -1: packed when asked
    std::vector<int> packed;
    // whether each face's triangles are the repair's (MeshOptions::repair)
    std::vector<bool> mended;
};

// A face's triangles as Part.meshFaces packs them: each corner's place and
// normal in turn.
struct Corners {
    std::vector<float> positions;
    std::vector<float> normals;
};

// A face packed by the face stage's worker right after meshing it
// (MeshOptions::pack): the face as BRepMesh met it, its place and
// orientation, which a part's face must equal to take it; `corners` none
// where it could not be meshed.
struct PackedFace {
    TopoDS_Face face;
    std::shared_ptr<const Corners> corners;
};

// Where BRepMesh put an edge's points for one face beside it (mesh_rest): each point's parameter on the edge, in order along it,
// and its node (1-based) among the face's triangles' nodes.
struct EdgeNodes {
    std::vector<double> params;
    std::vector<int> nodes;
};

// Shapes meshed together (mesh.cpp): a private copy of their topology
// (what they share copied once), whose faces carry the triangles BRepMesh
// made in one pipeline, and each shape's faces, edges and vertices in its
// own map order. Everything it gives is read from that copy and nothing
// writes into it once made, so any number of threads may ask it at once.
class Meshed {
public:
    std::vector<MeshedPart> parts;
    std::vector<PackedFace> packs;
    // the faces (their TShapes) the repair meshed again, one a model face
    std::vector<const TopoDS_TShape*> mends;
    // mesh_rest's: the copy's TShape of each of the shape's, and where
    // BRepMesh put its points along each edge the faces left out share
    // with the rest, by the copy's face and edge
    NCollection_DataMap<const TopoDS_TShape*, occ::handle<TopoDS_TShape>> copies;
    std::map<std::pair<const TopoDS_TShape*, const TopoDS_TShape*>, EdgeNodes> along;

    uint32_t part_count() const;
    uint32_t face_count(uint32_t part) const;
    uint32_t edge_count(uint32_t part) const;
    // face `face` (0-based) of part `part` as Part.meshFaces packs it
    FaceMesh pack_face(uint32_t part, uint32_t face) const;
    // whether the face stage packed face `face` of part `part`, and what
    // it packed (empty when it did not)
    bool face_packed(uint32_t part, uint32_t face) const;
    const std::vector<float>& packed_positions(uint32_t part, uint32_t face) const;
    const std::vector<float>& packed_normals(uint32_t part, uint32_t face) const;
    // whether face `face` of part `part` was meshed again by the repair
    bool face_mended(uint32_t part, uint32_t face) const;
    // edge `edge` (0-based) as Edge.discretize(Deflection=) gives it, at
    // `deflection`; `within`: its chords that stray further than that from
    // the curve halved until none does
    std::unique_ptr<std::vector<float>> edge_polyline(uint32_t part, uint32_t edge, double deflection, bool within, double turn)
        const;
    std::unique_ptr<std::vector<float>> vertex_positions(uint32_t part) const;
    // the box of what is drawn, as FreeCAD's BoundBox of a meshed shape
    // gives it
    MeshBounds bounds(uint32_t part) const;
    // the triangles as Shape.tessellate gives them (TopoShape::getFaces)
    MergedMesh merged(uint32_t part) const;
    // how many triangles its faces have
    uint32_t triangle_count(uint32_t part) const;
};

// `shape`'s faces, edges and vertices indexed as a part, nothing meshed:
// its edges' polylines and its vertices read from the shape itself (OCCT
// only reads its geometry), beside meshing on a copy of it.
std::unique_ptr<Meshed> index_shape(const Shape& shape);
std::unique_ptr<std::vector<float>> edge_drawn(const Shape& shape, uint32_t edge, double deflection, double turn);

// the faces Velarium meshes, as it hands them over (mesh.cpp:
// tessellate.py's _ours, velarium.py's mesh_face and _trim); with
// `offsets`, offsets of such B-splines too (the engine's); with `tori`,
// every face on a torus (the engine's).
rust::Vec<SplineFaceData> spline_faces(const Shape& shape, double deflection, bool offsets, bool tori);

// The faces (map order) that go to Velarium, their trims
// not followed yet (mesh.cpp's oursFace): which mesh_rest leaves out; with
// `offsets`, as spline_faces.
rust::Vec<uint32_t> spline_candidates(const Shape& shape, double deflection, bool offsets, bool tori, bool parallel);

// A compound of the shape's faces (map order) but those listed.
std::unique_ptr<Shape> faces_but(const Shape& shape, rust::Slice<const uint32_t> skip);

// Meshes `shape` (with `parts`, each shape a compound holds, as a part's
// bodies) as Part.meshFaces does: one BRepMesh pipeline for all of it.
std::unique_ptr<Meshed> mesh_shape(const Shape& shape, const MeshOptions& options, const CancelFlag& cancel);

// The shape's faces but those listed (faces_but) meshed as mesh_shape
// meshes them, keeping where BRepMesh put its points along each edge the
// faces left out share with them (Meshed::along), for shared_spline_faces.
std::unique_ptr<Meshed> mesh_rest(
    const Shape& shape,
    rust::Slice<const uint32_t> skip,
    const MeshOptions& options,
    const CancelFlag& cancel
);

// The faces listed (map order) as spline_faces hands them to Velarium, the
// points of their loops along each edge the ones every face beside it is
// meshed with: BRepMesh's, where `rest` (mesh_rest's) meshed a face there,
// else ones made once for all of them.
rust::Vec<SplineFaceData> shared_spline_faces(
    const Shape& shape,
    double deflection,
    double angular,
    rust::Slice<const uint32_t> faces,
    const Meshed& rest,
    bool offsets,
    bool tori,
    bool parallel
);

// Roughly how much work meshing `shape` at `deflection` is, to start the
// biggest of a part's bodies first: its faces, each by how far across it
// is in tolerances (its vertices' box), a freeform one many times a plane.
double mesh_work(const Shape& shape, double deflection);

// FreeCAD's own binary BRep (TopoShape::exportBinary): OCCT's shape set
// and the shape's index, location and orientation after it. Some of
// the test shapes are kept so.
std::unique_ptr<Shape> read_freecad_binary(rust::Slice<const uint8_t> bytes);

}  // namespace cad_occt
