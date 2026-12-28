### Text of crates/cad-ui/src/load_step.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in meshing_parts, passed to n
ui-load-step-meshing-n-parts = { $n ->
    [one] Meshing { $n } part
   *[other] Meshing { $n } parts
}
