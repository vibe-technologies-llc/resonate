picker-label = Ajouter à une playlist
share-with-people = Partager avec d’autres personnes…
pick-hint = Ajouter à cette playlist
new-hint = Créer une playlist et lui donner un nom
play-hint = Lire cette playlist dans l’ordre depuis le début
shuffle-hint = Lire cette playlist en ordre aléatoire
no-file-picker = Impossible d’ouvrir le sélecteur de fichiers
next-hint = Écouter ceci juste après la piste en cours
queue-hint = Mettre ceci en file d’attente après ce qui y est déjà, avant la suite de ce qui est en cours
playlist-next-hint = Écouter cette playlist juste après la piste en cours
playlist-queue-hint = Mettre cette playlist en file d’attente après ce qui y est déjà, avant la suite de ce qui est en cours
rename-hint = Donner un autre nom à cette playlist
refresh-hint = La relire maintenant depuis son lien : une playlist synchronisée reprend les morceaux et l’ordre du service, une playlist importée une seule fois ne gagne que ce qui lui manque, et les morceaux que vous n’avez pas sont téléchargés
pin-hint = Garder cette playlist en haut de la liste, quel que soit l’ordre choisi, et dans la barre latérale
unpin-hint = Laisser cette playlist à la place que lui donne l’ordre
discard-hint = Oublier cette playlist. Les fichiers restent où ils sont
back-hint = Retour à toutes les playlists
import-hint = Importer des playlists depuis des fichiers M3U, PLS ou XSPF
tidy-hint = Retirer les lignes dont les fichiers ont disparu et les lignes répétées, en gardant la première de chaque fichier
sort-hint = Trier toutes les lignes d’un coup plutôt que de les déplacer une à une, ou garder la liste dans cet ordre. Une ligne qu’aucune analyse n’a vue va à la fin, sauf par nom de fichier, qui lit le chemin de chaque ligne
once-hint = Trier les lignes maintenant, et laisser une ligne ajoutée plus tard à la fin
always-hint = Garder la liste dans cet ordre, pour qu’une ligne ajoutée plus tard se place selon l’ordre plutôt qu’à la fin
narrowed-hint = Une recherche filtre cette playlist : les lignes voisines ne sont pas là pour y déplacer une ligne ; effacez la recherche pour trier de nouveau à la main. Lire, Lire ensuite, Ajouter à la file d’attente et Retirer l’affichage portent sur les lignes affichées ; Trier, Nettoyer et Exporter portent sur toute la playlist, si peu qu’en laisse la recherche à l’écran
kept-hint = Cette playlist est maintenue triée : une ligne se place selon l’ordre plutôt que là où elle est déposée. Appuyez sur Trier pour choisir un autre ordre, ou revenir à l’ordre manuel
fills-itself-hint = Cette playlist est une recherche : elle contient tout ce que la bibliothèque y fait correspondre en ce moment, et aucune ligne ne s’y déplace ni ne s’y retire. Appuyez pour modifier ce qu’elle cherche
save-search-hint = Garder cette recherche comme une playlist qui se remplit à mesure que la bibliothèque grandit
add-hint = Mettre cette piste dans une playlist
add-reached-hint = Mettre chaque ligne sélectionnée dans une playlist
add-songs-hint = Choisir des morceaux de la bibliothèque à ajouter à cette playlist
add-song-hint = Ajouter cette piste à la playlist
finish-adding-hint = Revenir à la playlist
open-hint = Ouvrir cette playlist
more-hint = Mettre en file d’attente, renommer, dupliquer, exporter ou supprimer cette playlist
drop-shown-hint = Retirer de la playlist chaque ligne affichée ici. Les lignes que la recherche ne retient pas restent, et les fichiers restent où ils sont
remove-hint = Retirer cette ligne de la playlist
remove-reached-hint = Retirer de la playlist chaque ligne sélectionnée
search-order-hint = L’ordre dans lequel cette recherche trie ses lignes
grid-hint = Afficher les playlists en grille de pochettes, comme les albums
list-hint = Afficher les playlists en liste, avec la fréquence et la date de leur dernière écoute
just-once = Juste une fois
from-now-on = À partir de maintenant
no-playlists-match = Aucune playlist ne correspond
none-named-that = Aucune playlist ne porte ce nom. Une playlist ne répond à une recherche que par son nom.
no-playlists-yet = Pas encore de playlists
how-to-start = Créez-en une ici, importez-en une d’un autre lecteur, ou appuyez sur + sur n’importe quelle piste ou ligne de la file d’attente.
new-playlist = Nouvelle playlist
import = Importer
grid = Grille
list = Liste
playlists = Playlists
name-it = Lui donner un nom
name-this-search = Nommer cette recherche
change-this-search = Modifier cette recherche
rename-it = La renommer
order = Ordre
rows = Lignes
no-songs-match = Aucun morceau ne correspond
nothing-here-matches = Rien dans cette playlist ne correspond à la recherche.
nothing-matches-yet = Rien ne correspond pour l’instant
nothing-matches-the-search-yet = Rien dans la bibliothèque ne correspond à cette recherche. Elle se remplit à mesure que la bibliothèque grandit, ou sa recherche peut être changée.
edit-search = Modifier la recherche
this-playlist-is-empty = Cette playlist est vide
how-to-fill = Choisissez des morceaux dans la bibliothèque, ou appuyez sur + sur n’importe quelle piste ou ligne de la file d’attente.
add-songs = Ajouter des morceaux
fills-itself = se remplit d’une recherche
kept-in-order = maintenue triée
narrowed-by-the-search = filtrée par la recherche
saved-search = Recherche enregistrée
playlist = Playlist
play = Lire
shuffle = Lecture aléatoire
drop-shown = Retirer l’affichage
all-playlists = all-playlists
keep-this-order = Garder cet ordre
or-a-new-one = Ou une nouvelle
a-new-one = Nouvelle playlist
undo = Annuler
redo = Refaire
shared = Partagée
followed = Suivie
pinned = Épinglées
search = Rechercher
kept = Conservés
stop-keeping-its-songs = Ne plus garder ses morceaux ici
keep-its-songs-here = Garder ses morceaux ici
songs-no-longer-fetched = Ses morceaux ne sont plus récupérés automatiquement
songs-fetched = Ses morceaux sont récupérés depuis vos autres appareils quand ils sont en ligne
copy-into = { $count ->
    [one] Copier cette piste dans
   *[other] Copier { $count } pistes dans
}
add-to =
    { $count ->
        [one] Ajouter cette piste à
       *[other] Ajouter { $count } pistes à
    }
playlists-counted =
    { $count ->
        [one] { $count } playlist
       *[other] { $count } playlists
    }
cap-is-none-of-these = La limite est de { $count } lignes, qui ne figure pas parmi celles-ci.
unnamed = playlist { $id }
keep-in-step = Synchroniser avec { $service }
keep-in-step-hint = Importée une fois depuis { $service }. La synchroniser : relire le lien toutes les six heures tant que la fenêtre est ouverte, en reprenant les morceaux et l’ordre de { $service } et en retirant ce qui y a été retiré
in-step = Synchronisée avec { $service }
in-step-hint = Synchronisée avec { $service }, relue toutes les six heures. Appuyez pour la laisser telle quelle désormais
shared-about = Partagée · { $about }
followed-about = Suivie · { $about }
made-and-last-played = Créée { $made } · dernière écoute { $played }
made-and-never-played = Créée { $made } · jamais écoutée
tracks =
    { $count ->
        [one] { $count } piste
       *[other] { $count } pistes
    }
tracks-played = { $tracks } · écoutée { $played }
fetch-missing = Récupérer { $missing } morceaux manquants depuis { $device }
on-their-way = Les morceaux arrivent depuis { $device }
imported-from = importée depuis { $service }
kept-in-step-with = synchronisée avec { $service }
undo-started = Retirer de nouveau { $name }, comme si elle n’avait jamais été créée
undo-renamed = La renommer de nouveau { $name }
undo-revised = Rétablir la recherche dont { $name } se remplissait
undo-discarded = Rétablir { $name }, avec tout ce qu’elle contenait
undo-added = Retirer de { $name } ce que cette modification y a ajouté
undo-removed = Remettre dans { $name } ce que cette modification en a retiré
undo-moved = Remettre les lignes de { $name } dans leur ordre précédent
undo-refreshed = Rétablir les lignes de { $name } d’avant son actualisation depuis son lien
redo-started = Recréer { $name }, avec tout ce qu’elle contenait
redo-renamed = La renommer de nouveau { $name }
redo-revised = Rétablir la recherche donnée à { $name }
redo-discarded = Retirer de nouveau { $name }, avec tout ce qu’elle contient
redo-added = Remettre dans { $name } ce que cette modification y avait ajouté
redo-removed = Retirer de nouveau de { $name } ce que cette modification en avait retiré
redo-moved = Remettre les lignes de { $name } dans l’ordre laissé par cette modification
redo-refreshed = Actualiser de nouveau { $name } depuis son lien, comme lors de l’actualisation
made-by-a-model = Un modèle a fait cette modification, dans une session à côté de la fenêtre.{" "}
puts-back =
    { $doing }. { $made-by }Annuler — { $keys }. Chaque appui annule une modification de plus. { $behind ->
        [0] C’est la dernière à annuler
        [one] Une étape de plus reste derrière
       *[other] { $behind } étapes de plus restent derrière
    }
does-again =
    { $doing }. { $made-by }Rétablir — { $keys }. Chaque appui rétablit une modification de plus. { $behind ->
        [0] C’est la dernière à rétablir
        [one] Une étape de plus reste derrière
       *[other] { $behind } étapes de plus restent derrière
    }
no-cap = Sans limite
shown-of = { $shown } pistes sur { $count }
