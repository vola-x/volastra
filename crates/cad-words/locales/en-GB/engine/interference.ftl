### Text of crates/cad-engine/src/interference.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in named, passed to refuse
engine-interference-name-is-not-here-to-compare = { $name } is not available to compare
# in slow, passed to String
engine-interference-not-compared-it-took-more-than = not compared, because it took longer than { $seconds } s
# in shared, passed to Err
engine-interference-not-compared-what-they-share-could = not compared, because they only just touch and the overlap could not be calculated
# in shared, passed to Err
engine-interference-not-compared-e = not compared: { $error }
# in interferences, passed to refuse
engine-interference-how-near-is-a-length = The clearance must be a length
# in mesh, passed to refuse
engine-interference-a-mesh-needs-a-deflection-over = The mesh tolerance must be more than 0
# in mesh, passed to refuse
engine-interference-what-they-share-could-not-be = The overlap could not be drawn: { $error }
