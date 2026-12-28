### Text of crates/cad-model/src/variables.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in check, passed to VariableError
model-variables-name-cannot-use-itself-even-through = { $name } cannot use itself, directly or through other variables
# in has_no_value, passed to String
model-variables-subject-follows-shown-which-has-no = { $subject } uses { $shown }, which does not have a value: { $why }{ $end }
# in does_not_fit
model-variables-its-variables = its variables
# in does_not_fit, passed to BoundFailure
model-variables-who-verb-not-fit = { $who } { $n ->
    [one] is
   *[other] are
} not valid here
# in does_not_fit, passed to BoundFailure
model-variables-said-it-follows-who = { $said }. This value uses { $who }.
# in no_value, passed to BoundFailure
model-variables-a-variable-it-follows-has-no = a variable it uses does not have a value
# in no_value, passed to has_no_value
model-variables-it = This
# in set_variable, passed to VariableError
model-variables-name-needs-a-value = { $name } needs a value
# in rename_variable, passed to VariableError
model-variables-no-variable-is-called-from = No variable is called { $from }
# in rename_variable, passed to VariableError
model-variables-to-is-taken-by-another-variable = { $to } already exists
# in delete_variable, passed to VariableError
model-variables-no-variable-is-called-name = No variable is called { $name }
# in delete_variable, passed to there
model-variables-name-is-used-by-user-change = { $name } is used by { $user }. Change that first.
# in delete_variable
model-variables-name-is-used-by-user-in = { $name } is used by { $user } in configuration { $c }. Change that first.
# in delete_variable, passed to VariableError
model-variables-name-is-used-by-users-change = { $name } is used by { $users }. Change those first.
# in delete_variable, passed to VariableError
model-variables-name-is-used-by-user-in-2 = { $name } is used by { $user } in configuration { $there }. Change that first.
# in bind, passed to VariableError
model-variables-that-is-no-longer-in-the = That item is no longer in the document
# in bind, passed to VariableError
model-variables-no-variable-is-called-n = No variable is called { $n }
