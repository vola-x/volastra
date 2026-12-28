### Text of crates/cad-ui/src/part_variables.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in value_problem, passed to Some
ui-part-variables-name-cannot-use-itself-even-through = { $name } cannot use itself, directly or through other variables
# in name_problem, passed to then
ui-part-variables-name-is-taken-by-another-variable = { $name } already exists
# in variable_command, passed to Err
ui-part-variables-select-a-variable-to-delete = Select a variable to delete
# in variable_edit, passed to ok_or
ui-part-variables-open-a-part-first = Open a part first
# in variable_edit, passed to ok_or
ui-part-variables-which-variable = No variable was given
# in variable_edit, passed to ok_or_else
ui-part-variables-no-variable-is-called-name = No variable is called { $name }
# in set_variable, passed to Err
ui-part-variables-variables-belong-to-a-part-or = Only parts and assemblies have variables
# in set_variable, passed to Err
ui-part-variables-name-needs-a-value = { $name } needs a value
# in set_variable, passed to exists
ui-part-variables-edit-variable = Edit Variable
# in set_variable, passed to else
ui-part-variables-add-variable = Add Variable
# in set_variable, passed to named
ui-part-variables-rebuilding = Rebuilding
# in template_sketch_again, passed to Failed
ui-part-variables-the-templates-sketch = the template's sketch
# in rename_variable, passed to Err
ui-part-variables-no-variable-is-called-from = No variable is called { $from }
# in rename_variable, passed to Failed
ui-part-variables-rename-variable = Rename Variable
# in delete_variable, passed to Err
ui-part-variables-name-is-used-by-users-change = { $name } is used by { $users }. Change those first.
# in delete_variable, passed to Failed
ui-part-variables-delete-variable = Delete Variable
# in part_names
ui-part-variables-part-variable = part variable
# in part_names, passed to PartName
ui-part-variables-now-name = now { $name }
# in part_names, passed to PartName
ui-part-variables-the-parts-bodies = the part's bodies
# in part_names, passed to PartName
ui-part-variables-now-key = now { $key }
# in drawing_names, passed to PartName
ui-part-variables-the-parts-mass-by-its-bodies = the part's mass, calculated from its bodies' materials
# in list, passed to items
ui-part-variables-join-and-last = { $join } and { $last }
