### Text of crates/cad-engine/src/import.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in not_there, passed to refuse
engine-import-choose-a-file-first = Choose a file first
# in not_there, passed to refuse
engine-import-path-is-not-there-any-more = { $path } no longer exists
# in read_whole, passed to refuse. path is the file's name
engine-import-path-is-over-2-gb = { $path } is over 2 GB, the largest file that can be imported. Export it again with fewer bodies, or as several files.
# in card
engine-import-a-reference-is-gone = a reference no longer exists
# in card, passed to else
engine-import-references-are-gone = references no longer exist
# in card, passed to Card
engine-import-a-body-it-deletes-is-gone = a body it deletes no longer exists
# in card, passed to Card
engine-import-listed-are-gone = { $count ->
    [one] { $listed } no longer exists. No earlier feature makes it.
   *[other] { $listed } no longer exist. No earlier feature makes them.
}
# in card, passed to Card
engine-import-its-body-was-deleted = its body was deleted
# in card, passed to Card
engine-import-it-builds-on-b-which-by = This feature uses { $body }, which { $feature } deletes earlier in the tree.
# in card, passed to Card
engine-import-its-body-is-gone = its body no longer exists
# in card, passed to Card
engine-import-its-edges-were-on-key-gone = The edges it used were on { $key }, which is no longer in the updated file. Edit it and select them again.
# in card, passed to Card
engine-import-it-was-built-on-key-gone = This feature uses { $key }, which is no longer in the updated file. Edit it and select another.
# in card, passed to Card
engine-import-its-body-was-unticked = its body was unticked
# in card, passed to Card
engine-import-its-edges-were-on-key-unticked = The edges it used were on { $key }, which is now unticked in { $maker }.
# in card, passed to Card
engine-import-it-was-built-on-key-unticked = This feature uses { $key }, which is now unticked in { $maker }.
# in lost_sentence: $what is face, edge or vertex
engine-import-its-what-on-body-was-not = The { $what } it uses on { $body } was not found in the updated file ({ $reason }). Edit the feature and select the { $what } again.
# in lost_sentence, the feature a sketch: $what is face, edge or vertex
engine-import-its-what-on-body-was-not-sketch = The { $what } it uses on { $body } was not found in the updated file ({ $reason }). Edit the sketch and select the { $what } again.
# in lost_sentence: how many faces it lost, and on which bodies
engine-import-faces-on = { $n ->
    [one] { $n } face
   *[other] { $n } faces
} on { $bodies }
# in lost_sentence
engine-import-edges-on = { $n ->
    [one] { $n } edge
   *[other] { $n } edges
} on { $bodies }
# in lost_sentence
engine-import-vertices-on = { $n ->
    [one] { $n } vertex
   *[other] { $n } vertices
} on { $bodies }
# in lost_sentence: $listed is what was lost on which bodies
engine-import-count-of-its-references-were-not = { $count } references were not found in the updated file ({ $listed }). Edit the feature and select them again.
# in lost_sentence, the feature a sketch
engine-import-count-of-its-references-were-not-sketch = { $count } references were not found in the updated file ({ $listed }). Edit the sketch and select them again.
# in create, passed to refuse
engine-import-pick-the-file-to-import = Choose the file to import
# in update_from, passed to refuse
engine-import-that-is-not-an-import = That is not an Import
# in update_from, passed to refuse
engine-import-label-cannot-become-another-feature-make = { $label } cannot become another feature. Make a new one instead.
# in update_from_file, passed to refuse
engine-import-path-is-not-in-dir-any = { $path } is no longer in { $dir }
# in refind, passed to lose
engine-import-key-is-not-in-the-file = { $key } is no longer in the file
# in refind, passed to lose
engine-import-the-kind-could-not-be-measured = the { $kind } could not be measured
# in refind, passed to lose
engine-import-key-could-not-be-read = { $key } could not be read
