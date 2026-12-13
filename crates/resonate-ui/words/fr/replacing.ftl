replace-lossy-songs = Trouver des versions de meilleure qualité…
heading = Versions de qualité supérieure · { $playlist }
heading-unnamed = Versions de qualité supérieure
tick-all = Tout cocher
tick-all-hint = Cocher chaque morceau pour lequel une version de meilleure qualité est disponible
held = vous l’avez en { $codec }
wanted = demandé via MusicBrainz
not-matched = sans correspondance sur MusicBrainz
pending = déjà recherché
look = Vérifier la disponibilité
look-hint = Demander aux services configurés quels morceaux ils proposent sans perte
look-unasked = Aucun service n’est configuré
stop-looking = Arrêter la vérification
stop-looking-hint = Ne plus interroger les services
looking = vérification…
offered-by = trouvé sans perte sur { $provider }
offered-nowhere = aucune copie sans perte trouvée
unheard = certains services n’ont pas répondu
ask-the-services = demander aux services quels morceaux ils proposent sans perte
reading = Lecture de la playlist…
nothing-lossy = Chaque morceau ici est déjà lu dans sa meilleure version
beside-note = Chaque version de meilleure qualité est conservée à côté de son morceau et lue à sa place. Rien n’est supprimé, et le menu du morceau permet de revenir en arrière sous Versions.
keep = Annuler
keep-hint = Laisser les morceaux tels quels — { $keys }
replace =
    { $count ->
        [one] Conserver 1 version
       *[other] Conserver { $count } versions
    }
replace-hint = Conserver les versions de meilleure qualité des morceaux cochés à côté d’eux
beside =
    { $count ->
        [one] 1 morceau est désormais lu dans une version de meilleure qualité
       *[other] { $count } morceaux sont désormais lus dans une version de meilleure qualité
    }
wanted-count =
    { $count ->
        [one] 1 morceau demandé
       *[other] { $count } morceaux demandés
    }
kept-count =
    { $count ->
        [one] 1 morceau en téléchargement
       *[other] { $count } morceaux en téléchargement
    }
unfiled-count =
    { $count ->
        [one] 1 morceau a besoin d’un dossier de musique où être téléchargé
       *[other] { $count } morceaux ont besoin d’un dossier de musique où être téléchargés
    }
unmatched-count =
    { $count ->
        [one] 1 morceau sans correspondance
       *[other] { $count } morceaux sans correspondance
    }
