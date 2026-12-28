### Text of crates/cad-ui/src/pdm_admin_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in render, passed to empty
ui-pdm-admin-views-only-an-admin-sees-the-organisations = Only an admin can see the organisation's settings.
# in sidebar, passed to unwrap_or
ui-pdm-admin-views-the-organisation = The organisation
# in sidebar
ui-pdm-admin-views-organisation-you-are-an-admin = Organisation · you are an admin
# in sidebar, passed to else
ui-pdm-admin-views-organisation = Organisation
# in sidebar, passed to row
ui-pdm-admin-views-members = Members
# in sidebar, passed to row
ui-pdm-admin-views-approval-and-revisions = Approval and revisions
# in sidebar, passed to row
ui-pdm-admin-views-devices = Devices
# in sidebar, passed to row
ui-pdm-admin-views-server = Server
# in sidebar, passed to then
ui-pdm-admin-views-overrides-n = overrides { $n }
# in role_word, passed to r
ui-pdm-admin-views-viewer = Viewer
# in role_word, passed to r
ui-pdm-admin-views-editor = Editor
# in role_word, passed to r
ui-pdm-admin-views-approver = Approver
# in role_word, passed to r
ui-pdm-admin-views-admin = Admin
# in seen, passed to at
ui-pdm-admin-views-never-invited = never · invited
# in members_page, passed to unwrap_or
ui-pdm-admin-views-the-organisation-2 = the organisation
# in members_page, passed to empty
ui-pdm-admin-views-loading = Loading…
# in members_page, passed to header_cell
ui-pdm-admin-views-name = Name
# in members_page, passed to header_cell
ui-pdm-admin-views-email = Email
# in members_page, passed to header_cell
ui-pdm-admin-views-role = Role
# in members_page, passed to header_cell
ui-pdm-admin-views-projects = Projects
# in members_page, passed to header_cell
ui-pdm-admin-views-last-seen = Last seen
# in members_page
ui-pdm-admin-views-all-projects = All projects
# in members_page
ui-pdm-admin-views-no-project-yet = No project yet
# in members_page, passed to unwrap_or
ui-pdm-admin-views-several = Several
# in members_page, passed to title
ui-pdm-admin-views-people-in-org-a-role-set = { $people } in { $org }. A role set here applies in every project they work in.
# in members_page, passed to input
ui-pdm-admin-views-search-members = Search members
# in members_page, passed to btn
ui-pdm-admin-views-invite = Invite…
# in members_page, passed to child
ui-pdm-admin-views-roles = Roles
# in server_page
ui-pdm-admin-views-on-the-server = On the server
# in server_page, passed to unwrap_or_else
ui-pdm-admin-views-a-folder-each-computer-reaches = A folder that every computer can open
# in server_page, passed to host
ui-pdm-admin-views-only-reachable-while-this-computer-is = Can only be used while this computer is on.
# in server_page, passed to host
ui-pdm-admin-views-only-reachable-while-the-computer-it = Can only be used while the computer it runs on is on.
# in server_page, passed to chip
ui-pdm-admin-views-running = Running
# in server_page, passed to Cell
ui-pdm-admin-views-address = Address
# in server_page, passed to icon_button
ui-pdm-admin-views-copy-server-address = Copy Server Address
# in server_page, passed to Cell
ui-pdm-admin-views-version = Version
# in server_page, passed to map_or_else
ui-pdm-admin-views-not-known-yet = Not known yet
# in server_page, passed to then
ui-pdm-admin-views-up-to-date = Up to date
# in server_page, passed to Cell
ui-pdm-admin-views-runs-in = Runs in
# in server_page, passed to Cell
ui-pdm-admin-views-files = Files
# in server_page
ui-pdm-admin-views-sync-is-disabled-for-everyone-until = Sync is disabled for everyone until you start it again.
# in server_page
ui-pdm-admin-views-stop-the-server = Stop the server
# in server_page, passed to btn
ui-pdm-admin-views-stop-server = Stop Server…
# in server_page
ui-pdm-admin-views-delete-the-server = Delete the server
# in server_page
ui-pdm-admin-views-deletes-every-file-and-version-for = Deletes every file and version, for everyone. This cannot be undone.
# in server_page, passed to btn
ui-pdm-admin-views-delete-server = Delete Server…
# in devices_page, passed to child
ui-pdm-admin-views-each-members-devices = Each member's devices.
# in devices_page, passed to count_chip
ui-pdm-admin-views-must-volastra-must-be-updated = { $must } need a newer { -app }
# in devices_page, passed to child
ui-pdm-admin-views-volastra-must-be-updated = { -app } must be updated
# in devices_page, passed to map_or_else
ui-pdm-admin-views-unknown = Unknown
# in devices_page, passed to header_cell
ui-pdm-admin-views-person = Person
# in devices_page
ui-pdm-admin-views-invited-not-joined = Invited, not joined
# in devices_page, passed to else
ui-pdm-admin-views-signed-out = Signed out
# in devices_page
ui-pdm-admin-views-count-devices = { $count } devices
# in roles_legend, passed to child
ui-pdm-admin-views-opens-and-looks = opens and looks ·
# in roles_legend, passed to child
ui-pdm-admin-views-also-takes-locks-commits-branches-and = can also lock items, commit, and create branches and releases that do not need approval ·
# in roles_legend, passed to child
ui-pdm-admin-views-also-approves-reviews = also approves reviews ·
# in roles_legend, passed to child
ui-pdm-admin-views-also-runs-the-organisation-and-its = can also manage the organisation and its projects.
# in level_chip, passed to level
ui-pdm-admin-views-prototype = Prototype
# in level_chip, passed to level
ui-pdm-admin-views-production = Production
# in card_source, passed to child
ui-pdm-admin-views-overridden-in-p = Overridden in { $p }
# in card_source, passed to child
ui-pdm-admin-views-reset = Reset
# in card_source, passed to child
ui-pdm-admin-views-from-org = From { $org }
# in approval_card, passed to field_row
ui-pdm-admin-views-needs-approval = Needs approval
# in approval_card, passed to needed
ui-pdm-admin-views-released-once-approvers-approve-the-exact = Released when the approvers have approved those exact versions
# in approval_card, passed to else
ui-pdm-admin-views-anyone-who-may-edit-can-release = Anyone who can edit can also release
# in approval_card, passed to child
ui-pdm-admin-views-approved-by = Approved by
# in approval_card, passed to Admin
ui-pdm-admin-views-admins-only = Admins only
# in approval_card, passed to else
ui-pdm-admin-views-approvers = Approvers
# in approval_card, passed to child
ui-pdm-admin-views-at-least = at least
# in scheme_card, passed to new
ui-pdm-admin-views-letters = Letters
# in scheme_card, passed to new
ui-pdm-admin-views-numbers = Numbers
# in scheme_card, passed to new
ui-pdm-admin-views-dotted = Dotted
# in scheme_card, passed to new
ui-pdm-admin-views-free-text = Free text
# in scheme_card, passed to field_row
ui-pdm-admin-views-prefix = Prefix
# in scheme_card, passed to field_row
ui-pdm-admin-views-leave-out = Leave out
# in scheme_card, passed to field_row
ui-pdm-admin-views-after-z = After Z
# in scheme_card, passed to child
ui-pdm-admin-views-aa-ab = AA, AB, …
# in scheme_card, passed to field_row
ui-pdm-admin-views-starts-at = Starts at
# in scheme_card, passed to field_row
ui-pdm-admin-views-parts = Parts
# in scheme_card, passed to field_row
ui-pdm-admin-views-a-release-raises = A release raises
# in scheme_card, passed to Some
ui-pdm-admin-views-picked-in-the-release-dialog-this = The default. You can change it in the Release window.
# in scheme_card, passed to raise
ui-pdm-admin-views-major = Major
# in scheme_card, passed to raise
ui-pdm-admin-views-minor = Minor
# in scheme_card, passed to raise
ui-pdm-admin-views-patch = Patch
# in scheme_card, passed to child
ui-pdm-admin-views-each-release-types-its-revision-free = You type the revision of each release. Typed revisions do not have an order.
# in scheme_card, passed to field_row
ui-pdm-admin-views-before-each-production-revision = Before each production revision
# in scheme_card, passed to kind
ui-pdm-admin-views-as-a-p1-a-p2-before = Such as A-P1, A-P2 before A
# in scheme_card, passed to kind
ui-pdm-admin-views-as-b-p1-b-p2-before = Such as B-P1, B-P2 before B
# in scheme_card, passed to field_row
ui-pdm-admin-views-only-goes-up = Only increases
# in scheme_card, passed to Some
ui-pdm-admin-views-the-server-refuses-a-revision-lower = A new revision must be higher than the last. Typed revisions do not have an order.
# in scheme_card, passed to child
ui-pdm-admin-views-next = Next
# in kind_hint, passed to style
ui-pdm-admin-views-a-b-c = A, B, C
# in approval_page
ui-pdm-admin-views-assemblies = Assemblies
# in approval_page
ui-pdm-admin-views-drawings = Drawings
# in approval_page, passed to title
ui-pdm-admin-views-defaults-for-every-project = Defaults for every project.
# in approval_page, passed to child
ui-pdm-admin-views-draft-in-review-released-obsolete-a = Draft → In Review → Released → Obsolete. A release cannot be undone. If one is wrong, mark it Obsolete and release a new revision.
# in approval_page, passed to section
ui-pdm-admin-views-approval = Approval
# in approval_page, passed to section
ui-pdm-admin-views-per-level-for-everything-a-release = For each level. Applies to everything in a release.
# in approval_page, passed to section
ui-pdm-admin-views-revision-schemes = Revision schemes
# in approval_page, passed to section
ui-pdm-admin-views-per-kind-of-item-and-level = For each kind of item and each level.
# in project_page, passed to new
ui-pdm-admin-views-general = General
# in project_page, passed to child
ui-pdm-admin-views-project = Project
# in project_members, passed to header_cell
ui-pdm-admin-views-role-here = Project role
# in project_members, passed to child
ui-pdm-admin-views-an-organisation-admin-is-an-admin = An organisation admin is an admin of every project.
# in project_members, passed to btn
ui-pdm-admin-views-add-member = Add Member…
# in general, passed to line
ui-pdm-admin-views-items = Items
# in admin_dialog, passed to head
ui-pdm-admin-views-delete-title = Delete { $title }?
# in admin_dialog, passed to label
ui-pdm-admin-views-it-comes-off-the-organisations-list = This removes it from the organisation's list for everyone. Its revisions are kept, and every drawing keeps its copy.
# in admin_dialog, passed to buttons
ui-pdm-admin-views-delete = Delete
# in admin_dialog, passed to head
ui-pdm-admin-views-delete-name = Delete { $name }?
# in admin_dialog, passed to label
ui-pdm-admin-views-it-comes-off-the-organisations-list-2 = This removes it from the organisation's list for everyone. Its versions are kept, and every part keeps its copies.
# in admin_dialog, passed to label
ui-pdm-admin-views-it-comes-off-the-organisations-list-3 = This removes it from the organisation's list for everyone, and there is no other copy in the list. Every part keeps its own copy.
# in admin_dialog, passed to label: a material or finish
ui-pdm-admin-views-it-comes-off-the-organisations-list-4 = This removes it from the organisation's library for everyone. Parts that use it keep their copy.
# in admin_dialog, passed to head
ui-pdm-admin-views-invitation-ready = Invitation ready
# in admin_dialog, passed to label
ui-pdm-admin-views-send-this-link-to-name-it = Send this link to { $name }. It opens { -app }, where they can choose a password.
# in admin_dialog, passed to copied
ui-pdm-admin-views-copied = Copied
# in admin_dialog, passed to else
ui-pdm-admin-views-copy-link = Copy Link
# in admin_dialog, passed to line
ui-pdm-admin-views-expires = Expires
# in admin_dialog, passed to label
ui-pdm-admin-views-anyone-with-this-link-can-join = Anyone with this link can join as { $name }, so only send it to them. It is only shown once.
# in admin_dialog, passed to btn
ui-pdm-admin-views-done = Done
# in admin_dialog, passed to map_or_else
ui-pdm-admin-views-invite-2 = Invite
# in admin_dialog, passed to map_or_else
ui-pdm-admin-views-invite-to-name = Invite to { $name }
# in admin_dialog, passed to input
ui-pdm-admin-views-their-name = Name of the person
# in admin_dialog, passed to label
ui-pdm-admin-views-an-admin-works-in-every-project = An admin can work in every project and manage the organisation.
# in admin_dialog, passed to label
ui-pdm-admin-views-youll-get-a-link-to-send = You will get a link to send them. It works once and lasts 14 days.
# in admin_dialog
ui-pdm-admin-views-name-the-first-project = Name the First Project
# in admin_dialog, passed to else
ui-pdm-admin-views-new-project = New Project
# in admin_dialog: $kind is what is added, part, assembly or drawing
ui-pdm-admin-views-every-item-is-in-a-project = Every item belongs to a project. Name the first one, and the { $kind ->
    [assembly] assembly
    [drawing] drawing
   *[part] part
} will be added to it.
# in admin_dialog, passed to else
ui-pdm-admin-views-it-starts-with-the-organisations-settings = The project starts with the organisation's settings.
# in admin_dialog, passed to input
ui-pdm-admin-views-its-name = Name
# in admin_dialog, passed to buttons
ui-pdm-admin-views-make-project = Make Project
# in admin_dialog, passed to unwrap_or_else
ui-pdm-admin-views-pick-someone = Select someone
# in admin_dialog, passed to head
ui-pdm-admin-views-add-to-project = Add to { $project }
# in admin_dialog, passed to label
ui-pdm-admin-views-who = Who
# in admin_dialog, passed to buttons
ui-pdm-admin-views-add = Add

# A chip over the members page: how many people. $n: how many, a number.
ui-pdm-admin-views-n-people = { $n ->
    [one] { $n } person
   *[other] { $n } people
}
# A chip over the members page: how many devices. $n: how many, a number.
ui-pdm-admin-views-n-devices = { $n ->
    [one] { $n } device
   *[other] { $n } devices
}
# When a person was last heard from, in the people table: in the last three minutes
ui-pdm-admin-views-now = now
# The members page's title: how many people, up to twelve in words. $n: how many, a number.
ui-pdm-admin-views-n-people-in-words = { $n ->
    [0] No people
    [1] One person
    [2] Two people
    [3] Three people
    [4] Four people
    [5] Five people
    [6] Six people
    [7] Seven people
    [8] Eight people
    [9] Nine people
    [10] Ten people
    [11] Eleven people
    [12] Twelve people
   *[other] { $n } people
}
# in seen: when a member was last heard from, in the members' table ("2 days ago"). $when: the time as words
ui-pdm-admin-views-seen-when = { LOWER($when) }
# in duplicates: beside an item with a part number another item also has, where it released the number
ui-pdm-admin-views-released = Released
# in duplicates: the Server page's card heading
ui-pdm-admin-views-count-part-numbers-are-used-by = { $count ->
    [one] { $count } part number is used by more than one item
   *[other] { $count } part numbers are used by more than one item
}
# in duplicates: under the heading
ui-pdm-admin-views-give-each-item-its-own-part = Give each item its own part number. An item cannot be released while another item uses its number.
# in invite_uses: Invite…'s warning heading; $projects the projects not turned on whose items are used, listed
ui-pdm-admin-views-turn-on-projects-too = Turn on { $projects } too
# in invite_uses: under it, with no name typed yet; $users the projects turned on that use them, $count how many are not turned on
ui-pdm-admin-views-the-items-in-users-use-items-they = The items in { $users } use items in { $projects }. If you do not give access to { $count ->
    [one] that project
   *[other] those projects
}, those parts will be missing.
# in invite_uses: as above, with the person's name typed; $name
ui-pdm-admin-views-the-items-in-users-use-items-name = The items in { $users } use items in { $projects }. If you do not give { $name } access to { $count ->
    [one] that project
   *[other] those projects
}, those parts will be missing.
