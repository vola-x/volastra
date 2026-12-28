### Text of crates/cad-core/src/sheet_metal.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
core-sheet-metal-the-thickness-must-be-more-than = The thickness must be more than zero
# an error's message
core-sheet-metal-the-bend-radius-cannot-be-negative = The bend radius cannot be negative
# an error's message
core-sheet-metal-a-bends-angle-must-be-more = A bend's angle must be more than 0° and less than 360°
# an error's message
core-sheet-metal-a-k-factor-must-be-from = A K-factor must be from 0 to 1
# an error's message
core-sheet-metal-a-bend-table-needs-at-least = A bend table needs at least one row
# an error's message
core-sheet-metal-a-bend-tables-radius-over-thickness = Radius over thickness must increase from row to row
# an error's message
core-sheet-metal-a-bend-tables-radius-over-thickness-2 = A bend table's radius over thickness cannot be negative
# an error's message
core-sheet-metal-a-table-read-along-lg-r = With lg(r/t), every radius over thickness must be more than zero
# an error's message
core-sheet-metal-a-bend-tables-rows-are-either = Set a thickness on every row, or 0 on every row for any thickness
# an error's message
core-sheet-metal-a-bends-length-in-the-flat = A bend's flat length must be more than zero
# an error's message
core-sheet-metal-a-deduction-cannot-be-used-at = A deduction cannot be used at 179° or more. Use a K-factor or an allowance.
# in check, passed to Err
core-sheet-metal-a-limit-must-be-zero-or = A limit must be zero or more
# in words, passed to self
core-sheet-metal-k-table = K table
# in words, passed to self
core-sheet-metal-name-s-table = { $name }'s table
# in words, passed to self
core-sheet-metal-allowance-a-mm = Allowance { $a } mm
# in words, passed to self
core-sheet-metal-deduction-number-mm = Deduction { $number } mm
# in words, passed to self
core-sheet-metal-k-k = K { $k }
