identical-songs = Morceaux identiques
page-about = Des fichiers aux octets identiques, fusionnés avec le morceau qu’ils copient
hint = Trouve les fichiers aux octets strictement identiques, comme Song (1).flac à côté de Song.flac, ou un morceau copié dans un autre dossier sous un nouveau nom. Dans chaque ensemble, le fichier qui n’est pas numéroté comme une copie, et parmi ceux-là le premier catalogué, est le morceau ; les autres sont ses copies. Fusionner transfère les écoutes, le favori, les entrées de playlist et les lignes de file d’attente d’une copie vers ce morceau et met la copie à la corbeille. Un fichier numéroté dont les octets diffèrent de tous les autres reste où il est. Rien n’est fusionné automatiquement : Rechercher liste ce qui le serait, et seul Fusionner modifie quoi que ce soit.
also-called = doublons doublon copies numérotées identiques mêmes dédupliquer fusionner jumeaux duplicates dedupe fold merge
find = Rechercher
finding = Recherche…
fold = Fusionner
folding = Fusion…
press-again-to-fold = Appuyez de nouveau pour fusionner
find-first = Lancez d’abord une recherche, pour que les morceaux en double soient affichés avant toute fusion.
moved-under-the-search = Le catalogue a changé depuis la dernière recherche, elle a donc été retirée. Relancez la recherche pour voir ce qui serait fusionné maintenant.
ask-again-to-fold = Appuyez de nouveau pour fusionner les copies. Le fichier de chaque copie part à la corbeille, et ses écoutes, son favori, ses entrées de playlist et ses lignes de file d’attente vont au morceau qu’elle copie.
none-held-twice = Aucun fichier n’a les mêmes octets qu’un autre.
would-fold =
    { $copies ->
        [one] fusionnerait { $copies } copie
       *[other] fusionnerait { $copies } copies
    } avec { $songs ->
        [one] { $songs } morceau
       *[other] { $songs } morceaux
    } · { $differing ->
        [one] { $differing } fichier numéroté diffère et reste
       *[other] { $differing } fichiers numérotés diffèrent et restent
    } · rien n’a encore été fusionné
copies-of-it =
    { $count ->
        [one] Copie : { $names }
       *[other] { $count } copies : { $names }
    }
and-more = et { $rest } de plus
note = Seuls des fichiers aux octets strictement identiques sont des copies les uns des autres. Rechercher les liste ; seul Fusionner met une copie à la corbeille, et le morceau garde tout ce qu’avait la copie.
