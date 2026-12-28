### Text of crates/cad-ui/src/app_properties.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in physical, passed to mass_unanswered
ui-app-properties-not-measured = Not measured
# in physical, passed to else
ui-app-properties-measuring = Measuring…
# in physical, passed to PhysicalRow
ui-app-properties-material = Material
# in physical
ui-app-properties-none = None
# in physical, passed to row
ui-app-properties-mass = Mass
# in physical, passed to solids
ui-app-properties-no-material = No material
# in physical, passed to row
ui-app-properties-volume = Volume
# in physical, passed to row
ui-app-properties-surface-area = Surface area
# in physical, passed to row
ui-app-properties-centre-of-mass = Centre of mass
# in propertied, passed to ok_or
ui-app-properties-open-a-part-first = Open a part first
# in propertied, passed to Err
ui-app-properties-properties-belong-to-a-part-or = Only parts and assemblies have properties
# in propertied, passed to Err
ui-app-properties-this-engine-keeps-no-properties = Properties are not available for this document
# in property_key, passed to ok_or
ui-app-properties-which-property = No property was given
# in property_key, passed to ok_or_else
ui-app-properties-the-model-has-no-property-key = The model does not have a property called { $key }
# in begin_property_value, passed to Err
ui-app-properties-name-has-a-value-per-configuration = { $name } has a different value in each configuration. Change it in the Configuration table.
# in begin_property_value, passed to Err
ui-app-properties-name-is-picked-not-typed = { $name } must be selected, not typed
# in begin_property_rename, passed to Err
ui-app-properties-name-cannot-be-renamed-only-model = { $name } cannot be renamed. Only properties of the model can be renamed.
# in commit_property_field, passed to property_request
ui-app-properties-add-property = Add Property
# in commit_property_field, passed to property_request
ui-app-properties-rename-property = Rename Property
# in commit_property_field, passed to property_request
ui-app-properties-edit-property = Edit Property
# in toggle_property, passed to Err
ui-app-properties-name-is-not-a-yes-or = { $name } is not a Yes or No property
# in rekind_property, passed to Err
ui-app-properties-name-cannot-change-kind-only-model = { $name } cannot be changed to another type. Only properties of the model can.
# in rekind_property, passed to ok_or
ui-app-properties-which-kind = No type was given
# in rekind_property, passed to Err
ui-app-properties-no-kind-is-called-other = There is no property type called { $other }
# in move_property
ui-app-properties-name-cannot-be-moved-only-model = { $name } cannot be moved. Only properties of the model can be moved.
# in move_property, passed to property_request
ui-app-properties-move-property = Move Property
# in delete_property, passed to Err
ui-app-properties-name-cannot-be-deleted-only-model = { $name } cannot be deleted. Only properties of the model can be deleted.
# in delete_property, passed to property_request
ui-app-properties-delete-property = Delete Property
# in property_table, passed to Err
ui-app-properties-configurations-belong-to-a-part-or = Only parts and assemblies have configurations
# in missing_table, passed to ok_or
ui-app-properties-open-it-here-to-set-them = Open this item first. Its properties are typed in its table.
