// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Shapes that lie on each other along freeform faces, for each file that
// builds a boolean (coincident.cpp says why).

#pragma once

#include <BOPAlgo_PaveFiller.hxx>
#include <BOPAlgo_SectionAttribute.hxx>
#include <BOPDS_Iterator.hxx>
#include <Message_ProgressRange.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS_Shape.hxx>
#include <memory>
#include <set>
#include <utility>
#include <vector>

namespace cad_occt {

// Pairs of faces, by their places in a pave filler's data, the lower first.
using FacePairs = std::set<std::pair<int, int>>;

// OCCT's pairs of shapes whose boxes meet, less some pairs of faces.
class SkipIterator: public BOPDS_Iterator {
public:
    SkipIterator(const occ::handle<NCollection_BaseAllocator>& allocator, const FacePairs& skip)
        : BOPDS_Iterator(allocator)
        , skip_(skip)
    {}

    // Leaves these out as well, of those found.
    void leaveOut(const FacePairs& skip);

protected:
    void Intersect(const occ::handle<IntTools_Context>& context, const bool obb, const double fuzzy) override;

private:
    const FacePairs& skip_;
};

// OCCT's pave filler (what intersects a boolean's arguments), never asked for
// the curves between two freeform faces that lie on each other, or that meet
// in an edge and nowhere else.
class SkinFiller: public BOPAlgo_PaveFiller {
protected:
    void Init(const Message_ProgressRange& range) override;
    void PerformFF(const Message_ProgressRange& range) override;

private:
    // the filler's own, which deletes it
    SkipIterator* pairs_ = nullptr;
};

// Keeps the filler a boolean is built on as long as the boolean: a base, so it
// is there before the boolean and goes after it.
struct KeptFiller {
    std::unique_ptr<SkinFiller> filler;
};

// `Algo` (a boolean, a general fuse or a splitter) over a filler of ours.
template<class Algo>
class OverSkins: private KeptFiller, public Algo {
public:
    explicit OverSkins(std::unique_ptr<SkinFiller> made)
        : KeptFiller {std::move(made)}
        , Algo(static_cast<const BOPAlgo_PaveFiller&>(*KeptFiller::filler))
    {}
};

// Names a kind of boolean where a value is passed.
template<class Algo>
struct Of {
    using type = Algo;
};

// Whether two of `shapes` or more have freeform faces: those of one are never
// met with each other.
bool freeform_apart(const std::vector<TopoDS_Shape>& shapes);

// `shapes`, a boolean's arguments and tools, intersected. The options are the
// boolean's; `curves`: how the curves faces cross in are made, a section's to
// say.
std::unique_ptr<SkinFiller> skin_filler(
    const std::vector<TopoDS_Shape>& shapes,
    double fuzzy,
    bool parallel,
    bool obb,
    const Message_ProgressRange& range,
    const BOPAlgo_SectionAttribute& curves = BOPAlgo_SectionAttribute()
);

// `Algo` for `shapes`, intersected already where two have freeform faces, else
// OCCT's own, which intersects them as it builds.
template<class Algo>
std::unique_ptr<Algo> over_skins(
    const std::vector<TopoDS_Shape>& shapes,
    double fuzzy,
    bool parallel,
    bool obb,
    const Message_ProgressRange& range,
    const BOPAlgo_SectionAttribute& curves = BOPAlgo_SectionAttribute()
)
{
    if (!freeform_apart(shapes)) {
        return std::make_unique<Algo>();
    }
    return std::make_unique<OverSkins<Algo>>(skin_filler(shapes, fuzzy, parallel, obb, range, curves));
}

}  // namespace cad_occt
