help-hearing = a  écouter A      b  écouter B      x  écouter X
help-answering = 1  X est A      2  X est B      q  quitter      ?  cette aide
trial = essai { $number } sur { $planned }
levels-matched = niveaux alignés à { $residual } dB près ; { $trial }
one-level-played = A et B sont lus au même niveau ; { $trial }
one-level-measured = A et B mesurés au même niveau ; { $trial }
louder-lowered = la version la plus forte est abaissée de { $by } dB pour égaler l’autre ; { $trial }
right = juste
wrong = faux
none-answered = aucun essai n’a reçu de réponse
stopped-after =
    arrêté après { $answered } { $planned ->
        [one] essai sur { $planned }
       *[other] essais sur { $planned }
    }
heard-it = peu probable que ce soit le hasard : vous entendez la différence
luck = cela pourrait bien être le hasard : aucune différence n’a été démontrée
scored = { $right } réponses justes sur { $answered }, probabilité d’y arriver au hasard { $percent } % (p = { $p })
measuring = mesure du niveau auquel A et B lisent le morceau, pour les égaliser
failed = échec de { $track }
rejected = { $command } refusé
hearing = écoute de { $arm }
