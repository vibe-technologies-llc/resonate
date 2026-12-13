tracks-most = PISTES LES PLUS ÉCOUTÉES
albums-most = ALBUMS LES PLUS ÉCOUTÉS
artists-most = ARTISTES LES PLUS ÉCOUTÉS
track = PISTE
album = ALBUM
artist = ARTISTE
plays-heading = ÉCOUTES
listened-heading = DURÉE D’ÉCOUTE
nothing-played = rien n’a été écouté
nothing-played-across = rien n’a été écouté { $across }
summary =
    { $plays ->
        [one] { $plays } écoute
       *[other] { $plays } écoutes
    } { $across } · { $listened } d’écoute · { $tracks ->
        [one] { $tracks } piste
       *[other] { $tracks } pistes
    } · { $albums ->
        [one] { $albums } album
       *[other] { $albums } albums
    } · { $artists ->
        [one] { $artists } artiste
       *[other] { $artists } artistes
    }
all-told = en tout
over-the-last-week = sur la dernière semaine
over-the-last-month = sur le dernier mois
over-the-last-year = sur la dernière année
seconds = { $seconds } s
minutes = { $minutes } min
hours-and-minutes = { $hours } h { $minutes } min
