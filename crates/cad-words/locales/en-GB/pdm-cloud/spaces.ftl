### Text of crates/pdm-cloud/src/spaces.rs. Each message's comment names the
### function it is in and where it shows.

# create_bucket, under the step that failed
pdm-cloud-spaces-the-bucket-name-is-taken = Another account already uses the bucket name { $bucket }. Choose Retry to try another name.
# put_bucket, under the step that failed
pdm-cloud-spaces-spaces-took-too-long = Spaces took too long to respond
# put_bucket, under the step that failed. $why: the system's own words
pdm-cloud-spaces-spaces-could-not-be-reached = Spaces could not be reached: { $why }
