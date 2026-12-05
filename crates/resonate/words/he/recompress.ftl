format-of = { $codec } { $rate } kHz, { $bits } סיביות
candidates = { $count ->
    [one] קובץ FLAC אחד תופס { $bytes }.
    [two] שני קבצי FLAC תופסים { $bytes }.
   *[other] { $count } קבצי FLAC תופסים { $bytes }.
} דבר לא ייכתב עד שניתן --apply.
shrunk = { $file }: הצטמק מ-{ $before } ל-{ $after }
kept = { $file }: נשאר כפי שהיה, { $why }
failed = { $file }: נשאר כפי שהיה, לא ניתן היה ליצור את העותק: { $error }
saved = { $count ->
    [one] קובץ אחד נכתב מחדש בגודל קטן יותר
    [two] שני קבצים נכתבו מחדש בגודל קטן יותר
   *[other] { $count } קבצים נכתבו מחדש בגודל קטן יותר
}, נחסכו { $saved }.
not-held = { $file } אינו קובץ שהספרייה מחזיקה.
nothing-held = הספרייה אינה מחזיקה אף קובץ FLAC שלם לדחיסה מחדש.
nothing-stored = הספרייה אינה מחזיקה אף קובץ.
why-no-smaller = כי כתיבתו מחדש אינה מקטינה אותו
why-unverified = כי העותק לא נקרא חזרה כפי שנכתב
why-changed-meanwhile = כי הקובץ השתנה בזמן שנכתב מחדש
why-halted = כי התהליך הופסק לפני שהסתיים
why-not-a-flac = כי הוא אינו קובץ FLAC
why-vaulted = כי השיר שלו נשמר בכספת
why-cut-by-sheet = כי גיליון CUE חותך אותו לשירים
why-outside-the-library = כי הוא אינו נמצא באף תיקייה של הספרייה
why-head-unread = כי לא ניתן היה לקרוא את כותרת ה-FLAC שלו
why-beyond-the-encoder = כי הצליל שלו, { $rate } kHz ו-{ $bits } סיביות, חורג ממה שהמקודד כותב, אלא אם נקבעה תקרה עם --to
why-tied-to-the-samples = כי הבלוק { $block } שלו מחזיק נתונים על הצליל שעותק בקצב או בעומק חדשים לא יוכל לשאת
why-disagrees-with-its-digest = כי הצליל שלו אינו תואם את סכום הביקורת שהוא נושא
why-wider-than-its-depth = כי הדגימות שלו רחבות מהעומק שהוא מצהיר עליו
why-turns-partway = כי הצליל שלו משנה צורה באמצע
why-undecodable = כי לא ניתן היה לפענח את הצליל שלו
why-silent = כי אין בו צליל
why-held-under-other-names = כי הוא מקושר תחת שמות אחרים, שהיו משאירים את העותק הישן
why-attributes-not-carried = כי לא ניתן היה להעניק לעותק את הבעלים, ההרשאות או המאפיינים של הקובץ
