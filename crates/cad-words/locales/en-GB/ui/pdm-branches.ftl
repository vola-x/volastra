### Text of crates/cad-ui/src/pdm_branches.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in pdm_delete_branch, passed to ok_or
ui-pdm-branches-loading = Loading…
# in pdm_delete_branch, passed to ok_or
ui-pdm-branches-that-branch-is-gone = That branch no longer exists
# in pdm_delete_branch, passed to say_status
ui-pdm-branches-deleting-name = Deleting { $name }…
# in pdm_delete_branch, passed to pdm_action_failed
ui-pdm-branches-the-branch-was-not-deleted = The branch was not deleted
# in pdm_branch_arg, passed to ok_or
ui-pdm-branches-which-item = No item was given
# in pdm_branch_arg, passed to ok_or_else
ui-pdm-branches-it-has-no-branch-s = This item does not have a branch called { $s }
# in pdm_branch_arg
ui-pdm-branches-it-is-not-in-imbrex-it = This item is not in { -pdm }, so it does not have branches
# in pdm_current_branch, passed to ok_or
ui-pdm-branches-pick-a-version = Select a version
# in pdm_branch_deleted, passed to versions
ui-pdm-branches-its-n-versions-went-with-it = { $n ->
    [1] The version on that branch was also deleted.
   *[other] The { $n } versions on that branch were also deleted.
}
# in pdm_branch_deleted, passed to notice
ui-pdm-branches-deleted-name = Deleted { $name }
# in pdm_branch_deleted, passed to push_str
ui-pdm-branches-v-n-where-it-began-is = v{ $n }, the version it started from, is open read-only.
