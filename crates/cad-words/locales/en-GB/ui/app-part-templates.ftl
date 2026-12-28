### Text of crates/cad-ui/src/app_part_templates.rs: the sketch entity templates a part keeps
### itself, in the Features tree's Templates folder, Insert Sketch Entity's list
### and a selected copy's panel.

# How many copies of a template the part has, faint after its name. $n: how many.
ui-app-part-templates-used-n-times =
    { $n ->
        [0] not used
        [1] used once
        [2] used twice
       *[other] used { $n } times
    }
# The part template asked for is not in the part.
ui-app-part-templates-which-template = Select a template first
ui-app-part-templates-open-a-part-first = Open a part first
ui-app-part-templates-open-a-sketch-first = Open a sketch first
ui-app-part-templates-select-a-copy-of-a-template = Select a copy of a template first
# What failed, before why.
ui-app-part-templates-the-template = The template
ui-app-part-templates-delete-template = Delete Template
ui-app-part-templates-rename-template = Rename Template
# Entries of a template's right-click menu, and a selected copy's button.
ui-app-part-templates-edit-template = Edit Template
ui-app-part-templates-insert-in-this-sketch = Insert in This Sketch
ui-app-part-templates-rename = Rename
ui-app-part-templates-save-to-my-templates = Save to My Templates…
ui-app-part-templates-delete = Delete
# The tab a part's own template is edited in. $name: the template's. $part: the part's.
ui-app-part-templates-name-in-part = { $name } in { $part }
# Over the view in that tab. $n: how many copies of it the part has.
ui-app-part-templates-editing-name-ok-changes = { $n ->
        [1] Editing { $name }. OK changes the copy in { $part }.
        [2] Editing { $name }. OK changes both copies in { $part }.
       *[other] Editing { $name }. OK changes all { $n } copies in { $part }.
    }
ui-app-part-templates-editing-name-no-copies = Editing { $name }. { $part } does not use it yet.
# OK refused: the part was closed meanwhile.
ui-app-part-templates-its-part-is-closed = The part that contains { $name } is closed. Open it first, or use Save As to keep this as a file.
# While OK changes the copies, and once it has.
ui-app-part-templates-updating-name = Updating { $name }…
ui-app-part-templates-name-is-changed = { $name } was changed
