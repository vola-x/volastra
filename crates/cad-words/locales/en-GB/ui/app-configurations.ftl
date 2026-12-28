### Text of crates/cad-ui/src/app_configurations.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-configurations-show-configuration = Show Configuration
# in said, passed to String
ui-app-configurations-building-max-of-total = Building { $max } of { $total }
# in id_arg, passed to ok_or_else
ui-app-configurations-that-configuration-is-no-longer-in = That configuration no longer exists in the part
# in id_arg, passed to ok_or_else
ui-app-configurations-the-part-has-one-configuration = The part has only one configuration
# in name_problem, passed to map
ui-app-configurations-another-configuration-is-called-n = There is already a configuration called { $n }
# in configuration_command, passed to ok_or_else
ui-app-configurations-open-a-part-first = Open a part first
# in set_display_only: the Add dialog's part closed meanwhile
ui-app-configurations-that-part-is-no-longer-open = That part is no longer open
# in configuration_command, passed to Err
ui-app-configurations-which-side-variables-or-properties = The side must be variables or properties
# in bound_field_command, passed to Err
ui-app-configurations-which-variable = No variable was given
# in bound_field_command, passed to Err
ui-app-configurations-open-the-sketch-first = Open the sketch first
# in bound_field_command, passed to ok_or
ui-app-configurations-start-a-feature-tool-first = Start a feature tool first
# in show_variable, passed to Err
ui-app-configurations-no-variable-is-called-name = No variable is called { $name }
# in vary_field, passed to Err
ui-app-configurations-this-engine-keeps-no-configurations = Configurations are not available for this document
# in vary_field, passed to ok_or
ui-app-configurations-that-value-cannot-follow-a-variable = That value cannot use a variable
# in vary_field, passed to configuration_request
ui-app-configurations-add-variable = Add Variable
# in vary_field, passed to configuration_request
ui-app-configurations-vary-by-configuration = Vary by Configuration
# in vary_pattern_field, passed to ok_or
ui-app-configurations-open-an-assembly-first = Open an assembly first
# in vary_pattern_field, passed to ok_or
ui-app-configurations-the-pattern-tool-is-not-open = The pattern tool is not open
# in configurable, passed to Err
ui-app-configurations-configurations-belong-to-a-part-or = Only parts and assemblies have configurations
# in commit_configuration_name, passed to configuration_request
ui-app-configurations-rename-configuration = Rename Configuration
# in commit_configuration_name, passed to configuration_request
ui-app-configurations-add-configuration = Add Configuration
# in show_configuration, passed to named
ui-app-configurations-rebuilding = Rebuilding
# in delete_configuration, passed to Err
ui-app-configurations-the-default-configuration-cannot-be-deleted = The default configuration cannot be deleted. Make another the default first.
# in delete_configuration, passed to unwrap_or_else
ui-app-configurations-it = This configuration
# in delete_configuration, passed to Err
ui-app-configurations-name-is-used-in-join-point = { $name } is used in { $join }. Choose another configuration for { $n ->
    [one] it
   *[other] them
} first.
# in delete_configuration, passed to configuration_request
ui-app-configurations-delete-configuration = Delete Configuration
# in make_default_configuration, passed to configuration_request
ui-app-configurations-set-default-configuration = Set Default Configuration
# in vary_variable, passed to else
ui-app-configurations-same-in-every-configuration = Same in Every Configuration
# in begin_configuration_value, passed to ok_or_else
ui-app-configurations-variable-does-not-vary = { $variable } is the same in every configuration
# in set_configuration_value, passed to configuration_request
ui-app-configurations-edit-variable = Edit Variable
# in leave_out, passed to Err
ui-app-configurations-which-features = No features were given
# in leave_out, passed to Err
ui-app-configurations-there-is-one-configuration-use-suppress = There is only one configuration. Use Suppress.
# in leave_out, passed to left_out
ui-app-configurations-suppress = Suppress
# in leave_out, passed to else
ui-app-configurations-unsuppress = Unsuppress
# in refresh_configuration_table, passed to Failed
ui-app-configurations-configuration-table = Configuration Table
# in use_configuration, passed to ok_or
ui-app-configurations-a-components-configuration-is-picked-in = Only a component in an assembly can use another configuration
# in use_configuration, passed to Err
ui-app-configurations-which-components = No components were given
# in use_configuration, passed to configuration_request
ui-app-configurations-use-configuration = Use Configuration
# in begin_configuration_property, passed to ok_or
ui-app-configurations-which-property = No property was given
# in set_configuration_property, passed to configuration_request
ui-app-configurations-edit-configuration-properties = Edit Configuration Properties
# in vary_material, passed to ok_or
ui-app-configurations-which-body = No body was given
# in vary_material, passed to Err
ui-app-configurations-a-material-can-vary-once-there = Add a second configuration to vary a material
# in set_configuration_material, passed to configuration_request
ui-app-configurations-apply-material = Apply Material
# in rebuild_all_configurations, passed to say_status
ui-app-configurations-every-configuration-is-built = Every configuration is built
# in next_configuration_build, passed to total
ui-app-configurations-built-n-configurations = { $n ->
    [one] Built { $n } configuration
   *[other] Built { $n } configurations
}
# in next_configuration_build, passed to Failed
ui-app-configurations-rebuild-all-configurations = Rebuild All Configurations
# in display_uses_in: why an assembly's configuration cannot stop being display only; $component, $part and $configuration are names, $here the assembly's configuration
ui-app-configurations-component-uses-part-configuration-in = { $component } uses { $part } › { $configuration } in { $here }, which is display only. Choose another configuration of { $part } for it first.
# in set_display_only: the configuration change, named where it fails
ui-app-configurations-mark-display-only = Mark Display Only
# in set_display_only: as above
ui-app-configurations-unmark-display-only = Unmark Display Only
# in use_configuration: a component given a display-only configuration of its part in a product configuration; $name is the configuration's
ui-app-configurations-name-is-display-only-a-component = { $name } is display only. Only drawings and this assembly's display-only configurations can use it.
