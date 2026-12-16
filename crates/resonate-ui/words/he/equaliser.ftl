this-devices-own-curve = העקומה של ההתקן הזה
every-other-devices-own-curve = העקומה של כל התקן אחר
own-curve-file = own curve.txt
measurement-lines-passed-over = { $lines ->
    [one] ; שורה אחת מהמדידה דולגה
    [two] ; שתי שורות מהמדידה דולגו
   *[other] ; { $lines } שורות מהמדידה דולגו
}
fitted = נשמר { $name }, { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}, בהתאמה אל { $aimed_at }: סטייה של { $before } dB לפני ו-{ $after } dB אחרי
measured = נמדד
measurement-stopped = המדידה הופסקה; לא נשמר דבר
nothing-heard = לא נשמע דבר — יש לוודא שהמיקרופון פועל ושאפשר לשמוע את הפלט
no-output-for-the-sweep = הפלט שדרכו אמורה להתנגן סריקת התדרים אינו קיים
sweep-lost-in-noise = המיקרופון שמע את החדר אבל לא סריקת תדרים מעל הרעש שלו — יש להשקיט את החדר, להגביר את העוצמה או לקרב את המיקרופון
sweep-unheard = לא ניתן היה לנגן את סריקת התדרים ולשמוע אותה
fit-that-measurement = להתאים את המדידה הזו
lines-passed-over = { $count ->
    [one] ; שורה אחת שהגרסה הזו אינה קוראת דולגה
    [two] ; שתי שורות שהגרסה הזו אינה קוראת דולגו
   *[other] ; { $count } שורות שהגרסה הזו אינה קוראת דולגו
}
rolloffs-approximated = { $count ->
    [one] ; מסנן אחד מציין שיפוע ירידה שנקרא כמסדר שני
    [two] ; שני מסננים מציינים שיפוע ירידה שנקרא כמסדר שני
   *[other] ; { $count } מסננים מציינים שיפוע ירידה שנקרא כמסדר שני
}
values-clamped = { $count ->
    [one] ; ערך אחד שחרג ממה שנתמך הוגבל לגבולות
    [two] ; שני ערכים שחרגו ממה שנתמך הוגבלו לגבולות
   *[other] ; { $count } ערכים שחרגו ממה שנתמך הוגבלו לגבולות
}
bound-but-not-kept = העקומה { $curve } משויכת אבל לא נשמרה כאן, ולכן הצליל נשאר שטוח
read-that-profile = לקרוא את הפרופיל הזה
save-the-curve = לשמור את העקומה
carry-the-curve = להעביר את העקומה להתקן ששמו שונה
bands-at-most = עקומה יכולה להכיל לכל היותר { $most } פסים
kept-graphic = נשמרה עקומה גרפית בשם { $name }; ההתאמה כאן: { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}, ושוב בקצב שבו כל זרם מתנגן
kept-with-bands = נשמר { $name }, { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}
import-that-profile = לייבא את הפרופיל הזה
wrote-out = { $name } יוצא
export-the-profile = לייצא את הפרופיל
kept-the-curve-as = העקומה נשמרה בשם { $name }
keep-as-a-profile = לשמור את העקומה כפרופיל
discarded = { $name } הושלך
discarded-the-own-curve = העקומה של ההתקן הושלכה
discard-that-curve = להשליך את העקומה הזו
read-the-catalogue = לקרוא את קטלוג AutoEq
kept-from-autoeq = נשמר { $name }, { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}
no-autoeq-measurement = ל-AutoEq אין מדידה להתקן הזה
frequency-refused = פס חייב להיות בין 1 Hz ל-40 kHz
gain-refused = הגבר של פס יכול לנוע עד 40 dB מעלה או מטה
q-refused = Q חייב להיות בין 0.10 ל-40.00
lift-refused = העקומה הייתה מעלה את הצליל מעל { $most } dB; יש להתאים את הפריאמפ כדי לפנות מקום
