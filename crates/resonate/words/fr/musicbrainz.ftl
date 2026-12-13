removed = La copie de MusicBrainz a été supprimée.
none-was-held = Aucune copie de MusicBrainz n’était conservée.
built =
    La copie de MusicBrainz a été construite dans { $path } ({ $gigabytes } Go) en { $minutes ->
        [one] { $minutes } minute
       *[other] { $minutes } minutes
    }.
mirror-off = musicbrainz-mirror est désactivé : les recherches ne la consultent pas tant qu’il n’est pas activé.
none-held = Aucune copie de MusicBrainz n’est conservée. `resonate musicbrainz --build` en crée une.
found = { $title } par { $credited }
held = L’exportation { $dump } est conservée dans { $path } ({ $gigabytes } Go).
held-though-off = L’exportation { $dump } est conservée dans { $path } ({ $gigabytes } Go), mais musicbrainz-mirror est désactivé.
answers-kept =
    { $answers ->
        [one] { $answers } réponse de recherche est conservée pour être partagée avec les appareils synchronisés.
       *[other] { $answers } réponses de recherche sont conservées pour être partagées avec les appareils synchronisés.
    }
replicated =
    La copie de MusicBrainz suit les modifications jusqu’au paquet { $to } ({ $changes ->
        [one] { $changes } modification
       *[other] { $changes } modifications
    }, { $documents ->
        [one] { $documents } entrée réécrite
       *[other] { $documents } entrées réécrites
    }).
already-replicated = La copie de MusicBrainz contient déjà toutes les modifications publiées, jusqu’au paquet { $to }.
amended = Elle suit les modifications de MusicBrainz jusqu’au paquet { $sequence }, appliqué { $ago }.
packet-applied =
    Paquet { $sequence } sur { $newest } appliqué ({ $changes ->
        [one] { $changes } modification
       *[other] { $changes } modifications
    }).
packet-applied-to-the-newest =
    Paquet { $sequence } appliqué ({ $changes ->
        [one] { $changes } modification
       *[other] { $changes } modifications
    }).
