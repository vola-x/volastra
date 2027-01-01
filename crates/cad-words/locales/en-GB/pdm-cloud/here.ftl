### Text of crates/pdm-cloud/src/here.rs. Each message's comment names the
### function it is in and where it shows.

# Found::must, the title of the card that says so, and Set Up's tooltip
pdm-cloud-here-product-must-be-started = { $product } must be started
# run_told, under the step that failed. $what: a program (docker)
pdm-cloud-here-what-took-longer-than = { $what } took longer than { $seconds } s
# run_told, under the step that failed. $what: a program (docker); $status: the system's own words
pdm-cloud-here-what-failed = { $what } failed ({ $status })
# Install::delete, in Delete Server…
pdm-cloud-here-folder-is-not-the-servers = { $folder } is not the folder of an { -pdm } server. Nothing was deleted.
# blocking, under the step that failed
pdm-cloud-here-setup-stopped-unexpectedly = Setup stopped unexpectedly
# switch, under the step that failed
pdm-cloud-here-the-port-could-not-be-read = The port of the server in { $folder } could not be read
