removed = העותק של MusicBrainz הוסר.
none-was-held = לא היה עותק של MusicBrainz.
built = העותק של MusicBrainz נבנה בנתיב { $path } ({ $gigabytes } GB) תוך { $minutes ->
    [one] דקה אחת
    [two] שתי דקות
   *[other] { $minutes } דקות
}.
mirror-off = musicbrainz-mirror כבוי, ולכן בירורים אינם פונים אליו עד שיופעל.
none-held = אין עותק של MusicBrainz. ליצירת עותק: `resonate musicbrainz --build`
found = { $title } מאת { $credited }
held = הייצוא של { $dump } נמצא בנתיב { $path } ({ $gigabytes } GB).
held-though-off = הייצוא של { $dump } נמצא בנתיב { $path } ({ $gigabytes } GB), אף על פי ש-musicbrainz-mirror כבוי.
answers-kept = { $answers ->
    [one] תשובת בירור אחת נשמרת לשיתוף עם מכשירים מסונכרנים.
    [two] שתי תשובות בירור נשמרות לשיתוף עם מכשירים מסונכרנים.
   *[other] { $answers } תשובות בירור נשמרות לשיתוף עם מכשירים מסונכרנים.
}
replicated = העותק של MusicBrainz עוקב אחר השינויים עד חבילה { $to } ({ $changes ->
    [one] שינוי אחד
    [two] שני שינויים
   *[other] { $changes } שינויים
}, { $documents ->
    [one] רשומה אחת נכתבה מחדש
    [two] שתי רשומות נכתבו מחדש
   *[other] { $documents } רשומות נכתבו מחדש
}).
already-replicated = העותק של MusicBrainz כבר מכיל כל שינוי שפורסם, עד חבילה { $to }.
amended = הוא עוקב אחר השינויים של MusicBrainz עד חבילה { $sequence }, שהוחלה { $ago }.
packet-applied = חבילה { $sequence } מתוך { $newest } הוחלה ({ $changes ->
    [one] שינוי אחד
    [two] שני שינויים
   *[other] { $changes } שינויים
}).
packet-applied-to-the-newest = חבילה { $sequence } הוחלה ({ $changes ->
    [one] שינוי אחד
    [two] שני שינויים
   *[other] { $changes } שינויים
}).
