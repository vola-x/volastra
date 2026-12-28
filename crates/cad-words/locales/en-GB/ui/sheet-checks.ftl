### Text of crates/cad-ui/src/sheet_checks.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to self
ui-sheet-checks-hole-to-bend = Hole to bend
# in label, passed to self
ui-sheet-checks-shortest-leg = Shortest leg
# in label, passed to self
ui-sheet-checks-relief-width = Relief width
# in label, passed to self
ui-sheet-checks-relief-depth = Relief depth
# in limit_words
ui-sheet-checks-typed-for-this-part = Typed for this part
# in limit_words, passed to which
ui-sheet-checks-2-5-thickness-to-where-it = 2.5 × thickness, to the start of the bend
# in limit_words, passed to which
ui-sheet-checks-4-the-larger-of-r-and = 4 × the larger of R and thickness
# in limit_words, passed to which
ui-sheet-checks-the-thickness = The thickness
# in limit_words, passed to which
ui-sheet-checks-the-bend-radius-past-its-start = The bend radius, past the start of the bend
# in looked_at, passed to String
ui-sheet-checks-checked-bends-and-holes = Checked { $bends } and { $holes }
# in choose_check, passed to ok_or
ui-sheet-checks-open-a-part-first = Open a part first
# in sheet_limit, passed to ok_or
ui-sheet-checks-which-limit = No limit was given
# in sheet_limit, passed to ok_or
ui-sheet-checks-it-is-still-reading = The part is still loading
# in type_sheet_limit, passed to Err
ui-sheet-checks-a-limit-must-be-zero-or = A limit must be zero or more
# in send_limits, passed to Failed
ui-sheet-checks-set-the-sheets-limits = Set the sheet's limits
# What Sheet Checks looked at. $n: how many bends, a number.
ui-sheet-checks-n-bends = { $n ->
    [one] { $n } bend
   *[other] { $n } bends
}
# What Sheet Checks looked at. $n: how many holes, a number.
ui-sheet-checks-n-holes = { $n ->
    [one] { $n } hole
   *[other] { $n } holes
}
