// SPDX-License-Identifier: LGPL-2.1-or-later
// Edges joined into wires as SketchObject::buildShape's makeElementWires
// joins them: each wire starts at the first edge left, in the sketch's
// order, and grows by the first edge left that meets it, until none does.
// The edges left are found by where their ends are (a grid of their
// vertices' places), so a sketch of n separate loops costs n log n, not
// n squared tries of BRepBuilderAPI_MakeWire::Add.
#pragma once

#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRep_Tool.hxx>
#include <ShapeFix_Shape.hxx>
#include <TopExp.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Pnt.hxx>

#include <array>
#include <cmath>
#include <cstdint>
#include <set>
#include <unordered_map>
#include <utility>
#include <vector>

namespace cad_occt {

struct JoinedEdges {
    // the wires as MakeWire left them, in the order they were started
    std::vector<TopoDS_Wire> wires;
    // each edge as it is in its wire, with the number it came with
    std::vector<std::pair<TopoDS_Edge, int>> placed;
};

inline JoinedEdges joinEdges(const std::vector<std::pair<int, TopoDS_Edge>>& edges)
{
    // a candidate is any edge with an end this near a vertex of the wire;
    // MakeWire decides whether it joins (its tolerances are far tighter)
    constexpr double reach = 1e-4;
    // static: MSVC wants a lambda to capture a local constant it reads, Clang
    // warns at the capture; a static is read by both without one
    static constexpr double cell = 1e-3;
    using Key = std::array<int64_t, 3>;
    struct KeyHash {
        size_t operator()(const Key& k) const
        {
            uint64_t h = 1469598103934665603ULL;
            for (const int64_t x : k) {
                h = (h ^ static_cast<uint64_t>(x)) * 1099511628211ULL;
            }
            return static_cast<size_t>(h);
        }
    };
    auto keyOf = [](const gp_Pnt& p) {
        return Key {
            static_cast<int64_t>(std::floor(p.X() / cell)),
            static_cast<int64_t>(std::floor(p.Y() / cell)),
            static_cast<int64_t>(std::floor(p.Z() / cell))
        };
    };
    std::unordered_map<Key, std::vector<size_t>, KeyHash> grid;
    std::vector<std::vector<gp_Pnt>> ends(edges.size());
    for (size_t i = 0; i < edges.size(); ++i) {
        TopoDS_Vertex a, b;
        TopExp::Vertices(edges[i].second, a, b);
        for (const TopoDS_Vertex& v : {a, b}) {
            if (v.IsNull()) {
                continue;
            }
            const gp_Pnt p = BRep_Tool::Pnt(v);
            ends[i].push_back(p);
            grid[keyOf(p)].push_back(i);
        }
    }
    std::vector<bool> done(edges.size(), false);
    // the edges left with an end near `p`, into `into` (by their order)
    auto near = [&](const gp_Pnt& p, std::set<size_t>& into) {
        const Key k = keyOf(p);
        for (int64_t dx = -1; dx <= 1; ++dx) {
            for (int64_t dy = -1; dy <= 1; ++dy) {
                for (int64_t dz = -1; dz <= 1; ++dz) {
                    const auto it = grid.find(Key {k[0] + dx, k[1] + dy, k[2] + dz});
                    if (it == grid.end()) {
                        continue;
                    }
                    for (const size_t i : it->second) {
                        if (done[i]) {
                            continue;
                        }
                        for (const gp_Pnt& q : ends[i]) {
                            if (p.Distance(q) <= reach) {
                                into.insert(i);
                                break;
                            }
                        }
                    }
                }
            }
        }
    };
    auto grow = [&](const TopoDS_Edge& e, std::set<size_t>& into) {
        TopoDS_Vertex a, b;
        TopExp::Vertices(e, a, b);
        for (const TopoDS_Vertex& v : {a, b}) {
            if (!v.IsNull()) {
                near(BRep_Tool::Pnt(v), into);
            }
        }
    };
    JoinedEdges out;
    for (size_t start = 0; start < edges.size(); ++start) {
        if (done[start]) {
            continue;
        }
        BRepBuilderAPI_MakeWire make;
        make.Add(edges[start].second);
        out.placed.emplace_back(make.Edge(), edges[start].first);
        done[start] = true;
        // the wire as it stood after the last edge that joined: a failed
        // Add leaves the maker not done (makeElementWires keeps it so)
        TopoDS_Wire wire = make.Wire();
        std::set<size_t> candidates;
        grow(make.Edge(), candidates);
        while (!candidates.empty()) {
            const size_t i = *candidates.begin();
            candidates.erase(candidates.begin());
            if (done[i]) {
                continue;
            }
            make.Add(edges[i].second);
            if (make.Error() != BRepBuilderAPI_DisconnectedWire) {
                done[i] = true;
                out.placed.emplace_back(make.Edge(), edges[i].first);
                wire = make.Wire();
                grow(make.Edge(), candidates);
            }
        }
        out.wires.push_back(wire);
    }
    return out;
}

// TopoShape::fix (TopoShape.cpp:3394), what makeElementWires does to each
// wire it makes: fixed on a copy first, and the shape itself only when that
// copy comes out different and valid.
inline TopoDS_Shape fixedWire(const TopoDS_Shape& s)
{
    BRepBuilderAPI_Copy copy(s, true, false);
    ShapeFix_Shape fix(copy.Shape());
    fix.Perform();
    if (fix.Shape().IsSame(copy.Shape())) {
        return s;
    }
    if (!BRepCheck_Analyzer(fix.Shape()).IsValid()) {
        return s;
    }
    ShapeFix_Shape fixThis(s);
    fixThis.Perform();
    if (BRepCheck_Analyzer(fixThis.Shape()).IsValid()) {
        return fixThis.Shape();
    }
    return s;
}

}  // namespace cad_occt
