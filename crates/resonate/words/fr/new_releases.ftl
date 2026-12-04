nothing-new = rien de nouveau chez les artistes du catalogue ; `resonate new --look` interroge MusicBrainz
nobody-due = chaque artiste du catalogue a été interrogé ces dernières vingt-quatre heures ; rien n’a été demandé
looked = { $asked ->
    [one] { $asked } artiste interrogé
   *[other] { $asked } artistes interrogés
}, { $found ->
    [one] { $found } nouveauté trouvée
   *[other] { $found } nouveautés trouvées
}
wanted = { $songs ->
    [one] { $songs } chanson voulue
   *[other] { $songs } chansons voulues
} de { $title } par { $artist }
fetched-by-the-next-poll = `resonate poll` récupère ce qui est voulu
new-from = Nouveau chez { $artist }
new-releases-found = { $count ->
    [one] { $count } nouveauté
   *[other] { $count } nouveautés
}
title-by = { $title } par { $artist }
and-more = et { $count } de plus dans Suggestions
