### Text of crates/cad-kernel/src/mock_delete_body.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

kernel-mock-delete-body-a-body-it-deletes-is-gone = a body it deletes no longer exists
# in create, passed to ok_or
kernel-mock-delete-body-the-document-has-no-part = the document has no part
# in update, passed to ok_or_else
kernel-mock-delete-body-feature-is-not-a-delete-body = { $feature } is not a Delete Body
# in resolve, passed to Err
kernel-mock-delete-body-gone-is-not-a-body-here = { $gone } no longer exists. Remove it from the list.
# in resolve, passed to Err
kernel-mock-delete-body-pick-the-bodies-to-delete = Select the bodies to delete
