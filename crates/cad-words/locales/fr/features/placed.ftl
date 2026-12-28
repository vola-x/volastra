### features/placed.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 90b093bc
features-placed-that-face-is-not-flat-pick = Cette face n'est pas plane. Sélectionnez une face plane ou un plan.
# 61856ce8
features-placed-that-face-cannot-take-a-sketch = Impossible de placer une esquisse sur cette face : { $e }
# 0772866b
features-placed-the-face-it-is-on = La face qui la porte
# ab3dac53
features-placed-the-face-it-is-on-is = La face d'appui n'existe plus
# b6a9d87a
features-placed-the-face-it-is-on-was = La face d'appui a été divisée en faces qui ne sont pas dans un même plan
# 5309ae55
features-placed-it = La géométrie référencée
# 852261b0
features-placed-the-plane-this-sketch-is-on = Le plan de cette esquisse a échoué ou n'existe plus. L'esquisse reste où elle était, mais ne suit plus le plan.
# f5b7deda
features-placed-the-face-this-sketch-is-on = La face qui porte cette esquisse n'existe plus – l'esquisse reste où elle était et ne suivra pas le modèle.
# e75f6113
features-placed-missing-geometry = géométrie manquante
# 2f93222b
features-placed-the-plane-it-is-on-did = Le plan d'appui a échoué ou n'existe plus
# ef0fc947
features-placed-the-body-it-is-on-is = Le corps d'appui vient plus loin dans l'arbre
# 440868ac
features-placed-links-lost = { $how ->
    [turned] { $n ->
        [one] Une partie du modèle liée à cette esquisse ne s'y projette plus comme avant, vue depuis son plan actuel
       *[other] { $n } parties du modèle liées à cette esquisse ne s'y projettent plus comme avant, vues depuis son plan actuel
    }
    [cross] { $n ->
        [one] Une partie du modèle liée à cette esquisse ne traverse plus le plan de l'esquisse
       *[other] { $n } parties du modèle liées à cette esquisse ne traversent plus le plan de l'esquisse
    }
    [gone] { $n ->
        [one] Une partie du modèle liée à cette esquisse n'existe plus
       *[other] { $n } parties du modèle liées à cette esquisse n'existent plus
    }
    [mixed] { $n } parties du modèle liées à cette esquisse n'existent plus, ne traversent plus son plan ou ne s'y projettent plus comme avant
   *[some] { $n } parties du modèle liées à cette esquisse n'existent plus ou ne traversent plus son plan
} – ces liens sont maintenant rompus et ne se mettront plus à jour.
