lookups-note = MusicBrainz for what a release and an artist are, the Cover Art Archive for a cover, Wikimedia Commons for a portrait, LRCLIB and Better Lyrics for lyrics.
mirror-note = MusicBrainz's own export, a 7.5 GB download read into a copy of about 10 GB kept here, compressed and indexed; the build wants some 50 GB of room for about an hour. A lookup is answered from it in milliseconds, before the network, and a synced device without a copy asks this one.
mirror-absent = No copy is held yet. Building one fetches the export and reads it, which takes a while; lookups go on as before meanwhile.
metered-note = A connection the system reports as metered, a phone's hotspot or a capped plan, is the one these switches are about; one it cannot tell is taken as not metered. A song played in place is neither skipped nor held.
waiting-on-the-meter = The connection is metered: downloads wait for one that is not, and go on by themselves when it changes.
next-start-note = Turned on for the next start; nothing is reached until then.
key-note = Used from the next start by the lookup, which names by ear what nothing else could, and by the Analysis pane. Leave it empty to recognise nothing.
token-note = Used from the next start by Listen, which asks AudD beside Shazam. Leave it empty to ask Shazam alone.
submitting-note = Followed as soon as it is given: every play counted from then on is sent to ListenBrainz within a minute. Leave it empty to send nothing.
earlier-plays-note = Plays counted before the token was given are kept here and not sent unless asked: every one of them goes to ListenBrainz, a hundred at a time.
earlier-plays-asked = The earlier plays are on their way, a hundred a minute, oldest first.
by-sound-note = A lookup that finds no name, recording id or ISRC to ask with, and no AcoustID answer, sends Shazam the peaks of twelve seconds of the track and asks MusicBrainz for what it names. The Analysis pane recognises the same way.
listening-note = Listen names a song playing on the desktop or into a microphone, whether or not the library holds it. A microphone named in the Listen sheet is kept here too.
the-desktop = The desktop
a-microphone = A microphone
listen-names-what-this-machine-is = Listen names what this machine is playing — a video, a stream, another player — by recording the desktop's own output.
listen-names-what-is-playing-in = Listen names what is playing in the room, heard through the microphone chosen below.
other = Other
quickest-to-answer-enough-for-a = Quickest to answer; enough for a clear recording of a well-known song.
enough-for-most-songs-even-over = Enough for most songs, even over a little noise.
the-best-chance-with-a-noisy = The best chance with a noisy room, a quiet passage or a rarer song.
a-length-of-your-own-set = A length of your own, set in the settings file.
reach-the-network = Reach the network
off-the-library-is-what-the = Off, the library is what the files say
keep-a-copy-of-musicbrainz-here = Keep a copy of MusicBrainz here
off-musicbrainz-is-asked-over-the = Off, MusicBrainz is asked over the network or of a synced device
build-it-again = Build it again
build-it-now = Build it now
remove-the-copy = Remove the copy
offer-the-copy-to-your-phones = Offer the copy to your phones
off-a-phone-asks-this-copy-one = Off, a phone asks this copy one lookup at a time and keeps none of its own
stop-building = Stop building
ask-as-soon-as-a-scan = Ask as soon as a scan ends
off-the-reference-is-asked-only = Off, the reference is asked only when Enrich is pressed
look-things-up-on-a-metered = Look things up on a metered connection
off-the-reference-is-not-asked = Off, the reference is not asked while the connection is metered
download-on-a-metered-connection = Download on a metered connection
off-a-providers-downloads-wait-for = Off, a provider's downloads wait for a connection that is not metered
study-every-track-as-a-lookup = Study every track as a lookup runs
off-a-track-is-decoded-only = Off, a track is decoded only to be heard or named
name-a-track-nothing-else-can = Name a track nothing else can by how it sounds
off-no-tracks-sound-is-sent = Off, no track's sound is sent to Shazam
fetch-lyrics-for-every-track-as = Fetch lyrics for every track as a lookup runs
off-words-are-asked-for-only = Off, words are asked for only as a track plays
choose-a-lyric-sheet-in-the = Choose a lyric sheet in the language the system is set to
off-of-sheets-in-several-languages = Off, of sheets in several languages the first by name is read
user-token = User token
press-again-to-send-every-earlier = Press again to send every earlier play
send-earlier-plays = Send earlier plays
listen-to = Listen to
for = For
mirror-building = Building: { $doing }.
mirror-step-waiting = Waiting for the network
mirror-step-downloading = Downloading the export
mirror-step-verifying = Checking the download
mirror-step-reading = Reading the export
mirror-step-indexing = Indexing what was read
mirror-step-placing = Placing the tracks with their recordings
mirror-step-writing = Writing the compressed copy
mirror-step-settling = Settling the index
mirror-step-done = Done
mirror-step-to-come = To come
mirror-step-waits = Waiting
mirror-step-under-way = Under way
mirror-step-bytes = { $read } of { $of } GB
mirror-step-share = { $percent }%
mirror-held = The export of { $dump } is held, { $held } GB on disc.
replication-note = A MetaBrainz access token, free from metabrainz.org for use that is not commercial, lets the copy follow MusicBrainz's hourly changes, so it is never more than an hour behind. The next build keeps the export's tables beside the copy for it, some 30 GB more. Leave it empty to refresh the copy only from each new export.
mirror-failed = The last build failed: { $why }.
mirror-stopped = The build was stopped; what was downloaded is kept for the next one. It begins again when asked, or by itself once MusicBrainz publishes a newer export.
mirror-followed-to = It follows MusicBrainz's changes up to packet { $packet }, applied { $ago }.
mirror-follows-from-the-export = It follows MusicBrainz's changes; no packet has been applied since the export yet.
mirror-followed-no-further = It followed MusicBrainz's changes up to packet { $packet }, applied { $ago }, and follows them no further, since no MetaBrainz token is set.
mirror-follows-without-a-token = It does not follow MusicBrainz's changes, since no MetaBrainz token is set.
mirror-follows-without-its-tables = It does not follow MusicBrainz's changes: it was built without the tables they are applied to. Build it again to keep them.
mirror-offered = It is offered to your phones.
mirror-kept-here = It is kept from your phones.
update-now = Update now
stop-updating = Stop updating
mirror-updating = Updating: packet { $packet } of { $newest }.
mirror-updating-to-the-newest = Updating: packet { $packet }.
update-packets = Packets
update-packets-applied = { $applied } of { $due ->
    [one] { $due } packet
   *[other] { $due } packets
}
update-packets-applied-so-far = { $applied ->
    [one] { $applied } packet applied
   *[other] { $applied } packets applied
}
update-step-asking = Asking for packet { $packet }
update-step-applying = Applying packet { $packet }
update-step-rewriting = Rewriting the entries it touched
update-changes = { $done } of { $of ->
    [one] { $of } change
   *[other] { $of } changes
}
update-entries = { $done } of { $of ->
    [one] { $of } entry
   *[other] { $of } entries
}
update-unmade-busy = The copy could not be updated: a build or another update holds it.
update-unmade-online-off = The copy could not be updated: Reach the network is off.
update-unmade-no-token = The copy could not be updated: no MetaBrainz token is set.
update-unmade-malformed-token = The copy could not be updated: a MetaBrainz token is forty letters and digits.
update-unmade-token-refused = The copy could not be updated: MetaBrainz refused the token.
update-unmade-no-copy = The copy could not be updated: no copy is held.
update-unmade-no-tables = The copy could not be updated: it was built without the tables the changes are applied to.
update-unmade-new-schema = The copy could not be updated: MusicBrainz changed its schema, so it follows the changes again once the next export is built.
update-unmade-unreachable = The copy could not be updated: MetaBrainz could not be reached.
update-unmade-unapplied = The copy could not be updated: the changes could not be applied here, and the log says why.
look-for-new-releases = Look for new releases from the artists held
off-no-artist-is-asked-for-new = Off, no artist is asked about what they have put out since
only-from-favourite-artists = Only from favourite artists
off-every-artist-held-is-asked = Off, every held artist MusicBrainz names is asked
new-releases-note = MusicBrainz is asked about one artist at a time, each at most once a day, in the background and never on a metered connection unless lookups are allowed there. What came out since the last asking is shown under New releases in Suggestions and told once in a notification.
