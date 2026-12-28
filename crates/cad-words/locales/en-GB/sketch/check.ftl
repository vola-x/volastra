### Text of crates/cad-sketch/src/check.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to one
sketch-check-overlap = overlap
# in label, passed to one
sketch-check-gap = gap
# in label, passed to one
sketch-check-open-end = open end
# in label, passed to one
sketch-check-branch = branch
# in tag, passed to self
sketch-check-no-size = no size
# in tag, passed to self
sketch-check-crossing = crossing
# in caution_text, passed to gap
sketch-check-a-gap-of-units-keeps-its = a gap of { $units } leaves its outline open
# in caution_text, passed to gap
sketch-check-it-has-no-closed-outline = it does not have a closed outline
# in caution_text, passed to Some
sketch-check-no-solid-why-close-it-in = No solid: { $why }. Close it in the sketch, or make a surface (U).
# in an extrude's panel, for a sketch whose lines are all construction, as projected edges are; Construct
# is the button in the sketch's bar (ui-command-bar)
sketch-check-no-solid-its-lines-are-all = This cannot make a solid, because all the lines are construction lines. In the sketch, select them and click Construct.
# in caution_text, passed to Some
sketch-check-it-has-a-curve-of-no = A curve does not have a length, which can make the solid fail. Delete it in the sketch.
# in caution_text, passed to Some
sketch-check-curves-of-it-lie-on-each = Some curves overlap, which can make the solid fail. Delete one of them in the sketch.

# in counted: how many of a problem Check Sketch found, in its summary and a caution
sketch-check-count-curves-of-no-size = { $count ->
    [one] { $count } curve with no length
   *[other] { $count } curves with no length
}
# in counted
sketch-check-count-overlaps = { $count ->
    [one] { $count } overlap
   *[other] { $count } overlaps
}
# in counted
sketch-check-count-gaps = { $count ->
    [one] { $count } gap
   *[other] { $count } gaps
}
# in counted
sketch-check-count-open-ends = { $count ->
    [one] { $count } open end
   *[other] { $count } open ends
}
# in counted
sketch-check-count-self-intersections = { $count ->
    [one] { $count } self-intersection
   *[other] { $count } self-intersections
}
# in counted
sketch-check-count-branches = { $count ->
    [one] { $count } branch
   *[other] { $count } branches
}
# in summary: one problem's count, then the next ("2 open ends · 1 gap")
sketch-check-first-then = { $first } · { $then }
# in caution_text, passed to why; ends: how many open ends ("2 open ends")
sketch-check-its-outline-is-open-ends = its outline is open ({ $ends })
# in caution_text; ends: how many open ends ("2 open ends")
sketch-check-its-open-curves-ends-are = Open curves ({ $ends }) are ignored. Only the closed outline is used.
