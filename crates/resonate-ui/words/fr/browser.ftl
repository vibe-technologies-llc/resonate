add-a-folder = Ajoutez un dossier de musique dans les Paramètres pour l’analyser.
add-songs = Commencer votre bibliothèque
add-songs-more = Choisissez le dossier de musique principal : les morceaux que vous faites glisser sur la fenêtre y sont copiés, et son contenu actuel est analysé.
choose-primary-hint = Ouvrir le sélecteur de dossier et faire du dossier choisi le dossier de musique principal
drop-songs-more = Faites glisser des morceaux sur la fenêtre, ou placez-les dans le dossier de musique principal, pour remplir la bibliothèque.
library-unreadable = La bibliothèque n’a pas pu être lue
library-unreadable-more = Le journal indique ce qui a échoué à la lecture du catalogue.
nothing-held-matches = Rien dans votre bibliothèque ne correspond à cette recherche.
several = Artistes divers
forget-the-match = Pas ce disque
other-pressings = Autres éditions
other-pressings-hint = Lister chaque édition de ce disque que connaît MusicBrainz, et choisir celle qui correspond à ces fichiers
asking-for-pressings = Demande des éditions à MusicBrainz…
no-pressings = MusicBrainz n’a indiqué aucune édition
find-the-record = Trouver le disque
find-the-record-hint = Demander à MusicBrainz les parutions nommées comme cet album, et choisir celle qui correspond à ces fichiers
asking-for-releases = Demande à MusicBrainz des parutions de ce nom…
no-releases = MusicBrainz n’a indiqué aucune parution de ce nom
take-the-pressing-hint = Associer cette édition à l’album à la place de celle utilisée
pressing-in-use-hint = L’édition actuellement associée à l’album
forget-the-match-hint = La recherche a choisi la mauvaise parution : l’oublier, et ne plus jamais la reprendre pour cet album
forget-the-match-armed = Appuyez de nouveau pour oublier la correspondance
forget-the-match-armed-hint = Retire la parution, ses lignes et ce qu’elle reliait ; la prochaine recherche interroge de nouveau sans elle
order-hint = Choisir l’ordre de cette liste
play-all-hint = Lire chaque piste listée ici dans l’ordre, à la place de la file d’attente
shuffle-all-hint = Lire chaque piste listée ici dans un ordre aléatoire
open-album-hint = Voir les pistes de cet album
open-artist-hint = Voir toutes les pistes de cet artiste
instead-hint = Chercher plutôt l’orthographe que connaît le catalogue
sung-hint = Chercher ces mots dans les paroles, dans l’ordre où ils ont été tapés
want-hint = Marquer cette piste comme demandée, pour qu’un fournisseur puisse être sollicité
unwant-hint = Ne plus demander cette piste
dismiss-missing-hint = Retirer cette piste de la liste Manquants, et ne plus la demander si elle l’était
want-found-hint = Télécharger ce morceau : sa parution est ajoutée au catalogue et les fournisseurs sont sollicités. Clic droit pour choisir la parution
fetch-found-hint = Télécharger ce morceau : sa parution est ajoutée au catalogue et les fournisseurs sont sollicités dès maintenant, la barre latérale suivant la progression
opening = Ouverture…
open-artist-found-hint = Ouvrir cet artiste pour voir ses parutions et télécharger les morceaux voulus
not-in-the-library = pas dans votre bibliothèque
open-album-not-held-hint = Ouvrir cet album pour voir ses morceaux et télécharger ceux que vous voulez
get-album-rest-hint = Demander aux fournisseurs chaque piste manquante de cet album
fetch-found-again-hint = Demander de nouveau ce morceau aux fournisseurs
place-on = Placer sur une parution…
look-it-up = Enrichir ce morceau
read-the-rest = Lire le reste
read-the-rest-hint = Demander à MusicBrainz les parutions au-delà du premier millier où cet artiste est crédité
nothing-places-it = Rien n’a identifié cette piste : elle n’est encore rattachée à aucune parution
unheld-hint = Voir ce que cet artiste a sorti et que la bibliothèque n’a pas
record-hint = À propos de ce disque
genres-hint = Genres
favour-hint = Ajouter aux favoris
unfavour-hint = Retirer des favoris
add-songs-label = Ajouter des morceaux
no-albums-match = Aucun album ne correspond
no-albums-yet = Pas encore d’albums
albums = Albums
set-primary-folder = Définir le dossier principal…
no-artists-match = Aucun artiste ne correspond
no-artists-yet = Pas encore d’artistes
artists = Artistes
no-tracks-yet = Pas encore de pistes
no-tracks-match = Aucune piste ne correspond.
list = Liste
grid = Grille
all-tracks = Toutes les pistes
done = Terminé
save-this-search = Enregistrer cette recherche
album = Album
artist = Artiste
tracks = Pistes
in-use = Utilisée
play = Lire
shuffle = Lecture aléatoire
artists-list-hint = Afficher les artistes en liste, avec un petit portrait à côté de chaque nom
artists-grid-hint = Afficher les artistes en grille de grands portraits, comme les albums
find-the-releases-it-is-on = trouver les parutions où elle figure
released = Sortie
format = Format
label = Label
catalogue-number = Numéro de catalogue
barcode = Code-barres
country = Pays
kind = Type
about-this-record = À propos de ce disque
genres = Genres
on = Sur
all-lossless = tous sans perte
albums-counted = { $count ->
    [one] { $count } album
   *[other] { $count } albums
}
artists-counted = { $count ->
    [one] { $count } artiste
   *[other] { $count } artistes
}
tracks-counted =
    { $count ->
        [one] { $count } piste
       *[other] { $count } pistes
    }
plays-counted =
    { $count ->
        [one] { $count } écoute
       *[other] { $count } écoutes
    }
did-you-mean = Vous vouliez dire { $instead } ?
sung-in =
    Chanté dans { $count ->
        [one] { $count } piste
       *[other] { $count } pistes
    }
songs-not-held =
    Absents de votre bibliothèque · { $count ->
        [one] { $count } morceau
       *[other] { $count } morceaux
    } · appuyez sur l’un d’eux pour le télécharger
add-songs-to = Ajouter des morceaux à { $playlist }
choose-tracks-to-add-to = Choisissez des pistes à ajouter à { $playlist }
unnamed-album = album { $id }
releases-not-held =
    { $count ->
        [one] { $count } parution absente
       *[other] { $count } parutions absentes
    }
releases-not-held-more-unread =
    { $count ->
        [one] { $count } parution absente
       *[other] { $count } parutions absentes
    }, { $unread } autres non lues
pressings = Éditions · { $count }
and-more = et { $count } de plus
undated = non daté
pressing-tracks = { $count } pistes
releases-not-in-your-library =
    Absentes de votre bibliothèque · { $count ->
        [one] { $count } parution
       *[other] { $count } parutions
    }
disc-named = Disque { $disc } · { $named }
disc = Disque { $disc }
discs = { $count } disques
on-services = Sur{"\u00A0"}
open-on = Ouvrir sur { $service }
unnamed-artist = artiste { $id }
lossless = { $count } sans perte
shown = { $named } · { $drawn } affichés
way-back-hint = Revenir à l’endroit d’où ceci a été ouvert — { $keys }
narrow-by-the-search = Filtrer par « { $words } »
narrow-by-the-search-hint = N’afficher sur cette page que ce qui correspond à la recherche
show-the-whole-page = Tout afficher
show-the-whole-page-hint = Ne plus filtrer cette page par la recherche ; la recherche garde ses mots
refresh-what-was-fetched = Effacer et récupérer à nouveau
overview = Aperçu
discography = Discographie
most-listened = Les plus écoutés
top-tracks = Pistes phares
show-more = Afficher plus
show-less = Afficher moins
show-more-hint = Afficher jusqu’à dix pistes phares de cet artiste
show-less-hint = N’afficher que les cinq premières pistes
see-all-tracks = Tout voir ({ $count })
see-all-tracks-hint = Passer à la liste complète des pistes de cet artiste
see-all-discography = Tout voir
see-all-discography-hint = Ouvrir la discographie complète de cet artiste
similar-in-your-library = Similaires dans votre bibliothèque
based-on-shared-genres = Selon les genres partagés
about-artist = À propos
your-listening = Votre écoute
total-plays = Écoutes totales
time-listened = Temps d’écoute
in-library = Dans la bibliothèque
favourites = Favoris
last-played = Dernière écoute
never-played = Pas encore écouté
origin = Origine
area = Région
active = Actif
gender = Genre
all-releases = Tout
singles-and-eps = Singles et EP
compilations = Compilations
appears-on = Apparaît sur
not-in-library = Hors bibliothèque
download-album = Télécharger l’album
download-album-hint = Demander aux fournisseurs chaque piste de cet album
play-album-hint = Lire cet album
play-artist-hint = Lire cet artiste
shuffle-artist-hint = Lire cet artiste dans un ordre aléatoire
looking-for-songs-by = Recherche de morceaux de { $artist }
no-service-to-play-from = Rien de { $artist } n’est dans votre bibliothèque, et aucun service n’est configuré pour en lire
no-songs-served = Aucun morceau de { $artist } sur { $services }
not-in-library-releases =
    Hors bibliothèque · { $count ->
        [one] { $count } parution
       *[other] { $count } parutions
    }
dismiss-new-release-hint = Écarter cette parution, pour qu’elle ne soit plus présentée comme nouvelle
