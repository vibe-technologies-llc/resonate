what-the-rankings-count = הדירוגים סופרים את השירים שעדיין נמצאים בספרייה שלך.
nothing-played = לא הושמע דבר בשנת { NUMBER($year, useGrouping: "false") }
play-something = אחרי שינוגן משהו, כאן יתמלא מעצמו.
song-of-the-year = השיר שלך של השנה
artist-of-the-year = האמן שלך של השנה
album-of-the-year = האלבום שלך של השנה
genre-of-the-year = הז׳אנר שלך של השנה
my-year = שנת { NUMBER($year, useGrouping: "false") } שלי ב-Resonate
of-music = { $listened } של מוזיקה
top-song = השיר המוביל: { $song }
top-artist = האמן המוביל: { $artist }
top-album = האלבום המוביל: { $album }
top-genre = הז׳אנר המוביל: { $genre }
longest-streak = { $count ->
    [one] הרצף הארוך ביותר: יום אחד
    [two] הרצף הארוך ביותר: יומיים
   *[other] הרצף הארוך ביותר: { $count } ימים
}
lossless = { $share } ללא אובדן
across-the-days = { $across }, לאורך { $days }
your-year = השנה שלך
biggest-month = החודש הגדול ביותר שלך היה { $month }
your-day = היום שלך
listened-most-at = הכי הרבה האזנת בשעה { $hour }:00
biggest-day-was = היום הגדול ביותר שלך היה { $date }: { $listened }
your-streak = הרצף שלך
in-a-row = { $days } ברציפות
streak-from = החל מתאריך { $date }. { $biggest }
your-biggest-day = היום הגדול ביותר שלך
joined-your-library = נוספו לספרייה שלך: { $songs }.
new-to-you = חדש בשבילך
heard-for-the-first-time = נשמעו לראשונה: { $songs }
new-to-your-library = חדש בספרייה שלך
your-sound = הצליל שלך
above-cd-quality = { $share } מעל איכות CD. נספר מתוך השירים שבספרייה שלך.
where-it-began = איפה הכול התחיל
by-on = { $by }, בתאריך { $on }
only-on = בתאריך { $on }
that-was-your-year = זו הייתה שנת { NUMBER($year, useGrouping: "false") } שלך
named-by = { $name } מאת { $by }
songs = { $count ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $count } שירים
}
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
days = { $count ->
    [one] יום אחד
    [two] יומיים
   *[other] { $count } ימים
}
minutes = { $count ->
    [one] דקה אחת
    [two] שתי דקות
   *[other] { $count } דקות
}
hours = { $count ->
    [one] שעה אחת
    [two] שעתיים
   *[other] { $count } שעות
}
small-hours = השעות הקטנות של הלילה שייכות לך.
start-the-day = היום שלך מתחיל במוזיקה.
mornings = לבקרים שלך יש פסקול.
afternoons = לשעות אחר הצהריים שלך יש פסקול.
evenings = לערבים שלך יש פסקול.
late = אצלך המוזיקה מתנגנת עד מאוחר.
