nothing-favourite = אין עדיין מועדפים
nothing-matches = אין מועדפים תואמים
nothing-favoured-matches = אין במועדפים שלך דבר שתואם את החיפוש הזה.
how-to-favour = יש ללחוץ על הכוכב ליד שיר, אלבום או אמן כדי לשמור אותם כאן.
artists = { $count ->
    [one] אמן אחד
    [two] שני אמנים
   *[other] { $count } אמנים
}
albums = { $count ->
    [one] אלבום אחד
    [two] שני אלבומים
   *[other] { $count } אלבומים
}
favourites = מועדפים
