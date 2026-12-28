### Text of crates/cad-ui/src/pdm_recent.rs: the pills in Recent, one for each version of an
### item opened lately. A click on one opens that version.

# The tooltip of a Production release's pill. $label: its letter
ui-pdm-recent-open-production = Open { $label }, released to Production
# The tooltip of a Prototype release's pill. $label: its letter and number
ui-pdm-recent-open-prototype = Open { $label }, released to Prototype
# The tooltip of a version's pill. $branch: the branch it is on; $number: its number
ui-pdm-recent-open-version = Open v{ $number } on { $branch }
# As open-version, the branch locked by somebody else. $who: their name
ui-pdm-recent-open-version-locked = Open v{ $number } on { $branch }, locked by { $who }
# The tooltip of a pill for the user's own work on a branch. $branch: its name
ui-pdm-recent-open-your-work = Open your work on { $branch }
# The tooltip of a branch's pill, when nobody has it locked. $branch: its name
ui-pdm-recent-open-branch = Open { $branch }
# As open-branch, locked by somebody else. $who: their name
ui-pdm-recent-open-branch-locked = Open { $branch }, locked by { $who }
# The tooltip of the pill after the last that fits ("+3"), whose menu has the rest. $n: how many
ui-pdm-recent-more-versions = { $n ->
    [one] { $n } more version
   *[other] { $n } more versions
}
# In that menu, a Production release. $label: its letter
ui-pdm-recent-production = { $label }, released to Production
# In that menu, a Prototype release. $label: its letter and number
ui-pdm-recent-prototype = { $label }, released to Prototype
# In that menu, a version. $branch: the branch it is on; $number: its number
ui-pdm-recent-version = v{ $number } on { $branch }
# As version, the branch locked by somebody else. $who: their name
ui-pdm-recent-version-locked = v{ $number } on { $branch }, locked by { $who }
# In that menu, the user's own work on a branch. $branch: its name
ui-pdm-recent-your-work = Your work on { $branch }
# In that menu, a branch nobody has locked. $branch: its name
ui-pdm-recent-branch = { $branch }
# As branch, locked by somebody else. $who: their name
ui-pdm-recent-branch-locked = { $branch }, locked by { $who }
