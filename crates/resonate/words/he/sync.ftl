joins = המכשיר הזה מצטרף למכשירים של { $code }
left = המכשיר הזה עזב את המכשירים שלו; קוד צימוד חדש ייווצר בסנכרון הבא שלו
forgotten = { $device } הוסר מרשימת המכשירים שלך
pairing-code = קוד צימוד
server = שרת
no-server = אין, רק מכשירים ברשת הזו
standing = מצב
on-this-network = ברשת הזו
online = מחובר
away = לא זמין
this-device = { $where }, המכשיר הזה
lacks-nothing = { $playlist } אינה חסרה דבר ממה שהמכשיר { $from } יכול לשלוח
came-from = { $landed } מתוך { $missing ->
    [one] שיר אחד הגיע
    [two] שני שירים הגיעו
   *[other] { $missing } שירים הגיעו
} מהמכשיר { $from }
fetch-already-held = { $count ->
    [one] שיר אחד כבר היה כאן
    [two] שני שירים כבר היו כאן
   *[other] { $count } שירים כבר היו כאן
}
fetch-claimed = { $count ->
    [one] שיר אחד כבר נמשך על ידי העברה אחרת
    [two] שני שירים כבר נמשכו על ידי העברה אחרת
   *[other] { $count } שירים כבר נמשכו על ידי העברה אחרת
}
fetch-unreachable = { $count ->
    [one] לא ניתן היה להגיע אל { $from } עבור שיר אחד
    [two] לא ניתן היה להגיע אל { $from } עבור שני שירים
   *[other] לא ניתן היה להגיע אל { $from } עבור { $count } שירים
}
fetch-failed = { $count ->
    [one] שיר אחד לא הגיע
    [two] שני שירים לא הגיעו
   *[other] { $count } שירים לא הגיעו
}
fetch-unanswered = { $count ->
    [one] שיר אחד לא נענה בזמן
    [two] שני שירים לא נענו בזמן
   *[other] { $count } שירים לא נענו בזמן
}
zone = אזור
state = מצב
playing = מנגן
volume = עוצמה
percent = { $percent }%
queue = תור
songs = { $songs ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $songs } שירים
}
billed = { $title } — { $artist }
idle = לא פעיל
playing-now = מנגן
paused = מושהה
stopped = נעצר
connecting = מתחבר
connected = מחובר
unreachable = לא ניתן להגיע לשרת
refused = השרת סירב למכשיר הזה
nearby = מסתנכרן עם מכשירים ברשת הזו
