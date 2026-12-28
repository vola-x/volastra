### Text of crates/cad-model/src/history.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in take, passed to custom
model-history-value-k-of-the-history-is = value { $k } of the history is missing
# an error's message
model-history-finish-what-you-are-doing-first = Finish what you are doing first
# an error's message
model-history-nothing-is-open = no change is in progress
# an error's message
model-history-there-is-no-such-object = that object does not exist
# an error's message
model-history-value-is-taken-by-another-object = { $value } already exists
# an error's message
model-history-the-journal-does-not-follow-this = the recovery log does not match this document: { $value }
# in replay, passed to ReplayError
model-history-a-step-is-open = a change is in progress
# in replay_one, passed to ReplayError
model-history-an-undo-with-nothing-to-undo = an undo with nothing to undo
# in replay_one, passed to ReplayError
model-history-a-redo-with-nothing-to-redo = a redo with nothing to redo
# in add_keyed, passed to Refused
model-history-id-is-not-an-id-an = { $id } is not an id an object may have
# in add_keyed, passed to Refused
model-history-object-id-is-there-already = object { $id } is there already
# in restore_object, passed to Refused
model-history-object-id-was-never-in-this = object { $id } was never in this document
