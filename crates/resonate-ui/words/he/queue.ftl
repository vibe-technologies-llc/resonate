remove-hint = הוצאת השורה הזו מהתור
remove-reached-hint = הוצאת כל השורות שסומנו מהתור
queued-hint = הוספת כל השורות שבתור לרשימת השמעה
clear-hint = הוצאת כל השורות מהתור ועצירה
history = היסטוריה
now-playing = מתנגן עכשיו
playing-next = ינוגן בהמשך
continue-playing = המשך ניגון
empty = התור ריק.
how-to-fill = יש לנגן משהו מאלבומים או מרצועות, או להוסיף שורות באמצעות סימוני התור.
tracks = { $count ->
    [one] רצועה אחת
    [two] שתי רצועות
   *[other] { $count } רצועות
}
at-least = לפחות { $length }
on-row = בשורה { $row }
waiting = { $count } בהמשך
continue-from = המשך מהמכשיר { $device }
continue-from-hint = ניגון { $songs } שירים שהמכשיר { $device } ניגן, מהשיר שבו היה
queue = תור
clear = ניקוי
save-as-a-playlist = שמירה כרשימת השמעה
put-back = החזרה
take-out-again = הוצאה מחדש
took-out = { $count ->
    [one] רצועה אחת הוצאה מהתור
    [two] שתי רצועות הוצאו מהתור
   *[other] { $count } רצועות הוצאו מהתור
}
puts-back = החזרת השורות שהוצאו לאחרונה מהתור למקומן. { $behind ->
    [0] זו האחרונה שאפשר להחזיר
    [one] מאחוריה עוד פעולה אחת
    [two] מאחוריה עוד שתי פעולות
   *[other] מאחוריה עוד פעולות
}
takes-out-again = הוצאה מחדש מהתור של השורות שהוחזרו לאחרונה. { $behind ->
    [0] זו האחרונה שאפשר להוציא מחדש
    [one] מאחוריה עוד החזרה אחת
    [two] מאחוריה עוד שתי החזרות
   *[other] מאחוריה עוד החזרות
}
suggested-from = מוצע · { $service }
download-song-hint = הורדת השיר המוצע הזה לספרייה שלך
downloaded-song-hint = ממתין להורדה
download-to-library = הורדה לספרייה
mix-in-suggestions = שילוב הצעות
mix-in-suggestions-hint = שילוב שירים מוצעים מהרשת בתור הקרוב
mixed-in-suggestions = { $count ->
    [one] שיר מוצע אחד שולב בתור
    [two] שני שירים מוצעים שולבו בתור
   *[other] { $count } שירים מוצעים שולבו בתור
}
no-queue-suggestions = לא נמצאו שירים מוצעים חדשים לתור הזה
up-next-on-spotify = הבא ב-Spotify
nothing-up-next-on-spotify = אין שום דבר בתור אחרי זה ב-Spotify.
