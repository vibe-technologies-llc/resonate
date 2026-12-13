joins = Cet appareil rejoint les appareils de { $code }
left = Cet appareil a quitté ses appareils ; un nouveau code d’appairage sera créé à la prochaine synchronisation
forgotten = { $device } ne figure plus dans la liste de vos appareils
pairing-code = Code d’appairage
server = Serveur
no-server = aucun, appareils de ce réseau seulement
standing = Statut
on-this-network = sur ce réseau
online = en ligne
away = absent
this-device = { $where }, cet appareil
lacks-nothing = Il ne manque rien à { $playlist } que { $from } puisse envoyer
came-from =
    { $landed } sur { $missing ->
        [one] { $missing } morceau reçu
       *[other] { $missing } morceaux reçus
    } de { $from }
fetch-already-held =
    { $count ->
        [one] { $count } morceau était déjà là
       *[other] { $count } morceaux étaient déjà là
    }
fetch-claimed =
    { $count ->
        [one] { $count } morceau était déjà en cours de récupération par un autre transfert
       *[other] { $count } morceaux étaient déjà en cours de récupération par un autre transfert
    }
fetch-unreachable =
    { $count ->
        [one] { $from } est resté injoignable pour { $count } morceau
       *[other] { $from } est resté injoignable pour { $count } morceaux
    }
fetch-failed =
    { $count ->
        [one] { $count } morceau n’est pas arrivé
       *[other] { $count } morceaux ne sont pas arrivés
    }
fetch-unanswered =
    { $count ->
        [one] { $count } morceau n’a pas reçu de réponse à temps
       *[other] { $count } morceaux n’ont pas reçu de réponse à temps
    }
zone = Zone
state = État
playing = Lecture
volume = Volume
percent = { $percent } %
queue = File d’attente
songs =
    { $songs ->
        [one] { $songs } morceau
       *[other] { $songs } morceaux
    }
billed = { $title } — { $artist }
idle = inactif
playing-now = en lecture
paused = en pause
stopped = arrêté
connecting = connexion en cours
connected = connecté
unreachable = le serveur est injoignable
refused = le serveur a refusé cet appareil
nearby = synchronisation avec les appareils de ce réseau
