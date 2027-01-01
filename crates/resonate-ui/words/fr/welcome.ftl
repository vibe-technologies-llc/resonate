dialog = Bienvenue dans Resonate
step-place = Étape { $at } sur { $count } : { $step }
step-of = Étape { $at } sur { $count }
step-greeting = Bienvenue
step-look = Apparence
step-library = Bibliothèque
step-accounts = Comptes
step-guide = Guide
step-done = Terminé
greeting-title = Bienvenue dans Resonate
greeting-lead = Votre musique, lue au bit près : votre bibliothèque, vos services et vos appareils, dans une seule fenêtre sobre.
get-started = Commencer
get-started-hint = Régler l’apparence, votre musique et vos comptes
skip-setup = Passer la configuration
skip-setup-hint = Quitter la configuration maintenant ; les Paramètres en contiennent chaque étape
look-title = À votre goût
look-lead = Choisissez une palette, une couleur d’accent et une taille de texte. Toute la fenêtre les adopte aussitôt, et les Paramètres les conservent sous Apparence.
library-title = Où est votre musique ?
library-lead = Choisissez les dossiers qui contiennent votre musique. Resonate les lit, puis les surveille pour y repérer les nouveaux morceaux.
choose-a-folder = Choisir un dossier
choose-a-folder-hint = Choisir un dossier de musique à ajouter à la bibliothèque
songs-held = { $count ->
    [one] { $count } morceau
   *[other] { $count } morceaux
}
in-folders = { $count ->
    [one] dans un dossier
   *[other] dans { $count } dossiers
}
no-folder-yet = Aucun dossier choisi pour l’instant
reading-the-folders = Lecture de votre musique : { $read } fichiers sur { $found }
library-later = Vous pouvez remettre cela à plus tard : ajoutez des dossiers depuis les Paramètres sous Bibliothèque, ou déposez-en un sur la fenêtre.
accounts-title = Vos services
accounts-lead = Connectez-vous là où vous écoutez déjà. Chacun est facultatif, et les Paramètres les regroupent tous sous Comptes.
account-tidal = TIDAL
account-tidal-about = Votre abonnement TIDAL, sans perte et lu sur place.
account-apple-music = Apple Music
account-apple-music-about = Votre abonnement Apple Music, sans perte et lu sur place.
account-media-server = Votre serveur multimédia
account-media-server-about = Jellyfin, Emby ou Subsonic, lus sur place depuis votre propre serveur.
account-youtube-music = YouTube Music
account-youtube-music-about = Gardez dans votre bibliothèque des morceaux de votre compte YouTube Music.
account-spotify = Spotify
account-spotify-about = Importez vos playlists Spotify et gardez-les synchronisées.
account-scrobbling = Scrobbling
account-scrobbling-about = Dites à Last.fm ou à ListenBrainz ce que vous écoutez.
account-devices = Vos appareils
account-devices-about = Gardez playlists, favoris et lecture en cours synchronisés entre vos ordinateurs et vos téléphones.
signed-in = Connecté
syncing-on = Activé
not-set-up = Non configuré
set-up = Configurer
set-up-hint = Montrer comment se connecter à { $service }
change = Modifier
change-hint = Afficher les réglages de { $service }
fold = Terminé
fold-hint = Replier { $service }
accounts-later = Rien de tout cela n’est nécessaire pour écouter votre propre musique.
guide-title = Comment ça marche
guide-lead = Cinq choses bonnes à savoir avant de lancer la lecture.
lesson-browsing = Parcourir et chercher
lesson-browsing-about = Albums, artistes et morceaux sont dans la barre latérale. Tapez n’importe où pour chercher dans toute la bibliothèque. Appuyez sur Entrée pour ouvrir le résultat surligné ou le premier résultat.
lesson-playing = Écouter et mettre en file
lesson-playing-about = Appuyez sur un morceau pour l’écouter ou le mettre en file pour la suite. Les zones donnent à chaque pièce sa propre file d’attente.
lesson-sound = Le son
lesson-sound-about = Lu en bit-perfect là où le périphérique le permet et proprement rééchantillonné sinon, avec un égaliseur dans les Paramètres.
lesson-words = Paroles et analyse
lesson-words-about = Les paroles suivent le morceau ligne par ligne. L’analyse dessine le spectre d’un morceau et dit s’il est vraiment sans perte.
lesson-together = Ensemble
lesson-together-about = Synchronisez vos appareils, partagez une playlist avec des amis ou lancez une écoute collective.
done-title = Tout est prêt
done-lead = Voici ce que vous avez configuré. Tout peut être modifié plus tard dans les Paramètres.
done-look = Apparence
done-library = Bibliothèque
done-accounts = Comptes
look-worn = { $palette }, texte { $size }
library-held = { $songs ->
    [one] { $songs } morceau
   *[other] { $songs } morceaux
} dans { $folders ->
    [one] un dossier
   *[other] { $folders } dossiers
}
no-library = Aucun dossier pour l’instant : ajoutez-en un dans les Paramètres sous Bibliothèque
no-accounts = Aucun pour l’instant
start-listening = Commencer l’écoute
start-listening-hint = Fermer l’accueil et ouvrir votre bibliothèque
back = Précédent
back-hint = L’étape précédente
next = Suivant
next-hint = L’étape suivante
leave-hint = Quitter la configuration
main-service-title = Lequel écoutez-vous le plus ?
main-service-none = Aucun de ceux-ci
main-service-none-means = Les recherches au-delà de votre bibliothèque passent par MusicBrainz.
main-service-waits = Connectez-vous à { $service } ci-dessous, et les recherches y iront en premier.
main-service-leads = Les recherches vont d’abord à { $service }, puis aux autres services auxquels vous vous connectez ici, puis à MusicBrainz. Les réglages gardent cet ordre sous Comptes.
searched-first = { $service } en premier
done-search = Recherche
