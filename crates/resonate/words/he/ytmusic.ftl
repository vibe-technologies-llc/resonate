queued = { $title } נוסף לתור השמירה
already-held = { $title } כבר שמור, ולכן לא נוסף דבר לתור
list-kept = { $name }: { $queued ->
    [one] שיר אחד נוסף לתור
    [two] שני שירים נוספו לתור
   *[other] { $queued } שירים נוספו לתור
}, { $held ->
    [one] שיר אחד כבר שמור
    [two] שני שירים כבר שמורים
   *[other] { $held } שירים כבר שמורים
}
left-out = { $held }, { $untitled ->
    [one] ושיר אחד ללא כותרת הושמט
    [two] ושני שירים ללא כותרת הושמטו
   *[other] ו-{ $untitled } שירים ללא כותרת הושמטו
}
walked = הגיעו { $landed } | נעלמו { $gone } | לא נשמרו { $unkept }
premium = פורמטי Premium זמינים
without-premium = מחובר, אך בחשבון הזה אין פורמטי Premium
not-signed-in = לא מחובר
tool-missing = לא ניתן היה להריץ את yt-dlp; זו התקנה נפרדת
check-song-gone = השיר שהבדיקה הזו שואלת עליו הוסר מ-YouTube, ולכן לא ניתן היה לדעת דבר
could-not-check = לא ניתן היה לפנות ל-YouTube כרגע; יש לנסות שוב בעוד זמן מה
window-open = חלון ההתחברות של Google פתוח: יש להתחבר בו, והוא ייסגר מעצמו עם ההגעה אל YouTube Music
signed-in = מחובר ל-YouTube Music; youtube-music-cookies מציין עכשיו את העוגיות של החלון עצמו
signed-out = ההתנתקות מ-YouTube Music הושלמה: העוגיות והפרופיל של החלון נמחקו, וגם youtube-music-cookies
window-forgotten = העוגיות והפרופיל של חלון ההתחברות נמחקו; youtube-music-cookies מציין דבר אחר ונשאר כפי שהיה
