of-music = של מוזיקה
across = { $songs ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $songs } שירים
} · { $artists ->
    [one] אמן אחד
    [two] שני אמנים
   *[other] { $artists } אמנים
} · { $albums ->
    [one] אלבום אחד
    [two] שני אלבומים
   *[other] { $albums } אלבומים
}
formats = { $lossless } ללא אובדן · { $finer } מעל איכות CD
top-song = השיר המוביל
top-artist = האמן המוביל
top-album = האלבום המוביל
top-genre = הז׳אנר המוביל
