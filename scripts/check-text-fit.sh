#!/bin/sh
# Text kept to one line says where it stops. gpui measures
# text at its narrowest as the whole line, so one-line text in a box
# narrower than it runs out of the box, unless it ends in … (gpui's
# truncate()) or its box grows to it (kit's grows_to_text(), where nothing
# round it has a fixed width). Fails on
# - a bare whitespace_nowrap anywhere but kit.rs, which explains the two;
# - truncate() on a .flex() box: its text is a flex item that keeps its
#   width, cut without the … (give the text a box of its own).
set -eu
cd "$(dirname "$0")/.."

hits=$(grep -rnE 'whitespace_nowrap|WhiteSpace::Nowrap' crates extensions tools --include='*.rs' \
    | grep -v '^crates/cad-ui/src/kit.rs:' || true)

if [ -n "$hits" ]; then
    echo "check-text-fit: one-line text that does not say where it stops:"
    echo "$hits"
    echo "Use .truncate() (ends in … where its box is narrower) or kit's .grows_to_text()"
    echo "(its box as wide as the text, nothing round it fixed): kit::TextFit says which."
    exit 1
fi

# A builder chain, as rustfmt lays it out, is the lines at one indent that
# start with a '.'; a deeper line belongs to a child, a closing bracket at
# the chain's indent ends the child, anything else ends the chain.
hits=$(find crates extensions -name '*.rs' -print | sort | xargs awk '
    function done(i) {
        if (flex[i] && cut[i]) print file ":" cut[i]
        flex[i] = 0; cut[i] = 0
    }
    function done_above(n,   i) {
        for (i = n + 1; i <= deepest; i++) done(i)
        if (deepest > n) deepest = n
    }
    FNR == 1 { done_above(-1); file = FILENAME }
    /^[[:space:]]*$/ { next }
    {
        match($0, /^ */); n = RLENGTH; s = substr($0, n + 1)
        if (n < deepest) done_above(n)
        if (n > deepest) deepest = n
        if (s ~ /^\./) {
            if (s ~ /^\.flex\(\)/) flex[n] = 1
            if (s ~ /^\.truncate\(\)/) cut[n] = FNR
        } else if (s !~ /^[)}\]]/) {
            done(n)
        }
    }
    END { done_above(-1) }
' || true)

if [ -n "$hits" ]; then
    echo "check-text-fit: truncate() on a flex box cuts its text without the …:"
    echo "$hits"
    echo "Put the text in a box of its own: .child(div().min_w_0().truncate().child(text))."
    exit 1
fi
echo "check-text-fit: ok"
