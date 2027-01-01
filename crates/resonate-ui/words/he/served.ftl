back-hint = חזרה למקום שממנו זה נפתח
play-hint = ניגון הכול כאן, לפי הסדר
next-hint = ניגון זה בהמשך
queue-hint = הוספה לסוף התור
open-hint = הצגת מה שהשרת מחזיק תחת זה
play-this-hint = ניגון זה ומה שאחריו כאן
open-station-hint = פתיחת התחנה
play-station-hint = השמעת התחנה
listen-hint = האזנה עכשיו
not-played-here-hint = שירי השירות הזה אינם מנוגנים מכאן
keep-hint = שמירת השיר הזה בתיקיית המוזיקה
keep-all-hint = שמירת כל שיר כאן בתיקיית המוזיקה, כרשימת השמעה
ask-again-hint = פנייה נוספת לשרת
search-placeholder = חיפוש בשרת, ואז Enter
nothing-here = אין כאן דבר
nothing-listed = יש לחפש כדי להתחיל
favourites = מועדפים
media-servers = שרתי מדיה
media-server = שרת מדיה
folder-on-the-server = תיקייה בשרת
no-server-answered = אף שרת מדיה לא השיב
no-server-answered-more = שרתי מדיה ברשת הזו מחופשים בכל פעם שהדף הזה נפתח. יש לוודא שהשרת פועל ושהוא באותה רשת עם המחשב הזה.
search-again = חיפוש חוזר
search-again-hint = חיפוש חוזר של שרתי מדיה ברשת
search-first = השירות הזה לא מציג דבר עד שפונים אליו. יש לחפש למעלה אמן, אלבום או שיר.
choose-hint = עיון בשירות הזה
choose-among-hint = בחירת השירות לעיון
nothing-found = לא נמצא דבר
asking = פנייה לשרת…
asking-more = מה שהוא מחזיק כאן יופיע ברגע שישיב.
nothing-found-more = לשירות אין דבר לחיפוש הזה. אפשר לנסות מילים אחרות.
nothing-here-more = השירות לא מחזיק דבר תחת זה.
try-again = ניסיון חוזר
play = ניגון
keep = שמירה
favourite-unchanged = לא ניתן היה לשנות את המועדף הזה — { $failure }
unread = לא ניתן היה לקרוא את זה — { $failure }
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
servers = { $count ->
    [one] שרת אחד
    [two] שני שרתים
   *[other] { $count } שרתים
}
folders = { $count ->
    [one] תיקייה אחת
    [two] שתי תיקיות
   *[other] { $count } תיקיות
}
mixes = { $count ->
    [one] מיקס אחד
    [two] שני מיקסים
   *[other] { $count } מיקסים
}
songs = { $count ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $count } שירים
}
queued-and-playing = { $count ->
    [one] שיר אחד בתור ומתנגן
    [two] שני שירים בתור ומתנגנים
   *[other] { $count } שירים בתור ומתנגנים
}
to-play-next = { $count ->
    [one] שיר אחד לניגון בהמשך
    [two] שני שירים לניגון בהמשך
   *[other] { $count } שירים לניגון בהמשך
}
added-to-the-queue = { $count ->
    [one] שיר אחד נוסף לתור
    [two] שני שירים נוספו לתור
   *[other] { $count } שירים נוספו לתור
}
stations = { $count ->
    [one] תחנה אחת
    [two] שתי תחנות
   *[other] { $count } תחנות
}
