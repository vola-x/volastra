### Text of crates/cad-kernel/src/mock_variables.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in check, passed to e
kernel-mock-variables-me-cannot-use-itself-even-through = { $me } cannot use itself, directly or through other variables
# in set, passed to Err
kernel-mock-variables-name-needs-a-value = { $name } needs a value
# in rename, passed to Err
kernel-mock-variables-no-variable-is-called-from = No variable is called { $from }
# in rename, passed to Err
kernel-mock-variables-to-is-taken-by-another-variable = { $to } already exists
# in delete, passed to Err
kernel-mock-variables-no-variable-is-called-name = No variable is called { $name }
# in delete, passed to Err
kernel-mock-variables-name-is-used-by-used-by = { $name } is used by { $used_by }. Change those first.
# in set_expression, passed to Err
kernel-mock-variables-no-constraint-constraint = there is no constraint { $constraint }
# in set_expression, passed to Err
kernel-mock-variables-only-a-dimension-takes-an-expression = Only a dimension accepts an expression
