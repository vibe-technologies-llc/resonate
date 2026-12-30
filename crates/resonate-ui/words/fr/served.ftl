back-hint = Revenir à l’endroit d’où ceci a été ouvert
play-hint = Tout lire ici, dans l’ordre
next-hint = Lire ceci ensuite
queue-hint = Ajouter ceci à la fin de la file d’attente
open-hint = Voir ce que le serveur contient ici
play-this-hint = Jouer ceci, et ce qui suit ici
not-played-here-hint = Les morceaux de ce service ne sont pas lus d’ici
keep-hint = Conserver ce morceau dans le dossier de musique
keep-all-hint = Conserver chaque morceau d’ici dans le dossier de musique, sous forme de playlist
ask-again-hint = Interroger de nouveau le serveur
search-placeholder = Chercher sur le serveur, puis appuyez sur Entrée
nothing-here = Rien ici
nothing-listed = Lancez une recherche pour commencer
favourites = Favoris
media-servers = Serveurs multimédias
media-server = Serveur multimédia
folder-on-the-server = Dossier sur le serveur
no-server-answered = Aucun serveur multimédia n’a répondu
no-server-answered-more = Les serveurs multimédias de ce réseau sont recherchés à chaque ouverture de cette page. Vérifiez que le serveur fonctionne et qu’il est sur le même réseau que cet ordinateur.
search-again = Chercher de nouveau
search-again-hint = Chercher de nouveau des serveurs multimédias sur le réseau
search-first = Ce service ne liste rien tant qu’on ne lui demande pas. Cherchez ci-dessus un artiste, un album ou un morceau.
choose-hint = Parcourir ce service
choose-among-hint = Choisissez le service à parcourir
nothing-found = Aucun résultat
asking = Interrogation du serveur…
asking-more = Son contenu s’affiche ici dès qu’il répond.
nothing-found-more = Le service n’a rien pour cette recherche. Essayez d’autres mots.
nothing-here-more = Le service ne contient rien ici.
try-again = Réessayer
play = Lire
keep = Conserver
favourite-unchanged = Impossible de modifier ce favori — { $failure }
unread = Impossible de lire ceci — { $failure }
artists = { $count ->
    [one] { $count } artiste
   *[other] { $count } artistes
}
albums = { $count ->
    [one] { $count } album
   *[other] { $count } albums
}
servers = { $count ->
    [one] { $count } serveur
   *[other] { $count } serveurs
}
folders = { $count ->
    [one] { $count } dossier
   *[other] { $count } dossiers
}
mixes =
    { $count ->
        [one] { $count } mix
       *[other] { $count } mix
    }
songs =
    { $count ->
        [one] { $count } morceau
       *[other] { $count } morceaux
    }
queued-and-playing =
    { $count ->
        [one] { $count } morceau en file d’attente et en lecture
       *[other] { $count } morceaux en file d’attente et en lecture
    }
to-play-next =
    { $count ->
        [one] { $count } morceau à lire ensuite
       *[other] { $count } morceaux à lire ensuite
    }
added-to-the-queue =
    { $count ->
        [one] { $count } morceau ajouté à la file d’attente
       *[other] { $count } morceaux ajoutés à la file d’attente
    }

sign-in-again = Reconnectez-vous à Spotify pour que Resonate puisse modifier votre bibliothèque
sign-in-again-action = Ouvrir les réglages de Spotify
set-up-soloist-to-play = Configurer Soloist pour lire
set-up-soloist-hint = Ouvrir les réglages de Spotify pour configurer Soloist
play-away-hint = Lire ceci sur Spotify
play-next-away-hint = Lire ceci ensuite sur Spotify
queue-away-hint = Ajouter ceci à la fin de la file de Spotify
could-not-play-away = Spotify n’a pas pris cela en compte
add-to-playlist-hint = Ajouter ce morceau à l’une de vos listes de lecture Spotify
new-playlist = Nouvelle liste de lecture…
new-playlist-placeholder = Nommez la nouvelle liste de lecture, puis appuyez sur Entrée
remove-from-playlist-hint = Retirer ce morceau de la liste de lecture
added-to-playlist = Ajouté à { $name }
removed-from-playlist = Retiré de la liste de lecture
could-not-edit-playlist = Impossible de modifier cette liste de lecture — { $failure }
sign-in-again-action-hint = Ouvrir les réglages de Spotify pour se reconnecter
