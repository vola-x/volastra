### Text of crates/cad-ui/src/app_templates.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-templates-part-number = Part number
ui-app-templates-description = Description
ui-app-templates-only-an-admin-can-change-the = Only an admin can change the organisation's templates. Duplicate to change a copy.
# in label
ui-app-templates-unnamed-template = Unnamed template
# in problems, passed to TemplateProblem
ui-app-templates-name-is-a-core-property-it = { $name } is a core property. Set it under Core properties.
# in property_label
ui-app-templates-unnamed-property = Unnamed property
# in problems_of, passed to TemplateProblem
ui-app-templates-there-is-a-template-called-name = { $name } already exists
# in changes
ui-app-templates-label-becomes-rev-r = { $label } becomes Rev { $r }
# in changes
ui-app-templates-label-is-new-in-imbrex = { $label } was added to { -pdm }
# in changes
ui-app-templates-label-changed = { $label } changed
# in changes
ui-app-templates-label-is-new = { $label } was created
# in changes, passed to map
ui-app-templates-n-is-deleted = { $n } was deleted
# in save_label
ui-app-templates-save-as-rev-else = Save as Rev { $else }
# in save_label, passed to String
ui-app-templates-save = Save
# in core_at, passed to ok_or_else
ui-app-templates-which-property = No property was given
# in set_kind
ui-app-templates-yes = Yes
# in set_kind, passed to else
ui-app-templates-no = No
# in set_kind, passed to Err
ui-app-templates-which-kind = No type was given
# in send_template
ui-app-templates-use-template = Use Template
# in send_template
ui-app-templates-remove-template = Remove Template
# in use_template
ui-app-templates-that-template-is-no-longer-in = That template is no longer in { -pdm }
# in use_template, passed to ok_or_else
ui-app-templates-no-template-is-called-name = There is no template called { $name }
# in use_template, passed to ok_or
ui-app-templates-which-template = No template was given
# in use_template, passed to ok_or
ui-app-templates-that-template-is-no-longer-in-2 = That template is no longer in My templates
# in update_template, passed to ok_or
ui-app-templates-the-template-is-as-the-model = The template already matches the model
# in remove_template, passed to Err
ui-app-templates-the-model-uses-no-template = The model does not use a template
# in templates_dialog_command, passed to Err
ui-app-templates-open-property-templates-first = Open Property Templates first
# in templates_dialog_command, passed to Err
ui-app-templates-only-an-admin-makes-the-organisations = Only an admin can create the organisation's templates
# in templates_dialog_command, passed to ok_or
ui-app-templates-make-or-pick-a-template-first = Make or select a template first
# in templates_dialog_command, passed to Err
ui-app-templates-only-a-choice-has-a-list = Only a Choice property has a list
# in templates_dialog_command, passed to ok_or
ui-app-templates-which-choice = No option was given
# in templates_dialog_command, passed to Err
ui-app-templates-other-is-not-a-template-command = { $other } is not a template command
# in template_edit, passed to Err
ui-app-templates-which-field = No field was given
# in template_edit, passed to Err
ui-app-templates-only-a-number-has-a-unit = Only a Number property has a unit
# in save_templates, passed to problems
ui-app-templates-fix-n-problems-to-save = { $n ->
    [one] Fix { $n } problem to save
   *[other] Fix { $n } problems to save
}
# in save_templates
ui-app-templates-sign-in-to-imbrex-to-save = Sign in to { -pdm } to save the organisation's templates
# in share_property_template, passed to say_status
ui-app-templates-name-is-revision-revision-in-org = { $name } is revision { $revision } in { $org }
# in own_arg, passed to Err
ui-app-templates-a-core-property-is-always-text = A core property is always text
