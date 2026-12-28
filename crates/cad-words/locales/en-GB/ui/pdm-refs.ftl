### Text of crates/cad-ui/src/pdm_refs.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in used_configurations
ui-pdm-refs-its-defaults = its default values
# in used_configurations, passed to map_or_else
ui-pdm-refs-a-configuration-it-no-longer-has = a configuration that no longer exists
# in uses_words
ui-pdm-refs-label-v-number = { $label } · v{ $number }
# in choices, passed to map
ui-pdm-refs-v-number = {" "}· v{ $number }
# in choices, passed to unwrap_or_else
ui-pdm-refs-its-branch = its branch
# in choices, passed to main_words
ui-pdm-refs-follow-main-label-now = Follow main · { $label } now
# in choices, passed to main_words
ui-pdm-refs-follow-main = Follow main
# in choices, passed to Choice
ui-pdm-refs-always-the-latest-production-release = Always uses the latest production release.
# in choices, passed to rev
ui-pdm-refs-revision-used = Revision { $used }
# in choices, passed to rev
ui-pdm-refs-pinned-to-r = Pinned to { $r }.
# in choices, passed to rev
ui-pdm-refs-pinned-to-used = Pinned to { $used }.
# in choices, passed to Choice
ui-pdm-refs-revision-label-n = Revision { $label }{ $n }
# in choices, passed to Choice
ui-pdm-refs-the-newer-release-other-assemblies-keep = The newer release. Other assemblies are not changed.
# in choices, passed to Choice
ui-pdm-refs-pin-to-used = Pin to { $used }
# in choices, passed to Choice
ui-pdm-refs-newer-versions-do-not-change-it = Stays the same when there are newer versions.
# in choices
ui-pdm-refs-your-work-on-name-words = Your work on { $name } · { $words }
# in choices
ui-pdm-refs-what-you-saved-and-have-not = Your saved changes, including those you have not committed. Only while { $assembly } is a draft.
# in choices
ui-pdm-refs-follow-name-used-now = Follow { $name } · { $used } now
# in choices
ui-pdm-refs-its-latest-commit-released-or-not = Uses the latest commit, whether released or not. Only while { $assembly } is a draft.
# in choices, passed to Choice
ui-pdm-refs-your-work-on-branch-words = Your work on { $branch } · { $words }
# in choices, passed to Choice
ui-pdm-refs-what-you-saved-and-have-not-2 = Your saved changes, as shown in its tab, including those you have not committed. Only while { $assembly } is a draft.{ $else }
# in choices, passed to unsaved
ui-pdm-refs-save-the-part-to-bring-in = {" "}Save the part to include its unsaved changes.
# in choices, passed to Choice
ui-pdm-refs-follow-a-branch = Follow a branch…
# in choices, passed to Choice
ui-pdm-refs-a-version = A version…
# in choices, passed to Choice
ui-pdm-refs-pin-to-any-committed-version = Pin to any committed version.
# in pdm_work_of
ui-pdm-refs-nothing-committed = nothing has been committed
# in pdm_ref_components, passed to ok_or
ui-pdm-refs-open-an-assembly-first = Open an assembly first
# in pdm_ref_components
ui-pdm-refs-select-a-component-from-imbrex = Select a component from { -pdm }
# in pdm_reference_model, passed to ok_or
ui-pdm-refs-which-model = No model was given
# in pdm_reference_model, passed to ok_or
ui-pdm-refs-open-the-drawing-first = Open the drawing first
# in pdm_reference_model
ui-pdm-refs-its-part-is-not-from-imbrex = This component's part is not from { -pdm }
# in pdm_reference_model, passed to ok_or
ui-pdm-refs-it-uses-the-newest-release-already = This already uses the newest release
# in pdm_reference_model, passed to ok_or
ui-pdm-refs-which-version = No version was given
# in pdm_reference, passed to ok_or
ui-pdm-refs-pick-the-version-from-the-components = Choose the version from the component's version tag in the tree
# in pdm_point, passed to unwrap_or_else
ui-pdm-refs-the-part = the part
# in pdm_point, passed to say_status
ui-pdm-refs-bringing-title-in = Bringing { $title } in…
# in pdm_newer_releases, passed to say_status
ui-pdm-refs-every-component-uses-its-newest-release = Every component already uses its newest release
# in pdm_insert
ui-pdm-refs-a-drawing = a drawing
# in pdm_insert, passed to else
ui-pdm-refs-an-assembly = an assembly
# in pdm_insert, passed to Err
ui-pdm-refs-only-parts-and-assemblies-go-into = Only parts and assemblies can be added to { $into }
# in pdm_import, passed to ok_or
ui-pdm-refs-open-a-part-to-import-into = Open a part to import into
# in pdm_import, passed to Err
ui-pdm-refs-title-is-what-import-takes-a = { $title } is { $what }. Only a part can be imported.
# in pdm_import, passed to pdm_say_failed
ui-pdm-refs-title-came-after-its-part-was = { $title } was downloaded after you left the part. Go back to the part and import it again.
# in pdm_follow_moved, passed to unwrap_or_else
ui-pdm-refs-a-part = A part
# in pdm_follow_moved, passed to unwrap_or_else
ui-pdm-refs-a-newer-version = a newer version
# in pdm_follow_moved
ui-pdm-refs-pin = Pin
# in pdm_follow_moved, passed to pdm_toast_actions
ui-pdm-refs-title-moved-to-n = { $title } moved to { $n }
# in pdm_follow_moved, passed to pdm_toast_actions
ui-pdm-refs-label-has-unsaved-changes-so-it = { $label } has unsaved changes, so it shows the earlier version. When you save it, everything that shows { $title } reopens. To stay on this version, pin it.
# in pdm_reopen_together, passed to named
ui-pdm-refs-opening-the-documents-again = Opening the documents again
# in pdm_insert, passed to ok_or
ui-pdm-refs-open-an-assembly-or-a-drawing = Open an assembly or a drawing to insert into
