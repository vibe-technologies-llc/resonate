none-lossy = rien dans { $name } ne peut être écouté en meilleure qualité
held-copy = lit la copie { $codec } conservée à côté
wanted = demandé, pour que `resonate poll` récupère une copie sans perte
no-release = aucune copie de meilleure qualité conservée et aucune parution à demander
already-waiting = déjà en attente d’une copie sans perte
offered = trouvé sans perte sur { $provider }, il est donc téléchargé depuis ce service
can-be-replaced =
    { $songs ->
        [one] { $replaceable } morceau sur { $songs } peut désormais être lu en meilleure qualité
       *[other] { $replaceable } morceaux sur { $songs } peuvent désormais être lus en meilleure qualité
    }
in-playlist = { $name } : { $parts }
replaced =
    { $songs ->
        [one] { $songs } morceau lit désormais la copie de meilleure qualité conservée à côté de lui
       *[other] { $songs } morceaux lisent désormais les copies de meilleure qualité conservées à côté d’eux
    }
now-wanted =
    { $songs ->
        [one] { $songs } morceau demandé, dont `resonate poll` récupère une copie sans perte
       *[other] { $songs } morceaux demandés, dont `resonate poll` récupère des copies sans perte
    }
now-kept =
    { $songs ->
        [one] { $songs } morceau mis en file pour être téléchargé depuis le service qui l’a sans perte ; la fenêtre le télécharge à son ouverture
       *[other] { $songs } morceaux mis en file pour être téléchargés depuis les services qui les ont sans perte ; la fenêtre les télécharge à son ouverture
    }
unfiled =
    { $songs ->
        [one] { $songs } morceau trouvé sans perte sur un service a besoin d’un dossier de musique où être téléchargé
       *[other] { $songs } morceaux trouvés sans perte sur un service ont besoin d’un dossier de musique où être téléchargés
    }
waiting = { $songs } déjà en attente d’une copie sans perte
left =
    { $songs ->
        [one] { $songs } morceau laissé tel quel, sans copie de meilleure qualité conservée ni parution à demander
       *[other] { $songs } morceaux laissés tels quels, sans copie de meilleure qualité conservée ni parution à demander
    }
nothing-changed = rien dans { $name } ne peut être écouté en meilleure qualité
