started-from = { $name }: התחילה מהשירות { $service }, { $kept }
read-from = { $name }: נקראה מהשירות { $service }, { $kept }
followed-on = { $name }: במעקב בשירות { $service }
moved-once-on = { $name }: הועברה ל-Resonate פעם אחת, ואינה במעקב עוד בשירות { $service }
let-go = { $playlists ->
    [one] רשימת השמעה אחת הוסרה מהמעקב
    [two] שתי רשימות השמעה הוסרו מהמעקב
   *[other] { $playlists } רשימות השמעה הוסרו מהמעקב
}
deleted-there = { $playlists ->
    [one] רשימת השמעה אחת נמחקה שם
    [two] שתי רשימות השמעה נמחקו שם
   *[other] { $playlists } רשימות השמעה נמחקו שם
}
unread = { $playlists ->
    [one] רשימת השמעה אחת לא נקראה
    [two] שתי רשימות השמעה לא נקראו
   *[other] { $playlists } רשימות השמעה לא נקראו
}
none-in-step = אין רשימת השמעה שנשמרת בסנכרון עם קישור; כדי לשמור אחת: `resonate import <LINK> --upkeep in-step`
spotify-not-signed-in = חשבון Spotify במעקב אך אינו מחובר; להתחברות: `resonate spotify`
its-link = הקישור שלה
was-already = { $name } כבר { $kept }
in-step-now = { $name } נשמרת עכשיו בסנכרון עם { $link }
left-as-it-stands = { $name } נשארת כפי שהיא; { $link } לא ייקרא שוב מעצמו
no-longer-follows = { $name } אינה עוקבת עוד אחר קישור; השורות שלה נשארות
came-from-no-link = { $name } לא הגיעה מאף קישור
came-from = { $service }, { $upkeep }
once = פעם אחת
in-step = בסנכרון
names-no-playlist = { $name }: { $service } אינו מציין עוד אף רשימת השמעה; השורות נשארות כפי שהיו
read-again = { $name }: נקראה שוב מהשירות { $service }, { $moved }
imported-once = יובאה פעם אחת
kept-in-step = נשמרת בסנכרון
nothing-to-add = אין מה להוסיף
added = { $songs ->
    [one] נוסף שיר אחד
    [two] נוספו שני שירים
   *[other] נוספו { $songs } שירים
}
took-out = { $songs ->
    [one] הוסר שיר אחד
    [two] הוסרו שני שירים
   *[other] הוסרו { $songs } שירים
}
added-and-took-out = { $added ->
    [one] נוסף שיר אחד
    [two] נוספו שני שירים
   *[other] נוספו { $added } שירים
}, { $removed ->
    [one] והוסר שיר אחד
    [two] והוסרו שני שירים
   *[other] והוסרו { $removed } שירים
}
wanted = { $songs ->
    [one] סומן כמבוקש שיר אחד שאין בספרייה; להורדתו: `resonate poll`
    [two] סומנו כמבוקשים שני שירים שאין בספרייה; להורדתם: `resonate poll`
   *[other] סומנו כמבוקשים { $songs } שירים שאין בספרייה; להורדתם: `resonate poll`
}
not-wanted = { $songs ->
    [one] לא ניתן היה לסמן שיר אחד כמבוקש
    [two] לא ניתן היה לסמן שני שירים כמבוקשים
   *[other] לא ניתן היה לסמן { $songs } שירים כמבוקשים
}
unnamed = { $songs ->
    [one] שיר אחד ששמו אינו מוכר ל-MusicBrainz
    [two] שני שירים ששמם אינו מוכר ל-MusicBrainz
   *[other] { $songs } שירים ששמם אינו מוכר ל-MusicBrainz
}
profile-not-read-again = { $page }: לא ניתן היה לקרוא שוב מהשירות { $service }: { $error }
playlist-not-read-again = { $name }: לא ניתן היה לקרוא שוב מהשירות { $service }: { $error }
