### Text of crates/cad-ui/src/pdm_script_diff.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in words
ui-pdm-script-diff-no-line-changed = No lines changed
# in words
ui-pdm-script-diff-a-a2-added = { $a ->
    [one] { $a } line added
   *[other] { $a } lines added
}
# in words
ui-pdm-script-diff-r-lines-removed = { $r ->
    [one] { $r } line removed
   *[other] { $r } lines removed
}
# in words
ui-pdm-script-diff-a-a2-added-r-removed = { $a ->
    [one] { $a } line added, { $r } removed
   *[other] { $a } lines added, { $r } removed
}
# in hunk_words
ui-pdm-script-diff-at-the-start = At the start
# in hunk_words
ui-pdm-script-diff-line-a = Line { $a }
# in hunk_words
ui-pdm-script-diff-lines-a-to-b = Lines { $a } to { $b }
