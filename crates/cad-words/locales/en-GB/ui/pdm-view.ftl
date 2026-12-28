### Text of crates/cad-ui/src/pdm_view.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in word, passed to self
ui-pdm-view-draft = Draft
# in word, passed to self
ui-pdm-view-in-review = In Review
# in word, passed to self
ui-pdm-view-prototype = Prototype
# in word, passed to self
ui-pdm-view-production = Production
# in word, passed to self
ui-pdm-view-obsolete = Obsolete
# in kind_word, passed to kind
ui-pdm-view-any = Any
# in kind_word, passed to kind
ui-pdm-view-parts = Parts
# in kind_word, passed to kind
ui-pdm-view-assemblies = Assemblies
# in kind_word, passed to kind
ui-pdm-view-drawings = Drawings
# in locked_word
ui-pdm-view-me = Me
# in locked_word
ui-pdm-view-someone-else = Someone else
# in locked_word
ui-pdm-view-anyone = Anyone
# in said, passed to push
ui-pdm-view-kind-kind-word = Kind: { $kind_word }
# in said, passed to push
ui-pdm-view-state-state-word = State: { $state_word }
# in said, passed to push
ui-pdm-view-locked-by-locked-word = Locked by: { $locked_word }
# in pdm_view_command, passed to Err
ui-pdm-view-which-item = No item was given
# in pdm_ui, passed to Err
ui-pdm-view-pdm-ui-no-other = pdm.ui: there is no { $other }
# in pdm_open_reference, passed to Err
ui-pdm-view-which-component = No component was given
# in pdm_menu, passed to item
ui-pdm-view-all-projects = All Projects
# in pdm_menu, passed to map_or
ui-pdm-view-branch = Branch
# the first row of a branch's right-click menu, its name after
ui-pdm-view-open-name = Open { $name }
# in pdm_menu, passed to new
ui-pdm-view-delete-name = Delete { $name }…
# in pdm_menu, passed to new
ui-pdm-view-clear-filters = Clear Filters
# in pdm_menu
ui-pdm-view-viewer = Viewer
# in pdm_menu
ui-pdm-view-editor = Editor
# in pdm_menu
ui-pdm-view-approver = Approver
# in pdm_menu
ui-pdm-view-admin = Admin
# in pdm_menu, passed to unwrap_or_else
ui-pdm-view-the-project = the project
# in pdm_menu, passed to item
ui-pdm-view-remove-from-name = Remove from { $name }
# in pdm_menu
ui-pdm-view-approvers = Approvers
# in pdm_menu
ui-pdm-view-admins-only = Admins only
# in pdm_menu
ui-pdm-view-major = Major
# in pdm_menu
ui-pdm-view-minor = Minor
# in pdm_menu
ui-pdm-view-patch = Patch
# in pdm_menu, passed to unwrap_or_else
ui-pdm-view-its-branch = its branch
# in pdm_menu
ui-pdm-view-your-work-on-branch-words = Your work on { $branch } · { $words }
# in pdm_menu
ui-pdm-view-version-following = { $version } (following)
# in pdm_menu
ui-pdm-view-version-pinned = { $version } (pinned)
# in pdm_menu, passed to item
ui-pdm-view-version-newer-release = { $version } (newer release)
# in pdm_menu, passed to item
ui-pdm-view-follow-main-label-now = Follow main · { $label } now
# in pdm_menu, passed to item
ui-pdm-view-pin-to-version = Pin to { $version }
# in pdm_menu, passed to item
ui-pdm-view-follow-a-branch = Follow a Branch…
# in pdm_menu, passed to item
ui-pdm-view-pin-to-a-version = Pin to a Version…
# in pdm_menu
ui-pdm-view-your-work-words = {" "}· your work, { $words }
# in pdm_menu, passed to map
ui-pdm-view-v-number = {" "}· v{ $number }
# in pdm_menu, passed to item
ui-pdm-view-rev-v-number-msg = { $rev }v{ $number }  { $msg }
# in pdm_edit, passed to Err
ui-pdm-view-which-field = No field was given
