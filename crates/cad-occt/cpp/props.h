// SPDX-License-Identifier: LGPL-2.1-or-later
//
// What a solid weighs, and whether it is closed, from its faces' own
// geometry (props.cpp).
#pragma once

#include <exception>
#include <memory>
#include <vector>

#include <TopoDS_Shape.hxx>
#include <gp_Mat.hxx>
#include <gp_XYZ.hxx>

namespace cad_occt {

struct Weight {
    double volume = 0.0;
    // of the volume, and its inertia about it (`GProp_GProps`' matrix)
    gp_XYZ centre {0.0, 0.0, 0.0};
    gp_Mat inertia {0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0};
    double area = 0.0;
    // the area its faces do not close over: nothing for a solid whole, about
    // the area of the face of one with a face missing, or two
    double open = 0.0;
    // how far its volume may be off for what its faces leave open: `open`
    // times how far the shape reaches from the point it was weighed about
    // (what a strip left open adds to the volume about a point is at most
    // its area times its distance from the point). Next to nothing for a
    // solid whole; for one sewn from faces a tolerance apart, what the gaps
    // can come to.
    double doubt = 0.0;
};

// All of it, of a shape's faces.
Weight weightOf(const TopoDS_Shape& shape);

// What a shape's faces weigh as sheets of no thickness, integrated span by
// span as `weightOf` does: their area, its centre and their inertia by area
// about it (`volume`, `open` and `doubt` none). A face it cannot integrate so
// is weighed by OCCT's. What a measure shows of a face or a surface: OCCT's own takes at most 61 points each way, some
// thousandths off on a freeform face.
Weight areaWeight(const TopoDS_Shape& shape);

// `volume`, `area` and `open` alone, in a fraction of the time.
Weight volumeWeight(const TopoDS_Shape& shape);

// Weighs shapes held to each other (a solid and its pieces, a boolean's
// bodies and what it made of them) by `volumeWeight`'s measure, all about one
// point. A solid whole weighs the same about any point; one whose faces are a
// tolerance apart is off by what the strips between them come to, which grows
// with how far off the point is. About one point, what they share is off
// alike, and each one's `doubt` is how far off the rest can be.
//
// What they share is most of them: a cut's pieces are the body's own faces
// but where the cut went, and two pieces have the cut's faces between them.
// Each face is integrated once and added wherever it is used, turned either
// way: the same sums to the bit.
//
// A face is integrated about a point of its own and its sums moved to the one
// they are asked about (each is of a place along a normal, so moving it is one
// product), and kept by every number the face is made of, 8192 faces at most
// (`forget_weights`): the next boolean of a body weighs the faces the last one
// changed, not all of it again, and an edit those it changed.
class Weigher {
public:
    explicit Weigher(const gp_XYZ& about);
    ~Weigher();

    // What each of `shapes` weighs; one that cannot be weighed leaves why in
    // `failed`, which comes as long as `shapes`.
    std::vector<Weight> of(
        const std::vector<TopoDS_Shape>& shapes,
        std::vector<std::exception_ptr>& failed
    );

private:
    struct Faces;
    std::unique_ptr<Faces> faces_;
};

// Lets go of what faces were found to weigh.
void forget_weights();

}  // namespace cad_occt
