no-folder-title = Choisissez d’abord un dossier de musique
no-folder-says = Les morceaux déposés ici sont copiés dans votre dossier de musique principal. Définissez-en un dans les Paramètres, sous Bibliothèque.
folder-gone-title = Le dossier de musique est introuvable
folder-gone-says = S’il se trouve sur un disque, montez-le, puis déposez de nouveau.
nothing-title = Rien ici que la bibliothèque sache lire
nothing-says = Les fichiers audio, les feuilles cue et les dossiers qui les contiennent sont copiés, avec les pochettes et les paroles qui les accompagnent ; tout le reste est laissé en place.
busy-title = Copie en cours
busy-says = Déposez de nouveau une fois que les morceaux en cours de copie sont arrivés.
ready-says = Copiés tels quels dans
ready-to-file-says = Copiés et rangés selon votre modèle dans
weighing-title = Examen de ce qui est glissé…
weighing-says = Déposez quand ce qui serait copié s’affiche.
stopped-after-copying =
    { $count ->
        [one] Arrêt après la copie de { $count } fichier
       *[other] Arrêt après la copie de { $count } fichiers
    }
copied-into =
    { $count ->
        [one] { $count } fichier copié
       *[other] { $count } fichiers copiés
    } ({ $bytes }) dans { $folder }
copied-into-beside-some-there =
    { $count ->
        [one] { $count } fichier copié
       *[other] { $count } fichiers copiés
    } ({ $bytes }) dans { $folder } · { $held } déjà présents
already-in = Déjà dans { $folder } : rien n’a été copié
nothing-copied-source-gone = Rien n’a été copié — un fichier n’existe plus
nothing-copied-unreadable = Rien n’a été copié — un fichier n’a pas pu être lu
nothing-copied-not-audio = Rien n’a été copié — un fichier n’est pas dans un format que lit la bibliothèque
nothing-copied-nothing-inside = Rien n’a été copié — un fichier ne contient aucun audio
nothing-copied-already-there = Rien n’a été copié — un fichier est déjà dans le dossier
nothing-copied-already-held = Rien n’a été copié — un fichier est déjà dans le dossier, à l’octet près
nothing-copied-unwritable = Rien n’a été copié — un fichier n’a pas pu être écrit dans le dossier
nothing-copied-unverified = Rien n’a été copié — un fichier ne s’est pas relu à l’identique de ce qui a été envoyé
looks-audio = copié
looks-sheet = feuille cue, copiée
looks-companion = accompagne un morceau, copié avec lui
looks-folder = dossier : son audio, ses pochettes et ses paroles sont copiés
looks-other = pas de l’audio, ignoré
looks-gone = introuvable
copy-the-songs = copier les morceaux
finish-copying-the-songs = terminer la copie des morceaux
drop-to-add =
    { $count ->
        [one] Déposer pour ajouter { $count } élément
       *[other] Déposer pour ajouter { $count } éléments
    }
ready-and-left-out =
    { $ready } · { $count ->
        [one] { $count } élément ignoré
       *[other] { $count } éléments ignorés
    }
and-more = et { $count } de plus
stopping = Arrêt…
copying = Copie de { $reached } sur { $found } · { $copied } sur { $whole }
stop-copying = Arrêter de copier
