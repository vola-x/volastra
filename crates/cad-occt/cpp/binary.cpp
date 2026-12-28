// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A shape as bytes, and back: OCCT's binary BRep (`BinTools`, its format 4,
// without triangles), written and read here straight in memory.
//
// OCCT's own puts every number through a C++ stream by itself, eight bytes at
// a time, each with the stream's guards and locks round it: half of what a
// part took to open or to save, and most on Windows. What
// is here writes the same bytes: a file saved by either is read by the other.
// It is OCCT's `BinTools_ShapeSet`, `_CurveSet`, `_Curve2dSet` and
// `_SurfaceSet`, statement by statement, less their streams; keep it so when
// OCCT is brought up to date.
//
// Reading, it does one thing OCCT does not: the shape read
// is the shape that was saved, to the last bit. OCCT's constructors make each
// direction one long again, and find again what a shape in memory has already,
// and either can come out a digit off. So a part opened was not quite the part
// saved, and an edit after an open not quite the same edit before the save.
// `examples/binary_check.rs` in cad-engine holds both over a part's every
// shape: written as OCCT writes it, and the same bytes written, read and
// written again.
//
// What it does not know (an older format, a face with triangles alone) it
// leaves to OCCT's own. Numbers are little-endian in the file, and so on
// every computer the app runs on.
#include "cad-occt/src/ffi.rs.h"

#include "kept_faces.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstring>
#include <istream>
#include <memory>
#include <ostream>
#include <set>
#include <streambuf>
#include <string>
#include <type_traits>
#include <unordered_map>
#include <vector>

#include <BRep_Builder.hxx>
#include <BRep_CurveOnClosedSurface.hxx>
#include <BRep_CurveOnSurface.hxx>
#include <BRep_CurveRepresentation.hxx>
#include <BRep_GCurve.hxx>
#include <BRep_PointOnCurve.hxx>
#include <BRep_PointOnCurveOnSurface.hxx>
#include <BRep_PointOnSurface.hxx>
#include <BRep_PointRepresentation.hxx>
#include <BRep_TEdge.hxx>
#include <BRep_TFace.hxx>
#include <BRep_TVertex.hxx>
#include <BRep_Tool.hxx>
#include <BinTools.hxx>
#include <BinTools_LocationSet.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_BezierCurve.hxx>
#include <Geom2d_Circle.hxx>
#include <Geom2d_Ellipse.hxx>
#include <Geom2d_Hyperbola.hxx>
#include <Geom2d_Line.hxx>
#include <Geom2d_OffsetCurve.hxx>
#include <Geom2d_Parabola.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_BezierSurface.hxx>
#include <Geom_Circle.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_Ellipse.hxx>
#include <Geom_Hyperbola.hxx>
#include <Geom_Line.hxx>
#include <Geom_OffsetCurve.hxx>
#include <Geom_OffsetSurface.hxx>
#include <Geom_Parabola.hxx>
#include <Geom_Plane.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_SphericalSurface.hxx>
#include <Geom_SurfaceOfLinearExtrusion.hxx>
#include <Geom_SurfaceOfRevolution.hxx>
#include <Geom_ToroidalSurface.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_Array2.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <Poly_Triangulation.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_CompSolid.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax22d.hxx>
#include <gp_Ax3.hxx>
#include <gp_Circ.hxx>
#include <gp_Circ2d.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Elips.hxx>
#include <gp_Elips2d.hxx>
#include <gp_Hypr.hxx>
#include <gp_Hypr2d.hxx>
#include <gp_Lin.hxx>
#include <gp_Lin2d.hxx>
#include <gp_Parab.hxx>
#include <gp_Parab2d.hxx>
#include <gp_Pln.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <gp_Trsf.hxx>

namespace cad_occt {

namespace {

// `BinTools_ShapeSetBase::THE_ASCII_VERSIONS[4]`
constexpr const char* FORMAT_4 = "Open CASCADE Topology V4, (c) Open Cascade";

// An input stream over bytes Rust holds: no copy of them.
class SliceBuf: public std::streambuf {
public:
    SliceBuf(const uint8_t* data, size_t size)
    {
        char* p = reinterpret_cast<char*>(const_cast<uint8_t*>(data));
        setg(p, p, p + size);
    }

    // How far it has been read.
    size_t at() const { return static_cast<size_t>(gptr() - eback()); }

protected:
    pos_type seekoff(off_type off, std::ios_base::seekdir dir, std::ios_base::openmode) override
    {
        char* target = nullptr;
        if (dir == std::ios_base::beg) {
            target = eback() + off;
        }
        else if (dir == std::ios_base::cur) {
            target = gptr() + off;
        }
        else {
            target = egptr() + off;
        }
        if (target < eback() || target > egptr()) {
            return pos_type(off_type(-1));
        }
        setg(eback(), target, egptr());
        return pos_type(target - eback());
    }
    pos_type seekpos(pos_type pos, std::ios_base::openmode mode) override
    {
        return seekoff(off_type(pos), std::ios_base::beg, mode);
    }
};

// An output stream into a growing buffer.
class GrowBuf: public std::streambuf {
public:
    std::vector<uint8_t> bytes;

protected:
    int_type overflow(int_type c) override
    {
        if (c != traits_type::eof()) {
            bytes.push_back(static_cast<uint8_t>(c));
        }
        return c;
    }
    std::streamsize xsputn(const char* s, std::streamsize n) override
    {
        bytes.insert(bytes.end(), s, s + n);
        return n;
    }
};

// What this file does not write or read: OCCT's own does.
struct LeftToOcct {};

// The shape is not as it was when its bytes were counted: a boolean may give
// an edge it only reads a curve on another face (BOPTools' MakePCurves), and
// one can still run as a save starts, a call that a stop left behind or a
// slice made ahead that nothing waits for (cad-features' `apart.rs`,
// `ahead.rs`).
struct Changed {};

// ---------------------------------------------------------------- writing

// The bytes written, straight into the memory they are kept in, or only how
// many they come to, before that memory is taken. (`put` never takes a type
// OCCT writes another way: each `<<` is `BinTools_OStream`'s of the same type.)
class Out {
public:
    Out() = default;
    Out(uint8_t* to, size_t room)
        : to_(to)
        , room_(room)
    {}

    bool counting() const { return to_ == nullptr; }
    size_t used() const { return used_; }

    void raw(const void* from, size_t n)
    {
        if (counted(n)) {
            return;
        }
        if (room_ - used_ < n) {
            throw Changed {};
        }
        std::memcpy(to_ + used_, from, n);
        used_ += n;
    }
    // While it only counts, `n` bytes counted at once: whether it does, and
    // there is nothing to write.
    bool counted(size_t n)
    {
        if (counting()) {
            used_ += n;
        }
        return counting();
    }
    template<class T>
    void put(const T& v)
    {
        raw(&v, sizeof v);
    }
    void text(const std::string& s) { raw(s.data(), s.size()); }

    Out& operator<<(uint8_t v) { return put(v), *this; }
    Out& operator<<(bool v) { return *this << static_cast<uint8_t>(v ? 1 : 0); }
    Out& operator<<(char16_t v) { return put(v), *this; }
    Out& operator<<(int v) { return put(v), *this; }
    Out& operator<<(double v) { return put(v), *this; }
    Out& operator<<(const gp_Pnt& p) { return numbers(p.X(), p.Y(), p.Z()); }
    Out& operator<<(const gp_Dir& d) { return numbers(d.X(), d.Y(), d.Z()); }
    Out& operator<<(const gp_Pnt2d& p) { return numbers(p.X(), p.Y()); }
    Out& operator<<(const gp_Dir2d& d) { return numbers(d.X(), d.Y()); }

private:
    template<class... N>
    Out& numbers(N... n)
    {
        const double all[] = {n...};
        raw(all, sizeof all);
        return *this;
    }

    uint8_t* to_ = nullptr;
    size_t room_ = 0;
    size_t used_ = 0;
};

// How many bytes `n` poles take, `Pole` one's coordinates.
template<class Pole>
size_t polesSize(size_t n, bool rational)
{
    return n * (sizeof(Pole) + (rational ? sizeof(double) : 0));
}
static_assert(sizeof(gp_Pnt) == 24 && sizeof(gp_Pnt2d) == 16);

// How many bytes a knot takes, with how many times over it is there.
constexpr size_t KNOT = sizeof(double) + sizeof(int);

// Poles and weights, then knots, of a curve in space or on a surface.
template<class Curve>
void writePoles(Out& os, const Curve& c, int n, bool rational)
{
    using Pole = std::decay_t<decltype(c.Pole(1))>;
    if (os.counted(polesSize<Pole>(n, rational))) {
        return;
    }
    for (int i = 1; i <= n; ++i) {
        os << c.Pole(i);
        if (rational) {
            os << c.Weight(i);
        }
    }
}

template<class Curve>
void writeBSpline(Out& os, const Curve& c)
{
    const bool rational = c.IsRational();
    os << rational;
    os << c.IsPeriodic();
    const int poles = c.NbPoles(), knots = c.NbKnots();
    os << static_cast<char16_t>(c.Degree());
    os << poles;
    os << knots;
    writePoles(os, c, poles, rational);
    if (os.counted(knots * KNOT)) {
        return;
    }
    for (int i = 1; i <= knots; ++i) {
        os << c.Knot(i);
        os << c.Multiplicity(i);
    }
}

template<class Curve>
void writeBezier(Out& os, const Curve& c)
{
    const bool rational = c.IsRational();
    os << rational;
    const int degree = c.Degree();
    os << static_cast<char16_t>(degree);
    writePoles(os, c, degree + 1, rational);
}

// The kinds of a curve, in space and on a surface alike.
namespace curve {
constexpr uint8_t Line = 1, Circle = 2, Ellipse = 3, Parabola = 4, Hyperbola = 5, Bezier = 6,
                  BSpline = 7, Trimmed = 8, Offset = 9;
}

// The kinds of a surface.
namespace surface {
constexpr uint8_t Plane = 1, Cylinder = 2, Cone = 3, Sphere = 4, Torus = 5, Extrusion = 6,
                  Revolution = 7, Bezier = 8, BSpline = 9, Trimmed = 10, Offset = 11;
}

// `BinTools_CurveSet::WriteCurve`
void writeCurve(Out& os, const occ::handle<Geom_Curve>& from)
{
    if (from.IsNull()) {
        throw LeftToOcct {};
    }
    const occ::handle<Standard_Type> type = from->DynamicType();
    const auto frame = [&os](const auto& c) {
        os << c.Location();
        os << c.Axis().Direction();
        os << c.XAxis().Direction();
        os << c.YAxis().Direction();
    };
    if (type == STANDARD_TYPE(Geom_Line)) {
        const gp_Lin c = occ::down_cast<Geom_Line>(from)->Lin();
        os << curve::Line;
        os << c.Location();
        os << c.Direction();
    }
    else if (type == STANDARD_TYPE(Geom_Circle)) {
        const gp_Circ c = occ::down_cast<Geom_Circle>(from)->Circ();
        os << curve::Circle;
        frame(c);
        os << c.Radius();
    }
    else if (type == STANDARD_TYPE(Geom_Ellipse)) {
        const gp_Elips c = occ::down_cast<Geom_Ellipse>(from)->Elips();
        os << curve::Ellipse;
        frame(c);
        os << c.MajorRadius();
        os << c.MinorRadius();
    }
    else if (type == STANDARD_TYPE(Geom_Parabola)) {
        const gp_Parab c = occ::down_cast<Geom_Parabola>(from)->Parab();
        os << curve::Parabola;
        frame(c);
        os << c.Focal();
    }
    else if (type == STANDARD_TYPE(Geom_Hyperbola)) {
        const gp_Hypr c = occ::down_cast<Geom_Hyperbola>(from)->Hypr();
        os << curve::Hyperbola;
        frame(c);
        os << c.MajorRadius();
        os << c.MinorRadius();
    }
    else if (type == STANDARD_TYPE(Geom_BezierCurve)) {
        os << curve::Bezier;
        writeBezier(os, *occ::down_cast<Geom_BezierCurve>(from));
    }
    else if (type == STANDARD_TYPE(Geom_BSplineCurve)) {
        os << curve::BSpline;
        writeBSpline(os, *occ::down_cast<Geom_BSplineCurve>(from));
    }
    else if (type == STANDARD_TYPE(Geom_TrimmedCurve)) {
        const auto c = occ::down_cast<Geom_TrimmedCurve>(from);
        os << curve::Trimmed;
        os << c->FirstParameter();
        os << c->LastParameter();
        writeCurve(os, c->BasisCurve());
    }
    else if (type == STANDARD_TYPE(Geom_OffsetCurve)) {
        const auto c = occ::down_cast<Geom_OffsetCurve>(from);
        os << curve::Offset;
        os << c->Offset();
        os << c->Direction();
        writeCurve(os, c->BasisCurve());
    }
    else {
        throw LeftToOcct {};
    }
}

// `BinTools_Curve2dSet::WriteCurve2d`
void writeCurve2d(Out& os, const occ::handle<Geom2d_Curve>& from)
{
    if (from.IsNull()) {
        throw LeftToOcct {};
    }
    const occ::handle<Standard_Type> type = from->DynamicType();
    const auto frame = [&os](const auto& c) {
        os << c.Location();
        os << c.XAxis().Direction();
        os << c.YAxis().Direction();
    };
    if (type == STANDARD_TYPE(Geom2d_Line)) {
        const gp_Lin2d c = occ::down_cast<Geom2d_Line>(from)->Lin2d();
        os << curve::Line;
        os << c.Location();
        os << c.Direction();
    }
    else if (type == STANDARD_TYPE(Geom2d_Circle)) {
        const gp_Circ2d c = occ::down_cast<Geom2d_Circle>(from)->Circ2d();
        os << curve::Circle;
        frame(c);
        os << c.Radius();
    }
    else if (type == STANDARD_TYPE(Geom2d_Ellipse)) {
        const gp_Elips2d c = occ::down_cast<Geom2d_Ellipse>(from)->Elips2d();
        os << curve::Ellipse;
        frame(c);
        os << c.MajorRadius();
        os << c.MinorRadius();
    }
    else if (type == STANDARD_TYPE(Geom2d_Parabola)) {
        const gp_Parab2d c = occ::down_cast<Geom2d_Parabola>(from)->Parab2d();
        os << curve::Parabola;
        os << c.Location();
        os << c.Axis().XAxis().Direction();
        os << c.Axis().YAxis().Direction();
        os << c.Focal();
    }
    else if (type == STANDARD_TYPE(Geom2d_Hyperbola)) {
        const gp_Hypr2d c = occ::down_cast<Geom2d_Hyperbola>(from)->Hypr2d();
        os << curve::Hyperbola;
        frame(c);
        os << c.MajorRadius();
        os << c.MinorRadius();
    }
    else if (type == STANDARD_TYPE(Geom2d_BezierCurve)) {
        os << curve::Bezier;
        writeBezier(os, *occ::down_cast<Geom2d_BezierCurve>(from));
    }
    else if (type == STANDARD_TYPE(Geom2d_BSplineCurve)) {
        os << curve::BSpline;
        writeBSpline(os, *occ::down_cast<Geom2d_BSplineCurve>(from));
    }
    else if (type == STANDARD_TYPE(Geom2d_TrimmedCurve)) {
        const auto c = occ::down_cast<Geom2d_TrimmedCurve>(from);
        os << curve::Trimmed;
        os << c->FirstParameter();
        os << c->LastParameter();
        writeCurve2d(os, c->BasisCurve());
    }
    else if (type == STANDARD_TYPE(Geom2d_OffsetCurve)) {
        const auto c = occ::down_cast<Geom2d_OffsetCurve>(from);
        os << curve::Offset;
        os << c->Offset();
        writeCurve2d(os, c->BasisCurve());
    }
    else {
        throw LeftToOcct {};
    }
}

// A surface's poles, row after row, each with its weight where any differs.
template<class Surface>
void writeGrid(Out& os, const Surface& s, int nu, int nv, bool rational)
{
    if (os.counted(polesSize<gp_Pnt>(static_cast<size_t>(nu) * nv, rational))) {
        return;
    }
    for (int i = 1; i <= nu; ++i) {
        for (int j = 1; j <= nv; ++j) {
            os << s.Pole(i, j);
            if (rational) {
                os << s.Weight(i, j);
            }
        }
    }
}

// `BinTools_SurfaceSet::WriteSurface`
void writeSurface(Out& os, const occ::handle<Geom_Surface>& from)
{
    if (from.IsNull()) {
        throw LeftToOcct {};
    }
    const occ::handle<Standard_Type> type = from->DynamicType();
    const auto frame = [&os](const auto& s) {
        os << s.Location();
        os << s.Position().Axis().Direction();
        os << s.XAxis().Direction();
        os << s.YAxis().Direction();
    };
    if (type == STANDARD_TYPE(Geom_Plane)) {
        os << surface::Plane;
        frame(occ::down_cast<Geom_Plane>(from)->Pln());
    }
    else if (type == STANDARD_TYPE(Geom_CylindricalSurface)) {
        const gp_Cylinder s = occ::down_cast<Geom_CylindricalSurface>(from)->Cylinder();
        os << surface::Cylinder;
        frame(s);
        os << s.Radius();
    }
    else if (type == STANDARD_TYPE(Geom_ConicalSurface)) {
        const gp_Cone s = occ::down_cast<Geom_ConicalSurface>(from)->Cone();
        os << surface::Cone;
        frame(s);
        os << s.RefRadius();
        os << s.SemiAngle();
    }
    else if (type == STANDARD_TYPE(Geom_SphericalSurface)) {
        const gp_Sphere s = occ::down_cast<Geom_SphericalSurface>(from)->Sphere();
        os << surface::Sphere;
        frame(s);
        os << s.Radius();
    }
    else if (type == STANDARD_TYPE(Geom_ToroidalSurface)) {
        const gp_Torus s = occ::down_cast<Geom_ToroidalSurface>(from)->Torus();
        os << surface::Torus;
        frame(s);
        os << s.MajorRadius();
        os << s.MinorRadius();
    }
    else if (type == STANDARD_TYPE(Geom_SurfaceOfLinearExtrusion)) {
        const auto s = occ::down_cast<Geom_SurfaceOfLinearExtrusion>(from);
        os << surface::Extrusion;
        os << s->Direction();
        writeCurve(os, s->BasisCurve());
    }
    else if (type == STANDARD_TYPE(Geom_SurfaceOfRevolution)) {
        const auto s = occ::down_cast<Geom_SurfaceOfRevolution>(from);
        os << surface::Revolution;
        os << s->Location();
        os << s->Direction();
        writeCurve(os, s->BasisCurve());
    }
    else if (type == STANDARD_TYPE(Geom_BezierSurface)) {
        const auto s = occ::down_cast<Geom_BezierSurface>(from);
        const bool u = s->IsURational(), v = s->IsVRational();
        const int ud = s->UDegree(), vd = s->VDegree();
        os << surface::Bezier;
        os << u;
        os << v;
        os << static_cast<char16_t>(ud);
        os << static_cast<char16_t>(vd);
        writeGrid(os, *s, ud + 1, vd + 1, u || v);
    }
    else if (type == STANDARD_TYPE(Geom_BSplineSurface)) {
        const auto s = occ::down_cast<Geom_BSplineSurface>(from);
        const bool u = s->IsURational(), v = s->IsVRational();
        const int nu = s->NbUPoles(), nv = s->NbVPoles();
        const int ku = s->NbUKnots(), kv = s->NbVKnots();
        os << surface::BSpline;
        os << u;
        os << v;
        os << s->IsUPeriodic();
        os << s->IsVPeriodic();
        os << static_cast<char16_t>(s->UDegree());
        os << static_cast<char16_t>(s->VDegree());
        os << nu;
        os << nv;
        os << ku;
        os << kv;
        writeGrid(os, *s, nu, nv, u || v);
        if (os.counted((static_cast<size_t>(ku) + kv) * KNOT)) {
            return;
        }
        for (int i = 1; i <= ku; ++i) {
            os << s->UKnot(i);
            os << s->UMultiplicity(i);
        }
        for (int i = 1; i <= kv; ++i) {
            os << s->VKnot(i);
            os << s->VMultiplicity(i);
        }
    }
    else if (type == STANDARD_TYPE(Geom_RectangularTrimmedSurface)) {
        const auto s = occ::down_cast<Geom_RectangularTrimmedSurface>(from);
        double u1, u2, v1, v2;
        s->Bounds(u1, u2, v1, v2);
        os << surface::Trimmed;
        os << u1;
        os << u2;
        os << v1;
        os << v2;
        writeSurface(os, s->BasisSurface());
    }
    else if (type == STANDARD_TYPE(Geom_OffsetSurface)) {
        const auto s = occ::down_cast<Geom_OffsetSurface>(from);
        os << surface::Offset;
        os << s->Offset();
        writeSurface(os, s->BasisSurface());
    }
    else {
        throw LeftToOcct {};
    }
}

// `BinTools_ShapeSet`, as it writes: made of a shape, it says how many bytes
// that takes and then writes them.
class Writer {
public:
    // `all`: as OCCT writes it. Not so, only what the shape says of itself, to
    // tell whether two are the same: OCCT keeps two things with a shape that
    // others do to it. Putting it into a compound clears its Free; and a
    // boolean gives an edge its result shares with it a curve on a surface of
    // the tool's, on which the shape has no face with that edge.
    explicit Writer(const TopoDS_Shape& of, bool all = true)
        : shape(of)
        , everything(all)
    {
        if (!everything) {
            for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
                const auto f = occ::down_cast<BRep_TFace>(it.Current().TShape());
                if (f->Surface().IsNull()) {
                    continue;
                }
                for (TopExp_Explorer e(it.Current(), TopAbs_EDGE); e.More(); e.Next()) {
                    faced[e.Current().TShape().get()].insert(f->Surface().get());
                }
            }
        }
        add(shape);
        std::ostream out(&placed);
        locations.Write(out);
        out.flush();
    }

    size_t size()
    {
        os = Out();
        all();
        return os.used();
    }
    void write(uint8_t* to, size_t room)
    {
        os = Out(to, room);
        all();
        if (os.used() != room) {
            throw Changed {};
        }
    }

private:
    void all()
    {
        os.text(std::string("\n") + FORMAT_4 + "\n");
        os.raw(placed.bytes.data(), placed.bytes.size());
        table("Curve2ds ", curves2d, writeCurve2d);
        table("Curves ", curves, writeCurve);
        os.text("Polygon3D 0\nPolygonOnTriangulations 0\n");
        table("Surfaces ", surfaces, writeSurface);
        os.text("Triangulations 0\n");
        os.text("\nTShapes " + std::to_string(shapes.Extent()) + "\n");
        for (int i = 1; i <= shapes.Extent(); ++i) {
            const TopoDS_Shape& s = shapes(i);
            os << static_cast<uint8_t>(s.ShapeType());
            geometry(s);
            os << (everything && s.Free());
            os << s.Modified();
            os << s.Checked();
            os << s.Orientable();
            os << s.Closed();
            os << s.Infinite();
            os << s.Convex();
            for (TopoDS_Iterator it(s, false, false); it.More(); it.Next()) {
                reference(it.Value());
            }
            os << static_cast<uint8_t>('*');
        }
        reference(shape);
    }

    template<class T>
    using Set = NCollection_IndexedMap<occ::handle<T>>;

    template<class T, class Write>
    void table(const char* name, const Set<T>& set, Write write)
    {
        os.text(name + std::to_string(set.Extent()) + "\n");
        for (int i = 1; i <= set.Extent(); ++i) {
            write(os, set(i));
        }
    }

    // Where something is among what is written (not looked for while only
    // counting).
    template<class T>
    int in(const Set<T>& set, const occ::handle<T>& what) const
    {
        if (os.counting()) {
            return 0;
        }
        const int i = set.FindIndex(what);
        if (i == 0) {
            throw Changed {};
        }
        return i;
    }
    int in(const TopLoc_Location& l) const
    {
        if (os.counting() || l.IsIdentity()) {
            return 0;
        }
        const int i = locations.Index(l);
        if (i == 0) {
            throw Changed {};
        }
        return i;
    }

    // `Add`: what a shape is made of before itself
    void add(const TopoDS_Shape& shape)
    {
        if (shape.IsNull()) {
            return;
        }
        locations.Add(shape.Location());
        TopoDS_Shape s = shape;
        s.Location(TopLoc_Location());
        if (shapes.Contains(s)) {
            return;
        }
        addGeometry(s);
        for (TopoDS_Iterator it(s, false, false); it.More(); it.Next()) {
            add(it.Value());
        }
        shapes.Add(s);
    }

    // Whether an edge's curve is no part of what is written: on a surface
    // no face with that edge lies on.
    bool others(const TopoDS_Shape& edge, const occ::handle<BRep_CurveRepresentation>& c) const
    {
        if (everything || !(c->IsCurveOnSurface() || c->IsRegularity())) {
            return false;
        }
        const auto of = faced.find(edge.TShape().get());
        const auto on = [&](const occ::handle<Geom_Surface>& s) {
            return of != faced.end() && of->second.count(s.get()) != 0;
        };
        return !on(c->Surface()) || (c->IsRegularity() && !on(c->Surface2()));
    }

    void addGeometry(const TopoDS_Shape& s)
    {
        if (s.ShapeType() == TopAbs_VERTEX) {
            const auto v = occ::down_cast<BRep_TVertex>(s.TShape());
            for (NCollection_List<occ::handle<BRep_PointRepresentation>>::Iterator it(v->Points());
                 it.More();
                 it.Next()) {
                const occ::handle<BRep_PointRepresentation>& p = it.Value();
                if (p->IsPointOnCurve()) {
                    if (!p->Curve().IsNull()) {
                        curves.Add(p->Curve());
                    }
                }
                else if (p->IsPointOnCurveOnSurface()) {
                    curves2d.Add(p->PCurve());
                    surfaces.Add(p->Surface());
                }
                else if (p->IsPointOnSurface()) {
                    surfaces.Add(p->Surface());
                }
                locations.Add(p->Location());
            }
        }
        else if (s.ShapeType() == TopAbs_EDGE) {
            const auto e = occ::down_cast<BRep_TEdge>(s.TShape());
            for (NCollection_List<occ::handle<BRep_CurveRepresentation>>::Iterator it(e->Curves());
                 it.More();
                 it.Next()) {
                const occ::handle<BRep_CurveRepresentation>& c = it.Value();
                if (others(s, c)) {
                    continue;
                }
                if (c->IsCurve3D()) {
                    if (!c->Curve3D().IsNull()) {
                        curves.Add(c->Curve3D());
                        locations.Add(c->Location());
                    }
                }
                else if (c->IsCurveOnSurface()) {
                    surfaces.Add(c->Surface());
                    curves2d.Add(c->PCurve());
                    locations.Add(c->Location());
                    if (c->IsCurveOnClosedSurface()) {
                        curves2d.Add(c->PCurve2());
                    }
                }
                else if (c->IsRegularity()) {
                    surfaces.Add(c->Surface());
                    locations.Add(c->Location());
                    surfaces.Add(c->Surface2());
                    locations.Add(c->Location2());
                }
            }
        }
        else if (s.ShapeType() == TopAbs_FACE) {
            const auto f = occ::down_cast<BRep_TFace>(s.TShape());
            if (!f->Surface().IsNull()) {
                surfaces.Add(f->Surface());
            }
            else if (!f->Triangulation().IsNull()) {
                // its triangles are all it is
                throw LeftToOcct {};
            }
            locations.Add(f->Location());
        }
    }

    // `WriteShape`
    void geometry(const TopoDS_Shape& s)
    {
        if (s.ShapeType() == TopAbs_VERTEX) {
            const TopoDS_Vertex& vertex = TopoDS::Vertex(s);
            os << BRep_Tool::Tolerance(vertex);
            os << BRep_Tool::Pnt(vertex);
            const auto v = occ::down_cast<BRep_TVertex>(s.TShape());
            for (NCollection_List<occ::handle<BRep_PointRepresentation>>::Iterator it(v->Points());
                 it.More();
                 it.Next()) {
                const occ::handle<BRep_PointRepresentation>& p = it.Value();
                if (p->IsPointOnCurve()) {
                    os << uint8_t(1);
                    os << p->Parameter();
                    os << (p->Curve().IsNull() ? 0 : in(curves, p->Curve()));
                }
                else if (p->IsPointOnCurveOnSurface()) {
                    os << uint8_t(2);
                    os << p->Parameter();
                    os << in(curves2d, p->PCurve());
                    os << in(surfaces, p->Surface());
                }
                else if (p->IsPointOnSurface()) {
                    os << uint8_t(3);
                    os << p->Parameter2();
                    os << p->Parameter();
                    os << in(surfaces, p->Surface());
                }
                os << in(p->Location());
            }
            os << uint8_t(0);
        }
        else if (s.ShapeType() == TopAbs_EDGE) {
            const auto e = occ::down_cast<BRep_TEdge>(s.TShape());
            os << e->Tolerance();
            os << e->SameParameter();
            os << e->SameRange();
            os << e->Degenerated();
            for (NCollection_List<occ::handle<BRep_CurveRepresentation>>::Iterator it(e->Curves());
                 it.More();
                 it.Next()) {
                const occ::handle<BRep_CurveRepresentation>& c = it.Value();
                if (others(s, c)) {
                    continue;
                }
                double first, last;
                if (c->IsCurve3D()) {
                    if (!c->Curve3D().IsNull()) {
                        occ::down_cast<BRep_GCurve>(c)->Range(first, last);
                        os << uint8_t(1);
                        os << in(curves, c->Curve3D());
                        os << in(c->Location());
                        os << first;
                        os << last;
                    }
                }
                else if (c->IsCurveOnSurface()) {
                    const bool closed = c->IsCurveOnClosedSurface();
                    occ::down_cast<BRep_GCurve>(c)->Range(first, last);
                    os << uint8_t(closed ? 3 : 2);
                    os << in(curves2d, c->PCurve());
                    if (closed) {
                        os << in(curves2d, c->PCurve2());
                        os << static_cast<uint8_t>(c->Continuity());
                    }
                    os << in(surfaces, c->Surface());
                    os << in(c->Location());
                    os << first;
                    os << last;
                    // (formats 2 and 3 keep its ends on the surface too, 4
                    // does not)
                }
                else if (c->IsRegularity()) {
                    os << uint8_t(4);
                    os << static_cast<uint8_t>(c->Continuity());
                    os << in(surfaces, c->Surface());
                    os << in(c->Location());
                    os << in(surfaces, c->Surface2());
                    os << in(c->Location2());
                }
            }
            os << uint8_t(0);
        }
        else if (s.ShapeType() == TopAbs_FACE) {
            const auto f = occ::down_cast<BRep_TFace>(s.TShape());
            os << BRep_Tool::NaturalRestriction(TopoDS::Face(s));
            os << f->Tolerance();
            os << (f->Surface().IsNull() ? 0 : in(surfaces, f->Surface()));
            os << in(f->Location());
            // 0 without triangles; 1 where it has no surface either
            os << uint8_t(f->Surface().IsNull() ? 1 : 0);
        }
    }

    // `Write(S, OS)`: a shape by its place among those written
    void reference(const TopoDS_Shape& s)
    {
        if (s.IsNull()) {
            os << static_cast<uint8_t>('*');
            return;
        }
        if (os.counted(sizeof(uint8_t) + 2 * sizeof(int))) {
            return;
        }
        os << static_cast<uint8_t>(s.Orientation());
        const int i = shapes.FindIndex(s.Located(TopLoc_Location()));
        if (i == 0) {
            throw Changed {};
        }
        os << shapes.Extent() - i + 1;
        os << locations.Index(s.Location());
    }

    TopoDS_Shape shape;
    const bool everything;
    // the surfaces of the faces each edge is of, where not everything is
    // written
    std::unordered_map<const TopoDS_TShape*, std::set<const Geom_Surface*>> faced;
    Out os;
    // the locations, as OCCT writes them
    GrowBuf placed;
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> shapes;
    BinTools_LocationSet locations;
    Set<Geom_Surface> surfaces;
    Set<Geom_Curve> curves;
    Set<Geom2d_Curve> curves2d;
};

// ---------------------------------------------------------------- reading

[[noreturn]] void endsTooSoon()
{
    throw Standard_Failure("cad-occt: the shape's bytes end too soon");
}

[[noreturn]] void damaged()
{
    throw Standard_Failure("cad-occt: the shape's bytes are damaged");
}

// Numbers as they were saved. OCCT makes a direction one
// long, and axes square to each other, whenever it makes one of numbers. Done
// again to numbers it had already made so, that moves their last digits: a
// circle read was not quite the circle saved, nor what was built on it after
// an open what was built before the save. So the fields are set to the numbers
// in the file themselves, past those constructors, and asked for them back;
// the constructors are for numbers OCCT cannot have made (damaged bytes) and
// for an OCCT that keeps them in another order.
using Three = std::array<double, 3>;
using Two = std::array<double, 2>;

template<class T, class Fields>
T ofFields(const Fields& fields)
{
    static_assert(std::is_trivially_copyable_v<T> && std::is_standard_layout_v<T>);
    static_assert(std::is_trivially_copyable_v<Fields> && sizeof(T) == sizeof(Fields));
    T out;
    std::memcpy(static_cast<void*>(&out), &fields, sizeof out);
    return out;
}

Three numbersOf(const gp_XYZ& v)
{
    return {v.X(), v.Y(), v.Z()};
}
Two numbersOf(const gp_XY& v)
{
    return {v.X(), v.Y()};
}

// To the last bit, a zero's sign too.
template<size_t N>
bool same(const std::array<double, N>& a, const std::array<double, N>& b)
{
    return std::memcmp(a.data(), b.data(), sizeof a) == 0;
}

template<size_t N>
double dot(const std::array<double, N>& a, const std::array<double, N>& b)
{
    double sum = 0.0;
    for (size_t i = 0; i < N; ++i) {
        sum += a[i] * b[i];
    }
    return sum;
}

// How far from one long, or from square, what OCCT made can be: its own
// rounding, a few of the last digits.
constexpr double ROUNDING = 1e-12;

template<size_t N>
bool unit(const std::array<double, N>& a)
{
    return std::abs(dot(a, a) - 1.0) <= ROUNDING;
}
template<size_t N>
bool square(const std::array<double, N>& a, const std::array<double, N>& b)
{
    return std::abs(dot(a, b)) <= ROUNDING;
}

// Above zero where x, y and z turn as a right hand's do.
double handOf(const Three& x, const Three& y, const Three& z)
{
    return (x[1] * y[2] - x[2] * y[1]) * z[0] + (x[2] * y[0] - x[0] * y[2]) * z[1]
         + (x[0] * y[1] - x[1] * y[0]) * z[2];
}

gp_Dir dirOf(const Three& v)
{
    if (unit(v)) {
        const auto out = ofFields<gp_Dir>(v);
        if (same(numbersOf(out.XYZ()), v)) {
            return out;
        }
    }
    gp_Dir out(gp_Dir::D::X);
    out.SetCoord(v[0], v[1], v[2]);
    return out;
}

gp_Dir2d dirOf(const Two& v)
{
    if (unit(v)) {
        const auto out = ofFields<gp_Dir2d>(v);
        if (same(numbersOf(out.XY()), v)) {
            return out;
        }
    }
    gp_Dir2d out(gp_Dir2d::D::X);
    out.SetCoord(v[0], v[1]);
    return out;
}

// Where axes are and which way each goes, in the file's order.
struct Axes {
    Three at, z, x, y;

    bool asMade() const
    {
        return unit(x) && unit(y) && unit(z) && square(x, y) && square(y, z) && square(z, x);
    }
    // `gp_Ax2` or `gp_Ax3` (which has its y either way) of these numbers;
    // whether it answers them.
    template<class T>
    bool into(T& out) const
    {
        out = ofFields<T>(std::array<Three, 4> {at, z, y, x});
        return same(numbersOf(out.Location().XYZ()), at)
            && same(numbersOf(out.Direction().XYZ()), z)
            && same(numbersOf(out.XDirection().XYZ()), x)
            && same(numbersOf(out.YDirection().XYZ()), y);
    }
};

gp_Ax2 ax2Of(const Axes& a)
{
    gp_Ax2 out;
    if (a.asMade() && handOf(a.x, a.y, a.z) > 0.0 && a.into(out)) {
        return out;
    }
    return gp_Ax2(gp_Pnt(a.at[0], a.at[1], a.at[2]), dirOf(a.z), dirOf(a.x));
}

gp_Ax3 ax3Of(const Axes& a)
{
    gp_Ax3 out;
    if (a.asMade() && a.into(out)) {
        return out;
    }
    const gp_Dir z = dirOf(a.z), x = dirOf(a.x);
    out = gp_Ax3(gp_Pnt(a.at[0], a.at[1], a.at[2]), z, x);
    if (dirOf(a.y).DotCross(z, x) < 0) {
        out.YReverse();
    }
    return out;
}

gp_Ax22d ax22dOf(const Two& at, const Two& x, const Two& y)
{
    if (unit(x) && unit(y) && square(x, y)) {
        const auto out = ofFields<gp_Ax22d>(std::array<Two, 3> {at, y, x});
        if (same(numbersOf(out.Location().XY()), at) && same(numbersOf(out.XDirection().XY()), x)
            && same(numbersOf(out.YDirection().XY()), y)) {
            return out;
        }
    }
    return gp_Ax22d(gp_Pnt2d(at[0], at[1]), dirOf(x), dirOf(y));
}

// A transform from its matrix's rows, each with what it moves by at its end.
// The file has the matrix with its scale in it, and `gp_Trsf::SetValues` takes
// it out again and squares what is left. Where that answers with the numbers
// it was given it is what was saved. Where it does not, the matrix is those
// numbers and the scale 1 (-1 where it mirrors): a shape's place has no other
// (OCCT refuses one).
// Two things are not in the file and cannot be read from it: a scale that
// rounding left a digit off 1 where `SetValues` does not find it again, and
// what kind of transform it was (`gp_TrsfForm`). OCCT reads each as a
// compound one, and so does this.
gp_Trsf transformOf(const std::array<std::array<double, 4>, 3>& rows)
{
    const std::array<Three, 3> r {
        Three {rows[0][0], rows[0][1], rows[0][2]},
        Three {rows[1][0], rows[1][1], rows[1][2]},
        Three {rows[2][0], rows[2][1], rows[2][2]}
    };
    const Three by {rows[0][3], rows[1][3], rows[2][3]};
    const auto asSaved = [&](const gp_Trsf& t) {
        const gp_Mat whole = t.VectorialPart();
        return same(numbersOf(whole.Row(1)), r[0]) && same(numbersOf(whole.Row(2)), r[1])
            && same(numbersOf(whole.Row(3)), r[2]) && same(numbersOf(t.TranslationPart()), by);
    };
    gp_Trsf squared;
    squared.SetValues(
        rows[0][0], rows[0][1], rows[0][2], rows[0][3], rows[1][0], rows[1][1], rows[1][2],
        rows[1][3], rows[2][0], rows[2][1], rows[2][2], rows[2][3]
    );
    if (!asSaved(squared) && unit(r[0]) && unit(r[1]) && unit(r[2]) && square(r[0], r[1])
        && square(r[1], r[2]) && square(r[2], r[0])) {
        struct Fields {
            double scale;
            gp_TrsfForm form;
            std::array<Three, 3> matrix;
            Three by;
        } f {handOf(r[0], r[1], r[2]) > 0.0 ? 1.0 : -1.0, gp_CompoundTrsf, r, by};
        for (Three& row : f.matrix) {
            for (double& n : row) {
                n *= f.scale;
            }
        }
        const auto out = ofFields<gp_Trsf>(f);
        if (out.ScaleFactor() == f.scale && out.Form() == f.form && asSaved(out)) {
            return out;
        }
    }
    return squared;
}

// The bytes not read yet.
class In {
public:
    In(const uint8_t* data, size_t size)
        : at_(data)
        , end_(data + size)
    {}

    size_t left() const { return static_cast<size_t>(end_ - at_); }
    template<class T>
    T get()
    {
        T v;
        if (left() < sizeof v) {
            endsTooSoon();
        }
        std::memcpy(&v, at_, sizeof v);
        at_ += sizeof v;
        return v;
    }
    uint8_t byte() { return get<uint8_t>(); }
    bool yes() { return byte() != 0; }
    int integer() { return get<int>(); }
    double real() { return get<double>(); }
    gp_Pnt point()
    {
        const double x = real(), y = real(), z = real();
        return gp_Pnt(x, y, z);
    }
    gp_Dir direction() { return dirOf(get<Three>()); }
    // where axes are, their z, their x and their y
    Axes axes()
    {
        const auto at = get<Three>(), z = get<Three>(), x = get<Three>(), y = get<Three>();
        return {at, z, x, y};
    }
    gp_Pnt2d point2d()
    {
        const double x = real(), y = real();
        return gp_Pnt2d(x, y);
    }
    gp_Dir2d direction2d() { return dirOf(get<Two>()); }

    // How many of something of `size` bytes each: never more than are left
    // to read, so no memory is taken for what damaged bytes claim.
    int many(int n, size_t size)
    {
        if (n < 1) {
            damaged();
        }
        if (static_cast<size_t>(n) > left() / size) {
            endsTooSoon();
        }
        return n;
    }

    bool starts(const std::string& s)
    {
        if (left() < s.size() || std::memcmp(at_, s.data(), s.size()) != 0) {
            return false;
        }
        at_ += s.size();
        return true;
    }
    // A table's heading, "<name> <how many>\n": how many.
    size_t table(const char* name)
    {
        if (!starts(name)) {
            throw LeftToOcct {};
        }
        size_t n = 0;
        uint8_t c = byte();
        if (c < '0' || c > '9') {
            throw LeftToOcct {};
        }
        for (; c >= '0' && c <= '9'; c = byte()) {
            n = n * 10 + (c - '0');
            if (n > INT32_MAX) {
                damaged();
            }
        }
        if (c != '\n') {
            throw LeftToOcct {};
        }
        // each takes a byte at least
        if (n > left()) {
            endsTooSoon();
        }
        return n;
    }

private:
    const uint8_t* at_;
    const uint8_t* end_;
};

gp_Pnt poleOf(In& is, const gp_Pnt*)
{
    return is.point();
}

gp_Pnt2d poleOf(In& is, const gp_Pnt2d*)
{
    return is.point2d();
}

// `kept` with these weights. Whether a B-spline is rational, and which way, is
// said when it is made, by whether its weights differ; what is done to it later
// (knots put in, a piece cut out) can leave them all alike and it as rational as
// it was. Read, it would be found not to be, so where it was saved so it is made
// of weights that differ and given its own.
template<class T, class Weights>
occ::handle<T> withWeights(const occ::handle<T>& kept, const Weights& weights)
{
    // `kept` is ours alone, made to be changed
    const_cast<Weights&>(kept->WeightsArray()).CopyValues(weights);
    return kept;
}

template<class Curve, class Point>
occ::handle<Curve> readBezier(In& is)
{
    const bool rational = is.yes();
    const int degree = is.get<char16_t>();
    const int n = is.many(degree + 1, sizeof(Point) + (rational ? sizeof(double) : 0));
    NCollection_Array1<Point> poles(1, n);
    NCollection_Array1<double> weights(1, rational ? n : 1);
    for (int i = 1; i <= n; ++i) {
        poles(i) = poleOf(is, static_cast<const Point*>(nullptr));
        if (rational) {
            weights(i) = is.real();
        }
    }
    return rational ? new Curve(poles, weights) : new Curve(poles);
}

template<class Curve, class Point>
occ::handle<Curve> readBSpline(In& is)
{
    const bool rational = is.yes();
    const bool periodic = is.yes();
    const int degree = is.get<char16_t>();
    int n = is.integer();
    int k = is.integer();
    is.many(n, sizeof(Point) + (rational ? sizeof(double) : 0));
    NCollection_Array1<Point> poles(1, n);
    NCollection_Array1<double> weights(1, rational ? n : 1);
    for (int i = 1; i <= n; ++i) {
        poles(i) = poleOf(is, static_cast<const Point*>(nullptr));
        if (rational) {
            weights(i) = is.real();
        }
    }
    is.many(k, sizeof(double) + sizeof(int));
    NCollection_Array1<double> knots(1, k);
    NCollection_Array1<int> mults(1, k);
    for (int i = 1; i <= k; ++i) {
        knots(i) = is.real();
        mults(i) = is.integer();
    }
    if (!rational) {
        return new Curve(poles, knots, mults, degree, periodic);
    }
    occ::handle<Curve> out = new Curve(poles, weights, knots, mults, degree, periodic);
    if (!out->IsRational()) {
        // weights all alike, kept as weights (`withWeights`)
        NCollection_Array1<double> unlike(1, n);
        unlike.Init(1.0);
        unlike(1) = 2.0;
        const occ::handle<Curve> kept
            = new Curve(poles, unlike, knots, mults, degree, periodic);
        out = withWeights(kept, weights);
    }
    return out;
}

// `BinTools_CurveSet::ReadCurve`
occ::handle<Geom_Curve> readCurve(In& is)
{
    const auto frame = [&is] { return ax2Of(is.axes()); };
    switch (is.byte()) {
        case curve::Line: {
            const gp_Pnt p = is.point();
            const gp_Dir d = is.direction();
            return new Geom_Line(p, d);
        }
        case curve::Circle: {
            const gp_Ax2 a = frame();
            return new Geom_Circle(a, is.real());
        }
        case curve::Ellipse: {
            const gp_Ax2 a = frame();
            const double r1 = is.real(), r2 = is.real();
            return new Geom_Ellipse(a, r1, r2);
        }
        case curve::Parabola: {
            const gp_Ax2 a = frame();
            return new Geom_Parabola(a, is.real());
        }
        case curve::Hyperbola: {
            const gp_Ax2 a = frame();
            const double r1 = is.real(), r2 = is.real();
            return new Geom_Hyperbola(a, r1, r2);
        }
        case curve::Bezier:
            return readBezier<Geom_BezierCurve, gp_Pnt>(is);
        case curve::BSpline:
            return readBSpline<Geom_BSplineCurve, gp_Pnt>(is);
        case curve::Trimmed: {
            const double p1 = is.real(), p2 = is.real();
            const occ::handle<Geom_Curve> of = readCurve(is);
            return new Geom_TrimmedCurve(of, p1, p2, true, !(p1 < p2));
        }
        case curve::Offset: {
            const double by = is.real();
            const gp_Dir d = is.direction();
            const occ::handle<Geom_Curve> of = readCurve(is);
            return new Geom_OffsetCurve(of, by, d);
        }
        default:
            damaged();
    }
}

// `BinTools_Curve2dSet::ReadCurve2d`
occ::handle<Geom2d_Curve> readCurve2d(In& is)
{
    const auto frame = [&is] {
        const auto at = is.get<Two>(), x = is.get<Two>(), y = is.get<Two>();
        return ax22dOf(at, x, y);
    };
    switch (is.byte()) {
        case curve::Line: {
            const gp_Pnt2d p = is.point2d();
            const gp_Dir2d d = is.direction2d();
            return new Geom2d_Line(p, d);
        }
        case curve::Circle: {
            const gp_Ax22d a = frame();
            return new Geom2d_Circle(a, is.real());
        }
        case curve::Ellipse: {
            const gp_Ax22d a = frame();
            const double r1 = is.real(), r2 = is.real();
            return new Geom2d_Ellipse(a, r1, r2);
        }
        case curve::Parabola: {
            const gp_Ax22d a = frame();
            return new Geom2d_Parabola(a, is.real());
        }
        case curve::Hyperbola: {
            const gp_Ax22d a = frame();
            const double r1 = is.real(), r2 = is.real();
            return new Geom2d_Hyperbola(a, r1, r2);
        }
        case curve::Bezier:
            return readBezier<Geom2d_BezierCurve, gp_Pnt2d>(is);
        case curve::BSpline:
            return readBSpline<Geom2d_BSplineCurve, gp_Pnt2d>(is);
        case curve::Trimmed: {
            const double p1 = is.real(), p2 = is.real();
            const occ::handle<Geom2d_Curve> of = readCurve2d(is);
            return new Geom2d_TrimmedCurve(of, p1, p2, true, !(p1 < p2));
        }
        case curve::Offset: {
            const double by = is.real();
            const occ::handle<Geom2d_Curve> of = readCurve2d(is);
            return new Geom2d_OffsetCurve(of, by);
        }
        default:
            damaged();
    }
}

// A surface's poles, row after row, and its weights where it has any.
struct Grid {
    NCollection_Array2<gp_Pnt> poles;
    NCollection_Array2<double> weights;

    Grid(In& is, int nu, int nv, bool rational)
        : poles(1, nu, 1, nv)
        , weights(1, rational ? nu : 1, 1, rational ? nv : 1)
    {
        for (int i = 1; i <= nu; ++i) {
            for (int j = 1; j <= nv; ++j) {
                poles(i, j) = is.point();
                if (rational) {
                    weights(i, j) = is.real();
                }
            }
        }
    }

    // That as many as it takes are left to read, before any memory is.
    static void check(In& is, int nu, int nv, bool rational)
    {
        const size_t each = 3 * sizeof(double) + (rational ? sizeof(double) : 0);
        is.many(nu, each);
        is.many(nv, each * static_cast<size_t>(nu));
    }
};

// `BinTools_SurfaceSet::ReadSurface`
occ::handle<Geom_Surface> readSurface(In& is)
{
    const auto frame = [&is] { return ax3Of(is.axes()); };
    switch (is.byte()) {
        case surface::Plane:
            return new Geom_Plane(frame());
        case surface::Cylinder: {
            const gp_Ax3 a = frame();
            return new Geom_CylindricalSurface(a, is.real());
        }
        case surface::Cone: {
            const gp_Ax3 a = frame();
            const double radius = is.real(), angle = is.real();
            return new Geom_ConicalSurface(a, angle, radius);
        }
        case surface::Sphere: {
            const gp_Ax3 a = frame();
            return new Geom_SphericalSurface(a, is.real());
        }
        case surface::Torus: {
            const gp_Ax3 a = frame();
            const double r1 = is.real(), r2 = is.real();
            return new Geom_ToroidalSurface(a, r1, r2);
        }
        case surface::Extrusion: {
            const gp_Dir d = is.direction();
            const occ::handle<Geom_Curve> of = readCurve(is);
            return new Geom_SurfaceOfLinearExtrusion(of, d);
        }
        case surface::Revolution: {
            const gp_Pnt p = is.point();
            const gp_Dir d = is.direction();
            const occ::handle<Geom_Curve> of = readCurve(is);
            return new Geom_SurfaceOfRevolution(of, gp_Ax1(p, d));
        }
        case surface::Bezier: {
            const bool u = is.yes(), v = is.yes();
            const int ud = is.get<char16_t>(), vd = is.get<char16_t>();
            Grid::check(is, ud + 1, vd + 1, u || v);
            const Grid g(is, ud + 1, vd + 1, u || v);
            return u || v ? new Geom_BezierSurface(g.poles, g.weights)
                          : new Geom_BezierSurface(g.poles);
        }
        case surface::BSpline: {
            const bool u = is.yes(), v = is.yes();
            const bool closedU = is.yes(), closedV = is.yes();
            const int ud = is.get<char16_t>(), vd = is.get<char16_t>();
            const int nu = is.integer(), nv = is.integer();
            const int ku = is.integer(), kv = is.integer();
            Grid::check(is, nu, nv, u || v);
            const Grid g(is, nu, nv, u || v);
            is.many(ku, sizeof(double) + sizeof(int));
            NCollection_Array1<double> uknots(1, ku);
            NCollection_Array1<int> umults(1, ku);
            for (int i = 1; i <= ku; ++i) {
                uknots(i) = is.real();
                umults(i) = is.integer();
            }
            is.many(kv, sizeof(double) + sizeof(int));
            NCollection_Array1<double> vknots(1, kv);
            NCollection_Array1<int> vmults(1, kv);
            for (int i = 1; i <= kv; ++i) {
                vknots(i) = is.real();
                vmults(i) = is.integer();
            }
            if (!u && !v) {
                return new Geom_BSplineSurface(
                    g.poles, uknots, vknots, umults, vmults, ud, vd, closedU, closedV
                );
            }
            const auto of = [&](const NCollection_Array2<double>& weights) {
                return occ::handle<Geom_BSplineSurface>(new Geom_BSplineSurface(
                    g.poles, weights, uknots, vknots, umults, vmults, ud, vd, closedU, closedV
                ));
            };
            const occ::handle<Geom_BSplineSurface> out = of(g.weights);
            const auto asSaved = [&](const occ::handle<Geom_BSplineSurface>& it) {
                return it->IsURational() == u && it->IsVRational() == v;
            };
            if (asSaved(out)) {
                return out;
            }
            // weights alike one way that it was saved as having (`withWeights`)
            NCollection_Array2<double> unlike(1, nu, 1, nv);
            for (int i = 1; i <= nu; ++i) {
                for (int j = 1; j <= nv; ++j) {
                    unlike(i, j) = 1.0 + (v && i == 1 ? 1.0 : 0.0) + (u && j == 1 ? 1.0 : 0.0);
                }
            }
            const occ::handle<Geom_BSplineSurface> kept = of(unlike);
            return asSaved(kept) ? withWeights(kept, g.weights) : out;
        }
        case surface::Trimmed: {
            const double u1 = is.real(), u2 = is.real(), v1 = is.real(), v2 = is.real();
            const occ::handle<Geom_Surface> of = readSurface(is);
            return new Geom_RectangularTrimmedSurface(of, u1, u2, v1, v2);
        }
        case surface::Offset: {
            const double by = is.real();
            const occ::handle<Geom_Surface> of = readSurface(is);
            return new Geom_OffsetSurface(of, by);
        }
        default:
            damaged();
    }
}

// `BinTools_ShapeSet`, as it reads.
class Reader {
public:
    explicit Reader(In in)
        : is(in)
    {}

    TopoDS_Shape read()
    {
        if (!is.starts(std::string("\n") + FORMAT_4 + "\n")) {
            throw LeftToOcct {};
        }
        readLocations();
        table("Curve2ds ", curves2d, readCurve2d);
        table("Curves ", curves, readCurve);
        none("Polygon3D ");
        none("PolygonOnTriangulations ");
        table("Surfaces ", surfaces, readSurface);
        none("Triangulations ");
        const size_t n = is.table("\nTShapes ");
        shapes.reserve(n);
        while (shapes.size() < n) {
            const auto kind = static_cast<TopAbs_ShapeEnum>(is.byte());
            TopoDS_Shape s;
            geometry(kind, s);
            flagsAndParts(s, n);
            shapes.push_back(s);
        }
        return reference(n);
    }

private:
    template<class T>
    using Table = std::vector<occ::handle<T>>;

    template<class T, class Read>
    void table(const char* name, Table<T>& into, Read read)
    {
        const size_t n = is.table(name);
        into.reserve(n);
        while (into.size() < n) {
            into.push_back(read(is));
        }
    }
    void none(const char* name)
    {
        if (is.table(name) != 0) {
            throw LeftToOcct {};
        }
    }

    // What entry `i` (from 1) of a table is.
    template<class T>
    static const occ::handle<T>& at(const Table<T>& table, int i)
    {
        if (i < 1 || static_cast<size_t>(i) > table.size()) {
            damaged();
        }
        return table[static_cast<size_t>(i) - 1];
    }
    // `BinTools_LocationSet::Read`
    void readLocations()
    {
        for (size_t n = is.table("Locations "); n > 0; --n) {
            TopLoc_Location l;
            const uint8_t kind = is.byte();
            if (kind == 1) {
                l = transformOf(is.get<std::array<std::array<double, 4>, 3>>());
            }
            else if (kind == 2) {
                for (int of = is.integer(); of != 0; of = is.integer()) {
                    if (of < 1 || of > locations.Extent()) {
                        damaged();
                    }
                    const int power = is.integer();
                    l = locations(of).Powered(power) * l;
                }
            }
            else {
                damaged();
            }
            if (!l.IsIdentity()) {
                locations.Add(l);
            }
        }
    }
    const TopLoc_Location& location()
    {
        static const TopLoc_Location here;
        const int i = is.integer();
        if (i < 0 || i > locations.Extent()) {
            damaged();
        }
        return i == 0 ? here : locations(i);
    }

    // `ReadShape`
    void geometry(TopAbs_ShapeEnum kind, TopoDS_Shape& s)
    {
        switch (kind) {
            case TopAbs_VERTEX:
                vertex(s);
                break;
            case TopAbs_EDGE:
                edge(s);
                break;
            case TopAbs_WIRE: {
                TopoDS_Wire w;
                builder.MakeWire(w);
                s = w;
                break;
            }
            case TopAbs_FACE:
                face(s);
                break;
            case TopAbs_SHELL: {
                TopoDS_Shell shell;
                builder.MakeShell(shell);
                s = shell;
                break;
            }
            case TopAbs_SOLID: {
                TopoDS_Solid solid;
                builder.MakeSolid(solid);
                s = solid;
                break;
            }
            case TopAbs_COMPSOLID: {
                TopoDS_CompSolid solids;
                builder.MakeCompSolid(solids);
                s = solids;
                break;
            }
            case TopAbs_COMPOUND: {
                TopoDS_Compound compound;
                builder.MakeCompound(compound);
                s = compound;
                break;
            }
            default:
                damaged();
        }
    }

    void vertex(TopoDS_Shape& s)
    {
        TopoDS_Vertex v;
        const double tolerance = is.real();
        const gp_Pnt p = is.point();
        builder.MakeVertex(v, p, tolerance);
        NCollection_List<occ::handle<BRep_PointRepresentation>>& points
            = occ::down_cast<BRep_TVertex>(v.TShape())->ChangePoints();
        const TopLoc_Location here;
        for (uint8_t kind = is.byte(); kind != 0; kind = is.byte()) {
            const double p1 = is.real();
            occ::handle<BRep_PointRepresentation> point;
            if (kind == 1) {
                const int c = is.integer();
                if (c != 0) {
                    point = new BRep_PointOnCurve(p1, at(curves, c), here);
                }
            }
            else if (kind == 2) {
                const int c = is.integer(), on = is.integer();
                point = new BRep_PointOnCurveOnSurface(p1, at(curves2d, c), at(surfaces, on), here);
            }
            else if (kind == 3) {
                const double p2 = is.real();
                point = new BRep_PointOnSurface(p1, p2, at(surfaces, is.integer()), here);
            }
            else {
                damaged();
            }
            const TopLoc_Location& l = location();
            if (!point.IsNull()) {
                point->Location(l);
                points.Append(point);
            }
        }
        s = v;
    }

    void edge(TopoDS_Shape& s)
    {
        TopoDS_Edge e;
        builder.MakeEdge(e);
        const double tolerance = is.real();
        builder.SameParameter(e, is.yes());
        builder.SameRange(e, is.yes());
        builder.Degenerated(e, is.yes());
        for (uint8_t kind = is.byte(); kind != 0; kind = is.byte()) {
            if (kind == 1) {
                const int c = is.integer();
                const TopLoc_Location& l = location();
                const double first = is.real(), last = is.real();
                if (c != 0) {
                    builder.UpdateEdge(e, at(curves, c), l, tolerance);
                    builder.Range(e, first, last, /*Only3d=*/true);
                }
            }
            else if (kind == 2 || kind == 3) {
                const occ::handle<Geom2d_Curve>& c = at(curves2d, is.integer());
                if (kind == 3) {
                    const occ::handle<Geom2d_Curve>& c2 = at(curves2d, is.integer());
                    const auto met = static_cast<GeomAbs_Shape>(is.byte());
                    const occ::handle<Geom_Surface>& on = at(surfaces, is.integer());
                    const TopLoc_Location& l = location();
                    const double first = is.real(), last = is.real();
                    builder.UpdateEdge(e, c, c2, on, l, tolerance);
                    builder.Continuity(e, on, on, l, l, met);
                    builder.Range(e, on, l, first, last);
                }
                else {
                    const occ::handle<Geom_Surface>& on = at(surfaces, is.integer());
                    const TopLoc_Location& l = location();
                    const double first = is.real(), last = is.real();
                    builder.UpdateEdge(e, c, on, l, tolerance);
                    builder.Range(e, on, l, first, last);
                }
            }
            else if (kind == 4) {
                const auto met = static_cast<GeomAbs_Shape>(is.byte());
                const occ::handle<Geom_Surface>& on = at(surfaces, is.integer());
                const TopLoc_Location& l = location();
                const occ::handle<Geom_Surface>& on2 = at(surfaces, is.integer());
                const TopLoc_Location& l2 = location();
                builder.Continuity(e, on, on2, l, l2, met);
            }
            else {
                // (5 to 7 are triangles')
                damaged();
            }
        }
        s = e;
    }

    void face(TopoDS_Shape& s)
    {
        TopoDS_Face f;
        builder.MakeFace(f);
        const bool natural = is.yes();
        const double tolerance = is.real();
        const int on = is.integer();
        const TopLoc_Location& l = location();
        builder.UpdateFace(
            f, on > 0 ? at(surfaces, on) : occ::handle<Geom_Surface>(), l, tolerance
        );
        builder.NaturalRestriction(f, natural);
        if (is.byte() == 2) {
            // triangles, of which there are none
            damaged();
        }
        s = f;
    }

    // `ReadFlagsAndSubs`
    void flagsAndParts(TopoDS_Shape& s, size_t n)
    {
        const bool isFree = is.yes(), modified = is.yes(), checked = is.yes(),
                   orientable = is.yes(), closed = is.yes(), infinite = is.yes(),
                   convex = is.yes();
        for (TopoDS_Shape part = reference(n); !part.IsNull(); part = reference(n)) {
            builder.Add(s, part);
        }
        s.Free(isFree);
        s.Modified(modified);
        s.Checked(checked);
        s.Orientable(orientable);
        s.Closed(closed);
        s.Infinite(infinite);
        s.Convex(convex);
    }

    // `ReadSubs`: a shape by its place among those read, none at a list's end
    TopoDS_Shape reference(size_t n)
    {
        const uint8_t way = is.byte();
        if (way == '*') {
            return {};
        }
        if (way > TopAbs_EXTERNAL) {
            damaged();
        }
        const int i = is.integer();
        if (i < 1 || static_cast<size_t>(i) > n || n - static_cast<size_t>(i) >= shapes.size()) {
            damaged();
        }
        TopoDS_Shape s = shapes[n - static_cast<size_t>(i)];
        s.Orientation(static_cast<TopAbs_Orientation>(way));
        s.Location(location(), false);
        return s;
    }

    In is;
    BRep_Builder builder;
    NCollection_IndexedMap<TopLoc_Location> locations;
    Table<Geom2d_Curve> curves2d;
    Table<Geom_Curve> curves;
    Table<Geom_Surface> surfaces;
    std::vector<TopoDS_Shape> shapes;
};

}  // namespace

struct Writing::Made {
    std::unique_ptr<Writer> writer;
    size_t size = 0;
    // where it was left to OCCT
    std::unique_ptr<std::vector<uint8_t>> occts;
};

bool surface_numbers(const occ::handle<Geom_Surface>& surface, std::vector<uint8_t>& out)
{
    try {
        Out count;
        writeSurface(count, surface);
        out.resize(count.used());
        Out numbers(out.data(), out.size());
        writeSurface(numbers, surface);
        return numbers.used() == out.size();
    }
    catch (const LeftToOcct&) {
        return false;
    }
    catch (const Changed&) {
        return false;
    }
}

Writing::Writing(const Shape& shape)
    : made_(std::make_unique<Made>())
{
    try {
        made_->writer = std::make_unique<Writer>(shape.shape);
        made_->size = made_->writer->size();
    }
    catch (const LeftToOcct&) {
        made_->writer.reset();
        made_->occts = write_binary_occt(shape);
        made_->size = made_->occts->size();
    }
}

Writing::~Writing() = default;

size_t Writing::size() const
{
    return made_->size;
}

bool Writing::write(uint8_t* to, size_t room)
{
    if (room != made_->size) {
        throw Standard_Failure("cad-occt: not the room a shape's bytes take");
    }
    if (made_->occts) {
        std::memcpy(to, made_->occts->data(), room);
        return true;
    }
    try {
        made_->writer->write(to, room);
        return true;
    }
    catch (const Changed&) {
        return false;
    }
}

std::unique_ptr<std::vector<uint8_t>> write_itself(const Shape& shape)
{
    auto out = std::make_unique<std::vector<uint8_t>>();
    try {
        Writer writer(shape.shape, false);
        out->resize(writer.size());
        writer.write(out->data(), out->size());
    }
    // what only OCCT writes, or a shape changed meanwhile: not told
    catch (const LeftToOcct&) {
        out->clear();
    }
    catch (const Changed&) {
        out->clear();
    }
    return out;
}

std::unique_ptr<Writing> start_writing(const Shape& shape)
{
    return std::make_unique<Writing>(shape);
}

std::unique_ptr<std::vector<uint8_t>> write_binary_occt(const Shape& shape)
{
    GrowBuf buf;
    std::ostream out(&buf);
    BinTools::Write(
        shape.shape,
        out,
        /*theWithTriangles=*/false,
        /*theWithNormals=*/false,
        BinTools_FormatVersion_CURRENT
    );
    out.flush();
    return std::make_unique<std::vector<uint8_t>>(std::move(buf.bytes));
}

// What is left to OCCT's reader.
static std::unique_ptr<Shape> readByOcct(rust::Slice<const uint8_t> bytes)
{
    SliceBuf buf(bytes.data(), bytes.size());
    std::istream in(&buf);
    auto out = std::make_unique<Shape>();
    BinTools::Read(out->shape, in);
    if (in.fail()) {
        throw Standard_Failure("cad-occt: the shape's bytes end too soon");
    }
    return out;
}

std::unique_ptr<Shape> read_binary(rust::Slice<const uint8_t> bytes)
{
    try {
        auto out = std::make_unique<Shape>();
        out->shape = Reader(In(bytes.data(), bytes.size())).read();
        return out;
    }
    catch (const LeftToOcct&) {
        return readByOcct(bytes);
    }
}

}  // namespace cad_occt
