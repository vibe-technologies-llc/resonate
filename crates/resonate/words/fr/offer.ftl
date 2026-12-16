offering = Catalogue proposé sur le réseau depuis le port { $port } sous { $udn }
holds =
    Il contient { $songs ->
        [one] { $songs } morceau
       *[other] { $songs } morceaux
    }, { $albums ->
        [one] { $albums } album
       *[other] { $albums } albums
    }, { $artists ->
        [one] { $artists } artiste
       *[other] { $artists } artistes
    } et { $playlists ->
        [one] { $playlists } playlist
       *[other] { $playlists } playlists
    }
stopped = Le catalogue n’est plus proposé
