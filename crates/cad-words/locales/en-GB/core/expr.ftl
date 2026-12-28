### Text of crates/cad-core/src/expr.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in fmt, passed to self
core-expr-no-variable-is-called-n = No variable is called { $n }
# in fmt, passed to self
core-expr-n-uses-itself = { $n } uses itself
# in name_problem, passed to Some
core-expr-a-variable-needs-a-name = A variable needs a name
# in name_problem, passed to Some
core-expr-name-is-not-a-name-use = { $name } is not a valid name. Use letters, digits and _, starting with a letter.
# in name_problem, passed to Some
core-expr-name-is-taken-it-is-a = { $name } is already a unit, a function or a property of the part
# in lex, passed to Syntax
core-expr-text-is-not-a-number = { $text } is not a number
# in lex, passed to Syntax
core-expr-did-not-understand-at = `{ $at }` is not valid
# in parse_spanned, passed to Syntax
core-expr-type-a-value = Type a value
# in parse_spanned
core-expr-did-not-understand-n-there = `{ $n }` is not valid there
# in parse_spanned
core-expr-did-not-understand-c-there = `{ $c }` is not valid there
# in atom, passed to Syntax
core-expr-the-value-ends-too-soon = The value is incomplete
# in atom, passed to Syntax
core-expr-missing = Missing )
# in atom, passed to Syntax
core-expr-name-is-not-closed = { $name }( is not closed
# in atom, passed to Syntax
core-expr-name-is-not-a-function = { $name }() is not a function
# in atom, passed to Syntax
core-expr-name-needs-a-number-before-it = { $name } needs a number before it
# in atom, passed to Syntax
core-expr-c-needs-a-number-before-it = { $c } needs a number before it
# in atom, passed to Syntax
core-expr-expected-a-number-at-c = Expected a number at `{ $c }`
# in eval, passed to Math
core-expr-that-is-not-a-finite-number = That is not a valid number
# in eval_inner, passed to Math
core-expr-division-by-zero = Division by zero
# in eval_inner, passed to Syntax
core-expr-name-takes-one-value = { $name }() needs one value
# in eval_inner, passed to Math
core-expr-a-square-root-takes-a-number = A square root needs a number of 0 or more
# in eval_inner, passed to Syntax
core-expr-name-needs-a-value = { $name }() needs a value
# in check_units, passed to kind
core-expr-word-is-an-angles-unit-this = { $word } is a unit of angle. This value is a length.
# in check_units, passed to kind
core-expr-word-is-a-lengths-unit-this = { $word } is a unit of length. This value is an angle.
