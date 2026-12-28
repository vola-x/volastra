### Text of crates/cad-ui/src/virtual_docs.rs: virtual parts and
### sub-assemblies, which an assembly keeps in its own file until they are saved to one of their own.

# a virtual one's tab: $name its name, $assembly the assembly's
ui-virtual-docs-name-in-assembly = { $name } in { $assembly }
# where one to recover is kept, in the list after a crash: $assembly the assembly's name
ui-virtual-docs-in-assembly = In { $assembly }
# the tag on its row in the tree, and the tag's tooltip: $assembly the assembly's name
ui-virtual-docs-virtual = Virtual
ui-virtual-docs-saved-in-the-file-of = Saved inside { $assembly }'s file. To give it its own file, use Save to Its Own File….
# the same on a row inside a sub-assembly
ui-virtual-docs-saved-in-the-file-of-its-sub-assembly = Saved inside the file of the sub-assembly it is in
# the commands' names in the component's menu, and the steps' names where one fails
ui-virtual-docs-new-part = New Part
ui-virtual-docs-save-to-its-own-file = Save to Its Own File…
ui-virtual-docs-make-virtual = Make Virtual
ui-virtual-docs-make-virtual-tip = Puts a copy in this assembly's file. The original file is not changed.
ui-virtual-docs-rename = Rename
# a new part's name, a number after it: Part1
ui-virtual-docs-part = Part
# the jobs, on the pill if one takes long
ui-virtual-docs-making-a-part = Making a part
ui-virtual-docs-saving-it-to-its-own-file = Saving the part to its own file
ui-virtual-docs-making-it-virtual = Making it virtual
ui-virtual-docs-renaming = Renaming it
# the message once done: $file the file's name
ui-virtual-docs-saved-as-its-own-file = Saved as { $file }
# the status bar once a virtual one's changes are in its assembly: $name its name
ui-virtual-docs-kept-in = The changes to { $name } were saved in { $assembly }
# refusals
ui-virtual-docs-open-an-assembly-first = Open an assembly first
ui-virtual-docs-select-one-component = Select one component
ui-virtual-docs-name-the-file-with-path = Give the path of the file to save to
# $label a component's part
ui-virtual-docs-it-has-a-file-already = { $label } already has its own file
ui-virtual-docs-it-is-virtual-already = { $label } is already virtual
ui-virtual-docs-save-it-first = Save { $label } first. It has unsaved changes in its tab.
ui-virtual-docs-it-could-not-be-opened = { $label } could not be opened
# Make Drawing, Commit and the rest, on a virtual one
ui-virtual-docs-save-it-to-its-own-file-first = { $label } is virtual. Use Save to Its Own File… first.
