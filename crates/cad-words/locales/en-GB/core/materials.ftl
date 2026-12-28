### Text of crates/cad-core/src/materials.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
core-materials-a-value-needs-a-name = A { $value ->
    [material] material
    [finish] finish
   *[category] category
} needs a name
# an error's message
core-materials-value-is-built-in-it-can = { $value } is built in. You can change it but not rename it.
# an error's message
core-materials-value-is-built-in-it-can-2 = { $value } is built in. You can change it but not delete it.
# an error's message
core-materials-there-is-already-a-kind-called = There is already a { $kind ->
    [material] material
    [finish] finish
   *[category] category
} called { $name }
# an error's message
core-materials-no-kind-called-name = There is no { $kind ->
    [material] material
    [finish] finish
   *[category] category
} called { $name }
# an error's message
core-materials-no-category-value = There is no category called { $value }
# an error's message
core-materials-there-is-already-a-category-called = There is already a category called { $value }
# an error's message
core-materials-value-is-a-category-of-the = { $value } belongs to the other section
# an error's message
core-materials-value-cannot-go-inside-itself = { $value } cannot be moved into itself
# an error's message
core-materials-category-is-a-category-of-of = { $category } is a category of { $of ->
    [material] materials
   *[finish] finishes
}, not { $not ->
    [material] materials
   *[finish] finishes
}
# in keep_bend_table, passed to Err
core-materials-a-bend-table-needs-a-name = A bend table needs a name
# in keep_bend_table, passed to Err
core-materials-there-is-a-bend-table-called = There is already a bend table called { $name }
# in keep_property_templates, passed to Err
core-materials-there-is-a-template-called-name = There is already a template called { $name }
# in fixed_row_shown: the first row of the materials, which removes a body's material
core-materials-fixed-none = None
# in fixed_row_shown: the first row of the finishes, which shows the material itself
core-materials-fixed-raw = Raw
# in version_name: a material's version for 3D printing, listed under the material (PLA)
core-materials-walls-and-infill = { $walls ->
    [one] { $walls } Wall
   *[other] { $walls } Walls
}, { $infill }% Infill
# in version_name: a material's version that fills a share of the body (foamed aluminium), listed under the material
core-materials-percent-density = { $percent }% Density
# in version_name: a version's full name, where its material is not shown above it: "PLA, 2 Walls, 15% Infill"
core-materials-version-of = { $material }, { $version }
# an error's message: a material or finish saved to a library that has another of its name
core-materials-the-library-has-a-kind-called = The library already has a { $kind ->
    [finish] finish
   *[material] material
} called { $name }. Rename this one first.
# The categories the library of materials and finishes starts with, as its tree
# and a material's tags name them. Only shown: a file keeps their ids and their
# English, and one the user renames is called what they call it
core-materials-category-metals = Metals
core-materials-category-ferrous = Ferrous
core-materials-category-non-ferrous = Non-ferrous
core-materials-category-plastics = Plastics
core-materials-category-woods = Woods
core-materials-category-foams = Foams
core-materials-category-composites = Composites
core-materials-category-stone = Stone and Plaster
core-materials-category-other = Other
core-materials-category-printing = 3D Printing
core-materials-category-aircraft = Model Aircraft
core-materials-category-paints = Paints
core-materials-category-platings = Platings
core-materials-category-conversion = Anodising and Oxides
