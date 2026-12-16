nothing-favourite = Pas encore de favoris
nothing-matches = Aucun favori ne correspond
nothing-favoured-matches = Aucun de vos favoris ne correspond à cette recherche.
how-to-favour = Appuyez sur l’étoile d’une piste, d’un album ou d’un artiste pour le retrouver ici.
artists = { $count ->
    [one] { $count } artiste
   *[other] { $count } artistes
}
albums = { $count ->
    [one] { $count } album
   *[other] { $count } albums
}
favourites = Favoris
