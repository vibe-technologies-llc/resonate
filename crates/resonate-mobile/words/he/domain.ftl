sample-rate-out-of-range = קצב דגימה של { $rate } Hz מחוץ לטווח { $lowest } עד { $highest } Hz
channel-count-out-of-range = { $count ->
    [one] ערוץ אחד
    [two] שני ערוצים
   *[other] { $count } ערוצים
} מחוץ לטווח 1 עד { $most }
bit-depth-not-representable = עומק סיביות של { $bits ->
    [one] סיבית אחת
    [two] שתי סיביות
   *[other] { $bits } סיביות
} אינו ניתן לייצוג
decibels-not-finite = { $decibels } אינו מספר סופי של דציבלים
trim-out-of-range = קיזוז של { $millibels ->
    [one] אלפית דציבל אחת
    [two] שתי אלפיות דציבל
   *[other] { $millibels } אלפיות דציבל
} מחוץ לטווח שבין מינוס { $most } לבין { $most }
gain-not-finite = הגבר של { $gain } אינו מכפיל סופי שאינו שלילי
volume-out-of-range = עוצמה של { $volume } מחוץ לטווח 0 עד 1
band-frequency-out-of-range = תדר פס של { $hertz } Hz מחוץ לטווח { $lowest } עד { $highest } Hz
band-gain-out-of-range = הגבר פס של { $decibels } dB מחוץ לטווח שבין מינוס { $most } לבין { $most } dB
band-q-out-of-range = Q של { $q } מחוץ לטווח { $least } עד { $most }
preamp-out-of-range = מגבר קדם של { $decibels } dB מחוץ לטווח שבין מינוס { $most } לבין { $most } dB
speaker-angle-out-of-range = זווית רמקול של { $degrees }° מחוץ לטווח { $least } עד { $most }°
speaker-elevation-out-of-range = זווית גובה של רמקול של { $degrees }° מחוץ לטווח { $lowest } עד { $highest }°
head-yaw-out-of-range = סיבוב ראש של { $degrees }° מחוץ לטווח { $rightmost } עד { $leftmost }°
zero-id = מזהה אינו יכול להיות אפס
source-name-not-usable = שם מקור נכתב באותיות לטיניות קטנות, בספרות, במקפים ובקווים תחתיים
not-an-mbid = זה אינו מזהה של MusicBrainz
not-an-isrc = זה אינו ISRC
not-a-chromaprint = זה אינו Chromaprint הכתוב ב-base64 בטוח ל-URL
year-not-held = Wrapped אינו מחזיק את שנת { NUMBER($year, useGrouping: "false") }; יש לבחור שנה מ-{ NUMBER($first, useGrouping: "false") } עד { NUMBER($last, useGrouping: "false") }
setup-unnamed = לתצורה נדרש שם
setup-name-too-long = שם של תצורה בן { $letters } אותיות ארוך מ-{ $most }
setup-name-unwritable = שם של תצורה אינו יכול להכיל תו בקרה
setup-name-taken = לפלט הזה כבר יש תצורה בשם הזה
no-such-setup = לפלט הזה אין תצורה בשם הזה
too-many-setups = פלט שומר לכל היותר { $most } תצורות
