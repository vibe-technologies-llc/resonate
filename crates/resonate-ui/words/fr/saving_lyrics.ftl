written =
    { $count ->
        [one] Paroles d’un morceau enregistrées à côté de son fichier
       *[other] Paroles de { $count } morceaux enregistrées à côté de leurs fichiers
    }
already-beside =
    { $count ->
        [one] Un morceau avait déjà ces paroles à côté de lui
       *[other] { $count } morceaux avaient déjà ces paroles à côté d’eux
    }
left-alone =
    { $count ->
        [one] Un fichier de paroles se trouvait déjà à côté d’un morceau, il a donc été laissé : choisissez À la place du fichier déjà présent pour le remplacer
       *[other] Des fichiers de paroles se trouvaient déjà à côté de { $count } morceaux, ils ont donc été laissés : choisissez À la place du fichier déjà présent pour les remplacer
    }
outranked =
    { $count ->
        [one] Un fichier de paroles plus riche à côté d’un morceau est lu avant ces paroles, rien n’a donc été écrit pour lui
       *[other] Des fichiers de paroles plus riches à côté de { $count } morceaux sont lus avant ces paroles, rien n’a donc été écrit pour eux
    }
none-kept =
    { $count ->
        [one] Aucune parole récupérée n’est conservée pour un morceau
       *[other] Aucune parole récupérée n’est conservée pour { $count } morceaux
    }
no-file-of-its-own =
    { $count ->
        [one] Un morceau est découpé dans un fichier partagé ou conservé au coffre : il n’a pas de fichier de paroles à lui
       *[other] { $count } morceaux sont découpés dans un fichier partagé ou conservés au coffre : ils n’ont pas de fichier de paroles à eux
    }
not-written =
    { $count ->
        [one] Les paroles d’un morceau n’ont pas pu être enregistrées à côté de lui
       *[other] Les paroles de { $count } morceaux n’ont pas pu être enregistrées à côté d’eux
    }
