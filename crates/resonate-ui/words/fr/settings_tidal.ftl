sign-in-note = Se connecter à TIDAL demande à TIDAL un code à approuver dans un navigateur avec l’identifiant client ci-dessus, puis conserve le jeton d’actualisation renvoyé : rien d’autre que le client n’est saisi dans cette fenêtre.
no-client = Indiquez d’abord l’identifiant client ci-dessus
offline = La connexion à TIDAL n’est possible que lorsque le mode en ligne est activé
signed-in = Connecté à TIDAL — il est désormais interrogé
the-tidal-code-lapsed-before-it = Le code TIDAL a expiré avant son approbation
tidal-was-told-not-to-sign = La connexion à TIDAL a été refusée
tidal-refused-the-client-id = TIDAL a refusé l’identifiant client
tidal-could-not-be-reached = TIDAL est injoignable
tidal-refused-the-sign-in = TIDAL a refusé la connexion
tidals-certificate-is-not-one-this = Le certificat de TIDAL n’est pas reconnu par cette version
tidal-answered-something-this-build-cannot = TIDAL a renvoyé une réponse que cette version ne sait pas lire
tidal-note = Quand un identifiant client et un jeton d’actualisation TIDAL sont définis, votre propre abonnement est interrogé pour chaque piste demandée, par la piste TIDAL à laquelle MusicBrainz relie l’enregistrement ou par son ISRC, jamais par un titre. Seule la piste entière en FLAC sans perte est retenue — jamais un extrait, un flux avec perte ou un flux chiffré — puis elle est téléchargée, reconditionnée en fichier FLAC et mise au coffre, ou dans le dossier de musique si aucun coffre n’est ouvert. L’identifiant et le secret client sont ceux de l’application à laquelle le jeton d’actualisation a été délivré. Le service hifi-api hébergé est utilisé si aucun serveur personnalisé n’est indiqué ; un serveur hifi-api que vous hébergez peut le remplacer. Les deux appliquent les mêmes vérifications d’ISRC et de piste entière. Le service hébergé de Monochrome est aussi interrogé, par ISRC seul, pour le FLAC entier ; un serveur Monochrome que vous indiquez peut le remplacer. Les services hébergés sont interrogés sauf si Interroger les services hébergés est désactivé ; un serveur que vous indiquez est interrogé dans tous les cas. Interrogés dès qu’ils sont renseignés, et seulement quand le mode en ligne est activé.
the-client-id-the-token-was = L’identifiant client auquel le jeton a été délivré, puis appuyez sur Entrée
its-client-secret-if-it-has = Son secret client, s’il en a un, puis appuyez sur Entrée
a-refresh-token-for-your-account = Un jeton d’actualisation pour votre compte, puis appuyez sur Entrée
custom-hifi-api-server-address-blank = Adresse d’un serveur hifi-api personnalisé ; vide, le service hébergé est utilisé
a-key-your-resonate-server-lists = Une clé que liste votre serveur Resonate, puis appuyez sur Entrée
custom-monochrome-server-address-blank-uses = Adresse d’un serveur Monochrome personnalisé ; vide, tracks.monochrome.st est utilisé
client-id = Identifiant client
client-secret = Secret client
refresh-token = Jeton d’actualisation
hifi-api-server = Serveur hifi-api
key = Clé
monochrome-server = Serveur Monochrome
the-hosted-hifi-api-service-is = Le service hifi-api hébergé est désormais interrogé
the-custom-hifi-api-server-is = Le serveur hifi-api personnalisé est désormais interrogé
the-resonate-server-is-no-longer = Le serveur Resonate n’est plus interrogé
the-resonate-server-is-asked-with = Le serveur Resonate est interrogé avec la clé
the-hosted-monochrome-service-is-asked = Le service Monochrome hébergé est désormais interrogé
the-custom-monochrome-server-is-asked = Le serveur Monochrome personnalisé est désormais interrogé
tidal-is-no-longer-asked = TIDAL n’est plus interrogé
tidal-is-asked-from-now-on = TIDAL est désormais interrogé
sign-in-to-tidal = Se connecter à TIDAL
asking-tidal = Interrogation de TIDAL…
code = Code
open-the-page = Ouvrir la page
stop = Arrêter
ask-the-hosted-services = Interroger les services hébergés
off-hifi-api-and-monochrome-are = Désactivé : hifi-api et Monochrome ne sont interrogés que sur un serveur indiqué ci-dessus
approve-the-code =
    Ouvrez { $page } et approuvez le code { $code } ; l’attente dure jusqu’à la réponse de TIDAL, { $minutes ->
        [one] { $minutes } minute
       *[other] { $minutes } minutes
    } au plus.
resonate-key-note = Les morceaux demandés sont réclamés à { $host } avec cette clé, comme jeton bearer sur https, et nulle part ailleurs. Interrogé dès qu’elle est renseignée, et seulement quand le mode en ligne est activé.
