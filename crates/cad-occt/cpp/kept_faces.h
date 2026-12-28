// SPDX-License-Identifier: LGPL-2.1-or-later
//
// The triangles made of faces lately, kept for the next mesh. A feature changes a few of a body's faces and the
// view meshes the body whole: a hole more in a brake disc of 1,500 edges had
// all of its faces triangulated again, though BRepMesh gave each of the
// others what it gave it before.
//
// A face's triangles hang on nothing but what its algorithm reads: the
// surface and where it lies, the face's tolerance and which way round it is,
// the points BRepMesh's edge stage put on its edges with their places on the
// surface, wire by wire, and the parameters asked. They are found again by
// a digest of 128 bits of all of those numbers (`FaceKey`), so a face is
// looked up where another body has it, after an undo or in another
// configuration, and one that anything moved, by a last digit, is meshed
// anew. Nothing makes an entry out of date: it answers one question and the
// question holds all it hangs on. At most `KEPT_FACES` bytes are kept, those
// used longest ago let go first.
#pragma once

#include <cstddef>
#include <cstdint>
#include <memory>
#include <vector>

#include <IMeshData_Face.hxx>
#include <IMeshTools_Parameters.hxx>
#include <Poly_Triangulation.hxx>
#include <Standard_Handle.hxx>

#include "cad-occt/cpp/bridge.h"

class Geom_Surface;

namespace cad_occt {

// Everything a face's triangles hang on, told apart by 128 bits.
struct FaceKey {
    uint64_t a = 0x243F6A8885A308D3ull;
    uint64_t b = 0x13198A2E03707344ull;
    // false for a face that cannot be told by its numbers: a surface of a
    // kind unknown here, points inside the face
    bool known = false;

    void put(uint64_t v)
    {
        a = (a ^ v) * 0x9E3779B97F4A7C15ull;
        a ^= a >> 32;
        b = (b + v) * 0xD6E8FEB86659FD93ull;
        b ^= b >> 29;
    }
    void put(double v);
    void put(const void* from, size_t bytes);
    bool operator==(const FaceKey& other) const { return a == other.a && b == other.b; }
};

// What meshing a face came to.
struct KeptFace {
    // never written once kept: every mesh of the face has this same one
    occ::handle<Poly_Triangulation> mesh;
    // the triangles as Part.meshFaces packs them; none where it was not asked
    std::shared_ptr<const Corners> corners;
    // the node of each point of the face's edges, wire by wire
    std::vector<int> nodes;
    double deflection = 0.0;
    // whether the triangles are the repair's (MeshOptions::repair)
    bool mended = false;
};

// `face` as its algorithm is about to be given it. `asked`: what else is
// asked of it (repaired, packed), a bit each.
FaceKey face_key(const IMeshData::IFaceHandle& face, const IMeshTools_Parameters& params, uint64_t asked);

// What was kept under `key`, if anything.
std::shared_ptr<const KeptFace> kept_face(const FaceKey& key);

// Puts what is kept into `face`, as its algorithm did.
void give_face(const KeptFace& kept, const IMeshData::IFaceHandle& face);

// Keeps what `face` came to: its triangles, which nothing may write into
// from now on, and `corners`.
void keep_face(
    const FaceKey& key,
    const IMeshData::IFaceHandle& face,
    std::shared_ptr<const Corners> corners,
    bool mended
);

// Every number `surface` is made of, as a file holds them (binary.cpp);
// false for a kind OCCT alone writes.
bool surface_numbers(const occ::handle<Geom_Surface>& surface, std::vector<uint8_t>& out);

}  // namespace cad_occt
