### features/dressup.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 765cb39b
features-dressup-all-of-n = { $n ->
    [1] seiner Kante
   *[other] allen { $n } Kanten
}
# 330cf4a8
features-dressup-on-body = {" "}an { $body }
# 3d81eb87
features-dressup-the-radius-does-not-fit = Radius passt nicht
# 71415429
features-dressup-the-radius-mm-does-not-fit = Der Radius { $radius } mm passt nicht zu { $edges }{ $on }.
# c8dad8ea
features-dressup-a-radius-mm-fillet-makes-a-broken = Eine Verrundung mit { $radius } mm ist hier nicht möglich{ $on }. Versuchen Sie einen anderen Radius, weniger Kanten oder die Kanten hinter der Ecke, an der die Rundung endet.
# 9758fcce
features-dressup-the-size-does-not-fit = Größe passt nicht
# 54c80fd2
features-dressup-the-size-mm-chamfer-does-not-fit = Die Fase mit { $size } mm passt nicht zu { $edges }{ $on }.
# 4b98a990
features-dressup-no-edges = keine Kanten
# 326fbe2f
features-dressup-the-edge-it-rounds = Eine ausgewählte Kante
# 326fbe2f
features-dressup-the-edge-it-chamfers = Eine ausgewählte Kante
# e75f6113
features-dressup-missing-geometry = fehlende Geometrie
# e00c2267
features-dressup-something-it-was-given-is-gone = Eine ausgewählte Fläche oder Kante existiert nicht mehr.
# 975999e9
features-dressup-sheet-metal = Blech
# 49ac0b6c
features-dressup-on-sheet-metal-a-tool-goes = Bei Blech zum { $tool ->
    [fillet] Verrunden
   *[chamfer] Anfasen
} die kurzen Kanten quer zum Blech auswählen. Entlang der Fläche ließe sich das Blech nicht mehr eben abwickeln.
# b79e617b
features-dressup-that-tool-would-not-stay-square = { $tool ->
    [fillet] Diese Verrundung stünde
    *[chamfer] Diese Fase stünde
} nicht senkrecht zum Blech, sodass der Körper nicht mehr abgewickelt werden könnte
# 63d3cd29
features-dressup-no-radius = kein Radius
# e50ce47e
features-dressup-a-fillets-radius-must-be-more = Der Verrundungsradius muss größer als 0 sein
# b64ce0bc
features-dressup-each-edge-needs-its-radii = Jede Kante braucht einen Radius
# 5b84ee42
features-dressup-it-rounds-no-edges-pick-some = Die zu verrundenden Kanten auswählen
# d0b5b7be
features-dressup-on-sheet-metal-a-fillet-keeps = Bei Blech muss eine Verrundung über ihre ganze Länge denselben Radius haben
# 30014048
features-dressup-does-not-build = konnte nicht aufgebaut werden
# 84b4a5df
features-dressup-the-fillet-could-not-be-built = Die Verrundung konnte nicht aufgebaut werden
# ebab12f8
features-dressup-no-size = keine Größe
# ccb6e9ad
features-dressup-a-chamfers-size-must-be-more = Die Größe der Fase muss größer als 0 sein
# 9b756000
features-dressup-a-chamfers-angle-is-less-than = Der Winkel der Fase muss kleiner als 90° sein
# 6858cf11
features-dressup-it-chamfers-no-edges-pick-some = Die anzufasenden Kanten auswählen
# 04af2199
features-dressup-the-chamfer-could-not-be-built = Die Fase konnte nicht aufgebaut werden
# f7fc4877
features-dressup-no-corner-to-round = keine Ecke zum Verrunden
# f0b27f23
features-dressup-the-faces-meet-smoothly-along-so = An { $edges }{ $on } gehen die Flächen glatt ineinander über. Kanten auswählen, an denen die Flächen in einem Winkel zusammenstoßen.
