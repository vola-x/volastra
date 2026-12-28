### Text of crates/cad-ui/src/app_body_numbers.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-body-numbers-the-bodys-name = The body's name
ui-app-body-numbers-the-configurations-name = The configuration's name
ui-app-body-numbers-the-parts-part-number = The part's part number
ui-app-body-numbers-the-parts-description = The part's description
ui-app-body-numbers-the-parts-name = The part's name
# in field_arg, passed to Err
ui-app-body-numbers-a-body-has-no-other = { $other } does not apply to a body
# in body_arg, passed to ok_or_else
ui-app-body-numbers-which-body = No body was given
# in body_table, passed to ok_or
ui-app-body-numbers-open-it-here-to-change-its = Open this part first. Its body numbers are typed in its table.
# in begin_body_rule, passed to ok_or
ui-app-body-numbers-open-a-part-first = Open a part first
# in begin_body_rule, passed to ok_or
ui-app-body-numbers-the-part-has-one-solid-body = This part has only one solid body, so it uses the part's own number
# in set_body_rule, passed to body_request
ui-app-body-numbers-edit-body-rule = Edit Body Rule
# in set_body_text, passed to body_request
ui-app-body-numbers-edit-body-number = Edit Body Number
# in clash_said
ui-app-body-numbers-number-is-given-to-one-whose = { $number } is used by { $one }, whose shape is different in { $names }. Add the configuration, or a variable that differs between them, to the rule.
# in clash_said
ui-app-body-numbers-number-is-given-to-bodies-of = { $number } is used by bodies with different shapes: { $bodies }. Add the body's name to the rule, or give each body its own number.
# in release_refused, passed to Some
ui-app-body-numbers-number-is-given-to-bodies-of-2 = { $number } is used by bodies with different shapes
# in release_refused, passed to Some
ui-app-body-numbers-count-part-numbers-are-given-to = { $count } part numbers are used by bodies with different shapes
# in alike_said
ui-app-body-numbers-body-is-the-same-shape-in = { $body } has the same shape in every configuration but { $count } different numbers. Give it one number to make it one part.
# in unchecked_said
ui-app-body-numbers-n-are-not-built-yet-so = { $n ->
    [one] { $n } configuration has not been built yet, so it was not checked. Use Rebuild All Configurations to check it.
   *[other] { $n } configurations have not been built yet, so they were not checked. Use Rebuild All Configurations to check them.
}
# in clash_said, passed to push_str
ui-app-body-numbers-count-more-numbers-clash = {" "}{ $count } more { $count ->
    [one] number
   *[other] numbers
} clash.
# in alike_said, passed to push_str
ui-app-body-numbers-count-more-bodies-too = {" "}{ $count } more bodies too.
# in set_body_role: property.set_body_role asked with no role, from a script
ui-app-body-numbers-which-role-part-own-or = The role must be part, own or helper
# in set_body_role: a role asked of an assembly's bodies
ui-app-body-numbers-only-a-parts-bodies-can-be = Only a part's bodies can be given a role
# in set_body_role: no body selected
ui-app-body-numbers-select-a-body-first = Select a body first
# in set_body_role: the change, named where it fails
ui-app-body-numbers-set-body-role = Set Body Role
