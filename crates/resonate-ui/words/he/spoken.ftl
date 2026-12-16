artist = { $name }, { $albums ->
        [one] אלבום אחד
        [two] שני אלבומים
       *[other] { $albums } אלבומים
    }, { $tracks ->
        [one] רצועה אחת
        [two] שתי רצועות
       *[other] { $tracks } רצועות
    }
