---
paths:
  - "crates/resonate-lab/**"
  - "crates/resonate-ui/src/staged.rs"
  - "crates/resonate-ui/src/driven.rs"
  - "crates/resonate-ui/src/on_stage.rs"
  - "crates/resonate-ui/src/on_air.rs"
  - "crates/resonate-ui/src/settling.rs"
  - "crates/resonate-ui-lab/**"
  - ".claude/skills/ui-lab/**"
  - "crates/resonate-mobile/src/lab.rs"
  - "crates/resonate-mobile/src/scenes.rs"
  - "crates/resonate-library/src/scan.rs"
  - "android/app/src/test/resources/lab/**"
  - "android/app/src/debug/java/org/resonate/android/lab/**"
  - "android/app/src/testDebug/**"
---

# The UI lab's scenes

A scene is a named, fixed state every front end opens without the real app's history: a catalog of
made-up songs with generated covers, a queue, lyrics, playlists, a listening history, a second
zone, bookmarks, a loop, a speed, a failure, the online state and a listening party, with no disk
read and no network reached. The desktop reads one directly, the phones open it through
`resonate-mobile`, and Android's JVM tests read it as checked-in JSON, so all three show the same
data.

## The crate

- **`resonate-lab` is the scenes and nothing a front end draws.** It reaches core, `resonate-audio`,
  `resonate-codec` and `resonate-words` alone (with `png`, `ahash`, `parking_lot`,
  `crossbeam-channel`), never gpui, the engine, PipeWire, the library or a network crate: the
  layering job holds it (`refuse`, `only`, `reached_only_by resonate-lab`), and `refuse_shipped`
  keeps it out of the binary, `resonate-ui` and `resonate-mobile` as shipped. It is a
  dev-dependency of `resonate-ui` and `resonate-mobile`, and an optional dependency of each behind
  its `lab` feature.
- **`SceneName` is the one list**: `empty`, `huge-library`, `long-titles`, `hebrew-rtl`,
  `playing-with-lyrics`, `offline`, `errors`, `party-guest`, each spelled by `as_str` and read back
  by `FromStr` (`Error::NoSuchScene`), `SceneName::ALL` in that order. `scene()` builds it,
  deterministic from fixed seeds (`scenes.rs`, a splitmix over the names in `names.rs`), so two
  builds are equal and a screenshot of one is a screenshot of the other.
- **A `Scene` is plain data**: its `language`, `online`, `albums` (each with a `Cover` seed, a
  `Sound` and its `songs`), an optional `queue` (rows of `SongId`, the row, the moment, playing or
  paused), an optional `party` (people, the song, the chat, the round trip), its `playlists` (a
  name and `SongId`s), its `listens` (a song and how long before the present it was heard), a
  `second_zone`'s name, the `bookmarks` of the song playing, a `looped` `Passage` of it and the
  `speed` it plays at. A scene holds them itself, so every front end that stages one shows the same
  shelf, history and marks
  (`what_a_scene_keeps_is_of_songs_it_holds_and_of_moments_in_the_one_playing`). `huge-library`,
  `long-titles` and `hebrew-rtl` hold a playlist and listens; `long-titles`, `hebrew-rtl` and
  `playing-with-lyrics` a second zone and bookmarks, the last two a loop and the last a speed of
  1.25. `LAB_DAY` and `LAB_MOMENT` are the lab's fixed day and the moment on it. `Placed` is a song
  with its album: `file()` (`Artist/Album/Title.wav`, so a front end that names a song by its file
  stem says its title) and `key()` (`album/song.wav`, the phones' document key). A song's `Body`
  is `Sound` or `Vanishes`, the `errors` scene's song that reads while the catalog is built and is
  gone when played. That scene rests paused on it, so the one failure told is the queue's refused
  resumption ("That song couldn't be opened"): a playing queue would be told twice, the refused
  resumption and then the failed play, and a phone's snapshot takes whichever it is polled at, so
  the export would race.
- **The songs are synthesised, never stored.** `Scene::files` answers a `Files`, a
  `MediaProvider` under the source and locations the caller names, each song a WAVE built on the
  read: its header with an ID3v2.4 tag in an `id3 ` chunk (title, artists, album, number, year,
  genre, the lyrics as `USLT`, the cover as `APIC`) and a quiet triangle repeated to its length,
  never the whole body in memory. So a front end indexes a scene through its real paths (the
  codec's probe, the library's tags, embedded lyrics and art) and the scene cannot drift from what
  a real song looks like. `Files::vanish` takes the `Vanishes` songs away; a front end calls it once
  its catalog is built.
- **`Unplugged` is the engine's backend without a graph**, the one `driven.rs` used and the stage
  shares: `Unplugged::listing` lists its sinks and refuses every open, `Unplugged::sounding` opens
  a stream nothing pulls, so a scene plays and holds its moment. `speakers` is the lab's sink.
- **A scene's names and lyrics are data, not words**: they are what a listener's own songs would
  say, so they come from no catalog. The words a front end draws around them still do.

## The desktop

- **`stage` (`staged.rs`, under `test` or the `lab` feature) opens a scene as the app's global**:
  an in-memory catalog read from the scene's songs by `Library::read_unwalked` under
  `lab_root` (a folder never made), the engine over the sounding backend, `Lyricists::local()`, the
  scene's language spoken and chosen, `Online.enabled` from the scene with no `Reference` behind
  it, and a `Together` that sits at the scene's party (`Seated`). The queue is resumed at the
  scene's row and moment, then played where the scene plays, each command settled through
  `Player::settle` before the window opens so the engine's state, queue, digest and any refusal are
  already published. The scene's playlists, listens and bookmarks are written into that catalog
  through the library's own calls (`kept_in`), a listen brought in as one heard elsewhere and
  timed back from the present. *Made for you* turns with the calendar's day, so the catalog is told to
  suggest as on the lab's (`Library::suggest_as_on`, `the_labs_day`) and a reference shot of Home
  reads the same on any day
  (`a_staged_catalog_suggests_as_on_the_labs_day_whatever_the_calendar_says`); a second zone is added to the zones and named, and the speed and
  loop are sent once the queue is resumed. `app_over` builds the `ResonateApp` both the stage and
  `Driven` use, so a field the app gains is written once.
- **`Driven::staged` opens a window over a scene**; one test per scene in `staged.rs` proves it
  loads and draws (`the_empty_scene_offers_to_add_songs` through
  `the_party_guest_scene_sits_at_the_party_with_everyone_in_it`), with
  `a_scene_holds_its_playlists_and_what_it_heard_of_late` and
  `a_scene_holds_its_second_zone_its_places_its_loop_and_its_speed` for what a scene keeps. At the
  size a shot fills the bar shows the speed beside its control, with play on the window's centre
  line (`the_bar_centres_play_and_keeps_the_speed_at_the_size_of_a_shot`).

## The desktop lab

- **`ui-lab` (`crates/resonate-ui-lab`) opens the real window over a scene and nothing else**: it
  reaches a state faster, not a build, since it links `resonate-ui` as the binary does. Its one
  binary needs the crate's `window` feature (`required-features`), and every dependency hangs off
  that feature, so a `--workspace` build, test or lint sees a package with no target and no edge
  and `resonate-ui`'s `lab` is never unified into the binary (`build.md` has the placement and its
  cost). `cargo ui-lab` is the alias that builds and runs it; the `ui-lab` skill says how to use
  it.
- **`resonate-ui` lends it what `run` does, under `lab`** (`on_stage.rs`): `lab_application` (the
  platform with the icons), `carry_the_fonts` (the bundled faces and the ladder `run` settles
  too), `open_on_stage` (the main window's options, `main_window`, as `run` opens them, windowed
  or maximised by `Placing`), and one call a switch, each the call the window's own route
  makes: `wear` (the theme's write and a refresh, as the settings pane's), `speak_in`
  (`RootView::speak`), `settle_in` (`RootView::settle_the_region`) and `show_in` (`choose_pane`,
  as a press on the sidebar). The lab writes none of its own, so a switch looks as the
  listener's own choice would.
- **`Switches` are what the lab varies**: a `Pane`, a `LabPage` (`listing`, or the first `album`,
  `artist` or `playlist` of the scene opened by `open_in`, or `radio` and `station`, the Radio page and
  its first station over `LabRadio` (`on_air.rs`), a made-up service holding `resonate-lab`'s `RADIO`
  and a station's songs from the scene's own; a step to another pane goes back to
  `listing`, `a_step_to_another_pane_leaves_the_page_opened_in_the_last`), a `Theme`, a `LabView` (`window`, or `listening`, the listening view opened by
  `view_in`; a step to another pane or page goes back to `window`), an accent (`None`, the palette's
  own, spelled `own`), a `TextSize`, a language (`None`, the scene's, spelled `scene`) and a
  `RegionTag`; `Switches::AS_BUILT` is the Tracks pane's listing, `Appearance::DEFAULT` and en-US. Its
  `Appearance` follows the desktop in nothing, so a picture is the same on every machine
  (`the_lab_never_follows_the_desktop_so_a_shot_is_the_same_on_every_machine`). Each switch is
  spelled as the settings file spells the value (`Switch::spellings`, which `ui-lab list` prints),
  stepped round its list by the switchboard, set from a flag of the same name.
- **The switchboard is a second window** (`Switchboard`, titled and app-id'd apart from the
  window), a `‹` and `›` a switch; closing either window ends the lab. **Its words are English
  literals, as `xtask`'s are**: it speaks to whoever builds the window, never to a listener, so the
  crate holds no catalog and no prose test.
- **What was last shown is kept, so a rebuild reopens it**: every launch and every step writes the
  scene and each switch as `key = value` lines to `$XDG_STATE_HOME/resonate-ui-lab/last-shown`
  (`kept_at`, under `~/.local/state` without the variable; `Opened`). A bare `ui-lab` reopens it, a
  flag overrides the switch it names and `--fresh` starts from `AS_BUILT`. The file is read
  tolerantly rather than migrated: a key it does not know is passed over and a value no longer
  spelled falls back to its switch as built, logged
  (`a_switch_missing_or_misspelled_is_read_as_built_and_the_rest_are_kept`), so a renamed theme or
  pane never stops the lab from opening; a file naming no scene reopens nothing.
- **`shoot` draws a scene in a compositor of its own** (`shoot.rs`, Linux only): the binary runs
  itself again under `dbus-run-session` with a bus config naming no service (`hosted_in` names the
  scratch folder to the second run), hosts `kwin_wayland --virtual` on a socket of its own at
  `ScreenSize`, opens the scene `Placing::Maximised` with `--fresh` and scratch `XDG_*` folders,
  waits for the window to tell it has settled (`told_ready` through `wait_until_settled`, under
  `--settle-within`, 30 s by default), and has `spectacle` write the screen. Readiness is computed
  by `settling.rs` (zero-cost no-ops outside `test` and `lab`): catalog and service pages read, the player
  caught up with the engine's events and state, every drawn cover and image decoded (`Drawer` idle,
  no model decode in flight, no sleeve or tint being drawn, and no cache miss in the last rendered frame, catching covers throttled
  by `DECODES_AT_ONCE`), lyrics loaded and placed where shown, no layout measurement resizing, no
  motion running (a shot of the listening view reduces motion, since its backdrop never stops; `with_animation` via `settling::tracked`, `Flip`, `Handover` in `NowPlaying`,
  its bar tint's `Glide`, a page's `Dissolve` and `ListeningView`, withdrawing toasts, lyrics glide/turns, continuous visualiser/backdrop), and no
  `AutoHidden` scrollbar lingering or fading, followed by a full uncached refresh and two quiet
  frames (`QUIET_FRAMES`) before the ready file is written atomically. If the ceiling expires first,
  the window reports `Settled::TimedOut` and `shoot` fails with `Error::SceneUnsettled` naming what
  never settled (`Unsettled::Catalog` through `Unsettled::Scrollbar`). The children are ended by pid
  (`Hosted`'s drop, TERM then KILL), never by name, and the scratch is removed on success and kept,
  named, on failure. Every leak the `drive-a-drag` skill names is closed the same way. Two shots of
  one scene are byte for byte the same, since a scene holds its moment over `Unplugged`
  (`a_window_is_unsettled_while_a_cover_decodes_and_ready_once_it_finishes`,
  `a_window_is_unsettled_while_motion_or_a_handover_runs_and_ready_after`,
  `a_window_is_unsettled_while_a_scrollbar_fades_and_ready_after`,
  `wait_until_settled_reports_timeout_when_a_drawer_job_never_finishes`).
- **The references are the screens a change is held to** (`references.rs`, `picture.rs`, Linux
  only): `REFERENCES` lists each `Reference`, a scene and the switches it turns, named
  `<scene>` as built and `<scene>.<switch>-<value>` per switch turned
  (`hebrew-rtl.pane-albums`), and kept as `crates/resonate-ui-lab/references/<name>.png`. Every
  scene is kept as built (`every_scene_is_kept_as_built`), with the lyrics pane, the albums grid
  right to left, the light theme at a larger text and the opened artist, playlist and album pages
  (one right to left, one light) beside them; about 2.5 MB in all, each
  re-encoded as 8-bit RGB at `png`'s highest compression. `ui-lab record [NAME…]` shoots each once
  and keeps it (every one, and any file no reference names removed, when none is named); `ui-lab
  check [NAME…]` shoots each once by running `shoot` as a child and compares pixel by pixel
  (`Picture::compared`): a pixel changed is one whose red, green or blue strays more than
  `--channel-tolerance` (`CHANNEL_TOLERANCE`, 0) from the reference, and a shot passes with at most
  `--pixels-tolerated` (`PIXELS_TOLERATED`, 0) changed. Exact on one shot is the default because it
  holds even under heavy load: with the window signalling its own readiness, every reference matched
  to the exact pixel on the first shot across idle and saturated-CPU runs (load 18 to 38 on 16
  cores), so neither `check` nor `record` retries. A failing check names each changed reference, how
  many pixels and their bounds, keeps the fresh shot and a marked copy (`<name>.difference.png`:
  unchanged pixels dimmed to grey, changed ones red) in a scratch folder under the temp folder, and
  ends failing (`Error::ScreensChanged`); a file in the folder no reference names fails it as stale.
  A change meant to show is accepted by `ui-lab record` and committed with it. A machine whose GPU
  draws anti-aliasing apart from the one that recorded passes the tolerances or records for itself;
  the references are never compared in CI, which has no compositor.
  `every_reference_listed_is_recorded_and_nothing_else_is` and
  `every_reference_recorded_is_a_picture_of_the_screen_a_shot_fills` hold the folder to the list
  without one, and the suite's `every_screen_a_reference_keeps_is_drawn_as_it_was_recorded` runs
  `ui-lab check` behind the opt-in `RESONATE_UI_LAB_REFERENCE_TESTS` (`build.md`).

## The library

- **`Library::read_unwalked` reads songs held on no disk**: the files named under a root, through
  the `Sources` given, with no walk, no stat and no watch. Each is read as a scan reads a file
  (`read_candidate`, then `commit`), and the covers a scan owes are read through the same sources
  (`OwedCovers::read_through`), so a scene's covers land in `album_covers`. A real scan passes
  `Sources::local()`.

## The phones

- **`MobilePlayer::staged(scene, folder)` and `lab_scenes()` are exported on every target**: under
  `resonate-mobile`'s `lab` feature (and its tests) they open a scene and name each `LabScene` (its
  name, language tag and online state); without it `staged` refuses with `Error::NoLabScenes` and
  `lab_scenes` is empty, so the boundary is the same in a release and a debug build
  (`mobile.md`). A debug build that shows scenes builds the native library with `--features lab`.
- **iOS opens a scene from a launch argument**: a debug app passed `-lab <scene>` opens its player
  through `staged` over a folder of its temporary directory, and its own background work (scans of the
  listener's folders, sync, accounts) stays off for the scene; `ios/build-native.py --lab` builds the
  library with the scenes and refuses a release (`ios.md`'s *Lab scenes*).
- **Android opens a scene from an intent extra**: a debug app launched with `--es lab <scene>`
  opens its player through `staged` over a fresh folder under `cacheDir`, switches scenes on a
  second `am start` with no reinstall, speaks the scene's language and direction in the UI, and
  keeps the listener's own background work off; Gradle passes `--lab` to `android/build-native.py`
  for debug alone, and release refuses `--lab` and carries none of the lab classes or scenes
  (`android.md`'s *Lab scenes*).
- **A staged player is the real one**: `Launch` names an in-memory catalog and puts the scene's
  `Files` beside the granted documents under `content`, at `content://resonate.lab/<scene>/<key>`,
  each song indexed by `index_document` (the probe, tags, embedded art and lyrics), the engine over
  the lab's sounding backend, the queue resumed at its row and moment. Its online client never
  reaches (`configure_online` is turned off); the scene's online state is the `LabScene` the phone's own
  setting shows. The scene's party is `ListeningParty` from `Together::staged`, which
  `party_shown` answers first. The second zone is added for another device, the playlists are made
  through `make_playlist`, the listens are written into the catalog timed back from the present,
  and the bookmarks, speed and loop are set on the song resumed
  (`a_phone_opening_a_scene_holds_what_the_scene_keeps_as_heard_of_late`). The export stages at
  `LAB_MOMENT` (`staged_at`), so its history does not move with the day.
- **Android's JVM tests read the scenes as JSON**:
  `android/app/src/test/resources/lab/<scene>.json`, one a scene, written by
  `the_scenes_exported_for_the_android_previews_are_what_the_scenes_load_to` from what the staged
  player answers: the language and its direction, online, the song and favourite counts, the first
  hundred `Track`s, the album count and first hundred `AlbumHit`s, the artist count and first
  hundred `ArtistHit`s, the `MusicPlaylist`s, Home's feed (`home`), a library search (`search`),
  the queue's tracks with its row, moment and state, the failure the phone was told, the lyric
  lines, the party, the staged player's `PlaybackPreferences`, the zones, the playback speed with
  its steps, the loop, the current song's bookmarks, the signal path, the equaliser's limits, band
  frequencies, presets, the one preset the pages are drawn holding and its response
  (`SHOWN_PRESET`, `DRAWN_POINTS`), the measurement offers, the speaker limits, the listening test's
  lengths and default resampling contest, what the settings pages read (`pages_of_settings`: the
  statistics totals, listening detail and library breakdown, every suggested list and the largest
  songs), the songs saved for later (which `wanted_saved_from` saves first, since a scene holds
  none), the words device control is offered in, and every cover once (base64 PNG, `covers`) with
  `coverOf` naming a track's. For `hebrew-rtl`, `long-titles` and
  `huge-library`, the scenes holding a playlist, `collection_pages` reads the first queued song's
  album and artist, with their songs and the artist's albums, and the playlist's header and rows.
  The exporter adds nothing to a staged scene: it reads once the loop, the speed and the signal
  path say what the scene holds. Field names are the Kotlin bindings' (camelCase), an enum
  by its variant's name. The test fails when a file no longer matches its scene, naming each stale
  file and its first differing line, committed beside loaded; `RESONATE_LAB_EXPORT=write cargo
  nextest run -p resonate-mobile lab::` writes them again, and the change is committed with the
  scene's.
- **The song pages read the same catalog as the other screens**: `song_pages` exports the
  first mix offered on Home with its saved-search rows and covers, the current song's inspector,
  the result of the identical-song comparison, and three favourites for `playing-with-lyrics`
  and `hebrew-rtl`. The exporter marks those favourites after reading the other pages, since
  the lab scenes hold none. `organise_exported` gives the scene's songs paths under a made-up
  document root and passes those tracks through the native layout planner, without filing any
  document. `wrapped_exported` reads the year in review from the same fixed listens as Home for
  `long-titles` and `hebrew-rtl`, as of `LAB_MOMENT`, the songs stamped as added then, since its
  count of songs added is the lab's year's whatever year the export runs in.
- **Home's feed is exported as a phone reads it, at a moment of the export's own**: the albums of
  the songs heard lately, the recently added albums, the mixes of Home's three shelves weighed at
  `LAB_MOMENT` in UTC (`suggested_lists_at`), the most played artists, the listening glance
  and its day (`LAB_DAY`). Every staged document is stamped as added at one time
  (`stamp_added_at`), since a mix ordered by `SortOrder::DateAdded` would otherwise turn on whether
  the indexing crossed a second. The scene's listens are what *Jump back in*, the most played
  artists and the glance are drawn from.
- **A search is one query a scene** (`search_query`; `empty` has none), answered by
  `search_library`, with the completions a phone offers for it and the UTF-16 ranges it lights.
  Android's Songs, Albums and Artists scope stages use the answers of `long-titles` and
  `hebrew-rtl`. The inline online results use fixed songs, an album and an artist for each query
  from the debug source set (`OnlineSearchOnStage`), so the rows draw without a provider.
- **Android draws the scenes on the JVM**: the debug build carries that folder as assets, so
  `LabScene.read` (`android/app/src/debug`) reads `lab/<scene>.json` alike in Android Studio's
  previews and in the Robolectric screenshot tests, into the plain state the reworked screens take
  (`android.md`'s *Previews and screenshots*). It reads the language, direction, online state,
  song and favourite counts, library, album count and albums, artist count and artists, playlists,
  collection pages, Home's feed, the search answer, queue, lyrics, zones, speed, loop, bookmarks,
  signal path, the equaliser, measurement offers, speaker limits, listening test, statistics,
  suggestions, largest songs, saved songs, song pages, Wrapped, device-control wording, covers, the failure
  and the party (whose requests, clock and handing over a guest scene never holds). For the
  single-voice timed lyric fixtures, the staged frame uses the queue's exported moment to find the
  current timed row and lights it when it holds words. The mini player uses that same queue for the
  current song, transport and progress.
  Android's debug stages supply an invitation and QR, a host handing over to a guest, and a
  song request built from the scene's songs (`PartyHostOnStage`). Home adds an uncovered
  release with a fixed date, the settings stage's reachable paired desktop and its handoff
  of four songs. `ScanAndSyncOnStage` makes a folder read and an indeterminate sync stand
  together, and `FetchingOnStage` sets three songs at 60%. These fixtures live in Android's
  debug source set and are drawn over `playing-with-lyrics` and `hebrew-rtl`.
- **An export's keys are written in order whatever order they were put in** (`keyed_in_order`,
  `an_export_is_written_with_its_keys_in_order_whatever_order_they_were_put_in`): `serde_json` keeps
  insertion order in every build (`preserve_order`, pinned in the root manifest, `build.md`), so the
  files are sorted on writing to be the same however a scene's `json!` was ordered.
