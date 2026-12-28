### Text of crates/cad-ui/src/properties_panel.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in panel
ui-properties-panel-this-engine-keeps-no-properties-volastras = Properties need { -app }'s own engine
# in panel, passed to section
ui-properties-panel-core-properties = Core properties
# in panel, passed to section
ui-properties-panel-template-properties = Template properties
# in panel
ui-properties-panel-rev-value-is-in-imbrex = Rev { $value } is in { -pdm }
# in panel
ui-properties-panel-my-templates-has-changed-it = This template has changed in My templates
# in panel, passed to child
ui-properties-panel-update = Update
# in panel, passed to small_button
ui-properties-panel-use-a-template = Use a Template
# in panel, passed to icon_or_wait
ui-properties-panel-add-property = Add Property
# in panel, passed to section
ui-properties-panel-model-properties = Model properties
# in panel, passed to hint
ui-properties-panel-for-anything-else-a-lead-time = Use this for anything else, such as a lead time, a supplier or a finish.
# in panel, passed to child
ui-properties-panel-from-the-model = from the model
# in panel, passed to section
ui-properties-panel-physical-properties = Physical properties
# in panel, passed to child
ui-properties-panel-missing-required-are-not-set-it = { $missing ->
    [one] { $missing } required value is not set, so this cannot be released.
   *[other] { $missing } required values are not set, so this cannot be released.
}
# in panel, passed to child
ui-properties-panel-show-in-table = Show in Table
# in bodies_section, passed to icon_or_wait
ui-properties-panel-body-numbers-in-the-configuration-table = Body Numbers in the Configuration Table
# in bodies_section, passed to child
ui-properties-panel-count-parts = { $count } parts
# in bodies_section, passed to else
ui-properties-panel-clashes-clashes = { $clashes ->
    [one] { $clashes } clash
   *[other] { $clashes } clashes
}
# in bodies_section, passed to section
ui-properties-panel-bodies = Bodies
# in bodies_section, passed to hint
ui-properties-panel-every-bodys-default-a-bodys-own = Used for every body. To give a body its own number, in one configuration or in all of them, type it in the Configuration table.
# in title_row, passed to label_text
ui-properties-panel-title = Title
# in property_row
ui-properties-panel-unit = Unit
# in property_row, passed to else
ui-properties-panel-choices-a-comma-between = Choices, a comma between
# in rest_value, passed to missing
ui-properties-panel-required = Required
# in rest_value, passed to else
ui-properties-panel-not-set = Not set
# in rest_value
ui-properties-panel-no = No
# in varying_value, passed to AnyElement
ui-properties-panel-name-varies-by-configuration-a-click = { $name } is different in each configuration. Click to open it in the Configuration table.
# in physical_row, passed to view
ui-properties-panel-a-value-per-configuration-a-click = This value differs by configuration. Click to change it in the Configuration table.
# in physical_row, under the Mass row: opens the Mass Properties panel
ui-properties-panel-edit-mass-properties = Edit Mass Properties
# in physical_row, the same in an assembly: its Mass Properties panel, which lists its components
ui-properties-panel-mass-of-each-component = Mass of Each Component
