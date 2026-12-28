### Text of crates/pdm-client/src/http.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in request_within, passed to Offline
pdm-client-http-authority-did-not-answer-in-as = { $authority } did not respond in { $as_secs } s
# in request_within, passed to Protocol
pdm-client-http-path-answered-status = { $path } answered { $status }
# in exchange_on, passed to Offline
pdm-client-http-authority-closed-without-an-answer = { $authority } closed the connection without a response
# in read, passed to Protocol
pdm-client-http-an-http-answer-that-did-not = the response could not be read
