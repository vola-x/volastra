### Text of crates/cad-engine/src/part_templates.rs: the sketch entity templates a part keeps
### itself. Shown in the panel or the status bar that asked.

# A template asked for that was deleted meanwhile.
engine-part-templates-this-part-has-no-such-template = That template is no longer in this part
# Saved or renamed with no name.
engine-part-templates-name-the-template = Name the template
# Saved or renamed to a name another template of the part has. $name: the name typed.
engine-part-templates-this-part-has-a-template-called = This part already has a template called { $name }. Use another name.
# Delete refused. $name: the template's name. $uses: how many copies of it the part's sketches have.
engine-part-templates-name-is-used-n-times =
    { $uses ->
        [one] { $name } is used once in this part. Delete that copy first.
       *[other] { $name } is used { $uses } times in this part. Delete those copies first.
    }
# An edited template cannot be drawn with a copy's values. $sketch: the sketch it is in. $why: a sentence.
engine-part-templates-a-copy-in-sketch-cannot-follow = A copy in { $sketch } cannot follow the change. { UPPER_FIRST($why) }
