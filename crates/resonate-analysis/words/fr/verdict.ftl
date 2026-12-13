genuine = Compatible avec un fichier sans perte
suspect = Suspect : son spectre s’arrête là où s’arrêterait celui d’un encodage avec perte, mais un master à bande limitée peut aussi s’arrêter là
fake = Faux : ce n’est pas le master sans perte qu’il prétend être
lossy = Avec perte, de par son codec
not-judged = Non évalué
wall-of-a-lossy-encode = Le spectre se termine par un mur à { $kilohertz } kHz, profond de { $decibels } dB, là où coupe un encodage avec perte à environ { $kbps } kbps
wall-of-a-high-bitrate-encode = Le spectre se termine par un mur à { $kilohertz } kHz, profond de { $decibels } dB, là où coupe un encodage avec perte à haut débit, ou un filtre anti-repliement inhabituellement bas
wall-of-an-anti-alias-filter = Le spectre s’arrête à { $kilohertz } kHz, profond de { $decibels } dB, là où se trouverait un filtre anti-repliement
wall-of-the-rates-anti-alias-filter = Le spectre s’arrête à { $kilohertz } kHz, profond de { $decibels } dB, là où se trouve le filtre anti-repliement d’un audio à { $rate } kHz
rolloff = Le spectre s’éteint vers { $kilohertz } kHz, sans mur qui permette d’en juger
upsampled = Rien ne dépasse { $nyquist } kHz, là où s’arrête un audio à { $kilohertz } kHz, comme s’il avait été suréchantillonné à partir de celui-ci
padded = Seuls { $effective } de ses { $declared } bits portent de l’audio ; les autres ne sont que du remplissage
too-little-heard = Trop peu de passages sont assez forts pour en juger
from-dsd = Un flux DSD n’est pas jugé sur le spectre que laisse sa décimation
mono-as-stereo = Les deux canaux portent les mêmes échantillons
clipped =
    { $samples ->
        [one] { $samples } échantillon atteint
       *[other] { $samples } échantillons atteignent
    } la pleine échelle en { $runs ->
        [one] { $runs } série
       *[other] { $runs } séries
    }
dc-offset = Le signal est décentré de { $decibels } dBFS
quantiser-steps = Sa transformée sur les trames propres à { $coding } tombe sur les pas de quantification de { $coding } (alignement de { $aligned } %) : il a donc été décodé depuis du { $coding }
quantiser-steps-resampled = Ramenée à { $kilohertz } kHz, sa transformée sur les trames propres à { $coding } tombe sur les pas de quantification de { $coding } (alignement de { $aligned } %) : il a donc été décodé depuis du { $coding } à cette fréquence, puis rééchantillonné
intensity-stereo = Sur les trames propres à { $coding }, ses deux canaux évoluent comme un seul dans { $share } % des bandes de { $coding }, exactement comme les laisse la stéréo d’intensité de { $coding }, et bien plus qu’en dehors de ces trames : il a donc été décodé depuis du { $coding }
intensity-stereo-resampled = Ramenés à { $kilohertz } kHz, sur les trames propres à { $coding }, ses deux canaux évoluent comme un seul dans { $share } % des bandes de { $coding }, exactement comme les laisse la stéréo d’intensité de { $coding }, et bien plus qu’en dehors de ces trames : il a donc été décodé depuis du { $coding } à cette fréquence, puis rééchantillonné
