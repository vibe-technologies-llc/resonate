signed-in = connecté à Spotify ; le jeton de renouvellement est conservé dans { $settings }
follow-or-move = `resonate spotify --follow` synchronise les playlists du compte, `resonate spotify --move` les copie une fois
signed-out =
    déconnecté de Spotify ; plus rien n’est demandé au compte, et { $playlists ->
        [one] { $playlists } playlist garde ses lignes sans plus le suivre
       *[other] { $playlists } playlists gardent leurs lignes sans plus le suivre
    }
open-to-sign-in = ouvrez cette adresse pour vous connecter à Spotify, avec { $redirect } parmi les URI de redirection de l’application :
soloist-fetched = Soloist { $build } récupéré ; il expire le { $expires }
pair-in-spotify = ouvrez Spotify sur n’importe quel appareil et choisissez « { $device } » dans sa liste d’appareils
soloist-paired = appairé ; Soloist est prêt
now-playing = { $title } de { $artist }
now-playing-alone = { $title }
status-build = Soloist { $build } expire le { $expires }
status-not-fetched = aucun Soloist n’est encore ici ; `resonate spotify --fetch-soloist` le récupère
status-stopped = Soloist est arrêté
status-starting = Soloist démarre
status-pairing = Soloist attend d’être appairé
status-ready = Soloist est prêt
status-expired = Soloist a expiré ; `resonate spotify --fetch-soloist` en récupère un plus récent
status-failed = Soloist n’a pas pu rester en marche
status-device = l’appareil s’appelle « { $device } »
status-playback-granted = l’autorisation du compte permet la lecture
status-playback-not-granted = l’autorisation du compte ne permet pas la lecture ; `resonate spotify` permet de se reconnecter
