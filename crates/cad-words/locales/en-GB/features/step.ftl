### Text of crates/cad-features/src/step.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
features-step-stopped = stopped
# in skipped_words, passed to push
features-step-count-curves = { $count ->
    [one] { $count } curve
   *[other] { $count } curves
}
# in skipped_words, passed to push
features-step-count-points = { $count ->
    [one] { $count } point
   *[other] { $count } points
}
# in read, passed to NotStep
features-step-file-name-could-not-be-read = { $file_name } could not be read as STEP
# in read, passed to not_step
features-step-the-file-is-empty = the file is empty
# in read, passed to Empty
features-step-file-name-has-no-solids-or = { $file_name } could not be imported. It does not contain any solids or surfaces.
# in read: a file with curves or points alone. $and: what it contains ("12 curves and 3 points")
features-step-file-name-contains-only = { $file_name } could not be imported. It contains only { $and }.
