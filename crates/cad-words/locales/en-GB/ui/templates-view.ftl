### Text of crates/cad-ui/src/templates_view.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in head, passed to child
ui-templates-view-property-templates = Property Templates
# in list, passed to list_heading
ui-templates-view-organisation = Organisation
# in list, passed to list_heading
ui-templates-view-my-templates = My templates
# in list, passed to child
ui-templates-view-new-template = New Template
# in list
ui-templates-view-sign-in-to-imbrex-to-see = Sign in to { -pdm } to see your organisation's templates too.
# in entry
ui-templates-view-rev-r = Rev { $r }
# in entry, passed to else
ui-templates-view-new = New
# in middle, passed to TextBox
ui-templates-view-type-a-name = Type a name
# in middle, passed to view
ui-templates-view-duplicate-delete = Duplicate, Delete
# in middle
ui-templates-view-rev-r-in-imbrex = Rev { $r } in { -pdm }
# in middle
ui-templates-view-new-in-imbrex-save-makes-it = New in { -pdm } · Save creates Rev 1
# in middle
ui-templates-view-in-my-templates = In My templates
# in middle
ui-templates-view-new-in-my-templates = New in My templates
# in middle, passed to users
ui-templates-view-place-n-models-open-use-it = { $n ->
    [one] { $place } · { $n } model open uses it
   *[other] { $place } · { $n } models open use it
}
# in middle, passed to child
ui-templates-view-only-an-admin-can-change-the = Only an admin can change the organisation's templates.
# in middle, passed to button
ui-templates-view-duplicate-to-my-templates = Duplicate to My templates
# in middle, passed to ro
ui-templates-view-click-a-property-to-see-how = Select a property to see its settings
# in middle, passed to else
ui-templates-view-click-a-property-to-edit-it = Select a property to edit it
# in middle, passed to child
ui-templates-view-each-value-is-what-a-model = These are the values a new model starts with
# in panel, passed to child
ui-templates-view-properties = Properties
# in panel, passed to section
ui-templates-view-core-properties = Core properties
# in panel, passed to label
ui-templates-view-title = Title
# in panel, passed to child
ui-templates-view-the-models-name = the model's name
# in panel
ui-templates-view-label-rev-r = { $label } · Rev { $r }
# in panel
ui-templates-view-label-new = { $label } · New
# in panel, passed to section
ui-templates-view-template-properties = Template properties
# in panel, passed to child
ui-templates-view-none-yet = None yet.
# in panel, passed to child
ui-templates-view-add-property = Add Property
# in panel, passed to section
ui-templates-view-model-properties = Model properties
# in panel, passed to faint_note
ui-templates-view-added-on-each-model = Added on each model
# in panel, passed to section
ui-templates-view-physical-properties = Physical properties
# in panel, passed to faint_note
ui-templates-view-worked-out-from-the-model = Calculated from the model
# in value_box, passed to else
ui-templates-view-not-set = Not set
# in panel_value, passed to Some
ui-templates-view-no = No
# in inspector, passed to child
ui-templates-view-click-a-property-in-the-panel = Select a property in the panel
# in inspector, passed to child
ui-templates-view-to-edit-it-here = to edit it here.
# in key_note
ui-templates-view-drawings-and-imbrex-read-it-as = In drawings and { -pdm }, its name is
# in required_row, passed to child
ui-templates-view-required = Required
# in required_row, passed to note
ui-templates-view-set-before-a-release-a-save = Must be set before a release. You can still save without it.
# in core_inspector, passed to eyebrow
ui-templates-view-editing-a-core-property = Editing a core property
# in core_inspector, passed to child
ui-templates-view-a-core-property-every-model-has = A core property is text, and every model has it under this name. The template only sets its first value and whether it is required.
# in core_inspector, passed to fld
ui-templates-view-name = Name
# in core_inspector, passed to fld
ui-templates-view-kind = Kind
# in core_inspector, passed to locked
ui-templates-view-text = Text
# in core_inspector, passed to fld
ui-templates-view-starts-as = Starts as
# in core_inspector, passed to note
ui-templates-view-what-a-model-taking-the-template = The value a new model starts with. You can use variables in double braces, as in the text of a drawing.
# in own_inspector, passed to icon_button
ui-templates-view-move-up = Move Up
# in own_inspector, passed to icon_button
ui-templates-view-it-is-the-first = This is already the first
# in own_inspector, passed to icon_button
ui-templates-view-move-down = Move Down
# in own_inspector, passed to icon_button
ui-templates-view-it-is-the-last = This is already the last
# in own_inspector, passed to eyebrow
ui-templates-view-editing-a-template-property = Editing a template property
# in own_inspector
ui-templates-view-number = Number
# in own_inspector
ui-templates-view-choice = Choice
# in own_inspector
ui-templates-view-yes-or-no = Yes or No
# in own_inspector, passed to note
ui-templates-view-any-text-it-may-name-variables = Type any text. You can use variables in double braces, as in the text of a drawing.
# in own_inspector, passed to note
ui-templates-view-a-tick-on-the-model = Shown as a tick box on the model.
# in own_inspector, passed to fld
ui-templates-view-unit = Unit
# in own_inspector, passed to TextBox
ui-templates-view-none = None
# in own_inspector, passed to note
ui-templates-view-shown-after-the-value-as-in = Shown after the value, as in 10 d. It can be any text, and values are not converted.
# in own_inspector, passed to fld
ui-templates-view-choices = Choices
# in own_inspector, passed to TextBox
ui-templates-view-a-choice = A choice
# in own_inspector, passed to icon_button
ui-templates-view-remove = Remove
# in own_inspector, passed to child
ui-templates-view-add-choice = Add Choice
# in own_inspector
ui-templates-view-yes = Yes
# in own_inspector, passed to note
ui-templates-view-what-a-model-taking-the-template-2 = The value a new model starts with. Not set leaves it empty.
# in own_inspector, passed to child
ui-templates-view-delete-property = Delete Property
# in empty, passed to child
ui-templates-view-no-templates-yet = No templates yet
# in empty, passed to child
ui-templates-view-a-template-is-a-named-list = A template is a named list of properties. A model that uses it gets them as its Template properties, with the values set here.
# in foot
ui-templates-view-fix-n-problems-to-save = { $n ->
    [one] Fix { $n } problem to save
   *[other] Fix { $n } problems to save
}
# in foot, passed to child
ui-templates-view-no-changes = No changes
# in foot, passed to then
ui-templates-view-waits-for-the-problems-to-be = Fix the problems first
# in foot, passed to Some
ui-templates-view-esc = Esc
