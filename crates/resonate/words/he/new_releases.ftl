nothing-new = אין חדש מהאמנים שבספרייה; לבירור ב-MusicBrainz: `resonate new --look`
nobody-due = כל האמנים שבספרייה נבדקו ביממה האחרונה; לא נבדק דבר
looked = { $asked ->
    [one] אמן אחד נבדק
    [two] שני אמנים נבדקו
   *[other] { $asked } אמנים נבדקו
}, { $found ->
    [one] נמצאה הוצאה חדשה אחת
    [two] נמצאו שתי הוצאות חדשות
   *[other] נמצאו { $found } הוצאות חדשות
}
wanted = { $songs ->
    [one] סומן כמבוקש שיר אחד
    [two] סומנו כמבוקשים שני שירים
   *[other] סומנו כמבוקשים { $songs } שירים
} מתוך { $title } מאת { $artist }
fetched-by-the-next-poll = מה שמבוקש יורד בבדיקה הבאה: `resonate poll`
new-from = חדש מאת { $artist }
new-releases-found = { $count ->
    [one] הוצאה חדשה אחת
    [two] שתי הוצאות חדשות
   *[other] { $count } הוצאות חדשות
}
title-by = { $title } מאת { $artist }
and-more = ועוד { $count } תחת הצעות
