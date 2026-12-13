---
paths:
  - "crates/resonate-lab/**"
  - "crates/resonate-ui/src/staged.rs"
  - "crates/resonate-ui/src/driven.rs"
  - "crates/resonate-mobile/src/lab.rs"
  - "crates/resonate-mobile/src/scenes.rs"
  - "crates/resonate-library/src/scan.rs"
  - "android/app/src/test/resources/lab/**"
---

# The UI lab's scenes

A scene is a named, fixed state every front end opens without the real app's history: a catalog of
made-up songs with generated covers, a queue, lyrics, a failure, the online state and a listening
party, with no disk read and no network reached. The desktop reads one directly, the phones open it
through `resonate-mobile`, and Android's JVM tests read it as checked-in JSON, so all three show the
same data.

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
  paused) and an optional `party` (people, the song, the chat, the round trip). `Placed` is a song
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
  scene's row and moment, then played where the scene plays. `app_over` builds the `ResonateApp`
  both the stage and `Driven` use, so a field the app gains is written once.
- **`Driven::staged` opens a window over a scene**; one test per scene in `staged.rs` proves it
  loads and draws (`the_empty_scene_offers_to_add_songs` through
  `the_party_guest_scene_sits_at_the_party_with_everyone_in_it`).

## The library

- **`Library::read_unwalked` reads songs held on no disk**: the files named under a root, through
  the `Sources` given, with no walk, no stat and no watch. Each is read as a scan reads a file
  (`read_candidate`, then `commit`), and the covers a scan owes are read through the same sources
  (`OwedCovers::read_through`), so a scene's covers land in `albums.cover_art`. A real scan passes
  `Sources::local()`.

## The phones

- **`MobilePlayer::staged(scene, folder)` and `lab_scenes()` are exported on every target**: under
  `resonate-mobile`'s `lab` feature (and its tests) they open a scene and name each `LabScene` (its
  name, language tag and online state); without it `staged` refuses with `Error::NoLabScenes` and
  `lab_scenes` is empty, so the boundary is the same in a release and a debug build
  (`mobile.md`). A debug build that shows scenes builds the native library with `--features lab`.
- **A staged player is the real one**: `Launch` names an in-memory catalog and puts the scene's
  `Files` beside the granted documents under `content`, at `content://resonate.lab/<scene>/<key>`,
  each song indexed by `index_document` (the probe, tags, embedded art and lyrics), the engine over
  the lab's sounding backend, the queue resumed at its row and moment. Its online client never
  reaches (`configure_online` is turned off); the scene's online state is the `LabScene` the phone's own
  setting shows. The scene's party is `ListeningParty` from `Together::staged`, which
  `party_shown` answers first.
- **Android's JVM tests read the scenes as JSON**:
  `android/app/src/test/resources/lab/<scene>.json`, one a scene, written by
  `the_scenes_exported_for_the_android_previews_are_what_the_scenes_load_to` from what the staged
  player answers: the language and its direction, online, the song count, the first hundred
  `Track`s, the queue's tracks with its row, moment and state, the failure the phone was told, the
  lyric lines, the party, and every cover once (base64 PNG, `covers`) with `coverOf` naming a
  track's. Field names are the Kotlin bindings' (camelCase), an enum by its variant's name. The test
  fails when a file no longer matches its scene; `RESONATE_LAB_EXPORT=write cargo nextest run -p
  resonate-mobile lab::` writes them again, and the change is committed with the scene's.
