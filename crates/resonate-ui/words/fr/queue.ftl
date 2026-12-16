remove-hint = Retirer cette ligne de la file d’attente
remove-reached-hint = Retirer de la file d’attente chaque ligne sélectionnée
queued-hint = Mettre chaque ligne de la file d’attente dans une playlist
clear-hint = Retirer chaque ligne de la file d’attente et arrêter
history = Historique
now-playing = Lecture en cours
playing-next = À suivre
continue-playing = Suite de la lecture
empty = La file d’attente est vide.
how-to-fill = Lancez quelque chose depuis Albums ou Pistes, ou ajoutez des lignes avec les marques de file d’attente.
tracks =
    { $count ->
        [one] { $count } piste
       *[other] { $count } pistes
    }
at-least = au moins { $length }
on-row = à la ligne { $row }
waiting = { $count } à suivre
continue-from = Continuer depuis { $device }
continue-from-hint = Lire les { $songs } morceaux que lisait { $device }, à partir de celui en cours
queue = File d’attente
clear = Effacer
save-as-a-playlist = Enregistrer comme playlist
put-back = Rétablir
take-out-again = Retirer de nouveau
took-out =
    { $count ->
        [one] { $count } piste retirée de la file d’attente
       *[other] { $count } pistes retirées de la file d’attente
    }
puts-back =
    Remettre à leur place les dernières lignes retirées de la file d’attente. { $behind ->
        [0] C’est le dernier geste à rétablir
        [one] Un geste de plus reste derrière
       *[other] D’autres gestes restent derrière
    }
takes-out-again =
    Retirer de nouveau de la file d’attente les dernières lignes rétablies. { $behind ->
        [0] C’est le dernier geste à refaire
        [one] Un rétablissement de plus reste derrière
       *[other] D’autres rétablissements restent derrière
    }
suggested-from = Suggestion · { $service }
download-song-hint = Télécharger ce morceau suggéré dans votre bibliothèque
downloaded-song-hint = En attente de téléchargement
download-to-library = Télécharger dans la bibliothèque
mix-in-suggestions = Ajouter des suggestions
mix-in-suggestions-hint = Intercaler des morceaux suggérés en streaming dans la suite de la file d’attente
mixed-in-suggestions =
    { $count ->
        [one] { $count } morceau suggéré ajouté à la file d’attente
       *[other] { $count } morceaux suggérés ajoutés à la file d’attente
    }
no-queue-suggestions = Aucun nouveau morceau suggéré n’a été trouvé pour cette file d’attente

up-next-on-spotify = À suivre sur Spotify
nothing-up-next-on-spotify = Rien n’est en attente après celui-ci sur Spotify.