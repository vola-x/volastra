### Text of crates/cad-ui/src/app_delete_body.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in listed_body
ui-app-delete-body-label-n-bodies = { $n ->
    [one] { $label } ({ $n } body)
   *[other] { $label } ({ $n } bodies)
}
# in what, passed to labels
ui-app-delete-body-a-and-b = { $a } and { $b }
# in what, passed to labels
ui-app-delete-body-count-bodies = { $count } bodies
# in delete_body, passed to ok_or
ui-app-delete-body-open-a-part-first = Open a part first
# in delete_body, passed to ok_or
ui-app-delete-body-this-document-has-no-part = This document does not contain a part
# in delete_body, passed to Err
ui-app-delete-body-there-are-no-bodies-to-delete = There are no bodies to delete
# in delete_body, passed to ok_or_else
ui-app-delete-body-there-is-no-body-n = Body { $n } does not exist
# in delete_body, passed to unwrap_or_else
ui-app-delete-body-undo = Undo
# in delete_body, passed to named
ui-app-delete-body-deleting-labels = Deleting { $labels }
# in delete_body, passed to transaction_begin
ui-app-delete-body-delete-body = Delete Body
# in delete_body_hint, passed to unwrap_or_else
ui-app-delete-body-delete = Delete
# in delete_body_hint
ui-app-delete-body-label-selected-key-removes-it-with = { $label } selected · { $key } removes it with a Delete Body feature
# in delete_body_hint
ui-app-delete-body-2-bodies-selected-key-removes-both = 2 bodies selected · { $key } removes both with one Delete Body feature
# in delete_body_hint
ui-app-delete-body-count-bodies-selected-key-removes-them = { $count } bodies selected · { $key } removes them with one Delete Body feature
# in added, passed to else
ui-app-delete-body-puts-the-bodies-back = { $n ->
    [1] puts the body back
   *[other] puts the bodies back
}
# in added, passed to before
ui-app-delete-body-label-added-after-label2-undo-back = { $label } added after { $label2 } · { $undo } { $back }
# in added, passed to before
ui-app-delete-body-label-added-undo-back = { $label } added · { $undo } { $back }
