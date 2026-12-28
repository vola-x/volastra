### Text of crates/cad-ui/src/configurations_view.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-configurations-view-the-default-thumbnails-and-what-a = The default configuration. It is used for thumbnails, and when the item is added to an assembly or a drawing.
# in status_mark
ui-configurations-view-name-uses-a-configuration-of-a = { $name } uses an out-of-date configuration of a part. It is rebuilt when you show { $name }, or with Rebuild All Configurations.
# in status_mark
ui-configurations-view-name-is-out-of-date-built = { $name } is out of date. It is rebuilt when you show or use it, or with Rebuild All Configurations.
# in status_mark
ui-configurations-view-name-uses-a-configuration-of-a-2 = { $name } uses a configuration of a part that has failed features
# in status_mark
ui-configurations-view-features-fail-in-name-show-it = Some features failed in { $name }. Show this configuration to see which.
# in star, passed to view
ui-configurations-view-make-the-default = Make the Default
# in panel, passed to heading
ui-configurations-view-configurations = Configurations
# in panel, passed to icon_or_wait
ui-configurations-view-new-configuration-a-copy-of-the = Creates a copy of the current configuration
# in panel, passed to hint
ui-configurations-view-name-the-new-configuration-a-copy = Type a name for the new configuration, a copy of { $of } · Esc cancels
# in panel, passed to hint
ui-configurations-view-with-a-second-configuration-a-variable = With a second configuration, you can suppress features and give variables different values.
# in panel, passed to hint: an assembly's
ui-configurations-view-with-a-second-configuration-a-component = With a second configuration, you can suppress components, use other configurations of their parts and give variables different values.
# in panel, passed to empty_button
ui-configurations-view-new-configuration = New Configuration
# in pane: a button under the list, and what it reads once the table shows
ui-configurations-view-show-configuration-table = Show Configuration Table
ui-configurations-view-hide-configuration-table = Hide Configuration Table
# in panel, passed to view
ui-configurations-view-what-varies-in-each-configuration-and = Shows what is different in each configuration, and lets you change it
# in status_item, passed to view
ui-configurations-view-the-configuration-showing-a-click-shows = The current configuration. Click to show another.
# in config_head, passed to showing
ui-configurations-view-name-is-showing = { $name } is showing
# in config_head, passed to else
ui-configurations-view-show-name = Show { $name }
# in tick_cell, passed to left_out
ui-configurations-view-label-is-suppressed-in-this-configuration = { $label } is suppressed in this configuration. Click to unsuppress it.
# in tick_cell, passed to else
ui-configurations-view-label-is-in-this-configuration-click = { $label } is in this configuration. Click to suppress it.
# in tick_cell, passed to left_out
ui-configurations-view-suppressed = Suppressed
# in material_cell, passed to unwrap_or
ui-configurations-view-no-material = No material
# in material_head, passed to AnyElement
ui-configurations-view-label-s-material-in-each-configuration = { $label }'s material in each configuration
# in use_head, passed to AnyElement
ui-configurations-view-which-configuration-of-its-part-label = The configuration of its part that { $label } uses in each configuration
# in use_cell, passed to named
ui-configurations-view-missing-configuration = Missing configuration
# in use_cell
ui-configurations-view-default-name = Default · { $name }
# in use_cell
ui-configurations-view-default = Default
# in property_head
ui-configurations-view-name-required-and-not-set-in = { $name } is required and is not set in every configuration
# in property_head
ui-configurations-view-name-required = { $name }: required
# in group_name, passed to g
ui-configurations-view-core-properties = Core properties
# in group_name, passed to g
ui-configurations-view-template-properties = Template properties
# in group_name, passed to g
ui-configurations-view-model-properties = Model properties
# in property_cell, passed to child
ui-configurations-view-required = Required
# in property_cell, passed to child
ui-configurations-view-no = No
# in property_cell, passed to mine
ui-configurations-view-set-for-this-configuration-own = Set for this configuration only: { $own }
# in property_cell, passed to else
ui-configurations-view-the-models-value-the-same-in = The model's value, used in every configuration. Type a value to set one for this configuration only.
# in search_box
ui-configurations-view-search-configurations = Search configurations
# in table, passed to new
ui-configurations-view-down = Down
# in table, passed to tip
ui-configurations-view-a-row-for-each-configuration = A row for each configuration
# in table, passed to new
ui-configurations-view-across = Across
# in table, passed to tip
ui-configurations-view-a-column-for-each-configuration = A column for each configuration
# in table, passed to new
ui-configurations-view-variables = Variables
# in table, passed to tip
ui-configurations-view-what-varies-variables-features-materials = Shows what is different: variables, features and materials
# in table, passed to new
ui-configurations-view-properties = Properties
# in table, passed to tip
ui-configurations-view-each-configurations-properties = Each configuration's properties
# in table
ui-configurations-view-count-configurations-n-properties = { $n ->
    [one] { $count } configurations · { $n } property
   *[other] { $count } configurations · { $n } properties
}
# in table
ui-configurations-view-n-configurations-nothing-varies-yet = { $n } configurations · nothing varies yet
# in table
ui-configurations-view-n-configurations-m-rows-vary = { $m ->
    [one] { $n } configurations · { $m } value varies
   *[other] { $n } configurations · { $m } values vary
}
# in table, passed to button
ui-configurations-view-stop = Stop
# in table, passed to button
ui-configurations-view-rebuild-all = Rebuild All
# in table, passed to assembly
ui-configurations-view-the-assembly-has-one-configuration-its = This assembly has only one configuration, so its properties are in the Properties panel. Add a second to give each configuration its own properties here.
# in table, passed to else
ui-configurations-view-the-part-has-one-configuration-its = This part has only one configuration, so its properties are in the Properties panel. Add a second to give each configuration its own properties here.
# in table, passed to hint
ui-configurations-view-the-assembly-has-one-configuration-with = This assembly has only one configuration. Add a second to vary its variables, its suppressed components and mates, and the configuration each component uses.
# in table, passed to hint
ui-configurations-view-the-part-has-one-configuration-with = This part has only one configuration. Add a second to vary its variables and suppressed features.
# in table, passed to hint
ui-configurations-view-reading = Reading…
# in table, passed to hint
ui-configurations-view-to-vary-a-value-click-vary = To vary a value, click Vary by Configuration next to a variable in Variables. To suppress a component or a mate in the current configuration, right-click it and choose Suppress.
# in table, passed to hint
ui-configurations-view-to-vary-a-value-right-click = To vary a value, right-click its field in a feature's panel and choose Vary by Configuration, or click Vary by Configuration next to a variable in Variables. To suppress a feature in the current configuration, right-click it in the tree.
# in grid, passed to hint
ui-configurations-view-no-configurations-name-or-part-number = No configurations have a name or part number that contains “{ $configuration_query }”
# in grid, passed to corner
ui-configurations-view-varies = Varies
# in grid, passed to corner
ui-configurations-view-configuration = Configuration
# in show_filter, passed to new
ui-configurations-view-all = All
# in show_filter, passed to tip
ui-configurations-view-every-configuration = Every configuration
# in show_filter, passed to new
ui-configurations-view-missing = Missing
# in show_filter, passed to tip
ui-configurations-view-those-with-a-required-value-not = Configurations with a required value missing
# in missing_said, passed to child
ui-configurations-view-n-required-values-not-set = { $n ->
    [one] { $n } required value not set
   *[other] { $n } required values not set
}
# in properties_grid
ui-configurations-view-every-required-value-is-set-in = Every required value is set in every configuration
# in properties_grid, passed to head_text
ui-configurations-view-property = Property
# in bodies_grid, passed to head_text
ui-configurations-view-body = Body
# in bodies_grid, passed to head_text
ui-configurations-view-all-configurations = All configurations
# in bodies_grid, passed to field
ui-configurations-view-bodies-part-number = Bodies: part number
# in bodies_grid, passed to field
ui-configurations-view-bodies-description = Bodies: description
# in bodies_grid, passed to own
ui-configurations-view-its-own-rule-for-every-configuration = This body's own rule, for every configuration. Clear it to use the part's rule again.
# in bodies_grid, passed to else
ui-configurations-view-the-parts-rule-type-to-give = The part's rule. Type a rule to give this body its own in every configuration.
# in bodies_grid, passed to child
ui-configurations-view-not-in-name = not in { $name }
# in bodies_grid, passed to own
ui-configurations-view-typed-for-name-alone-emptied-the = Set for { $name } only. Clear it to use the rule again.
# in bodies_grid: whose rule a body's part number or description follows. $part: part or body, the message's choice; $name: a configuration
ui-configurations-view-from-the-part-rule-type-to = Set by the { $part ->
    [body] body's own
   *[part] part's
} rule. Type a number to use in { $name } only.
# in bodies_grid, passed to mark
ui-configurations-view-tip-bodies-of-different-shapes-are = { $tip } Bodies with different shapes have this number.
# in bodies_grid, passed to mark
ui-configurations-view-tip-the-same-shape-in-every = { $tip }. This body has the same shape in every configuration but different numbers, so it could be one part.
# in table, passed to push_str
ui-configurations-view-stale-out-of-date = {" "}· { $stale } out of date
# After the configurations out of date: how many fail to build. $fails: how many, a number.
ui-configurations-view-fails = { $fails ->
    [one] {" "}· { $fails } fails
   *[other] {" "}· { $fails } fail
}
# in display_mark: a display-only configuration's mark's tooltip, beside its name
ui-configurations-view-display-only-no-part-number = Display only. It has no part number, and can only be used by drawings and by display-only configurations of assemblies.
