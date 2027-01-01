dialog = Welcome to Resonate
step-place = Step { $at } of { $count }: { $step }
step-of = Step { $at } of { $count }
step-greeting = Welcome
step-look = Look
step-library = Library
step-accounts = Accounts
step-guide = Guide
step-done = Done
greeting-title = Welcome to Resonate
greeting-lead = Your music, played bit for bit: your own library, your services and your devices, in one quiet window.
get-started = Get started
get-started-hint = Set up the look, your music and your accounts
skip-setup = Skip setup
skip-setup-hint = Leave the setup now; Settings holds every part of it
look-title = Make it yours
look-lead = Pick a palette, an accent and a text size. The whole window wears them at once, and Settings keeps them under Appearance.
library-title = Where is your music?
library-lead = Choose the folders that hold your music. Resonate reads them, then keeps watching them for new songs.
choose-a-folder = Choose a folder
choose-a-folder-hint = Pick a folder of music to add to the library
songs-held = { $count ->
    [one] { $count } song
   *[other] { $count } songs
}
in-folders = { $count ->
    [one] in one folder
   *[other] in { $count } folders
}
no-folder-yet = No folder chosen yet
reading-the-folders = Reading your music: { $read } of { $found } files
library-later = You can leave this for later: add folders from Settings under Library, or drop one on the window.
accounts-title = Bring your services
accounts-lead = Sign in where you already listen. Each one is optional, and Settings holds them all under Accounts.
account-tidal = TIDAL
account-tidal-about = Your TIDAL subscription, lossless and played in place.
account-apple-music = Apple Music
account-apple-music-about = Your Apple Music subscription, lossless and played in place.
account-media-server = Your media server
account-media-server-about = Jellyfin, Emby or Subsonic, played in place from your own server.
account-youtube-music = YouTube Music
account-youtube-music-about = Keep songs from your YouTube Music account in your library.
account-spotify = Spotify
account-spotify-about = Bring your Spotify playlists over and keep them in step.
account-scrobbling = Scrobbling
account-scrobbling-about = Tell Last.fm or ListenBrainz what you play.
account-devices = Your devices
account-devices-about = Keep playlists, favourites and what plays in step across your computers and phones.
signed-in = Signed in
syncing-on = On
not-set-up = Not set up
set-up = Set up
set-up-hint = Show how to sign in to { $service }
change = Change
change-hint = Show the settings of { $service }
fold = Done
fold-hint = Fold { $service } away
accounts-later = Nothing here is needed to play your own music.
guide-title = How it works
guide-lead = Five things worth knowing before you press play.
lesson-browsing = Browse and search
lesson-browsing-about = Albums, artists and songs sit in the sidebar. Start typing anywhere to search the whole library. Press Enter to open the highlighted result or the first match.
lesson-playing = Play and queue
lesson-playing-about = Press a song to play it or queue it to play next. Zones let each room play a queue of its own.
lesson-sound = The sound
lesson-sound-about = Played bit-perfect where the device allows and resampled cleanly where it does not, with an equaliser under Settings.
lesson-words = Lyrics and analysis
lesson-words-about = Lyrics follow the song line by line. Analysis draws a song's spectrum and tells whether it is truly lossless.
lesson-together = Together
lesson-together-about = Sync your devices, share a playlist with friends or host a listening party.
done-title = You're all set
done-lead = Here is what you set up. Everything can be changed later in Settings.
done-look = Look
done-library = Library
done-accounts = Accounts
look-worn = { $palette }, { $size } text
library-held = { $songs ->
    [one] { $songs } song
   *[other] { $songs } songs
} in { $folders ->
    [one] one folder
   *[other] { $folders } folders
}
no-library = No folder yet: add one in Settings under Library
no-accounts = None yet
start-listening = Start listening
start-listening-hint = Close the welcome and open your library
back = Back
back-hint = The step before
next = Next
next-hint = The next step
leave-hint = Leave the setup
main-service-title = Which one do you listen on most?
main-service-none = None of these
main-service-none-means = Searches go beyond your library through MusicBrainz.
main-service-waits = Sign in to { $service } below, and searches will go there first.
main-service-leads = Searches go to { $service } first, then to the other services you sign in to here, then to MusicBrainz. Settings holds the order under Accounts.
searched-first = { $service } first
done-search = Search
