dialog = ברוכים הבאים ל-Resonate
step-place = שלב { $at } מתוך { $count }: { $step }
step-of = שלב { $at } מתוך { $count }
step-greeting = ברוכים הבאים
step-look = מראה
step-library = ספרייה
step-accounts = חשבונות
step-guide = מדריך
step-done = סיום
greeting-title = ברוכים הבאים ל-Resonate
greeting-lead = המוזיקה שלך, מושמעת ביט אחר ביט: הספרייה שלך, השירותים שלך והמכשירים שלך, בחלון שקט אחד.
get-started = התחלה
get-started-hint = הגדרת המראה, המוזיקה והחשבונות
skip-setup = דילוג על ההגדרה
skip-setup-hint = יציאה מההגדרה עכשיו; כל חלק ממנה שמור בהגדרות
look-title = המראה שלך
look-lead = יש לבחור ערכת צבעים, צבע הדגשה וגודל טקסט. החלון כולו מתלבש בהם מיד, וההגדרות שומרות אותם תחת מראה.
library-title = איפה המוזיקה שלך?
library-lead = יש לבחור את התיקיות שמחזיקות את המוזיקה. Resonate קורא אותן, ואחר כך ממשיך לעקוב אחריהן בשביל שירים חדשים.
choose-a-folder = בחירת תיקייה
choose-a-folder-hint = בחירת תיקיית מוזיקה להוספה לספרייה
songs-held = { $count ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $count } שירים
}
in-folders = { $count ->
    [one] בתיקייה אחת
    [two] בשתי תיקיות
   *[other] ב-{ $count } תיקיות
}
no-folder-yet = עוד לא נבחרה תיקייה
reading-the-folders = קריאת המוזיקה: { $read } מתוך { $found } קבצים
library-later = אפשר להשאיר את זה להמשך: הוספת תיקיות נעשית בהגדרות תחת ספרייה, או בגרירת תיקייה אל החלון.
accounts-title = השירותים שלך
accounts-lead = כניסה לשירותים שכבר מאזינים בהם. כל אחד מהם רשות, וכולם שמורים בהגדרות תחת חשבונות.
account-tidal = TIDAL
account-tidal-about = המינוי שלך ל-TIDAL, ללא אובדן ומושמע במקום.
account-apple-music = Apple Music
account-apple-music-about = המינוי שלך ל-Apple Music, ללא אובדן ומושמע במקום.
account-media-server = שרת המדיה שלך
account-media-server-about = Jellyfin, Emby או Subsonic, מושמעים במקום מהשרת שלך.
account-youtube-music = YouTube Music
account-youtube-music-about = שמירת שירים מחשבון ה-YouTube Music שלך בספרייה.
account-spotify = Spotify
account-spotify-about = העברת רשימות ההשמעה שלך מ-Spotify ושמירתן מעודכנות.
account-scrobbling = דיווח האזנות
account-scrobbling-about = דיווח ל-Last.fm או ל-ListenBrainz על מה שמושמע.
account-devices = המכשירים שלך
account-devices-about = רשימות השמעה, מועדפים ומה שמושמע, מתואמים בין המחשבים והטלפונים שלך.
signed-in = מחובר
syncing-on = פועל
not-set-up = לא הוגדר
set-up = הגדרה
set-up-hint = הצגת הכניסה אל { $service }
change = שינוי
change-hint = הצגת ההגדרות של { $service }
fold = סיום
fold-hint = קיפול { $service }
accounts-later = אין צורך באף אחד מאלה כדי להשמיע את המוזיקה שלך.
guide-title = איך זה עובד
guide-lead = חמישה דברים שכדאי לדעת לפני שמתחילים לנגן.
lesson-browsing = עיון וחיפוש
lesson-browsing-about = אלבומים, אמנים ושירים נמצאים בסרגל הצד. הקלדה בכל מקום מחפשת בכל הספרייה. לחיצה על Enter פותחת את התוצאה המסומנת או את התוצאה הראשונה.
lesson-playing = השמעה ותור
lesson-playing-about = לחיצה על שיר משמיעה אותו או מוסיפה אותו לתור כבא בתור. אזורים נותנים לכל חדר תור משלו.
lesson-sound = הצליל
lesson-sound-about = מושמע ביט אחר ביט היכן שהמכשיר מאפשר, ועובר דגימה מחדש נקייה היכן שלא, עם אקולייזר בהגדרות.
lesson-words = מילים וניתוח
lesson-words-about = המילים עוקבות אחרי השיר שורה אחר שורה. הניתוח מצייר את הספקטרום של שיר ומראה אם הוא באמת ללא אובדן.
lesson-together = ביחד
lesson-together-about = סנכרון המכשירים שלך, שיתוף רשימת השמעה עם חברים או אירוח מסיבת האזנה.
done-title = הכול מוכן
done-lead = זה מה שהוגדר. אפשר לשנות הכול מאוחר יותר בהגדרות.
done-look = מראה
done-library = ספרייה
done-accounts = חשבונות
look-worn = { $palette }, טקסט { $size }
library-held = { $songs ->
    [one] שיר אחד
    [two] שני שירים
   *[other] { $songs } שירים
} { $folders ->
    [one] בתיקייה אחת
    [two] בשתי תיקיות
   *[other] ב-{ $folders } תיקיות
}
no-library = עוד אין תיקייה: אפשר להוסיף אחת בהגדרות תחת ספרייה
no-accounts = עוד אין
start-listening = התחלת האזנה
start-listening-hint = סגירת קבלת הפנים ופתיחת הספרייה
back = חזרה
back-hint = השלב הקודם
next = הבא
next-hint = השלב הבא
leave-hint = יציאה מההגדרה
main-service-title = באיזה שירות ההאזנה שלך רבה ביותר?
main-service-none = אף אחד מאלה
main-service-none-means = חיפוש מעבר לספרייה שלך נעשה דרך MusicBrainz.
main-service-waits = אחרי התחברות אל { $service } למטה, החיפוש יפנה אליו ראשון.
main-service-leads = החיפוש פונה קודם אל { $service }, אחר כך לשאר השירותים שיש אליהם חיבור כאן, ולבסוף אל MusicBrainz. הסדר נשמר בהגדרות, תחת חשבונות.
searched-first = { $service } ראשון
done-search = חיפוש
