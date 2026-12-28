### Text of crates/cad-features/src/placed.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in face_frame
features-placed-that-face-is-not-flat-pick = That face is not flat. Select a flat face or a plane.
# in face_frame, passed to else
features-placed-that-face-cannot-take-a-sketch = A sketch cannot be placed on that face: { $e }
# in face_plane, passed to pick
features-placed-the-face-it-is-on = The face it is on
# in face_plane, passed to unwrap_or_else
features-placed-the-face-it-is-on-is = The face it is on no longer exists
# in face_plane, passed to Err
features-placed-the-face-it-is-on-was = The face it is on was split into faces that are not in one plane
# in link_geometry, passed to pick
features-placed-it = The geometry it references
# in problem
features-placed-the-plane-this-sketch-is-on = This sketch's plane failed or no longer exists. The sketch stays where it was, but no longer follows the plane.
# in problem
features-placed-the-face-this-sketch-is-on = The face this sketch is on no longer exists – the sketch stays where it was and will not follow the model.
# in problem, passed to new
features-placed-missing-geometry = missing geometry
# in build, passed to Some
features-placed-the-plane-it-is-on-did = The plane it is on failed or no longer exists
# in build, passed to Err
features-placed-the-body-it-is-on-is = The body it is on comes later in the tree
# in problem: what a sketch's links lost, by how they were lost and how many
features-placed-links-lost = { $how ->
    [turned] { $n ->
        [one] Part of the model this sketch is linked to no longer projects into it as it did, seen from its plane now
       *[other] { $n } parts of the model this sketch is linked to no longer project into it as they did, seen from its plane now
    }
    [cross] { $n ->
        [one] Part of the model this sketch is linked to no longer crosses the sketch's plane
       *[other] { $n } parts of the model this sketch is linked to no longer cross the sketch's plane
    }
    [gone] { $n ->
        [one] Part of the model this sketch is linked to no longer exists
       *[other] { $n } parts of the model this sketch is linked to no longer exist
    }
    [mixed] { $n } parts of the model this sketch is linked to no longer exist, cross its plane or project into it as they did
   *[some] { $n } parts of the model this sketch is linked to no longer exist or no longer cross its plane
} – those links are now broken and will not update.
