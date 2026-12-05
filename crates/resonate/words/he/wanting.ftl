on = { $title } באלבום { $album }
wanted = סומן כמבוקש: { $shown }
dismissed = הוסתר: { $shown }
tracks-dismissed = { $tracks ->
    [one] רצועה חסרה אחת הוסתרה; להצגתה מחדש: --bring-back
    [two] שתי רצועות חסרות הוסתרו; להצגתן מחדש: --bring-back
   *[other] { $tracks } רצועות חסרות הוסתרו; להצגתן מחדש: --bring-back
}
dismissed-by = הוסתר: { $title } מאת { $artist }
releases-dismissed = { $releases ->
    [one] הוצאה אחת הוסתרה; להצגתה מחדש: --bring-back
    [two] שתי הוצאות הוסתרו; להצגתן מחדש: --bring-back
   *[other] { $releases } הוצאות הוסתרו; להצגתן מחדש: --bring-back
}
no-longer-wanted = לא מבוקש עוד: { $shown }
