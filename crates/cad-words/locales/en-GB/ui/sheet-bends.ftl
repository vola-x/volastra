### Text of crates/cad-ui/src/sheet_bends.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in source_words, passed to own
ui-sheet-bends-words-for-this-bend = { $words } for this bend
# in source_words, passed to own
ui-sheet-bends-follows-the-sheet-words = follows the sheet, { $words }
# in u64_arg, passed to ok_or_else
ui-sheet-bends-which-key = No { $key } was given
# in choose_bend, passed to ok_or
ui-sheet-bends-open-a-part-first = Open a part first
# in bend_rule, passed to ok_or
ui-sheet-bends-which-rule = No rule was given
# in bend_rule, passed to ok_or
ui-sheet-bends-that-bend-is-gone = That bend no longer exists
# in bend_value, passed to ok_or
ui-sheet-bends-it-follows-its-sheet = This bend uses the sheet's rule
# in bend_value, passed to ok_or
ui-sheet-bends-it-follows-a-table = This bend uses a table
# in sheet_rule, passed to ok_or
ui-sheet-bends-that-body-is-gone = That body no longer exists
# in send_bend, passed to Failed
ui-sheet-bends-set-the-bends-rule = Set the bend's rule
# in send_sheet_rule, passed to Failed
ui-sheet-bends-set-the-sheets-rule = Set the sheet's rule
