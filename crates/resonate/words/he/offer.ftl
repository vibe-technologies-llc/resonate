offering = הקטלוג מוצע ברשת דרך יציאה { $port } בשם { $udn }
holds = הוא מכיל { $songs ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $songs } שירים
}, { $albums ->
    [one] אלבום אחד
    [two] שני אלבומים
   *[other] { $albums } אלבומים
}, { $artists ->
    [one] אמן אחד
    [two] שני אמנים
   *[other] { $artists } אמנים
} { $playlists ->
    [one] ורשימת השמעה אחת
    [two] ושתי רשימות השמעה
   *[other] ו-{ $playlists } רשימות השמעה
}
stopped = הצעת הקטלוג הופסקה
