#!/bin/sh
# The protocol speaks the app's vocabulary: a FreeCAD type id or a FreeCAD-only
# field appears nowhere in code.
# Only an extension knows what it drives. Flow's engines
# (OpenFOAM for the wind tunnel, flow5 and its XFoil and AVL for flight) are
# named in extensions/flow and nowhere else in code.
set -eu
cd "$(dirname "$0")/.."

pattern='"(App|Part|PartDesign|Sketcher|Spreadsheet|Draft|TechDraw|Assembly|Mesh|Gui)::[A-Za-z]|freecad_version|occt_version|PointOnObject|ConstraintKind::Block'
hits=$(grep -rnE "$pattern" crates imbrex tools --include='*.rs' || true)

if [ -n "$hits" ]; then
    echo "check-boundary: FreeCAD's types in code:"
    echo "$hits"
    echo "Say it in the app's words: the protocol's, the engine's."
    exit 1
fi

foam='OpenFOAM|openfoam|[a-z]+Foam\b|snappyHexMesh|blockMesh|foamDictionary|decomposePar|flow5|xflplane|xflscript|XFoil|xfoil|\b(AVL|avl|Avl)\b|Athena Vortex'
hits=$(grep -rnE "$foam" crates imbrex tools extensions \
    --include='*.rs' --include='*.py' --include='*.json' --include='*.wgsl' \
    | grep -v '^extensions/flow/' || true)

if [ -n "$hits" ]; then
    echo "check-boundary: the flow extension's engine named outside extensions/flow:"
    echo "$hits"
    echo "The app's host knows extensions, not their engines."
    exit 1
fi
# Only cad-occt knows OCCT. Its C++ is the only code that
# includes OCCT's headers, and the only crate that links it through cxx.
occt=$(grep -rlnE '#include <[A-Za-z0-9]+_[A-Za-z0-9_]*\.hxx>|#include <(gp|TopoDS|BRep|Geom|Standard)[A-Za-z0-9_]*\.hxx>' crates tools \
    --include='*.cpp' --include='*.h' --include='*.hxx' --include='*.cc' \
    | grep -v '^crates/cad-occt/' || true)
occt="$occt$(grep -lE '^cxx(-build)?(\.workspace| =)' crates/*/Cargo.toml | grep -v '^crates/cad-occt/' || true)"
if [ -n "$occt" ]; then
    echo "check-boundary: OCCT reached outside cad-occt:"
    echo "$occt"
    echo "Add the call to cad-occt's bridge instead."
    exit 1
fi
# Imbrex's server is a program apart, with a licence of its own
# (imbrex/README.md): nothing a release of the app is built from depends on
# it, and it depends on nothing of the app but the products' names and the
# API. A harness or test build of the app carries one, never released.
if ! tree=$(cargo tree --locked -p cad-app -p cad-engine -p pdm-link \
    -e normal,build --target all --prefix none --format '{p}'); then
    echo "check-boundary: cargo tree failed" >&2
    exit 1
fi
if printf '%s\n' "$tree" | grep -qE '^pdm-(server|testing) '; then
    echo "check-boundary: the app is built with Imbrex's server in it. What brings it in:"
    echo "  cargo tree -p cad-app -p cad-engine -p pdm-link -e normal,build -i pdm-server"
    exit 1
fi
tree=$(cargo tree --locked -p pdm-server -e normal,build --target all --prefix none --format '{p}')
own=$(printf '%s\n' "$tree" | grep -E '^(cad|pdm)-|^velarium ' | cut -d' ' -f1 | sort -u \
    | grep -vxE 'cad-brand|pdm-protocol|pdm-server' || true)
if [ -n "$own" ]; then
    echo "check-boundary: Imbrex's server is built with the app's own crates:"
    echo "$own"
    exit 1
fi
echo "check-boundary: ok"
