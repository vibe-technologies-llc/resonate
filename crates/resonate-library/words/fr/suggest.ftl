the-decade =
    { $decade ->
        [1920] années 20
        [1930] années 30
        [1940] années 40
        [1950] années 50
        [1960] années 60
        [1970] années 70
        [1980] années 80
        [1990] années 90
       *[other] années { NUMBER($decade, useGrouping: "false") }
    }
decade-named =
    { $decade ->
        [1920] Les années 20
        [1930] Les années 30
        [1940] Les années 40
        [1950] Les années 50
        [1960] Les années 60
        [1970] Les années 70
        [1980] Les années 80
        [1990] Les années 90
       *[other] Les années { NUMBER($decade, useGrouping: "false") }
    }
genre-of-a-decade = { $genre } des { $decade }
more-like = Dans la lignée de { $seed }
deep-cuts = { $artist }, morceaux méconnus
discover = Découvrir { $artist }
back-to = Retour à { $artist }
unheard-genre = { $genre } jamais écouté
on-repeat = En boucle
forgotten-favourites = Favoris oubliés
old-flames = Anciennes amours
second-chances = Seconde chance
starred-never-played = En favoris, jamais écoutés
fresh-arrivals = Nouveaux venus
short-and-sharp = Courts et percutants
surround = Surround
in-mono = En mono
slow-burners = Au long cours
never-heard = Jamais écoutés
most-played = Les plus écoutés
recently-added = Ajoutés récemment
back-catalogue = Fonds de catalogue
hi-res = Hi-Res
long-players = Formats longs
reason-decade = Tout ce qui date des { $decade }
reason-genre-of-a-decade = Un seul genre, des { $decade }
reason-genre = Tout ce qui est classé dans ce genre
reason-artist = Toute sa discographie
reason-never-heard = Vous ne les avez jamais écoutés
reason-most-played = Ceux auxquels vous revenez
reason-recently-added = Les derniers arrivés dans la bibliothèque
reason-fresh-arrivals = Arrivés ce mois-ci et pas encore écoutés
reason-back-catalogue = Pas écoutés depuis plus d’un an
reason-on-repeat = Ce que vous écoutez encore et encore ce mois-ci
reason-kindred-artists = Des artistes des mêmes genres, que vous écoutez moins
reason-deep-cuts = Ce que vous laissez de côté chez un artiste que vous écoutez
reason-artist-to-discover = Un artiste de votre bibliothèque que vous n’avez jamais écouté
reason-unheard-genre = Un genre que vous écoutez, en morceaux que vous n’avez pas encore écoutés
reason-forgotten-favourites = En favoris, puis délaissés depuis six mois
reason-old-flames = Très écoutés autrefois, silencieux depuis six mois
reason-second-chances = Écoutés une fois, il y a plus d’un mois
reason-starred-unheard = Vous les avez mis en favoris avant de les écouter
reason-artist-left-behind = Vous les écoutiez souvent, puis vous avez arrêté
reason-hi-res = Mieux qu’un CD
reason-long-players = Dix minutes et plus
reason-slow-burners = Six à dix minutes
reason-short-and-sharp = Deux minutes ou moins
reason-surround = Plus de deux canaux
reason-mono = Un seul canal
in-tune-with = En accord avec { $title }
calm = Calme
lively = Énergique
reason-in-tune = Sa tonalité, ses voisines sur la roue et un tempo proche du sien
reason-calm = Mesurés à { $level } sur dix ou plus calmes
reason-lively = Mesurés à { $level } sur dix ou plus énergiques
kind-for-you = Pour vous
kind-rediscover = Redécouvrir
kind-listening = D’après vos écoutes
kind-eras = Époques
kind-genres = Genres
kind-artists = Artistes
kind-sound = Son
