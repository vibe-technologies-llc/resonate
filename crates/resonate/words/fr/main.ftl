cover-art = pochette
taken-away = (retiré)
rating = note
unknown = inconnu
none = aucune
the-network = le réseau
a-device = un périphérique
the-graph = le graphe
nothing-plugged-in = { $port } (rien n’est branché)
plugged-in = { $port } (branché)
volume-in-software = { $port }, volume logiciel
volume-on-the-hardware = { $port }, volume matériel
volume-always-on-the-device = { $port }, volume toujours géré par le périphérique
heard-at = { $port } à { $level }
muted = { $port }, en sourdine
scanned = découverts { $discovered } | ajoutés { $added } | mis à jour { $updated } | déplacés { $moved } | retirés { $removed } | échecs { $failed }
cancelled = annulé
carrying-on = reprise de la recherche qu’une exécution précédente a laissée inachevée
stopped-unreached = arrêté : la référence est restée injoignable pendant la demande de { $asked }
stopped-refused-in-a-row = arrêté : la référence a refusé à répétition, la dernière fois pour { $asked }
stopped-offline = arrêté : le mode en ligne est désactivé
stopped-metered = arrêté : la connexion est limitée, et enrich-on-metered est désactivé
nothing-asked = rien n’a été demandé
asked-release = une parution
asked-find-release = une recherche de parution
asked-recording = un enregistrement
asked-isrc = un enregistrement par son ISRC
asked-find-recording = une recherche d’enregistrement
asked-release-group = un groupe de parutions
asked-find-release-group = une recherche de groupe de parutions
asked-artist = un artiste
asked-find-artist = une recherche d’artiste
asked-release-groups-of-artist = les parutions d’un artiste
asked-releases-of-group = les éditions d’une parution
asked-releases-of-artist = les éditions d’un artiste
asked-cover = une pochette
asked-portrait = un portrait
asked-biography = une biographie d’artiste
asked-lyrics = paroles
asked-devices = les modèles mesurés
asked-correction = une correction mesurée
asked-recognise = une reconnaissance
asked-submit = un envoi de ce qui a été entendu
asked-love = un favori signalé à un service d’écoute
asked-token = une vérification du jeton d’un service d’écoute
asked-history = une page de l’historique d’un service d’écoute
asked-stream-link = une recherche des services où une piste est disponible en streaming
asked-follow-link = ce que désigne un lien
asked-share-file = un envoi de fichier public
asked-latest-release = la dernière version de Resonate
asked-spotify-account = une connexion au compte Spotify
nothing-wanted = rien n’est demandé
held = présent
gave-up =
    abandon après { $tries ->
        [one] { $tries } essai
       *[other] { $tries } essais
    }
again-in = { $standing }, nouvel essai dans { $left }
due-again = { $standing }, à réessayer
offered = proposé
due = à essayer
unanswered = sans réponse
no-match = aucune correspondance ({ $misses } sur { $tries })
lasting-minutes = { $minutes } min
lasting-hours = { $hours } h
lasting-hours-and-minutes = { $hours } h { $minutes } min
read-the-rest =
    { $releases ->
        [one] { $releases } parution de plus lue
       *[other] { $releases } parutions de plus lues
    } dans la discographie de { $artist }
dismissed-beside = écartés : { $dismissed }, --bring-back les fait réapparaître
brought-back =
    réapparition de { $tracks ->
        [one] { $tracks } piste écartée
       *[other] { $tracks } pistes écartées
    } et de { $releases ->
        [one] { $releases } parution écartée
       *[other] { $releases } parutions écartées
    }
nothing-missing = rien ne manque
nothing-of-missing = rien ne manque de { $artist }
missing-across =
    { $tracks ->
        [one] { $tracks } piste manquante
       *[other] { $tracks } pistes manquantes
    } sur { $albums ->
        [one] { $albums } album
       *[other] { $albums } albums
    } · { $releases ->
        [one] { $releases } parution absente
       *[other] { $releases } parutions absentes
    }
tracks-missing = PISTES MANQUANTES
every-track-held = chaque piste de parution que connaît le catalogue est présente
releases-not-held = PARUTIONS ABSENTES
every-release-held = chaque parution d’un artiste de la bibliothèque est présente
credits-unread =
    MusicBrainz crédite { $artist } sur { $groups ->
        [one] { $groups } autre groupe de parutions, non lu
       *[other] { $groups } autres groupes de parutions, non lus
    }
yes = oui
no-provider = aucun fournisseur n’est enregistré
polled = demandées { $asked } | proposées { $offered } | conservées { $kept } | non conservées { $unkept } | sans résultat { $nothing } | refusées { $refused } | en retard { $late }
forgot = { $root } oublié
forgot-delivered = livraison { $path } oubliée
forgot-gone =
    { $tracks ->
        [one] { $tracks } piste disparue de { $folder } oubliée
       *[other] { $tracks } pistes disparues de { $folder } oubliées
    }
forgot-nothing = { $path } n’était ni une racine de bibliothèque, ni une piste livrée, ni un dossier contenant une piste disparue
copies = { $copy } est une copie de { $kept }
differs = { $path } est numéroté comme une copie mais diffère : il reste
to-fold =
    { $copies ->
        [one] { $copies } copie à fusionner
       *[other] { $copies } copies à fusionner
    } ; --apply les fusionne
folded =
    { $copies ->
        [one] { $copies } copie fusionnée et envoyée à la corbeille
       *[other] { $copies } copies fusionnées et envoyées à la corbeille
    }
trash-refused =
    { $kept ->
        [one] { $kept } refusé par la corbeille, il reste
       *[other] { $kept } refusés par la corbeille, ils restent
    }
changed-since-found = { $path } a changé depuis qu’il a été trouvé : il reste
left-beside = { $path } reste en place, la corbeille l’a refusé
plays =
    { $plays ->
        [one] { $plays } écoute
       *[other] { $plays } écoutes
    }
favourite-plays = favori · { $plays }
not-favourite-plays = pas en favori · { $plays }
nothing-to-tag = rien à taguer
lyric-lines = { $count ->
    [one] une ligne de paroles
   *[other] { $count } lignes de paroles
}
sheet-track = piste { $number } { $field }
written = écrits { $written } | champs { $fields } | images { $pictures } | notes { $ratings }
would-write = à écrire { $written } | champs { $fields } | images { $pictures } | notes { $ratings }
tagged = { $written } | déjà à jour { $unchanged } | ignorés { $passed } | parcourus { $walked }
nothing-written = rien n’a été écrit ; ajoutez --apply pour l’effectuer
nothing-to-put-back = aucune exécution appliquée n’est conservée à annuler
nothing-to-organise = rien à ranger
moved = déplacés { $moved }
folders-pruned = dossiers supprimés { $folders }
would-move = à déplacer { $moved }
folders-to-empty = dossiers à vider { $folders }
organised = { $moved } | en place { $unchanged } | non identifiés { $unidentified } | en conflit { $collided } | échecs { $failed } | { $folders }
nothing-moved = rien n’a été déplacé ; ajoutez --apply pour l’effectuer
refused-with = { $standing } : { $why } { $with }
refused-kind = { $standing } : { $why } ({ $kind })
refused = { $standing } : { $why }
unidentified = rien n’indique d’album sous lequel le ranger
loose = il atterrirait en vrac à la racine
collided = il entrerait en conflit avec
shares-a-sheet = il serait séparé d’un autre fichier désigné par
named-from-above = il est découpé par une feuille d’un dossier parent,
out-of-reach = son chemin dépasserait la longueur qu’accepte Windows
source-gone = il n’est plus là où l’indique le catalogue
unmoved = le volume a refusé le déplacement
explain-source = source : { $spec }
explain-dsd = dsd : { $rate } ({ $hertz } Hz, 1 bit)
explain-sink = sortie : { $description } ({ $name })
explain-output = flux : { $stream } [{ $mode }]
explain-words = échantillons : proposés en { $offered } ; le périphérique indique { $named }
explain-remix = remix : { $from } -> { $to }
explain-remix-folded = remix : { $from } -> { $folded } -> { $to }
explain-resample = rééchantillonnage : { $from } -> { $to } [{ $quality }, phase { $phase }]
explain-eq =
    eq : { $bands ->
        [one] { $bands } bande
       *[other] { $bands } bandes
    }, crête { $peak } dB, préampli { $preamp }
explain-eq-unbound = eq : activé, mais rien de ce qui est associé à ce périphérique ne modifie le son
explain-room = pièce : { $taps } coefficients par canal sur { $channels } canaux, mesurée à { $rate }
found-as-it-plays = trouvé à la lecture
studied-at = analysé à { $kilohertz } kHz
explain-restore = restauration : { $restoration }, encodé en { $tuning }, son mur { $wall }
explain-sing-along = karaoké : centre retiré au-dessus de { $hertz } Hz, graves conservés en dessous
explain-crossfeed = crossfeed : { $crossfeed }
explain-balance = balance : { $side ->
    [left] { $percent } % à gauche
   *[right] { $percent } % à droite
}
explain-swap = canaux : gauche et droite inversés
explain-polarity = polarité : { $channels ->
    [left] gauche inversée
    [right] droite inversée
   *[both] les deux canaux inversés
}
explain-guard = protection : crêtes vraies maintenues sous -0,1 dBTP
explain-dither = dither : vers { $depth } [{ $shaping }]
explain-dop = dop : { $reading }
quality-low-latency = faible latence
quality-balanced = équilibrée
quality-high = élevée
quality-very-high = très élevée
phase-linear = linéaire
phase-intermediate = intermédiaire
phase-minimum = minimale
tuning-mp3 = MP3
tuning-aac = AAC
tuning-vorbis = Vorbis
shaping-flat = plat
shaping-lipshitz = lipshitz
shaping-threshold = threshold
above-nyquist = { $bands ->
    [one] { $bands } bande est au-dessus du Nyquist de la sortie et n’est pas appliquée
   *[other] { $bands } bandes sont au-dessus du Nyquist de la sortie et ne sont pas appliquées
}
dop-packed = empaqueté dans du PCM, intact
dop-off = décimé en PCM ; dop est désactivé
dop-inexact = décimé en PCM ; la sortie n’accepte pas exactement la porteuse
dop-gain = décimé en PCM ; un étage de gain réécrirait les marqueurs
a-list-kept-in = une liste triée { $order }
a-list = une liste
itself-with = elle-même, { $text }
itself = elle-même
in-order = par { $order }
in-reverse-order = par { $order }, inversé
by-album = album
by-artist = artiste
by-title = titre
by-length = durée
by-file-name = nom du fichier
renamed = { $name } s’appelle désormais { $into }
exported =
    { $rows ->
        [one] { $rows } ligne de { $name } écrite dans { $path } au format { $format }
       *[other] { $rows } lignes de { $name } écrites dans { $path } au format { $format }
    }
back-in-hand = { $name } est de nouveau ordonnée à la main, et une ligne ajoutée va à la fin
holds-nothing = { $name } ne contient rien à lire
copied =
    { $copied ->
        [one] { $copied } ligne de { $name } copiée dans { $target }, qui en contient désormais { $held }
       *[other] { $copied } lignes de { $name } copiées dans { $target }, qui en contient désormais { $held }
    }
query-revised = { $name } se remplit désormais{ $matching } et en contient { $held }
query-saved = { $name } se remplit{ $matching } et en contient { $held }
reads-as = lu comme { $reads }
whatever-matches = de tout ce qui correspond à { $text }
the-whole-library = de toute la bibliothèque
added = { $added } ajoutés à { $name }, qui en contient désormais { $held }
imported = { $name } : { $format } lu en { $encoding }, { $added } ajoutés ; elle en contient désormais { $held }
already-in-order = { $name } était déjà dans cet ordre
reordered =
    { $moved ->
        [one] { $moved } ligne de { $name } déplacée dans cet ordre
       *[other] { $moved } lignes de { $name } déplacées dans cet ordre
    }
kept-already = { $name } est maintenue triée { $order }, et l’était déjà
now-kept =
    { $moved ->
        [one] { $name } est maintenue triée { $order }, et { $moved } ligne a été déplacée
       *[other] { $name } est maintenue triée { $order }, et { $moved } lignes ont été déplacées
    }
all-there = chaque ligne de { $name } désigne toujours un fichier présent
tidied =
    { $dropped ->
        [one] { $dropped } ligne de { $name } retirée, son fichier ayant disparu
       *[other] { $dropped } lignes de { $name } retirées, leurs fichiers ayant disparu
    }
none-doubled = chaque ligne de { $name } désigne un fichier qu’aucune autre ne désigne
folded-doubles =
    { $dropped ->
        [one] { $dropped } ligne en double de { $name } fusionnée avec celle qui la précède
       *[other] { $dropped } lignes en double de { $name } fusionnées avec celles qui les précèdent
    }
pinned = { $name } est épinglée et figure en haut de la liste
unpinned = { $name } n’est plus épinglée et reprend sa place dans l’ordre de la liste
discarded-search = { $name } supprimée, avec la recherche qui la remplissait
discarded-empty = { $name } supprimée ; elle était vide
discarded =
    { $held ->
        [one] { $name } supprimée, avec la ligne qu’elle contenait ; le fichier reste où il est
       *[other] { $name } supprimée, avec les { $held } lignes qu’elle contenait ; les fichiers restent où ils sont
    }
none-match = rien dans { $name } ne correspond à { $text } : aucune ligne n’a été retirée
took-out =
    { $dropped ->
        [one] { $dropped } ligne correspondant à { $text } retirée de { $name }
       *[other] { $dropped } lignes correspondant à { $text } retirées de { $name }
    }
already-in-it =
    { $already ->
        [one] { $already } y figurait déjà
       *[other] { $already } y figuraient déjà
    }
passed-over = { $passed } ignorés, ne désignant aucun fichier local
fell-short =
    { $short ->
        [one] la feuille annonçait { $short } ligne qu’elle ne contenait pas
       *[other] la feuille annonçait { $short } lignes qu’elle ne contenait pas
    }
not-on-disk =
    { $missing ->
        [one] { $missing } désigne un fichier absent
       *[other] { $missing } désignent des fichiers absents
    }
queued-onto = { $queued } mis en file sur { $player }
moving-to = déplacement de ce que lit { $player } vers la zone { $zone }
no-player = aucun lecteur de cette version n’est lancé
nothing-queued = rien n’est en file d’attente sur { $player }
now-playing-playlist = { $player } lit { $playlist }
in-the-background = lecture en arrière-plan : aucune touche n’est lue ; fg ou une interruption l’arrêtent
unknown-key = touche inconnue { $key } ; ? pour l’aide
started = début    { $track }
finished = fin      { $track }
output = sortie   { $stream } [{ $mode }] sur { $sink }
underrun = underrun { $missing } trames manquantes
failed = échec de { $track }
waits = { $track } attend un périphérique
rejected = { $command } refusé
untuned = la fenêtre déjà ouverte n’a pas pris en compte les réglages donnés pour cette exécution
handed = transmis à la fenêtre déjà ouverte sous { $window }
output-bit-perfect = bit-perfect
output-repacked = réempaqueté
output-dithered = avec dither
output-converted = converti
