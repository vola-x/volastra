// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A sketch's side of the model: a sketch
// placed on a flat face as FreeCAD's attacher places it, and the model
// brought into a sketch as FreeCAD's Sketcher brings it (external
// geometry: projected onto the sketch's plane, or where it crosses it).
#pragma once

#include "cad-occt/cpp/bridge.h"

namespace cad_occt {

struct SketchFrame;
struct Geom2;

// FreeCAD's FlatFace attachment of a sketch to face `face` (1-based) of
// `shape`: its plane's normal out of the face, its origin the reference's
// origin projected onto the plane, its x axis by the legacy rule (the
// reference's axis nearest the normal). `reference` is the placement of
// the object holding the face: origin, then its x, y and z axes.
SketchFrame flat_face_frame(const Shape& shape, uint32_t face, std::array<double, 12> reference, double precision);

// What element `index` (1-based) of kind `kind` (0 vertex, 1 edge, 2 face)
// of `shape` brings into a sketch on `frame`: projected onto its plane, or
// with `intersection` where it crosses it; each in the sketch's
// coordinates, as FreeCAD's Part geometry holds it.
rust::Vec<Geom2> external_geometry(
    const Shape& shape,
    uint8_t kind,
    uint32_t index,
    const SketchFrame& frame,
    bool intersection,
    double arc_fit_tolerance
);

// Edge `index` (1-based) of `shape` as it projects into a sketch on
// `frame`, exactly (the kernel's underlay, handlers/sketch.py
// `_curve_seen_in`): an ellipse in a plane parallel to the sketch's as
// itself, any other curve as its NURBS with its poles projected (a
// parallel projection keeps weights and knots), a periodic one clamped
// to the edge's range.
Geom2 curve_seen(const Shape& shape, uint32_t index, const SketchFrame& frame);

// The edges of `shape` (1-based) that are seams: closed on a face of it,
// a cylinder's or a cone's line where its surface closes.
rust::Vec<uint32_t> seam_edges(const Shape& shape);

// For each edge of `shape` in its map's order, the number (1-based) of the
// edge it reads as: itself, or the lowest of the edges a seam alone splits
// it from. See cad_occt::sketch::seam_split_edges.
rust::Vec<uint32_t> seam_split_edges(const Shape& shape);

// A vertex at `point`.
std::unique_ptr<Shape> vertex_shape(std::array<double, 3> point);

}  // namespace cad_occt
