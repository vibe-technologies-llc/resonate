taken-up =
    { $count ->
        [one] { $players } est lancé et prend ceci en compte
       *[other] { $players } sont lancés et prennent ceci en compte
    }
kept =
    { $count ->
        [one] { $players } est lancé et garde les réglages avec lesquels il a démarré ; il ne prendra ceci en compte que s’il lit ce fichier de réglages, une fois redémarré
       *[other] { $players } sont lancés et gardent les réglages avec lesquels ils ont démarré ; ils ne prendront ceci en compte que s’ils lisent ce fichier de réglages, une fois redémarrés
    }
