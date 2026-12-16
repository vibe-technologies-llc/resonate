---
paths:
  - "crates/resonate/**"
  - "crates/resonate-cli/**"
  - "crates/resonate-ui/src/settings.rs"
  - "crates/resonate-ui/src/views/settings/**"
---

# The binary: arguments, signals, the terminal and the settings

## The grammar

- **`main.rs` is `run`'s dispatch and the opening of the catalog, vault and settings; each
  subcommand lives in a module of its own**: `sinks`, `explain`, `scanning` (`scan`, `enrich`),
  `missing` (`missing`, `poll`), `roots` (`roots`, `forget`), `tagging` (`tag`, `dedupe`),
  `organising`, `playlist` (`playlists`, `playlist`, `import`), `playing` (`play`, `queue`,
  `players`), `connected` (`sync`, `shared`, `party`), and for every pass `passes::until_told`.
  The window's launch is `window.rs` (behind `ui`), what a file argument becomes `arguments.rs`,
  the engine's settings from the flags and file `engine_settings.rs`, the kept queue `resuming.rs`.
- **Written once, read three times.** The grammar is `resonate-cli`'s `grammar.rs`, the clap derive
  alone (the binary names it `cli`), every help and about said through `words::grammar`; `said.rs`
  says clap's own words: the help template's headings (`template_for`, a section headed only where
  the command has one, in clap's order), the help and version flags (`said`, `command`, last in each
  list by `SAID_LAST`) and `man_heading`, the section headings clap_mangen writes in English. The
  crate reaches `clap` and `resonate-words` alone, so the binary's `build.rs` takes it as a build
  dependency; `vocabulary.rs` maps `QualityArg` to `engine::Quality` through the binary's own
  `Meaning` trait, since a `From` between two other crates' types is refused. **The help is said in
  the language the settings choose**: `run` speaks `config::spoken_before_the_grammar` (the
  `language` key alone, read leniently from the file `--config` names, `named_on_the_command_line`,
  else the default one) and parses through `resonate_cli::parsed_from`, so a key that will not read
  is reported by the full load after. **`build.rs` writes each language's man pages**
  (`write_every_grammar`): it speaks each `Language` in turn and writes the pages into the output
  folder for English, `<tag>/` beside it for any other, the headings said
  (`headed_in_the_language_spoken`); the completions are written once, in English, since a shell
  takes one file a program. clap's errors, its `[default: …]` and `[possible values: …]` notes and
  the `help` subcommand's line are clap's and stay English. It builds the command on a thread
  of `GRAMMAR_STACK_BYTES` (16 MiB): a build script is unoptimised, and the whole grammar's derive
  overflows Windows' 1 MiB main stack (Linux's 8 MiB hides it). Flags mirroring a config key are
  `global`; `--bit-perfect` with `--no-bit-perfect` is `Error::BitPerfectBothWays`, checked in `run`
  (a `global` flag propagates into the subcommand, where `conflicts_with` misses the one given
  before it).
- **`play` and `playlist <name>` set the transport** via `cli::TransportArgs` (under `playlist` it
  conflicts with every editing flag). Volume is a whole percent. Shuffle and repeat are sent before
  the `Load`. `--speed` is a whole percent of the song's own, 50 to 200 as `--volume` is a percent,
  and `--pitch kept|tape` (`cli::PitchArg`); both go into the player's `EngineConfig` for the run
  (`paced_as_asked`) over the `speed` and `speed-pitch` keys, and like `--volume` are not kept
  (`play_takes_a_speed_and_its_pitch_for_the_run_over_the_setting`).
- **`abx FILE [--trials N] [--of equaliser|restoration|resampler|dither] [--against-…]` is the
  listening test at the terminal** (`abx.rs`, `eq.md`'s *The listening test*): the equaliser
  against its bypass by default, else the setting `--of` names as set against the `--against-…`
  arm (`cli::AbxArgs`, flattened; an `--against` flag of another test is refused in `run`, since
  clap cannot say a flag is allowed only beside one value): one song looped, keys `a` `b` `x` `1`
  `2` `q` `?` from `input::strokes`, which reads a byte at a time on a terminal (`KeyAtATime`, none in the background) and a line at a time
  piped, and ends at end of input. It prints through `said!` like `play`.
- **`tag --lyrics FILE…` writes the lyrics fetched for each file beside it** (`tagging::lyrics_beside`,
  `lyrics.md`'s *Writing a fetched sheet beside the track*): printed until `--apply`, like the rest
  of `tag`; `--replace` writes over a sheet already standing there, which is otherwise left alone and
  said so. Each file is read as `from_here` reads it and found by `Library::track_at`; one not in
  the catalog, cut from a shared file, with no fetched lyrics kept, already holding them, or beside a
  richer sheet is said and not counted as failing; a sheet that could not be written is, so the run
  ends `FilesFailed`. It conflicts with `--root` and `--undo`. **`--into-tags` writes them into
  each file's own tags instead** (`tagging::lyrics_into_tags`, a retag run over
  `RetagOptions::lyrics`, `library.md`), its plan printed as the rest of `tag` prints one with a
  lyric field shown as its count of lines (`shown`), and `--undo` puts it back like any run; it
  conflicts with `--replace`.
- **`tag --tempo-and-key FILE…` writes the tempo and key a study measured into each file's tags**
  (`tagging::tempo_and_key_into_tags`, a retag run over `RetagOptions::tempo_and_key`, `library.md`),
  each file found as `--lyrics` finds it; printed until `--apply`, put back by `--undo`. It
  conflicts with `--root`, `--undo` and `--lyrics`.
- **`scan` is incremental and off links unless told** (`--full`, `--follow-links`). With
  `organise-new-songs` on it then organises the songs it brought (`organise_what_arrived`, over
  `ScanSummary::arrived`, `library.md`'s *Organising*), printing the moves as `organise --apply`
  does; `poll` needs nothing, its deliveries being filed by `organise-as` already.
- **`forget` reads each argument as the first of three**: a root (`Library::remove_root`); a
  path/URI `wants` lists a delivery under (`forget_delivered`, want due again); a folder, whose rows
  with a gone file `Library::retire` drops even on an unmounted drive (the one place a scan keeps
  them). A folder holding nothing gone says it named none of the three.

- **A playlist link is imported like a sheet, once or kept in step** (`followed.rs`). `import`
  reads an argument `PlaylistLink::read` takes as a link (any other is a file), `--upkeep once`
  (default) or `in-step` (`Error::KeptInStepOnlyWithALink` for a file; `NoPlaylistAtTheLink` where
  the service shows none), and wants every song found and not held, saying `resonate poll` fetches
  them. A public Deezer profile's link (`followed::profile_named_by`, read before a playlist link)
  is `Library::follow_profile` under the same `--upkeep` (`NoProfileAtTheLink` where private), each
  playlist said and then the profile, what was let go, deleted there or unread. `playlists
  --refresh` follows every followed profile, then reads every playlist kept in step now; one that
  fails (a profile deleted there, a lapsed sign-in) is told on the terminal with its error and the
  rest are still read, as the window's `refreshed_where_due` goes on, the command ending as
  `FollowedUnread` with the count that failed
  (`a_profile_deleted_on_its_service_is_told_and_the_next_is_still_read_again`); `playlist NAME --refresh`,
  `--upkeep once|in-step` and `--forget-link` act on one; the listing's FROM column says the service
  and how it follows.
- **A playlist's higher quality versions are listed and kept from the terminal** (`lossy.rs`, the
  window's *Find higher quality versions* sheet without its ticks, `library.md`'s *Finding higher
  quality versions*; the flags keep their older names). `playlist NAME --lossy` lists
  `Library::songs_to_better_in` as #, TITLE, ARTIST, FORMAT and STATUS (plays the held copy's codec, wanted, found lossless on the service the window's *Check
  availability* heard from, no lossless copy held and no release to want, already waiting) and says
  how many can be replaced now; `--replace-lossy` hands `Library::replace` every
  song `Replaceable::can_be_ticked` (the window's default ticks), or only the listing's numbers `--only`
  names (repeatable and comma separated, `1,3`: the listing's own numbers are what a listener
  already reads, so no title is typed or matched; `requires` `--replace-lossy` and conflicts with
  `--lossy`), a number past the last refused whole as `NotALossySong` with nothing replaced
  (`a_number_the_listing_does_not_hold_is_refused_and_nothing_is_replaced`,
  `the_numbers_chosen_are_the_only_songs_replaced`, `no_number_chosen_replaces_every_song_that_can_be`),
  and says what it did in one line, over the songs chosen:
  songs now playing a higher quality copy held beside them (nothing is moved or deleted), songs
  wanted, songs queued to download from the service holding them lossless (`Replacing::kept`, which
  the window's keep pass downloads, since the terminal's keeps ask YouTube Music alone) and songs
  needing a music folder for that (`Replacing::unfiled`), songs already waiting and songs left
  (`a_song_matched_nowhere_a_service_holds_lossless_is_queued_where_a_music_folder_is_set`). **Songs wanted are fetched by the next `resonate
  poll`**, as `import` and `playlist --refresh` leave theirs: the command starts no fetch. Neither
  flag takes another mode flag or the transport's (`conflicts_with_all`), a playlist holding no lossy
  song says so, and a name no playlist answers to is `NoSuchPlaylist` as everywhere. Nothing is
  trashed unless a lossless copy is held (`a_lossy_song_with_neither_is_left_as_it_is`).
- **`spotify` signs in to an app the listener registered and reads that account** (`spotify.rs`):
  bare, it prints the address to approve and waits (`online::signed_in_to_spotify`,
  `NoSpotifyClient` before anything is asked, the first interrupt `SpotifySignInCancelled`), keeping
  the refresh token as `spotify-refresh-token`. `--follow` and `--move` are
  `Library::follow_profile` on `ProfileLink::SpotifyAccount` in step and once, as `import
  spotify:account --upkeep ...` is too; signed out both are `NotSignedInToSpotify`, and `playlists
  --refresh` says so of a followed account and goes on. A refresh token Spotify refuses is
  `SpotifySignInLapsed`. `--forget` clears the token and `Library::let_go_of_the_profile`: each
  playlist kept from the account keeps its rows and forgets its link, or the next refresh of a public
  one would mirror what the public page holds (`online.md`'s *A Spotify account*).
- **`spotify --fetch-soloist`, `--pair`, `--play URI` and `--status` fetch and run Soloist**
  (`spotify.rs`; one of the flags at a time, `--play` beside none: `the_spotify_flags_parse_and_conflict_as_the_grammar_says`).
  Each is `OnlineOff` first. `--fetch-soloist` is a download: `Target::here` (`NoSoloistHere`), the
  `download-on-metered` gate (`Error::Metered`), then `resonate_spotify::soloist::fetched_by_default`
  from `SOLOIST_CDN` alone into `SoloistFolders::bin` (`the_soloist_is_fetched_from_spotifys_cdn_alone`),
  printing the build and the day it lapses. `ready_launch` is what the other three share:
  `NoSoloistKey`, `SoloistMissing` and `SoloistExpired` before anything runs
  (`a_fetch_or_pairing_with_online_off_or_no_key_is_refused_before_anything_is_asked`). `--pair`
  starts Soloist, names the device in the sentence and waits for `Running::Ready`, the first interrupt
  or `A_PAIRING_LAPSES_AFTER` (`SoloistNotPaired`); `--play` needs a signed-in account
  (`NotSignedInToSpotify`), a link `SpotifyUri` reads (`NotASpotifyUri`), plays it through `Connect` and
  prints each song as it changes until interrupted; `--status` is passive and starts nothing: it prints
  the build, the device, whether the pidfile names a living Soloist (`resonate_spotify::soloist::running_in`,
  `a_status_run_leaves_a_running_soloist_alone`) and whether the grant allows playback. `--pair` and
  `--play` stop the Soloist they started, and starting one sweeps another process's, so a window
  running at the time loses its Soloist and starts it again.
- **`jellyfin [--forget]` signs in to the `jellyfin` server with Quick Connect** (`jellyfin.rs`):
  `OnlineOff`, `NoJellyfinServer` and `QuickConnectOff` (Emby, or Quick Connect off) before a code is
  asked; the code is printed with where to approve it, the first interrupt cancels
  (`JellyfinSignInCancelled`), and one `config::edit` keeps `jellyfin-token`, `jellyfin-user-id`,
  `jellyfin-device` and the user's name in `jellyfin-user` and clears `jellyfin-password`
  (`a_quick_connect_sign_in_keeps_the_session_and_lets_go_of_the_password`); `--forget` clears the
  three. No running window is told (no `Reloadable`), as `ytmusic sign-in`.
- **`ytmusic keep URL` and `ytmusic check` are the terminal's YouTube Music** (`ytmusic.rs`, online
  alone; a build without it is `NoServed`). `keep_of` reads a song link (`watch?v=`, a `youtu.be`
  address whose path reads as a video; a `watch` link naming a list too is the song) or a `playlist?list=` on `music.youtube.com` or
  `youtube.com`, anything else `NotAYoutubeMusicLink` before the catalog opens; `online = false` is
  `OnlineOff`, `youtube-music` off `YoutubeMusicOff`, asking nothing, as no music folder is
  `NoDeliveryFolder` before any `yt-dlp` runs. A song is named by one `yt-dlp -J`
  (`YtMusic::song`: `track`, `artist`, `album`, falling to `title` and `channel`; `NoSuchVideo` where
  gone), a list by its flat listing's `title` (`PlaysInPlace::mix`), queued (`providers.md`'s *Keeping
  a song from a service*) and walked at once, printing landed, gone and unkept. Reading names leaves on
  the first interrupt (`signals::leave_when_told`); the walk runs under `cancel_when_told`, the first
  interrupt `KeepCancelled` through `main`, which calls `stop_the_tools`. A window or poll holding the
  lock is `KeepWaitsItsTurn`, what was queued staying queued; a service stopping the pass is
  `KeepStopped`. `check` prints `YtMusic::check`. **`ytmusic sign-in` opens the sign-in window**
  (`signed_in_with`, `providers.md`'s *Signing in to YouTube Music in a window*): `OnlineOff`,
  `YoutubeMusicOff` and `NoSignInProgram` before anything starts, the first interrupt leaving
  through `signals::leave` (which kills the child), then `youtube-music-cookies` stored as the jar
  and the check printed; `ytmusic sign-out` (`signed_out_with`) takes the jar and profile away and
  clears the key only where it names that jar. No running window is told: it reads the account from
  the file it started with, as before.
- **The catalog's marks are named, not numbered.** `favourites --tracks|--albums|--artists --add|--remove
  <NAME>` (repeatable, one kind) marks through `Library::favour`: a track or album is found by the search
  on its name and kept only where its title folds to the name (`folded_name`), `--by <ARTIST>` narrows
  it, and a name two rows answer is `Error::SeveralNamed` rather than a guess; an artist is
  `artist_named`. `wants --add|--remove <TITLE>` and `missing --dismiss <TITLE>` /
  `--dismiss-release <TITLE>` (narrowed by `--artist` and `--album`) name a release track the same
  way, but act on every row the name folds to, since a want is undone by `--remove` and a dismissal by
  `--bring-back`; a name matching nothing is `Error::NothingNamed`. All live in `favourites.rs` and
  `wanting.rs`, over the calls MCP's edits make.
- **`new` lists what the held artists have newly released** (`new_releases.rs`, `library.md`'s *New
  releases*), marking what it lists told. `--look` first runs the pass in the terminal over
  `musicbrainz_itself`, among favourites alone under `--favourites` or `new-releases-favourites-only`,
  and is cancelled by an interrupt like any pass; `--want <TITLE>` wants a release whole through
  `want_album` and `--dismiss <TITLE>` dismisses it, each narrowed by `--artist` and acting on every
  release the title folds to, a title matching none being `Error::NothingNamed`.

- **A launch handed to an open window carries its engine flags, and one naming its own world is not
  handed over.** `launch` finds the window by `Running::a_window`, sends `--sink`, `--quality`,
  `--filter-phase`, `--dither`, `--noise-shaping` and `--bit-perfect`/`--no-bit-perfect` over `Tune`
  (`mpris::tuning_of`, `Desktop::tune`) before the files; a window too old for `Tune` is said not to
  have taken the settings. A launch giving `--config`, `--library` or `--vault` (`settings_of_its_own`)
  asks the bus for no window at all and opens one of its own: the open window's settings file and
  catalog are its own and cannot be swapped from outside, so handing files over while ignoring those
  flags would play them from a catalog the listener did not name.

- **`history --export FILE` and `history --import listenbrainz|lastfm [--user NAME]` carry the
  listening history out and in** (`history.rs`, `library.md`'s *The history taken out and brought
  in*). The export pages `Library::history_from` to the end and writes one ListenBrainz listen a
  line into a stage beside the file (`staged_beside`, held under `writer::Held` and named through
  `named_within`), synced and renamed over the file only once every line is written, so an export
  failing part way leaves whatever the file held byte for byte and takes its stage away
  (`an_export_failing_part_way_leaves_the_file_it_would_replace_as_it_was_and_no_stage`,
  `an_export_replaces_the_file_it_names_whole_and_leaves_no_stage`); a target that is there and
  no file (`/dev/stdout`, a pipe) has no folder to stage in and is written into as it stands
  (`written_straight`, `an_export_to_something_that_is_no_file_is_written_into_it_as_it_stands`); each line is written by hand since the headless build has no `serde_json` (`line_of`): `listened_at` the second
  it began, `track_metadata` the billed names and an `additional_info` of the MusicBrainz ids, ISRC,
  track number, `duration_ms`, `listened_ms` (time heard), `heard_elsewhere`, `origin_url` (the
  location, so a song no longer held is still named) and this build as `media_player` and
  `submission_client`. The import builds the service's `History` through `online::history` (its
  no-online twin is `Error::NoReference`; `online` off is `Error::OnlineOff`), whose user is
  `--user` or the account the token or session is held by (`Scrobbler::token_held`; none is
  `Error::NoHistoryUser`, Last.fm without `lastfm-key` and `lastfm-secret` `NoLastfmApplication`),
  and lands each page through `Library::bring_in`, saying the running count after each.
  **`history --import-file FILE` brings in a file of those lines** with no `online` and no
  account (`brought_in_from_file`): a flag of its own beside `--import`, never the same one taking
  a service or a path, so a file named `listenbrainz` is never mistaken for a service (the two
  conflict, and `--user` belongs to `--import`). `resonate_library::bring_in_file` reads the file
  twice, a line at a time: once checking every line, then landing it in pages of
  `LISTENS_READ_AT_ONCE` as `ListeningService::ListenBrainz`, so no more than a page of listens is
  held whatever the file's size, a line that is no listen is
  `resonate_library::Error::ListenLine` naming it and nothing has landed; an unreadable file is
  the library's `Io`. What it reads is in `library.md`'s *The history taken out and brought in*
  (`a_history_exported_to_a_file_is_imported_into_a_fresh_catalog_and_a_second_import_adds_nothing`,
  `a_file_with_a_line_that_is_no_listen_is_refused_with_its_number_and_brings_nothing_in`).

- **`wrapped [--year Y] [--summary]` prints Resonate Wrapped** (`wrapped.rs`): each `Slide` as text, its rankings as tables, or with `--summary` the few lines `YearReview::summary` writes. With nothing ever played it is `Error::NothingHeardYet`, exit 1; a year named with nothing in it says so and exits 0. A year that is over is the copy kept the first time it was shown, so the table, the window and the phones agree on it for good (`library.md`).

- **`shared` is the terminal's way into shared playlists** (`together.rs`, `shared-playlists.md`): bare, a
  table of them; `--share PLAYLIST` prints the two links; `--join LINK`, `--leave PLAYLIST`,
  `--remove-person PERSON --from PLAYLIST` (a name, without case, or a member's id; a name two other
  people share is refused as `Error::NamesakesOnTheList`, which says each one's id to name instead,
  `person_named`:
  `removing_a_name_two_people_share_is_refused_and_names_both_so_either_may_be_picked_by_id`),
  `--reset PLAYLIST`; `--name NAME` writes `shared-name` and is the name the run itself starts with (`named_for_the_run`), so a `--join` carries it, and it tells the service (`Shared::named`) so every list already joined is renamed; a list whose person already carries the name is not written again (`SharedList::is_named`). It
  waits up to 20 s for what it did to reach the server and **fails
  (`Error::SharedNotSettled { standing }`) rather than print a link or a success the server has not
  taken**: `--share` and `--join` tell the list only once it stands `Reached` with nothing owed
  (`settled_at`, `settled_in`), `--leave` once `Shared::leaving` no longer holds the list
  (`settled_leaving`), and a standing the server gave for good (`ServerTooOld`, `TurnedAway`,
  `NoServer`) ends the wait early (`not_to_be_waited_out`)
  (`a_playlist_shared_toward_a_stopped_server_is_never_settled_so_no_link_is_told`,
  `a_list_left_toward_a_stopped_server_is_not_settled_while_the_leaving_is_owed`). A window holding `shared.lock` makes it
  `Error::SharedBusy`. **A `resonate://shared/` or `resonate://party/` argument or `OpenUri` is an
  invitation, not a song** (`together::accepted`, `Host::invited`; a launch's arguments are taken out by `invitations_among` and judged by `started_in_the_window` only once `together::start` has set the server in use, so a link naming the device's own server joins at once, `a_launchs_links_are_judged_against_the_server_the_launch_runs_on`), though `resonate` is a played-in-place
  scheme (a shared playlist joins at once; a party's link is offered to the window first, `party.md`), and one given while a window is open reaches it as it was given (`Running::invite`, `mpris.md`); the desktop entry declares `x-scheme-handler/resonate`, the one claim not on the bus's list; the Windows installer registers the scheme in the user's registry (`windows.md`).

- **`party start FILES` and `party join LINK` run until interrupted or the room ends** (`party.rs`), printing
  the invitation and each change of standing, with no keys and no bus, since the host's queue is the
  point and a guest's transport belongs to the party. `online = false` makes them `Error::SyncOff`.
  `party-time-server` (`time.cloudflare.com` unless set, blank none, none while `online` is off;
  `Config::party_time_server`) is the time server each seat measures its clock against, for the
  window's party too (`party.md`'s *Measuring the offset*); the pane has no row for it.

- **A zone is addressed where a running player is.** `queue` and `sleep` take `--zone <N|NAME>`
  (conflicting with `--player`): a number is the zone's (1 the first), anything else the name the
  window shows, case folded (`ZoneAsked`, `Running::zoned`, `Error::NoSuchZone`); with neither flag
  it is the first zone, as before. `queue --move-to <N|NAME>` queues nothing: it moves what the
  `--zone` zone plays onto the named one over `HandOver` (`move_the_playback`, the target's number
  read off its bus name by `Running::zone_number`), conflicting with files, `--playlist`,
  `--player`, `--next` and `--play`. **`queue --show` and `queue --activate PLAYLIST` are the
  player's track list and playlists for any program**, on every system, since a Windows player has
  no bus and its pipe answers this build's clients alone: `--show` prints the zone's rows in the
  order loaded (`Running::rows`), the one playing marked `PLAYING_MARK`, and `--activate` asks the
  zone's own `Playlists` and plays the one named, exactly before any case (`offered_named`, as
  MCP's `play_playlist`), as MPRIS's `ActivatePlaylist` does; a name it does not offer is
  `Error::NoSuchPlaylist`. Both queue nothing and conflict with the files, `--playlist`, `--next`,
  `--play`, `--move-to` and each other
  (`showing_or_activating_queues_nothing_and_needs_no_file`). `players` prints a `ZONE` column. `resonate mcp` reaches the
  same zones by number or name (`mcp.md`), and each zone's service names its device
  (`Host::device`, `mpris.md`). `play` is one player and so the
  first zone. The window's zones are made in `zoning.rs`: `Opener` fills the engine's `Opens` seam
  (a player over the same `Sources`, its bus service through `mpris::start_zone`), `restore` opens
  every kept zone and resumes its queue; the signal farewell silences every zone. The settings file
  keeps no zone key: the first zone's device, volume, speed and sing-along are `sink`, `volume`, `speed`,
  `speed-pitch` and `sing-along`, the rest live with the zones in the catalog (`library.md`), and `Opener` opens a
  kept zone at its own speed and sing-along (`opening_of`).

## Reading a file argument

One reader for URIs: `resonate-core::MediaLocation::{from_uri, to_uri}` (in core because bus and
command line both need it) maps `file://` (and the single-slash `file:/path` that Java's `File.toURI` writes) to the local source, any other scheme to a `SourceId` of
that name. Every file argument goes through it.

- **Path = the file it names *from here***: canonical where it exists, absolute where not (a missing
  file is still queued and named). The queue row is published on the bus, kept for the next run and
  matched to a library row; none read a relative path.
- **Local paths escape/unescape as *bytes*** (Latin-1 names survive); only an opaque key is held to
  UTF-8. `%00` decoding into a local path refuses the URI.
- **Another source's URI only where its scheme names a source this build's `Sources` holds**
  (`01:intro.flac` is a file here). Scheme and `localhost` are case-insensitive.
- **A URI of a service played in place is the service's only where the settings set it**
  (`served.rs`, `providers.md`: `subsonic:`, `jellyfin:`, `tidal:`, `hifi-api:`, `resonate:`, `monochrome:`, `dlna:`, each
  a song, album or artist; Monochrome's a song alone; `ytmusic:` is browsed and never queued; `dlna:`
  is the media servers on the local network wherever `online` is on, its album a server's folder): `queue_items_served` reads arguments
  through `Served::sources`, and an album or artist URI is queued as the songs the service lists
  for it. `resonate served [--service NAME]` browses a service (`cli::ServedArgs`: the name is a
  scheme, case folded; without it the first the settings set, in the registry's order): bare, its
  `first_page` (a Subsonic server's artists, a TIDAL account's favourites, the media servers a search
  of the network finds); `--artist ID`,
  `--album ID`, `--mix ID`, `--search WORDS` (`cli::BrowsingArgs`, one at a time), one table a kind
  found, each row with the URI `play` and `queue` take (`served::tables`); an id may be given as that
  URI too (`server_id` reads the URI back through the service's `named_by`), since a media server's
  ids are its own spelling, escaped in the URI; `--album` lists the albums a service keeps within
  the album (`albums_within`: a media server's folders) before its songs; `--favour ID` and
  `--unfavour ID` (the same group) mark or unmark the song the service knows by that id in the
  service's own favourites (`PlaysInPlace::favour`) and print the song's URI; a service with none
  is `NotOffered`. `resonate subsonic` is the same with
  `--service subsonic`. A bare `served` picks the first account that is set, never the media
  servers on the network (`resonate_dlna::SCHEME`), which are named to be browsed. With `online` off
  it is `OnlineOff`; no account set `NoServedService`; a
  name not set `ServiceNotServed`; `subsonic` without the account `NoSubsonicServer`; a build
  without `online` `NoServed`
  (`the_terminal_browses_the_service_named_and_a_tidal_accounts_first_page_is_its_favourites`).
- **`arguments::local_path`**: commands reading a local file alone (`info`, `explain`, `share <file>`,
  `playlist --add`).
- **`playlist --add` refuses what could not play, before it stores anything**: a folder
  (`PlaylistRowIsAFolder`), a file whose extension a scan would not admit (`PlaylistRowIsNotAudio`),
  a cue sheet that cannot be read (`Error::Codec`, from `arguments::read_sheet_cuts`) or names no audio
  that probes (`SheetNamesNoAudio`). `playlist --export FILE` refuses an extension no format names
  (`Error::NoPlaylistFormatNamed` in the library's `sheet::write`), leaving the file as it was.
- **`recompress [FILE…] [--all] [--to kept|96k|48k|cd] [--apply]` and `storage [--limit N]`**
  (`recompressing.rs`, `library.md`'s *Re-compressing a FLAC* and *Files by size*): without
  `--apply` `recompress` lists the FLAC files named (each found by `Library::track_at`, a file the
  catalog lacks said and passed over) or, with `--all`, `Library::recompress_candidates`, as SIZE,
  FORMAT and FILE with their total; with it each named file goes through `Library::recompress`
  under `signals::cancel_when_told` and `--all` through `recompress_all` under `until_told`, each
  file said as its size before and after or kept with its reason (`kept_because`), then the files
  written smaller and the bytes saved. A file that fails ends the run `FilesFailed`, a halt
  `Cancelled`. `storage` prints `Library::largest_files`' first page, `--limit` (25) files.
  `recompress-to` (`kept`, `96k`, `48k`, `cd`; `Config::recompress_to`, `kept` unless set) is the
  window's ceiling alone; `--to` keeps its own default, and both spell a `Ceiling` alike
  (`the_settings_file_spells_each_ceiling_as_the_grammar_does`).
- **`dedupe --apply` exits 1 when the trash refused a copy** (`Error::TrashRefused`, the count of
  `Deleted::kept`), after saying so; `organise --undo --apply` prints every move it refused and exits 1
  for each (`failed_to_apply`), and a cancelled walk back is `Cancelled`, never "no applied run is kept"
  (`nothing_was_kept_to_put_back`).
- **A cut row is named by frames too.** `to_uri_within` appends `#frames=START-END` (or `START-`),
  `from_uri_within` reads it; `#` in a path is always escaped. It is `xesam:url` for a cue row. A
  `#frames=` that is no span (`MediaLocation::claims_a_span`): `Error::UnreadableSpan` for
  `analyse`, warning and no row for the queue, never the whole file. A `.cue` argument or `OpenUri`
  becomes its rows via `sheet_items`; each `FILE` line is found as the scan finds it
  (`codec::the_file_a_cue_names`), so `FILE "ALBUM.WAV"` reaches `album.flac`.
- **A folder or a playlist argument is what it holds** (`items_of`, for `play`, `queue` and a window
  launch): an M3U, PLS or XSPF becomes the rows it lists (`resonate_library::cuts_listed_in`); a
  folder its audio (`names_audio`, dot-names passed over) in name order, each `.cue` as the rows it
  cuts and the files a sheet cuts not again, then its folders the same way, at most `FOLDERS_DEEP`
  (32) down, each folder walked once by its canonical path, so a link back up or to a sibling queues nothing twice (`a_folder_linked_back_to_itself_or_to_a_sibling_is_queued_once`). A playlist inside a folder is not followed
  (`a_folder_is_queued_as_the_audio_inside_it_and_its_sheet_as_the_rows_it_cuts`,
  `a_playlist_is_queued_as_the_rows_it_lists`).

## What this build advertises

Desktop entry, bus and scan advertise what this build decodes, nothing else. `MIME_TYPES`
(`crates/resonate/src/mpris.rs`) = what `SupportedMimeTypes` answers, `packaging/resonate.desktop`
declares and the metainfo's `<provides>` names, held by
`the_desktop_entry_and_the_bus_advertise_the_same_media_types` and
`the_metainfo_provides_the_media_types_the_bus_offers_and_no_others`. `resonate-core`'s
`AUDIO_EXTENSIONS` (the scan's) names the same formats plus `.rf64`, `.w64` (shared-mime-info gives
them no type). Decoders: `audio.md`.

## Signals and the terminal

On Windows the interrupts, the key reader and the settings folders are other modules (`windows.md`);
what follows describes Unix, where `signals.rs` and termios are used.

- **Desktop quit closes its zones' MPRIS services and then stops their engines.** The window's
  leaving callback calls `Player::stop_engine` for each zone so a background reader holding a
  player cannot keep its stream sounding past process exit. The engine publishes its last
  position and lets the stream fade before shutdown.
- **Hang-up and quit leave, like an interrupt.** `signals::ASKING_TO_LEAVE` = `SIGINT`, `SIGTERM`,
  `SIGHUP`, `SIGQUIT` (Ctrl-\, which `ISIG` delivers to a terminal taken a key at a time),
  watched by `quit_when_told` and `cancel_when_told`; a hang-up also tells `said` nobody reads where
  stdout is a terminal (`tests/signals.rs`).
- **A headless pass's watch is `signals::cancelling_on`**, which takes the signals and what to do
  on a second one: `cancel_when_told` is that over `ASKING_TO_LEAVE` and `leave`, and the tests
  drive it with `SIGUSR1`, a stand-in `leaving` and `exit_code_after` (128 + the signal number); a
  dropped `Interrupting` closes the watch whether or not a signal came
  (`the_first_signal_cancels_the_pass_and_a_second_leaves_with_its_number`,
  `a_pass_no_signal_interrupts_answers_its_summary_through_until_told`).
- **One signal silences the graph though the front end never answers.** `signals.rs` asks the front
  end to quit, leaves anyway after `DRAINS_WITHIN`; the farewell thread sends `Command::Stop` after
  `SILENCED_AFTER`, so a wedged window is not *heard* for the whole drain. `relay` takes a
  `Farewell` (what silences the graph, what leaves, the two delays), so the tests drive every path
  with stand-ins and short delays
  (`the_first_signal_asks_to_quit_and_a_second_leaves_with_its_number`,
  `a_front_end_that_never_answers_is_silenced_and_then_left`,
  `a_signal_with_no_front_end_listening_leaves_at_once`).
- **Output via `said!`, `said_on!`, `told!`, never `println!`/`eprintln!`** (`main.rs` denies
  `clippy::print_stdout`, `print_stderr`). Control characters but newline/tab, and the bidi
  overrides in `table::TURNS_THE_READING`, become spaces so titles and service answers cannot steer
  the terminal; the readout's line clear is the one deliberate sequence, via `said::raw`. On a
  broken pipe `said` notes nobody reads and writes no more, without exiting (`tag --apply` finishes
  the files in hand); any other write error is kept, later writes are skipped, and `main` ends in
  `Error::WriteStandardOutput` through `said::the_write_that_failed` (`resonate playlists >
  /dev/full` exits 1: `a_listing_written_to_a_full_disk_fails`).
- **A name drawn on one line is folded first**: `readout::billing`, the readout's typed line,
  `info::pairs`, a cue file's heading and `listen`'s microphones pass a title or name through
  `table::on_one_line`, so a newline in a tag cannot scroll the readout on every redraw
  (`a_title_holding_a_newline_or_a_tab_draws_on_one_line`). An engine enum a listener reads
  (`readout::output_mode`, `info::replay_gain_mode`) is said by catalog messages, never its `Debug`,
  and a count in a table goes through `resonate_words::grouped`.
- **What the terminal says comes out of the binary's catalog** (`language.md`): a file that says
  words has `crates/resonate/words/en/<file>.ftl` and says them through `words::<file>::…`;
  `columns.ftl` holds the table headings every listing shares (`words::columns`). A count is a
  Fluent selector, a figure whose precision matters is passed formatted, and a line's indentation,
  separators (` · `, ` | `) and the tabs of `sync` and `shared` stay in the code. Error `Display`,
  `report`'s `resonate:` and `caused by` lines and log lines stay English. `mod
  words` allows dead code unless every feature is on, so the full build alone refuses an unused
  message. `every_word_the_terminal_says_is_said_through_its_catalog` (`catalog.rs`) fails on a
  prose literal; its `PROPER` names what is a name or a stored spelling (a fetched correction's
  kept profile name, a `Debug` type name), `NOT_WORDS` the files that say none to a listener
  (`error.rs`, and `awake.rs`, whose power-request reason only `powercfg` reads).
- **Tables are plain text:** `Table::push` passes every cell through `table::on_one_line`; `info`
  cuts a raw tag value at `WIDEST_TAG_VALUE`. Lengths read through one clock (`info::clock`, rounded
  to the millisecond so a minute rolls over, not `1:60.000`); a *listening* total through
  `stats::heard_for`. Every other clock (`played`, the readout, `sync`'s zones) is `resonate_core::elapsed::clock`, and `ago` is `elapsed::since`, so the terminal says years where the window does.
- **Logs go to stderr** whatever the subcommand (stdout holds tables, links, `mcp`'s protocol).
  `RESONATE_LOG` goes through `EnvFilter::try_new` (`filter_of`); unparsable warns and falls back to
  `DEFAULT_LOG`. The HTTP client is held at `warn` (`ureq`, `ureq_proto`) in the default and
  after a listener's own filter unless it names `ureq`, since ureq logs whole addresses at trace and
  a query carries a token (`the_http_client_stays_at_warn_unless_the_listener_names_it`);
  `Error::from_ureq` logs its error with each address's query cut.
- **`play` with nothing to play exits 1** (`NoFileNamed`, `NothingPlayableNamed`), as does a queue
  that ran out with every track failed and none started (`Played`, `Error::NothingPlayed`; a signal
  or `q` ending it early is no failure). A key whose command fails ends the loop through the same
  farewell before the error is answered. **It names what plays**: `readout::billing` = the digest's
  title and artist where it is the row's, else the file's stem.
- **`lastfm [--forget]` signs in on Last.fm's own page** (`lastfm.rs`): `OnlineOff` and
  `NoLastfmApplication` before anything is asked, a key and secret Last.fm refuses `LastfmRefused`;
  the page is printed and opened where a browser can be (`xdg-open`, `open` on macOS, `explorer` on Windows; a
  failure only logged, so it works over SSH), the wait runs under `signals::cancel_when_told`, an end
  without the allowing is `LastfmSignInEnded`, and the session lands in `lastfm-session`. No password
  is read: the unechoed prompt is gone. `signals::leaving_on` leaves on any signals through any
  `leaving` (`a_signal_during_a_prompt_leaves_with_its_number`). `--forget` is `lastfm::sign_out`,
  in every build: it clears `lastfm-session` and lets go of Last.fm's mark in the catalog, the one
  way besides the settings pane that a service stops holding the history back (`library.md`).
- **`play` takes a key at a time on a terminal.** `input::KeyAtATime` leaves canonical mode and echo
  via `rustix`'s safe `termios`, keeps `ISIG`, restores on drop. A wedged front end's
  `process::exit` and a panic (release aborts) run no destructor: exit goes through
  `signals::leave`, and the first `KeyAtATime` installs a panic hook restoring the modes (via
  `try_lock`). `tests/terminal.rs` drives `play` on a pseudo-terminal of its own (`setsid --ctty`;
  `unsafe_code` rules out a `pre_exec`) against a PipeWire runtime folder with no daemon, sends
  `SIGINT`, `SIGTERM`, `SIGHUP` or `SIGQUIT`, and requires it to leave with exit code 0 and canonical
  mode and echo back.
  `input::keys` reads byte by byte with the escape state kept across reads (`Keyed::escaping`): an
  Escape cancels the typed line; `ESC [` reads a whole control sequence to its final byte (Ctrl or
  Shift with an arrow is the arrow; F5 to F12, Delete and the rest are nothing), `ESC O` one byte
  more (F1 to F4); a key after a lone Escape is that key
  (`a_key_sending_a_longer_sequence_is_read_whole_and_leaves_nothing_typed`). A digit or `:` starts a
  line read through the `parse` a piped line uses. With stdout a terminal, `readout::Readout`
  redraws one line each `HEARD_SAMPLE` (500 ms) and after every key, cleared before other output,
  cut by display width with `…` to a column short of the terminal's width (a wrapped line leaves its
  first row behind). Piped input: a line at a time, no readout.
- **`play` in the background reads nothing.** `input::played_in_the_background` compares the
  terminal's foreground group with the process's; where they differ neither modes nor stdin are
  touched (else `SIGTTOU`/`SIGTTIN` stops the job); says so on stderr, plays on.
- **One length reader** (`lasting::lasting`): bare number in the caller's unit (seconds for `play`
  seeks, minutes for sleep), clock (`1:30`, `1:02:03`, later fields under 60) or units coarsest
  first (`1h30m`); else `None`. A seek past `i64::MAX` frames saturates; an unreadable override is
  refused as an unknown line, not the step. Sleep spec: `track`, `queue`, `off` or a non-zero length
  kept to the second.
- **A headless pass stops at a file boundary on the first signal.** `scan`, `enrich`, `poll`, `tag`,
  `organise`, `vault --import` run through `until_told`: the first signal calls the pass's `cancel`
  (file in hand finishes, catalog follows, summary says `cancelled`); a second leaves at once.
  Cancelled: `Error::Cancelled { pass }` via `finished`, exit 1. Ran out with failures:
  `Error::FilesFailed { pass, failed }` via `none_failed`, exit 1, after the summary (scan: after
  its lookup); writes `tag` passes over by design (`Unwritten::is_a_failure`) are not failures. A
  cancelled scan asks the reference nothing after. `enrich` ends by printing its `EnrichStats` a section at a time
  (`counted_by_section`: only the outcomes counted, the count then its `Outcome::label`), then why
  it ended early. Handles are one `resonate_library::PassHandle`
  (`ScanHandle` etc. aliases); a dying thread answers `Error::Stopped { pass }` after the panic
  message goes to an error record (`pass::what_it_said`), so a new pass is an alias plus a
  `PassKind` variant.
- **`vault --verify`** (the weighing is `Library::weigh_the_vault`, which the window's Vault group runs too; the binary only prints its `VaultWeighing`) ends `ObjectsUnverified { moved, unreached }`: an object that will not read
  back is noted unvalidated; one the vault cannot reach (`Vault::failed_itself`) is said apart and
  left as the catalog had it. Covers are weighed too (`Vault::verify_cover`). `--verify --apply`
  mends what did not read back: each track of such an object is pointed back at its own file where
  that is still there (`Library::release_the_rows_of`; one the vault holds the only copy of is
  counted and left), every album naming such a cover lets it go
  (`Library::let_go_of_vault_covers`), and the run ends well unless something went unreached. A WAVE
  object packed as one zstd frame naming no length (`Vault::packed_before_the_frames`) is counted,
  and with `--apply` repacked in frames from itself (`Vault::reframe`), whatever else failed.
- **`vault --compact`** (conflicting with the other modes) swaps the JPEG covers an earlier build kept
  for byte-exact JXL transcodes where smaller; a preview until `--apply` (`vault.md`).

## Settings

From `$XDG_CONFIG_HOME/resonate/config.toml` (`%APPDATA%\resonate\config.toml` on Windows, `~/Library/Application Support/resonate/config.toml` on macOS) or `--config <FILE>` (must exist, unlike the XDG path).
**A Mac keeps its folders where macOS keeps an application's** (`config::known_folder`,
`library_folder_for`): settings and data (the catalog, the vault, the equaliser profiles, the sync
ledger) under `~/Library/Application Support/resonate`, what can be made again (the kept studies)
under `~/Library/Caches/resonate`; a set `XDG_CONFIG_HOME`, `XDG_DATA_HOME` or `XDG_CACHE_HOME` still
wins, as it does over the known folders on Windows
(`a_mac_keeps_settings_and_data_in_application_support_and_what_is_made_again_in_caches`). `--config`'s
help names no folder, since `build.rs` writes one man page for every system;
`resonate-config.toml(5)`'s FILES names all three.
CLI flag > file > `EngineConfig` defaults; an unknown key warns via `tracing`. Every key is a
`ConfigKey` variant (`ConfigKey::ALL`, in `resonate-core` so the window's `Setting::key` names the
same key the file is written under, with no table between them): a bad value names its key without
prose in an error. **Every key is one line of the `keys!` table** (`config_key.rs` in core): its
variant, its spelling and, for an on/off key, `on` or `off`, the default unless said. The table
writes `ConfigKey` (`ALL`, `as_str`), the `Switch` enum of the on/off keys (`Switch::ALL`,
`Switch::on_unless_said`) and the `Valued` enum of the rest, and `ConfigKey::sorted` tells one from
the other. **A new switch is that one line and what it does**: `Config` keeps every switch in one
`Switches` (`Config::is_on`, no field or reader of its own; `Config::take` says it before matching
`Valued` keys, so a valued key with no arm fails to compile); the window writes it as
`Setting::Switched(switch, on)`, which `settings::as_typed` and `Setting::key` take whole; the
settings pane reads it and puts it back through `views/settings/switched.rs` (`wears`,
`put_the_switch_back`, an arm a switch naming where it lives and how it is applied live), and a
group differs from as built where any switch among its keys does (`Group::switches`,
`switched_from_as_built`), held by `every_switch_is_put_back_and_weighed_by_the_one_group_holding_it`.
The man page's entry is held to the table's default by
`the_man_page_gives_every_switch_the_default_the_table_does`. `settings::stored` writes under
`Setting::key`, so no setting's key is named twice. Keys
with a flag: the `global` ones plus `volume`; the rest only pane and file. Defaults and meanings:
`config.rs` and `views/settings/`; below are the decisions. **The settings file is `config.rs` and
`config/`**: `config.rs` holds `Config`, `Bindings` and the accounts, `places.rs` the folders and
their permissions, `reading.rs` the parse (`config::load`, `Config::take`, the per-key readers) and
`writing.rs` the locked `toml_edit` writer (`config::edit`), with the tests under `config/tests/` by
subject.

- **A value that will not read costs its key alone.** `Config::take` answers the typed
  `ConfigType`/`ConfigValue` refusal; `config::parse` warns and leaves the key at its default (a
  pane renamed under `last-tab`, or another build's `window-size`, fails no command); a non-TOML
  file still does.
- **`Config`'s `Debug` prints no secret:** hand-written over an exhaustive destructuring (a key added
  and left out fails to compile), `<withheld>` for every token, password, key
  (`no_key_holding_a_secret_is_printed_by_debug`).
- **A hand-editor reads `resonate-config.toml(5)`** (`packaging/resonate-config.toml.5`, installed by
  every package): one `.TP` entry per key with its type, accepted spellings and default. A key added
  to `ConfigKey` without an entry, or an entry for a key that is gone, fails
  `every_setting_the_file_reads_is_documented_in_its_man_page_and_nothing_else_is`; the entries for
  enum-valued keys must name every spelling the setting takes
  (`the_man_page_gives_every_spelling_a_setting_takes`,
  `every_tab_the_window_remembers_is_read_back_and_named_by_the_man_page`, which walks
  `resonate_ui::Pane::ALL`, and `the_man_page_names_every_settings_category_the_file_remembers`). Defaults and wording are
  written by hand, so a changed default is changed there too.

**Keys whose rule is not obvious**

- **Live keys ride `Stored` onto a `ResonateApp` field** (`music_folder`, `file_dropped`, `organise_new_songs`, `recompress_to`,
  `scroll_volume`, `mouse_navigation`, `reduced_motion`, `scrollbars`, `tabs`, `WindowButtons`), written by the
  Appearance and Library panes, live at once. `Config::window_buttons`/`Config::tabs` fold their
  switches; close is never a window button; an off tab leaves the sidebar and pane keys,
  `RootView::set_pane` lands on the tracks, the artist page's *not held* button is not drawn.
- `theme` also takes `resonate-light` and `high-contrast-light`. `follow-desktop-scheme` and
  `follow-desktop-text-size` (booleans): wear the theme's light or dark counterpart as the desktop's
  colour scheme asks, and the size nearest the desktop's text scale (`ui.md`); each defaults to true
  where `theme` / `text-size` is not stored and false where it is, and `text-size` is then the size
  worn when the desktop says nothing. The pane writes `theme` with `follow-desktop-scheme = false`
  (and `text-size` with `follow-desktop-text-size = false`) when a palette or size is chosen by hand.
- `language`: `resonate_words::LanguageChoice`, `system` unless a tag is written; read before any
  subcommand runs (`resonate_words::speak`), the pane's change spoken by the window at once
  (`language.md`).
- `region`: `resonate_words::RegionChoice`, `system` unless a tag naming a region is written (a tag
  naming none, or no language, is refused as `ConfigValue`); `run` settles its `conventions` before
  any subcommand runs, the pane's change settled by the window at once (`language.md`).
- `keys` (a table, `[keys]`): the window's keys of the listener's, each an action's stored spelling
  (`resonate_ui::KeyAction`) to a chord or an array of them, `none` or empty taking its keys away
  (`ui.md`'s keymap). `config::Keys` is `resonate_ui::Rebinding` where the window is built and a
  unit elsewhere, so a build without `ui` reads the table as a table and nothing more. The reader
  binds every entry and merges them against this system's defaults (`Rebinding::checked`), so an
  unknown action, a chord that will not read and a chord two actions would answer to come back as
  `Error::KeysRefused`, carrying the window's typed `KeyActionUnknown`, `ChordUnread` or
  `KeysCollide` naming both actions; like any refused value it costs the table alone, every key
  staying as built (`keys_refused_cost_the_table_alone_and_every_key_stays_as_built`). A file
  without the table reads as it did (`a_file_written_before_keys_were_read_loads_as_it_did`).
  The window reads it at launch through `Stored::keys`, and the *Keys* page writes an action's
  entry through `Setting::KeysFor` (`settings.rs`'s `rebound`: an array of chord spellings, or the
  entry taken out, and the table with its last one), which reads back as the keymap the window bound
  (`the_keys_the_pane_writes_read_back_to_the_keymap_it_bound`).
- `artists-drawn`: `resonate_core::ArtistsDrawn`, `grid` unless the file says `list`.
- `other-devices-folded`: whether the sidebar's *Other devices* cards are folded, written by the
  window's heading alone; absent, as in a file from before it, they stand open (`ui.md`).
- `sidebar-width` (an integer, `resonate_core::SidebarWidth`, a figure outside its range held to
  the nearer end) and `compact-sidebar`: read together as `Config::sidebar`, laid at launch through
  `Stored::sidebar` and written by the window as the sidebar's edge is let go (`ui.md`).
- `spectrum-tilt` (`flat`, `pink`, `steep`), `spectrum-floor` (`60`, `78`, `96` dB under full
  scale), `spectrum-bands` (`thirds`, `sixths`, `twelfths`), `spectrum-falls` (`slowly`, `middling`,
  `quickly`): `resonate_core::Spectral`, each its default where absent.
- `scrollbars`: `resonate_core::ScrollbarMode`; the old switch still reads (`true` = `shown`,
  `false` = `hidden`).
- `remember-tab`, `remember-window-size`, `remember-settings-category` guard `last-tab`,
  `window-size`, `last-settings-category`; switching off removes only that value.
- `listen-for`: held to `cli::LISTENS_FOR_SECONDS`, shared with `--seconds`' parser (unbounded
  aborts `Recording::holding`). `listen-from`: `desktop`, `microphone` or a node name; the flags
  outrank both for one run.
- `speed`: a number from 0.5 to 2, read to the hundredth (`Speed::from_rate`), anything past refused
  as `ConfigValue`; `speed-pitch`: `kept` or `tape`. The first zone's (`settings::is_the_zones_own`),
  written by the window's speed control only while it steers the first zone; a party or a DoP
  stream plays at 1× whatever they say (`audio.md`).
- `channels`: `source` (the default, and what a file without the key plays), `stereo` or `mono`,
  `resonate_core::ChannelFold` (`audio.md`'s *Channel layout*); one of `SETUP_KEYS`, so a setup
  holds its own. The Output category offers it beside the sample rate (`Group::Channels`).
- `sing-along`: a boolean, false by default, valued rather than a switch since no settings group
  shows it: the first zone's, written by the lyrics pane's switch only while it steers the first
  zone (`audio.md`'s *A zone sings along*). `explain` names the stage and its crossover where the
  plan holds it.
- `bluetooth-lead-ms`, `bluetooth-awake-s`: held to `BLUETOOTH_LEAD_MS`, `BLUETOOTH_AWAKE_S` via
  `At::within` (a slipped digit is refused at startup, else hours of silence or headphones awake
  for days).
- `music-extensions`: array of supported audio extensions, case-insensitive, leading dot optional;
  absent = every extension this build scans, empty = none. `minimum-length-s`: whole seconds 0-600,
  default 0; a positive minimum passes over rows of unknown length. Both live in Settings → Filters,
  change listings at once, keep excluded rows and files (no rescan to undo) and do not restrict
  explicit playback or file operations.
- **A path key reads blank as unset and `~` as the home folder** (`config::a_path`: `library`,
  `vault`, `inbox`, `music-folder`, `convolution`); `~name` stays as written.
- `renderers` (off unless set): search the local network for UPnP media renderers and browse it
  for Google Cast receivers, and list each beside the sound server's sinks, for the window, its
  zones and `play` (`upnp.md`, `cast.md`). Off, nothing is multicast; a `sink` or `--sink` naming
  a renderer (`upnp:` and its UDN) or a receiver (`cast:` and its id) searches anyway, waiting
  for the first answer so the engine's first survey holds it, and so does `sinks --renderers`.
  The settings pane's device list switches it in the running window (`Setting::Switched(Switch::Renderers, _)`,
  `Rendering::switch`), the window holding a resting network from the start.
- `renderers-at` (empty unless set): array of `http://` addresses of UPnP renderers' descriptions
  (`http://192.168.1.20:49152/description.xml`) the search cannot hear, a network that drops
  multicast being the case; a blank or non-http entry is ignored with a warning, a non-text entry
  costs the key alone (`Config::renderers_at`, `Network::locate`; `upnp.md`). Held by every run and
  reached at start without a search (`Network::look_at_addresses`), so a network that drops multicast
  is never asked; `renderers` on adds the search beside them, and the settings pane's switch moves
  between the two (`Network::stop_multicasting`). Written by hand: the settings pane has no row for
  it. `sinks --renderer-at URL` (repeatable) adds one for the run and waits for it, searching only
  where `--renderers` is given too; an unreadable one is `Error::RendererAddress`.
- `cast-at` (empty unless set): array of Google Cast receivers, each an IP address or a host name
  and each `host:port` or a bare one taking `CAST_PORT` (8009) (`resonate_cast::Given::parse`); a
  blank entry or one that is neither is ignored with a warning, a non-text entry costs the key
  alone (`Config::cast_at`, `Casting::locate`; `cast.md`). A name is held as written (lowercased)
  and resolved only when reached, off the window's thread (`cast.md`'s *A receiver may be given by
  its address or its name*). Held and reached exactly as `renderers-at` is, with no mDNS browse
  unless `renderers` asks; `sinks --cast-at HOST[:PORT]` (repeatable) adds one for the run, an
  unreadable one `Error::CastAddress`. The settings pane has no row for it.
- `share-catalog-on-network` (off unless set): while the window is open, offer the catalog to the
  local network as a UPnP MediaServer (`upnp.md`'s *The catalog offered on the network*).
  `offering::Offered::for_the_window` starts it where the key is on; the settings pane's *The
  catalog on the network* group (Output) is its switch, written as
  `Setting::Switched(Switch::ShareCatalogOnNetwork, _)` and applied at once through
  `resonate_ui::CatalogShared` (`Offered::share`, the stop off the window's thread so its farewell
  does not hold a frame, and a switch back on, like a rename, waits for that farewell before the
  new server announces, since the old `ssdp:byebye` landing after the new `ssdp:alive` under the one
  UDN would hide a running server (`Offered::restart_after`,
  `a_catalog_switched_off_and_on_again_is_announced_after_the_old_one_has_said_goodbye`));
  `Offered::leave` stops it as the window closes. **`resonate offer` serves
  it with no window** (`offer.rs`, a verb like `scan` and `sleep`; `serve` would read as `served`, which browses): it opens the library, keeps the same `media-server-udn`,
  starts `MediaServer` and prints the port and the UDN and the counts of songs, albums, artists
  and playlists the shelves hold (`Shelf::Songs` and the rest through `Page::counting`), then waits
  under `signals::cancel_when_told`: the first signal ends the wait and the server drops, which
  sends `ssdp:byebye` before the process says it stopped and exits 0, a second leaves at once. It
  serves whatever `share-catalog-on-network` says, since running it is the listener's own ask,
  and whatever `online` says, since this is the local network and no request leaves it. A failure to
  start is `Error::CatalogNotOffered`. `--name NAME` names it for the run and outranks the
  `offer-name` key (`shown_as`; a blank one is the catalog's word). The window's server and this one keep one UDN, so the two
  are not run together (`the_catalog_is_offered_until_told_to_stop_and_byebye_is_sent` drives
  `offer` on loopback sockets, so nothing reaches the network).
- `offer-name` (empty unless set): the name the offered catalog is shown under in a control point,
  the description's `friendlyName` and the root container's title (`Config::offer_name`, a `resonate_upnp::ServerName`: trimmed,
  whitespace folded, control characters dropped, cut at 63 letters, a blank one `None`; a
  non-text value costs the key alone). Empty is the catalog word, *Resonate*, as before: the
  host's name and the listener's are never read, a name going out only where it is typed into a
  setting. The settings pane's *The catalog on the network* group carries its field
  (`Setting::OfferName`, `CatalogShared::name` and `rename`): Enter or a click outside keeps the
  name as the server cut it, and the group's reset takes it out. `Offered::rename` stops a running
  server and starts it again under the new name on a thread of its own, the stop's farewell before
  the new announcement so a control point never reads a goodbye after the hello
  (`Offer::restarting`, which `shared()` counts as still offering and `share(true)` leaves to that
  thread); a server that is off simply holds the name for the next start.
- `flac-above-96k-for` (empty unless set): array of renderer names (`upnp:` and the UDN, as
  `sinks --renderers` lists them; others and blanks ignored, a non-text entry costs the key alone)
  that are sent FLAC above 96 kHz though their protocol info states no rate
  (`Config::renderers_vouched_for`, `Network::vouch`; `upnp.md`). The settings pane's *High-rate FLAC to
  renderers* group (Output) is a switch per UPnP renderer listed and per name already in the key
  that is not on the network now, written as `Setting::FlacAbove96kFor` (the whole set; an empty
  one takes the key out of the file) and applied at once through `Renderers::vouch`, off the window's
  thread (`upnp.md`).
  A flag would name a device for one run only.
- `backends` (empty unless set): a table of a service's scheme (`subsonic`, `jellyfin`, `tidal`,
  `resonate`, `hifi-api`, `monochrome`, `ytmusic`) to an array of the roles turned on for it,
  `stream` and `download` (`Roles::read`, `Backends`). A scheme missing from the table keeps every
  role it offers, a role it does not offer is ignored with a warning, and a word that is neither
  role refuses the key (`Config::roles_of`; `Editing::store_roles` through `store_in_table`,
  written by the pane's `Setting::Roles`; `providers.md`).
- `formats-learnt-for` (empty unless set): a table of a renderer's or receiver's node name
  (`upnp:` and the UDN, `cast:` and its id) to an array of the trials it played (`Trial::spelling`:
  `flac-192000`, `flac-176400`, `flac-384000`, `flac-352800`, `channels-6`, `channels-8`,
  `channels-6-96000`, `channels-8-96000`; an empty array is a device tried that played none). A spelling this build does not know, or an entry that is not an array, is passed
  over with a warning; a value that is not a table costs the key alone (`Config::formats_learnt_for`,
  handed to `Network::teach` and `Casting::teach` before the first look; `upnp.md`'s *A renderer
  tried*). **`sinks --learn SINK`** finds the device as `sinks` would (searching, or reaching
  `--renderer-at` and `--cast-at`), says what it is doing, prints each trial's verdict through the
  `sinks` area and writes the entry with `config::store_in_table` (`learnt_written`) under
  `reloading::delivering` of `Reloadable::Renderers`, so a window already running is told
  (`renderers_learnt_again`: it reads the file's `formats-learnt-for` into
  `Followed::Learnt`, and the pane teaches it at once, `follow_what_was_learnt_elsewhere`); a name no
  renderer or receiver answers to is `Error::NotANetworkDevice`, and a failure is
  `Error::RendererUnlearnt` or `Error::ReceiverUnlearnt` with the crate's error (`InUse` where a
  stream holds it). The settings pane's *What renderers play* group (Output)
  tries one with *Learn what it plays*, writes `Setting::FormatsLearntFor` (one entry; `None`
  removes it) and forgets one or all through `Renderers::teach`.
- `speaker-angle`: whole degrees 5 to 90 (`resonate_core::SpeakerAngle`, 30 unless set; held by
  `At::within`, a value outside it costs the key alone): how far to either side of the front the
  speakers stand when `convolution` names a SOFA set (`eq.md`); the start reads the set at it
  (`impulse_at`) and the Room correction group writes it as `Setting::SpeakerAngle`.
- `speaker-elevation`: whole degrees -30 to 60 (`resonate_core::SpeakerElevation`, 0 unless set; a
  value outside it costs the key alone): how far above the ears the speakers stand for the same
  set; read, written and worn with `speaker-angle` as `Config::speakers` and
  `Setting::SpeakerElevation`.
- `head-yaw`: whole degrees -90 to 90 (`resonate_core::HeadYaw`, 0 unless set, positive to the left;
  a value outside it costs the key alone): how far the listener's head is turned from the front for
  the same set, the third of `Config::speakers` and `Setting::HeadYaw`.
- `music-folder`: the one ordinary folder new songs are copied into (drops: `ui.md`, `library.md`;
  a provider's delivery with no vault open: `providers.md`), filed by `organise-as` when
  `file-dropped` is on; never the vault. Choosing stores the canonical path, refuses a non-folder or
  a path inside the vault (`unusable_as_the_music_folder`), adds it to the roots unless one already
  reaches it. The pane chooses it from the *Music folders* box, where it is the root whose circle is
  filled (`ui.md`).
- `torbox-key`: a TorBox account's API key (empty by default). Kept for a
  download feature to hand to `resonate-torbox` (`providers.md`'s *The TorBox download client*); nothing
  reads it yet beyond the settings pane, so no request is made with it. `Config`'s `Debug` withholds
  it.
- `hifi-secret`: the key the Resonate server (`resonate_core::RESONATE_WEB_ADDRESS`) lists. It
  registers the `resonate` provider on its own, beside `hifi-api` and whatever `hifi-api` and
  `hosted-services` say; it is never sent to a server `hifi-api` names (`providers.md`).
- **`sync` (on) and the nine `sync-*` keys** (`sync.md`): `sync-nearby-only` (off by default) uses no server at all (`Server::Nowhere`): devices sync only on the same network,
  and sync then runs with `online` off too; off, `sync-server` or the hosted one is dialled.
  `sync-server` blank = the hosted `wss://resonate.tecnio.dev/`; `sync-server-certificate` a PEM trusted
  beside the roots; `sync-stun` a STUN server that tells the device its public address for
  punching, blank (none) by default, needed to reach other devices through a `ws://`/`wss://`
  `sync-server`; `sync-key` the pairing code, minted and written back on the first start that
  syncs, withheld by `Debug`, joined by `resonate sync --join` or the pane, cleared by `--leave` or
  the pane's *Regenerate pairing code* (two presses; the sync watcher mints a new one at once);
  `resonate sync --forget <device>` takes a device that is away off every list
  (`Error::SyncDeviceOnline` for one online); `sync-device` the name other devices see (default
  `<hostname> (Linux)`, the host being `rustix::system::uname`'s node name on Unix (a Mac's less
  the `.local` Bonjour gives it, `named_without_its_domain`) and `COMPUTERNAME` on Windows, else the
  system's name alone: `Linux`, `Windows`, `macOS`); `sync-songs` an array of
  `favourites`, `playlists`, `everything` (empty = only on request). `sync-control` what another
  device may do to this one's zones (`everything`, `transport`, `nothing`; `RemoteTrust`, `sync.md`'s
  *One device drives another's zones*), chosen in the Sync category's *Your devices* page, its *Driven by your other devices* group, driven from elsewhere by `resonate sync --control <device>`. `sync-deletions-from-others` (on) lets a song another device deleted from every device go to the trash here (`Catalogued::takes_deletions`, part of the `Arrangement`, so a change restarts the service); off, the deletion is only remembered. The terminal and MCP offer no deletion from every device: it is the window's alone. Off whenever `online` is, unless
  `sync-nearby-only` (`Config::syncs`). The pane writes them and the running service follows the file
  (`sync.md`). **One process syncs a catalog**: `sync.lock` in the data folder is `try_lock`ed; a
  window holding it leaves `resonate play` and `resonate sync` unsynced (`Error::SyncBusy` for the
  latter, which says `Error::SyncOff` instead where sync is off), and `resonate play` tries again until it is let go (`sync.md`'s *A start that did not
  begin is tried again*).
- `youtube-music` (off), `youtube-music-cookies`, `yt-dlp`, `youtube-music-keep-order` (on): nothing is
  registered while the first is off (`providers.md`'s *A YouTube Music account*). The cookies are a
  browser as `yt-dlp` spells it (`firefox`, `firefox:/path/to/profile`, how a fork such as Zen is
  named), else the path of a Netscape cookies file, which holds a path separator, so a bare word
  is a browser for `yt-dlp` to refuse; `Cookies::read` decides, and `Config`'s `Debug` withholds the
  value. A sign-in through the window writes it as the path of its own jar. `yt-dlp` is a path, blank meaning `PATH`. The last feeds `PlaylistToKeep::ordered`.
- `hifi-api`, `monochrome`: optional custom TIDAL and Monochrome servers, asked while `online` is
  on. `hosted-services` (default true) lets blank/absent fall back to the hosted services
  (`tracks.monochrome.st`); with it off nothing hosted is registered (`providers.md`).
- **A rotated TIDAL refresh token that could not be written is told, not lost quietly.**
  `providers::Keeping::unkept` holds the last `TidalTokenNotKept` (the write failed) or
  `TidalTokenHasNoSettings` (no config directory and no `--config`); `resonate poll` ends with it
  as its error after the pass, `resonate mcp` logs it at error, and the window logs it and toasts it
  once when the pass ends (`Sourcing::unkept`, `providers::sourced`'s second half). The settings path
  is already the default config file, so no further location is tried. The same file is read again
  before each TIDAL sign-in where its mtime moved (`Renewed::heard_elsewhere`), so a rotation by another
  process is used, not overwritten (`providers.md`).
- `[output-setups."<node.name>"]`: an output's named setups and the one chosen (`eq.md`'s *Setups
  of one output*), read by `config/setups.rs` through the reader of each key a setup takes
  (`SETUP_KEYS`), written whole per device by `settings/setups.rs`; the Output category's *Setups of
  this device* group (`Group::Setups`, `views/settings/setups.rs`) creates, renames, removes and
  switches them, and the device row carries the chosen one's name as a badge. A file without the
  table plays as it did.
- `equaliser-measurer`: the measurer whose AutoEq correction is preferred where several measured a
  device (for every device without one of its own); `[equaliser-measurer-for]` maps a sink's
  `node.name` to the measurer preferred for it alone (a blank or non-text entry is passed over with a
  warning), read as `Config::equaliser_measurer_for(sink)`. `eq --find`/`--suggest` take `--measurer`
  over both and the equaliser pane's search and suggestion take the device in use's over the fixed
  ranking (`EqualiserModel::prefer(Measurers)`); the Equaliser category's *Headphone correction* page, its *Preferred measurers* group,
  chooses them with a `kit::pick` each, one for every device and one for the device in use (*Best ranked* /
  *As for the rest*, `resonate_eq::MEASURERS_BEST_FIRST`, and a held name outside them), written as
  `Setting::EqualiserMeasurer` and `Setting::EqualiserMeasurerFor` and worn at once on
  `ResonateApp::measurers` and the model (`RootView::prefer_a_measurer`, `prefer_a_measurer_for`), and
  the group's mark removes both keys.
- `spotify-client-id`: the client ID of an app the listener registered (empty by default; none set,
  nothing is offered or asked). `spotify-refresh-token`: written by `resonate spotify`, rewritten as
  Spotify rotates it (`online::KeptInTheSettings`, one for the process, which reads both keys again
  where the file's mtime moved, so a sign-in elsewhere is heard at the next read), cleared by
  `--forget`; `Config`'s `Debug` withholds it.
- `spotify-soloist` (off), `spotify-soloist-key`, `spotify-soloist-path` (empty: the copy
  fetched into `SoloistFolders::bin`), `spotify-quality` (`spotifys`, `normal`, `high`, `very-high` or
  `lossless`, `SpotifyQuality`; another spelling is a `ConfigValue` refusal), `spotify-normalise` (on)
  and `spotify-device` (empty: `Resonate (<hex>)` kept in the data folder): read by
  `each_spotify_setting_is_read_from_the_file_and_a_quality_it_does_not_name_is_refused`, held by
  `Config` and `resonate_ui::Online`, and `Config`'s `Debug` withholds the key. `Reachable::Spotify`
  is reached where `spotify-client-id` and `spotify-refresh-token` are set and `online` is on, a stream
  backend alone; `providers::Made` builds the `Spotify` with the bearer and the lookups' `Gate`
  (`Spotify::gated`: a metered connection holds its Web API reads as `Error::Metered`), and a `Connect`
  over one `Soloist` only where `spotify-soloist` is on, a key is given and the program is a file
  (`a_spotify_account_is_served_in_place_and_plays_away_only_where_soloist_is_set_up`); a
  headless command browses with no Soloist (`Accounts::browsing`), the window plays
  (`in_place_named_for_the_window`), turning Soloist off or the account away stops it
  (`Made::let_go_of_spotify`), and `stop_the_tools` ends it for good with every other tool. The `spotify`
  scheme is in neither `PLAYED_IN_PLACE` nor the bus's list: its songs never reach the engine
  (`a_spotify_song_never_reaches_the_engine_or_the_bus_whatever_is_registered`).
  The settings pane draws the six keys under the Spotify account's `Group::Spotify`
  (`spotify_playing`: the Soloist switch, key, own copy, device name, *Fetch Soloist*, the quality and
  *Even out loudness*; `ui.md`), and the `backends` table as `Group::Backends`, a *Stream* and a
  *Download* switch for each reachable service (`backends_group`, `Setting::Roles`); each group's
  *reset* puts its keys back (`forget_the_spotify_account` signs out, clears the client ID and
  `forget_soloist` clears the Soloist keys; `put_the_backends_back` clears the table).
- `lastfm-key`, `lastfm-secret`: an API account the listener registered (empty by default);
  `lastfm-session`: written by `resonate lastfm` or the Accounts category's *Last.fm* group,
  cleared by `--forget` or *Sign out of Last.fm*. All three are needed before anything is
  scrobbled; `Config`'s `Debug` and `Accounts`' print none of them.
- `shuffle-style` (`random`, `smart`, `albums`; `smart` unless set), `shuffle-spreads-artists`,
  `shuffle-spreads-albums`, `shuffle-fresh-first` (each on unless set): `Config::smart_shuffle`,
  the engine's `SmartShuffle` (`audio.md`); the window, `play` and every zone are handed the
  catalog's kin (`kinship::kin_from`), a command with no catalog none.
- `history-kept`: `forever` or whole days; every command opening the catalog first forgets listens
  and skipped time older than that.
- **`enrich-on-metered` (off) and `download-on-metered` (on)** are read through
  `metered.rs`, both meaning *allowed while metered*, so the two switches read the same way round:
  one process-wide `Metering` fed by `resonate_mpris::watch_the_meter` (started the
  first time a gate that could be shut is handed out, never for a command that asks nothing), two
  `Gate`s on it (`for_lookups` is shut while metered unless `enrich-on-metered`, handed to the one
  `online::client`; `for_downloads` is shut while metered unless `download-on-metered`, handed
  to every `open_library_with`). The settings pane's *Metered connections* group (Online) has a
  switch for each, written as `Setting::Switched` of `Switch::EnrichOnMetered` and `Switch::DownloadOnMetered`
  and applied live: `settings::File::apply` calls `metered::allow_lookups` and
  `metered::allow_downloads` (a forgotten key is the default again) on the same gates, which
  wake what waits on them.

  **A retired spelling is read and never written.** `download-on-metered` was
  `stall-downloads-on-metered`, the other way round; `config/reading.rs`'s `RETIRED` names it with the
  switch it became and how its value reads there (`reads_as`, here `Not::not`), so a file holding `stall-downloads-on-metered = true` reads
  as `download-on-metered = false`. The new key wins where a file holds both, whatever their order
  (`take_unless_said_anew`), a retired value that is not a boolean is passed over with a warning,
  and `Editing::store` and `Editing::clear` take every retired spelling of the key out of the file
  (`retire_the_spellings_of`), so the pane writes back the new key alone and forgetting it leaves
  nothing behind
  (`a_file_holding_the_stall_switch_reads_it_as_downloads_allowed_the_other_way_round`,
  `writing_or_forgetting_the_download_switch_takes_the_stall_spelling_out_of_the_file`). A key
  renamed later adds a row to `RETIRED`. The removed `contact` setting is passed
  over when read and removed on the next edit of the file, whatever value it held
  (`a_removed_contact_is_ignored_when_read_and_dropped_on_the_next_edit`). The group says while `PollProgress::is_waiting_on_the_meter` holds that
  downloads wait. Neither key has a flag. `online = false` outranks both, and a build
  without `online` has no lookups to gate (`providers.md`, `online.md`).
- **`musicbrainz-mirror` (off) keeps a copy of MusicBrainz on this device** (`musicbrainz.rs`,
  `musicbrainz.md`). On, the window opens the copy held and builds or refreshes it in the
  background (`keep_fresh`: none held, or one over 30 days old whose export `LATEST` no longer
  names). The Online category's *Reference lookups* group has the switch (`Setting::Switched(Switch::MusicbrainzMirror, _)`,
  applied live through `musicbrainz::follow` over the file read again after the write: `settings::File`
  holds the `Config` it last read and keeps it where the file will not read, never the defaults, as
  `musicbrainz::current` does: `a_file_that_will_not_read_again_leaves_the_last_read_standing_rather_than_the_defaults`), and under it what is held (the export, its size,
  the packet it follows the changes to and when it was applied, or that it does not follow them and
  why, and whether it is offered to the phones), the build's step and
  a row and bar for each step (`MirrorStep`; read through the `resonate_ui::Mirroring` seam, redrawn every second while building or updating),
  *Build it now*, *Stop building* while a build runs (`Mirroring::cancel`: that build alone, told as
  stopped and not begun again by itself for the same export, `musicbrainz.md`), *Update now* where
  the copy follows the changes (`Mirroring::update`) and, while an update runs (asked or hourly), its
  packets and step drawn the same way with *Stop updating* (`Mirroring::stop_updating`, that run
  alone), and *Remove the copy* wherever a copy is held (`musicbrainz.md`'s *Following the
  changes*). `resonate musicbrainz` is the terminal's way in:
  - bare, it prints what is held and how many answers are kept;
  - `--build [--from FOLDER]` builds in the foreground, a build in another process being
    `AlreadyBuilding`;
  - `--remove` takes the copy, its tables, its amendments and its downloads away;
  - `--replicate` applies MusicBrainz's changes published since, saying each packet as it is
    applied (`NoReplicationToken`,
    `MalformedReplicationToken`, `NoMusicbrainzCopy` before anything is asked);
  - `--search WORDS` lists recordings by score.

  `musicbrainz-replication-token` (empty unless set; `Config`'s `Debug` withholds it) is a
  MetaBrainz access token: with it the next build keeps the export's tables and the window follows
  the hourly changes (`musicbrainz.md`'s *Following the changes*). The settings pane's field sits
  under the switch (`Setting::MusicbrainzReplicationToken`), and giving it starts the follow.

  `offer-musicbrainz-copy` (on) offers the copy to the listener's phones over sync; off, it is
  withheld as `musicbrainz.md`'s *Withheld* says. Its switch sits under the mirror's in the same
  group (`Setting::Switched(Switch::OfferMusicbrainzCopy, _)`), shown while the mirror is on, since
  it is about the copy held there rather than about which devices sync; nothing is applied in
  `settings::File::apply`, since `ConsultedHere::export` reads the file as it stands on every ask
  (`musicbrainz::current`), so a change is followed from the next ask
  (`the_copy_of_musicbrainz_is_offered_unless_the_file_withholds_it`).

  A build without `online` is `NoMirror`.
- **`check-for-updates` (on) asks whether a newer release is out, at most once a day**
  (`updates.rs`, online alone): the window's `Updates` seam (`updates::checking`, present only
  where the build names a repository, `online.md`'s *The latest release*) answers through
  `KeptRelease::newer_lately` over `latest-release` in the data folder, the pacing `resonate-online`
  holds for the phones too (a day between asks, a failed ask keeping what was heard, only a version
  that `outdates_this_build`, `online.md`), asking in the background, and with the window's Online
  off nothing is asked. `update-dismissed` is the
  version the window's notice was dismissed for, written by the window; a later one is told again.
  `resonate update` asks now whatever the day, writes the same file (`KeptRelease::heard_now`) and prints this build's version
  beside the latest (its page where newer); `online = false` is `OnlineOff`, a build without `online`
  `NoUpdates`.
- **`wrapped-reminded` is written by the window alone**, as `update-dismissed` is: the year whose
  Resonate Wrapped it recalled in December (`ui.md`), an integer (`Valued::WrappedReminded`); a file
  from before it reads as never reminded
  (`the_year_wrapped_was_recalled_for_is_kept_beside_a_file_written_before_it`).
- **`welcomed` is written by the window alone, and an install from before it is never welcomed.**
  A boolean (`Valued::Welcomed`, `Setting::Welcomed`): false while the welcome tour (`ui.md`) waits
  to be shown at the next start, true once it was finished or skipped. `welcoming::at_launch` decides
  as the window is made, after a second launch has handed its files to a running window and before
  anything writes a setting: a key present is obeyed; with none, `install_at` reads the install, an
  older one (`Install::Older`) being a settings file holding any key (`settings_hold_anything`, a
  file of nothing but a reader's lines being fresh) or a catalog holding a folder or a song
  (`catalog_holds_anything`), either unreadable counting as older so a fault never welcomes someone
  who was already here. `decided` writes `welcomed = true` for an older install and shows nothing,
  and `welcomed = false` for a fresh one and shows the tour, so a theme chosen in the tour's first
  step and the window quit midway still shows it at the next start rather than reading the file as
  an older install's. The write goes through `config::store`, keeping the file's other lines. A
  terminal subcommand never reaches it (`a_fresh_install_is_welcomed_until_the_welcome_is_finished`,
  `a_settings_file_written_before_the_welcome_is_upgraded_to_welcomed`,
  `a_catalog_holding_folders_counts_as_welcomed_though_no_settings_were_written`,
  `a_file_holding_nothing_but_words_for_a_reader_is_a_fresh_install`,
  `the_marker_once_written_outranks_what_the_install_holds`).
- `enrich-after-scan` off leaves the reference to `enrich`, the Library card's *Look up*. `study` off starts no study pool from a lookup. `fetch-lyrics` off asks LRCLIB
  only as a track plays. `identify-by-sound`: `online::fingerprinters` always puts `ByEar` behind
  the AcoustID printer; it answers only while the switch is on (an `Arc<AtomicBool>` shared with it,
  so live). `lyrics-language-from-locale` (off unless set): the sidecar reader chooses among
  language-named sheets by locale (`lyrics.md`); `online::lyrics_by_the_locale` is the same kind of
  shared flag, flipped by the pane's *Lyrics* group, so live.
- **A vault is made only where asked** (`made_where_asked`: default `$XDG_DATA_HOME/resonate/vault`,
  or a path `--vault` names on this command line) via `Vault::make`. The `vault` key's path opens
  with `Vault::open`, which refuses a missing root (`vault::Error::NotThere`) rather than making
  `audio/`, `covers/`, `staging/` under an empty mount point. Every other command opens through
  `vault_already_kept`, passing over a missing one: warning where the `vault` key named it, silence
  for the default place. **The pane names a vault only where none is open** (Settings → Vault,
  `naming_a_vault`): the folder picker's choice is canonicalised, refused when it is not a folder or
  sits inside a library root or the music folder (`unusable_as_the_vault`: a scan would catalog its
  objects as songs), stored as the `vault` key (`Setting::Vault`) and opened from the next start; an
  open vault is never swapped from the window (its rows are keyed to it).

**The pane writes through `resonate_ui::Settings`**, filled by `settings::File`. It edits with
`toml_edit`, not by reserialising a `Config`: a hand-written file keeps comments and key order; a
rewritten value is replaced in place, decor carried over (`replaced_in_place`). The `f32` volume is
written as the figure it is (`settings::as_typed`): 70 % is `volume = 0.7`. `File::apply` takes a
batch of `SettingChange`s through one `config::edit`, writing only if something moved; a setting the
file cannot say (a non-UTF-8 folder) is `SettingNotStored` while the rest land.

**A subcommand's write is delivered to the players already running.** `reloading::delivering` wraps
the write of `resonate eq`, `tidal`, `spotify`, `lastfm` and `sync`: it compares the settings file before and
after and, when it moved, lists the players on the bus (`Running::listed`) and calls `Reload` on each
with the group the command changed (`Reloadable`) and the file's path. A player that took it is
said to take it up; one that refused, or is too old to know `Reload`, is said to keep the settings it
started with and to hear the change only if it reads the file written once started again; with none
running, or no bus, nothing is said. `Desktop::reload` (`mpris.rs`) answers only for the file it
reads (`same_file`, so a `--config` elsewhere is a refusal, **by design**: a player on another
settings file lives in another world, its catalog and accounts included, and one file's equaliser,
account or sync key applied to it would mix two): `Equaliser` reads the file again and sends
`Command::SetEqualisation` from `equaliser::resolved` and, for a window, sends the window the bindings
read again (`resonate_ui::Followed::Bindings`); `Submission` and `Sync` are `Applied` where
the player has a catalog, since `submitting`'s token and the sync watcher (`sync.md`) follow the file
themselves; `Tidal` (named by `resonate tidal`) reads the account again and hands a window
`Followed::Tidal`, which the window writes into its own `Online` and TIDAL fields before asking
every unheld want again, and a windowless player refuses it (it registers no providers); `Spotify`
reads the account again and hands a window `Followed::Spotify`. The
window hears `Bus::followed` as it hears `raise`, `quit` and `desktop`: one thread blocks on the four
receivers (`bus_heard::Heard::on_a_thread_of_its_own`, `ui.md`) and the foreground acts on what it
passes on (`act_on_the_bus`).

Every writer (`config::store`, `clear`, `store_in_table`, `clear_in_table`, `edit`): follows a
symlinked `config.toml`, a dangling one too (`followed`: `canonicalize`, else `read_link` joined to the
link's folder, up to `LINKS_FOLLOWED_AT_MOST` hops, so a dotfile link to a file not yet made gets
that file made and stays a link: `a_link_to_a_file_not_yet_made_is_written_through_to_where_it_points`); locks the containing folder for the whole read-edit-write (a window and
`resonate eq` cannot overwrite each other; no lock file left; on Windows `config.toml.writing`,
`windows.md`); sweeps what a killed writer left
(`config.toml.<pid>-<n>.new`, older builds' `config.toml.lock`, nothing else); stages under this
process's own name; creates the staged file `0600` and narrows the standing file to its owner's bits
before writing (it holds secrets); `sync_all`s file and folder; renames over the target, the
stage, sync and rename being core's `file_facts::write_atomically` (below). **On Unix the data folder is `0700` and `shared.sqlite` and `sync.sqlite` (and their `-wal` and `-shm`) are `0600`** (`config::private_data_dir`, `private_store`: the folder narrowed whenever it is made or opened for the library, the sync lock or a store, a store made `0600` before SQLite opens it so its side files take that mode, and a standing one narrowed): they hold shared-playlist edit codes and the member's private key. A value
with a flag is spelled as the flag spells it (`ValueEnum`s from the grammar). `Setting::Theme`,
`Accent` and `Online` never reach the engine.

The desktop starts its Game Mode watcher at entry: Linux through MPRIS's session bus worker, Windows through the Win32 effective power mode watch. `core::gaming` holds background enrichment and studies while active and releases them automatically afterward; playback and foreground analysis continue. The phones use the study duty limit without this desktop gate.

**`last-settings-category` reads every spelling a build has written.** `config::settings_category`
takes the fourteen categories (`SETTINGS_CATEGORIES`: output, processing, equaliser, playback,
library, filters, online, recognition, accounts, sync, desktop, appearance, window, about) and the
spellings of categories since folded into others (`SETTINGS_CATEGORIES_SPELT_BEFORE`: enrichment,
scrobbling), and `remembered_settings_category` opens the one holding their settings now
(`resonate_ui::SettingsCategory::parse`: enrichment is Library, scrobbling Accounts; `ui.md`), so a
file an older build wrote opens where its settings went
(`every_settings_category_an_earlier_build_remembered_still_reads`,
`a_remembered_category_whose_settings_moved_opens_the_category_holding_them_now`). Accounts holds
every service credential and sign-in and both scrobbling services (Last.fm, ListenBrainz); Library's
*Rescan, refresh and retag* page the scan, lookup progress and tag controls.

### Explore settings

`explore`, on by default, shows the generated Explore playlists on Home, the Include
suggestions mode in local mixes, and queue suggestion mixing. Online settings writes the
switch. The provider registry uses the current Online and Hosted Services settings for all
Explore surfaces.

`suggestion-algorithm` (`resonate`, the default, `tidal` or `youtube-music`;
`resonate_core::SuggestionAlgorithm`) says whose algorithm picks what Explore offers
(`library.md`'s *Whose algorithm picks*). Online settings draws the choice (`suggested-by`) beneath
the Explore switch while it is on and writes it (`Setting::SuggestionAlgorithm`,
`RootView::suggest_by`); any other spelling is refused as every enumerated key's is
(`the_suggestions_are_resonates_own_unless_the_file_names_another_and_an_unknown_one_is_refused`,
`the_service_whose_algorithm_picks_the_suggestions_is_chosen_beside_explore_and_put_back`).
