// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Whether a boolean's result is what it should be, told from what it was made
// of (sound.cpp).
#pragma once

#include "cad-occt/cpp/props.h"

#include <BRepAlgoAPI_BuilderAlgo.hxx>
#include <TopoDS_Shape.hxx>

#include <cstdint>
#include <memory>
#include <vector>

namespace cad_occt {

// What a failure of it says, for who reads the raw text (`unsound` in ops.rs).
constexpr const char* UNSOUND = "cad-occt: the boolean lost part of it";

class Sound {
public:
    // Of boolean `op` (0 fuse, 1 cut, 2 common) of `args` and `tools`.
    Sound(
        uint8_t op,
        const std::vector<TopoDS_Shape>& args,
        const std::vector<TopoDS_Shape>& tools
    );
    ~Sound();

    // What is wrong with what `algo` made of them; none, null. `fuzzy` is
    // what it took two things to be one within; `closely` looks at many more
    // places of it.
    const char* wrong(BRepAlgoAPI_BuilderAlgo& algo, double fuzzy, bool closely);

    // What the arguments and the last result held to them weigh, each its
    // volume and how far that may be off (`Weight::doubt`); empty where they
    // were not weighed.
    std::vector<double> weighed() const;

private:
    struct Parts;
    std::unique_ptr<Parts> parts_;
};

// What is wrong with the pieces solid `base` was cut into; none, null. Null
// too where it is no one closed solid, or they are not all solids.
const char* pieces_wrong(
    const TopoDS_Shape& base,
    const std::vector<TopoDS_Shape>& pieces,
    double fuzzy
);

}  // namespace cad_occt
