store = לא ניתן היה { $op } את קטלוג המסמכים: { $source }
no-provider = לא הוגדר ספק הורדות
not-found = אף ספק לא מצא את השיר הזה
unreachable = לא ניתן היה להגיע אל { $provider }
provider-away = { $provider } לא ענה בזמן
provider-refused = { $provider } דחה את הבקשה ({ $status })
account-refused = { $provider } לא קיבל את החשבון (שגיאה { NUMBER($code, useGrouping: "false") })
provider-untrusted = האישור של { $provider } אינו מהימן בעיני הטלפון הזה
provider-misaddressed = { $provider } אינו בכתובת הזו
provider-unreadable = { $provider } ענה בתשובה שאי אפשר לקרוא
sign-in-lapsed = ההתחברות אל { $provider } פגה לפני שאושרה
sign-in-denied = ההתחברות אל { $provider } נדחתה
download-io = לא ניתן היה { $op } את ההורדה
download-cancelled = ההורדה בוטלה
download-expired = הצעת ההורדה פגה; יש לחפש שוב
unknown-download = אין הורדה שהמספר שלה כזה
download-too-large = הקובץ שהורד חורג ממגבלת שמונה GiB
output-unavailable = פלט השמע הזה אינו זמין
renderers-unreachable = אי אפשר לנגן אל נגני רשת מהטלפון הזה
renderer-search = לא ניתן היה לחפש נגני רשת ברשת
renderer-address = זו אינה כתובת שאפשר להגיע בה אל נגן רשת
receiver-search = לא ניתן היה לסרוק את הרשת בחיפוש אחר מקלטי Google Cast
receiver-address = זו אינה כתובת או שם שאפשר להגיע בהם אל מקלט Google Cast
receiver-unreached = לא ניתן היה להגיע אל מקלט Google Cast הזה
no-turn-to-read = הקטלוג היה עסוק מדי מכדי לענות תוך { $seconds ->
    [one] שנייה אחת
    [two] שתי שניות
   *[other] { $seconds } שניות
}
catalog-not-offered = לא ניתן היה להציע את הקטלוג ברשת
unknown-renderer = נגן הרשת הזה כבר אינו ברשת
renderer-in-use = נגן הרשת הזה מנגן; יש לעצור אותו לפני שמנסים מה שהוא מנגן
renderer-unlearnt = לא ניתן היה לנסות את נגן הרשת הזה
receiver-unlearnt = לא ניתן היה לנסות את מקלט Google Cast הזה
invalid-descriptor = תיאור היעד אינו תקין
wrong-song = הקובץ שהורד אינו השיר שהתבקש: האורך שונה
equaliser = לא ניתן היה לקרוא את פרופיל האקולייזר
unknown-target = אין עקומת יעד מובנית בשם { $name }
unknown-account = השירות הזה אינו מכיר את החשבון
analysis = ניתוח השמע נכשל
lyrics = לא ניתן היה לקרוא את המילים
lyrics-too-large = המילים גדולות מ-MiB אחד ({ $bytes ->
    [one] בייט אחד
    [two] שני בייטים
   *[other] { $bytes } בייטים
})
clip-too-long = הקטע ארוך משלושים שניות ({ $samples ->
    [one] דגימה אחת
    [two] שתי דגימות
   *[other] { $samples } דגימות
})
no-local-matches = אף אחת מההקלטות האלה לא הותאמה לספרייה המקומית
not-a-playlist-link = זה אינו קישור לרשימת השמעה ב-Spotify, Deezer, Apple Music, TIDAL, YouTube או ListenBrainz
no-playlist-link = רשימת ההשמעה הזו לא יובאה מקישור
not-a-profile-link = זה אינו קישור לפרופיל Deezer
no-profile-at-the-link = הפרופיל הזה פרטי, או שאינו מציג אף רשימת השמעה
not-signed-in-to-spotify = לא מחובר חשבון Spotify
no-spotify-client = יש להזין קודם את מזהה הלקוח (client ID) של אפליקציית Spotify
spotify-sign-in-lapsed = Spotify כבר אינו מכיר את החשבון הזה: יש להתחבר שוב
spotify-sign-in = ההתחברות ל-Spotify לא הושלמה: { $failure }
unreadable-playlist-link = לא ניתן עוד לקרוא את הקישור שממנו הגיעה רשימת ההשמעה הזו
playlist-file-too-large = קובץ רשימת ההשמעה גדול משמונה MiB ({ $bytes ->
    [one] בייט אחד
    [two] שני בייטים
   *[other] { $bytes } בייטים
})
playlist-file-empty = קובץ רשימת ההשמעה אינו מפרט אף שיר
playlist-file-unwritten = לא ניתן היה לכתוב את רשימת ההשמעה לקובץ
invalid-wanted-song = להקלטה שמורה חייבת להיות כותרת
online-off = תכונות הרשת כבויות. יש להפעיל אותן בהגדרות.
lookups-held-by-the-meter = החיבור מוגבל בנפח, ולכן לא נעשה שום בירור. אפשר להתיר בירורים בחיבור מוגבל בהגדרות.
no-served-server = לא הוגדר שירות לניגון ממנו
heard = לא ניתן היה לזהות את הקטע: { $source }
invalid-playlist-name = שם רשימת השמעה חייב להכיל בין בייט אחד ל-255 בייטים
duplicate-playlist-name = לרשימת השמעה אחרת כבר יש את השם הזה
unknown-playlist = רשימת ההשמעה כבר אינה קיימת
playlist-changed = רשימת ההשמעה השתנתה; יש לרענן אותה לפני העריכה
playlist-followed = רשימת ההשמעה הזו במעקב, ולכן רק העורכים שלה יכולים לשנות אותה
not-a-list = חיפוש שמור מתמלא מעצמו; אי אפשר להוסיף אליו שירים, להסיר אותם או להזיז אותם
not-a-saved-search = לרשימת השמעה של שירים אין חיפוש לעדכן
invalid-picture = התמונה אינה נתמכת או גדולה מדי
invalid-uri = כתובת המסמך אינה נתמכת
catalog-version = גרסת קטלוג המסמכים { $found } חדשה מזו שהבנייה הזו תומכת בה
unknown-track = הרצועה המבוקשת אינה בספרייה
no-lab-scenes = הבנייה הזו אינה כוללת סצנות מעבדה
no-such-scene = אין סצנת מעבדה בשם { $asked }
scene-unbuilt = לא ניתן היה לבנות את סצנת המעבדה { $scene }
too-many-bands = אקולייזר מחזיק לכל היותר { $most } פסים, לא { $found }
band-frequency = פס { $band } חייב להיות בין { $lowest } Hz לבין { $highest } kHz, לא { $hertz } Hz
band-gain = פס { $band } יכול להגביר או להחליש לכל היותר { $most } dB, לא { $decibels } dB
band-q = ערך ה-Q של פס { $band } חייב להיות בין { $least } לבין { $most }, לא { $q }
band-channels = פס { $band } אינו מושמע באף ערוץ
preamp-range = מגבר הקדם יכול להעלות או להנמיך לכל היותר { $most } dB, לא { $decibels } dB
profile-too-loud = הפרופיל הזה מגביר את הצליל עד { $peak } dB, מעבר ל-{ $most } dB שפרופיל רשאי להגיע אליהם
listening-test-trials = מבחן האזנה מכיל בין ניסיון אחד ל-{ $most } ניסיונות, לא { $trials }
listening-test-nothing-to-test = בעקומה אין פסים ואין מגבר קדם, ולכן אין מה להשוות לעקיפה שלה
listening-test-levels = לא ניתן להתאים את העוצמה של העקומה לעקיפה שלה, שכן ההפרש ביניהן הוא { $millibels ->
    [one] אלפית דציבל אחת
    [two] שתי אלפיות דציבל
   *[other] { $millibels } אלפיות דציבל
}, ולכן היא אינה נבחנת
listening-test-finished = במבחן ההאזנה הזה לא נשאר ניסיון לענות עליו
buffer-range = אורך מאגר של { $milliseconds } ms חורג מהטווח 50 עד 2000 ms
closed = הנגן נסגר
no-zone = אין אזור { $zone }
zone-unnamed = לאזור חייב להיות שם
first-zone-stays = האזור הראשון נשאר
speed-out-of-range = מהירות היא מ-{ $slowest }× עד { $fastest }× מהמהירות של השיר עצמו, לא { $rate }×
unknown-queue-row = אין שורת תור שהמזהה שלה { $queue_id }
queue-row-out-of-range = שורה { $row } נמצאת מחוץ לתור שיש בו { $rows } שורות
sync = סנכרון המכשירים לא הצליח { $op }
sync-off = סנכרון המכשירים כבוי. יש להפעיל אותו במכשירים.
no-pairing-code = סנכרון המכשירים ממתין לשמירת קוד צימוד במכשיר הזה
unknown-sync-device = אין מכשיר מסונכרן בשם הזה
nothing-handed-off = המכשיר הזה אינו מנגן דבר שנמצא כאן
unknown-received-song = השיר ההוא ממכשיר אחר כבר אינו ממתין
received = לא ניתן היה { $op } את השיר ממכשיר אחר
musicbrainz-copy-not-removed = לא ניתן היה להסיר את העותק של MusicBrainz: { $source }
musicbrainz-copy-removal-not-kept = העותק של MusicBrainz הוסר, אך הטלפון הזה לא הצליח לציין שאין להוריד אותו שוב: { $source }
sync-certificate = הקובץ הזה אינו אישור שהמכשיר הזה יכול לסמוך עליו: { $source }
sync-certificate-file = לא ניתן היה { $op } את האישור של השרת
layout-unreadable = לא ניתן לקרוא את הפריסה: { $source }
recompress-staging = לא ניתן היה ליצור את העותק הדחוס מחדש: { $source }
recompress-failed = לא ניתן היה לדחוס מחדש את השיר: { $source }
unknown-recompress-stage = העותק הדחוס מחדש הזה כבר אינו נשמר
recompress-not-written = בשיר יש { $written } בייטים ואילו בעותק הדחוס מחדש שלו { $staged }, ולכן העותק לא נלקח
tags-unwritable = אי אפשר לכתוב תגיות לסוג כזה של קובץ
tags-unconfirmed = הקובץ לא נקרא חזרה עם התגיות שנכתבו
tags-document = בקובץ השיר לא ניתן היה { $op }
tags-unrestored = קובץ השיר נשאר פגום בגלל כתיבה שנכשלה, ולא ניתן היה להחזיר אותו; המקור שלו נשמר בנתיב { $kept }
tag-number = מספר רצועה או דיסק חייב להיות מספר שלם גדול מאפס
no-lyrics-kept = לא נשמרו מילים לשיר הזה
lyrics-cannot-stand-beside = התיקייה שממנה ניתנה הגישה לשיר אינה מאפשרת כתיבת קובץ מילים לצדו
lyrics-unsaved = לא ניתן היה לשמור את המילים לצד השיר
lyrics-document = לא ניתן היה { $op } את קובץ המילים שלצד השיר
lyrics-document-unread = לא ניתן היה לקרוא את קובץ המילים שלצד השיר
sheet-read = לקרוא
sheet-made = ליצור
sheet-opened = לפתוח
sheet-written = לכתוב
impulse-extension = קובץ תיקון חדר חייב להיות קובץ שמע
impulse-too-large = קובץ תיקון החדר גדול ממה שטלפון שומר
impulse-not-staged = אין קובץ תיקון חדר בהכנה
no-impulse = בקובץ אין תגובה שתיקון חדר יכול להשתמש בה
impulse-pair = שתי תגובות הרמקולים אינן זוג: { $source }
impulse-file = לא ניתן היה { $op } את קובץ תיקון החדר
folder = לא ניתן היה ליצור את תיקיית האפליקציה
store-created = ליצור
store-opened = לפתוח
store-laid-out = לבנות
store-read = לקרוא
store-written = לכתוב
download-opened = לפתוח
download-read = לקרוא
download-written = לכתוב
download-finished = לסיים
rewrite-copied-aside = להעתיק לצד כדי לערוך
rewrite-recorded = לרשום כדי שאפשר יהיה להחזיר
rewrite-opened = לפתוח לכתיבה
rewrite-written = לכתוב
rewrite-read-back = לקרוא חזרה
sync-start = להתחיל
sync-mint = ליצור קוד צימוד חדש
sync-read-code = לקרוא את קוד הצימוד הזה
sync-missing = לפרט את השירים שחסרים במכשיר הזה
sync-keep = לשמור את השינויים שלך
sync-handoffs = לקרוא מה מכשירים אחרים מנגנים
sync-forget = לשכוח את המכשיר הזה
received-opened = לפתוח
received-copied = להעתיק
received-finished = לסיים
impulse-kept = לשמור
impulse-found = למצוא
impulse-removed = להסיר
quick-connect-off = בשרת הזה Quick Connect כבוי, ולכן יש להתחבר עם הסיסמה
sign-in-cancelled = ההתחברות בוטלה
history-file = לא ניתן היה { $op } את קובץ היסטוריית ההאזנה
history-file-read = לקרוא
history-file-written = לכתוב
no-history-user = יש לציין את שם המשתמש { $service ->
    [lastfm] ב-Last.fm
   *[listenbrainz] ב-ListenBrainz
} שההאזנות שלו יובאו, או לשמור קודם חשבון בשבילו
no-lastfm-application = יש להזין קודם את מפתח ה-API ואת הסוד המשותף של אפליקציית Last.fm
lossy-for-a-replacement = הקובץ שהורד הוא עם אובדן, ואילו התבקש עותק ללא אובדן כגרסה באיכות גבוהה יותר
not-a-variant = העותק הזה אינו נשמר כגרסה של השיר הזה
explore-already-held = השיר הזה כבר בספרייה שלך.
on-the-air = התחנה הזאת מוזרמת בלבד, ולכן אי אפשר להוריד אותה
station-silent = לתחנה לא היה מה לנגן כרגע
