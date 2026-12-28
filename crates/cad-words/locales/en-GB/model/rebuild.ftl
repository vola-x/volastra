### Text of crates/cad-model/src/rebuild.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in cancelled, passed to BuildError
model-rebuild-it-was-stopped = The rebuild was stopped
# in suppressed, passed to why
model-rebuild-it-is-suppressed = This feature is suppressed
# in suppressed, passed to why
model-rebuild-it-is-suppressed-with-what-it = Suppressed because something it uses is suppressed
# in panic_text, passed to unwrap_or_else
model-rebuild-a-failure = a failure
# in uses_itself, passed to new
model-rebuild-it-uses-itself = depends on itself
# in uses_itself, passed to new
model-rebuild-it-uses-itself-through-what-it = This feature depends on itself
# in build_one, passed to new
model-rebuild-could-not-be-built = could not be built
# in build_one
model-rebuild-volastra-could-not-build-it = { -app } could not build this feature
# in BuildError::cancelled, passed to summary: a feature whose build was stopped
model-rebuild-stopped = stopped
# in BuildError::suppressed, passed to summary: a feature left out of the build
model-rebuild-suppressed = suppressed
