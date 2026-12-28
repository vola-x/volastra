### Text of crates/cad-model/src/properties.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in use_template, passed to PropertyError
model-properties-trim-end-matches-in-configuration-name = { $trim_end_matches } in configuration { $name }
# in remove_template, passed to ConfigurationError
model-properties-the-model-uses-no-template = The model does not use a template
# in set_configuration_property, passed to ConfigurationError
model-properties-the-model-has-no-property-key = The model does not have a property called { $key }
# in set_configuration_property, passed to ConfigurationError
model-properties-that-configuration-is-no-longer-in = That configuration is no longer in the document
