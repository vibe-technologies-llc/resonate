setting-unsaved = Couldn't save that setting — the settings file couldn't be written
setting-writer-stopped = Couldn't save that setting — the part that writes the settings stopped
search-placeholder = Type to search title, artist or album
cut = Cut
copy = Copy
paste = Paste
select-all = Select everything
search-hint = Words match a title, artist or album, and a term narrows them — everything written has to hold at once, unless or sits between two, where either will do, and a leading - takes one out. title:, artist: and album: scope the words beside them; year:1970-1979, added:<30d, length:>5m, rate:>=96k, depth:24, codec:flac and is:lossless, lossy, mono, stereo, multichannel and hires narrow by what the file is. plays:>5 is every play a track ever had and plays:>5@30d only the ones inside that span. bpm:120..130, key:Am or key:8A and energy:>=7 narrow by what a study measured, and key:~8A or bpm:~124 take the keys and tempos that mix with it too. Anything the grammar cannot read is searched for as the words it was written as.
search-region = Search
jumped-to = Jump to
jumped-nowhere = No match
sidebar = Library
pinned-hint = Open this pinned playlist
downloads-panel-label = Downloads
magnified-label = Cover
enriching-label = Enriching…
enriching-hint = The reference is being asked about the library; opens the Online settings
show-downloads-hint = Show the songs asked for and how each is getting on
hide-downloads-hint = Hide the songs asked for
dismiss-download-hint = Take this song off the list
clear-downloads-hint = Take every finished song off the list
ask-again-hint = Ask the providers for this song again
cancel-download-hint = Stop downloading this song
keeping-songs = Keeping songs
stop-keeping-hint = Stop keeping songs; the rest stays queued for the next time
play-download-hint = Play this song
open-download-hint = Open the album this song is on
delete-the-track-hint = Move the file to the trash and take the song out of the library
moved-to-the-trash = Its plays stay in your statistics.
a-cut-goes-whole = It is cut from a file holding other tracks too, so the whole file goes to the trash, and every track cut from it.
name-placeholder = Name the playlist, then press enter
acoustid-placeholder = An AcoustID client key, then press enter
replication-token-placeholder = A MetaBrainz access token, then press enter
audd-placeholder = An AudD API token, then press enter
listenbrainz-placeholder = A ListenBrainz user token, then press enter
discord-app-placeholder = Your Discord application's id, then press enter
discord-icon-placeholder = An asset key or an image address, then press enter
figure-placeholder = A number, then press enter
looking-placeholder = Which headphones, then press enter
organising-placeholder = How the files are filed, then press enter
typed-root-placeholder = Or type a folder, then press enter
section-library = Library
section-collection = Collection
section-now-playing = Now playing
pane-albums = Albums
pane-artists = Artists
pane-tracks = Tracks
pane-statistics = Statistics
pane-listening-party = Listening Party
pane-queue = Queue
pane-playlists = Playlists
pane-favourites = Favourites
pane-suggestions = Suggestions
pane-missing = Missing
pane-services = Services
pane-lyrics = Lyrics
pane-inspector = Inspector
pane-visualiser = Visualiser
pane-analysis = Analysis
pane-settings = Settings
token-unknown = ListenBrainz does not know that token, so nothing will be sent under it
token-unchecked = ListenBrainz could not be asked whether it knows the token
seconds-from-0-to-600 = Seconds, from 0 to 600
read-that-playlist = read that playlist
read-those-playlists = read those playlists
acoustid-key-cleared = Nothing is recognised from the next start
acoustid-key-taken = The key is used from the next start
replication-token-cleared = The copy of MusicBrainz no longer follows MusicBrainz's changes
replication-token-taken = The copy of MusicBrainz follows MusicBrainz's changes from its next build
audd-token-cleared = AudD is not asked from the next start
audd-token-taken = The token is used from the next start
listens-not-sent = Nothing heard is sent to ListenBrainz from now on
listens-sent = What is heard from now on is sent to ListenBrainz
read-that-listing = read that listing
read-the-library = read the library
read-that-suggestion = read that suggestion
read-those-tracks = read those tracks
read-that-album = read that album
downloads = Downloads
clear-finished = Clear finished
play-that-song = play that song
cancel = Cancel
delete = Delete
listen-hint = Listen for a song on the desktop or a microphone — { $keys }
keyboard-shortcuts-hint = Keyboard shortcuts — { $keys }
command-palette-hint = Command palette — { $keys }
clear-search-hint = Clear the search — { $keys }
keep-the-track-hint = Keep the song — { $keys }
about-albums = Every album the library has scanned
about-artists = Every artist the library has scanned
about-tracks = Every track the library has scanned
about-statistics = How much has been played, and what most
about-party = Hear the same song at the same moment as your friends
about-queue = What is queued, in the order it will play
about-playlists = Lists you have saved, and what is in them
about-favourites = The artists, albums and tracks you have starred
about-suggestions = Lists the catalog offers to make out of what it holds
about-missing = What the releases are short of, and what the artists have put out that the library does not hold
about-server = What the services you have set up hold, to browse and to play or keep
about-lyrics = The words to the playing track, where a source has them
about-inspector = What the playing file is, and what reaches the sink
about-visualiser = The spectrum and the waveform of what is being heard
about-analysis = The whole playing track: its waveform, its spectrum, whether it is the lossless file it claims to be and what its audio is
about-settings = Output, processing and library settings
token-held-by = The token is { $user }'s on ListenBrainz
nothing-continued = Nothing { $device } was playing is in this library
delete-songs = { $count ->
    [one] Delete this song?
   *[other] Delete these songs?
}
songs-moved-to-the-trash = { $count ->
    [one] { $count } song is moved to the trash and taken out of the library.
   *[other] { $count } songs are moved to the trash and taken out of the library.
}
song-by-moved-to-the-trash = “{ $title }” by { $artist } is moved to the trash and taken out of the library.
song-moved-to-the-trash = “{ $title }” is moved to the trash and taken out of the library.
queued-and-playing = { $count ->
    [one] { $count } track queued and playing
   *[other] { $count } tracks queued and playing
}
to-play-next = { $count ->
    [one] { $count } track to play next
   *[other] { $count } tracks to play next
}
added-to-the-queue = { $count ->
    [one] { $count } track added to the queue
   *[other] { $count } tracks added to the queue
}
measured-as-placeholder = measured
delete-songs-from-every-device = { $count ->
    [one] Delete this song from every device?
   *[other] Delete these songs from every device?
}
goes-from-every-device = Your other devices that let other devices delete songs move their copy to the trash too.
told-when-sync-next-runs = Sync is off, so your other devices are told the next time it runs; those that let other devices delete songs then move their copy to the trash too.
