// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A boolean held to what it should hold where OCCT's result is not to be
// trusted (ops.cpp's `trusted`), for each file that builds one.

#pragma once

#include <BRepAlgoAPI_BooleanOperation.hxx>
#include <TopoDS_Shape.hxx>
#include <cstdint>
#include <functional>
#include <memory>
#include <vector>

namespace cad_occt {

using BooleanMade = std::unique_ptr<BRepAlgoAPI_BooleanOperation>;

// The boolean (0 fuse, 1 cut, 2 common) `build` makes at a fuzzy value, the
// arguments and the tools the other way round where `swap` (an add's or a
// common's, which come to the same): held to what it is made of, and refused
// where none comes to that (ops.cpp's `trusted`). `weighed` is what the
// arguments and the result weigh where that was found on the way
// (`Sound::weighed`), else it stays empty.
BooleanMade trusted_boolean(
    uint8_t op,
    const std::vector<TopoDS_Shape>& args,
    const std::vector<TopoDS_Shape>& tools,
    double fuzzy,
    const std::function<BooleanMade(double, bool)>& build,
    std::vector<double>& weighed
);

}  // namespace cad_occt
