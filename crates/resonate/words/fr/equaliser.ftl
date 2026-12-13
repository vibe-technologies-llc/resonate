every-other-device = tout autre périphérique
its-own-curve = sa propre courbe
unreadable = illisible
measured = mesuré
switched = égaliseur : { $state }
on = activé
off = désactivé
own-curve-of = la courbe propre de { $owner }
bound = { $binding } associé à { $sink }
unbound = { $sink } dissocié
shaped-from =
    { $own } façonnée à partir de { $from }, { $bands ->
        [one] { $bands } bande
       *[other] { $bands } bandes
    }
kept-graphic =
    courbe graphique conservée sous le nom { $name }, { $bands ->
        [one] { $bands } bande
       *[other] { $bands } bandes
    } à { $rate }, ajustée de nouveau à la fréquence de chaque flux
kept =
    { $name } conservé, { $bands ->
        [one] { $bands } bande
       *[other] { $bands } bandes
    }
the-layout-file = le fichier { $layout } { $file }
fitted-toward =
    { $bands ->
        [one] { $bands } bande ajustée
       *[other] { $bands } bandes ajustées
    } vers { $target }, écart de { $before } dB avant et de { $after } dB après
shaped-from-told = { $own } façonnée à partir de { $origin } : { $told }
kept-from-told = { $name } conservé à partir de { $origin } : { $told }
what-the-desktop-plays = ce que lit le bureau
the-default-microphone = le microphone par défaut
the-default-output = la sortie par défaut
playing-a-sweep = lecture d’un balayage sur { $through } et écoute de { $heard } pendant { $seconds } s
wrote-the-measurement = mesure écrite dans { $path }
the-sweep = le balayage mesuré
nothing-measured = aucun modèle mesuré ne correspond
no-correction = { $device } : aucune correction disponible
not-fetched = { $device } : impossible de la télécharger
kept-corrections =
    { $kept } { $asked ->
        [one] correction conservée sur { $asked }
       *[other] corrections conservées sur { $asked }
    }
measurement-passed-over =
    { $lines ->
        [one] { $lines } ligne de la mesure a été ignorée
       *[other] { $lines } lignes de la mesure ont été ignorées
    }
replaced = { $name } a déjà été conservé et est remplacé
already-kept = { $name } est déjà conservé et a été ignoré ; --replace le remplace par le nouveau
lines-passed-over =
    { $lines ->
        [one] { $lines } ligne a été ignorée
       *[other] { $lines } lignes ont été ignorées
    }
filters-approximated =
    { $filters ->
        [one] { $filters } filtre indique une pente que cette version traite comme du second ordre
       *[other] { $filters } filtres indiquent une pente que cette version traite comme du second ordre
    }
values-clamped =
    { $values ->
        [one] { $values } valeur hors des limites de cette version a été ramenée à ces limites
       *[other] { $values } valeurs hors des limites de cette version ont été ramenées à ces limites
    }
wrote = { $spoken } écrit dans { $path }
forgot = { $name } oublié
no-profiles = aucun profil n’est conservé dans { $folder }
own-curve-heading = COURBE PROPRE DE
bands-heading = BANDES
preamp-heading = PRÉAMPLI
bound-heading = ASSOCIÉ
yes = oui
profile-heading = PROFIL
bound-to-heading = ASSOCIÉ À
device-heading = PÉRIPHÉRIQUE
nothing-bound = aucun profil n’est associé à un périphérique
bound-but-not-kept = { $spoken } est associé, mais aucun profil de ce nom n’est conservé : la lecture reste neutre
bound-but-unreadable = { $spoken } est associé, mais illisible : la lecture reste neutre
for-sink = pour { $sink } : { $spoken }
preamp = préampli : { $preamp }
fitted-to-graphic = ajusté à une courbe graphique de { $points } points : les bandes ci-dessous en sont l’ajustement à { $rate }, et un flux à une autre fréquence est ajusté de nouveau à la sienne
holds-no-bands = il ne contient aucune bande
type-heading = TYPE
frequency-heading = FRÉQUENCE
gain-heading = GAIN
peak = crête : { $peak } dB
measured-by-heading = MESURÉ PAR
rig-heading = BANC
path-heading = CHEMIN
measurer-missed = { $asked } n’a rien mesuré pour ce modèle : celle de { $chosen } est la mieux classée
sink = sortie :   { $description } ({ $name })
looks-like = ressemble à : { $device }
fetch-it = pour la télécharger :   resonate eq --fetch "{ $device }" --for { $sink }
not-clear-enough = aucun modèle mesuré ne correspond assez nettement à ce nom pour valoir une supposition
