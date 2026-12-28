// SPDX-License-Identifier: LGPL-2.1-or-later
//
// Geometry: OCCT's curves and surfaces held by their handles, made from and
// described as the app's own descriptions (`src/geom.rs`), evaluated, and
// turned into edges and faces. FreeCAD's 54 Geometry classes (Geometry.cpp,
// Geometry2d.cpp) each persist and copy themselves; here the description is
// the persistence, in one place.
#pragma once

#include "cad-occt/cpp/bridge.h"

#include <Geom_Curve.hxx>
#include <Geom_Surface.hxx>

namespace cad_occt {

struct CurveRec;
struct SurfaceRec;

// An OCCT curve held by its handle: copying the handle shares the curve.
struct CurveHandle {
    occ::handle<Geom_Curve> curve;
};

// An OCCT surface held by its handle.
struct SurfaceHandle {
    occ::handle<Geom_Surface> surface;
};

std::unique_ptr<CurveHandle> curve_make(rust::Slice<const CurveRec> chain);
rust::Vec<CurveRec> curve_describe(const CurveHandle& curve);
std::array<double, 3> curve_value(const CurveHandle& curve, double t);
std::array<double, 6> curve_d1(const CurveHandle& curve, double t);
std::array<double, 4> curve_range(const CurveHandle& curve);
std::unique_ptr<Shape> curve_edge(const CurveHandle& curve, double first, double last);
std::unique_ptr<CurveHandle> edge_curve(const Shape& shape, uint32_t edge);

std::unique_ptr<SurfaceHandle> surface_make(rust::Slice<const SurfaceRec> chain);
rust::Vec<SurfaceRec> surface_describe(const SurfaceHandle& surface);
std::array<double, 3> surface_value(const SurfaceHandle& surface, double u, double v);
std::array<double, 3> surface_normal(const SurfaceHandle& surface, double u, double v);
std::array<double, 4> surface_bounds(const SurfaceHandle& surface);
std::unique_ptr<Shape> surface_face(const SurfaceHandle& surface, std::array<double, 4> bounds);
std::unique_ptr<SurfaceHandle> face_surface(const Shape& shape, uint32_t face);

}  // namespace cad_occt
