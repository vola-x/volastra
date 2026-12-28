### gcs/lib.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 499f845d
gcs-lib-the-solver-could-not-find-a = Il risolutore non ha trovato una soluzione: probabilmente l'ultima modifica sovradefinisce lo schizzo.
# c8d8fa98
gcs-lib-relation-cannot-apply-to-what = La relazione { $id } non è valida{ $more ->
        [0] {""}
        [one] {" "}(e un'altra)
       *[other] {" "}(e altre { $more })
    }: { $kind ->
        [coincident] una relazione coincidente richiede due punti.
        [horizontal] una relazione orizzontale richiede una linea o due punti.
        [vertical] una relazione verticale richiede una linea o due punti.
        [parallel] una relazione parallela richiede due linee.
        [perpendicular] una relazione perpendicolare richiede due linee, una linea e un arco o un cerchio, oppure un punto e una curva, lontano da un centro.
        [tangent] una relazione tangente richiede due curve, oppure un punto e una curva, lontano da un centro.
        [collinear] una relazione collineare richiede due linee.
        [concentric] una relazione concentrica richiede due archi, cerchi o ellissi, scelti dai bordi o dai centri.
        [curvature] una curvatura uguale richiede l'estremità di una curva e l'estremità o il bordo di un'altra, di una linea solo con una spline.
        [flow] un flusso richiede l'estremità di una curva e l'estremità o il bordo di un'altra, in uno schizzo 3D.
        [on-plane] una relazione sul piano richiede un punto o una curva e un piano, in uno schizzo 3D.
        [equal] una relazione uguale richiede due linee, due archi o cerchi, oppure due ellissi.
        [midpoint] una relazione punto medio richiede un punto e una linea.
        [symmetric] una relazione simmetrica richiede due punti e la linea o il punto tra di essi.
        [point-on-curve] un punto sulla curva richiede un punto e una curva; due punti si uniscono con coincidente.
        [fix] una relazione fissa richiede una curva.
        [pattern] la copia di una ripetizione richiede una curva, la sua copia dello stesso tipo e una linea o un arco di passo.
        [offset] un offset richiede una curva e il suo offset (di una linea una linea, di un arco un arco, di una spline o di un'ellisse una spline), oppure un angolo e il suo raccordo.
        [distance] una distanza richiede una linea o un arco, due punti, un punto e una curva, oppure due bordi circolari.
        [distance-x] una distanza orizzontale richiede una linea, un punto o due punti.
        [distance-y] una distanza verticale richiede una linea, un punto o due punti.
        [radius] un raggio richiede un arco o un cerchio.
        [diameter] un diametro richiede un arco o un cerchio, oppure un punto e una linea d'asse.
        [angle] un angolo richiede una linea o un arco, due linee oppure le estremità di due linee.
       *[internal-alignment] la relazione propria di una curva richiede ciò che la curva mostra.
    }
