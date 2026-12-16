the-decade = { $decade ->
    [1920] שנות העשרים
    [1930] שנות השלושים
    [1940] שנות הארבעים
    [1950] שנות החמישים
    [1960] שנות השישים
    [1970] שנות השבעים
    [1980] שנות השמונים
    [1990] שנות התשעים
   *[other] שנות ה-{ NUMBER($decade, useGrouping: "false") }
}
decade-named = { $decade ->
    [1920] שנות העשרים
    [1930] שנות השלושים
    [1940] שנות הארבעים
    [1950] שנות החמישים
    [1960] שנות השישים
    [1970] שנות השבעים
    [1980] שנות השמונים
    [1990] שנות התשעים
   *[other] שנות ה-{ NUMBER($decade, useGrouping: "false") }
}
genre-of-a-decade = { $genre } של { $decade }
more-like = עוד בסגנון { $seed }
deep-cuts = { $artist }: הפנינים הנסתרות
discover = היכרות עם { $artist }
back-to = חזרה אל { $artist }
unheard-genre = { $genre } שעוד לא נשמע
on-repeat = בהשמעה חוזרת
forgotten-favourites = מועדפים שנשכחו
old-flames = אהבות ישנות
second-chances = הזדמנות שנייה
starred-never-played = סומנו בכוכב, לא נוגנו
fresh-arrivals = הגיעו זה עתה
short-and-sharp = קצר ולעניין
surround = סראונד
in-mono = במונו
slow-burners = על אש קטנה
never-heard = לא נשמעו מעולם
most-played = המושמעים ביותר
recently-added = נוספו לאחרונה
back-catalogue = מהארכיון
hi-res = רזולוציה גבוהה
long-players = יצירות ארוכות
reason-decade = הכול מתוך { $decade }
reason-genre-of-a-decade = ז׳אנר אחד, מתוך { $decade }
reason-genre = כל מה שמתויק תחתיו
reason-artist = כל מה שהאמן יצר
reason-never-heard = את אלה עוד לא שמעת אף פעם
reason-most-played = אלה שחוזרים אליהם שוב ושוב
reason-recently-added = החדשים ביותר בספרייה
reason-fresh-arrivals = חדשים מהחודש שעוד לא נוגנו
reason-back-catalogue = לא נשמעו יותר משנה
reason-on-repeat = מה שחוזרים אליו שוב ושוב החודש
reason-kindred-artists = אמנים שחולקים איתו ז׳אנרים, ונשמעים פחות
reason-deep-cuts = שירים שנשארו בצד אצל אמן שמנוגן הרבה
reason-artist-to-discover = אמן שבספרייה שעוד לא נוגן אף פעם
reason-unheard-genre = ז׳אנר שמנוגן הרבה, בשירים שעוד לא נוגנו
reason-forgotten-favourites = סומנו בכוכב, ואז נשכחו לחצי שנה
reason-old-flames = נוגנו הרבה פעם, ושקטים כבר חצי שנה
reason-second-chances = נוגנו פעם אחת, לפני יותר מחודש
reason-starred-unheard = סימנת אותם לפני ששמעת אותם
reason-artist-left-behind = ניגנת אותם הרבה, ואז הפסקת
reason-hi-res = טוב יותר מ-CD
reason-long-players = עשר דקות ומעלה
reason-slow-burners = שש עד עשר דקות
reason-short-and-sharp = שתי דקות או פחות
reason-surround = יותר משני ערוצים
reason-mono = ערוץ אחד
in-tune-with = בהרמוניה עם { $title }
calm = רגוע
lively = תוסס
reason-in-tune = הסולם שלו, הסולמות שלצדו בגלגל, וטמפו קרוב לשלו
reason-calm = נמדד ברמה { $level } מתוך עשר או רגוע יותר
reason-lively = נמדד ברמה { $level } מתוך עשר או תוסס יותר
kind-for-you = נוצר בשבילך
kind-rediscover = גילוי מחדש
kind-listening = מתוך ההאזנות שלך
kind-eras = תקופות
kind-genres = ז׳אנרים
kind-artists = אמנים
kind-sound = צליל
