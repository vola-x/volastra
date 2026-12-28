### Text of crates/cad-ui/src/sheet_view.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in size_words
ui-sheet-view-no-bends = no bends
# in size_words
ui-sheet-view-n-bends = { $n ->
    [one] { $n } bend
   *[other] { $n } bends
}
# in said
ui-sheet-view-that-sheet-stays-folded-why = This sheet metal could not be flattened: { $why }
# in said
ui-sheet-view-flat-pattern-units = Flat pattern: { $units }
# in said
ui-sheet-view-count-sheets-flat = { $count } sheets flat
# in toggle_flat, passed to Err
ui-sheet-view-open-a-part-first = Open a part first
# in toggle_flat, passed to Err
ui-sheet-view-it-has-no-sheet-metal-body = There is no sheet metal body to flatten
# the banner over the view while the flat pattern is asked for and a sheet will not lie flat
ui-sheet-view-shown-folded = Shown folded
# on that banner's button
ui-sheet-view-sheet-checks = Sheet Checks
