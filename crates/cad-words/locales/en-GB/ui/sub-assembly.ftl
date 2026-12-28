### Text of crates/cad-ui/src/sub_assembly.rs and sub_assembly_view.rs: the
### panels of Make Sub-assembly and Dissolve Sub-assembly on the Assembly tab.

# the tools' names, their panels' titles
ui-sub-assembly-make-sub-assembly = Make Sub-assembly
ui-sub-assembly-dissolve-sub-assembly = Dissolve Sub-assembly
# headings in the panels
ui-sub-assembly-components = Components
ui-sub-assembly-sub-assembly = Sub-assembly
ui-sub-assembly-mates = Mates
ui-sub-assembly-file = File
# the pick boxes while empty, and what they say with something in them
ui-sub-assembly-select-components = Select components
ui-sub-assembly-select-a-sub-assembly = Select a sub-assembly
ui-sub-assembly-none-yet = None yet
# a pattern's component in the box, with its pattern: Screw<1>, CirPattern1
ui-sub-assembly-with-its-pattern = { $component }, { $pattern }
# the fields under the components
ui-sub-assembly-name = Name
ui-sub-assembly-fixed-inside = Fixed inside
# tooltips of the fields
ui-sub-assembly-fixed-inside-tip = This component stays fixed. The others can move relative to it when you open the sub-assembly or make it flexible.
# how the mates are shared out: $n, how many
ui-sub-assembly-move-inside = { $n ->
    [one] 1 moves inside
   *[other] { $n } move inside
}
# $n how many, $name the sub-assembly's name
ui-sub-assembly-stay = { $n ->
    [one] 1 mate stays and now applies to { $name }
   *[other] { $n } mates stay and now apply to { $name }
}
ui-sub-assembly-no-mates = None
# a mate that stays: the two components it is between
ui-sub-assembly-between = { $a } ↔ { $b }
# a mate that must be attached again: said in place of the two components
ui-sub-assembly-attach-again = Attach this again
# components that could move against the rest, held still in a rigid sub-assembly: $n
# how many, $names their names
ui-sub-assembly-can-move = { $n ->
    [one] { $names } will no longer move on its own. To let it move, right-click the new sub-assembly and choose Make Flexible.
   *[other] { $names } will no longer move on their own. To let them move, right-click the new sub-assembly and choose Make Flexible.
}
# more than four of them: $n how many
ui-sub-assembly-many-can-move = { $n } components will no longer move on their own. To let them move, right-click the new sub-assembly and choose Make Flexible.
# why OK waits
ui-sub-assembly-still-reading = Working out what will move. Wait a moment.
ui-sub-assembly-give-it-a-name = Give the sub-assembly a name
ui-sub-assembly-select-at-least-two = Select at least two components
# the status bar while the tools are open and OK can be pressed
ui-sub-assembly-click-to-add-or-remove = Click a component to add or remove it
ui-sub-assembly-click-to-choose-another = Click another sub-assembly to dissolve it instead
# refusals
ui-sub-assembly-open-an-assembly-first = Open an assembly first
ui-sub-assembly-not-open = Make Sub-assembly is not open
ui-sub-assembly-not-a-component = Click a component of this assembly
ui-sub-assembly-not-a-sub-assembly = Select a sub-assembly
# $name a sub-assembly open in a tab with changes not saved
ui-sub-assembly-save-it-first = Save { $name } first. It has unsaved changes in its tab.
# the jobs, on the pill if one takes long
ui-sub-assembly-making = Making the sub-assembly
ui-sub-assembly-dissolving = Dissolving the sub-assembly
# the message once made: $n how many components, $name its name
ui-sub-assembly-made = { $name } created from { $n } components
# under it
ui-sub-assembly-it-is-saved-in-the-assembly = Saved inside this assembly's file until you use Save to Its Own File…
# the message once dissolved: $n how many components came back
ui-sub-assembly-dissolved = Dissolved { $name }. { $n ->
    [one] 1 component is back in the assembly.
   *[other] { $n } components are back in the assembly.
}
# Dissolve: what comes back, $n how many
ui-sub-assembly-come-back = { $n ->
    [one] 1 comes back
   *[other] { $n } come back
}
# a component that gets another number: $was Screw<1>, $is Screw<2>
ui-sub-assembly-renamed = { $was } as { $is }
# the mates on the sub-assembly: $n how many
ui-sub-assembly-hold-again = { $n ->
    [one] 1 mate goes back to the components
   *[other] { $n } mates go back to the components
}
# mates on the sub-assembly's own planes or origin: $n how many, $names their names
ui-sub-assembly-go-with-it = { $n ->
    [one] { $names } will be deleted, because it uses a plane, axis or origin of the sub-assembly.
   *[other] { $names } will be deleted, because they use planes, axes or the origin of the sub-assembly.
}
# $n how many, $names their names
ui-sub-assembly-to-attach-again = { $n ->
    [one] { $names } must be attached again.
   *[other] { $names } must be attached again.
}
# $file the sub-assembly's file, which is kept
ui-sub-assembly-file-stays = { $file } stays on disk.
# the same, with the assemblies open that use it: $n how many, $names their names
ui-sub-assembly-file-stays-in-use = { $file } is not deleted from disk. { $n ->
    [one] { $names } still uses it.
   *[other] { $names } still use it.
}
