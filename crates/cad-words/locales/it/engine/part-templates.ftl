### engine/part-templates.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# cacfb88f
engine-part-templates-this-part-has-no-such-template = Quel template non è più in questa parte
# 84120071
engine-part-templates-name-the-template = Assegna un nome al template
# 1db9cc9e
engine-part-templates-this-part-has-a-template-called = Questa parte ha già un template chiamato { $name }. Usa un altro nome.
# 64c58ffa
engine-part-templates-name-is-used-n-times = 
    { $uses ->
        [one] { $name } è usato una volta in questa parte. Elimina prima quella copia.
       *[other] { $name } è usato { $uses } volte in questa parte. Elimina prima quelle copie.
    }
# 03641fad
engine-part-templates-a-copy-in-sketch-cannot-follow = Una copia in { $sketch } non può seguire la modifica. { UPPER_FIRST($why) }
