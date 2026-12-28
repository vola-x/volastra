### gcs/lib.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 499f845d
gcs-lib-the-solver-could-not-find-a = Le solveur n'a pas trouvé de solution ; la dernière modification surcontraint probablement l'esquisse.
# c8d8fa98
gcs-lib-relation-cannot-apply-to-what = La relation { $id } n'est pas valide{ $more ->
        [0] {""}
        [one] {" "}(et une autre)
       *[other] {" "}(et { $more } autres)
    } : { $kind ->
        [coincident] une relation de coïncidence nécessite deux points.
        [horizontal] une relation horizontale nécessite une ligne ou deux points.
        [vertical] une relation verticale nécessite une ligne ou deux points.
        [parallel] une relation de parallélisme nécessite deux lignes.
        [perpendicular] une relation de perpendicularité nécessite deux lignes, une ligne et un arc ou un cercle, ou un point et une courbe, le point n'étant pas un centre.
        [tangent] une relation de tangence nécessite deux courbes, ou un point et une courbe, le point n'étant pas un centre.
        [collinear] une relation de colinéarité nécessite deux lignes.
        [concentric] une relation de concentricité nécessite deux arcs, cercles ou ellipses, désignés par leur contour ou leur centre.
        [curvature] une courbure égale nécessite l'extrémité d'une courbe et l'extrémité ou le bord d'une autre, avec une ligne uniquement si l'autre est une spline.
        [flow] un flux nécessite l'extrémité d'une courbe et l'extrémité ou le bord d'une autre, dans une esquisse 3D.
        [on-plane] une relation Sur le plan nécessite un point ou une courbe et un plan, dans une esquisse 3D.
        [equal] une relation d'égalité nécessite deux lignes, deux arcs ou cercles, ou deux ellipses.
        [midpoint] une relation de milieu nécessite un point et une ligne.
        [symmetric] une relation de symétrie nécessite deux points et la ligne ou le point situé entre eux.
        [point-on-curve] un point sur une courbe nécessite un point et une courbe ; deux points se réunissent par une relation de coïncidence.
        [fix] une relation Fixer nécessite une courbe.
        [pattern] la copie d'une répétition nécessite une courbe, sa copie de même type, et une ligne ou un arc de pas.
        [offset] un décalage nécessite une courbe et son décalage (une ligne pour une ligne, un arc pour un arc, une spline pour une spline ou une ellipse), ou un coin et son arrondi.
        [distance] une distance nécessite une ligne ou un arc, deux points, un point et une courbe, ou deux bords circulaires.
        [distance-x] une distance horizontale nécessite une ligne, un point ou deux points.
        [distance-y] une distance verticale nécessite une ligne, un point ou deux points.
        [radius] un rayon nécessite un arc ou un cercle.
        [diameter] un diamètre nécessite un arc ou un cercle, ou un point et une ligne d'axe.
        [angle] un angle nécessite une ligne ou un arc, deux lignes, ou les extrémités de deux lignes.
       *[internal-alignment] la relation propre d'une courbe nécessite ce que la courbe affiche.
    }
