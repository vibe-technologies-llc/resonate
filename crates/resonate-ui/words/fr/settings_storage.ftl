manage-storage = Gérer l’espace
page-about = Les fichiers qui prennent le plus de place, supprimés ou réécrits plus légers
largest-files = Fichiers les plus volumineux
largest-files-hint = Chaque fichier de la bibliothèque, du plus volumineux au plus petit, avec sa taille et son format. Supprimer met un fichier à la corbeille et retire son morceau de la bibliothèque ; Supprimer de tous les appareils demande à vos autres appareils d’en faire autant, aussitôt si la synchronisation tourne, sinon à sa prochaine exécution. Recompresser réécrit un fichier FLAC, plus léger ou à la qualité choisie sous Recompression, et garde l’original chaque fois que la copie n’est pas à la fois vérifiée et plus légère.
largest-files-also-called = espace stockage taille disque volumineux gros fichiers supprimer retirer libérer place gérer storage
recompressing = Recompression
recompressing-hint = Réécrit les fichiers FLAC aussi compacts que l’encodeur le permet, ou ramenés à la qualité maximale choisie ici. Une copie ne remplace son fichier qu’une fois décodée en entier et relue à l’identique du son dont elle est issue, et seulement si elle est plus légère ; sinon le fichier reste tel quel. Les tags et les images sont repris, et un morceau garde ses écoutes, son favori et ses playlists.
recompressing-also-called = recompresser compresser réencoder réduire alléger rééchantillonner qualité flac plafond 96 48 cd recompress
highest-quality-kept = Qualité maximale conservée
as-it-is = Au bit près
studio = 96 kHz
high = 48 kHz
cd = CD
as-it-is-means = Le son est gardé exactement tel quel ; seul l’emballage est resserré, rien d’audible ne change.
studio-means = Un fichier au-delà de 96 kHz est rééchantillonné à la fréquence la plus haute de sa famille qui ne dépasse pas 96 kHz, et au-delà de 24 bits ramené à 24, avec dither ; tout ce qui est en dessous est conservé au bit près.
high-means = Un fichier au-delà de 48 kHz est rééchantillonné à la fréquence la plus haute de sa famille qui ne dépasse pas 48 kHz, et au-delà de 24 bits ramené à 24, avec dither ; tout ce qui est en dessous est conservé au bit près.
cd-means = Chaque fichier est rééchantillonné à 44,1 kHz et ramené à 16 bits, avec dither, comme sur un CD.
recompress-every-flac = Recompresser tous les FLAC
recompressing-every-flac = Recompression…
press-again-to-recompress = Appuyez de nouveau pour recompresser
ask-again-to-recompress = Appuyez de nouveau pour réécrire chaque fichier FLAC. Chaque copie ne remplace son fichier que si elle est vérifiée et plus légère ; tout autre fichier reste tel quel.
stop = Arrêter
stopping = Arrêt…
recompressing-so-far = { $weighed } sur { $candidates } examinés · { $smaller } plus légers · { $saved } économisés
recompressing-note = Un fichier découpé par une feuille cue, conservé au coffre ou portant un tag après son son reste tel quel.
reading-the-files = Lecture des fichiers…
no-files = La bibliothèque ne contient encore aucun fichier.
songs-in-the-file = { $count ->
    [one] { $count } morceau
   *[other] { $count } morceaux
}
in-the-vault = conservé au coffre
recompress-the-file = Recompresser { $name }
recompressing-the-file = Recompression de { $name }…
delete-the-file = Supprimer { $name } de cet appareil
delete-the-file-everywhere = Supprimer { $name } de tous les appareils
show-more = Afficher plus
largest-files-note = Les tailles sont celles lues par la dernière analyse. Un fichier qu’une feuille cue découpe en morceaux est une seule entrée, et le supprimer emporte chaque morceau qu’il contient.
