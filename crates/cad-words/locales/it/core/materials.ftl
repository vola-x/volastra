### core/materials.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d16ae2a5
core-materials-a-value-needs-a-name = { $value ->
    [material] Un materiale
    [finish] Una finitura
   *[category] Una categoria
} richiede un nome
# 189c7e51
core-materials-value-is-built-in-it-can = { $value } è integrato. Si può modificare ma non rinominare.
# 59a7bb37
core-materials-value-is-built-in-it-can-2 = { $value } è integrato. Si può modificare ma non eliminare.
# f4e81788
core-materials-there-is-already-a-kind-called = Esiste già { $kind ->
    [material] un materiale
    [finish] una finitura
   *[category] una categoria
} con il nome { $name }
# e921ee85
core-materials-no-kind-called-name = { $kind ->
    [material] Non c'è un materiale chiamato
    [finish] Non c'è una finitura chiamata
    *[category] Non c'è una categoria chiamata
} { $name }
# d21b1486
core-materials-no-category-value = Non c'è una categoria chiamata { $value }
# b30d7850
core-materials-there-is-already-a-category-called = Esiste già una categoria chiamata { $value }
# 5ca61023
core-materials-value-is-a-category-of-the = { $value } appartiene all'altra sezione
# 589c50fb
core-materials-value-cannot-go-inside-itself = Impossibile spostare { $value } in se stesso
# ef12529f
core-materials-category-is-a-category-of-of = { $category } è una categoria di { $of ->
    [material] materiali
   *[finish] finiture
}, non di { $not ->
    [material] materiali
   *[finish] finiture
}
# b6f90358
core-materials-a-bend-table-needs-a-name = Una tabella di piegatura richiede un nome
# b639c2d4
core-materials-there-is-a-bend-table-called = Esiste già una tabella di piegatura chiamata { $name }
# 6750dbdf
core-materials-there-is-a-template-called-name = Esiste già un template chiamato { $name }
# dc937b59
core-materials-fixed-none = Nessuno
# 848123d1
core-materials-fixed-raw = Grezzo
# 2d253d3e
core-materials-walls-and-infill = { $walls ->
    [one] { $walls } perimetro
   *[other] { $walls } perimetri
}, riempimento { $infill }%
# 65b5af52
core-materials-percent-density = Densità { $percent }%
# 8a029384
core-materials-version-of = { $material }, { $version }
# d258bdcc
core-materials-the-library-has-a-kind-called = La libreria ha già { $kind ->
    [finish] una finitura
   *[material] un materiale
} con il nome { $name }. Prima rinomina questo elemento.
# 946cf5f5
core-materials-category-metals = Metalli
# 774e3c9f
core-materials-category-ferrous = Ferrosi
# 3453fb81
core-materials-category-non-ferrous = Non ferrosi
# faee7507
core-materials-category-plastics = Plastiche
# b59c32d8
core-materials-category-woods = Legni
# 94b375d3
core-materials-category-foams = Schiume
# 6d0d264e
core-materials-category-composites = Compositi
# 099c20a8
core-materials-category-stone = Pietra e gesso
# f97e9da0
core-materials-category-other = Altri
# bae267f6
core-materials-category-printing = Stampa 3D
# 9bcd4f6e
core-materials-category-aircraft = Aeromodelli
# 3da17d6f
core-materials-category-paints = Vernici
# f4b451c9
core-materials-category-platings = Placcature
# 110cd5b8
core-materials-category-conversion = Anodizzazione e ossidi
