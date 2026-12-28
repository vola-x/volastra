// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The app's C++ over OCCT for S10, STEP (src/step_ffi.rs, decoded by
// step.rs): a file read through XCAF straight into the shapes Import makes
// bodies of, each with the names the file gives it (its product's, its
// placement's, the assembly it is in, its solids' and surface models'),
// and a part's bodies written as a product each under one named after the
// part. Every setting is the call's own (DESTEP_Parameters), never OCCT's
// process-wide statics (FreeCAD sets `write.step.assembly` on every write,
// Part/App/Interface.cpp:95); writes take a lock. Reading and writing say
// how far they are (StepProgress, polled from Rust) and stop when the
// task's cancel flag says so, the parse included (a stream that counts
// what the parser takes, as the app's FreeCAD's patch 0005 does it).
#pragma once

#include <atomic>

#include <TopoDS_Shape.hxx>

#include "cad-occt/cpp/bridge.h"

namespace cad_occt {

// Shared structs, defined by the generated header (src/step_ffi.rs.h).
struct StepOptions;
struct StepLeafInfo;
struct StepPieceInfo;

// How far a read or a write is (0 to 1), as OCCT's progress reaches it:
// set from whichever thread OCCT reports on, read by Rust's.
class StepProgress {
public:
    double fraction() const { return fraction_.load(std::memory_order_relaxed); }
    void set(double f) const { fraction_.store(f, std::memory_order_relaxed); }

private:
    mutable std::atomic<double> fraction_ {0.0};
};

std::shared_ptr<StepProgress> new_step_progress();

// A STEP file as read: its placed shapes (a product at one of its
// placements, an assembly's placements applied), each with its names and
// split into what makes a body each (`pieces`), in the file's order.
class StepRead {
public:
    struct Piece {
        // 0 a solid, 1 a surface
        uint8_t kind = 0;
        // the file's own name for the solid or surface model it came from
        std::string name;
        TopoDS_Shape shape;
    };
    struct Leaf {
        std::string product;
        std::string instance;
        std::string within;
        TopoDS_Shape shape;
        std::vector<Piece> pieces;
        // its loose faces (one surface body together, never named)
        uint32_t faces = 0;
        // the file's names of its solids and surface models, in order
        std::vector<std::string> items;
    };

    std::vector<Leaf> leaves;
    uint32_t curves = 0;
    uint32_t points = 0;
    // the file's length unit in millimetres
    double unit = 1.0;

    uint32_t leaf_count() const;
    StepLeafInfo leaf(uint32_t index) const;
    std::unique_ptr<Shape> leaf_shape(uint32_t index) const;
    StepPieceInfo piece(uint32_t leaf, uint32_t index) const;
    std::unique_ptr<Shape> piece_shape(uint32_t leaf, uint32_t index) const;
    uint32_t curves_left() const { return curves; }
    uint32_t points_left() const { return points; }
};

std::unique_ptr<Shape> nth_solid(const Shape& shape, uint32_t index);

std::unique_ptr<StepRead> read_step(
    rust::Slice<const uint8_t> bytes,
    const StepOptions& options,
    const CancelFlag& cancel,
    const StepProgress& progress
);

// A STEP file being made: products (a shape each) and assemblies (of
// placed products and assemblies), then written as one file.
class StepWriter {
public:
    StepWriter();
    ~StepWriter();
    // a product holding `shape`, named `name`: its index
    int32_t add_part(rust::Str name, const Shape& shape);
    // an empty assembly named `name`: its index
    int32_t add_assembly(rust::Str name);
    // `child` placed in `assembly` by `location` (a 3x4 matrix, row by
    // row), the placement named `instance`
    void add_component(
        int32_t assembly,
        int32_t child,
        rust::Str instance,
        std::array<double, 12> location
    );
    // `product` (a part's index) coloured `rgb` (sRGB, 0 to 255): the
    // colour of its faces, which the file then carries
    void set_colour(int32_t product, std::array<uint8_t, 3> rgb);
    // the file's bytes (AP214, millimetres)
    std::unique_ptr<std::vector<uint8_t>> write(
        rust::Str system,
        const CancelFlag& cancel,
        const StepProgress& progress
    );

    struct Impl;

private:
    std::unique_ptr<Impl> impl_;
};

std::unique_ptr<StepWriter> new_step_writer();

}  // namespace cad_occt
