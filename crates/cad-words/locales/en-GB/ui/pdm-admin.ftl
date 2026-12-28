### Text of crates/cad-ui/src/pdm_admin.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in overrides_said, passed to needed
ui-pdm-admin-a-level-release-here-needs-approvers = { $level ->
    [production] a production
   *[prototype] a prototype
} release here needs { $approvers ->
    [1] an approver
    [2] two approvers
    [3] three approvers
   *[other] { $approvers } approvers
}
# in overrides_said, passed to else
ui-pdm-admin-a-level-release-here-needs-no = { $level ->
    [production] a production
   *[prototype] a prototype
} release here does not need approval
# in overrides_said, passed to push
ui-pdm-admin-level-kind-s-are-named-level2 = { $level ->
    [production] production
   *[prototype] prototype
} { $kind ->
    [assembly] assemblies
    [drawing] drawings
   *[part] parts
} are named { $level2 }
# in overrides_said
ui-pdm-admin-name-takes-the-organisations-settings = { $name } uses the organisation's settings.
# in overrides_said
ui-pdm-admin-name-takes-the-organisations-settings-except = { $name } uses the organisation's settings except one: { $out }.
# in overrides_said
ui-pdm-admin-name-takes-the-organisations-settings-except-2 = { $name } uses the organisation's settings except { $n }: { $join }.
# in preview, passed to Some
ui-pdm-admin-typed-at-each-release = typed at each release
# in preview, passed to Some
ui-pdm-admin-join-then-then = { $join }, … then { $then }
# in set_field, passed to ok_or
ui-pdm-admin-on-or-off = On or off?
# in set_field, passed to ok_or
ui-pdm-admin-how-many-approvers = How many approvers?
# in set_field, passed to Err
ui-pdm-admin-approvers-or-admins-only = Approvers or admins only?
# in set_field, passed to Err
ui-pdm-admin-no-revision-style-other = There is no revision style { $other }
# in set_field, passed to Err
ui-pdm-admin-a-release-raises-major-minor-or = A release must be major, minor or patch, not { $other }
# in set_field, passed to Err
ui-pdm-admin-pdm-set-level-no-other = pdm.set_level: there is no { $other }
# in pdm_admin_command, passed to Err
ui-pdm-admin-which-project = No project was given
# in admin_guard, passed to Err
ui-pdm-admin-only-an-admin-changes-the-organisations = Only an admin can change the organisation's settings
# in pdm_admin_ui, passed to ok_or
ui-pdm-admin-whose-devices = No person was given
# in pdm_admin_ui, passed to Err
ui-pdm-admin-pdm-ui-no-other = pdm.ui: there is no { $other }
# in admin_set_role, passed to Err
ui-pdm-admin-as-what = No role was given
# in admin_invite_now, passed to Err
ui-pdm-admin-a-name-and-an-email-address = Type a name and an email address
# in admin_invite_now, passed to Admin
ui-pdm-admin-admin = Admin
# in admin_dialog_waits, passed to Some
ui-pdm-admin-type-their-name = Type their name
# in admin_dialog_waits, passed to Some
ui-pdm-admin-type-their-email-address = Type their email address
# in admin_dialog_waits, passed to Some
ui-pdm-admin-name-the-project = Name the project
# in admin_dialog_waits, passed to Some
ui-pdm-admin-pick-who-to-add = Select who to add
# in admin_new_project_now, passed to Err
ui-pdm-admin-a-project-needs-a-name = Type a name for the project
# in admin_new_project_now, passed to Err
ui-pdm-admin-that-document-is-not-open = That document is not open
# in admin_set_level, passed to ok_or
ui-pdm-admin-prototype-or-production = Prototype or production?
# in admin_set_level, passed to ok_or
ui-pdm-admin-the-settings-are-not-loaded-yet = The settings are still loading
# in admin_set_level, passed to Err
ui-pdm-admin-only-a-project-overrides-the-organisations = Only a project can have settings different from the organisation's
# in admin_set_level, passed to ok_or
ui-pdm-admin-the-projects-settings-are-not-loaded = The project's settings are still loading
# in admin_send, passed to Protocol
ui-pdm-admin-no-project = no project
# in pdm_admin_dialog, passed to ok_or
ui-pdm-admin-pick-who = Select who
# in admin_invite_now, passed to else
ui-pdm-admin-word-in-join = { $word } in { $join }
# in admin_set_role: no person named
ui-pdm-admin-who = Who?
# in admin_warn_uses: an alert's title, someone given projects whose items use those of projects they are not in; $who is the person's name, $projects those missing, listed
ui-pdm-admin-add-who-to-projects-too = Also add { $who } to { $projects }
# in admin_warn_uses: the alert's detail; $given the projects given, $projects those missing, $count how many are missing
ui-pdm-admin-the-items-in-given-use-items = The items in { $given } use items in { $projects }. If { $who } cannot open { $count ->
    [one] that project
   *[other] those projects
}, those parts will be missing.
# in admin_warn_uses: the alert's button for each project missing
ui-pdm-admin-add-to-project = Add to { $project }
