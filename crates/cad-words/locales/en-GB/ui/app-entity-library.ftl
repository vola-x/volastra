### Text of crates/cad-ui/src/app_entity_library.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in write_whole, passed to ok_or
ui-app-entity-library-that-file-has-no-folder = That file is not in a folder
# in org_template_path
ui-app-entity-library-sign-in-to-imbrex-first = Sign in to { -pdm } first
# in ask_template_read, passed to ok_or
ui-app-entity-library-open-a-sketch-first = Open a sketch first
# in insert_pick_shared, passed to ok_or_else
ui-app-entity-library-imbrex-has-no-such-template-now = That template is no longer in { -pdm }
# in template_version, passed to ok_or
ui-app-entity-library-which-version = No version was given
# in template_version, passed to ok_or
ui-app-entity-library-select-a-copy-of-a-template = Select a copy of a template first
# in template_version, passed to ok_or_else
ui-app-entity-library-only-a-template-from-imbrex-has = Only a template from { -pdm } has versions
# in template_version, passed to Err
ui-app-entity-library-sign-in-to-imbrex-to-pick = Sign in to { -pdm } to select another version
# in share_entity_template, passed to Err
ui-app-entity-library-only-an-admin-shares-templates-with = Only an admin can share templates with the organisation in { -pdm }
# in share_entity_template, passed to ok_or
ui-app-entity-library-that-file-has-no-name = That file does not have a name
# in share_entity_template, passed to map_err
ui-app-entity-library-name-could-not-be-read-e = { $name } could not be read: { $e }
# in share_entity_template
ui-app-entity-library-name-is-version-revision-in-imbrex = { $name } is version { $revision } in { -pdm }
# in keep_entity_template, passed to say_status
ui-app-entity-library-name-is-in-your-templates-folder = { $name } is in your templates folder
# Why Imbrex cannot be picked in Save as Template: a tooltip, or under the rows.
ui-app-entity-library-sign-in-to-imbrex-to-save = Sign in to { -pdm } to save templates there
ui-app-entity-library-only-an-admin-can-save = Only an admin can save templates to { -pdm }. Ask an Admin.
# While every copy in the part is updated, what failed if it does, and once done. $name: the template's.
ui-app-entity-library-updating-copies = Updating copies…
ui-app-entity-library-update = Update
ui-app-entity-library-every-copy-is-updated = Every copy of { $name } is up to date
