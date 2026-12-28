### engine/part-templates.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# cacfb88f
engine-part-templates-this-part-has-no-such-template = Ce gabarit n'est plus dans cette pièce
# 84120071
engine-part-templates-name-the-template = Nommez le gabarit
# 1db9cc9e
engine-part-templates-this-part-has-a-template-called = Cette pièce a déjà un gabarit appelé { $name }. Utilisez un autre nom.
# 64c58ffa
engine-part-templates-name-is-used-n-times = 
    { $uses ->
        [one] { $name } est utilisé une fois dans cette pièce. Supprimez d'abord cette copie.
       *[other] { $name } est utilisé { $uses } fois dans cette pièce. Supprimez d'abord ces copies.
    }
# 03641fad
engine-part-templates-a-copy-in-sketch-cannot-follow = Une copie dans { $sketch } ne peut pas suivre la modification. { UPPER_FIRST($why) }
