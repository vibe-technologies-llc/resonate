genuine = תואם ללא אובדן
suspect = חשוד: הספקטרום שלו נעצר במקום שבו קידוד עם אובדן היה עוצר, אם כי גם מאסטר מוגבל פס יכול לעצור שם
fake = מזויף: זה אינו המאסטר ללא אובדן שהוא טוען להיות
lossy = עם אובדן לפי הקודק שלו
not-judged = ללא הכרעה
wall-of-a-lossy-encode = הספקטרום מסתיים בקיר בתדר { $kilohertz } kHz, בעומק { $decibels } dB, במקום שבו חותך קידוד עם אובדן בקצב של כ-{ $kbps } kbps
wall-of-a-high-bitrate-encode = הספקטרום מסתיים בקיר בתדר { $kilohertz } kHz, בעומק { $decibels } dB, במקום שבו חותך קידוד עם אובדן בקצב סיביות גבוה, או מסנן אנטי-אליאסינג נמוך במיוחד
wall-of-an-anti-alias-filter = הספקטרום מסתיים בתדר { $kilohertz } kHz, בעומק { $decibels } dB, במקום שבו היה עומד מסנן אנטי-אליאסינג
wall-of-the-rates-anti-alias-filter = הספקטרום מסתיים בתדר { $kilohertz } kHz, בעומק { $decibels } dB, במקום שבו עומד מסנן האנטי-אליאסינג של שמע בקצב { $rate } kHz
rolloff = הספקטרום דועך עד { $kilohertz } kHz בלי קיר שאפשר לשפוט לפיו
upsampled = אין דבר מעל { $nyquist } kHz, שם מסתיים שמע בקצב { $kilohertz } kHz, כאילו נדגם ממנו כלפי מעלה
padded = רק { $effective } מתוך { $declared } הסיביות שלו נושאות שמע; השאר ריפוד
too-little-heard = חלק קטן מדי ממנו חזק מספיק כדי לשפוט
from-dsd = זרם DSD אינו נשפט לפי הספקטרום שהדצימציה שלו משאירה
mono-as-stereo = שני הערוצים נושאים את אותן דגימות
clipped = { $samples ->
    [one] דגימה אחת נמצאת
    [two] שתי דגימות נמצאות
   *[other] { $samples } דגימות נמצאות
} בסקאלה המלאה, { $runs ->
    [one] ברצף אחד
    [two] בשני רצפים
   *[other] ב-{ $runs } רצפים
}
dc-offset = האות מוסט מהמרכז בשיעור { $decibels } dBFS
quantiser-steps = ההתמרה שלו על המסגרות של { $coding } עצמו נוחתת על מדרגות הקוונטיזציה של { $coding } ({ $aligned }% מיושרים), ולכן הוא פוענח מקידוד { $coding }
quantiser-steps-resampled = לאחר החזרה לקצב { $kilohertz } kHz, ההתמרה שלו על המסגרות של { $coding } עצמו נוחתת על מדרגות הקוונטיזציה של { $coding } ({ $aligned }% מיושרים), ולכן הוא פוענח מקידוד { $coding } בקצב הזה ונדגם מחדש
intensity-stereo = על המסגרות של { $coding } עצמו, שני הערוצים שלו נעים כאחד ב-{ $share }% מהפסים של { $coding }, בדיוק כפי שסטריאו העוצמה של { $coding } משאיר אותם והרבה יותר מאשר מחוץ למסגרות האלה, ולכן הוא פוענח מקידוד { $coding }
intensity-stereo-resampled = לאחר החזרה לקצב { $kilohertz } kHz, על המסגרות של { $coding } עצמו, שני הערוצים שלו נעים כאחד ב-{ $share }% מהפסים של { $coding }, בדיוק כפי שסטריאו העוצמה של { $coding } משאיר אותם והרבה יותר מאשר מחוץ למסגרות האלה, ולכן הוא פוענח מקידוד { $coding } בקצב הזה ונדגם מחדש
