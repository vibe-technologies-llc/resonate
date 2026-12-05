no-device-waiting = אין רמקולים או אוזניות לנגן דרכם — הנגינה תימשך כשיהיו
device-stopped-waiting = התקן השמע הפסיק לנגן — הנגינה תימשך כשיהיה התקן זמין
title-unreadable = לא נמצא “{ $title }” — ייתכן שהועבר או נמחק
title-unsupported = הפורמט של “{ $title }” אינו נתמך ב-Resonate
title-damaged = לא ניתן היה לנגן את “{ $title }” — הקובץ נראה פגום
title-cannot-seek = לא ניתן היה לדלג בתוך “{ $title }”
song-unopened = לא ניתן היה לפתוח את השיר הזה
song-cannot-seek = אי אפשר לדלג בתוך השיר הזה
nothing-playing = כרגע לא מתנגן דבר
nothing-queued = אין בתור דבר לנגן
nothing-to-audition = יש לנגן קודם שיר: המבחן נשמע על שיר מתנגן, ואי אפשר לעבור בתוך זרם DSD שנשלח כמות שהוא
arms-alike = A ו-B יישמעו אותו הדבר בזרם הזה, ולכן אין מה להבדיל
levels-unmeasured = לא ניתן היה למדוד את A ו-B זה מול זה, ולכן המבחן אינו יכול ליישר ביניהם את העוצמה
levels-too-far-apart = A ו-B מושמעים בעוצמות רחוקות מדי מכדי להתאים, ולכן המבחן אינו יכול ליישר ביניהם את העוצמה
file-unreadable = קובץ השמע לא נמצא או שלא ניתן לקרוא אותו
file-unsupported = הפורמט של קובץ השמע אינו נתמך ב-Resonate
file-damaged = קובץ השמע נראה פגום
file-cannot-seek = אי אפשר לדלג בתוך קובץ השמע
lookup-unreachable = לא ניתן היה להגיע אל שירות הרשת בזמן בירור של { $asked }
lookup-offline = תכונות הרשת כבויות, ולכן לא נעשה בירור של { $asked }
lookup-metered = החיבור מוגבל בנפח, ולכן לא נעשה בירור של { $asked }
lookup-refused = שירות הרשת דחה את הבקשה לבירור של { $asked } ({ $status })
lookup-unreadable = לא ניתן היה לקרוא את תשובת שירות הרשת בבירור של { $asked }
lookup-too-large = תשובת שירות הרשת בבירור של { $asked } הייתה גדולה מכדי לקרוא
lookup-refused-in-a-row = שירות הרשת דחה { $refusals ->
    [one] בקשה אחת
    [two] שתי בקשות
   *[other] { $refusals } בקשות
} ברצף, האחרונה בבירור של { $asked }
lookup-failed = הבירור ברשת של { $asked } נכשל
measurement-too-large = קובץ { $file } גדול מ-{ $mebibytes } MiB
measurement-no-points = אף שורה בקובץ { $file } אינה נקראת כתדר ורמה
measurement-too-few-points = קובץ { $file } מכיל { $found ->
    [one] נקודה אחת
    [two] שתי נקודות
   *[other] { $found } נקודות
}, ותגובה צריכה לפחות { $least }
measurement-misses-the-mid-band = קובץ { $file } משתרע מ-{ $lowest } Hz עד { $highest } Hz וחייב לכסות את הטווח 500 Hz עד 2 kHz
measurement-nothing-to-correct = המדידה בטווח של { $off_by } dB מהיעד, ולכן אין מה לתקן
measurement-unreadable = לא ניתן היה לקרוא את קובץ { $file }
sweep-band = סוויפ עד 20 kHz דורש קצב מעל 40 kHz, וזה פועל בקצב { $rate }
sweep-heard-too-short = ההקלטה הכילה { $heard ->
    [one] מסגרת אחת
    [two] שתי מסגרות
   *[other] { $heard } מסגרות
}, והסוויפ לבדו היה { $played }, ולכן נחתך
sweep-heard-too-long = ההקלטה של הסוויפ ארוכה מכדי למדוד
sweep-nothing-heard = לא נשמע דבר מהסוויפ: יש להגביר את העוצמה או לקרב את המיקרופון
sweep-lost-in-noise = לא ניתן היה להבדיל את הסוויפ מהרעש שסביבו: יש להשקיט את החדר, להגביר את העוצמה או לקרב את המיקרופון
sweep-unmeasured = לא ניתן היה למדוד את הסוויפ
no-device = אין רמקולים או אוזניות לנגן דרכם
device-gone = התקן השמע נותק או כובה
sound-server = הקשר עם מערכת הקול אבד — מנסה שוב
device-refused = התקן השמע סירב לנגן את הפורמט של השיר הזה
queue-moved = התור השתנה לפני שזה יכול היה לקרות
player-stopped = הנגן הפסיק להגיב — יש להפעיל מחדש את Resonate
unreadable = אחד השירים לא נמצא
unsupported = הפורמט של אחד השירים אינו נתמך ב-Resonate
damaged = לא ניתן היה לנגן אחד השירים
held-by-another-zone = אזור אחר מנגן את ההתקן הזה ב-bit-perfect
zone-refused = האזור הזה כבר אינו קיים
not-handed-over = האזור השני לא קיבל את הנגינה
nothing-to-compare = כאן אי אפשר להבדיל בין שני צדי מבחן ההאזנה
loop-too-short = לולאה חייבת להימשך לפחות עשירית שנייה
no-loop = אין לולאה להזיז
history-line = שורה { NUMBER($line, useGrouping: "false") } בקובץ אינה האזנה כפי ש-ListenBrainz כותב אותה: { $fault ->
    [not-utf8] היא אינה טקסט
    [not-json] היא אינה JSON
    [not-an-object] היא אינה אובייקט JSON
    [no-moment] היא אינה מציינת מתי נשמעה
   *[no-track-metadata] היא אינה מציינת שיר
}
history-unkept = לא ניתן היה לקרוא או לכתוב את היסטוריית ההאזנה בקטלוג המסמכים
