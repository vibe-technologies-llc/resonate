every-other-device = כל התקן אחר
its-own-curve = עקומה ייעודית
unreadable = לא קריא
measured = מדידה
switched = אקולייזר: { $state }
on = מופעל
off = כבוי
own-curve-of = העקומה הייעודית של { $owner }
bound = { $binding } שויך אל { $sink }
unbound = השיוך הוסר: { $sink }
shaped-from = { $own } עוצבה מתוך { $from }, { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}
kept-graphic = נשמרה עקומה גרפית בשם { $name }, { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}, בקצב { $rate }, והיא מותאמת שוב לקצב שבו זרם מתנגן
kept = נשמר { $name }, { $bands ->
    [one] פס אחד
    [two] שני פסים
   *[other] { $bands } פסים
}
the-layout-file = { $layout } בקובץ { $file }
fitted-toward = { $bands ->
    [one] פס אחד הותאם
    [two] שני פסים הותאמו
   *[other] { $bands } פסים הותאמו
} אל { $target }, סטייה של { $before } dB לפני ההתאמה ו-{ $after } dB אחריה
shaped-from-told = { $own } עוצבה מתוך { $origin }: { $told }
kept-from-told = נשמר { $name } מתוך { $origin }: { $told }
what-the-desktop-plays = מה שהמחשב מנגן
the-default-microphone = מיקרופון ברירת המחדל
the-default-output = פלט ברירת המחדל
playing-a-sweep = מושמע סוויפ דרך { $through }; האזנה במשך { $seconds } שניות: { $heard }
wrote-the-measurement = המדידה נכתבה אל { $path }
the-sweep = הסוויפ שנמדד
nothing-measured = אין מדידה שעונה על זה
no-correction = { $device }: אין תיקון שמור
not-fetched = { $device }: לא ניתן היה להוריד אותו
kept-corrections = נשמרו { $kept } מתוך { $asked ->
    [one] תיקון אחד
    [two] שני תיקונים
   *[other] { $asked } תיקונים
}
measurement-passed-over = { $lines ->
    [one] שורה אחת מהמדידה דולגה
    [two] שתי שורות מהמדידה דולגו
   *[other] { $lines } שורות מהמדידה דולגו
}
replaced = { $name } כבר היה שמור והוחלף
already-kept = { $name } כבר שמור ודולג; כדי לשמור את החדש במקומו: --replace
lines-passed-over = { $lines ->
    [one] שורה אחת דולגה
    [two] שתי שורות דולגו
   *[other] { $lines } שורות דולגו
}
filters-approximated = { $filters ->
    [one] מסנן אחד מציין שיפוע דעיכה שהגרסה הזו קוראת כמסדר שני
    [two] שני מסננים מציינים שיפוע דעיכה שהגרסה הזו קוראת כמסדר שני
   *[other] { $filters } מסננים מציינים שיפוע דעיכה שהגרסה הזו קוראת כמסדר שני
}
values-clamped = { $values ->
    [one] ערך אחד החורג ממה שהגרסה הזו מחזיקה הוגבל לגבולות
    [two] שני ערכים החורגים ממה שהגרסה הזו מחזיקה הוגבלו לגבולות
   *[other] { $values } ערכים החורגים ממה שהגרסה הזו מחזיקה הוגבלו לגבולות
}
wrote = { $spoken } נכתב אל { $path }
forgot = { $name } הוסר
no-profiles = אין פרופילים שמורים בתיקייה { $folder }
own-curve-heading = עקומה ייעודית של
bands-heading = פסים
preamp-heading = מגבר קדם
bound-heading = משויך
yes = כן
profile-heading = פרופיל
bound-to-heading = משויך אל
device-heading = התקן
nothing-bound = לא משויך שום דבר לאף התקן
bound-but-not-kept = { $spoken } משויך, אך לא נשמר פרופיל בשם הזה, ולכן הצליל נשאר שטוח
bound-but-unreadable = { $spoken } משויך, אך אי אפשר לקרוא אותו, ולכן הצליל נשאר שטוח
for-sink = עבור { $sink }: { $spoken }
preamp = מגבר קדם: { $preamp }
fitted-to-graphic = הותאם לעקומה גרפית של { $points } נקודות: הפסים שלהלן הם ההתאמה שלו בקצב { $rate }, וזרם בקצב אחר מותאם שוב לקצב שלו
holds-no-bands = אין בו פסים
type-heading = סוג
frequency-heading = תדר
gain-heading = הגבר
peak = שיא: { $peak } dB
measured-by-heading = נמדד על ידי
rig-heading = ציוד
path-heading = נתיב
measurer-missed = { $asked } לא מדד דבר עבורו; המדידה הטובה ביותר היא של { $chosen }
sink = פלט:   { $description } ({ $name })
looks-like = נראה כמו: { $device }
fetch-it = להורדה:   resonate eq --fetch "{ $device }" --for { $sink }
not-clear-enough = אין מדידה שעונה על השם הזה בבירור מספיק כדי שיהיה שווה לנחש
