### Text of crates/cad-algo/src/lib.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
algo-lib-line-line-column-column-message = line { $line }, column { $column }: { $message }
# an error's message
algo-lib-the-script-is-longer-than-256 = the script is longer than 256 KB
# in said, passed to self
algo-lib-column-column-message = Column { $column }: { $message }
# in said, passed to self
algo-lib-stopped = Stopped
# in said, passed to self
algo-lib-the-script-needs-more-memory-than = The script needs more memory than it is allowed
# in said, passed to self
algo-lib-the-script-calls-itself-too-deep = The script calls itself too many times
# in said, passed to self
algo-lib-the-script-is-longer-than-256-2 = The script is longer than 256 KB
# in at, passed to map
algo-lib-line-l = line { $l }:{" "}
# an error's message
algo-lib-the-script-runtime-could-not-start = the script runtime could not be started
# in said: a script uses a name that nothing in it has ("extrud"); under the line in the Script panel
algo-lib-nothing-is-called = { $name } does not exist
# in said: the same, where one of the script's own names or a function is nearly it
algo-lib-nothing-is-called-did-you-mean = { $name } does not exist. Did you mean { $meant }?
