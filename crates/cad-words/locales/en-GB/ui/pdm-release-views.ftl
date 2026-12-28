### Text of crates/cad-ui/src/pdm_release_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in review_card, passed to person
ui-pdm-release-views-name-approved = { $name } approved
# in review_card, passed to child
ui-pdm-release-views-approvals-of-approvers-needed-waiting = { $approvals } of { $approvers_needed }{ $waiting }
# in review_card, passed to waiting
ui-pdm-release-views-waiting-for-you = {" "}· waiting for you
# in review_card, passed to else
ui-pdm-release-views-waiting = {" "}· waiting
# in review_card, passed to child
ui-pdm-release-views-released = Released
# in review_card, passed to map
ui-pdm-release-views-by-name = {" "}by { $name }
# in review_card, passed to child
ui-pdm-release-views-releasing-baking-every-configuration = Releasing · Building every configuration
# in review_card, passed to not_released
ui-pdm-release-views-not-released-why = Not released: { $why }
# in review_card, passed to not_released
ui-pdm-release-views-not-released = Not released
# in review_card, passed to stays
ui-pdm-release-views-stays-revision = stays { $revision }
# in review_card, passed to person
ui-pdm-release-views-name-submitted-now = { $name } submitted { $now }
# in review_card, passed to btn
ui-pdm-release-views-open-review = Open Review
# in review_card, passed to btn
ui-pdm-release-views-compare-all-with-previous = Compare All with Previous
# in review_card, passed to child
ui-pdm-release-views-you-approve-these-exact-versions = You are approving these exact versions.
# in release_dialog, passed to new
ui-pdm-release-views-prototype = Prototype
# in release_dialog, passed to new
ui-pdm-release-views-production = Production
# in release_dialog, passed to child
ui-pdm-release-views-release = Release
# in release_dialog, passed to child
ui-pdm-release-views-level = Level
# in release_dialog, passed to child
ui-pdm-release-views-planning = Planning…
# in release_dialog, passed to input
ui-pdm-release-views-what-this-release-is-for = The purpose of this release
# in release_dialog, passed to approval
ui-pdm-release-views-a-level-word-release-in-project = A { $level_word } release in { $project } needs { $approvers ->
    [1] one approver
    [2] two approvers
    [3] three approvers
   *[other] { $approvers } approvers
}. You can follow it in Waiting for my review › Submitted by me.
# in release_dialog, passed to approval
ui-pdm-release-views-releases-in-project-need-no-approval = { $releases } in { $project } do not need approval. A release cannot be undone.
# in release_dialog, passed to Prototype
ui-pdm-release-views-prototypes = Prototypes
# in release_dialog, passed to else
ui-pdm-release-views-production-releases = Production releases
# in release_dialog: the button, several items released anew; $level is Prototype or Production
ui-pdm-release-views-release-count-items-to-level = { $count ->
    [1] Release to { $level }
   *[other] Release { $count } Items to { $level }
}
# in release_dialog, passed to submitting
ui-pdm-release-views-submitting = Submitting…
# in release_dialog, passed to Some
ui-pdm-release-views-esc = Esc
# in plan_table, passed to head
ui-pdm-release-views-item = Item
# in plan_table, passed to head
ui-pdm-release-views-version = Version
# in plan_table, passed to head
ui-pdm-release-views-now = Now
# in plan_table, passed to head
ui-pdm-release-views-becomes = Becomes
# in plan_table, passed to head
ui-pdm-release-views-outputs = Outputs
# in plan_row, passed to child
ui-pdm-release-views-needs-production = needs Production
# in plan_row, passed to unwrap_or_else
ui-pdm-release-views-type-it = type a revision
# in plan_row, passed to kind
ui-pdm-release-views-pdf-pictures = PDF · pictures
# in plan_row, passed to kind
ui-pdm-release-views-step-pictures = STEP · pictures
# in plan_row, passed to Some
ui-pdm-release-views-since-label-change-words = Since { $label }: { $change_words }
# in plan_row, passed to Some
ui-pdm-release-views-since-label-lines-words = Since { $label }: { $lines_words }
# in plan_row, passed to Some
ui-pdm-release-views-since-label-reading = Since { $label }: reading…
# in plan_row, passed to Some
ui-pdm-release-views-since-label-not-read = Changes since { $label } could not be read
# in based_on_note, passed to Production
ui-pdm-release-views-each-goes-on-main-as-its = Each one becomes the latest production revision of its item on main.
# in based_on_note, passed to unwrap_or_else
ui-pdm-release-views-an-earlier-version = an earlier version
# in based_on_note, passed to else
ui-pdm-release-views-prototype-releases-stay-on-their-branches = Prototype releases stay on their branches.
# in problems
ui-pdm-release-views-fixed-ready-to-submit = Fixed. Ready to submit.
# in problems, passed to blocking
ui-pdm-release-views-before-you-release = Before you release
# in problems, passed to blocking
ui-pdm-release-views-n-problems-to-fix-before-submitting = { $n ->
    [one] { $n } problem to fix before submitting
   *[other] { $n } problems to fix before submitting
}
# in problems, passed to btn
ui-pdm-release-views-undo = Undo
# in problems, passed to words
ui-pdm-release-views-title-is-only-released-as-a = { $title } is only released as a Prototype ({ $label })
# in problems, passed to words
ui-pdm-release-views-a-production-release-can-only-use = A Production release can only use Production parts, so { $title } also needs a Production revision.
# in problems, passed to btn
ui-pdm-release-views-release-revision-clone = Release Revision ‘{ $clone }’
# in problems, passed to btn
ui-pdm-release-views-use-another-part = Use Another Part…
# in problems, passed to words
ui-pdm-release-views-name-is-editing-title = { $name } is editing { $title }
# in problems, passed to words
ui-pdm-release-views-recent-edits-wont-be-used-in = Recent edits will not be included in this release.
# in problems, passed to btn
ui-pdm-release-views-ask-who-to-commit = Ask { $who } to Commit
# in problems, passed to words
ui-pdm-release-views-title-is-in-another-release-waiting = { $title } is in another release waiting for review
# in problems, passed to words
ui-pdm-release-views-it-can-be-in-no-other = This item cannot be in another release until that one is approved or rejected.
# in problems, passed to words
ui-pdm-release-views-two-versions-of-title-are-used = Two versions of { $title } are used
# in problems, passed to words
ui-pdm-release-views-pin-one-in-what-uses-it = Pin one version wherever it is used, commit, then release.
# in problems, passed to words
ui-pdm-release-views-title-needs-its-revision-typed = Type a revision for { $title }
# in problems, passed to words
ui-pdm-release-views-its-scheme-is-free-text = Revisions of this item are typed by hand.
# in problems, passed to btn
ui-pdm-release-views-show-in-table = Show in Table
# in problems, passed to words
ui-pdm-release-views-title-cannot-be-released = { $title } cannot be released
# in review_header
ui-pdm-release-views-n-of-approvers-needed-approved-else = { $n } of { $approvers_needed } approved{ $else }
# in review_header, passed to admins
ui-pdm-release-views-admins-only = {" "}· Admins only
# in review_header, passed to admins
ui-pdm-release-views-an-admin-must-approve-it = An admin must approve it.
# in review_header, passed to else
ui-pdm-release-views-an-approver-must-approve-it = An approver must approve it.
# in review_header, passed to btn
ui-pdm-release-views-reject = Reject…
# in review_header, passed to btn
ui-pdm-release-views-approve-all-count = Approve All { $count }
# in review_header, passed to state
ui-pdm-release-views-releasing = Releasing
# in review_header, passed to state
ui-pdm-release-views-rejected = Rejected
# in review_header, passed to child
ui-pdm-release-views-review-rel = Review · { $rel }
# in review_header, passed to child
ui-pdm-release-views-v-number-revision = v{ $number } → { $revision }
# in review_header, passed to child
ui-pdm-release-views-compared-with-label-v-n = compared with { $label } (v{ $n })
# in review_header, passed to child
ui-pdm-release-views-index-of-count = { $index } of { $count }
# in lines_words
ui-pdm-release-views-nothing-changed = nothing changed
# in change_words, passed to push
ui-pdm-release-views-variables-changed = variables changed
# in change_words, passed to push
ui-pdm-release-views-bodies-changed = bodies changed
# in feature_changes, passed to muted
ui-pdm-release-views-label-is-this-version-nothing-changed = { $label } is this version, so nothing has changed
# in feature_changes, passed to muted
ui-pdm-release-views-reading-what-changed = Reading what changed…
# in feature_changes, passed to muted
ui-pdm-release-views-not-read-e = Could not be read: { $e }
# in feature_changes, passed to muted
ui-pdm-release-views-its-script-lines-words = Script: { $lines_words }
# in feature_changes
ui-pdm-release-views-nothing-changed-2 = Nothing changed
# in feature_changes, passed to else
ui-pdm-release-views-no-feature-added-changed-removed-or = No features were added, changed, removed or moved
# in feature_changes: an assembly's
ui-pdm-release-views-no-component-or-mate-changed = No components or mates were added, changed or removed
# in feature_changes, passed to child
ui-pdm-release-views-features = Features
# in feature_changes: an assembly's
ui-pdm-release-views-components-and-mates = Components and mates
# in feature_changes, passed to btn
ui-pdm-release-views-compare-in-detail = Compare in Detail
# in compare_pane
ui-pdm-release-views-title = Title
# in compare_pane
ui-pdm-release-views-part-number = Part number
# in compare_pane
ui-pdm-release-views-mass = Mass
# in compare_pane, passed to n
ui-pdm-release-views-n-items = { $n ->
    [one] { $n } item
   *[other] { $n } items
}
# in compare_pane
ui-pdm-release-views-uses = Uses
# in compare_pane
ui-pdm-release-views-bl-v-bn = { $bl } · v{ $bn }
# in compare_pane, passed to else
ui-pdm-release-views-before-none = First revision
# in compare_pane, passed to child
ui-pdm-release-views-revision-v-number = { $revision } · v{ $number }
# in compare_pane, passed to child
ui-pdm-release-views-compared-with-bl = Compared with { $bl }
# in compare_pane, passed to unwrap_or
ui-pdm-release-views-their = The author
# in compare_pane, passed to child
ui-pdm-release-views-who-s-message = { $who }'s message
# in reject_dialog, passed to child
ui-pdm-release-views-reject-rel = Reject { $rel }
# in reject_dialog, passed to child
ui-pdm-release-views-count-back-to-draft-name-is = { $count } back to Draft. { $name } will be notified, with your comment.
# in reject_dialog, passed to input
ui-pdm-release-views-why-it-is-rejected = Why it is rejected
# in reject_dialog, passed to btn
ui-pdm-release-views-reject-2 = Reject
# in obsolete_dialog, passed to unwrap_or_else
ui-pdm-release-views-the-item = The item
# in obsolete_dialog, passed to child
ui-pdm-release-views-make-title-revision-obsolete = Make { $title } { $revision } obsolete?
# in obsolete_dialog, passed to child
ui-pdm-release-views-this-cannot-be-undone-revision-stays = This cannot be undone. { $revision } stays in the history, crossed out, and anyone who uses it can see why.
# in obsolete_dialog, passed to input
ui-pdm-release-views-why-it-is-obsolete = Why it is obsolete
# in obsolete_dialog, passed to btn
ui-pdm-release-views-make-obsolete = Make Obsolete
# in review_card, passed to child
ui-pdm-release-views-rejected-to-string = Rejected{ $to_string }
# in plan_row, passed to child
ui-pdm-release-views-stays = stays
# in based_on_note, passed to push_str
ui-pdm-release-views-title-b-is-v-number-label = {" "}{ $title } { $b } is v{ $number }; { $label } was released from { $from }.
# Over a release's items: how many go with it. $n: how many, a number.
ui-pdm-release-views-n-items-go = { $n ->
    [1] The item returns
    [2] Both items return
    [3] All three items return
    [4] All four items return
    [5] All five items return
    [6] All six items return
    [7] All seven items return
    [8] All eight items return
    [9] All nine items return
    [10] All ten items return
   *[other] All { $n } items return
}
# in change_words: how many features a change added, changed, removed and moved, side by side ("3 added · 1 moved"). $n: how many; $change: added, changed, removed or moved, the message's choice
ui-pdm-release-views-n-features-change = { $n } { $change ->
    [added] added
    [changed] changed
    [removed] removed
   *[moved] moved
}
# in release_dialog: a part's release's title; $top_title is the part's
ui-pdm-release-views-release-top-title = Release { $top_title }
# in release_dialog: a drawing's release's title
ui-pdm-release-views-release-top-title-and-its-models = Release { $top_title } and its models
# in release_dialog: an assembly's release's title
ui-pdm-release-views-release-top-title-and-its-components = Release { $top_title } and its components
# in release_dialog: the message's heading, over the tree
ui-pdm-release-views-release-message = Release message
# in release_dialog: a switch
ui-pdm-release-views-hide-unchanged = Hide unchanged
# in release_dialog: the button, where the release needs approval; $count is how many items are released anew
ui-pdm-release-views-send-count-for-review = Send { $count } for Review
# in release_dialog: the button, one item released anew; $level is Prototype or Production
ui-pdm-release-views-release-to-level = Release to { $level }
# in plan_row: a row listed above already, where it is used again
ui-pdm-release-views-as-above = As above
# in plan_row: the Outputs column of an item released already and staying as it is
ui-pdm-release-views-kept = kept
# in plan_row: the warning mark's tooltip
ui-pdm-release-views-a-problem-to-fix-see-below = There is a problem to fix. See below.
# in plan_row: the note mark's tooltip
ui-pdm-release-views-has-a-note-of-its-own = Has its own note
# in release_group: no row selected
ui-pdm-release-views-select-an-item-to-add-a = Select an item to add a note to it.
# in release_group: the heading over the versions that go into the revision; $b is its label
ui-pdm-release-views-what-goes-into-rev-b = Included in Rev { $b }
# in release_group: as above, its label not typed yet
ui-pdm-release-views-what-goes-into-its-revision = Included in the revision
# in release_group: a version and its message; $n is its number
ui-pdm-release-views-vn-message = v{ $n } · { $message }
# in release_group: after the versions listed
ui-pdm-release-views-and-the-versions-before-them = and the versions before them
# in release_group: a row's note's heading
ui-pdm-release-views-release-message-optional = Release message (optional)
# in release_group: the note field, empty; $title is the item's
ui-pdm-release-views-anything-that-applies-to-title = Notes that only apply to { $title }
# in compare_pane: the heading over a line's own message; $who is the first name of who submitted it
ui-pdm-release-views-who-s-message-for-title = { $who }'s message for { $title }
