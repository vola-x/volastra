### Text of crates/cad-ui/src/pdm_tab.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in status
ui-pdm-tab-imbrex-not-connected = { -pdm } is not connected
# in status
ui-pdm-tab-imbrex-another-version = { -pdm } is a different version
# the status bar: the server is older than this app can work with
ui-pdm-tab-imbrex-update-required = { -pdm } update required
# in status
ui-pdm-tab-imbrex-offline = { -pdm } offline
# in status, passed to pill
ui-pdm-tab-count-imbrex-servers = { $count } { -pdm } servers
# in status, passed to pill
ui-pdm-tab-store-unreachable = Store unreachable
# in status
ui-pdm-tab-imbrex-signed-out = { -pdm } is signed out
# in recent_page, passed to list_page
ui-pdm-tab-recent = Recent
# in recent_page
ui-pdm-tab-no-projects-yet = No projects yet.
# in recent_page
ui-pdm-tab-you-are-in-no-project-yet = You are not in a project yet. Ask an admin to add you to one.
# in recent_page
ui-pdm-tab-nothing-opened-yet = Nothing opened yet.
# in recent_page, passed to btn
ui-pdm-tab-new-project = New Project…
# in locked_page
ui-pdm-tab-the-first-count-of-total = The first { $count } of { $total }
# in locked_page, passed to list_page
ui-pdm-tab-locked-by-me = Locked by me
# in locked_page, passed to list_page
ui-pdm-tab-nothing-locked = Nothing locked.
# in sidebar, passed to row
ui-pdm-tab-search = Search
# in sidebar, passed to row
ui-pdm-tab-waiting-for-my-review = Waiting for my review
# in sidebar, passed to row
ui-pdm-tab-release-queue = Release queue
# in sidebar, passed to child
ui-pdm-tab-loading = Loading…
# in sidebar
ui-pdm-tab-no-projects-yet-2 = No projects yet
# in sidebar, passed to heading
ui-pdm-tab-library = Library
# in sidebar, passed to heading
ui-pdm-tab-organisation = Organisation
# in sidebar, passed to child
ui-pdm-tab-organisation-settings = Organisation Settings…
# in mismatch_page, passed to fact
ui-pdm-tab-the-server = The server
# in mismatch_page, passed to server_said
ui-pdm-tab-server-imbrex-version-api-n = { $server } · { -pdm } { $version } · API { $n }
# in mismatch_page
ui-pdm-tab-this-volastra = This { -app }
# in mismatch_page, passed to fact
ui-pdm-tab-api-pdm-protocol = API { $pdm_protocol }
# in mismatch_page, passed to fact
ui-pdm-tab-on-this-computer = On this computer
# in mismatch_page, passed to fact
ui-pdm-tab-org-at-listen-api-protocol-how = { $org } at { $listen } · API { $protocol } · { $how }
# in mismatch_page, passed to btn
ui-pdm-tab-use-org-s-server-at-listen = Use { $org }'s Server at { $listen }
# in mismatch_page, passed to btn
ui-pdm-tab-show-progress = Show Progress
# in mismatch_page, passed to btn
ui-pdm-tab-update-server = Update Server
# in mismatch_page, passed to btn
ui-pdm-tab-check-again = Check Again
# in mismatch_page
ui-pdm-tab-imbrex-settings = { -pdm } Settings
# in mismatch_page
ui-pdm-tab-working-on-it = Working on it…
# in projects_heading, passed to heading
ui-pdm-tab-projects = Projects
# in offline_banner
ui-pdm-tab-quitting = Quitting…
# in offline_banner
ui-pdm-tab-quit-other-volastras = Quit Other { -apps }…
# in offline_banner, passed to btn
ui-pdm-tab-try-again = Try Again
# in quit_others_dialog
ui-pdm-tab-quit-other-volastras-2 = Quit Other { -apps }
# in quit_others_dialog
ui-pdm-tab-looking-for-what-holds-imbrexs-files = Looking for { -pdm }'s files on this computer…
# in quit_others_dialog, passed to else
ui-pdm-tab-quit-n-other-volastras = { $n ->
    [1] Quit the other { -app }?
   *[other] Quit { $n } other { -apps }?
}
# in quit_others_dialog
ui-pdm-tab-each-is-asked-to-quit-one = Each one is asked to quit. If it has unsaved changes, it asks whether to save them first. Older versions of { -app } quit straight away and lose unsaved changes.
# in quit_others_dialog
ui-pdm-tab-asking-them-to-quit = Asking them to quit…
# in quit_others_dialog
ui-pdm-tab-waiting-for-each-to-quit-one = Waiting for each one to quit. If one has unsaved changes, it asks in its window whether to save them. Answer it there.
# in quit_others_dialog, passed to else
ui-pdm-tab-o-other-volastras-are-still-open = { $o ->
    [1] The other { -app } is still open
   *[other] { $o } other { -apps } are still open
}
# in quit_others_dialog
ui-pdm-tab-each-is-probably-asking-in-its = Each one may be asking whether to save changes. Answer in its window, then choose Ask Again. Force Quit closes them now and loses unsaved changes, but you can recover the last autosave when { -app } opens again.
# in quit_others_dialog
ui-pdm-tab-not-volastra-left-alone = not { -app }, so it is left running
# in quit_others_dialog
ui-pdm-tab-nothing-unsaved-at-its-last-autosave = no unsaved changes at the last autosave
# in quit_others_dialog, passed to else
ui-pdm-tab-unsaved-join = unsaved: { $join }
# in quit_others_dialog, passed to btn
ui-pdm-tab-ask-them-to-quit = Ask Them to Quit
# in quit_others_dialog, passed to btn
ui-pdm-tab-force-quit = Force Quit
# in quit_others_dialog, passed to btn
ui-pdm-tab-ask-again = Ask Again
# in moved_on_dialog, passed to unwrap_or_else
ui-pdm-tab-it = This item
# in moved_on_dialog, passed to map_or_else
ui-pdm-tab-its-latest = its latest
# in moved_on_dialog, passed to map_or_else
ui-pdm-tab-another-of-your-computers = another of your computers
# in moved_on_dialog
ui-pdm-tab-latest-was-committed-on-on-your = { $latest } was committed on { $on }. Your work here is based on { $here }, so it cannot be added to { $as_str }. Continue from { $latest }, and your work here is saved as a separate file.
# in moved_on_dialog, passed to map_or
ui-pdm-tab-the-branch = the branch
# in moved_on_dialog, passed to child
ui-pdm-tab-title-moved-on-from-another-of = { $title } was updated from another of your computers
# in moved_on_dialog, passed to btn
ui-pdm-tab-carry-on-from-latest = Continue From { $latest }
# in store_banner, passed to child
ui-pdm-tab-the-store-is-not-reachable = The store could not be reached
# in store_banner, passed to child
ui-pdm-tab-only-versions-in-this-computers-cache = Only versions in this computer's cache can be opened. For the others, you can only see their details. Commit and Release work again when the store can be reached.
# in store_banner, passed to btn
ui-pdm-tab-store-settings = Store Settings…
# in filters, passed to dropdown
ui-pdm-tab-kind-kind = Kind: { $kind }
# in filters, passed to dropdown
ui-pdm-tab-state-st = State: { $st }
# in filters, passed to dropdown
ui-pdm-tab-locked-by-locked = Locked by: { $locked }
# in filters, passed to new
ui-pdm-tab-grid = Grid
# in filters, passed to new
ui-pdm-tab-list = List
# in table, passed to head
ui-pdm-tab-title = Title
# in table, passed to head
ui-pdm-tab-rev = Rev
# in table, passed to head: in Recent, the versions of each item opened, a pill each
ui-pdm-tab-versions-opened = Versions
# in table, passed to head
ui-pdm-tab-state = State
# in table, passed to head
ui-pdm-tab-lock = Lock
# in table, passed to head
ui-pdm-tab-changed = Changed
# in item_row, passed to child
ui-pdm-tab-not-on-this-computer = Not on this computer
# in branches_row, passed to child
ui-pdm-tab-branches = Branches
# in branches_row, passed to new
ui-pdm-tab-all = All
# in branches_row, passed to new
ui-pdm-tab-this-branch = This branch
# in select_hint, passed to child
ui-pdm-tab-select-a-version = Select a version
# in versions_column, passed to new
ui-pdm-tab-all-versions = All versions
# in versions_column, passed to new
ui-pdm-tab-revisions = Revisions
# in versions_column, passed to new
ui-pdm-tab-releases = Releases
# in versions_column, passed to child
ui-pdm-tab-others = Others
# in versions_column, passed to new
ui-pdm-tab-folded = Folded
# in versions_column, passed to new
ui-pdm-tab-dimmed = Dimmed
# in version_list, passed to else
ui-pdm-tab-not-loaded = Not loaded
# in version_list
ui-pdm-tab-a-new-branch = A new branch
# in version_list
ui-pdm-tab-nothing-yet = Nothing yet
# in version_list
ui-pdm-tab-name-s-work = { $name }'s work
# in version_list
ui-pdm-tab-your-work = Your work
# in version_list
ui-pdm-tab-started-from-v-number-nothing-committed = Started from v{ $number }, with nothing committed on it yet
# in version_list
ui-pdm-tab-nothing-committed-on-it-yet = Nothing committed on it yet
# in version_list, passed to Some. $clone: who locked it; $me: yes when it is the user, the message's choice
ui-pdm-tab-not-committed-locked-by-clone-since = Not committed. Locked by { $me ->
    [yes] you
   *[no] { $clone }
} since { $now }
# in version_list: a colleague's branch with nothing committed on it. What
# they have done is on their computer until they commit it, so opening it
# shows the version it started from. $name: who; $since: when; $n: its number
ui-pdm-tab-locked-by-name-since-nothing-committed-opens-v = Locked by { $name } since { $since }, with nothing committed yet. It opens as v{ $n }, the version it started from.
# in version_list, passed to Some
ui-pdm-tab-not-committed = Not committed
# in version_list, passed to branch_pill_saying
ui-pdm-tab-name-work-on-it-not-committed = { $name }, with uncommitted changes
# in version_list, passed to child
ui-pdm-tab-the-first-release = The first release
# in version_list
ui-pdm-tab-no-feature-changed = no features changed
# in version_list, passed to counts
ui-pdm-tab-vs-label-c0 = vs { $label }: { $c0 }
# in version_list, passed to counts
ui-pdm-tab-vs-label = vs { $label }
# in version_list, passed to child
ui-pdm-tab-not-built-on-label = · does not include { $label }
# in version_list, passed to child
ui-pdm-tab-from-v-number = from v{ $number }
# in version_list, passed to child
ui-pdm-tab-v-from-v-to = v{ $from } – v{ $to }
# in compared_label, passed to child
ui-pdm-tab-compared = Compared
# in open_mark, passed to child
ui-pdm-tab-open = Open
# in open_mark, passed to view
ui-pdm-tab-open-in-a-tab-here = Open in a new tab
# in version_heading, passed to map
ui-pdm-tab-approved-by-a = {" "}· approved by { $a }
# in work_heading, passed to lock
ui-pdm-tab-nothing-committed-yet = Nothing committed yet
# in work_heading, passed to committed
ui-pdm-tab-on-v-number = on v{ $number }
# in work_heading, passed to else
ui-pdm-tab-started-from-v-number = started from v{ $number }
# in work_heading. $clone: who locked it; $me: yes when it is the user, the message's choice
ui-pdm-tab-locked-by-clone-since-now = Locked by { $me ->
    [yes] you
   *[no] { $clone }
} since { $now }
# in work_actions, passed to open
ui-pdm-tab-opened = Opened
# in work_actions, passed to btn
ui-pdm-tab-open-v-number = Open v{ $number }
# in version_actions
ui-pdm-tab-compare-with-label = Compare with { $label }
# in version_actions
ui-pdm-tab-compare-with-v-number = Compare with v{ $number }
# in version_actions
ui-pdm-tab-compare = Compare…
# in version_actions, passed to rev
ui-pdm-tab-new-branch-from-label = New Branch From { $label }…
# in version_actions, passed to rev
ui-pdm-tab-new-branch-from-v-number = New Branch From v{ $number }…
# in version_actions, passed to btn
ui-pdm-tab-copy-as-new-item = Copy as New Item…
# in version_actions, passed to btn
ui-pdm-tab-make-label-obsolete = Make { $label } Obsolete…
# in version_properties, passed to prop
ui-pdm-tab-part-number = Part number
# in version_properties, passed to prop
ui-pdm-tab-mass = Mass
# in version_properties, passed to prop
ui-pdm-tab-units-computed = { $units } · computed
# in version_properties, passed to prop
ui-pdm-tab-created = Created
# in version_properties, passed to child
ui-pdm-tab-edit-them-in-the-part-while = To edit these, lock the part and edit them there.
# in where_used, passed to child
ui-pdm-tab-used-nowhere-yet = Not used yet
# in where_used
ui-pdm-tab-follows-main = follows main
# in where_used
ui-pdm-tab-follows-a-branch = follows a branch
# in where_used, passed to map
ui-pdm-tab-uses-label = uses { $label }
# in where_used, passed to map
ui-pdm-tab-uses-v-number = uses v{ $number }
# in version_details, passed to work
ui-pdm-tab-properties-v-number = Properties · v{ $number }
# in version_details, passed to work
ui-pdm-tab-properties = Properties
# in version_details, passed to card
ui-pdm-tab-where-used = Where Used
# in version_details, passed to child
ui-pdm-tab-where-used-n-used-contains-contains = Where used · { $n_used } · Contains · { $contains }
# in reviews_page, passed to new
ui-pdm-tab-waiting-count = Waiting · { $count }
# in reviews_page, passed to new
ui-pdm-tab-done-by-me = Done by me
# in reviews_page, passed to new
ui-pdm-tab-submitted-by-me = Submitted by me
# in reviews_page
ui-pdm-tab-a-release-asks-for-your-approval = A release needs your approval.
# in reviews_page
ui-pdm-tab-n-releases-ask-for-your-approval = { $n } releases need your approval.
# in reviews_page, passed to child
ui-pdm-tab-nothing-here = Nothing here.
# in release_name, passed to top
ui-pdm-tab-a-release = A release
# in level_word, passed to l
ui-pdm-tab-production = Production
# in level_word, passed to l
ui-pdm-tab-prototype = Prototype
# Under a document in the Imbrex tab. $count: its versions, $branches: its branches, numbers.
ui-pdm-tab-count-versions-on-branches = { $count ->
    [one] { $count } version
   *[other] { $count } versions
} on { $branches ->
    [one] { $branches } branch
   *[other] { $branches } branches
}
# in the versions' list: how many features a version added, changed and removed, side by side ("3 added, 1 changed"). $n: how many
ui-pdm-tab-n-added = { $n } added
# As n-added
ui-pdm-tab-n-changed = { $n } changed
# As n-added
ui-pdm-tab-n-removed = { $n } removed
