### Text of crates/cad-engine/src/merge.rs and the files under it: why a branch
### of a part or an assembly cannot be merged. Shown in the merge view, or where the merge was started.

# in set and read: a drawing or an algorithmic part
engine-merge-only-a-part-can-be-merged = Only parts and assemblies can be merged
# on a mate's row (assembly/merged.rs): it holds in each branch and cannot be met in the merge
engine-merge-it-conflicts-with-other-mates = This mate conflicts with others
# in open: the part or the other branch is in Freeform
engine-merge-a-freeform-part-cannot-be-merged = A Freeform part cannot be merged
# in align and values: $why is a reader's own words, for a report
engine-merge-the-branch-could-not-be-read = The branch could not be read: { $why }
