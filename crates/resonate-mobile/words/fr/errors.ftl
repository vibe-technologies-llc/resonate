store = Le catalogue de documents n’a pas pu être { $op } : { $source }
no-provider = Aucun fournisseur de téléchargement n’est configuré
not-found = Aucun fournisseur n’avait ce morceau
unreachable = { $provider } est injoignable
provider-away = { $provider } n’a pas répondu à temps
provider-refused = { $provider } a rejeté la demande ({ $status })
account-refused = { $provider } n’a pas accepté le compte (erreur { NUMBER($code, useGrouping: "false") })
provider-untrusted = { $provider } présente un certificat auquel ce téléphone ne fait pas confiance
provider-misaddressed = { $provider } ne se trouve pas à cette adresse
provider-unreadable = { $provider } a renvoyé une réponse illisible
sign-in-lapsed = La connexion à { $provider } a expiré avant d’être validée
sign-in-denied = La connexion à { $provider } a été refusée
download-io = Le téléchargement n’a pas pu être { $op }
download-cancelled = Le téléchargement a été annulé
download-expired = L’offre de téléchargement a expiré ; relancez la recherche
unknown-download = Aucun téléchargement ne porte ce numéro
download-too-large = Le fichier téléchargé dépasse la limite de huit Gio
output-unavailable = cette sortie audio n’est pas disponible
renderers-unreachable = Ce téléphone ne peut pas lire vers les lecteurs réseau
renderer-search = Impossible de chercher des lecteurs sur le réseau
renderer-address = Aucun lecteur réseau n’est joignable à cette adresse
receiver-search = Impossible de chercher des récepteurs Cast sur le réseau
receiver-address = Aucun récepteur Cast n’est joignable à cette adresse ou sous ce nom
receiver-unreached = Ce récepteur Cast est injoignable
no-turn-to-read = Le catalogue était trop occupé pour répondre en { $seconds ->
    [one] { $seconds } seconde
   *[other] { $seconds } secondes
}
catalog-not-offered = Le catalogue n’a pas pu être proposé sur le réseau
unknown-renderer = Ce lecteur réseau n’est plus sur le réseau
renderer-in-use = Ce lecteur réseau est en cours de lecture ; arrêtez-le avant de tester ce qu’il sait lire
renderer-unlearnt = Ce lecteur réseau n’a pas pu être testé
receiver-unlearnt = Ce récepteur Cast n’a pas pu être testé
invalid-descriptor = le descripteur de destination est invalide
wrong-song = Le fichier téléchargé n’est pas le morceau demandé : sa durée diffère
equaliser = le profil d’égaliseur n’a pas pu être lu
unknown-target = Aucune cible intégrée ne s’appelle { $name }
unknown-account = ce service ne reconnaît pas le compte
analysis = l’analyse audio a échoué
lyrics = les paroles n’ont pas pu être lues
lyrics-too-large = Les paroles dépassent un Mio ({ $bytes ->
        [one] { $bytes } octet
       *[other] { $bytes } octets
    })
clip-too-long = L’extrait dure plus de trente secondes ({ $samples ->
        [one] { $samples } échantillon
       *[other] { $samples } échantillons
    })
no-local-matches = aucun de ces enregistrements n’a pu être associé à la bibliothèque locale
not-a-playlist-link = Ce n’est pas un lien vers une playlist sur Spotify, Deezer, Apple Music, TIDAL, YouTube ou ListenBrainz
no-playlist-link = Cette playlist n’a pas été importée depuis un lien
not-a-profile-link = Ce n’est pas un lien vers un profil Deezer
no-profile-at-the-link = Ce profil est privé, ou ne montre aucune playlist
not-signed-in-to-spotify = Aucun compte Spotify n’est connecté
no-spotify-client = Indiquez d’abord l’identifiant client de votre application Spotify
spotify-sign-in-lapsed = Spotify ne connaît plus ce compte : reconnectez-vous
spotify-sign-in = La connexion à Spotify n’a pas abouti : { $failure }
unreadable-playlist-link = Le lien d’où vient cette playlist ne peut plus être lu
playlist-file-too-large = Le fichier de playlist dépasse huit Mio ({ $bytes ->
        [one] { $bytes } octet
       *[other] { $bytes } octets
    })
playlist-file-empty = Le fichier de playlist ne contient aucun morceau
playlist-file-unwritten = La playlist n’a pas pu être écrite dans un fichier
invalid-wanted-song = un enregistrement conservé doit avoir un titre
online-off = Les fonctions en ligne sont désactivées. Activez-les dans les Paramètres.
lookups-held-by-the-meter = La connexion est limitée, donc aucune recherche n’a été faite. Autorisez les recherches sur connexion limitée dans les Paramètres.
no-served-server = Aucun service de lecture n’est configuré
heard = L’extrait n’a pas pu être identifié : { $source }
invalid-playlist-name = un nom de playlist doit faire entre un et 255 octets
duplicate-playlist-name = une autre playlist a déjà ce nom
unknown-playlist = la playlist n’existe plus
playlist-changed = la playlist a changé ; actualisez-la avant de la modifier
playlist-followed = cette playlist est suivie : seules les personnes qui la modifient peuvent la changer
not-a-list = Une recherche enregistrée se remplit d’elle-même ; ses morceaux ne peuvent être ni ajoutés, ni retirés, ni déplacés
not-a-saved-search = Une playlist de morceaux n’a pas de recherche à modifier
invalid-picture = l’image n’est pas prise en charge ou est trop grande
invalid-uri = l’URI du document n’est pas prise en charge
catalog-version = la version { $found } du catalogue de documents est plus récente que ce que prend en charge cette version
unknown-track = la piste demandée n’est pas dans la bibliothèque
too-many-bands = Un égaliseur contient au plus { $most } bandes, et non { $found }
band-frequency = La bande { $band } doit se situer entre { $lowest } Hz et { $highest } kHz, et non à { $hertz } Hz
band-gain = La bande { $band } peut accentuer ou atténuer d’au plus { $most } dB, et non de { $decibels } dB
band-q = Le Q de la bande { $band } doit être compris entre { $least } et { $most }, et non valoir { $q }
band-channels = La bande { $band } ne s’applique à aucun canal
preamp-range = Le préampli peut monter ou baisser d’au plus { $most } dB, et non de { $decibels } dB
profile-too-loud = Ce profil monte le son jusqu’à { $peak } dB, au-delà des { $most } dB qu’un profil peut atteindre
listening-test-trials = Un test d’écoute compte de 1 à { $most } essais, et non { $trials }
listening-test-nothing-to-test = La courbe n’a ni bandes ni préampli : il n’y a rien à comparer à son contournement
listening-test-levels = La courbe ne peut pas être alignée en niveau sur son contournement, l’écart étant de { $millibels ->
        [one] { $millibels } millième
       *[other] { $millibels } millièmes
    } de décibel : elle n’est donc pas testée
listening-test-finished = Ce test d’écoute n’a plus d’essai en attente de réponse
buffer-range = une durée de tampon de { $milliseconds } ms est hors de la plage de 50 à 2000 ms
no-lab-scenes = cette version ne contient aucune scène de laboratoire
no-such-scene = aucune scène de laboratoire ne s’appelle { $asked }
scene-unbuilt = la scène de laboratoire { $scene } n’a pas pu être construite
closed = le lecteur a été fermé
no-zone = Il n’y a pas de zone { $zone }
zone-unnamed = Une zone doit avoir un nom
first-zone-stays = La première zone reste
speed-out-of-range = Une vitesse va de { $slowest }× à { $fastest }× celle du morceau, et non { $rate }×
unknown-queue-row = aucune ligne de la file d’attente n’a l’identifiant { $queue_id }
queue-row-out-of-range = la ligne { $row } est hors d’une file d’attente de { $rows }
sync = La synchronisation des appareils n’a pas pu { $op }
sync-off = La synchronisation des appareils est désactivée. Activez-la dans Appareils.
no-pairing-code = La synchronisation des appareils attend qu’un code d’appairage soit enregistré sur cet appareil.
unknown-sync-device = aucun appareil synchronisé ne porte ce nom
nothing-handed-off = cet appareil ne lit rien de ce qui est présent ici
unknown-received-song = ce morceau venu d’un autre appareil n’est plus en attente
received = Le morceau venu d’un autre appareil n’a pas pu être { $op }
musicbrainz-copy-not-removed = La copie de MusicBrainz n’a pas pu être retirée : { $source }
musicbrainz-copy-removal-not-kept = La copie de MusicBrainz a été retirée, mais ce téléphone n’a pas pu noter qu’elle ne doit plus être récupérée : { $source }
sync-certificate = Ce fichier n’est pas un certificat auquel cet appareil peut faire confiance : { $source }
sync-certificate-file = Le certificat du serveur n’a pas pu être { $op }
layout-unreadable = Le modèle de rangement est illisible : { $source }
recompress-staging = La copie recompressée n’a pas pu être créée : { $source }
recompress-failed = Le morceau n’a pas pu être recompressé : { $source }
unknown-recompress-stage = Cette copie recompressée n’est plus conservée
recompress-not-written = Le morceau occupe { $written } octets là où sa copie recompressée en occupe { $staged } : la copie n’a donc pas été retenue
tags-unwritable = Les tags de ce type de fichier ne peuvent pas être écrits
tags-unconfirmed = Le fichier ne s’est pas relu avec les tags écrits
tags-document = Le fichier du morceau n’a pas pu être { $op }
tags-unrestored = Le fichier du morceau a été endommagé par une écriture ratée et n’a pas pu être rétabli ; son original est conservé dans { $kept }
tag-number = Un numéro de piste ou de disque doit être un nombre entier supérieur à zéro
no-lyrics-kept = Aucune parole n’est conservée pour ce morceau
lyrics-cannot-stand-beside = Le dossier d’où vient ce morceau ne permet pas d’écrire un fichier de paroles à côté
lyrics-unsaved = Les paroles n’ont pas pu être enregistrées à côté du morceau
lyrics-document = Le fichier de paroles à côté du morceau n’a pas pu être { $op }
lyrics-document-unread = Le fichier de paroles à côté du morceau n’a pas pu être lu
sheet-read = lu
sheet-made = créé
sheet-opened = ouvert
sheet-written = écrit
impulse-extension = Un fichier de correction de pièce doit être un fichier audio
impulse-too-large = Le fichier de correction de pièce dépasse ce qu’un téléphone conserve
impulse-not-staged = Aucun fichier de correction de pièce n’est en préparation
no-impulse = Le fichier ne contient aucune réponse utilisable pour la correction de pièce
impulse-pair = Les réponses des deux enceintes ne forment pas une paire : { $source }
impulse-file = Le fichier de correction de pièce n’a pas pu être { $op }
folder = le dossier d’application n’a pas pu être créé
store-created = créé
store-opened = ouvert
store-laid-out = organisé
store-read = lu
store-written = écrit
download-opened = ouvert
download-read = lu
download-written = écrit
download-finished = terminé
rewrite-copied-aside = copié à part pour être modifié
rewrite-recorded = consigné pour pouvoir être rétabli
rewrite-opened = ouvert en écriture
rewrite-written = écrit
rewrite-read-back = relu
sync-start = démarrer
sync-mint = créer un nouveau code d’appairage
sync-read-code = lire ce code d’appairage
sync-missing = lister les morceaux qui manquent à cet appareil
sync-keep = conserver vos modifications
sync-handoffs = lire ce que lisent les autres appareils
sync-forget = oublier cet appareil
received-opened = ouvert
received-copied = copié
received-finished = terminé
impulse-kept = conservé
impulse-found = trouvé
impulse-removed = supprimé
quick-connect-off = Quick Connect est désactivé sur ce serveur : connectez-vous avec le mot de passe
sign-in-cancelled = La connexion a été annulée
history-file = Le fichier d’historique d’écoute n’a pas pu être { $op }
history-file-read = lu
history-file-written = écrit
no-history-user = Indiquez l’utilisateur { $service ->
        [lastfm] Last.fm
       *[listenbrainz] ListenBrainz
    } dont importer les écoutes, ou enregistrez d’abord un compte pour ce service
no-lastfm-application = Indiquez d’abord la clé d’API et le secret partagé de votre application Last.fm
lossy-for-a-replacement = Le fichier téléchargé est avec perte, alors qu’une copie sans perte était demandée comme version de meilleure qualité
not-a-variant = Cette copie n’est pas conservée comme version de ce morceau

explore-already-held = Ce morceau est déjà dans votre bibliothèque.
on-the-air = Cette station s’écoute uniquement en flux et ne peut pas être téléchargée
station-silent = La station n’avait rien à diffuser pour l’instant
