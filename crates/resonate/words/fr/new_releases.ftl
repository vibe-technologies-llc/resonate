nothing-new = rien de nouveau chez les artistes du catalogue ; `resonate new --look` interroge MusicBrainz
nobody-due = chaque artiste du catalogue a été interrogé au cours des dernières vingt-quatre heures ; aucune demande n’a été faite
looked = { $asked ->
    [one] { $asked } artiste interrogé
   *[other] { $asked } artistes interrogés
}, { $found ->
    [one] { $found } nouveauté trouvée
   *[other] { $found } nouveautés trouvées
}
wanted =
    { $songs ->
        [one] { $songs } morceau demandé
       *[other] { $songs } morceaux demandés
    } pour { $title } de { $artist }
fetched-by-the-next-poll = `resonate poll` récupère ce qui est demandé
new-from = Nouveau chez { $artist }
new-releases-found = { $count ->
    [one] { $count } nouveauté
   *[other] { $count } nouveautés
}
title-by = { $title } de { $artist }
and-more = et { $count } autres dans Suggestions
