### Text of crates/cad-features/src/combine.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in combine, passed to not_on_sheet
features-combine-combine = Combine
# in combine, passed to new
features-combine-nothing-to-combine = nothing to combine
# in combine, passed to Subtract
features-combine-pick-the-bodies-to-subtract = Select the bodies to subtract
# in combine, passed to else
features-combine-pick-the-bodies-to-combine-with = Select the bodies to combine with the main body
# in combine, passed to new
features-combine-nothing-left = nothing remains
# in combine, passed to Common
features-combine-nothing-is-left-the-bodies-have = The bodies do not overlap, so nothing would be left
# in combine, passed to else
features-combine-nothing-is-left-of-the-main = This would remove the whole main body
# in combine, fuse_in_steps, taken_by_common: what failed, named in the sentence saying so ("The combination could not
# be made")
features-combine-combination = combination
# in combine: copies of a pattern picked to combine that the pattern no longer makes, while it makes others that are not
# picked; $count how many
features-combine-copies-no-longer-exist = { $count ->
    [one] One of the pattern copies to combine no longer exists. Edit this feature to leave it out.
   *[other] { $count } of the pattern copies to combine no longer exist. Edit this feature to leave them out.
}
