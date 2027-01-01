store = The document catalog could not be { $op }: { $source }
no-provider = No download provider is set up
not-found = No provider had this song
unreachable = { $provider } could not be reached
provider-away = { $provider } did not answer in time
provider-refused = { $provider } refused the request ({ $status })
account-refused = { $provider } did not accept the account (error { NUMBER($code, useGrouping: "false") })
provider-untrusted = { $provider } has a certificate this phone does not trust
provider-misaddressed = { $provider } is not at that address
provider-unreadable = { $provider } answered with something that could not be read
sign-in-lapsed = The { $provider } sign-in expired before it was approved
sign-in-denied = The { $provider } sign-in was turned down
download-io = The download could not be { $op }
download-cancelled = The download was cancelled
download-expired = The download offer expired; search again
unknown-download = No download is under that number
download-too-large = The downloaded file exceeds the eight GiB limit
output-unavailable = this audio output is unavailable
renderers-unreachable = Renderers on the network cannot be played to from this phone
renderer-search = The network could not be searched for renderers
renderer-address = That address is not one a renderer can be reached at
receiver-search = The network could not be browsed for Cast receivers
receiver-address = That is not an address or a name a Cast receiver can be reached at
receiver-unreached = That Cast receiver could not be reached
no-turn-to-read = The catalog was too busy to answer in { $seconds ->
    [one] { $seconds } second
   *[other] { $seconds } seconds
}
catalog-not-offered = The catalog could not be offered on the network
unknown-renderer = That renderer is no longer on the network
renderer-in-use = That renderer is playing; stop it before trying what it plays
renderer-unlearnt = That renderer could not be tried
receiver-unlearnt = That Cast receiver could not be tried
invalid-descriptor = the destination descriptor is invalid
wrong-song = The downloaded file is not the song asked for: its length differs
equaliser = the equaliser profile could not be read
unknown-target = No built-in target is called { $name }
unknown-account = this service does not recognise the account
analysis = audio analysis failed
lyrics = lyrics could not be read
lyrics-too-large = The lyrics are larger than one MiB ({ $bytes ->
    [one] { $bytes } byte
   *[other] { $bytes } bytes
})
clip-too-long = The clip is longer than thirty seconds ({ $samples ->
    [one] { $samples } sample
   *[other] { $samples } samples
})
no-local-matches = none of these recordings could be matched to the local library
not-a-playlist-link = That is not a link to a playlist on Spotify, Deezer, Apple Music, TIDAL, YouTube or ListenBrainz
no-playlist-link = This playlist was not imported from a link
not-a-profile-link = That is not a link to a Deezer profile
no-profile-at-the-link = That profile is private, or shows no playlist
not-signed-in-to-spotify = No Spotify account is signed in
no-spotify-client = Give the client ID of your Spotify app first
spotify-sign-in-lapsed = Spotify no longer knows this account: sign in again
spotify-sign-in = The Spotify sign-in did not finish: { $failure }
unreadable-playlist-link = The link this playlist came from can no longer be read
playlist-file-too-large = The playlist file is larger than eight MiB ({ $bytes ->
    [one] { $bytes } byte
   *[other] { $bytes } bytes
})
playlist-file-empty = The playlist file lists no songs
playlist-file-unwritten = The playlist could not be written to a file
invalid-wanted-song = a saved recording must have a title
online-off = Online features are switched off. Turn them on in Settings.
lookups-held-by-the-meter = The connection is metered, so nothing was looked up. Allow lookups on a metered connection in Settings.
no-served-server = No service to play from is set up
heard = The clip could not be named: { $source }
invalid-playlist-name = a playlist name must have between one and 255 bytes
duplicate-playlist-name = another playlist already has that name
unknown-playlist = the playlist no longer exists
playlist-changed = the playlist changed; refresh it before editing
playlist-followed = this playlist is followed, so only the people who edit it can change it
not-a-list = A saved search fills itself; its songs cannot be added, removed or moved
not-a-saved-search = A playlist of songs has no search to revise
invalid-picture = the picture is unsupported or too large
invalid-uri = the document URI is not supported
catalog-version = document catalog version { $found } is newer than this build supports
unknown-track = the requested track is not in the library
no-lab-scenes = this build holds no lab scenes
no-such-scene = no lab scene is named { $asked }
scene-unbuilt = the { $scene } lab scene could not be built
too-many-bands = An equaliser holds at most { $most } bands, not { $found }
band-frequency = Band { $band } must sit between { $lowest } Hz and { $highest } kHz, not { $hertz } Hz
band-gain = Band { $band } may boost or cut at most { $most } dB, not { $decibels } dB
band-q = Band { $band }'s Q must lie between { $least } and { $most }, not { $q }
band-channels = Band { $band } is played on no channel
preamp-range = The preamp may lift or lower at most { $most } dB, not { $decibels } dB
profile-too-loud = This profile lifts the sound by up to { $peak } dB, past the { $most } dB a profile may reach
listening-test-trials = A listening test holds from 1 to { $most } trials, not { $trials }
listening-test-nothing-to-test = The curve has no bands and no preamp, so there is nothing to compare with its bypass
listening-test-levels = The curve cannot be level-matched to its bypass, { $millibels ->
    [one] { $millibels } thousandth
   *[other] { $millibels } thousandths
} of a decibel apart, so it is not tested
listening-test-finished = That listening test has no trial left to answer
buffer-range = buffer length { $milliseconds } ms is outside 50 to 2000 ms
closed = the player has been closed
no-zone = There is no zone { $zone }
zone-unnamed = A zone needs a name
first-zone-stays = The first zone stays
speed-out-of-range = A speed is from { $slowest }× to { $fastest }× the song's own, not { $rate }×
unknown-queue-row = no queue row has the id { $queue_id }
queue-row-out-of-range = queue row { $row } is outside a queue of { $rows }
sync = Device sync could not { $op }
sync-off = Device sync is switched off. Turn it on in Devices.
no-pairing-code = Device sync waits for a pairing code to be saved on this device.
unknown-sync-device = no device in sync is called that
nothing-handed-off = that device is playing nothing held here
unknown-received-song = that song from another device is no longer waiting
received = The song from another device could not be { $op }
musicbrainz-copy-not-removed = The copy of MusicBrainz could not be removed: { $source }
musicbrainz-copy-removal-not-kept = The copy of MusicBrainz was removed, but this phone could not note that it is not to be fetched again: { $source }
sync-certificate = That file is not a certificate this device can trust: { $source }
sync-certificate-file = The server's certificate could not be { $op }
layout-unreadable = The layout cannot be read: { $source }
recompress-staging = The re-compressed copy could not be made: { $source }
recompress-failed = The song could not be re-compressed: { $source }
unknown-recompress-stage = That re-compressed copy is no longer held
recompress-not-written = The song holds { $written } bytes where its re-compressed copy holds { $staged }, so the copy was not taken
tags-unwritable = Tags of this kind of file cannot be written
tags-unconfirmed = The file did not read back with the tags written
tags-document = The song's file could not be { $op }
tags-unrestored = The song's file was left damaged by a failed write and could not be put back; its original is kept at { $kept }
tag-number = A track or disc number must be a whole number above zero
no-lyrics-kept = No lyrics are kept for this song
lyrics-cannot-stand-beside = The folder this song was granted from does not let a lyric sheet be written beside it
lyrics-unsaved = The lyrics could not be saved beside the song
lyrics-document = The lyric sheet beside the song could not be { $op }
lyrics-document-unread = The lyric sheet beside the song could not be read
sheet-read = read
sheet-made = made
sheet-opened = opened
sheet-written = written
impulse-extension = A room correction file must be an audio file
impulse-too-large = The room correction file is larger than a phone keeps
impulse-not-staged = No room correction file is being staged
no-impulse = The file holds no response room correction can use
impulse-pair = The two speaker responses are not a pair: { $source }
impulse-file = The room correction file could not be { $op }
folder = the application folder could not be created
store-created = created
store-opened = opened
store-laid-out = laid out
store-read = read
store-written = written
download-opened = opened
download-read = read
download-written = written
download-finished = finished
rewrite-copied-aside = copied aside to edit
rewrite-recorded = recorded so it could be put back
rewrite-opened = opened for writing
rewrite-written = written
rewrite-read-back = read back
sync-start = start
sync-mint = make a new pairing code
sync-read-code = read that pairing code
sync-missing = list the songs this device lacks
sync-keep = keep your changes
sync-handoffs = read what other devices are playing
sync-forget = forget that device
received-opened = opened
received-copied = copied
received-finished = finished
impulse-kept = kept
impulse-found = found
impulse-removed = removed
quick-connect-off = This server has Quick Connect off, so sign in with the password
sign-in-cancelled = The sign-in was cancelled
history-file = The listening history file could not be { $op }
history-file-read = read
history-file-written = written
no-history-user = Name the { $service ->
    [lastfm] Last.fm
   *[listenbrainz] ListenBrainz
} user whose listens to bring in, or save an account for it first
no-lastfm-application = Give the API key and shared secret of your Last.fm app first
lossy-for-a-replacement = The downloaded file is lossy, and a lossless copy was asked for as a higher quality version
not-a-variant = That copy is not kept as a version of this song

explore-already-held = This song is already in your library.
on-the-air = This station only streams, so it cannot be downloaded
station-silent = The station had nothing to play just now
