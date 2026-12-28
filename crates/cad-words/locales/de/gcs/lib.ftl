### gcs/lib.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 499f845d
gcs-lib-the-solver-could-not-find-a = Der Solver hat keine Lösung gefunden; wahrscheinlich überbestimmt die letzte Änderung die Skizze.
# c8d8fa98
gcs-lib-relation-cannot-apply-to-what = Die Beziehung { $id } ist nicht gültig{ $more ->
        [0] {""}
        [one] {" "}(und eine weitere)
       *[other] {" "}(und { $more } weitere)
    }: { $kind ->
        [coincident] „Deckungsgleich“ braucht zwei Punkte.
        [horizontal] „Horizontal“ braucht eine Linie oder zwei Punkte.
        [vertical] „Vertikal“ braucht eine Linie oder zwei Punkte.
        [parallel] „Parallel“ braucht zwei Linien.
        [perpendicular] „Senkrecht“ braucht zwei Linien, eine Linie und einen Bogen oder Kreis oder einen Punkt und eine Kurve, nicht an einem Mittelpunkt.
        [tangent] „Tangential“ braucht zwei Kurven oder einen Punkt und eine Kurve, nicht an einem Mittelpunkt.
        [collinear] „Kollinear“ braucht zwei Linien.
        [concentric] „Konzentrisch“ braucht zwei Bögen, Kreise oder Ellipsen, gewählt an Kante oder Mittelpunkt.
        [curvature] „Gleiche Krümmung“ braucht das Ende einer Kurve und das Ende oder die Kante einer anderen, bei einer Linie nur mit einem Spline.
        [flow] „Fluss“ braucht das Ende einer Kurve und das Ende oder die Kante einer anderen, in einer 3D-Skizze.
        [on-plane] „Auf Ebene“ braucht einen Punkt oder eine Kurve und eine Ebene, in einer 3D-Skizze.
        [equal] „Gleich“ braucht zwei Linien, zwei Bögen oder Kreise oder zwei Ellipsen.
        [midpoint] „Mitte“ braucht einen Punkt und eine Linie.
        [symmetric] „Symmetrisch“ braucht zwei Punkte und die Linie oder den Punkt dazwischen.
        [point-on-curve] „Punkt auf Element“ braucht einen Punkt und eine Kurve; zwei Punkte werden mit „Deckungsgleich“ vereint.
        [fix] „Fixieren“ braucht eine Kurve.
        [pattern] Die Kopie eines Musters braucht eine Kurve, ihre Kopie derselben Art und eine Schrittlinie oder einen Schrittbogen.
        [offset] Ein Versatz braucht eine Kurve und ihren Versatz (bei einer Linie eine Linie, bei einem Bogen einen Bogen, bei Spline oder Ellipse einen Spline) oder eine Ecke und ihre Rundung.
        [distance] Ein Abstand braucht eine Linie oder einen Bogen, zwei Punkte, einen Punkt und eine Kurve oder zwei Kreisränder.
        [distance-x] Ein horizontaler Abstand braucht eine Linie, einen Punkt oder zwei Punkte.
        [distance-y] Ein vertikaler Abstand braucht eine Linie, einen Punkt oder zwei Punkte.
        [radius] Ein Radius braucht einen Bogen oder Kreis.
        [diameter] Ein Durchmesser braucht einen Bogen oder Kreis oder einen Punkt und eine Mittellinie.
        [angle] Ein Winkel braucht eine Linie oder einen Bogen, zwei Linien oder die Enden zweier Linien.
       *[internal-alignment] Die eigene Beziehung einer Kurve braucht das, was ihre Kurve zeigt.
    }
