### Text of crates/cad-kernel/src/mock_import.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in read, passed to verbatim
kernel-mock-import-name-is-not-there-any-more = { $name } no longer exists
# in read, passed to verbatim
kernel-mock-import-name-could-not-be-read-as = { $name } could not be read as STEP
# in part_bodies, passed to verbatim
kernel-mock-import-name-is-an-assembly-import-takes = { $name } is an assembly. Only a part can be imported.
# in part_bodies, passed to verbatim
kernel-mock-import-name-holds-no-bodies-there-is = { $name } could not be imported. It does not contain any bodies.
# in create, passed to verbatim
kernel-mock-import-the-document-has-no-part = the document has no part
# in update, passed to verbatim
kernel-mock-import-solid-features-need-a-real-engine = Solid features need the modelling engine. The test engine cannot build solids.
# in update, passed to verbatim
kernel-mock-import-an-import-cannot-become-another-feature = An Import cannot become another feature
# in update_from_file, passed to verbatim
kernel-mock-import-name-is-not-in-dir-any = { $name } is no longer in { $dir }
