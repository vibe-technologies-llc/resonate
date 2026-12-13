this-devices-own-curve = La courbe propre de ce périphérique
every-other-devices-own-curve = La courbe propre de tout autre périphérique
own-curve-file = courbe propre.txt
measurement-lines-passed-over =
    { $lines ->
        [one] {" "}; { $lines } ligne de la mesure a été ignorée
       *[other] {" "}; { $lines } lignes de la mesure ont été ignorées
    }
fitted =
    { $name } conservé, { $bands ->
        [one] { $bands } bande ajustée
       *[other] { $bands } bandes ajustées
    } vers { $aimed_at } : écart de { $before } dB avant et de { $after } dB après
measured = mesuré
measurement-stopped = La mesure a été arrêtée ; rien n’a été conservé
nothing-heard = Rien n’a été capté — vérifiez que le microphone est activé et que la sortie est audible
no-output-for-the-sweep = La sortie qui doit lire le balayage est introuvable
sweep-lost-in-noise = Le microphone a capté la pièce, mais aucun balayage au-dessus de son bruit — faites le silence dans la pièce, montez le volume ou rapprochez le microphone
sweep-unheard = Impossible de lire le balayage et de le capter
fit-that-measurement = ajuster cette mesure
lines-passed-over =
    { $count ->
        [one] {" "}; { $count } ligne que cette version ne lit pas a été ignorée
       *[other] {" "}; { $count } lignes que cette version ne lit pas ont été ignorées
    }
rolloffs-approximated =
    { $count ->
        [one] {" "}; { $count } filtre indique une pente lue comme du second ordre
       *[other] {" "}; { $count } filtres indiquent une pente lue comme du second ordre
    }
values-clamped =
    { $count ->
        [one] {" "}; { $count } valeur hors limites a été ramenée à ses limites
       *[other] {" "}; { $count } valeurs hors limites ont été ramenées à leurs limites
    }
bound-but-not-kept = { $curve } est associé mais n’est pas conservé ici : la lecture reste neutre
read-that-profile = lire ce profil
save-the-curve = enregistrer la courbe
carry-the-curve = reporter la courbe sur le périphérique renommé
bands-at-most = une courbe contient au plus { $most } bandes
kept-graphic =
    courbe graphique conservée sous le nom { $name }, ajustée à { $bands ->
        [one] { $bands } bande
       *[other] { $bands } bandes
    } ici et de nouveau à la fréquence de chaque flux
kept-with-bands =
    { $name } conservé, { $bands ->
        [one] { $bands } bande
       *[other] { $bands } bandes
    }
import-that-profile = importer ce profil
wrote-out = { $name } exporté
export-the-profile = exporter le profil
kept-the-curve-as = Courbe conservée sous le nom { $name }
keep-as-a-profile = conserver la courbe comme profil
discarded = { $name } supprimé
discarded-the-own-curve = Courbe propre du périphérique supprimée
discard-that-curve = supprimer cette courbe
read-the-catalogue = lire le catalogue AutoEq
kept-from-autoeq =
    { $name } conservé, { $bands ->
        [one] { $bands } bande
       *[other] { $bands } bandes
    }
no-autoeq-measurement = AutoEq n’a aucune mesure pour ce modèle
frequency-refused = une bande se situe entre 1 Hz et 40 kHz
gain-refused = le gain d’une bande se situe entre -40 et +40 dB
q-refused = un Q se situe entre 0,10 et 40,00
lift-refused = la courbe relèverait le son au-delà de { $most } dB ; ajustez le préampli pour faire de la place
