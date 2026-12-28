### Text of crates/cad-features/src/sheet/checks.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in overlaps
features-sheet-checks-the-flat-lies-along-itself-for = The flat pattern touches itself along { $shared }, so it cannot be cut as one piece
# in overlaps, passed to else
features-sheet-checks-the-flat-overlaps-itself-here-it = The flat pattern overlaps itself here, so it cannot be cut as one piece
# in holes_near_bends, passed to is_round
features-sheet-checks-a-hole = A hole
# in holes_near_bends, passed to else
features-sheet-checks-a-cut-out = A cut-out
# in holes_near_bends
features-sheet-checks-word-runs-onto-bend-number-it = { $word } is on Bend { $number }, so bending will distort it
# in holes_near_bends, passed to else
features-sheet-checks-word-is-mm-from-where-bend = { $word } is { $mm } from the start of Bend { $number }. The limit is { $limit }.
# in short_flanges, passed to Finding
features-sheet-checks-the-leg-at-bend-number-is = The leg at Bend { $number } is { $leg } to the virtual sharp. A press brake needs { $limit }.
# in sheet_checks, passed to Refused
features-sheet-checks-it-is-not-a-sheet-metal = This is not a sheet metal body
# in sheet_checks, passed to Refused
features-sheet-checks-its-flat-could-not-be-read = The flat pattern could not be read: { $raw }
# in sheet_checks, passed to Finding
features-sheet-checks-a-relief-at-bend-number-is = The relief at Bend { $number } is { $width } wide. The limit is { $relief_width }.
# in sheet_checks, passed to Finding
features-sheet-checks-a-relief-at-bend-number-runs = The relief at Bend { $number } goes { $depth } past the start of the bend. The limit is { $depth2 }.
# in sheet_checks, passed to map_or_else
features-sheet-checks-its-nearest = at its nearest point
# in sheet_checks, passed to Finding
features-sheet-checks-bend-number-s-r-t-of = Bend { $number }'s r/t of { $r_over_t } is { $word ->
    [below] below
   *[above] above
} its table's { $end }: K stays at { $k }
