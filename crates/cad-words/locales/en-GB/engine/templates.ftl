### Text of crates/cad-engine/src/templates.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in save, passed to refuse
engine-templates-file-name-is-in-that-folder = { $file_name } already exists in that folder. Use another name.
# in save, passed to refuse
engine-templates-that-is-not-a-sketch = That is not a sketch
# in save, passed to refuse
engine-templates-no-variable-is-called-n = No variable is called { $n }
# in save, passed to refuse
engine-templates-file-name-could-not-be-written = { $file_name } could not be written: { $err }
# in read, passed to refuse
engine-templates-file-name-is-not-a-sketch = { $file_name } is not a sketch entity template. Select a template.
# in read, passed to refuse
engine-templates-file-name-holds-no-sketch = { $file_name } does not contain a sketch
# in holds_not, passed to Some
engine-templates-a-sketch-entity-template-holds-plain = A sketch entity template contains plain curves only. Use Explode Entities on { $name } first.
# in holds_not, passed to Some
engine-templates-a-sketch-entity-template-is-one = A sketch entity template can only contain one sketch. Delete { $label } before you save.
# in holds_not, passed to Some
engine-templates-a-sketch-entity-template-is-one-2 = A sketch entity template needs one sketch. Draw one before you save.
# in holds_not, passed to Some
engine-templates-a-sketch-entity-template-is-one-3 = A sketch entity template can only contain one sketch. Delete the others before you save.
