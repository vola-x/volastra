### Text of crates/pdm-client/src/served.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in get_into, passed to io
pdm-client-served-a-fetched-file-could-not-be = A downloaded file could not be saved
# in send, passed to Again
pdm-client-served-no-answer-in-time = the server took too long to respond
# in next_data, passed to Again
pdm-client-served-the-store-stopped-sending = the store stopped sending
# in check, passed to Again
pdm-client-served-the-store-answered-status = the store answered { $status }
# in check, passed to Protocol
pdm-client-served-the-store-answered-s = the store answered { $s }
# in missing, passed to Protocol
pdm-client-served-the-store-has-no-what = the server does not have { $what }
# in fetch, passed to io
pdm-client-served-dir-cannot-be-made = { $dir } could not be created
# in fetch_whole, passed to io
pdm-client-served-part-cannot-be-written = { $part } could not be saved
# in fetch_whole, passed to Offline
pdm-client-served-name-could-not-be-fetched-from = { $name } could not be downloaded from the store
# in fetch_ranges, passed to io
pdm-client-served-part-cannot-be-read = { $part } could not be read
# in fetch_any, passed to Offline
pdm-client-served-name-s-url-is-past-its = The link for { $name } has expired
# in fetch_piece, passed to io
pdm-client-served-a-fetched-piece-could-not-be = Part of a download could not be saved
# in fetch_piece, passed to Offline
pdm-client-served-a-piece-could-not-be-fetched = part of a file could not be downloaded from the store
# in send, passed to Protocol
pdm-client-served-name-is-not-this-uploads = { $name } is not part of this upload
# in send_part, passed to io
pdm-client-served-a-file-to-send = A file to send
# in send_part, passed to io
pdm-client-served-path-cannot-be-read = { $path } could not be read
# in send_part, passed to missing
pdm-client-served-an-uploads-part = an upload's part
# in send_part, passed to Offline
pdm-client-served-the-stores-url-to-send-to = The upload link has expired. Commit again.
# in send_part, passed to Offline
pdm-client-served-a-part-could-not-be-sent = a part could not be sent to the store
