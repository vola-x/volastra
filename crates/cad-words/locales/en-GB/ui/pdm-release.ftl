### Text of crates/cad-ui/src/pdm_release.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in pdm_open_release
ui-pdm-release-not-in-imbrex-yet-add-to = This is not in { -pdm } yet. Use Add to { -pdm } first, then release it.
# in pdm_open_release, passed to Err
ui-pdm-release-commit-your-changes-first-a-release = Commit your changes first. Only committed versions can be released.
# in pdm_open_release, passed to ok_or
ui-pdm-release-that-item-is-not-known-yet = That item is still loading
# in pdm_release_dialog, passed to Err
ui-pdm-release-pdm-dialog-no-other-in-release = pdm.dialog: Release does not have { $other }
# in pdm_submit, passed to Err
ui-pdm-release-nothing-to-release = There is nothing to release
# in pdm_submit
ui-pdm-release-the-plan-is-not-ready-yet = The list of items is still loading
# in pdm_submit
ui-pdm-release-away-releases-wait = { $away }. Releases are not available until it is back.
# in pdm_released
ui-pdm-release-their-branches-are-unlocked-lock-one = { $n ->
    [1] {" "}Its branch is unlocked. Lock it to continue working.
   *[other] {" "}Their branches are unlocked. Lock one to continue working.
}
# in pdm_released, passed to notice
ui-pdm-release-released-name = Released { $name }
# in pdm_released, passed to Some
ui-pdm-release-its-outputs-are-made-on-this = The files for this release are being created on this computer.{ $unlocked }
# in pdm_released, passed to notice
ui-pdm-release-name-waits-for-review = { $name } waits for review
# in pdm_released, passed to Some
ui-pdm-release-its-approvers-needed-approvers-are-told = The { $approvers_needed } approvers have been notified. You can follow the review in Waiting for my review › Submitted by me.{ $unlocked }
# in pdm_released, passed to notice
ui-pdm-release-releasing-name = Releasing { $name }
# in pdm_released, passed to Some
ui-pdm-release-the-geometry-of-each-configuration-and = The geometry of every configuration and set of arguments is built on this computer first. Nothing is released until all of it has been built. You can follow the progress in the release queue.{ $unlocked }
# in pdm_open_review, passed to ok_or
ui-pdm-release-nothing-waits-for-your-review = There are no releases waiting for your review
# in pdm_review_label, passed to Some
ui-pdm-release-review-title-revision = Review · { $title } { $revision }
# in pdm_review_step, passed to ok_or
ui-pdm-release-no-review-is-open = No review is open
# in pdm_approve, passed to ok_or
ui-pdm-release-which-release = No release was given
# in pdm_approve
ui-pdm-release-approved-name-is-released = Approved. { $name } has been released.
# in pdm_approve, passed to state
ui-pdm-release-approved-name-is-released-once-its = Approved. { $name } will be released when all its configurations have been built.
# in pdm_approve, passed to state
ui-pdm-release-approved-name-waits-for-u32-more = Approved. { $name } needs approval from { $u32 } more.
# in pdm_reject, passed to Err
ui-pdm-release-say-why-whoever-submitted-it-reads = Give a reason. The person who submitted this will see it.
# in pdm_reject, passed to notice
ui-pdm-release-rejected-rel = Rejected { $rel }
# in pdm_reject, passed to Some
ui-pdm-release-name-is-told-with-your-comment = { $name } will be notified, with your comment. The items go back to Draft.
# in pdm_obsolete, passed to ok_or
ui-pdm-release-which-item = No item was given
# in pdm_obsolete, passed to ok_or
ui-pdm-release-which-revision = No revision was given
# in pdm_obsolete, passed to notice
ui-pdm-release-label-is-obsolete = { $label } is obsolete
# in pdm_obsolete, passed to Some
ui-pdm-release-the-next-revision-supersedes-it = The next revision replaces it.
# in pdm_release_command, passed to Err
ui-pdm-release-nothing-to-release-it-with = There is no other release to add this to
# in pdm_release_command, passed to Err
ui-pdm-release-replace-it-in-the-assembly-commit = Replace it in the assembly and commit that, then release. A release includes whatever the assembly uses.
# in problem_words, passed to p
ui-pdm-release-name-is-editing-it = { $name } is editing it
# in problem_words, passed to p
ui-pdm-release-only-released-as-a-prototype-label = only released as a Prototype ({ $label })
# in problem_words, passed to p
ui-pdm-release-in-another-release-waiting-for-review = in another release waiting for review
# in problem_words, passed to p
ui-pdm-release-two-versions-of-it-are-used = two versions of it are used
# in problem_words, passed to p
ui-pdm-release-its-revision-is-typed = its revision must be typed
# in problem_words
ui-pdm-release-n-required-are-not-set = { $n ->
    [one] { $n } required value is not set
   *[other] { $n } required values are not set
}
# in problem_words
ui-pdm-release-n-part-are-given-to-bodies = { $n ->
    [one] { $n } part number is used by bodies with different shapes
   *[other] { $n } part numbers are used by bodies with different shapes
}
# in problem_words, passed to p
ui-pdm-release-its-script-must-be-fixed = its script must be fixed
# in script_words, passed to String
ui-pdm-release-trim-end-matches-fix-the-script = { $trim_end_matches }. Fix the script, commit, and release that version.
# in some_names
ui-pdm-release-join-and-more-more = { $join } and { $more } more
# in some_names
ui-pdm-release-join-and-last = { $join } and { $last }
# in clash_words
ui-pdm-release-given-to-one-within-whose-shape = Used by { $one }{ $within }, which has a different shape in each. Give each configuration its own part number.
# in clash_words
ui-pdm-release-given-to-bodies-within-which-are = Used by { $bodies }{ $within }, which have different shapes. Give each its own part number.
# in unset_words
ui-pdm-release-not-set = Not set
# in unset_words, passed to String
ui-pdm-release-not-set-in-count-of-u32 = Not set in { $count } of { $u32 } configurations: { $names }
# in release_offer
ui-pdm-release-release-to-production = Release to Production…
# in release_offer
ui-pdm-release-release = Release…
# in clash_words, passed to else
ui-pdm-release-in-configurations = {" "}in { $configurations }
# in pdm_submit: a release refused, the part and why. $count: how many reasons; $part: the part's title; $reasons: the reasons, each in lower case, joined by app's REASON_SEPARATOR
ui-pdm-release-part-cannot-be-released = { $part } cannot be released. { $count ->
    [one] Reason
   *[other] Reasons
}: { $reasons }
# in numbers_refusal: why a release cannot be asked for, and what to do; $why: the reason; $fix: whose part numbers to give, bodies or configurations
ui-pdm-release-why-fix-commit-then-release = { $why }. { $fix ->
    [bodies] Give each its own part number
   *[configurations] Give each configuration its own part number
}, commit, then release.
# in held_said: part numbers another item has; $first is the first number, $more how many more
ui-pdm-release-part-number-already-exists-within = { $more ->
    [0] Part number '{ $first }' already exists within { -pdm }. It must be unique.
   *[other] Part numbers '{ $first }' and { $more } more already exist within { -pdm }. They must be unique.
}
# in problem_words and the part's own refusal: configurations that share a part number; $names: few_names_text
ui-pdm-release-names-share-the-part-number = { $names } have the same part number, { $number }
# in problem_words: as above, several numbers
ui-pdm-release-count-part-numbers-are-shared-by = { $count } part numbers are used by more than one configuration
# in shared_words: a release card's line under a shared number; $names: few_names_text
ui-pdm-release-names-share-it-give-each = { $names } have the same number. Give each configuration its own part number, commit, and release that version.
# in holder_said and item_configuration: an item's configuration (or body), as a sentence names it; both are names
ui-pdm-release-item-configuration = { $item } › { $configuration }
# in numbers_needed_said: what has no part number; $first is the first named, $second the second, $more how many after the first
ui-pdm-release-first-needs-a-part-number = { $more ->
    [0] { $first } needs a part number. Each must be unique within { -pdm }.
    [1] { $first } and { $second } need a part number. Each must be unique within { -pdm }.
   *[other] { $first } and { $more } more need a part number. Each must be unique within { -pdm }.
}
# in base_numbers_needed_said: an algorithmic part whose script gives no base number; base_number is the script's own word; $first is the first named, $more how many after it
ui-pdm-release-first-needs-a-base-number = { $more ->
    [0] { $first } needs a base number. Add a base_number line to its script.
   *[other] { $first } and { $more } more need a base number. Add a base_number line to each script.
}
# in configurations_share_said: an item's configurations that share a part number; $names: few_names_text
ui-pdm-release-give-each-configuration-of-item = Give each configuration of { $item } its own part number. { $names } all have '{ $number }'.
# in bodies_share_said: an item's bodies of different shapes given one part number; $why says which
ui-pdm-release-give-each-body-of-item = Give each body of { $item } its own part number. { $why }
# in pdm_release_dialog: the dialog's pick from a script with no item named
ui-pdm-release-pdm-dialog-pick-needs-an = pdm.dialog: pick needs an item
# in pdm_release_dialog: an item kept as it is, selected for a message of its own
ui-pdm-release-it-stays-as-it-is = This item is not being released, so it cannot have a message
