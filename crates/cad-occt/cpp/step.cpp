// SPDX-License-Identifier: LGPL-2.1-or-later
//
// STEP (step.h): reading a file through XCAF into the shapes an
// Import makes bodies of, and writing a part's bodies a product each.
//
// Reading follows FreeCAD's importer
// (ImportOCAF2, src/Mod/Import/App, with the kernel's preferences: an
// object per product and per placement, nothing merged, hidden parts by
// choice) and then makes of it, without FreeCAD's document in between:
// each placed product of the file (a leaf of its assembly tree), its
// product's name, its placement's, and the assembly names above it,
// split into what makes a body each. The names the file gives a
// product's solids and surface models come from the reader itself
// (ReadSubshapeNames, for this read only), where the kernel parses the
// file's text again for them.

#include "cad-occt/cpp/step.h"

#include <algorithm>
#include <mutex>
#include <sstream>
#include <streambuf>

#include <APIHeaderSection_MakeHeader.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <DESTEP_Parameters.hxx>
#include <GProp_GProps.hxx>
#include <IFSelect_ReturnStatus.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_Sequence.hxx>
#include <Quantity_Color.hxx>
#include <STEPCAFControl_Controller.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <ShapeProcess.hxx>
#include <StepData_StepModel.hxx>
#include <StepRepr_RepresentationItem.hxx>
#include <StepShape_ManifoldSolidBrep.hxx>
#include <StepShape_ShellBasedSurfaceModel.hxx>
#include <TCollection_AsciiString.hxx>
#include <TCollection_ExtendedString.hxx>
#include <TCollection_HAsciiString.hxx>
#include <TDF_Label.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Document.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_TShape.hxx>
#include <TransferBRep.hxx>
#include <Transfer_Binder.hxx>
#include <Transfer_TransientProcess.hxx>
#include <UnitsMethods_LengthUnit.hxx>
#include <XCAFApp_Application.hxx>
#include <XCAFDoc_ColorTool.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <XSControl_TransferReader.hxx>
#include <XSControl_WorkSession.hxx>
#include <gp_Pnt.hxx>
#include <unordered_map>
#include <gp_Trsf.hxx>

#include "cad-occt/src/step_ffi.rs.h"

namespace cad_occt {

namespace {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

// OCCT's STEP controllers register themselves in process-wide tables the
// first time a reader or writer is made: once, before any thread makes one.
void initStep()
{
    static std::once_flag once;
    std::call_once(once, [] { STEPCAFControl_Controller::Init(); });
}

// Writing goes through OCCT's writer one at a time; its model is the call's own.
std::mutex& writeLock()
{
    static std::mutex lock;
    return lock;
}

// What OCCT's long STEP steps ask: stop when the task's flag says so, and
// how far they are, kept for Rust to read.
class Indicator: public Message_ProgressIndicator {
public:
    Indicator(const CancelFlag& cancel, const StepProgress& progress)
        : cancel_(cancel)
        , progress_(progress)
    {}

protected:
    bool UserBreak() override { return cancel_.check(); }
    void Show(const Message_ProgressScope&, const bool) override
    {
        progress_.set(GetPosition());
    }

private:
    const CancelFlag& cancel_;
    const StepProgress& progress_;
};

// The file's bytes as a stream that moves `scope` on by what the parser
// takes (OCCT's parser reports nothing while it reads, most of a big
// file's read) and ends early when the task stops: the parse then fails at
// once (FreeCAD's patch 0005, ReaderStep.cpp, from memory here).
class CountingBuf: public std::streambuf {
public:
    CountingBuf(const uint8_t* data, size_t size, Message_ProgressScope& scope)
        : data_(data)
        , size_(size)
        , scope_(scope)
    {}
    bool broken() const { return broken_; }

protected:
    int_type underflow() override
    {
        if (gptr() < egptr()) {
            return traits_type::to_int_type(*gptr());
        }
        if (at_ >= size_) {
            return traits_type::eof();
        }
        if (scope_.UserBreak()) {
            broken_ = true;
            return traits_type::eof();
        }
        size_t n = std::min(chunk, size_ - at_);
        // the stream only reads: the buffer is the caller's, never written
        char* p = const_cast<char*>(reinterpret_cast<const char*>(data_ + at_));
        setg(p, p, p + n);
        at_ += n;
        scope_.Next(static_cast<double>(n));
        return traits_type::to_int_type(*gptr());
    }

private:
    static constexpr size_t chunk = 1 << 20;
    const uint8_t* data_;
    size_t size_;
    size_t at_ = 0;
    Message_ProgressScope& scope_;
    bool broken_ = false;
};

// UTF-8 of an extended string, the white space round it trimmed.
std::string utf8Trimmed(const TCollection_ExtendedString& ext)
{
    std::string text(static_cast<size_t>(ext.LengthOfCString()) + 1, '\0');
    char* out = text.data();
    ext.ToUTF8CString(out);
    text.resize(std::char_traits<char>::length(text.c_str()));
    const char* space = " \t\n\r\f\v";
    size_t first = text.find_first_not_of(space);
    if (first == std::string::npos) {
        return {};
    }
    size_t last = text.find_last_not_of(space);
    return text.substr(first, last - first + 1);
}

// A label's name as FreeCAD's importer reads it (Import::Tools::labelName):
// UTF-8, with the white space round it trimmed.
std::string labelName(const TDF_Label& label)
{
    occ::handle<TDataStd_Name> name;
    if (label.IsNull() || !label.FindAttribute(TDataStd_Name::GetID(), name)) {
        return {};
    }
    return utf8Trimmed(name->Get());
}

// The name an object of a label gets in FreeCAD's importer
// (ImportOCAF2::getLabelName, UseBaseName off): a placement's own name,
// else its product's.
std::string objectName(const TDF_Label& label)
{
    if (label.IsNull()) {
        return {};
    }
    if (!XCAFDoc_ShapeTool::IsReference(label)) {
        return labelName(label);
    }
    std::string name = labelName(label);
    TDF_Label referred;
    if (name.empty() && XCAFDoc_ShapeTool::GetReferredShape(label, referred)) {
        name = labelName(referred);
    }
    return name;
}

bool hasVertex(const TopoDS_Shape& s)
{
    return !s.IsNull() && TopExp_Explorer(s, TopAbs_VERTEX).More();
}

// A shape's children as FreeCAD's `childShapes()` gives them: its
// orientation and location carried down.
std::vector<TopoDS_Shape> children(const TopoDS_Shape& s)
{
    std::vector<TopoDS_Shape> out;
    for (TopoDS_Iterator it(s); it.More(); it.Next()) {
        out.push_back(it.Value());
    }
    return out;
}

double volumeOf(const TopoDS_Shape& s)
{
    GProp_GProps props;
    BRepGProp::VolumeProperties(s, props);
    return props.Mass();
}

// FreeCAD's `Part.Solid(shape)` (TopoShape::makeElementSolid): a solid of
// every shell, oriented to be closed outward.
TopoDS_Shape solidOfShells(const TopoDS_Shape& shape)
{
    BRepBuilderAPI_MakeSolid make;
    int count = 0;
    ShapeMap shells;
    TopExp::MapShapes(shape, TopAbs_SHELL, shells);
    for (int i = 1; i <= shells.Extent(); ++i) {
        make.Add(TopoDS::Shell(shells(i)));
        ++count;
    }
    if (count == 0 || !make.IsDone()) {
        throw Standard_Failure("no solid could be made of these shells");
    }
    TopoDS_Solid solid = make.Solid();
    BRepLib::OrientClosedSolid(solid);
    return solid;
}

// step.py's `_solid_of`: a closed shell as a solid, its volume positive.
TopoDS_Shape solidOf(const TopoDS_Shape& shell)
{
    TopoDS_Shape solid = solidOfShells(shell);
    if (volumeOf(solid) < 0) {
        solid.Reverse();
    }
    return solid;
}

Bnd_Box boxOf(const TopoDS_Shape& s)
{
    Bnd_Box box;
    BRepBndLib::Add(s, box);
    box.SetGap(0.0);
    return box;
}

// FreeCAD's BoundBox.isInside(box): `inner` within `outer`, edges included.
bool boxInside(const Bnd_Box& outer, const Bnd_Box& inner)
{
    if (outer.IsVoid() || inner.IsVoid()) {
        return false;
    }
    double a[6], b[6];
    outer.Get(a[0], a[1], a[2], a[3], a[4], a[5]);
    inner.Get(b[0], b[1], b[2], b[3], b[4], b[5]);
    return b[0] >= a[0] && b[1] >= a[1] && b[2] >= a[2] && b[3] <= a[3] && b[4] <= a[4]
        && b[5] <= a[5];
}

// FreeCAD's Shape.isInside(point, tolerance, True) of a solid: inside, or
// on one of its faces.
bool pointInside(const TopoDS_Shape& solid, const gp_Pnt& p, double tolerance)
{
    BRepClass3d_SolidClassifier classifier(solid);
    classifier.Perform(p, tolerance);
    return classifier.State() == TopAbs_IN || classifier.IsOnAFace();
}

TopoDS_Shape firstOf(const TopoDS_Shape& s, TopAbs_ShapeEnum kind)
{
    ShapeMap map;
    TopExp::MapShapes(s, kind, map);
    return map.Extent() > 0 ? map(1) : TopoDS_Shape();
}

TopoDS_Compound compoundOf(const std::vector<TopoDS_Shape>& shapes)
{
    BRep_Builder builder;
    TopoDS_Compound c;
    builder.MakeCompound(c);
    for (const auto& s : shapes) {
        builder.Add(c, s);
    }
    return c;
}

bool closedShell(const TopoDS_Shape& s)
{
    return s.ShapeType() == TopAbs_SHELL && BRep_Tool::IsClosed(s);
}

// step.py's `_closed`: closed shells as solids, each one inside another a
// void of it (the biggest first, each against those taken already).
std::vector<TopoDS_Shape> closedSolids(const std::vector<TopoDS_Shape>& shells)
{
    size_t n = shells.size();
    std::vector<TopoDS_Shape> solids;
    std::vector<double> volumes;
    for (const auto& s : shells) {
        solids.push_back(solidOf(s));
        volumes.push_back(std::abs(volumeOf(solids.back())));
    }
    std::vector<size_t> order(n);
    for (size_t i = 0; i < n; ++i) {
        order[i] = i;
    }
    std::stable_sort(order.begin(), order.end(), [&](size_t a, size_t b) {
        return volumes[a] > volumes[b];
    });
    std::vector<size_t> outer;
    std::vector<std::vector<size_t>> voids(n);
    for (size_t i : order) {
        bool hosted = false;
        TopoDS_Shape vertex = firstOf(shells[i], TopAbs_VERTEX);
        for (size_t j : outer) {
            if (vertex.IsNull()) {
                break;
            }
            gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(vertex));
            if (pointInside(solids[j], p, 1e-6) && boxInside(boxOf(solids[j]), boxOf(solids[i]))) {
                voids[j].push_back(i);
                hosted = true;
                break;
            }
        }
        if (!hosted) {
            outer.push_back(i);
        }
    }
    std::sort(outer.begin(), outer.end());
    std::vector<TopoDS_Shape> out;
    for (size_t j : outer) {
        if (voids[j].empty()) {
            out.push_back(solids[j]);
            continue;
        }
        std::vector<TopoDS_Shape> all {firstOf(solids[j], TopAbs_SHELL)};
        for (size_t i : voids[j]) {
            all.push_back(firstOf(solids[i], TopAbs_SHELL).Reversed());
        }
        out.push_back(solidOfShells(compoundOf(all)));
    }
    return out;
}

// step.py's `_sewn`: loose faces and open shells sewn where their edges
// meet (FreeCAD's `sewShape`): shells, open or closed, and what did not
// join, its faces together.
std::vector<TopoDS_Shape> sewn(const std::vector<TopoDS_Shape>& shapes, double tolerance)
{
    TopoDS_Shape whole;
    try {
        BRepBuilderAPI_Sewing sew(tolerance);
        sew.Load(compoundOf(shapes));
        sew.Perform();
        whole = sew.SewedShape();
    }
    catch (const Standard_Failure&) {
        return shapes;
    }
    ShapeMap shells;
    TopExp::MapShapes(whole, TopAbs_SHELL, shells);
    ShapeMap joined;
    std::vector<TopoDS_Shape> out;
    for (int i = 1; i <= shells.Extent(); ++i) {
        out.push_back(shells(i));
        TopExp::MapShapes(shells(i), TopAbs_FACE, joined);
    }
    ShapeMap faces;
    TopExp::MapShapes(whole, TopAbs_FACE, faces);
    std::vector<TopoDS_Shape> loose;
    for (int i = 1; i <= faces.Extent(); ++i) {
        if (!joined.Contains(faces(i))) {
            loose.push_back(faces(i));
        }
    }
    if (!loose.empty()) {
        out.push_back(loose.size() == 1 ? loose.front() : TopoDS_Shape(compoundOf(loose)));
    }
    return out;
}

// The reader, its name conversion public: names read from the file's
// model as the reader converts a product's (its code page).
class NamingReader: public STEPCAFControl_Reader {
public:
    using STEPCAFControl_Reader::convertName;
};

// The names the file gives its solids and surface models (STEP's
// MANIFOLD_SOLID_BREP, its BREP_WITH_VOIDS and FACETED_BREP, and
// SHELL_BASED_SURFACE_MODEL: what the kernel reads from the text,
// step.py's `_SOLID_ITEMS`), by the shape each was read into: from the
// reader's own record of what it made of each entity, once a file.
class ItemNames {
public:
    explicit ItemNames(const NamingReader& reader)
    {
        occ::handle<XSControl_WorkSession> ws = reader.Reader().WS();
        if (ws.IsNull() || ws->TransferReader().IsNull()) {
            return;
        }
        occ::handle<Transfer_TransientProcess> tp = ws->TransferReader()->TransientProcess();
        if (tp.IsNull()) {
            return;
        }
        for (int i = 1; i <= tp->NbMapped(); ++i) {
            auto item = occ::down_cast<StepRepr_RepresentationItem>(tp->Mapped(i));
            if (item.IsNull()
                || !(item->IsKind(STANDARD_TYPE(StepShape_ManifoldSolidBrep))
                     || item->IsKind(STANDARD_TYPE(StepShape_ShellBasedSurfaceModel)))) {
                continue;
            }
            occ::handle<TCollection_HAsciiString> name = item->Name();
            if (name.IsNull() || name->IsEmpty()) {
                continue;
            }
            TopoDS_Shape shape = TransferBRep::ShapeResult(tp->MapItem(i));
            if (shape.IsNull()) {
                continue;
            }
            std::string text = utf8Trimmed(reader.convertName(name->String()));
            if (!text.empty()) {
                names_.emplace(shape.TShape().get(), text);
            }
        }
    }

    // the name of the item `shape` was read from, wherever it is placed
    std::string of(const TopoDS_Shape& shape) const
    {
        if (names_.empty() || shape.IsNull()) {
            return {};
        }
        auto it = names_.find(shape.TShape().get());
        return it == names_.end() ? std::string() : it->second;
    }

    bool empty() const { return names_.empty(); }

private:
    std::unordered_map<const TopoDS_TShape*, std::string> names_;
};

// step.py's `pieces` of one placed shape: a body each for its solids,
// closed shells (made solids), open shells and surface models, then its
// loose faces together; curves and points counted. Walked beside the
// product's own shape (`proto`, the same structure unplaced), whose
// solids and surface models the file may name (`name`).
class Pieces {
public:
    Pieces(const ItemNames& names, bool sew, double tolerance)
        : names_(names)
        , sew_(sew)
        , tolerance_(tolerance)
    {}

    void walk(const TopoDS_Shape& s, const std::string& inherited)
    {
        std::string name = inherited;
        TopAbs_ShapeEnum t = s.ShapeType();
        if (t == TopAbs_COMPOUND || t == TopAbs_COMPSOLID || t == TopAbs_SOLID || t == TopAbs_SHELL) {
            std::string own = names_.of(s);
            if (!own.empty()) {
                name = own;
            }
        }
        if (t == TopAbs_COMPOUND || t == TopAbs_COMPSOLID) {
            std::vector<TopoDS_Shape> kids = children(s);
            bool shells = kids.size() > 1 && t == TopAbs_COMPOUND
                && std::all_of(kids.begin(), kids.end(), [](const TopoDS_Shape& k) {
                       return k.ShapeType() == TopAbs_SHELL;
                   });
            if (shells) {
                items.push_back(name);
                model(kids, name);
                return;
            }
            for (const auto& kid : kids) {
                walk(kid, name);
            }
            return;
        }
        switch (t) {
            case TopAbs_SOLID:
                items.push_back(name);
                add(0, name, s);
                break;
            case TopAbs_SHELL:
                items.push_back(name);
                if (BRep_Tool::IsClosed(s)) {
                    add(0, name, solidOf(s));
                }
                else if (sew_) {
                    open_.push_back(s);
                }
                else {
                    add(1, name, s);
                }
                break;
            case TopAbs_FACE:
                faces_.push_back(s);
                break;
            case TopAbs_WIRE:
            case TopAbs_EDGE:
                ++curves;
                break;
            case TopAbs_VERTEX:
                ++points;
                break;
            default:
                break;
        }
    }

    // what is left once walked: the sewing, the loose faces
    void finish()
    {
        loose = static_cast<uint32_t>(faces_.size());
        if (sew_ && (!faces_.empty() || !open_.empty())) {
            std::vector<TopoDS_Shape> all = open_;
            all.insert(all.end(), faces_.begin(), faces_.end());
            for (const auto& shell : sewn(all, tolerance_)) {
                if (closedShell(shell)) {
                    add(0, {}, solidOf(shell));
                }
                else {
                    add(1, {}, shell);
                }
            }
            faces_.clear();
        }
        if (!faces_.empty()) {
            add(1, {}, faces_.size() == 1 ? faces_.front() : TopoDS_Shape(compoundOf(faces_)));
        }
    }

    std::vector<StepRead::Piece> out;
    // the file's names of the solids and surface models walked, in its
    // order, "" for one it names nothing: what the kernel matches a
    // product's bodies to by place (`_own_names`)
    std::vector<std::string> items;
    uint32_t curves = 0;
    uint32_t points = 0;
    uint32_t loose = 0;

private:
    void add(uint8_t kind, const std::string& name, const TopoDS_Shape& shape)
    {
        out.push_back({kind, name, shape});
    }

    // one surface model's shells: one body
    void model(std::vector<TopoDS_Shape> shells, const std::string& name)
    {
        if (sew_) {
            std::vector<TopoDS_Shape> open, closed;
            for (const auto& s : shells) {
                (closedShell(s) ? closed : open).push_back(s);
            }
            if (!open.empty()) {
                for (const auto& s : sewn(open, tolerance_)) {
                    closed.push_back(s);
                }
                shells = closed;
            }
        }
        bool allClosed = std::all_of(shells.begin(), shells.end(), [](const TopoDS_Shape& s) {
            return closedShell(s);
        });
        if (allClosed) {
            for (const auto& solid : closedSolids(shells)) {
                add(0, name, solid);
            }
        }
        else {
            add(1, name, compoundOf(shells));
        }
    }

    const ItemNames& names_;
    bool sew_;
    double tolerance_;
    std::vector<TopoDS_Shape> faces_;
    std::vector<TopoDS_Shape> open_;
};

// The file's tree walked as FreeCAD's importer makes objects of it and the
// kernel walks those (`_leaves`): every placement of every product that is
// no assembly, placed by every placement above it.
class Walker {
public:
    Walker(
        const occ::handle<XCAFDoc_ShapeTool>& shapes,
        const occ::handle<XCAFDoc_ColorTool>& colors,
        const ItemNames& names,
        const StepOptions& options,
        const CancelFlag& cancel,
        StepRead& read
    )
        : shapes_(shapes)
        , colors_(colors)
        , names_(names)
        , options_(options)
        , cancel_(cancel)
        , read_(read)
    {}

    void walk(
        const TDF_Label& label,
        const TopoDS_Shape& shape,
        const TopLoc_Location& placed,
        const std::vector<std::string>& above,
        int depth
    )
    {
        if (cancel_.is_cancelled()) {
            throw Cancelled();
        }
        if (shape.IsNull()) {
            return;
        }
        TopoDS_Shape base = shape.Located(TopLoc_Location());
        TDF_Label product = shapes_->FindShape(base);
        std::string own = objectName(label);
        if (product.IsNull() || !XCAFDoc_ShapeTool::IsAssembly(product)) {
            if (!hasVertex(base)) {
                return;
            }
            StepRead::Leaf leaf;
            leaf.product = labelName(product);
            leaf.instance = own.empty() ? leaf.product : own;
            leaf.within = join(above);
            leaf.shape = base.Located(placed);
            Pieces pieces(names_, options_.sew, options_.sew_tolerance);
            pieces.walk(leaf.shape, {});
            pieces.finish();
            leaf.pieces = std::move(pieces.out);
            leaf.faces = pieces.loose;
            leaf.items = std::move(pieces.items);
            read_.curves += pieces.curves;
            read_.points += pieces.points;
            read_.leaves.push_back(std::move(leaf));
            return;
        }
        // an assembly: its name for those inside it, then each placement
        // in it, in the order its shape holds them
        std::vector<std::string> inside = above;
        inside.insert(inside.begin(), own.empty() ? labelName(product) : own);
        if (depth >= 64) {
            return;
        }
        for (TopoDS_Iterator it(base, false, false); it.More(); it.Next()) {
            const TopoDS_Shape& child = it.Value();
            if (child.IsNull()) {
                continue;
            }
            TDF_Label childLabel;
            shapes_->Search(child, childLabel, true, true, false);
            if (!childLabel.IsNull() && !options_.hidden && !colors_->IsVisible(childLabel)) {
                continue;
            }
            walk(childLabel, child, placed * child.Location(), inside, depth + 1);
        }
    }

private:
    // the assembly names above a leaf, nearest first, a line each
    static std::string join(const std::vector<std::string>& names)
    {
        std::string out;
        for (size_t i = 0; i < names.size(); ++i) {
            if (i > 0) {
                out += '\n';
            }
            out += names[i];
        }
        return out;
    }

    occ::handle<XCAFDoc_ShapeTool> shapes_;
    occ::handle<XCAFDoc_ColorTool> colors_;
    const ItemNames& names_;
    const StepOptions& options_;
    const CancelFlag& cancel_;
    StepRead& read_;
};

occ::handle<TDocStd_Document> newDocument()
{
    // a document of its own, never in the application's session: reads
    // and writes on several threads at once share nothing there
    occ::handle<TDocStd_Document> doc = new TDocStd_Document("MDTV-XCAF");
    XCAFApp_Application::GetApplication()->InitDocument(doc);
    return doc;
}

gp_Trsf trsfOf(const std::array<double, 12>& m)
{
    gp_Trsf t;
    t.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11]);
    return t;
}

}  // namespace

std::shared_ptr<StepProgress> new_step_progress()
{
    return std::make_shared<StepProgress>();
}

uint32_t StepRead::leaf_count() const
{
    return static_cast<uint32_t>(leaves.size());
}

StepLeafInfo StepRead::leaf(uint32_t index) const
{
    const Leaf& l = leaves.at(index);
    StepLeafInfo out;
    out.product = rust::String(l.product);
    out.instance = rust::String(l.instance);
    out.within = rust::String(l.within);
    out.pieces = static_cast<uint32_t>(l.pieces.size());
    out.faces = l.faces;
    for (const auto& item : l.items) {
        out.items.push_back(rust::String(item));
    }
    return out;
}

std::unique_ptr<Shape> StepRead::leaf_shape(uint32_t index) const
{
    auto out = std::make_unique<Shape>();
    out->shape = leaves.at(index).shape;
    return out;
}

StepPieceInfo StepRead::piece(uint32_t leaf, uint32_t index) const
{
    const Piece& p = leaves.at(leaf).pieces.at(index);
    StepPieceInfo out;
    out.kind = p.kind;
    out.name = rust::String(p.name);
    return out;
}

std::unique_ptr<Shape> StepRead::piece_shape(uint32_t leaf, uint32_t index) const
{
    auto out = std::make_unique<Shape>();
    out->shape = leaves.at(leaf).pieces.at(index).shape;
    return out;
}

std::unique_ptr<Shape> nth_solid(const Shape& shape, uint32_t index)
{
    ShapeMap solids;
    TopExp::MapShapes(shape.shape, TopAbs_SOLID, solids);
    if (index < 1 || static_cast<int>(index) > solids.Extent()) {
        throw Standard_Failure("cad-occt: no such solid");
    }
    auto out = std::make_unique<Shape>();
    out->shape = solids(static_cast<int>(index));
    return out;
}

std::unique_ptr<StepRead> read_step(
    rust::Slice<const uint8_t> bytes,
    const StepOptions& options,
    const CancelFlag& cancel,
    const StepProgress& progress
)
{
    initStep();
    occ::handle<Indicator> indicator = new Indicator(cancel, progress);
    // parsing the file is a fifth of the read, making its shapes the rest
    // (as the app's FreeCAD reports it, patch 0005)
    Message_ProgressScope scope(indicator->Start(), "Reading STEP", 10.0);

    NamingReader reader;
    reader.SetNameMode(true);
    // a part the file hides is said with its colours (INVISIBILITY)
    reader.SetColorMode(true);
    reader.SetLayerMode(false);
    reader.SetPropsMode(false);
    reader.SetSHUOMode(false);
    reader.SetGDTMode(false);
    reader.SetMatMode(false);
    reader.SetViewMode(false);
    reader.SetMetaMode(false);
    reader.SetProductMetaMode(false);

    // this read's settings, never OCCT's statics; the names of solids and
    // surface models come from the reader's record (ItemNames), so no
    // sub-shape labels are made for them
    DESTEP_Parameters params;
    params.ReadSubshapeNames = false;

    double size = static_cast<double>(bytes.size());
    Message_ProgressScope parse(scope.Next(2.0), "Parsing", size > 0.0 ? size : 1.0);
    CountingBuf counted(bytes.data(), bytes.size(), parse);
    std::istream in(&counted);
    IFSelect_ReturnStatus status = reader.ChangeReader().ReadStream("file.step", params, in);
    parse.Close();
    if (counted.broken() || cancel.is_cancelled()) {
        throw Cancelled();
    }
    if (status != IFSelect_RetDone) {
        throw Standard_Failure("not a STEP file that reads");
    }

    occ::handle<TDocStd_Document> doc = newDocument();
    // its lengths in millimetres, whatever the file's unit
    XCAFDoc_DocumentTool::SetLengthUnit(doc, 1.0, UnitsMethods_LengthUnit_Millimeter);
    bool transferred = reader.Transfer(doc, scope.Next(8.0));
    if (cancel.is_cancelled()) {
        throw Cancelled();
    }

    auto read = std::make_unique<StepRead>();
    if (!transferred) {
        return read;
    }
    occ::handle<XCAFDoc_ShapeTool> shapes = XCAFDoc_DocumentTool::ShapeTool(doc->Main());
    occ::handle<XCAFDoc_ColorTool> colors = XCAFDoc_DocumentTool::ColorTool(doc->Main());
    NCollection_Sequence<TDF_Label> roots;
    shapes->GetFreeShapes(roots);
    ItemNames names(reader);
    Walker walker(shapes, colors, names, options, cancel, *read);
    for (int i = 1; i <= roots.Length(); ++i) {
        const TDF_Label& root = roots.Value(i);
        if (!options.hidden && !colors->IsVisible(root)) {
            continue;
        }
        TopoDS_Shape shape = XCAFDoc_ShapeTool::GetShape(root);
        walker.walk(root, shape, shape.Location(), {}, 0);
    }
    return read;
}

// ------------------------------------------------------------- writing

struct StepWriter::Impl {
    occ::handle<TDocStd_Document> doc;
    occ::handle<XCAFDoc_ShapeTool> shapes;
    // each product's or assembly's label, and the location its shape had
    std::vector<std::pair<TDF_Label, TopLoc_Location>> labels;
    // a product was coloured: the file carries colours
    bool coloured = false;
};

StepWriter::StepWriter()
    : impl_(std::make_unique<Impl>())
{
    initStep();
    impl_->doc = newDocument();
    XCAFDoc_DocumentTool::SetLengthUnit(impl_->doc, 1.0, UnitsMethods_LengthUnit_Millimeter);
    impl_->shapes = XCAFDoc_DocumentTool::ShapeTool(impl_->doc->Main());
}

StepWriter::~StepWriter() = default;

int32_t StepWriter::add_part(rust::Str name, const Shape& shape)
{
    // the product is the shape where it is made; where it stands is its
    // placement's (as FreeCAD's exporter writes a feature's placement)
    TopLoc_Location own = shape.shape.Location();
    TopoDS_Shape bare = shape.shape.Located(TopLoc_Location());
    // a body is a product of its own, under its own name: one that shares
    // another's geometry (an assembly's instances read in) is a copy, not
    // a second placement of the first's product, which would carry one
    // name for both (FreeCAD's exporter shares it, ExportOCAF2.cpp's
    // FindShape, and read again they are numbered)
    TDF_Label existing;
    if (impl_->shapes->FindShape(bare, existing)) {
        BRepBuilderAPI_Copy copy(bare, true, false);
        bare = copy.Shape();
    }
    TDF_Label label = impl_->shapes->AddShape(bare, false, false);
    TDataStd_Name::Set(label, TCollection_ExtendedString(std::string(name).c_str(), true));
    impl_->labels.emplace_back(label, own);
    return static_cast<int32_t>(impl_->labels.size() - 1);
}

int32_t StepWriter::add_assembly(rust::Str name)
{
    TDF_Label label = impl_->shapes->NewShape();
    TDataStd_Name::Set(label, TCollection_ExtendedString(std::string(name).c_str(), true));
    impl_->labels.emplace_back(label, TopLoc_Location());
    return static_cast<int32_t>(impl_->labels.size() - 1);
}

void StepWriter::add_component(
    int32_t assembly,
    int32_t child,
    rust::Str instance,
    std::array<double, 12> location
)
{
    if (assembly < 0 || child < 0 || static_cast<size_t>(assembly) >= impl_->labels.size()
        || static_cast<size_t>(child) >= impl_->labels.size()) {
        throw Standard_Failure("no such product to place");
    }
    const auto& [parent, _] = impl_->labels[assembly];
    const auto& [label, own] = impl_->labels[child];
    TopLoc_Location at = TopLoc_Location(trsfOf(location)) * own;
    TDF_Label component = impl_->shapes->AddComponent(parent, label, at);
    if (component.IsNull()) {
        throw Standard_Failure("the product could not be placed");
    }
    TDataStd_Name::Set(component, TCollection_ExtendedString(std::string(instance).c_str(), true));
}

void StepWriter::set_colour(int32_t product, std::array<uint8_t, 3> rgb)
{
    if (product < 0 || static_cast<size_t>(product) >= impl_->labels.size()) {
        throw Standard_Failure("no such product to colour");
    }
    const TDF_Label& label = impl_->labels[product].first;
    occ::handle<XCAFDoc_ColorTool> colors = XCAFDoc_DocumentTool::ColorTool(impl_->doc->Main());
    // the surface colour of the product's shape, as other systems write a
    // body's; OCCT writes a colour as sRGB (STEPConstruct_Styles::EncodeColor)
    const Quantity_Color colour(rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0, Quantity_TOC_sRGB);
    colors->SetColor(label, colour, XCAFDoc_ColorSurf);
    impl_->coloured = true;
}

std::unique_ptr<std::vector<uint8_t>> StepWriter::write(
    rust::Str system,
    const CancelFlag& cancel,
    const StepProgress& progress
)
{
    std::lock_guard<std::mutex> lock(writeLock());
    impl_->shapes->UpdateAssemblies();
    occ::handle<Indicator> indicator = new Indicator(cancel, progress);
    Message_ProgressScope scope(indicator->Start(), "Writing STEP", 10.0);

    STEPCAFControl_Writer writer;
    writer.SetNameMode(true);
    // colours only where a product has one: a file of none is written as
    // it was before colours were
    writer.SetColorMode(impl_->coloured);
    writer.SetLayerMode(false);
    writer.SetPropsMode(false);
    writer.SetSHUOMode(false);
    // FreeCAD's workaround for OCCT 7.9 and on (WriterStep.cpp): the
    // default shape fixes, splitting common vertices and directing faces
    writer.SetShapeFixParameters(DESTEP_Parameters::GetDefaultShapeFixParameters());
    ShapeProcess::OperationsFlags flags;
    flags.set(ShapeProcess::Operation::SplitCommonVertex);
    flags.set(ShapeProcess::Operation::DirectFaces);
    writer.SetShapeProcessFlags(flags);

    // this write's settings, never OCCT's statics: an assembly as one,
    // AP214 as FreeCAD writes, millimetres
    DESTEP_Parameters params;
    params.WriteAssembly = DESTEP_Parameters::WriteMode_Assembly_On;
    params.WriteSchema = DESTEP_Parameters::WriteMode_StepSchema_AP214IS;
    params.WriteUnit = UnitsMethods_LengthUnit_Millimeter;
    params.WriteProps = false;
    params.WriteColor = impl_->coloured;
    params.WriteLayer = false;
    // no curves in the surfaces' parameters, as FreeCAD writes by default
    // (Part's OCAF ImportExportSettings: WriteSurfaceCurveMode 0, "to
    // minimize the size of the resulting STEP file"); a reader makes them
    params.WriteSurfaceCurMode = false;
    bool done = writer.Transfer(impl_->doc, params, STEPControl_AsIs, nullptr, scope.Next(8.0));
    if (cancel.is_cancelled()) {
        throw Cancelled();
    }
    if (!done) {
        throw Standard_Failure("the bodies could not be written as STEP");
    }
    APIHeaderSection_MakeHeader header(writer.ChangeWriter().Model());
    header.SetAuthorValue(1, new TCollection_HAsciiString(""));
    header.SetOrganizationValue(1, new TCollection_HAsciiString(""));
    // the program a reader names as the file's maker: the caller's, so this
    // crate names no product (cad-brand)
    std::string maker(system.data(), system.size());
    header.SetOriginatingSystem(new TCollection_HAsciiString(maker.c_str()));
    header.SetDescriptionValue(1, new TCollection_HAsciiString((maker + " Model").c_str()));
    std::ostringstream out;
    IFSelect_ReturnStatus status = writer.WriteStream(out);
    if (status != IFSelect_RetDone) {
        throw Standard_Failure("the STEP file could not be made");
    }
    scope.Next(2.0);
    std::string text = out.str();
    return std::make_unique<std::vector<uint8_t>>(text.begin(), text.end());
}

std::unique_ptr<StepWriter> new_step_writer()
{
    return std::make_unique<StepWriter>();
}

}  // namespace cad_occt
