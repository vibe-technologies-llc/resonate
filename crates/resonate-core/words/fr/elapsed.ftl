just-now = à l’instant
now = maintenant
years-ago =
    { $count ->
        [one] il y a { $count } an
       *[other] il y a { $count } ans
    }
months-ago = il y a { $count } mois
weeks-ago =
    { $count ->
        [one] il y a { $count } semaine
       *[other] il y a { $count } semaines
    }
days-ago =
    { $count ->
        [one] il y a { $count } jour
       *[other] il y a { $count } jours
    }
hours-ago =
    { $count ->
        [one] il y a { $count } heure
       *[other] il y a { $count } heures
    }
minutes-ago =
    { $count ->
        [one] il y a { $count } minute
       *[other] il y a { $count } minutes
    }
years-briefly = { $count } a
months-briefly = { $count } mois
weeks-briefly = { $count } sem.
days-briefly = { $count } j
hours-briefly = { $count } h
minutes-briefly = { $count } min
