### Text of crates/pdm-client/src/outputs.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in put_output, passed to Protocol
pdm-client-outputs-name-cannot-be-an-outputs-name = { $name } cannot be an output's name
# in save_output, passed to Protocol
pdm-client-outputs-name-is-not-in-the-store = { $name } is not in the store
# in save_output, passed to io
pdm-client-outputs-src-cannot-be-read = { $src } could not be read
# in save_output, passed to io
pdm-client-outputs-dir-cannot-be-written = { $dir } could not be written to
# in save_output, passed to io
pdm-client-outputs-d-cannot-be-written = { $d } could not be written to
# in put_output_served, passed to io
pdm-client-outputs-s-cannot-be-read = { $s } could not be read
# in open_released, passed to Protocol
pdm-client-outputs-item-is-used-at-two-versions = { $item } is used at two versions in this release
# in open_released, passed to io
pdm-client-outputs-dst-cannot-be-written = { $dst } could not be saved
