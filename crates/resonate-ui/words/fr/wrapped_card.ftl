of-music = de musique
across =
    { $songs ->
        [one] { $songs } morceau
       *[other] { $songs } morceaux
    } · { $artists ->
        [one] { $artists } artiste
       *[other] { $artists } artistes
    } · { $albums ->
        [one] { $albums } album
       *[other] { $albums } albums
    }
formats = { $lossless } sans perte · { $finer } au-delà de la qualité CD
top-song = Morceau préféré
top-artist = Artiste préféré
top-album = Album préféré
top-genre = Genre préféré
