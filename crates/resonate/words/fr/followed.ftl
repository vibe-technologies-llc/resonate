started-from = { $name } : créée depuis { $service }, { $kept }
read-from = { $name } : lue depuis { $service }, { $kept }
followed-on = { $name } : suivie sur { $service }
moved-once-on = { $name } : transférée une fois dans Resonate, et plus suivie sur { $service }
let-go =
    { $playlists ->
        [one] { $playlists } playlist abandonnée
       *[other] { $playlists } playlists abandonnées
    }
deleted-there =
    { $playlists ->
        [one] { $playlists } playlist supprimée là-bas
       *[other] { $playlists } playlists supprimées là-bas
    }
unread = { $playlists ->
    [one] { $playlists } playlist non lue
   *[other] { $playlists } playlists non lues
}
none-in-step = aucune playlist n’est synchronisée avec un lien ; `resonate import <LINK> --upkeep in-step` en synchronise une
spotify-not-signed-in = le compte Spotify est suivi, mais vous n’y êtes pas connecté ; `resonate spotify` vous y connecte
its-link = son lien
was-already = { $name } était déjà { $kept }
in-step-now = { $name } est désormais synchronisée avec { $link }
left-as-it-stands = { $name } est laissée en l’état, et { $link } n’est plus relu de lui-même
no-longer-follows = { $name } ne suit plus de lien ; ses lignes restent
came-from-no-link = { $name } ne provient d’aucun lien
came-from = { $service }, { $upkeep }
once = une fois
in-step = synchronisée
names-no-playlist = { $name } : { $service } ne désigne plus aucune playlist ; ses lignes restent telles quelles
read-again = { $name } : relue depuis { $service }, { $moved }
imported-once = importée une fois
kept-in-step = synchronisée
nothing-to-add = rien à ajouter
added =
    { $songs ->
        [one] { $songs } morceau ajouté
       *[other] { $songs } morceaux ajoutés
    }
took-out =
    { $songs ->
        [one] { $songs } morceau retiré
       *[other] { $songs } morceaux retirés
    }
added-and-took-out =
    { $added ->
        [one] { $added } morceau ajouté
       *[other] { $added } morceaux ajoutés
    } et { $removed ->
        [one] { $removed } retiré
       *[other] { $removed } retirés
    }
wanted =
    { $songs ->
        [one] { $songs } morceau absent de la bibliothèque demandé
       *[other] { $songs } morceaux absents de la bibliothèque demandés
    }, que `resonate poll` récupère
not-wanted =
    { $songs ->
        [one] { $songs } morceau n’a pas pu être demandé
       *[other] { $songs } morceaux n’ont pas pu être demandés
    }
unnamed =
    { $songs ->
        [one] { $songs } morceau ne désigne rien que MusicBrainz connaisse
       *[other] { $songs } morceaux ne désignent rien que MusicBrainz connaisse
    }
profile-not-read-again = { $page } : impossible de relire depuis { $service } : { $error }
playlist-not-read-again = { $name } : impossible de relire depuis { $service } : { $error }
