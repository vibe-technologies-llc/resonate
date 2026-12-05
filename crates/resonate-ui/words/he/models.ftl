read-a-cover = לקרוא עטיפה
read-a-portrait = לקרוא תמונת אמן
put-it-back = החזרה למצב הקודם
nothing-to-share = הרצועה הזו אינה בספרייה, ולכן אין קישור לשיתוף
no-link-to-share = אין קישור לרצועה הזו
no-link-to-share-any = אין קישור לאף אחת מהרצועות האלה
forgot-the-match = ההוצאה הזו בוטלה — הבירור הבא לא ייקח אותה שוב
took-the-pressing = ההדפסה הזו נבחרה לאלבום הזה
placed-on = הרצועה שויכה להוצאה הזו
took-the-recording = השיר הוא עכשיו ההקלטה הזו
not-taken = MusicBrainz כבר לא עונה על ההקלטה הזו
gave-the-isrc = ה-ISRC הזה ניתן לרצועה, והיא מבוררת לפי הקוד
the-rest-held-nothing = שאר הדיסקוגרפיה לא הכילה דבר ששווה לשמור
read-more-of-the-discography = { $count ->
    [one] הוצאה נוספת אחת מהדיסקוגרפיה נקראה
    [two] שתי הוצאות נוספות מהדיסקוגרפיה נקראו
   *[other] { $count } הוצאות נוספות מהדיסקוגרפיה נקראו
}
no-music-folder = יש לבחור תיקיית מוזיקה כדי לשמור בה שירים
no-title-to-keep = לשיר הזה אין כותרת שאפשר לשמור אותו תחתיה
already-held = כבר בספרייה שלך
already-walking = משימה אחרת של הספרייה עדיין רצה — יש לנסות שוב כשתסתיים
no-provider = לא הוגדר ספק שיוריד אותו
change-the-playlist = לשנות את רשימת ההשמעה
want-that-track = לסמן את הרצועה הזו כמבוקשת
stop-wanting-that-track = לבטל את הבקשה לרצועה הזו
dismiss-that = להסתיר את זה
bring-back-what-was-dismissed = להחזיר את מה שהוסתר
mark-it-a-favourite = לסמן כמועדף
take-it-out-of-the-favourites = להוציא מהמועדפים
hide-that-from-the-library = להסתיר את זה מהספרייה
show-that-in-the-library-again = להציג את זה בספרייה שוב
forget-that-delivery = להסיר את המשלוח הזה
forget-that-match = לבטל את ההתאמה הזו
take-that-pressing = לבחור את ההדפסה הזו
place-the-track-on-that-release = לשייך את הרצועה להוצאה הזו
treat-the-song-as-that-recording = להתייחס לשיר כאל ההקלטה הזו
give-the-track-that-isrc = לתת לרצועה את ה-ISRC הזה
look-up-that-song = לברר את השיר הזה
looking-up-the-song = בירור { $title } ב-MusicBrainz
song-looked-up-after-the-game = { $title } יבורר ב-MusicBrainz אחרי שהמשחק יסתיים
song-looked-up-next = { $title } יבורר ב-MusicBrainz אחרי שהבירור הנוכחי יסתיים
song-not-looked-up-offline = { $title } לא בורר: האפשרות ברשת כבויה בהגדרות
song-not-looked-up-metered = { $title } לא בורר: החיבור מוגבל, והגדרות ‹ ברשת משהות בו בירורים
song-found = { $title } נמצא ב-MusicBrainz, והפרטים שבו מולאו
song-unmatched = אין ב-MusicBrainz התאמה מדויקת עבור { $title }, ולכן שום דבר לא שונה
song-match-turned-down = MusicBrainz הציע את { $title } רק בהוצאה שנדחתה
song-lookup-refused = MusicBrainz דחה את הבירור של { $title } · יש לנסות שוב מאוחר יותר
song-lookup-unreached = לא ניתן היה לפנות אל MusicBrainz כדי לברר את { $title } · יש לבדוק את החיבור
song-lookup-stopped = הבירור של { $title } הופסק
read-the-rest-of-the-discography = לקרוא את שאר הדיסקוגרפיה
keep-that-version = לשמור את הגרסה הזו
put-that-back = להחזיר את זה
do-that-again = לבצע את זה שוב
the-cookies-lapsed = העוגיות פגו בשיר “{ $song }”. יש להתחבר שוב ל-YouTube, והשאר נשאר בתור
premium-lost = בחשבון הזה כבר אין Premium, ולכן השיר “{ $song }” והשאר נשארים בתור עד שיחזור
yt-dlp-missing = yt-dlp חסר. יש להתקין אותו, והשיר “{ $song }” והשאר נשארים בתור
the-service-stopped-answering = השירות הפסיק להשיב בשיר “{ $song }”, ולכן השאר נשאר בתור
kept-songs = { $count ->
    [one] שיר אחד נשמר
    [two] שני שירים נשמרו
   *[other] { $count } שירים נשמרו
}
songs-not-kept = { $count ->
    [one] שיר אחד לא נשמר
    [two] שני שירים לא נשמרו
   *[other] { $count } שירים לא נשמרו
}
kept-some-songs-not-others = נשמרו: { $landed ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $landed } שירים
}; לא נשמרו: { $missed ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $missed } שירים
}
keep-the-song = לשמור את השיר
list-kept = { $name }: { $queued } בתור, { $held } כבר בספרייה
list-kept-leaving-out = { $name }: { $queued } בתור, { $held } כבר בספרייה, { $unnamed } הושמטו ללא כותרת
turn-online-on-to-read-a-playlist = יש להפעיל את ההגדרה ברשת כדי לקרוא רשימת השמעה מהקישור שלה
the-link-names-no-playlist-any-more = הקישור כבר לא מציין אף רשימת השמעה
read-the-playlist-from-its-link = לקרוא את רשימת ההשמעה מהקישור שלה
add-the-album = להוסיף את האלבום
open-the-album = לפתוח את האלבום
open-the-artist = לפתוח את האמן
download-the-missing-tracks = להוריד את הרצועות החסרות
replace-the-lossy-songs = לשמור את הגרסאות באיכות גבוהה יותר
read-that-album-s-pressings = לקרוא את ההדפסות של האלבום הזה
turn-online-on-to-upload-a-file = יש להפעיל את ההגדרה ברשת כדי להעלות קובץ
uploading-file-to-0x0 = העלאת קובץ ל-0x0.st…
public-0x0-file-link-is-on-the = הקישור הציבורי לקובץ ב-0x0.st הועתק ללוח
only-whole-local-files-can-be-uploaded = בגרסה הזו אפשר להעלות רק קבצים מקומיים שלמים
upload-the-file-to-0x0 = להעלות את הקובץ ל-0x0.st
nothing-shown-was-left-to-take-out = לא נשאר דבר מהמוצג להוצאה
already-in-that-order = כבר בסדר הזה
back-in-hand-a-row-added-now = חזרה לידיים: שורה שתתווסף עכשיו תנחת בסוף
kept-in-that-order-and-it-was = נשמר בסדר הזה, והוא כבר היה בו
every-row-names-a-file-that-is = כל שורה מציינת קובץ שקיים ומופיע פעם אחת
count-that-play = לספור את ההשמעה הזו
nothing-left-to-put-back = לא נשאר דבר להחזיר
nothing-left-to-do-again = לא נשאר דבר לבצע שוב
read-the-library = לקרוא את הספרייה
keep-the-lyrics-timing = לשמור את תזמון המילים
send-the-earlier-plays = לשלוח את ההשמעות הקודמות
look-for-the-missing-covers-again = לחפש שוב את העטיפות החסרות
start-the-scan = להתחיל את הסריקה
finish-the-scan = לסיים את הסריקה
start-the-lookup = להתחיל את הבירור
finish-the-lookup = לסיים את הבירור
keep-the-tracks-in-the-vault = לשמור את הרצועות בכספת
ask-the-providers = לפנות לספקים
the-songs-could-not-be-kept = לא ניתן היה לשמור את השירים
write-the-tags-into-the-files = לכתוב את התגיות לקבצים
put-the-files-in-order = לסדר את הקבצים
drop-that-library-folder = להסיר את תיקיית הספרייה הזו
the-library-is-up-to-date = הספרייה מעודכנת
stopped-early = , הופסק מוקדם
no-file-needed-moving = אף קובץ לא היה צריך לעבור
no-file-needed-its-tags-written = לאף קובץ לא היה צריך לכתוב תגיות
the-vault-already-holds-every-track-it = הכספת כבר מחזיקה כל רצועה שאפשר
delete-that-track = למחוק את הרצועה הזו
delete-those-tracks = למחוק את הרצועות האלה
nothing-in-the-inbox-filled-a-want = שום דבר בתיקיית הקבלה לא מילא בקשה
share-that-track = לשתף את הרצועה הזו
share-those-tracks = לשתף את הרצועות האלה
nothing-was-dismissed = שום דבר לא הוסתר
keep-how-long-that-was-heard = לשמור כמה זמן זה נשמע
unnamed-playlist = רשימת השמעה { $id }
kept-in-step-with-its-link = { $name } מסונכרנת עם הקישור שלה
stays-as-it-stands = { $name } נשארת כפי שהיא
forgot-the-delivered = המשלוח של { $title } הוסר מהרשימה
started = נוצרה { $name } · { $undo }
started-with = { $count ->
    [one] נוצרה { $name } עם רצועה אחת · { $undo }
    [two] נוצרה { $name } עם שתי רצועות · { $undo }
   *[other] נוצרה { $name } עם { $count } רצועות · { $undo }
}
fills-itself = { $name } מתמלאת מעצמה, ומכילה כעת { $held }
fills-itself-from-the-new-search = { $name } מתמלאת מהחיפוש החדש, ומכילה כעת { $held }
discarded = { $name } הושלכה · { $undo }
made = נוצרה { $name } · { $undo }
took-rows-out = { $count ->
    [one] שורה אחת הוצאה
    [two] שתי שורות הוצאו
   *[other] { $count } שורות הוצאו
}
wrote-rows = { $count ->
    [one] שורה אחת נכתבה אל { $path } בפורמט { $format }
    [two] שתי שורות נכתבו אל { $path } בפורמט { $format }
   *[other] { $count } שורות נכתבו אל { $path } בפורמט { $format }
}
moved-rows-into-that-order = { $count ->
    [one] שורה אחת הועברה לסדר הזה
    [two] שתי שורות הועברו לסדר הזה
   *[other] { $count } שורות הועברו לסדר הזה
}
kept-in-that-order-and-rows-moved = { $count ->
    [one] נשמר בסדר הזה, ושורה אחת הועברה אליו
    [two] נשמר בסדר הזה, ושתי שורות הועברו אליו
   *[other] נשמר בסדר הזה, ו-{ $count } שורות הועברו אליו
}
removed-missing-or-doubled-rows = { $count ->
    [one] שורה אחת חסרה או כפולה הוסרה
    [two] שתי שורות חסרות או כפולות הוסרו
   *[other] { $count } שורות חסרות או כפולות הוסרו
}
the-models-edit = העריכה של המודל: { $saying }
gone-again = { $name } נעלמה שוב
it-is-again = השם חזר להיות { $name }
fills-itself-from-the-search-it-had = { $name } מתמלאת שוב מהחיפוש שהיה לה
put-back = { $name } הוחזרה
took-back-out-what-went-in = מה שנכנס לרשימת ההשמעה { $name } הוצא שוב
put-back-in-what-went-out = מה שיצא מרשימת ההשמעה { $name } הוחזר
put-back-in-the-order-it-was-in = { $name } הוחזרה לסדר שבו הייתה
put-back-the-rows-held-before-refreshed = השורות שהיו ברשימת ההשמעה { $name } לפני הרענון הוחזרו
started-again = { $name } נוצרה שוב
fills-itself-from-the-search-it-was-given = { $name } מתמלאת מהחיפוש שניתן לה
put-back-into-what-had-gone-in = מה שנכנס לרשימת ההשמעה { $name } הוחזר
took-back-out-what-had-gone-out = מה שיצא מרשימת ההשמעה { $name } הוצא שוב
put-back-in-the-order-that-edit-left = { $name } הוחזרה לסדר שהעריכה ההיא השאירה
refreshed-from-its-link-again = { $name } רוענה מהקישור שלה שוב
tracks-added = { $count ->
    [one] רצועה אחת נוספה
    [two] שתי רצועות נוספו
   *[other] { $count } רצועות נוספו
}
tracks-updated = { $count ->
    [one] רצועה אחת עודכנה
    [two] שתי רצועות עודכנו
   *[other] { $count } רצועות עודכנו
}
tracks-moved = { $count ->
    [one] רצועה אחת הועברה
    [two] שתי רצועות הועברו
   *[other] { $count } רצועות הועברו
}
tracks-removed = { $count ->
    [one] רצועה אחת הוסרה
    [two] שתי רצועות הוסרו
   *[other] { $count } רצועות הוסרו
}
could-not-be-read = לא ניתן היה לקרוא { $count }
moved-files = { $count ->
    [one] קובץ אחד הועבר
    [two] שני קבצים הועברו
   *[other] { $count } קבצים הועברו
}
could-not-be-moved = לא ניתן היה להעביר { $count }
wrote-the-tags-into = { $count ->
    [one] התגיות נכתבו לקובץ אחד
    [two] התגיות נכתבו לשני קבצים
   *[other] התגיות נכתבו ל-{ $count } קבצים
}
kept-in-the-vault = { $count ->
    [one] רצועה אחת נשמרה בכספת · נחסכו { $saved }
    [two] שתי רצועות נשמרו בכספת · נחסכו { $saved }
   *[other] { $count } רצועות נשמרו בכספת · נחסכו { $saved }
}
could-not-delete-the-song = לא ניתן היה למחוק את “{ $title }” — לא ניתן היה להסיר את הקובץ שלו
deleted-the-song = “{ $title }” נמחק
deleted-the-song-leaving-files-beside = “{ $title }” נמחק — { $left ->
    [one] לא ניתן היה להסיר קובץ אחד שלצדו
    [two] לא ניתן היה להסיר שני קבצים שלצדו
   *[other] לא ניתן היה להסיר { $left } קבצים שלצדו
}
could-not-delete-some-songs = לא ניתן היה למחוק { $kept ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $kept } שירים
} מתוך { $asked ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $asked } שירים
} — לא ניתן היה להסיר את הקבצים שלהם
deleted-songs = { $count ->
    [one] שיר אחד נמחק
    [two] שני שירים נמחקו
   *[other] { $count } שירים נמחקו
}
deleted-songs-leaving-files-beside = נמחקו: { $count ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $count } שירים
} — { $left ->
    [one] לא ניתן היה להסיר קובץ אחד שלצדם
    [two] לא ניתן היה להסיר שני קבצים שלצדם
   *[other] לא ניתן היה להסיר { $left } קבצים שלצדם
}
find-the-identical-songs = לאתר את השירים הזהים
fold-the-identical-songs = לאחד את השירים הזהים
folded-identical-songs = { $count ->
    [one] שיר זהה אחד אוחד אל השיר שהוא מעתיק
    [two] שני שירים זהים אוחדו אל השירים שהם מעתיקים
   *[other] { $count } שירים זהים אוחדו אל השירים שהם מעתיקים
}
folded-identical-songs-some-kept = { $files ->
    [one] שיר זהה אחד אוחד
    [two] שני שירים זהים אוחדו
   *[other] { $files } שירים זהים אוחדו
} — { $kept ->
    [one] לא ניתן היה להסיר קובץ אחד
    [two] לא ניתן היה להסיר שני קבצים
   *[other] לא ניתן היה להסיר { $kept } קבצים
}
folded-identical-songs-some-changed = { $files ->
    [one] שיר זהה אחד אוחד
    [two] שני שירים זהים אוחדו
   *[other] { $files } שירים זהים אוחדו
} — { $changed ->
    [one] עותק אחד השתנה מאז שנמצא, ולכן נשאר
    [two] שני עותקים השתנו מאז שנמצאו, ולכן נשארו
   *[other] { $changed } עותקים השתנו מאז שנמצאו, ולכן נשארו
}
the-inbox-filled = { $count ->
    [one] תיקיית הקבלה מילאה בקשה אחת
    [two] תיקיית הקבלה מילאה שתי בקשות
   *[other] תיקיית הקבלה מילאה { $count } בקשות
}
could-not-be-kept = לא ניתן היה לשמור { $count }
replaced-lossy-songs = { $count ->
    [one] שיר אחד מנגן גרסה באיכות גבוהה יותר
    [two] שני שירים מנגנים גרסה באיכות גבוהה יותר
   *[other] { $count } שירים מנגנים גרסה באיכות גבוהה יותר
}
albums-and-artists-answered = השיבו: { $albums ->
    [one] אלבום אחד
    [two] שני אלבומים
   *[other] { $albums } אלבומים
} וגם { $artists ->
    [one] אמן אחד
    [two] שני אמנים
   *[other] { $artists } אמנים
}
lyrics-for-tracks = { $count ->
    [one] מילים לרצועה אחת
    [two] מילים לשתי רצועות
   *[other] מילים ל-{ $count } רצועות
}
songs-of-albums-not-held-learnt = { $count ->
    [one] שיר אחד מאלבומים שאינם בספרייה נלמד
    [two] שני שירים מאלבומים שאינם בספרייה נלמדו
   *[other] { $count } שירים מאלבומים שאינם בספרייה נלמדו
}
musicbrainz-unreached = לא ניתן היה לפנות אל MusicBrainz בזמן בירור של { $what } · { $said }
musicbrainz-refused-in-a-row = MusicBrainz המשיך לדחות את הבירורים, האחרון: { $what } · { $said }
lookup-held-offline = הבירור נעצר כשהאפשרות ברשת כובתה · { $said }
lookup-held-metered = הבירור נעצר בחיבור מוגבל, שהגדרות ‹ ברשת משהות בו בירורים · { $said }
links-on-the-clipboard = { $count ->
    [one] קישור אחד הועתק ללוח
    [two] שני קישורים הועתקו ללוח
   *[other] { $count } קישורים הועתקו ללוח
}
some-links-on-the-clipboard = { $held } מתוך { $asked ->
    [one] קישור אחד
    [two] שני קישורים
   *[other] { $asked } קישורים
} הועתקו ללוח
song-by-on-the-clipboard = { $artist } — { $title } הועתק ללוח
song-on-the-clipboard = { $title } הועתק ללוח
read-in = { $name }: נקרא בפורמט { $format } בקידוד { $encoding }, נוספו { $added }
already-in-it = { $count } כבר ברשימה
passed-over-naming-no-local-file = דולגו { $count } שאינם מציינים קובץ מקומי
naming-a-file-not-there = { $count } מציינים קובץ שאינו קיים
declared-and-not-held = { $count } שהגיליון הצהיר עליהם ושלא נמצאו
missing-tracks = { $count ->
    [one] רצועה חסרה אחת
    [two] שתי רצועות חסרות
   *[other] { $count } רצועות חסרות
}
unheld-releases = { $count ->
    [one] הוצאה אחת שאינה בספרייה
    [two] שתי הוצאות שאינן בספרייה
   *[other] { $count } הוצאות שאינן בספרייה
}
brought-back = הוחזרו: { $what }
both = { $one } וגם { $other }
as-its-link-has-it = { $name } תואמת את הקישור שלה
added-songs-to = { $added ->
    [one] שיר אחד נוסף אל { $name }
    [two] שני שירים נוספו אל { $name }
   *[other] { $added } שירים נוספו אל { $name }
}
took-songs-out-as-its-link-did = { $removed ->
    [one] שיר אחד הוצא מרשימת ההשמעה { $name }, כמו בקישור שלה
    [two] שני שירים הוצאו מרשימת ההשמעה { $name }, כמו בקישור שלה
   *[other] { $removed } שירים הוצאו מרשימת ההשמעה { $name }, כמו בקישור שלה
}
added-and-took-out = { $name } — נוספו: { $added ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $added } שירים
}, הוצאו: { $removed ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $removed } שירים
}
downloading-more = בהורדה: עוד { $count }
nothing-went-into = שום דבר לא נכנס אל { $name }
put-tracks-in = { $count ->
    [one] רצועה אחת הוכנסה אל { $name } · { $undo }
    [two] שתי רצועות הוכנסו אל { $name } · { $undo }
   *[other] { $count } רצועות הוכנסו אל { $name } · { $undo }
}
artists-counted = { $count ->
    [one] אמן אחד
    [two] שני אמנים
   *[other] { $count } אמנים
}
albums-counted = { $count ->
    [one] אלבום אחד
    [two] שני אלבומים
   *[other] { $count } אלבומים
}
tracks-counted = { $count ->
    [one] רצועה אחת
    [two] שתי רצועות
   *[other] { $count } רצועות
}
forget-what-was-fetched = לנקות את מה שהובא לשיר הזה
song-refreshed-next = ניקוי והבאה מחדש של { $title } אחרי שהבירור הנוכחי יסתיים
list-the-largest-files = להציג את הקבצים הגדולים ביותר
recompress-that-song = לדחוס מחדש את השיר הזה
recompress-every-flac = לדחוס מחדש כל קובץ FLAC
recompressed-smaller = “{ $title }” נדחס מחדש — מ-{ $before } ל-{ $after }
kept-as-it-was = “{ $title }” נשאר כפי שהיה, { $why }
recompressed-every-flac = { $smaller ->
    [one] קובץ אחד נכתב קטן יותר
    [two] שני קבצים נכתבו קטנים יותר
   *[other] { $smaller } קבצים נכתבו קטנים יותר
}, נחסכו { $saved } · { $kept ->
    [one] אחד נשאר כפי שהיה
    [two] שניים נשארו כפי שהיו
   *[other] { $kept } נשארו כפי שהיו
}{ $failed ->
    [0] {""}
   *[other] {" "}· לא ניתן היה לכתוב מחדש { $failed }
}
stopped-recompressing = הדחיסה מחדש הופסקה — { $said }
kept-no-smaller = כי הוא לא קטן יותר אחרי כתיבה מחדש
kept-unverified = כי העותק לא נקרא בחזרה כפי שנכנס
kept-changed-meanwhile = כי הקובץ השתנה בזמן שנכתב מחדש
kept-halted = כי התהליך הופסק לפני שהסתיים
kept-not-a-flac = כי הוא אינו קובץ FLAC
kept-vaulted = כי השיר שלו שמור בכספת
kept-cut-by-sheet = כי גיליון CUE חותך אותו לשירים
kept-outside-the-library = כי הוא אינו תחת אף תיקייה של הספרייה
kept-head-unread = כי לא ניתן היה לקרוא את כותרת ה-FLAC שלו
kept-beyond-the-encoder = כי הצליל שלו, { $rate } kHz ו-{ $bits } סיביות, חורג ממה שהמקודד כותב אלא אם נבחרה איכות נמוכה יותר
kept-tied-to-the-samples = כי בלוק { $block } שלו מחזיק נתונים על הצליל שעותק בקצב או בעומק חדש לא היה יכול לשאת
kept-disagrees-with-its-digest = כי הצליל שלו אינו תואם את סכום הביקורת שהוא נושא
kept-wider-than-its-depth = כי הדגימות שלו רחבות מהעומק שהוא מצהיר עליו
kept-turns-partway = כי הצליל שלו משנה צורה באמצע
kept-undecodable = כי לא ניתן היה לפענח את הצליל שלו
kept-silent = כי הוא אינו מכיל צליל
kept-held-under-other-names = כי הוא מקושר תחת שמות אחרים, שהיו משאירים את העותק הישן
kept-attributes-not-carried = כי לא ניתן היה להעניק לעותק את הבעלים, ההרשאות או המאפיינים של הקובץ
new-releases-found = { $count ->
    [one] הוצאה חדשה אחת מהאמנים שבספרייה, תחת הצעות
    [two] שתי הוצאות חדשות מהאמנים שבספרייה, תחת הצעות
   *[other] { $count } הוצאות חדשות מהאמנים שבספרייה, תחת הצעות
}
dismiss-the-new-release = להסתיר את ההוצאה החדשה
