### Text of crates/cad-model/src/document.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in check, passed to Err
model-document-the-timeline-names-id-which-is = the timeline contains { $id }, which does not exist
# in check, passed to Err
model-document-id-is-twice-in-the-timeline = { $id } is twice in the timeline
# in check, passed to Err
model-document-the-bar-is-under-t-which = the bar is under { $t }, which is not in the timeline
# in check, passed to Err
model-document-id-sits-in-slot-slot = { $id } is in slot { $slot }
# in check, passed to Err
model-document-id-is-not-below-the-next = { $id } is not below the next id { $next }
# in check, passed to Err
model-document-other-and-id-are-both-name = { $other } and { $id } are both { $name }
# in check, passed to Err
model-document-count-objects-counted-count2 = { $count } objects, counted { $count2 }
# in check, passed to Err
model-document-the-names-index-is-not-the = the names' index is not the objects' names
# in check, passed to Err
model-document-id-s-in-list-is-have = { $id }'s in-list is { $have }, its users are { $want }
# in check, passed to Err
model-document-id-is-linked-beyond-the-arena = { $id } is linked, beyond the arena
# in deserialize, passed to custom
model-document-its-next-id-next-is-not = its next id { $next } is not one { -app } gives
# in deserialize, passed to custom
model-document-object-id-is-not-an-id = object { $id } is not an id { -app } gives
# in deserialize, passed to custom
model-document-object-id-is-filed-under-id2 = object { $id } is filed under { $id2 }
# in deserialize, passed to custom
model-document-two-objects-are-named-name = two objects are named { $name }
