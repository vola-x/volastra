### Text of crates/cad-engine/src/tree.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in overlapping, passed to Error
engine-tree-count-curves-of-this-sketch-are = { $count ->
    [one] { $count } curve in this sketch is drawn twice in the same place. Delete the extra copy, because features made from this sketch can fail or have the wrong shape.
   *[other] { $count } curves in this sketch are drawn twice in the same place. Delete the extra copies, because features made from this sketch can fail or have the wrong shape.
}
# in overlapping, passed to Some
engine-tree-curve-drawn-twice = curve drawn twice
