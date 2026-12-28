# in pdm_interface_blocker, and on a commit's row: a part with a copy of an item of $part, which is not in the server. $item is the item's name
ui-pdm-interfaces-add-part-first = Add { $part } to { -pdm } first. This part uses its { $item }.
# the same, where $part is in the server and none of its versions has the item as this part uses it: $part has changed since, or its change is not committed
ui-pdm-interfaces-commit-part-first = The version of { $item } that this part uses is not in any version of { $part }. Update { $item } in this part, or commit { $part } first.
# in pdm_offers_read: a part that offers items to other parts, edited while its commit was sent
ui-pdm-interfaces-it-changed-commit-again = The part changed while it was being sent. Commit it again.
# in where-used: the items of this part another part uses. $items is a list of them
ui-pdm-interfaces-uses-items = uses { $items }
# one of $items, which this part has changed since. $number is the version the other part uses
ui-pdm-interfaces-item-changed-since = { $item } (v{ $number }, changed since)
# in a release's list, beside a part that uses items of another part which that part has changed since
ui-pdm-interfaces-must-be-updated = its copy of { $items } must be updated
# in a release: the heading over the next two. $title is the part that uses the items
ui-pdm-interfaces-update-items-in-title = Update { $items } in { $title }
ui-pdm-interfaces-has-changed-since = { $part } has changed since then. Edit { $title } in an assembly with { $part }, click Update, then commit it.
ui-pdm-interfaces-no-longer-offers = { $part } no longer has { $items } in its interface. Add it again and commit { $part }, or break the link in { $title } and commit that.
# in a release's list, faint beside a part that is in the release only because $title uses items of it
ui-pdm-interfaces-interface-used-by = interface used by { $title }
# in a release's list: how many released parts still use a part's items as they were
ui-pdm-interfaces-n-released-parts-use-the-old = { $n ->
    [one] { $n } released part uses the old interface
   *[other] { $n } released parts use the old interface
}
# in a release of $part, which can go on: the heading over the next message and a list of the parts. $n is how many
ui-pdm-interfaces-parts-use-the-old-interface = { $n ->
    [one] { $n } released part uses the old interface of { $part }
   *[other] { $n } released parts use the old interface of { $part }
}
ui-pdm-interfaces-update-and-release-them-too = { $n ->
    [one] The part may no longer fit { $part }. If it must match, update and release it too.
   *[other] The parts may no longer fit { $part }. If they must match, update and release them too.
}
# in that list: a part and the revision that uses the items
ui-pdm-interfaces-part-at-revision = { $title } { $revision }
# in that list, last: parts the user is not allowed to see
ui-pdm-interfaces-n-parts-in-other-projects = { $n ->
    [one] { $n } part in a project you are not in
   *[other] { $n } parts in projects you are not in
}
