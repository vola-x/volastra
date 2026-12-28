### Text of crates/cad-ui/src/pdm_merge_leave.rs: the question asked before a merge is left with
### sides already selected.

# the question's title: Cancel or Esc in the merge
ui-pdm-merge-leave-cancel-the-merge = Cancel the merge?
# its title as the part's tab is closed, $name the part
ui-pdm-merge-leave-cancel-the-merge-and-close = Cancel the merge and close { $name }?
# its title as the app quits
ui-pdm-merge-leave-cancel-the-merge-and-quit = Cancel the merge and quit?
# under the title, $count: how many conflicts the user has selected a side for
ui-pdm-merge-leave-what-you-selected-will-be-lost = { $count ->
    [one] The side you selected for 1 conflict will be lost
   *[other] The sides you selected for { $count } conflicts will be lost
}
# its buttons: stays in the merge; the other three leave it, one for each title
ui-pdm-merge-leave-keep-merging = Keep Merging
ui-pdm-merge-leave-cancel-merge = Cancel Merge
ui-pdm-merge-leave-cancel-merge-and-close = Cancel Merge and Close
ui-pdm-merge-leave-cancel-merge-and-quit = Cancel Merge and Quit
# in the Commit dialog under what changed, in the warning's colour, where a merge was finished with
# conflicts left. $from: the branch that was merged
ui-pdm-merge-leave-count-conflicts-leave-out =
    { $count ->
        [one] 1 conflict is not resolved. Its change in { $from } will not be included.
       *[other] { $count } conflicts are not resolved. Their changes in { $from } will not be included.
    }
