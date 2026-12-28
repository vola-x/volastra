### Text of crates/pdm-client/src/conn.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in parse, passed to bad
pdm-client-conn-not-an-address = not an address
# in parse, passed to bad
pdm-client-conn-no-host = the address is incomplete
# in call_named, passed to Offline
pdm-client-conn-not-connected = not connected
# in call_named, passed to Offline
pdm-client-conn-the-connection-ended = the connection ended
# in call_named, passed to Timeout
pdm-client-conn-method-within-as-secs-s = { $method } within { $as_secs } s
# in keep, passed to failed
pdm-client-conn-the-server-did-not-answer = the server did not respond
# in keep, passed to fail_all
pdm-client-conn-the-connection-dropped = the connection dropped
# in serve, passed to Dropped
pdm-client-conn-the-server-closed-the-connection = the server closed the connection
# in serve, passed to Dropped
pdm-client-conn-the-server-stopped-answering = the server stopped answering
# connect: the server refused to connect, with the HTTP status it answered
pdm-client-conn-the-server-answered-status = the server answered { $status }
# in parse, passed to bad
pdm-client-conn-it-starts-https-or-http = it must start with https:// or http://
