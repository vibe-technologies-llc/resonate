signed-in = connecté à Spotify ; le jeton de renouvellement est conservé dans { $settings }
follow-or-move = `resonate spotify --follow` synchronise les playlists du compte, `resonate spotify --move` les copie une fois
signed-out =
    déconnecté de Spotify ; plus rien n’est demandé au compte, et { $playlists ->
        [one] { $playlists } playlist garde ses lignes sans plus le suivre
       *[other] { $playlists } playlists gardent leurs lignes sans plus le suivre
    }
open-to-sign-in = ouvrez cette adresse pour vous connecter à Spotify, avec { $redirect } parmi les URI de redirection de l’application :
