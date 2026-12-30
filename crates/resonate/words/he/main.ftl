cover-art = עטיפת האלבום
taken-away = (הוסר)
rating = דירוג
unknown = לא ידוע
none = אין
the-network = הרשת
a-device = התקן
the-graph = הגרף
nothing-plugged-in = { $port } (אין דבר מחובר)
plugged-in = { $port } (מחובר)
volume-in-software = { $port }, עוצמה בתוכנה
volume-on-the-hardware = { $port }, עוצמה בחומרה
volume-always-on-the-device = { $port }, העוצמה תמיד בהתקן
heard-at = { $port } ברמה { $level }
muted = { $port }, מושתק
scanned = התגלו { $discovered } | נוספו { $added } | עודכנו { $updated } | הוזזו { $moved } | הוסרו { $removed } | נכשלו { $failed }
cancelled = בוטל
carrying-on = ממשיך בבירור שריצה קודמת השאירה לא גמור
stopped-unreached = נעצר: לא ניתן היה להגיע אל מקור המידע בזמן בירור של { $asked }
stopped-refused-in-a-row = נעצר: מקור המידע המשיך לסרב, בפעם האחרונה בזמן בירור של { $asked }
stopped-offline = נעצר: online כבוי
stopped-metered = נעצר: החיבור מוגבל בנפח, ו-enrich-on-metered כבוי
nothing-asked = לא נשאל דבר
asked-release = הוצאה
asked-find-release = חיפוש הוצאה
asked-recording = הקלטה
asked-isrc = הקלטה לפי ה-ISRC שלה
asked-find-recording = חיפוש הקלטה
asked-release-group = קבוצת הוצאות
asked-find-release-group = חיפוש קבוצת הוצאות
asked-artist = אמן
asked-find-artist = חיפוש אמן
asked-release-groups-of-artist = ההוצאות של אמן
asked-releases-of-group = ההדפסות של הוצאה
asked-releases-of-artist = ההדפסות של אמן
asked-cover = עטיפה
asked-portrait = תמונת אמן
asked-biography = ביוגרפיה של אמן
asked-lyrics = מילים
asked-devices = ההתקנים שנמדדו
asked-correction = תיקון שנמדד
asked-recognise = זיהוי
asked-submit = שליחה של מה שנשמע
asked-love = מועדף שנשלח לשירות האזנה
asked-token = בדיקה של אסימון של שירות האזנה
asked-history = עמוד ממה ששירות האזנה שמע
asked-stream-link = חיפוש המקום שבו רצועה זמינה להזרמה
asked-follow-link = מה שקישור מציין
asked-share-file = העלאת קובץ ציבורית
asked-latest-release = הגרסה האחרונה של Resonate
asked-spotify-account = התחברות לחשבון Spotify
nothing-wanted = אין דבר מבוקש
held = בספרייה
gave-up = הבירור נפסק לאחר { $tries ->
    [one] ניסיון אחד
    [two] שני ניסיונות
   *[other] { $tries } ניסיונות
}
again-in = { $standing }, שוב בעוד { $left }
due-again = { $standing }, מועד הבירור הגיע
offered = הוצע
due = מועד הבירור הגיע
unanswered = לא נענה
no-match = ללא התאמה { $misses } מתוך { $tries }
lasting-minutes = { $minutes } דק׳
lasting-hours = { $hours } שע׳
lasting-hours-and-minutes = { $hours } שע׳ { $minutes } דק׳
read-the-rest = { $releases ->
    [one] נקראה עוד הוצאה אחת
    [two] נקראו עוד שתי הוצאות
   *[other] נקראו עוד { $releases } הוצאות
} מהדיסקוגרפיה של { $artist }
dismissed-beside = { $dismissed } הוסתרו; להצגתם מחדש: --bring-back
brought-back = הוחזרו { $tracks ->
    [one] רצועה אחת שהוסתרה
    [two] שתי רצועות שהוסתרו
   *[other] { $tracks } רצועות שהוסתרו
}, { $releases ->
    [one] והוצאה אחת שהוסתרה
    [two] ושתי הוצאות שהוסתרו
   *[other] ו-{ $releases } הוצאות שהוסתרו
}
nothing-missing = אין דבר חסר
nothing-of-missing = אין דבר חסר מתוך { $artist }
missing-across = { $tracks ->
    [one] רצועה אחת חסרה
    [two] שתי רצועות חסרות
   *[other] { $tracks } רצועות חסרות
} { $albums ->
    [one] באלבום אחד
    [two] בשני אלבומים
   *[other] ב-{ $albums } אלבומים
} · { $releases ->
    [one] הוצאה אחת שאינה בספרייה
    [two] שתי הוצאות שאינן בספרייה
   *[other] { $releases } הוצאות שאינן בספרייה
}
tracks-missing = רצועות חסרות
every-track-held = כל רצועות ההוצאות שהקטלוג מכיר נמצאות בספרייה
releases-not-held = הוצאות שאינן בספרייה
every-release-held = כל הוצאה של אמן שבספרייה נמצאת בספרייה
credits-unread = MusicBrainz מייחס לאמן { $artist } עוד { $groups ->
    [one] קבוצת הוצאות אחת שלא נקראה
    [two] שתי קבוצות הוצאות שלא נקראו
   *[other] { $groups } קבוצות הוצאות שלא נקראו
}
yes = כן
no-provider = לא נרשם אף ספק
polled = נשאלו { $asked } | הוצעו { $offered } | נשמרו { $kept } | לא נשמרו { $unkept } | ללא תוצאה { $nothing } | סורבו { $refused } | באיחור { $late }
forgot = { $root } הוסר מהספרייה
forgot-delivered = הרצועה שנמסרה { $path } הוסרה
forgot-gone = { $tracks ->
    [one] רצועה אחת שנעלמה מהתיקייה { $folder } הוסרה
    [two] שתי רצועות שנעלמו מהתיקייה { $folder } הוסרו
   *[other] { $tracks } רצועות שנעלמו מהתיקייה { $folder } הוסרו
}
forgot-nothing = { $path } אינו תיקיית ספרייה, רצועה שנמסרה או תיקייה שמחזיקה רצועה שנעלמה
copies = { $copy } הוא עותק של { $kept }
differs = { $path } ממוספר כמו עותק אך שונה ממנו, ולכן הוא נשאר
to-fold = { $copies ->
    [one] עותק אחד לאיחוד
    [two] שני עותקים לאיחוד
   *[other] { $copies } עותקים לאיחוד
}; לביצוע: --apply
folded = { $copies ->
    [one] עותק אחד אוחד והועבר לאשפה
    [two] שני עותקים אוחדו והועברו לאשפה
   *[other] { $copies } עותקים אוחדו והועברו לאשפה
}
trash-refused = { $kept ->
    [one] עותק אחד שהאשפה לא קיבלה נשאר במקומו
    [two] שני עותקים שהאשפה לא קיבלה נשארים במקומם
   *[other] { $kept } עותקים שהאשפה לא קיבלה נשארים במקומם
}
changed-since-found = { $path } השתנה מאז שנמצא, ולכן הוא נשאר
left-beside = { $path } נשאר במקומו, האשפה לא קיבלה אותו
plays = { $plays ->
    [one] השמעה אחת
    [two] שתי השמעות
   *[other] { $plays } השמעות
}
favourite-plays = מועדף · { $plays }
not-favourite-plays = לא מועדף · { $plays }
nothing-to-tag = אין מה לתייג
lyric-lines = { $count ->
    [one] שורת מילים אחת
    [two] שתי שורות מילים
   *[other] { $count } שורות מילים
}
sheet-track = רצועה { $number } { $field }
written = נכתבו { $written } | שדות { $fields } | תמונות { $pictures } | דירוגים { $ratings }
would-write = ייכתבו { $written } | שדות { $fields } | תמונות { $pictures } | דירוגים { $ratings }
tagged = { $written } | כבר תואמים { $unchanged } | דולגו { $passed } | נסרקו { $walked }
nothing-written = לא נכתב דבר; לביצוע: --apply
nothing-to-put-back = אין הרצה שבוצעה שאפשר להחזיר
nothing-to-organise = אין מה לארגן
moved = הוזזו { $moved }
folders-pruned = תיקיות שנגזמו { $folders }
would-move = יוזזו { $moved }
folders-to-empty = תיקיות לריקון { $folders }
organised = { $moved } | במקומם { $unchanged } | לא זוהו { $unidentified } | התנגשו { $collided } | נכשלו { $failed } | { $folders }
nothing-moved = לא הוזז דבר; לביצוע: --apply
refused-with = { $standing }: { $why } { $with }
refused-kind = { $standing }: { $why } ({ $kind })
refused = { $standing }: { $why }
unidentified = אין דבר שמציין אלבום לתייק אותו תחתיו
loose = הוא היה נוחת חופשי בשורש
collided = הוא היה מתנגש עם
shares-a-sheet = הוא היה מופרד מקובץ אחר שמצוין על ידי
named-from-above = הוא נחתך על ידי גיליון בתיקייה שמעליו,
out-of-reach = הנתיב שלו היה ארוך ממה ש-Windows מקבלת
source-gone = הוא כבר אינו במקום שהקטלוג מציין
unmoved = מערכת הקבצים סירבה להעברה
explain-source = מקור: { $spec }
explain-dsd = dsd: { $rate } ({ $hertz } Hz, סיבית אחת)
explain-sink = התקן: { $description } ({ $name })
explain-output = פלט: { $stream } [{ $mode }]
explain-words = מילות דגימה: הוצעו בגודל { $offered }; ההתקן מציין { $named }
explain-remix = מיקס ערוצים: { $from } -> { $to }
explain-remix-folded = מיקס ערוצים: { $from } -> { $folded } -> { $to }
explain-resample = דגימה מחדש: { $from } -> { $to } [{ $quality }, פאזה { $phase }]
explain-eq = אקולייזר: { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}, שיא { $peak } dB, מגבר קדם { $preamp }
explain-eq-unbound = אקולייזר: מופעל, אך שום דבר שמשויך להתקן הזה אינו מעצב את הצליל
explain-room = חדר: { $taps } taps לכל ערוץ על פני { $channels } ערוצים, נמדד בקצב { $rate }
found-as-it-plays = נמצא תוך כדי ניגון
studied-at = נבחן ב-{ $kilohertz } kHz
explain-restore = שחזור: { $restoration }, מקודד בקודק { $tuning }, קיר החיתוך שלו { $wall }
explain-sing-along = קריוקי: המרכז מבוטל מעל { $hertz } Hz, הבס שמתחתיו נשמר
explain-crossfeed = crossfeed: { $crossfeed }
explain-balance = איזון: { $side ->
    [left] { $percent }% שמאלה
   *[right] { $percent }% ימינה
}
explain-swap = ערוצים: שמאל וימין מוחלפים
explain-polarity = קוטביות: { $channels ->
    [left] שמאל הפוך
    [right] ימין הפוך
   *[both] שני הערוצים הפוכים
}
explain-guard = הגנה: שיאים אמיתיים נשמרים מתחת לרמה -0.1 dBTP
explain-dither = דיתרינג: ל-{ $depth } [{ $shaping }]
explain-dop = dop: { $reading }
quality-low-latency = השהיה נמוכה
quality-balanced = מאוזן
quality-high = גבוהה
quality-very-high = גבוהה מאוד
phase-linear = לינארית
phase-intermediate = ביניים
phase-minimum = מינימלית
tuning-mp3 = MP3
tuning-aac = AAC
tuning-vorbis = Vorbis
shaping-flat = שטוח
shaping-lipshitz = lipshitz
shaping-threshold = threshold
above-nyquist = { $bands ->
    [one] פס אחד נמצא מעל תדר נייקוויסט של הפלט ואינו מופעל
    [two] שני פסים נמצאים מעל תדר נייקוויסט של הפלט ואינם מופעלים
   *[other] { $bands } פסים נמצאים מעל תדר נייקוויסט של הפלט ואינם מופעלים
}
dop-packed = נארז מעל PCM, ללא שינוי
dop-off = הומר ל-PCM בדצימציה; dop כבוי
dop-inexact = הומר ל-PCM בדצימציה; ההתקן אינו מקבל את הנושא במדויק
dop-gain = הומר ל-PCM בדצימציה; שלב הגבר היה משכתב את הסימנים
a-list-kept-in = רשימה { $order }
a-list = רשימה
itself-with = מעצמה, { $text }
itself = מעצמה
in-order = בסדר לפי { $order }
in-reverse-order = בסדר הפוך לפי { $order }
by-album = אלבום
by-artist = אמן
by-title = כותרת
by-length = משך
by-file-name = שם קובץ
renamed = { $name } נקראת עכשיו { $into }
exported = { $rows ->
    [one] נכתבה שורה אחת מתוך { $name } אל { $path } בפורמט { $format }
    [two] נכתבו שתי שורות מתוך { $name } אל { $path } בפורמט { $format }
   *[other] נכתבו { $rows } שורות מתוך { $name } אל { $path } בפורמט { $format }
}
back-in-hand = { $name } שוב בסדר ידני, ושורה שתתווסף אליה תיכנס בסוף
holds-nothing = { $name } ריקה, אין בה מה לנגן
copied = { $copied } מתוך { $name } הועתקו אל { $target }; מספר הרצועות בה כעת: { $held }
query-revised = רשימת ההשמעה { $name } מתמלאת מעכשיו מעצמה{ $matching }; מספר הרצועות בה כעת: { $held }
query-saved = רשימת ההשמעה { $name } מתמלאת מעצמה{ $matching }; מספר הרצועות בה כעת: { $held }
reads-as = פירוש החיפוש: { $reads }
whatever-matches = מתוך כל מה שמתאים לחיפוש { $text }
the-whole-library = מתוך כל הספרייה
added = { $added } נוספו אל { $name }; מספר הרצועות בה כעת: { $held }
imported = { $name }: נקרא כקובץ { $format } בקידוד { $encoding }, נוספו { $added }; מספר הרצועות בה כעת: { $held }
already-in-order = { $name } כבר בסדר הזה
reordered = { $moved ->
    [one] שורה אחת של { $name } הועברה לסדר הזה
    [two] שתי שורות של { $name } הועברו לסדר הזה
   *[other] { $moved } שורות של { $name } הועברו לסדר הזה
}
kept-already = { $name } נשמרת { $order }, והיא כבר הייתה בו
now-kept = { $moved ->
    [one] { $name } נשמרת { $order }, ושורה אחת הוכנסה לסדר הזה
    [two] { $name } נשמרת { $order }, ושתי שורות הוכנסו לסדר הזה
   *[other] { $name } נשמרת { $order }, ו-{ $moved } שורות הוכנסו לסדר הזה
}
all-there = כל שורה של { $name } עדיין מציינת קובץ שקיים
tidied = { $dropped ->
    [one] שורה אחת של { $name } שהקובץ שלה נעלם הוסרה
    [two] שתי שורות של { $name } שהקבצים שלהן נעלמו הוסרו
   *[other] { $dropped } שורות של { $name } שהקבצים שלהן נעלמו הוסרו
}
none-doubled = כל שורה של { $name } מציינת קובץ שאף שורה אחרת אינה מציינת
folded-doubles = { $dropped ->
    [one] שורה כפולה אחת של { $name } אוחדה עם זו שמעליה
    [two] שתי שורות כפולות של { $name } אוחדו עם אלה שמעליהן
   *[other] { $dropped } שורות כפולות של { $name } אוחדו עם אלה שמעליהן
}
pinned = { $name } מוצמדת ועומדת בראש הרשימה
unpinned = { $name } אינה מוצמדת עוד ותופסת את מקומה לפי הסדר שבו הרשימה נקראת
discarded-search = { $name } נמחקה, וגם החיפוש שממנו התמלאה
discarded-empty = { $name } נמחקה; היא הייתה ריקה
discarded = { $held ->
    [one] { $name } נמחקה יחד עם השורה שהחזיקה; הקובץ נשאר במקומו
    [two] { $name } נמחקה יחד עם שתי השורות שהחזיקה; הקבצים נשארים במקומם
   *[other] { $name } נמחקה יחד עם { $held } השורות שהחזיקה; הקבצים נשארים במקומם
}
none-match = בשורות של { $name } אין התאמה לחיפוש { $text }, ולכן לא הוסרה אף שורה
took-out = { $dropped ->
    [one] הוסרה שורה אחת שמתאימה לחיפוש { $text } מתוך { $name }
    [two] הוסרו שתי שורות שמתאימות לחיפוש { $text } מתוך { $name }
   *[other] הוסרו { $dropped } שורות שמתאימות לחיפוש { $text } מתוך { $name }
}
already-in-it = { $already ->
    [one] אחת כבר הייתה בה
    [two] שתיים כבר היו בה
   *[other] { $already } כבר היו בה
}
passed-over = { $passed } דולגו כי אינם מציינים קובץ מקומי
fell-short = { $short ->
    [one] הגיליון הצהיר על שורה אחת שלא החזיק
    [two] הגיליון הצהיר על שתי שורות שלא החזיק
   *[other] הגיליון הצהיר על { $short } שורות שלא החזיק
}
not-on-disk = { $missing ->
    [one] אחת מציינת קובץ שאינו קיים
    [two] שתיים מציינות קבצים שאינם קיימים
   *[other] { $missing } מציינות קבצים שאינם קיימים
}
queued-onto = { $queued } נוספו לתור של { $player }
moving-to = הנגינה של { $player } מועברת לאזור { $zone }
no-player = אף נגן של הגרסה הזו אינו פועל
nothing-queued = אין דבר בתור של { $player }
now-playing-playlist = { $player } מנגן את { $playlist }
in-the-background = הנגינה ברקע, ולכן לא נקרא אף מקש; לעצירה: fg ואז Ctrl+C
unknown-key = מקש לא מוכר { $key }; ? לעזרה
started = התחיל { $track }
finished = הסתיים { $track }
output = פלט { $stream } [{ $mode }] על { $sink }
underrun = חסרו { $missing } מסגרות (underrun)
failed = הנגינה נכשלה: { $track }
waits = { $track } ממתין להתקן
rejected = הפקודה { $command } נדחתה
untuned = החלון שכבר פתוח לא קיבל את ההגדרות שניתנו להרצה הזו
handed = הועבר לחלון שכבר פתוח בשם { $window }
output-bit-perfect = bit-perfect
output-repacked = נארז מחדש
output-dithered = עם דיתרינג
output-converted = הומר
