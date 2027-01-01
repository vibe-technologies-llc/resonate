---
paths:
  - "crates/resonate/**"
  - "crates/resonate-cli/**"
  - "crates/resonate-ui/src/settings.rs"
  - "crates/resonate-ui/src/views/settings/**"
---

# The binary: arguments, signals, the terminal and the settings

## The grammar

- `main.rs` dispatches and opens catalog, vault and settings; each subcommand has its own module
  (`arguments.rs` for file arguments, `engine_settings.rs`, `resuming.rs` for the kept queue,
  `window.rs` behind `ui`, `passes::until_told` for passes).
- **The grammar is written once, read three times**: `resonate-cli`'s clap derive gives the binary, the
  man pages and completions. It reaches `clap` and `resonate-words` only, so `build.rs` can depend on it.
  `vocabulary.rs` maps its value enums to engine types through the binary's `Meaning` trait, since `From`
  between two foreign types is refused.
- **Help is said in the chosen language**: `run` reads the `language` key alone, leniently
  (`spoken_before_the_grammar`), before parsing, so a key that will not read is reported by the full load.
  `build.rs` writes man pages per language; completions and clap's own errors stay English. It builds the
  command on a large stack (`GRAMMAR_STACK_BYTES`), as the unoptimised derive overflows Windows's 1 MiB.
- Flags mirroring a key are `global`, so `--bit-perfect` with `--no-bit-perfect` is checked in `run`
  (`BitPerfectBothWays`; `conflicts_with` misses a global given before the subcommand). `abx`'s
  `--against-*` flags of another `--of` are refused there too.

### Behaviour per subcommand

- **`play` and `playlist <name>`** take `TransportArgs`; shuffle and repeat are sent before `Load`.
  `--volume`, `--speed`, `--pitch` are for the run only, never kept.
- **`abx`** is the terminal listening test (`eq.md`'s *The listening test*), reading keys one at a time on
  a terminal, lines when piped.
- **`tag`** prints its plan until `--apply`; `--undo` puts it back.
  - `--lyrics` writes fetched lyrics beside the file, leaving an existing sheet unless `--replace`;
    `--into-tags` writes them into the tags. A file with nothing to write is said, not a failure; a sheet
    that cannot be written ends `FilesFailed`.
  - `--tempo-and-key` writes what a study measured.
- **`scan` is incremental and follows no links unless told**; with `organise-new-songs` it then organises
  what it brought. `poll`'s deliveries are already filed.
- **`forget` reads each argument as the first of**: a root; a path or URI a want delivered (the want is due
  again); a folder whose gone rows are retired, even on an unmounted drive (the one place a scan keeps
  them).
- **`import` takes files or playlist links** (`followed.rs`), `--upkeep once` or `in-step`
  (`KeptInStepOnlyWithALink` for a file). A public Deezer profile link follows the profile. It wants
  what is found and not held, and fetches nothing: `resonate poll` does. **`playlists --refresh` carries
  on past a failure** and ends `FollowedUnread`.
- **`playlist NAME --lossy` / `--replace-lossy [--only N,…]`** are the window's *Find higher quality
  versions*. `--only` takes the listing's numbers; one past the last refuses the whole. Nothing is trashed
  unless a lossless copy is held; songs a held service has lossless are queued for the window's keep pass
  (the terminal's keeps ask YouTube Music alone).
- **`spotify`** signs in to the listener's own app (`online.md`). `NoSpotifyClient` comes before
  anything is asked; a refused refresh token is `SpotifySignInLapsed`; `--follow` and `--move` while
  signed out are `NotSignedInToSpotify`, which `playlists --refresh` reports and goes past. **`--forget` also lets go of the followed playlists' links**, or a refresh of a
  public one would mirror the public page.
- **`jellyfin`** uses Quick Connect, keeping token, user and device in one edit and clearing the password.
  `--forget` clears them. Refused before a code is asked: `OnlineOff`, `NoJellyfinServer`,
  `QuickConnectOff`; an interrupt is `JellyfinSignInCancelled`.
- **`lastfm`** signs in on Last.fm's page (no password read), opening a browser where it can, so it works
  over SSH. `OnlineOff` and `NoLastfmApplication` come first, refused keys are `LastfmRefused`, a lapsed
  approval `LastfmSignInEnded`. `--forget` works in every build and also lets go of Last.fm's mark in the catalog.
- **`ytmusic`** `keep URL`, `check`, `sign-in` (the `resonate-signin` window), `sign-out`
  (`providers.md`). `keep` reads a song link (`watch`, `youtu.be`; a `watch` link naming a list too is
  the song) or a `playlist?list=` link. Refusals come before any `yt-dlp` or catalog work:
  `NotAYoutubeMusicLink`, `NoSignInProgram`, `OnlineOff`, `YoutubeMusicOff`, no music folder (`NoDeliveryFolder`). An interrupt during a keep is
  `KeepCancelled` and stops the tools; a held keep lock is `KeepWaitsItsTurn`, what was queued staying; a service that stops the pass is `KeepStopped`, and a gone
  video `NoSuchVideo`.
  `sign-out` clears the cookies key only where it names its own jar.
- **Sign-ins tell no running window** (`jellyfin`, `ytmusic sign-in`): it keeps the file it started with.
- **Catalog marks are named, not numbered** (`favourites`, `wants`, `missing --dismiss`): a favourite
  needs one row (`SeveralNamed` otherwise, `--by` narrows); wants and dismissals act on every row the name
  folds to, so they can be undone (`--remove`, `--bring-back`); no match is `NothingNamed`.
- **`new`** lists new releases and marks them told; `--look` runs the pass first; `--want` and `--dismiss`
  act on every release the title folds to.
- **`history --export FILE`** writes ListenBrainz JSON lines by hand (a headless build has no
  `serde_json`) into a stage renamed only when complete, so a failure leaves the old file byte for byte; a
  target that is no file (a pipe) is written as it stands. **`--import`** reads a service (`online`
  needed; `NoHistoryUser` without an account or `--user`). **`--import-file`** needs no account, checks every line before landing any (`ListenLine` names
  the bad one) and reads a page at a time. It is a separate flag so a file named `listenbrainz` is never
  taken for the service.
- **`wrapped`** prints a finished year as kept the first time, so every front end agrees; nothing ever
  played is `NothingHeardYet` (exit 1), an empty named year exits 0.
- **`shared`** (`shared-playlists.md`) **waits up to 20 s and fails (`SharedNotSettled`) rather than print
  a link or success the server has not taken.** A window holding `shared.lock` makes it `SharedBusy`.
  `--remove-person` refuses a name two people share and gives their ids. `--name` writes `shared-name` and
  renames every joined list.
- **A `resonate://shared/` or `resonate://party/` argument or `OpenUri` is an invitation, not a song**,
  though `resonate` is also a played-in-place scheme. A launch's links are judged only after the sync
  server in use is set, so a link naming the device's own server joins. The desktop entry claims
  `x-scheme-handler/resonate`.
- **`party`** runs until interrupted or the room ends, with no keys or bus (`party.md`); `online = false`
  is `SyncOff`. `party-time-server` (blank none) is what each seat measures its clock against.
- **Zones**: `queue` and `sleep` take `--zone` (1-based number or name; not with `--player`);
  `queue --move-to` hands playback over and queues nothing. `queue --show` and `--activate` work on every
  system, since a Windows player has no bus, only its pipe. `--activate` matches a playlist exactly
  before any case (`NoSuchPlaylist`), and a zone no player answers to is `NoSuchZone`. `play` is the
  first zone. Zones are made in
  `zoning.rs`; the first zone's device, volume, speed and sing-along are settings keys, the rest live in
  the catalog.
- **A launch handed to an open window** sends its engine flags over `Tune`. **One giving `--config`,
  `--library` or `--vault` asks for no window** and opens its own: a running window's world cannot be
  swapped, and ignoring the flags would play from a catalog the listener did not name.
- **`playlist NAME --refresh`, `--upkeep` and `--forget-link`** act on one followed playlist; none of
  the mode flags combine with each other or the transport's.
- **`sinks --learn SINK`** tries what a renderer plays (`upnp.md`), writes `formats-learnt-for`;
  `NotANetworkDevice`, `RendererUnlearnt`, `ReceiverUnlearnt` (`InUse` where a stream holds it).
- **Tables are plain text**; lengths read through one clock rounded to the millisecond, `sync` and the
  readout use core's `elapsed`, and a long raw tag is cut (`WIDEST_TAG_VALUE`).
- **`recompress` and `storage`** (`library.md`'s *Re-compressing a FLAC* and *Files by size*): a listing
  until `--apply`; `--to` is separate from the `recompress-to` key, which is the window's.
- **`served`** browses one service (`--service`, default the first account set, never network media
  servers; `--artist`, `--album`, `--mix`, `--search`, `--favour`, `--unfavour`); `subsonic` is its
  Subsonic case. Failures are distinct: `OnlineOff` (`online = false`), `NoServedService`,
  `ServiceNotServed`, `NoSubsonicServer`, `NotOffered` (no favourites), `NoServed` (no `online` build).

## Reading a file argument

One URI reader (`core::MediaLocation::{from_uri, to_uri}`) for bus and command line; `file:/path` counts.
Every file argument goes through it.

- **A path is the file it names from here** (canonical, else absolute; a missing file is still queued and
  named): nothing downstream reads a relative one.
- **Local paths escape as bytes** (Latin-1 names survive); `%00` refuses. Another scheme counts only where
  this build holds that source (`01:intro.flac` is a file).
- **A served-service URI** (`subsonic:`, `jellyfin:`, `tidal:`, `dlna:`, `ytmusic:`, …) is the service's
  only where the settings set it (`providers.md`), and an album or artist URI becomes its songs. A
  `ytmusic:` song queues and plays in place where the provider's roles include streaming, and queues as
  nothing where it is download-only.
- **A cut row is named with `#frames=START-END`** (`#` in a path is escaped). An unreadable span never
  falls back to the whole file: an error for `analyse`, no row for the queue. A `.cue` becomes its rows,
  `FILE` lines found as a scan finds them.
- **A folder or playlist argument is what it holds**: audio in name order (dot-names passed over), `.cue`
  rows instead of the files they cut, at most `FOLDERS_DEEP` down, each folder once by canonical path;
  playlists inside a folder are not followed.
- **`playlist --add` refuses what could not play before storing anything** (folders, non-audio, bad
  sheets). `--export` refuses an unknown extension, leaving the file.
- `dedupe --apply` exits 1 when the trash refused a copy; `organise --undo --apply` exits 1 for each move
  it refused, and a cancelled one is `Cancelled`, never "nothing kept".

## What this build advertises

**Desktop entry, bus and metainfo advertise exactly what decodes**: `MIME_TYPES` in `mpris.rs`, held by
`the_desktop_entry_and_the_bus_advertise_the_same_media_types` and
`the_metainfo_provides_the_media_types_the_bus_offers_and_no_others`. `AUDIO_EXTENSIONS` adds `.rf64`
and `.w64`, which have no MIME type.

## Signals and the terminal

Unix; Windows's interrupts and keys are in `windows.md`.

- **Quit stops each zone's engine**, so no background holder keeps a stream sounding past exit.
- `SIGINT`, `SIGTERM`, `SIGHUP`, `SIGQUIT` (`ASKING_TO_LEAVE`; Ctrl-\ arrives with the terminal raw)
  all leave.
- **One signal silences the graph even if the front end never answers**: ask to quit, `Stop` after
  `SILENCED_AFTER`, leave after `DRAINS_WITHIN`.
- **A headless pass stops at a file boundary on the first signal** (`cancelling_on`; the file in hand
  finishes and the catalog follows); a second leaves with 128 + signal. Cancelled is
  `Error::Cancelled`, failed files `FilesFailed`, both exit 1 after the summary. Writes `tag` passes over
  by design are not failures. A new pass is a `PassHandle` alias plus a `PassKind` variant.
- **`play` exits 1 with nothing to play** (`NoFileNamed`, `NothingPlayableNamed`) and where every track
  failed (`NothingPlayed`); ending early by signal or `q` is no failure.
- **Output only through `said!`, `said_on!`, `told!`** (print lints denied). Control characters and bidi
  overrides become spaces so titles cannot steer the terminal.
- **A broken pipe stops writing without exiting** (`tag --apply` finishes its files); any other write
  error ends in `WriteStandardOutput`, exit 1.
- **Anything drawn on one line is folded first** (`table::on_one_line`). An engine enum is said by
  catalog, never its `Debug`.
- **Terminal words come from the binary's catalog** (`language.md`); error `Display`, `caused by` lines
  and logs stay English.
- **Logs go to stderr** (stdout holds tables and `mcp`'s protocol). `RESONATE_LOG` filters; an unreadable
  one warns and falls back. **The HTTP client is held at `warn`** unless the filter names `ureq`, since
  it logs whole addresses with tokens in their queries; `Error::from_ureq` cuts queries.
- **`play` takes a key at a time** (`KeyAtATime`, `rustix` termios, keeping `ISIG`) and restores the
  terminal on drop, signal and panic: release aborts and `process::exit` runs no destructor, so exit goes
  through `signals::leave` and a panic hook restores. `tests/terminal.rs` checks it on a pseudo-terminal
  (`setsid`). Escape sequences are read whole.
- **In the background it reads nothing** and touches no mode, or `SIGTTOU`/`SIGTTIN` would stop the job.
- The readout redraws one line, cut short of the width; piped input gets no readout.
- **One length reader** (`lasting::lasting`): a bare number in the caller's unit (seconds for seeks,
  minutes for sleep), a clock, or units; a huge seek saturates.
- **`vault --verify`** ends `ObjectsUnverified`: an unreadable object is noted unvalidated, an unreachable
  one left as it was. `--apply` points rows back at their own files (a copy only the vault holds stays),
  drops bad covers and reframes old WAVE packing, and succeeds unless something went unreached.
  `--compact` swaps JPEG covers for smaller JXL transcodes, a preview until `--apply` (`vault.md`).

## Settings

`config.toml` in `$XDG_CONFIG_HOME/resonate` (`%APPDATA%`, or `~/Library/Application Support`), or
`--config` (which must exist). Precedence: flag, file, default. An unknown key warns.

- macOS keeps settings and data under Application Support and rebuildable things under
  `~/Library/Caches`; a set `XDG_*` wins there and over Windows's known folders.
- Modules: `config.rs` (`Config`), `places.rs` (folders, permissions), `reading.rs`, `writing.rs`
  (`config::edit`).
- **Every key is one line of the `keys!` table** (`config_key.rs` in core, so the window's `Setting::key`
  names the same key): it writes `ConfigKey`, the `Switch` enum and `Valued`. A new switch is that line
  plus what it does; `views/settings/switched.rs` reads it and puts it back
  (`every_switch_is_put_back_and_weighed_by_the_one_group_holding_it`).
- **`resonate-config.toml(5)` is hand-written** and held to the keys, their spellings, categories and
  switch defaults (`every_setting_the_file_reads_is_documented_in_its_man_page_and_nothing_else_is`). A
  changed default or wording is changed there by hand.
- **A value that will not read costs its key alone** (warned, default kept); a non-TOML file fails.
- **`Config`'s `Debug` prints no secret** (hand-written over an exhaustive destructuring;
  `no_key_holding_a_secret_is_printed_by_debug`). Every token, password, key, pairing code and cookie
  value is withheld.
- A path key reads blank as unset and `~` as home.
- A flag-valued setting is spelled as the flag spells it. `theme`, `accent` and `online` never reach the
  engine.

### Writing the file

- **The pane edits with `toml_edit`**, so hand-written comments and order survive; a batch is one edit,
  written only if something moved. A value the file cannot say is `SettingNotStored`, the rest land.
- Every writer follows symlinks (dangling too, so a dotfile link stays a link), locks the folder across
  read-edit-write (`config.toml.writing` on Windows), sweeps a dead writer's stage, creates the stage
  `0600` and narrows the standing file before writing (it holds secrets), syncs and renames atomically
  (`file_facts::write_atomically`).
- **On Unix the data folder is `0700` and `shared.sqlite` and `sync.sqlite` (with `-wal`, `-shm`) are
  `0600`**, made so before SQLite opens them: they hold shared-playlist edit codes and a private key.
- **A subcommand's write is delivered to running players** (`reloading::delivering`, `Reload`; `eq`,
  `tidal`, `spotify`, `lastfm`, `sync`, `sinks --learn`). **A player reading another settings file
  refuses by design**: applying one world's accounts, equaliser or sync key to another would mix them. A
  windowless player refuses `Tidal`.
- **A file re-read that will not parse keeps the last `Config` read, never the defaults.**
- **A retired spelling is read and never written** (`RETIRED` in `config/reading.rs`), so old files load
  and the next write removes it; a renamed key adds a row:
  - `stall-downloads-on-metered` reads as `download-on-metered` inverted; the new key wins if both.
  - `organise-as` reads as `organise-layout` with `[` `]` as letters (brackets now mark optional parts);
    an unreadable one is `RetiredValue`.
  - `contact` is ignored and dropped on the next edit.

### Keys whose rule is not obvious

**Window and listing**

- Keys that apply live ride `Stored` onto `ResonateApp`. Close is never a window button; an off tab
  leaves the sidebar and pane keys.
- `follow-desktop-scheme` and `-text-size` default on only where `theme` / `text-size` are unstored;
  choosing by hand turns them off (`ui.md`).
- `keys` (table): unknown action, bad chord or collision costs the table alone (`KeysRefused`), keys stay
  as built. A build without `ui` reads it as a table only.
- `remember-tab`, `remember-window-size`, `remember-settings-category` guard `last-tab`, `window-size`,
  `last-settings-category`; off removes only that value.
- **`last-settings-category` reads every spelling any build wrote** (`SETTINGS_CATEGORIES_SPELT_BEFORE`)
  and opens where those settings went.
- `scrollbars` still reads the old boolean.
- `music-extensions` (empty = none, absent = all) and `minimum-length-s` filter listings only: rows and
  files are kept, explicit playback unaffected.
- `listen-for` is bounded as the flag is (unbounded aborts the recording); `listen-from` is outranked by
  the flags.

**Other window keys** (`ui.md`): `theme`, `accent`, `text-size`, `reduced-motion`, `scroll-volume`,
`mouse-navigation`, `artists-drawn` (grid unless `list`), `other-devices-folded` (written by the
sidebar's heading; absent is open), `sidebar-width` (held to range) with `compact-sidebar`, and the
`spectrum-*` keys. `recompress-to` is the window's ceiling only.

**Playing and listing**

- `shuffle-style` (`smart` unless set) and `shuffle-spreads-artists`, `-albums`, `-fresh-first` (on):
  the window, `play` and every zone get the catalog's kin; a command with no catalog gets none.
- `organise-layout`, `organise-new-songs` and `file-dropped` govern filing (`library.md`).
- `listenbrainz` and Last.fm credentials live under the Accounts pane; all three `lastfm-*` are needed
  before anything is scrobbled.

**Sound**

- `speed`, `speed-pitch`, `sing-along` are the first zone's, written by the window only while it steers
  that zone; a party or DoP stream plays at 1x.
- `channels`, `balance`, `swap-channels`, `invert-polarity` are per setup (`SETUP_KEYS`);
  `[output-setups."<node>"]` holds a device's named setups (`eq.md`'s *Setups of one output*).
- `bluetooth-lead-ms` and `bluetooth-awake-s` are range-checked, so a slipped digit is refused rather
  than keeping headphones awake for days.
- `speaker-angle`, `speaker-elevation`, `head-yaw` are how a SOFA `convolution` is worn (`eq.md`).
- `equaliser-measurer` and `[equaliser-measurer-for]` prefer an AutoEq measurer; `eq --measurer`
  outranks both.

**Network renderers** (`upnp.md`, `cast.md`):

- A blank or wrong entry in an address or name list is warned and passed over; a value of the wrong type
  costs the key alone.
- `renderers` (off) searches the network; naming a `upnp:` or `cast:` sink searches anyway.
- `renderers-at` and `cast-at` give addresses for networks that drop multicast; reached with no search,
  with no pane row. `sinks --renderer-at`/`--cast-at` add one for a run.
- `flac-above-96k-for` vouches for renderers that state no rate (no flag: it would last one run).
- `formats-learnt-for` is what a device played when tried (`sinks --learn`, which tells a running
  window). Unknown spellings are passed over.
- `share-catalog-on-network` offers the catalog while the window is open. **`resonate offer [--name]`**
  serves it with no window whatever the key or `online` says, since no request leaves the LAN; failure is
  `CatalogNotOffered`. One UDN, so not both at once. A restart waits for the old server's `byebye`, which
  landing late would hide the new one.
- `offer-name`: folded and cut by `ServerName`; empty means *Resonate*. **The host's and listener's names
  are never read.**

**Services** (`providers.md`, `online.md`):

- `backends` turns roles (`stream`, `download`) on per scheme; a missing scheme keeps all, an unknown word
  refuses the key. `provider-order` (unnamed follow in built-in order) and `search-order` (unnamed are
  not asked) order them; the pane removes the key when it equals the built-in order.
- `hifi-secret` registers the `resonate` provider and is never sent to a `hifi-api` server.
- `hosted-services` (on) lets blank `hifi-api`/`monochrome` fall back to hosted ones; off registers
  nothing hosted.
- `youtube-music` (off) registers nothing; `youtube-music-cookies` is a browser as `yt-dlp` spells it or a
  cookies file path; `yt-dlp` blank means `PATH`.
- **A rotated TIDAL refresh token that could not be written is told** (`Keeping::unkept`: `poll` fails,
  MCP logs, the window toasts), and the file is re-read before a sign-in where it moved, so another
  process's rotation is used, not overwritten. Spotify's is kept and re-read likewise.
- `spotify-client-id` empty means Spotify is not offered. Last.fm needs key, secret and session.
- `torbox-key` is stored but nothing reads it yet.
- `explore` (on) gates Explore surfaces; `suggestion-algorithm` (`resonate`, `tidal`, `youtube-music`) is
  whose picks they show (`library.md`).

**Behaviour**

- `history-kept` trims old listens at every catalog open.
- **`enrich-on-metered` (off) and `download-on-metered` (on) both mean "allowed while metered".** One
  `Metering`, two `Gate`s, applied live; the meter is watched only once a gate that could shut is handed
  out. `online = false` outranks both.
- `enrich-after-scan` off leaves lookups to `enrich`; `study` off starts no studies from a lookup;
  `fetch-lyrics` off asks only as a track plays; `identify-by-sound` and
  `lyrics-language-from-locale` apply live.
- **`musicbrainz-mirror`** (off) keeps a local copy built and refreshed by the window
  (`musicbrainz.md`); `musicbrainz` is the terminal's way (`--build`, `--remove`, `--replicate`,
  `--search`; `AlreadyBuilding`, `NoMirror` without `online`). `musicbrainz-replication-token`, set,
  makes the next build follow hourly changes. `offer-musicbrainz-copy` (on) is read on every ask.
- **`check-for-updates`** (on): at most daily, only where the build names a repository, never with
  `online` off; `update` asks now (`OnlineOff`, `NoUpdates`). `update-dismissed` and `wrapped-reminded`
  are written by the window alone.
- **`welcomed` is written by the window alone, and an install from before it is never welcomed**: with
  no key, settings holding any key or a catalog holding a folder or song count as older, and an
  unreadable one too. A fresh install writes `false` first, so quitting mid-tour shows it again. No
  subcommand touches it.
- **A vault is made only where asked** (the default or `--vault`). The `vault` key's path is opened and
  refused if missing (`NotThere`), so no folders are created under an empty mount point; other commands
  pass over a missing one. The pane names a vault only where none is open, refusing one inside a library
  root or the music folder (a scan would catalog its objects); an open vault is never swapped.
- `music-folder` takes drops and deliveries; stored canonical, never inside the vault, added to the
  roots.

**Sync** (`sync.md`):

- `sync` (on) with `sync-*` keys, off while `online` is unless `sync-nearby-only` (no server at all).
- `sync-server` blank is the hosted one; `sync-server-certificate` is trusted beside the roots;
  `sync-stun` is blank by default and needed to reach devices through a `ws://` server.
- `sync-key` is the pairing code, minted on the first sync, withheld; `--leave` or the pane clears it.
- `sync-control` is what another device may do to this one's zones; `sync-deletions-from-others` (on)
  lets a deletion elsewhere trash here. Only the window deletes everywhere, never terminal or MCP.
- **One process syncs a catalog** (`sync.lock`): others get `SyncBusy` (or `SyncOff`), and `play` retries.

**Game Mode**: held enrichment and studies release when the game ends; playback and foreground analysis
continue (`mpris.md`).
