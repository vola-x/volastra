#!/bin/sh
# What a tool takes is its contract's,
# each input naming a set declared once in cad-tools. Fails on
# - a `Picks { … }` written outside crates/cad-tools: an input names
#   a set; a new one goes in the crate (`Picks::NAMED`), once;
# - a `fn picks` giving `Picks` outside it: a tool choosing what the view
#   takes, which follows the active input's set instead.
# The files below are excused while their tools move onto contracts (step
# 3). The list only shrinks: a file leaves it as its tool moves, and one
# with nothing left to excuse fails until it is taken off.
set -eu
cd "$(dirname "$0")/.."

# Empty: every tool is on its contract, and the view takes the active
# input's set (`view_takes`).
allowed=''

# One line per hit: "file:line: what". A comment says what it likes; a
# signature (`-> Picks {`, `impl Picks {`) is no set written. A `fn picks`
# signature is read up to its `{` or `;`, however many lines it takes.
hits=$(find crates tools -name '*.rs' -not -path 'crates/cad-tools/*' -print | sort | xargs awk '
    FNR == 1 { open_fn = 0 }
    {
        line = $0
        sub(/\/\/.*$/, "", line)
        if (line ~ /(^|[^A-Za-z0-9_])Picks[ \t]*\{/ &&
            line !~ /(->|impl|struct|enum|for|trait|union)[ \t]+([A-Za-z_][A-Za-z0-9_]*::)*Picks[ \t]*\{/)
            print FILENAME ":" FNR ": a set written here, not named (Picks { ... })"
        if (!open_fn && line ~ /fn[ \t]+picks[ \t]*[(<]/) {
            open_fn = 1; sig = ""; start = FNR
        }
        if (open_fn) {
            sig = sig " " line
            if (line ~ /[{;]/) {
                if (sig ~ /->[ \t]*(Option<[ \t]*)?([A-Za-z_][A-Za-z0-9_]*::)*Picks([^A-Za-z0-9_]|$)/)
                    print FILENAME ":" start ": a tool choosing what the view takes (fn picks)"
                open_fn = 0
            }
        }
    }
' || true)

refused=$(printf '%s\n' "$hits" | grep -v '^$' | while IFS= read -r hit; do
    file=${hit%%:*}
    printf '%s\n' "$allowed" | grep -qxF "$file" || printf '%s\n' "$hit"
done)

if [ -n "$refused" ]; then
    echo "check-tools: a tool choosing what it takes outside its contract:"
    echo "$refused"
    echo "Name a set of cad_tools::Picks (a new one goes in the crate, once), and let"
    echo "the view take the active input's set."
    exit 1
fi

stale=$(printf '%s\n' "$allowed" | while IFS= read -r file; do
    printf '%s\n' "$hits" | grep -q "^$file:" || printf '%s\n' "$file"
done)

if [ -n "$stale" ]; then
    echo "check-tools: excused, with nothing left to excuse (the list only shrinks):"
    echo "$stale"
    echo "Take it off the list in scripts/check-tools.sh."
    exit 1
fi
# Tools on the one panel (cad-tools' ON_PANEL):
# their picks, panel, lighting and gizmos are the frame's (`tool_model`,
# `tool_panel`, `tool_lit`, `gizmos`), none their own. Their kinds may not
# open a panel section's arm, a light's or a handle's in the files where
# each tool drew, lit and dragged its own.
on_panel='Loft Extrude Boundary Fill Velar Knit Fillet Plane'
own='crates/cad-ui/src/feature_overlay.rs
crates/cad-ui/src/feature_ops_panel.rs
crates/cad-ui/src/feature_extrude_panel.rs
crates/cad-ui/src/tool_lit.rs
crates/cad-ui/src/viewport_scene.rs'
own_hits=""
for kind in $on_panel; do
    for file in $own; do
        found=$(awk -v kind="$kind" '
            {
                line = $0
                sub(/\/\/.*$/, "", line)
                if (line ~ ("ToolKind::" kind "[ \t]*(=>|\\|)") || line ~ ("== *ToolKind::" kind "([^A-Za-z]|$)"))
                    print FILENAME ":" FNR ": " kind " on the panel, with its own here"
            }
        ' "$file")
        if [ -n "$found" ]; then
            own_hits="$own_hits
$found"
        fi
    done
done
# The modelling tools on the panel (feature_ops' ops): no arm of their own
# in the ops' panel, nor in the functions where each op picked,
# lit and drew and dragged its own handle (feature_ops.rs).
ops_on_panel='Revolve Sweep Draft Shell ProjectedCurve Projected Cut Thicken OffsetSurface DeleteFace ExtendSurface SplitSurface Surface Axis Point RefGeom Mirror Combine DeleteBody Hole LinearPattern CircularPattern MoveBodies Bodies'
for kind in $ops_on_panel; do
    for file in crates/cad-ui/src/feature_ops_panel.rs; do
        found=$(awk -v kind="$kind" '
            {
                line = $0
                sub(/\/\/.*$/, "", line)
                if (line ~ ("(Op|OpKind)::" kind "([^A-Za-z]|$)"))
                    print FILENAME ":" FNR ": " kind " on the panel, with its own here"
            }
        ' "$file")
        [ -n "$found" ] && own_hits="$own_hits
$found"
    done
    found=$(awk -v kind="$kind" '
        /^pub fn (lit|tip|arc|turn_param|has_handle|drag_step|drag_end|picks)\(/ { f = 1 }
        {
            line = $0
            sub(/\/\/.*$/, "", line)
            if (f && line ~ ("(Op|OpKind)::" kind "([^A-Za-z]|$)"))
                print FILENAME ":" FNR ": " kind " on the panel, picking, lighting or dragging its own here"
        }
        f && /^}/ { f = 0 }
    ' crates/cad-ui/src/feature_ops.rs)
    [ -n "$found" ] && own_hits="$own_hits
$found"
done
own_hits=$(printf '%s\n' "$own_hits" | grep -v '^$' || true)
if [ -n "$own_hits" ]; then
    echo "check-tools: a tool on the one panel keeping a panel, a light or a handle of its own:"
    echo "$own_hits"
    echo "Draw it from its contract (tool_panel), light its picks (tool_lit) and give its params gizmos (gizmos)."
    exit 1
fi
echo "check-tools: ok"
