### Text of crates/cad-core/src/text_vars.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in fmt, passed to self
core-text-vars-nothing-is-called-n = { $n } does not exist
# in fmt, passed to self
core-text-vars-n-refers-to-itself = { $n } refers to itself
# in eval_with, passed to Syntax
core-text-vars-unexpected-pos-in = unexpected { $pos } in {"{"}{"{"}{ $expr }{"}"}{"}"}
# in render_with, passed to Syntax
core-text-vars-a-is-not-closed = a {"{"}{"{"} is not closed
# in lex, passed to Syntax
core-text-vars-t-is-not-a-number = { $t } is not a number
# in lex, passed to Syntax
core-text-vars-a-quote-is-not-closed = a quote is not closed
# in lex, passed to Syntax
core-text-vars-c-cannot-be-used-here = { $c } cannot be used here
# in lex, passed to Syntax
core-text-vars-is-empty = {"{"}{"{"}{"}"}{"}"} is empty
# in term, passed to Math
core-text-vars-division-by-zero = division by zero
# in atom, passed to Syntax
core-text-vars-the-expression-ends-too-soon = the expression is incomplete
# in atom, passed to Syntax
core-text-vars-a-is-not-closed-2 = a ( is not closed
# in atom, passed to Syntax
core-text-vars-name-is-not-closed = { $name }( is not closed
# in atom, passed to Syntax
core-text-vars-c-cannot-start-a-value = { $c } cannot start a value
# in num, passed to Math
core-text-vars-v-is-not-a-number = "{ $v }" is not a number
# in call, passed to Syntax
core-text-vars-name-is-not-a-function = { $name }() is not a function
