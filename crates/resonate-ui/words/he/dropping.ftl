no-folder-title = יש לבחור קודם תיקיית מוזיקה
no-folder-says = שירים שנגררים לכאן מועתקים לתיקיית המוזיקה הראשית שלך. אפשר להגדיר אחת בהגדרות, תחת ספרייה.
folder-gone-title = תיקיית המוזיקה לא נמצאת
folder-gone-says = אם היא בכונן, יש לחבר אותו ולגרור שוב.
nothing-title = אין כאן דבר שהספרייה קוראת
nothing-says = קובצי שמע, גיליונות CUE ותיקיות שמכילות אותם מועתקים, יחד עם העטיפות והמילים שלצדם; כל השאר נשאר במקומו.
busy-title = ההעתקה עדיין מתבצעת
busy-says = יש לגרור שוב אחרי שהשירים שמועתקים יסיימו להגיע.
ready-says = יועתקו כמות שהם אל
ready-to-file-says = יועתקו ויסודרו לפי תבנית הארגון שלך אל
weighing-title = בודק מה נגרר…
weighing-says = יש לשחרר כשיוצג מה יועתק.
stopped-after-copying = { $count ->
    [one] ההעתקה נעצרה אחרי קובץ אחד
    [two] ההעתקה נעצרה אחרי שני קבצים
   *[other] ההעתקה נעצרה אחרי { $count } קבצים
}
copied-into = { $count ->
    [one] הועתק קובץ אחד
    [two] הועתקו שני קבצים
   *[other] הועתקו { $count } קבצים
} ({ $bytes }) אל { $folder }
copied-into-beside-some-there = { $count ->
    [one] הועתק קובץ אחד
    [two] הועתקו שני קבצים
   *[other] הועתקו { $count } קבצים
} ({ $bytes }) אל { $folder } · { $held } כבר היו שם
already-in = כבר בתיקייה { $folder }, ולכן לא הועתק דבר
nothing-copied-source-gone = לא הועתק דבר — קובץ אינו קיים עוד
nothing-copied-unreadable = לא הועתק דבר — לא ניתן היה לקרוא קובץ
nothing-copied-not-audio = לא הועתק דבר — קובץ אינו בפורמט שהספרייה קוראת
nothing-copied-nothing-inside = לא הועתק דבר — קובץ אינו מכיל שמע
nothing-copied-already-there = לא הועתק דבר — קובץ כבר נמצא בתיקייה
nothing-copied-already-held = לא הועתק דבר — קובץ זהה, בייט אחר בייט, כבר נמצא בתיקייה
nothing-copied-unwritable = לא הועתק דבר — לא ניתן היה לכתוב קובץ לתיקייה
nothing-copied-unverified = לא הועתק דבר — קובץ לא נקרא בחזרה כפי שנשלח
looks-audio = יועתק
looks-sheet = גיליון CUE, יועתק
looks-companion = לצד שיר, יועתק איתו
looks-folder = תיקייה, השמע, העטיפות והמילים שבה יועתקו
looks-other = לא שמע, לא יועתק
looks-gone = לא נמצא
copy-the-songs = להעתיק את השירים
finish-copying-the-songs = לסיים להעתיק את השירים
drop-to-add = { $count ->
    [one] יש לשחרר כדי להוסיף פריט אחד
    [two] יש לשחרר כדי להוסיף שני פריטים
   *[other] יש לשחרר כדי להוסיף { $count } פריטים
}
ready-and-left-out = { $ready } · { $count ->
    [one] פריט אחד נשאר בחוץ
    [two] שני פריטים נשארים בחוץ
   *[other] { $count } פריטים נשארים בחוץ
}
and-more = ועוד { $count }
stopping = בעצירה…
copying = העתקה: { $reached } מתוך { $found } · { $copied } מתוך { $whole }
stop-copying = הפסקת ההעתקה
