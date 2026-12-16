no-device-waiting = Aucune enceinte ni aucun casque pour la lecture — elle reprendra dès qu’il y en aura un
device-stopped-waiting = Le périphérique audio a cessé de lire — la lecture reprendra dès qu’il y en aura un
title-unreadable = Impossible de trouver « { $title } » — il a peut-être été déplacé ou supprimé
title-unsupported = « { $title } » est dans un format que Resonate ne sait pas lire
title-damaged = Impossible de lire « { $title } » — le fichier semble endommagé
title-cannot-seek = Impossible de se déplacer dans « { $title } »
song-unopened = Ce morceau n’a pas pu être ouvert
song-cannot-seek = Impossible de se déplacer dans ce morceau
nothing-playing = Rien n’est en cours de lecture
nothing-queued = La file d’attente est vide
nothing-to-audition = Lancez d’abord un morceau : le test s’écoute sur le morceau en cours, et un flux DSD transmis tel quel ne peut pas être commuté
arms-alike = A et B sonneraient de la même façon sur ce flux : il n’y a rien à distinguer
levels-unmeasured = A et B n’ont pas pu être mesurés l’un par rapport à l’autre : le test ne peut pas aligner leurs niveaux
levels-too-far-apart = Les volumes sonores de A et de B sont trop différents pour être alignés : le test ne peut pas aligner leurs niveaux
file-unreadable = Le fichier audio n’a pas pu être trouvé ou lu
file-unsupported = Le fichier audio est dans un format que Resonate ne sait pas lire
file-damaged = Le fichier audio semble endommagé
file-cannot-seek = Impossible de se déplacer dans le fichier audio
lookup-unreachable = Le service en ligne est resté injoignable pour { $asked }
lookup-offline = Les fonctions en ligne sont désactivées : rien n’a été demandé au sujet de { $asked }
lookup-metered = La connexion est limitée : rien n’a été demandé au sujet de { $asked }
lookup-refused = Le service en ligne a refusé la demande de { $asked } ({ $status })
lookup-unreadable = La réponse du service en ligne au sujet de { $asked } n’a pas pu être lue
lookup-too-large = La réponse du service en ligne au sujet de { $asked } était trop volumineuse pour être lue
lookup-refused-in-a-row =
    Le service en ligne a refusé { $refusals ->
        [one] { $refusals } demande
       *[other] { $refusals } demandes
    } d’affilée, la dernière pour { $asked }
lookup-failed = La recherche en ligne de { $asked } a échoué
measurement-too-large = Le fichier { $file } dépasse { $mebibytes } Mio
measurement-no-points = Aucune ligne du fichier { $file } ne se lit comme une fréquence et un niveau
measurement-too-few-points =
    Le fichier { $file } contient { $found ->
        [one] { $found } point
       *[other] { $found } points
    }, alors qu’une réponse en exige au moins { $least }
measurement-misses-the-mid-band = Le fichier { $file } couvre de { $lowest } Hz à { $highest } Hz et doit couvrir la plage de 500 Hz à 2 kHz
measurement-nothing-to-correct = La mesure s’écarte de moins de { $off_by } dB de la cible : il n’y a rien à corriger
measurement-unreadable = Le fichier { $file } n’a pas pu être lu
sweep-band = Un balayage jusqu’à 20 kHz exige une fréquence d’échantillonnage supérieure à 40 kHz, et celle-ci est de { $rate }
sweep-heard-too-short =
    L’enregistrement contenait { $heard ->
        [one] { $heard } trame
       *[other] { $heard } trames
    } alors que le balayage seul en durait { $played } : il a été coupé trop tôt
sweep-heard-too-long = L’enregistrement du balayage était trop long pour être mesuré
sweep-nothing-heard = Rien du balayage n’a été capté : montez le volume ou rapprochez le microphone
sweep-lost-in-noise = Le balayage n’a pas pu être distingué du bruit ambiant : faites le silence dans la pièce, montez le volume ou rapprochez le microphone
sweep-unmeasured = Le balayage n’a pas pu être mesuré
no-device = Aucune enceinte ni aucun casque pour la lecture
device-gone = Le périphérique audio a été débranché ou éteint
sound-server = Contact perdu avec le système audio — nouvelle tentative
device-refused = Le périphérique audio refuse le format de ce morceau
queue-moved = La file d’attente a changé avant que cela ne se produise
player-stopped = Le lecteur ne répond plus — redémarrez Resonate
unreadable = Un morceau est introuvable
unsupported = Un morceau est dans un format que Resonate ne sait pas lire
damaged = Un morceau n’a pas pu être lu
held-by-another-zone = Une autre zone utilise ce périphérique en bit-perfect
zone-refused = Cette zone n’existe plus
not-handed-over = L’autre zone n’a pas pris le relais de la lecture
nothing-to-compare = Les deux versions du test d’écoute sont indiscernables ici
loop-too-short = Une boucle doit durer au moins un dixième de seconde
no-loop = Aucune boucle à déplacer
history-line =
    La ligne { NUMBER($line, useGrouping: "false") } du fichier n’est pas une écoute au format de ListenBrainz : { $fault ->
        [not-utf8] ce n’est pas du texte
        [not-json] ce n’est pas du JSON
        [not-an-object] ce n’est pas un objet JSON
        [no-moment] elle n’indique pas quand l’écoute a eu lieu
       *[no-track-metadata] elle n’indique aucun morceau
    }
history-unkept = L’historique d’écoute n’a pas pu être lu ou écrit dans le catalogue de documents
