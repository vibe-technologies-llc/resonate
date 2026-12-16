signed-in = signed in to Spotify; the refresh token is kept in { $settings }
follow-or-move = `resonate spotify --follow` keeps the account's playlists in step, `resonate spotify --move` copies them once
signed-out = signed out of Spotify; nothing more is asked of the account, and { $playlists ->
    [one] { $playlists } playlist
   *[other] { $playlists } playlists
} kept the rows and no longer followed it
open-to-sign-in = open this address to sign in to Spotify, with { $redirect } listed among the app's redirect URIs:
soloist-fetched = fetched Soloist { $build }; it lapses on { $expires }
pair-in-spotify = open Spotify on any device and choose "{ $device }" from its devices
soloist-paired = paired; Soloist is ready
now-playing = { $title } by { $artist }
now-playing-alone = { $title }
status-build = Soloist { $build } lapses on { $expires }
status-not-fetched = no Soloist is here yet; `resonate spotify --fetch-soloist` fetches it
status-stopped = Soloist is stopped
status-no-key = no Soloist key is set; spotify-soloist-key names one made at developer.spotify.com/dashboard/soloist
status-running = Soloist is running
status-device = the device is named "{ $device }"
status-playback-granted = the account's grant allows playback
status-playback-not-granted = the account's grant does not allow playback; `resonate spotify` signs in again
