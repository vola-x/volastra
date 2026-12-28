### Text of crates/cad-core/src/properties.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in check, passed to refused
core-properties-name-is-a-number-v-is = { $name } must be a number, not “{ $v }”
# in check, passed to refused
core-properties-name-is-one-of-choices-v = { $name } must be one of { $choices }, not “{ $v }”
# in check, passed to refused
core-properties-name-is-yes-or-no-v = { $name } must be Yes or No, not “{ $v }”
# in label, passed to self
core-properties-text = Text
# in label, passed to self
core-properties-number = Number
# in label, passed to self
core-properties-choice = Choice
# in label, passed to self
core-properties-yes-or-no = Yes or No
# in tidied, passed to refused
core-properties-c-is-in-the-list-twice = { $c } is in the list twice
# in tidied, passed to refused
core-properties-a-choice-needs-a-list-to = A Choice property needs a list of options
# in said
core-properties-n-has-no-value-why = { $n } does not have a value: { $why }
# in said
core-properties-no-variable-is-called-n = No variable is called { $n }
# in get_mut, passed to refused
core-properties-the-model-has-no-property-key = The model does not have a property called { $key }
# in takes, passed to map
core-properties-name-is-taken-by-the-property = { $name } is already used by the property { $name2 }
# in key_checked, passed to refused
core-properties-a-property-needs-a-name = A property needs a name
# in key_checked, passed to refused
core-properties-name-is-not-a-name-it = { $name } is not a valid name. Use at least one letter or digit.
# in key_checked, passed to refused
core-properties-name-is-another-propertys-name = Another property is already called { $name }
# in key_checked, passed to refused
core-properties-name-is-taken-it-is-a = { $name } is already a built-in property, a unit or a function
# in key_checked, passed to refused
core-properties-name-is-taken-by-the-variable = { $name } is already used by the variable { $key }
# in rename, passed to refused
core-properties-name-is-a-property-every-model = { $name } cannot be renamed. Every model has this property.
# in rename, passed to refused
core-properties-name-is-the-templates-it-is = { $name } comes from the template. Rename it there.
# in remove, passed to refused
core-properties-name-is-a-property-every-model-2 = { $name } cannot be deleted. Every model has this property.
# in remove, passed to refused
core-properties-name-is-the-templates-remove-template = { $name } is from the template. Use Remove Template, or remove it from the template.
# in move_to, passed to refused
core-properties-the-properties-every-model-has-keep = Built-in properties cannot be moved
# in set_kind, passed to refused
core-properties-name-is-text-in-every-model = { $name } is always text
# in set_kind, passed to refused
core-properties-name-is-the-templates-its-kind = { $name } comes from the template. Change its type there.
# in set_kind, passed to PropertyError
core-properties-trim-end-matches-in-configuration-there = { $trim_end_matches } (configuration { $there })
# in label
core-properties-name-rev-revision = { $name } · Rev { $revision }
# in tidied, passed to refused
core-properties-a-template-needs-a-name = A template needs a name
# in tidied, passed to refused
core-properties-each-of-a-templates-properties-needs = Each of a template's properties needs a name
# in tidied, passed to refused
core-properties-pname-is-not-a-name-it = { $pname } is not a valid name. Use at least one letter or digit.
# in tidied, passed to refused
core-properties-pname-is-in-the-template-twice = { $pname } is in the template twice
# in tidied, passed to refused
core-properties-pname-is-taken-it-is-a = { $pname } is already a built-in property, a unit or a function
# in problems, passed to say
core-properties-needs-a-name = Type a name
# in problems
core-properties-it = This property
# in use_template, passed to PropertyError
core-properties-name-of-the-model-does-not = The model's { $name } does not match the template: { $e }
# in label, passed to self
core-properties-part-number = Part number
# in label, passed to self
core-properties-description = Description
# in new, passed to new
core-properties-variables = Variables
# BodyRole::label: a body's role, in its menu's Role submenu: a piece of the part it is modelled in
core-properties-part-of-this-part = Part of This Part
# BodyRole::label: as above, a part of its own, with its own part number
core-properties-its-own-part = Separate Part
# BodyRole::label: as above, a body used only while modelling
core-properties-modelling-helper = Modelling Helper
# BodyRole::means: what Part of This Part means, in its tooltip
core-properties-a-piece-of-this-part-it = No part number of its own
# BodyRole::means: what Its Own Part means
core-properties-a-part-of-its-own-it = Has its own part number. Split Part can make it a component.
# BodyRole::means: what Modelling Helper means, in its tooltip and on the Outliner's mark
core-properties-used-only-while-modelling-assemblies = Left out of assemblies, drawings, exports and { -pdm }
