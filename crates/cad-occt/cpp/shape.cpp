// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Shapes as values: the null shape, copies, compounds, elements by index,
// what each element is (`describe`), mass properties and validity. (Their
// bytes: `binary.cpp`.)
#include "cad-occt/src/ffi.rs.h"
#include "apart.h"
#include "props.h"

#include <cmath>
#include <vector>

#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepGProp.hxx>
#include <BRepTools.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <gp_Ax1.hxx>
#include <gp_Circ.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <gp_Vec.hxx>

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
using AncestorMap = NCollection_IndexedDataMap<
    TopoDS_Shape,
    NCollection_List<TopoDS_Shape>,
    TopTools_ShapeMapHasher>;

TopAbs_ShapeEnum kindOf(uint8_t kind)
{
    switch (kind) {
        case 0:
            return TopAbs_VERTEX;
        case 1:
            return TopAbs_EDGE;
        case 2:
            return TopAbs_FACE;
        case 3:
            return TopAbs_SOLID;
        case 4:
            return TopAbs_SHELL;
        case 5:
            return TopAbs_WIRE;
        default:
            throw Standard_Failure("cad-occt: no such kind of element");
    }
}

std::array<double, 3> xyz(const gp_Pnt& p)
{
    return {p.X(), p.Y(), p.Z()};
}

std::array<double, 3> xyz(const gp_Dir& d)
{
    return {d.X(), d.Y(), d.Z()};
}

// A box with no gap, its corners; zero when empty.
void corners(const Bnd_Box& box, std::array<double, 3>& low, std::array<double, 3>& high)
{
    if (box.IsVoid()) {
        low = {0, 0, 0};
        high = {0, 0, 0};
        return;
    }
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    low = {x0, y0, z0};
    high = {x1, y1, z1};
}

// A box of a shape's geometry as FreeCAD's TopoShape::getBoundBox takes it
// (BRepBndLib::Add, its gap taken off): cheap, and never smaller than the
// shape; what naming's signatures and the harness's measures use. The
// exact one (above) costs milliseconds on a torus or a B-spline face.
void quickBox(const TopoDS_Shape& s, std::array<double, 3>& low, std::array<double, 3>& high)
{
    Bnd_Box box;
    BRepBndLib::Add(s, box, /*useTriangulation=*/false);
    box.SetGap(0.0);
    corners(box, low, high);
}

// Element `i`'s neighbours (indices in `into`), in compressed rows.
void rows(
    const ShapeMap& of,
    const AncestorMap& ancestors,
    const ShapeMap& into,
    rust::Vec<uint32_t>& list,
    rust::Vec<uint32_t>& at
)
{
    at.reserve(of.Extent() + 1);
    at.push_back(0);
    std::vector<uint32_t> seen;
    for (int i = 1; i <= of.Extent(); ++i) {
        seen.clear();
        const int k = ancestors.FindIndex(of(i));
        if (k > 0) {
            for (const TopoDS_Shape& a : ancestors(k)) {
                const int j = into.FindIndex(a);
                if (j > 0) {
                    const auto u = static_cast<uint32_t>(j);
                    bool dup = false;
                    for (uint32_t s : seen) {
                        dup |= s == u;
                    }
                    if (!dup) {
                        seen.push_back(u);
                        list.push_back(u);
                    }
                }
            }
        }
        at.push_back(static_cast<uint32_t>(list.size()));
    }
}

// What naming and references read of a face, cheaply: its surface's kind
// and frame, a point of it (its surface at the middle of its parameters)
// and its box. Its area is not integrated here (a millisecond on a torus):
// `face_props` gives the exact area and centre where a measure asks.
FaceInfo faceInfo(const TopoDS_Face& face, const std::vector<std::array<double, 6>>& edgeBoxes, const ShapeMap& edges)
{
    FaceInfo info {};
    BRepAdaptor_Surface surface(face);
    const GeomAbs_SurfaceType type = surface.GetType();
    info.surface = static_cast<uint8_t>(type);
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    info.centre = xyz(surface.Value(0.5 * (u0 + u1), 0.5 * (v0 + v1)));
    switch (type) {
        case GeomAbs_Plane: {
            const gp_Pln plane = surface.Plane();
            gp_Dir n = plane.Axis().Direction();
            // the surface's own normal (D1U x D1V): its axis, or against
            // it on a left-handed plane, as a mirror's image is (FreeCAD's
            // getPlanarFaceInfo, Attacher.cpp:126-130); then the face's
            // orientation: out of the material
            if (!plane.Direct()) {
                n.Reverse();
            }
            if (face.Orientation() == TopAbs_REVERSED) {
                n.Reverse();
            }
            info.direction = xyz(n);
            info.location = xyz(plane.Location());
            break;
        }
        case GeomAbs_Cylinder: {
            const gp_Cylinder c = surface.Cylinder();
            info.direction = xyz(c.Axis().Direction());
            info.location = xyz(c.Location());
            info.radius = c.Radius();
            break;
        }
        case GeomAbs_Cone: {
            const gp_Cone c = surface.Cone();
            info.direction = xyz(c.Axis().Direction());
            info.location = xyz(c.Apex());
            info.radius = c.RefRadius();
            break;
        }
        case GeomAbs_Sphere: {
            const gp_Sphere s = surface.Sphere();
            info.location = xyz(s.Location());
            info.radius = s.Radius();
            break;
        }
        case GeomAbs_Torus: {
            const gp_Torus t = surface.Torus();
            info.direction = xyz(t.Axis().Direction());
            info.location = xyz(t.Location());
            info.radius = t.MajorRadius();
            break;
        }
        default:
            break;
    }
    if (type == GeomAbs_Plane) {
        // a plane's face lies within its edges' box
        bool any = false;
        for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
            const int j = edges.FindIndex(x.Current());
            if (j <= 0) {
                continue;
            }
            const auto& b = edgeBoxes[j - 1];
            for (int k = 0; k < 3; ++k) {
                info.low[k] = any ? std::min(info.low[k], b[k]) : b[k];
                info.high[k] = any ? std::max(info.high[k], b[3 + k]) : b[3 + k];
            }
            any = true;
        }
        if (any) {
            return info;
        }
    }
    quickBox(face, info.low, info.high);
    return info;
}

EdgeInfo edgeInfo(const TopoDS_Edge& edge, const ShapeMap& vertices)
{
    EdgeInfo info {};
    info.degenerated = BRep_Tool::Degenerated(edge);
    const TopoDS_Vertex first = TopExp::FirstVertex(edge, /*CumOri=*/false);
    const TopoDS_Vertex last = TopExp::LastVertex(edge, /*CumOri=*/false);
    info.first_vertex = first.IsNull() ? 0 : static_cast<uint32_t>(vertices.FindIndex(first));
    info.last_vertex = last.IsNull() ? 0 : static_cast<uint32_t>(vertices.FindIndex(last));
    if (info.degenerated) {
        info.curve = 8;
        if (!first.IsNull()) {
            const gp_Pnt p = BRep_Tool::Pnt(first);
            info.start = info.end = info.middle = xyz(p);
            info.low = info.high = xyz(p);
        }
        return info;
    }
    BRepAdaptor_Curve curve(edge);
    const GeomAbs_CurveType type = curve.GetType();
    info.curve = static_cast<uint8_t>(type);
    const double f = curve.FirstParameter();
    const double l = curve.LastParameter();
    info.start = xyz(curve.Value(f));
    info.end = xyz(curve.Value(l));
    info.middle = xyz(curve.Value(0.5 * (f + l)));
    switch (type) {
        case GeomAbs_Line:
            info.direction = xyz(curve.Line().Direction());
            info.location = xyz(curve.Line().Location());
            info.length = std::abs(l - f);
            break;
        case GeomAbs_Circle: {
            const gp_Circ c = curve.Circle();
            info.direction = xyz(c.Axis().Direction());
            info.location = xyz(c.Location());
            info.radius = c.Radius();
            info.length = c.Radius() * std::abs(l - f);
            break;
        }
        default:
            info.length = GCPnts_AbscissaPoint::Length(curve, f, l, 1e-7);
            break;
    }
    quickBox(edge, info.low, info.high);
    return info;
}

}  // namespace

bool Shape::is_null() const
{
    return shape.IsNull();
}

uint8_t Shape::shape_type() const
{
    return shape.IsNull() ? 8 : static_cast<uint8_t>(shape.ShapeType());
}

void CancelFlag::cancel() const
{
    cancelled_.store(true);
}

bool CancelFlag::is_cancelled() const
{
    return cancelled_.load();
}

void CancelFlag::cancel_after(int64_t checks) const
{
    remaining_.store(checks);
}

int64_t CancelFlag::checks() const
{
    return asked_.load();
}

bool CancelFlag::check() const
{
    asked_.fetch_add(1);
    if (remaining_.load() >= 0 && remaining_.fetch_sub(1) <= 1) {
        cancelled_.store(true);
    }
    return cancelled_.load();
}

std::shared_ptr<CancelFlag> new_cancel_flag()
{
    return std::make_shared<CancelFlag>();
}

std::unique_ptr<Shape> null_shape()
{
    return std::make_unique<Shape>();
}

std::unique_ptr<Shape> copy_shape(const Shape& shape)
{
    auto out = std::make_unique<Shape>();
    if (!shape.shape.IsNull()) {
        BRepBuilderAPI_Copy copy(shape.shape, /*copyGeom=*/true, /*copyMesh=*/false);
        out->shape = copy.Shape();
    }
    return out;
}

bool is_same(const Shape& a, const Shape& b)
{
    return a.shape.IsSame(b.shape);
}

bool is_equal(const Shape& a, const Shape& b)
{
    return a.shape.IsEqual(b.shape);
}

std::unique_ptr<Shape> new_compound()
{
    auto out = std::make_unique<Shape>();
    TopoDS_Compound compound;
    BRep_Builder().MakeCompound(compound);
    out->shape = compound;
    return out;
}

void compound_add(Shape& compound, const Shape& part)
{
    if (compound.shape.IsNull() || compound.shape.ShapeType() != TopAbs_COMPOUND) {
        throw Standard_Failure("cad-occt: not a compound");
    }
    if (!part.shape.IsNull()) {
        BRep_Builder().Add(compound.shape, part.shape);
    }
}

std::unique_ptr<Shape> sub_shape(const Shape& shape, uint8_t kind, uint32_t index)
{
    ShapeMap map;
    TopExp::MapShapes(shape.shape, kindOf(kind), map);
    if (index < 1 || static_cast<int>(index) > map.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    auto out = std::make_unique<Shape>();
    out->shape = map(static_cast<int>(index));
    return out;
}

uint32_t count(const Shape& shape, uint8_t kind)
{
    if (shape.shape.IsNull()) {
        return 0;
    }
    ShapeMap map;
    TopExp::MapShapes(shape.shape, kindOf(kind), map);
    return static_cast<uint32_t>(map.Extent());
}

rust::Vec<double> tolerances(const Shape& shape, uint8_t kind)
{
    rust::Vec<double> out;
    if (shape.shape.IsNull()) {
        return out;
    }
    ShapeMap map;
    TopExp::MapShapes(shape.shape, kindOf(kind), map);
    for (int i = 1; i <= map.Extent(); ++i) {
        const TopoDS_Shape& s = map(i);
        switch (s.ShapeType()) {
        case TopAbs_VERTEX:
            out.push_back(BRep_Tool::Tolerance(TopoDS::Vertex(s)));
            break;
        case TopAbs_EDGE:
            out.push_back(BRep_Tool::Tolerance(TopoDS::Edge(s)));
            break;
        case TopAbs_FACE:
            out.push_back(BRep_Tool::Tolerance(TopoDS::Face(s)));
            break;
        default:
            out.push_back(0.0);
        }
    }
    return out;
}

uint32_t child_count(const Shape& shape)
{
    uint32_t n = 0;
    if (!shape.shape.IsNull()) {
        for (TopoDS_Iterator it(shape.shape); it.More(); it.Next()) {
            ++n;
        }
    }
    return n;
}

std::unique_ptr<Shape> child(const Shape& shape, uint32_t index)
{
    uint32_t n = 0;
    if (!shape.shape.IsNull()) {
        for (TopoDS_Iterator it(shape.shape); it.More(); it.Next()) {
            if (n++ == index) {
                auto out = std::make_unique<Shape>();
                out->shape = it.Value();
                return out;
            }
        }
    }
    throw Standard_Failure("cad-occt: no such shape in the compound");
}

Topology describe(const Shape& shape)
{
    Topology t {};
    const TopoDS_Shape& s = shape.shape;
    if (s.IsNull()) {
        t.edge_faces_at.push_back(0);
        t.face_edges_at.push_back(0);
        t.vertex_edges_at.push_back(0);
        return t;
    }
    ShapeMap faces, edges, vertices, solids, shells, wires;
    TopExp::MapShapes(s, TopAbs_FACE, faces);
    TopExp::MapShapes(s, TopAbs_EDGE, edges);
    TopExp::MapShapes(s, TopAbs_VERTEX, vertices);
    TopExp::MapShapes(s, TopAbs_SOLID, solids);
    TopExp::MapShapes(s, TopAbs_SHELL, shells);
    TopExp::MapShapes(s, TopAbs_WIRE, wires);
    t.solids = static_cast<uint32_t>(solids.Extent());
    t.shells = static_cast<uint32_t>(shells.Extent());
    t.wires = static_cast<uint32_t>(wires.Extent());

    // side by side: every feature's bodies are described as they are named
    std::vector<EdgeInfo> eachEdge(static_cast<size_t>(edges.Extent()));
    std::vector<std::array<double, 6>> edgeBoxes(eachEdge.size());
    each_apart(edges.Extent(), 32, [&](int k) {
        const EdgeInfo e = edgeInfo(TopoDS::Edge(edges(k + 1)), vertices);
        const size_t at = static_cast<size_t>(k);
        edgeBoxes[at] = {e.low[0], e.low[1], e.low[2], e.high[0], e.high[1], e.high[2]};
        eachEdge[at] = e;
    });
    std::vector<FaceInfo> eachFace(static_cast<size_t>(faces.Extent()));
    each_apart(faces.Extent(), 16, [&](int k) {
        eachFace[static_cast<size_t>(k)] = faceInfo(TopoDS::Face(faces(k + 1)), edgeBoxes, edges);
    });
    t.edges.reserve(eachEdge.size());
    std::copy(eachEdge.begin(), eachEdge.end(), std::back_inserter(t.edges));
    t.faces.reserve(eachFace.size());
    std::copy(eachFace.begin(), eachFace.end(), std::back_inserter(t.faces));
    t.vertices.reserve(3 * vertices.Extent());
    for (int i = 1; i <= vertices.Extent(); ++i) {
        const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(vertices(i)));
        t.vertices.push_back(p.X());
        t.vertices.push_back(p.Y());
        t.vertices.push_back(p.Z());
    }

    AncestorMap edgeFaces, vertexEdges;
    TopExp::MapShapesAndAncestors(s, TopAbs_EDGE, TopAbs_FACE, edgeFaces);
    TopExp::MapShapesAndAncestors(s, TopAbs_VERTEX, TopAbs_EDGE, vertexEdges);
    rows(edges, edgeFaces, faces, t.edge_faces, t.edge_faces_at);
    rows(vertices, vertexEdges, edges, t.vertex_edges, t.vertex_edges_at);

    t.face_edges_at.push_back(0);
    for (int i = 1; i <= faces.Extent(); ++i) {
        ShapeMap own;
        TopExp::MapShapes(faces(i), TopAbs_EDGE, own);
        // which way the face's boundary runs along each: a seam's both ways
        std::vector<uint8_t> ways(static_cast<size_t>(own.Extent()), 0);
        for (TopExp_Explorer x(faces(i), TopAbs_EDGE); x.More(); x.Next()) {
            const int k = own.FindIndex(x.Current());
            switch (x.Current().Orientation()) {
                case TopAbs_FORWARD:
                    ways[k - 1] |= 1;
                    break;
                case TopAbs_REVERSED:
                    ways[k - 1] |= 2;
                    break;
                default:
                    ways[k - 1] |= 3;
                    break;
            }
        }
        for (int k = 1; k <= own.Extent(); ++k) {
            const int j = edges.FindIndex(own(k));
            if (j > 0) {
                t.face_edges.push_back(static_cast<uint32_t>(j));
                t.face_edges_way.push_back(ways[k - 1]);
            }
        }
        t.face_edges_at.push_back(static_cast<uint32_t>(t.face_edges.size()));
    }
    return t;
}

std::array<double, 6> quick_box(const Shape& shape)
{
    std::array<double, 3> low {0, 0, 0};
    std::array<double, 3> high {0, 0, 0};
    // as mass_properties answers a null shape (BRepBndLib reads its TShape)
    if (shape.shape.IsNull()) {
        return {0, 0, 0, 0, 0, 0};
    }
    quickBox(shape.shape, low, high);
    return {low[0], low[1], low[2], high[0], high[1], high[2]};
}

MassProps mass_properties(const Shape& shape)
{
    MassProps m {};
    if (shape.shape.IsNull()) {
        return m;
    }
    // several solids measured one by one and put together (Huygens'
    // theorem, GProp_GProps::Add), as FreeCAD's recorder sums them:
    // BRepGProp's integration of a compound of solids apart gives a wrong
    // centre and inertia at some places (two 8 x 8 x 4 boxes 16 apart
    // along x: a centre of 12.25 for 12, products of inertia where there
    // are none), each solid alone the right ones
    GProp_GProps volume;
    int solids = 0;
    for (TopExp_Explorer x(shape.shape, TopAbs_SOLID); x.More() && solids < 2; x.Next()) {
        ++solids;
    }
    if (solids > 1) {
        for (TopExp_Explorer x(shape.shape, TopAbs_SOLID); x.More(); x.Next()) {
            GProp_GProps one;
            BRepGProp::VolumeProperties(x.Current(), one);
            volume.Add(one);
        }
    }
    else {
        BRepGProp::VolumeProperties(shape.shape, volume);
    }
    GProp_GProps surface;
    BRepGProp::SurfaceProperties(shape.shape, surface);
    m.volume = volume.Mass();
    m.area = surface.Mass();
    const GProp_GProps& about = std::abs(m.volume) > 0.0 ? volume : surface;
    m.centre = xyz(about.CentreOfMass());
    const gp_Mat inertia = about.MatrixOfInertia();
    for (int r = 0; r < 3; ++r) {
        for (int c = 0; c < 3; ++c) {
            m.inertia[3 * r + c] = inertia.Value(r + 1, c + 1);
        }
    }
    // the box as FreeCAD measures one (TopoShape::getBoundBox)
    quickBox(shape.shape, m.low, m.high);
    return m;
}

// A body weighed: its area whole; a solid's volume, centre and inertia put
// together solid by solid, a surface's centre and inertia face by face by
// area, each part's own (a reversed solid's volume and tensor taken as
// positive, which GProp_GProps::Add refuses as a density below 0) moved to
// their common centre by the parallel-axis rule; with nothing to weigh the
// centre of its box and no inertia. The parts as Python's `shape.Solids`
// and `shape.Faces` list them (each once, in map order). `byArea`: a
// surface's faces integrated span by span (`areaWeight`), as a measure
// shows them, where a build reads OCCT's as it always did.
static MassProps weighed(const Shape& shape, bool byArea)
{
    MassProps m {};
    if (shape.shape.IsNull()) {
        return m;
    }
    ShapeMap parts;
    TopExp::MapShapes(shape.shape, TopAbs_SOLID, parts);
    const bool solid = parts.Extent() > 0;
    if (!solid) {
        TopExp::MapShapes(shape.shape, TopAbs_FACE, parts);
    }
    struct Weighed {
        double w;
        gp_XYZ c;
        gp_Mat t;
    };
    std::vector<Weighed> weighed;
    weighed.reserve(static_cast<size_t>(parts.Extent()));
    double total = 0.0;
    for (int i = 1; i <= parts.Extent(); ++i) {
        double w = 0.0;
        gp_XYZ c(0.0, 0.0, 0.0);
        gp_Mat t;
        if (solid) {
            // its faces integrated span by span: OCCT's own is off on a
            // freeform one (props.cpp)
            const Weight one = weightOf(parts(i));
            w = one.volume;
            c = one.centre;
            t = one.inertia;
            m.area += one.area;
        }
        else if (byArea) {
            const Weight one = areaWeight(parts(i));
            w = one.area;
            c = one.centre;
            t = one.inertia;
            m.area += w;
        }
        else {
            GProp_GProps one;
            BRepGProp::SurfaceProperties(parts(i), one);
            w = one.Mass();
            c = one.CentreOfMass().XYZ();
            t = one.MatrixOfInertia();
            m.area += w;
        }
        if (w == 0.0) {
            continue;
        }
        if (w < 0.0) {
            t.Multiply(-1.0);
        }
        weighed.push_back({std::abs(w), c, t});
        total += std::abs(w);
    }
    if (solid) {
        // faces of no solid beside them
        for (TopExp_Explorer x(shape.shape, TopAbs_FACE, TopAbs_SOLID); x.More(); x.Next()) {
            if (byArea) {
                m.area += areaWeight(x.Current()).area;
                continue;
            }
            GProp_GProps one;
            BRepGProp::SurfaceProperties(x.Current(), one);
            m.area += one.Mass();
        }
    }
    quickBox(shape.shape, m.low, m.high);
    m.volume = solid ? total : 0.0;
    if (!(total > 0.0)) {
        for (int k = 0; k < 3; ++k) {
            m.centre[k] = 0.5 * (m.low[k] + m.high[k]);
        }
        return m;
    }
    std::array<double, 3> c {0.0, 0.0, 0.0};
    for (int k = 0; k < 3; ++k) {
        double sum = 0.0;
        for (const Weighed& p : weighed) {
            sum += p.w * p.c.Coord(k + 1);
        }
        c[k] = sum / total;
    }
    for (const Weighed& p : weighed) {
        const double d[3] = {p.c.X() - c[0], p.c.Y() - c[1], p.c.Z() - c[2]};
        const double r2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        for (int r = 0; r < 3; ++r) {
            for (int k = 0; k < 3; ++k) {
                const double shift = p.w * ((r == k ? r2 : 0.0) - d[r] * d[k]);
                m.inertia[3 * r + k] += p.t.Value(r + 1, k + 1) + shift;
            }
        }
    }
    m.centre = c;
    return m;
}

MassProps weigh(const Shape& shape)
{
    return weighed(shape, false);
}

MassProps weigh_measured(const Shape& shape)
{
    return weighed(shape, true);
}

std::array<double, 4> face_measure(const Shape& shape, uint32_t face)
{
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    if (face < 1 || static_cast<int>(face) > faces.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    const Weight w = areaWeight(faces(static_cast<int>(face)));
    return {w.area, w.centre.X(), w.centre.Y(), w.centre.Z()};
}

rust::Vec<uint8_t> hides_points(const Shape& shape,
                                rust::Slice<const double> points,
                                std::array<double, 3> toward)
{
    IntCurvesFace_ShapeIntersector faces;
    faces.Load(shape.shape, Precision::Confusion());
    const gp_Dir way(toward[0], toward[1], toward[2]);
    rust::Vec<uint8_t> out;
    out.reserve(points.size() / 3);
    for (size_t i = 0; i + 2 < points.size(); i += 3) {
        const gp_Lin ray(gp_Pnt(points[i], points[i + 1], points[i + 2]), way);
        // a point on a face is not behind it
        faces.PerformNearest(ray, 1e-4, Precision::Infinite());
        out.push_back(faces.IsDone() && faces.NbPnt() > 0 ? 1 : 0);
    }
    return out;
}

// How far a cylindrical face runs (Measure's longest across a hole stays on
// it): its axis level with its two ends, then a point of its
// first side, its middle and its last side round the axis, then how far
// round it goes (radians). The cylinder's own parameters are its angle and
// its height along the axis, whatever way the surface was made.
std::array<double, 16> cylinder_extent(const Shape& shape, uint32_t face)
{
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    if (face < 1 || static_cast<int>(face) > faces.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    const TopoDS_Face f = TopoDS::Face(faces(static_cast<int>(face)));
    BRepAdaptor_Surface s(f);
    if (s.GetType() != GeomAbs_Cylinder) {
        throw Standard_Failure("cad-occt: not a cylindrical face");
    }
    double u0 = 0.0, u1 = 0.0, v0 = 0.0, v1 = 0.0;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    const gp_Ax1 axis = s.Cylinder().Axis();
    const gp_Pnt o = axis.Location();
    const gp_Vec d(axis.Direction());
    auto level = [&](double v) {
        const double t = gp_Vec(o, s.Value(u0, v)).Dot(d);
        return o.Translated(d * t);
    };
    const double vm = 0.5 * (v0 + v1);
    const gp_Pnt pts[5] = {
        level(v0), level(v1), s.Value(u0, vm), s.Value(0.5 * (u0 + u1), vm), s.Value(u1, vm),
    };
    std::array<double, 16> out {};
    for (int i = 0; i < 5; ++i) {
        out[3 * i] = pts[i].X();
        out[3 * i + 1] = pts[i].Y();
        out[3 * i + 2] = pts[i].Z();
    }
    out[15] = u1 - u0;
    return out;
}

std::array<double, 4> face_props(const Shape& shape, uint32_t face)
{
    ShapeMap faces;
    TopExp::MapShapes(shape.shape, TopAbs_FACE, faces);
    if (face < 1 || static_cast<int>(face) > faces.Extent()) {
        throw Standard_Failure("cad-occt: no such element");
    }
    GProp_GProps props;
    BRepGProp::SurfaceProperties(faces(static_cast<int>(face)), props);
    const gp_Pnt c = props.CentreOfMass();
    return {props.Mass(), c.X(), c.Y(), c.Z()};
}

bool is_valid(const Shape& shape)
{
    if (shape.shape.IsNull()) {
        return false;
    }
    BRepCheck_Analyzer check(shape.shape);
    return check.IsValid();
}

}  // namespace cad_occt
