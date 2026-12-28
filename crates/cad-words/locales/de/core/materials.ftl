### core/materials.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d16ae2a5
core-materials-a-value-needs-a-name = { $value ->
    [material] Ein Material
    [finish] Ein Finish
   *[category] Eine Kategorie
} braucht einen Namen
# 189c7e51
core-materials-value-is-built-in-it-can = { $value } ist integriert. Sie können es ändern, aber nicht umbenennen.
# 59a7bb37
core-materials-value-is-built-in-it-can-2 = { $value } ist integriert. Sie können es ändern, aber nicht löschen.
# f4e81788
core-materials-there-is-already-a-kind-called = Es gibt bereits { $kind ->
    [material] ein Material
    [finish] ein Finish
   *[category] eine Kategorie
} namens { $name }
# e921ee85
core-materials-no-kind-called-name = { $kind ->
    [material] Es gibt kein Material
    [finish] Es gibt kein Finish
    *[category] Es gibt keine Kategorie
} namens { $name }
# d21b1486
core-materials-no-category-value = Es gibt keine Kategorie namens { $value }
# b30d7850
core-materials-there-is-already-a-category-called = Es gibt bereits eine Kategorie namens { $value }
# 5ca61023
core-materials-value-is-a-category-of-the = { $value } gehört zum anderen Abschnitt
# 589c50fb
core-materials-value-cannot-go-inside-itself = { $value } kann nicht in sich selbst verschoben werden
# ef12529f
core-materials-category-is-a-category-of-of = { $category } ist eine Kategorie für { $of ->
    [material] Materialien
   *[finish] Finishes
}, nicht für { $not ->
    [material] Materialien
   *[finish] Finishes
}
# b6f90358
core-materials-a-bend-table-needs-a-name = Eine Biegetabelle braucht einen Namen
# b639c2d4
core-materials-there-is-a-bend-table-called = Es gibt bereits eine Biegetabelle namens { $name }
# 6750dbdf
core-materials-there-is-a-template-called-name = Es gibt bereits eine Vorlage namens { $name }
# dc937b59
core-materials-fixed-none = Ohne
# 848123d1
core-materials-fixed-raw = Roh
# 2d253d3e
core-materials-walls-and-infill = { $walls ->
    [one] { $walls } Wand
   *[other] { $walls } Wände
}, { $infill } % Infill
# 65b5af52
core-materials-percent-density = { $percent } % Dichte
# 8a029384
core-materials-version-of = { $material }, { $version }
# d258bdcc
core-materials-the-library-has-a-kind-called = Die Bibliothek enthält bereits { $kind ->
    [finish] ein Finish
   *[material] ein Material
} namens { $name }. Zuerst dieses umbenennen.
# 946cf5f5
core-materials-category-metals = Metalle
# 774e3c9f
core-materials-category-ferrous = Eisenmetalle
# 3453fb81
core-materials-category-non-ferrous = Nichteisenmetalle
# faee7507
core-materials-category-plastics = Kunststoffe
# b59c32d8
core-materials-category-woods = Hölzer
# 94b375d3
core-materials-category-foams = Schaumstoffe
# 6d0d264e
core-materials-category-composites = Verbundwerkstoffe
# 099c20a8
core-materials-category-stone = Stein und Gips
# f97e9da0
core-materials-category-other = Sonstige
# bae267f6
core-materials-category-printing = 3D-Druck
# 9bcd4f6e
core-materials-category-aircraft = Modellflugzeuge
# 3da17d6f
core-materials-category-paints = Lacke
# f4b451c9
core-materials-category-platings = Galvanische Überzüge
# 110cd5b8
core-materials-category-conversion = Eloxal- und Oxidschichten
