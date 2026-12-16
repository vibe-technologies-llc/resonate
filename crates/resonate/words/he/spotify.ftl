signed-in = מחובר ל-Spotify; אסימון הרענון נשמר בקובץ { $settings }
follow-or-move = `resonate spotify --follow` — שמירה על סנכרון רשימות ההשמעה של החשבון; `resonate spotify --move` — העתקה חד-פעמית שלהן
signed-out = ההתנתקות מ-Spotify הושלמה; לא יישלחו עוד בקשות לחשבון, והרשימות שנשארו עם שורותיהן ואינן במעקב עוד: { $playlists ->
    [one] רשימת השמעה אחת
    [two] שתי רשימות השמעה
   *[other] { $playlists } רשימות השמעה
}
open-to-sign-in = יש לפתוח את הכתובת הזו כדי להתחבר ל-Spotify, כשהכתובת { $redirect } רשומה בין ה-Redirect URIs של האפליקציה:
soloist-fetched = Soloist { $build } הורד; הוא פג ב-{ $expires }
pair-in-spotify = יש לפתוח את Spotify בכל מכשיר ולבחור את "{ $device }" מרשימת המכשירים שלו
soloist-paired = הצימוד הושלם; Soloist מוכן
now-playing = { $title } מאת { $artist }
now-playing-alone = { $title }
status-build = Soloist { $build } פג ב-{ $expires }
status-not-fetched = עדיין אין כאן Soloist; `resonate spotify --fetch-soloist` מוריד אותו
status-stopped = Soloist עצור
status-no-key = לא הוגדר מפתח Soloist; spotify-soloist-key מציין מפתח שנוצר ב-developer.spotify.com/dashboard/soloist
status-running = Soloist פועל
status-device = שם המכשיר הוא "{ $device }"
status-playback-granted = הרשאת החשבון מתירה ניגון
status-playback-not-granted = הרשאת החשבון אינה מתירה ניגון; `resonate spotify` מתחבר שוב
