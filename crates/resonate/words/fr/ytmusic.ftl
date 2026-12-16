queued = { $title } est en file d’attente
already-held = { $title } est déjà présent, rien n’a été mis en file
list-kept =
    { $name } : { $queued ->
        [one] { $queued } morceau mis en file
       *[other] { $queued } morceaux mis en file
    }, { $held ->
        [one] { $held } déjà présent
       *[other] { $held } déjà présents
    }
left-out =
    { $held }, { $untitled ->
        [one] { $untitled } morceau ignoré faute de titre
       *[other] { $untitled } morceaux ignorés faute de titre
    }
walked = arrivés { $landed } | disparus { $gone } | non conservés { $unkept }
premium = Formats Premium disponibles
without-premium = connecté, mais ce compte n’a pas accès aux formats Premium
not-signed-in = non connecté
tool-missing = yt-dlp n’a pas pu être lancé ; il s’installe séparément
check-song-gone = le morceau utilisé pour cette vérification a quitté YouTube, impossible de conclure
could-not-check = YouTube n’a pas pu être interrogé pour l’instant ; réessayez dans un moment
window-open = une fenêtre est ouverte sur la page de connexion de Google : connectez-vous-y ; elle se fermera d’elle-même une fois YouTube Music atteint
signed-in = connecté à YouTube Music ; youtube-music-cookies désigne désormais les cookies de la fenêtre
signed-out = déconnecté de YouTube Music : les cookies et le profil de la fenêtre ont été supprimés, et youtube-music-cookies avec eux
window-forgotten = les cookies et le profil de la fenêtre de connexion ont été supprimés ; youtube-music-cookies désigne autre chose et reste inchangé
