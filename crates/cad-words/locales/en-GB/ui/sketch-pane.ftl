### Text of crates/cad-ui/src/sketch_pane.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in pane, passed to unwrap_or
ui-sketch-pane-none-yet = None yet
# in pane, passed to tool_section
ui-sketch-pane-entity = Entity
# in pane, passed to tool_section
ui-sketch-pane-template = Template
# in pane, passed to tool_section
ui-sketch-pane-parameters = Parameters
# in pane
ui-sketch-pane-pick-the-centre = Select the centre
# in pane
ui-sketch-pane-pick-the-direction = Select the direction
# in pane
ui-sketch-pane-pick-the-point-it-is-placed = Select the insertion point
# in pane
ui-sketch-pane-add-or-take-out-a-curve = Add or remove a curve
# in pane
ui-sketch-pane-place-the-text = Place the text
# in pane, passed to Some
ui-sketch-pane-click = Click
# in pane
ui-sketch-pane-next-value = Next value
# in pane, passed to Some
ui-sketch-pane-tab = Tab
# in words_box, passed to why
ui-sketch-pane-the-words = The words
# in style_row, passed to unwrap_or
ui-sketch-pane-regular = Regular
# in style_row, passed to why
ui-sketch-pane-style = Style
# in font_list
ui-sketch-pane-search-fonts = Search fonts
# in version_row, passed to then
ui-sketch-pane-sign-in-to-imbrex-to-pick = Sign in to { -pdm } to select another version
# in version_row, passed to else
ui-sketch-pane-version-n = Version { $n }
# in entity_list
ui-sketch-pane-search = Search
# in entity_list, passed to group
ui-sketch-pane-built-in = Built in
# in entity_list, passed to row
ui-sketch-pane-text = Text
# in entity_list, passed to group
ui-sketch-pane-my-templates = My templates
# A place a template is kept, in Save as Template and Insert Sketch Entity's list: in the part itself.
ui-sketch-pane-this-part = This part
# A copy's Template section. $used: how often, "used twice".
ui-sketch-pane-in-this-part = In this part, { $used }
ui-sketch-pane-from-my-templates = From My templates
# Under it, over Make Local Copy.
ui-sketch-pane-other-parts-can-use = Other parts can use this template, so it cannot be changed here. Make a local copy to edit it.
ui-sketch-pane-make-local-copy = Make Local Copy
# in entity_list
ui-sketch-pane-save-curves-as-a-sketch-entity = Save curves as a sketch entity template to list it here.
# in entity_list, passed to else
ui-sketch-pane-no-templates-name-has-that-in = No templates match
# in entity_list, passed to row
ui-sketch-pane-browse-for-a-file = Browse for a File…
# in name_of, passed to item
ui-sketch-pane-horizontal-axis = Horizontal axis
# in name_of, passed to item
ui-sketch-pane-vertical-axis = Vertical axis
# in name_of
ui-sketch-pane-another-sketchs-line = Another sketch's line
# in name_of, passed to item
ui-sketch-pane-another-sketchs-curve = Another sketch's curve
# in name_of, passed to item
ui-sketch-pane-origin = Origin
# in name_of, passed to pos
ui-sketch-pane-another-sketchs-point = Another sketch's point
# in name_of, passed to pos
ui-sketch-pane-another-sketchs-end = Another sketch's end
# in name_of, passed to pos
ui-sketch-pane-another-sketchs-centre = Another sketch's centre
# Save as Template's third place, the organisation's.
ui-sketch-pane-imbrex = { -pdm }
# Under it: what saving there makes. $n: the version it will be. $name: the template there.
ui-sketch-pane-everyone-can-use-it = Everyone in your organisation can use this.
ui-sketch-pane-saves-version-n-of-name = Saves version { $n } of { $name }. Parts that use it keep the version they have.
ui-sketch-pane-save-as-a-new-template = Save as a New Template Instead
# On a copy of the part's own template, and the button that saves it once asked what changed.
ui-sketch-pane-save-to-imbrex = Save to { -pdm }…
ui-sketch-pane-save = Save
# A copy of a template from Imbrex: the version it is, and the newest there.
ui-sketch-pane-from-imbrex-version-own-of-n = From { -pdm }, version { $own } of { $n }
ui-sketch-pane-from-imbrex-version-own = From { -pdm }, version { $own }
ui-sketch-pane-imbrex-no-longer-has-it = { -pdm } no longer has this template. This copy still works.
# In the list of versions, one nobody described.
ui-sketch-pane-first-version = First version
# Under the list. $title: a part. $n: its version then.
ui-sketch-pane-first-made-in-title-version = First created in { $title }, version { $n }.
ui-sketch-pane-first-made-in-title = First made in { $title }.
# The button that brings every copy in the part to the newest version. $behind: how many. $n: the version.
ui-sketch-pane-update-n-copies-to-version = { $behind ->
        [1] Update to Version { $n }
        [2] Update Both Copies to Version { $n }
       *[other] Update All { $behind } Copies to Version { $n }
    }
# On a copy of a file's template. $file: the file's name. $n: how many copies the button updates.
ui-sketch-pane-file-has-been-saved-again = { $file } has been saved again since this copy was added.
ui-sketch-pane-update-n-copies = { $n ->
        [1] Update
        [2] Update Both Copies
       *[other] Update All { $n } Copies
    }
