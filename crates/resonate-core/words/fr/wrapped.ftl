what-the-rankings-count = Les classements ne comptent que les morceaux encore présents dans votre bibliothèque.
nothing-played = Rien n’a été écouté en { NUMBER($year, useGrouping: "false") }
play-something = Écoutez quelque chose et cette page se remplira d’elle-même.
song-of-the-year = Votre morceau de l’année
artist-of-the-year = Votre artiste de l’année
album-of-the-year = Votre album de l’année
genre-of-the-year = Votre genre de l’année
my-year = Mon { NUMBER($year, useGrouping: "false") } sur Resonate
of-music = { $listened } de musique
top-song = Morceau le plus écouté : { $song }
top-artist = Artiste le plus écouté : { $artist }
top-album = Album le plus écouté : { $album }
top-genre = Genre le plus écouté : { $genre }
longest-streak =
    { $count ->
        [one] Plus longue série : { $count } jour
       *[other] Plus longue série : { $count } jours
    }
lossless = { $share } sans perte
across-the-days = { $across }, sur { $days }
your-year = Votre année
biggest-month = { $month } a été votre mois le plus riche en écoutes
your-day = Votre journée
listened-most-at = Vous avez le plus écouté vers { $hour } h
biggest-day-was = Votre plus grosse journée a été le { $date } : { $listened }
your-streak = Votre série
in-a-row = { $days } d’affilée
streak-from = Depuis le { $date }. { $biggest }
your-biggest-day = Votre plus grosse journée
joined-your-library = { $songs } de plus dans votre bibliothèque.
new-to-you = Vos découvertes
heard-for-the-first-time = Première écoute pour { $songs }
new-to-your-library = Nouveau dans votre bibliothèque
your-sound = Votre son
above-cd-quality = { $share } au-delà de la qualité CD, sur l’ensemble des morceaux de votre bibliothèque.
where-it-began = Tout a commencé ici
by-on = { $by }, le { $on }
only-on = Le { $on }
that-was-your-year = C’était votre { NUMBER($year, useGrouping: "false") }
named-by = { $name } par { $by }
songs =
    { $count ->
        [one] { $count } morceau
       *[other] { $count } morceaux
    }
artists = { $count ->
    [one] { $count } artiste
   *[other] { $count } artistes
}
albums = { $count ->
    [one] { $count } album
   *[other] { $count } albums
}
days = { $count ->
    [one] { $count } jour
   *[other] { $count } jours
}
minutes = { $count ->
    [one] { $count } minute
   *[other] { $count } minutes
}
hours = { $count ->
    [one] { $count } heure
   *[other] { $count } heures
}
small-hours = Les heures de la nuit vous appartiennent.
start-the-day = Vous commencez la journée en musique.
mornings = Vos matinées ont leur bande-son.
afternoons = Vos après-midi ont leur bande-son.
evenings = Vos soirées ont leur bande-son.
late = Vous écoutez tard dans la nuit.
