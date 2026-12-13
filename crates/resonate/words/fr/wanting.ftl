on = { $title } sur { $album }
wanted = { $shown } demandé
dismissed = { $shown } écarté
tracks-dismissed =
    { $tracks ->
        [one] { $tracks } piste manquante écartée
       *[other] { $tracks } pistes manquantes écartées
    }, --bring-back les fait réapparaître
dismissed-by = { $title } de { $artist } écarté
releases-dismissed =
    { $releases ->
        [one] { $releases } parution écartée
       *[other] { $releases } parutions écartées
    }, --bring-back les fait réapparaître
no-longer-wanted = plus demandé : { $shown }
