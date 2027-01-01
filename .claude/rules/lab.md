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

A scene is a named, fixed state every front end opens with no disk read and no network: made-up songs
with covers, queue, lyrics, playlists, history, a second zone, bookmarks, a loop, a speed, a failure,
the online state, a party. Desktop reads it directly, the phones through `resonate-mobile`, Android's
JVM tests as checked-in JSON, so all three show the same data.

## The crate

- **`resonate-lab` is scenes and nothing drawn.** It reaches only core, `resonate-audio`,
  `resonate-codec` and `resonate-words` (never gpui, engine, library or network); the layering job holds it
  (`refuse`, `only`, `reached_only_by`, and `refuse_shipped` for the binary, `resonate-ui` and
  `resonate-mobile`). It is a dev-dependency, or behind the `lab` feature.
- **`SceneName::ALL` is the one list** (`empty`, `huge-library`, `long-titles`, `hebrew-rtl`,
  `playing-with-lyrics`, `offline`, `errors`, `party-guest`). Scenes are deterministic from fixed seeds, and `LAB_DAY` and
  `LAB_MOMENT` are their fixed time.
- **A `Scene` is plain data holding everything itself**, so every front end shows the same shelf,
  history and marks.
- **The `errors` scene rests paused** on a song that vanishes after indexing (`Body::Vanishes`,
  `Files::vanish`). Playing, it would raise two failures and an export would catch whichever came first.
- **Songs are synthesised on read, never stored** (a WAVE with an ID3v2.4 tag holding lyrics and cover, the
  body never whole in memory), so front ends
  index them through real probe, tag and art paths and cannot drift from real songs.
- **`Unplugged` is the backend with no graph**: `listing` refuses opens, `sounding` opens a stream
  nothing pulls, so a scene plays and holds its moment.
- Scene names and lyrics are data, not catalog words.

## The desktop

- **`stage` (`staged.rs`) opens a scene as the app's global**: an in-memory catalog read by
  `Library::read_unwalked` under `lab_root` (a folder never made), the real engine over `Unplugged`, no
  `Reference`. Playlists, listens and bookmarks go in through the library's own calls. Commands are settled
  (`Player::settle`) before the window opens, so state and any refusal are already published.
- **Suggestions are told the lab's day** (`Library::suggest_as_on`), so Home reads the same any day.
- **`app_over` builds the `ResonateApp`** for both the stage and `Driven`, so a new field is written once.
- One test per scene in `staged.rs` proves it loads and draws.

## The desktop lab

- **`ui-lab` opens the real window over a scene** (the `ui-lab` skill has usage). Everything hangs off
  the crate's `window` feature, so a `--workspace` build never unifies `lab` into the binary
  (`build.md`).
- **Switches call the window's own routes** (`on_stage.rs`), so a switch looks as the listener's choice
  would. `LabPage` can open an album, artist, playlist, `radio` or `station` (over `LabRadio`,
  `on_air.rs`).
- **Nothing follows the desktop**, so a picture is the same on every machine.
- The switchboard is a second window with English literals (it speaks to builders, not listeners).
- **The last view is kept** in `$XDG_STATE_HOME/resonate-ui-lab/last-shown` and read tolerantly: an
  unknown key or value falls back to as built, so a renamed theme never stops the lab.
- **`shoot` draws in a compositor of its own** (Linux): a private session bus naming no service and
  `kwin_wayland --virtual`, scratch `XDG_*`, the window maximised and `--fresh`, then `spectacle`. Children
  are ended by pid (TERM then KILL), never by name; the scratch is kept, and named, on failure. Two shots of a
  scene are byte for byte the same.
- **The window says when it has settled** (`settling.rs`: data read, player caught up, every image decoded,
  lyrics placed, no layout resizing, no motion, no lingering scrollbar, then `QUIET_FRAMES` after a full
  refresh), within `--settle-within` (30 s). Anything new that animates (`settling::tracked` wraps
  `with_animation`) or loads must report there or shots race; a timeout fails with `Error::SceneUnsettled`
  naming what never settled.
- **Motion never stops in the listening view**, so its shot reduces motion.

**References** (`references.rs`, `picture.rs`):

- `REFERENCES` are the screens a change is held to, in `crates/resonate-ui-lab/references/`, named
  `<scene>.<switch>-<value>`; every scene as built plus selected switches. `ui-lab check` compares pixel by
  pixel, keeping the fresh shot and a `.difference.png`, and fails on a stale file; `ui-lab record` takes new
  ones, committed with the change. Tests hold the folder to the list without a compositor.
- **Exact by default** (`CHANNEL_TOLERANCE`, `PIXELS_TOLERATED` are 0): with readiness signalled, shots
  matched exactly even on a saturated CPU, so nothing retries.
- Never compared in CI, which has no compositor. Another GPU passes tolerances or records its own. The
  suite runs `check` only under `RESONATE_UI_LAB_REFERENCE_TESTS`.

## The library

- **`Library::read_unwalked` reads songs held on no disk**: no walk, stat or watch, but each read and
  committed as a scan does, covers included.

## The phones

- **`MobilePlayer::staged` and `lab_scenes` exist on every target**, so the boundary matches in release.
  Without the `lab` feature `staged` refuses with `Error::NoLabScenes` and the list is empty.
- **A staged player is the real one**: in-memory catalog, songs indexed by `index_document` from
  `content://resonate.lab/<scene>/<key>` (probe, tags, art, lyrics), engine over `Unplugged`, online turned
  off. The party is answered by `Together::staged`.
- **iOS** opens a scene from the `-lab <scene>` launch argument (`ios.md`'s *Lab scenes*);
  **Android** from the `lab` intent extra (`android.md`'s *Lab scenes*). In both the listener's own
  background work stays off. Release builds refuse `--lab` and carry no scenes.
- **`lantern.rs` (tests only) is a made-up service over `RADIO`**: radio, search and stations answered with no
  network. A staged player in the app stays offline, so a lab scene opened there shows no radio; the previews read
  it from the JSON.

## Android's JSON

- **`android/app/src/test/resources/lab/<scene>.json` is written from what a staged player answers**, and
  the test fails when a file no longer matches, naming the first differing line. Rewrite with
  `RESONATE_LAB_EXPORT=write cargo nextest run -p resonate-mobile lab::` and commit with the scene.
- **A new screen's data is added to the exporter and `LabScene.read`** (`android/app/src/debug`), under
  the Kotlin bindings' field names.
- **The exporter adds nothing to a scene** but the favourites and wants some pages need, marked after the
  other pages are read.
- **Exports must not turn on the clock**: Home is weighed at `LAB_MOMENT` in UTC, documents are stamped
  added at one time, and Wrapped's added songs are stamped as of `LAB_MOMENT`.
- **Keys are sorted on writing** (`keyed_in_order`), since `serde_json` keeps insertion order.
- Data a scene cannot hold (online results, party host, handoff, sync and fetch progress) is faked in
  Android's debug source set (`OnlineSearchOnStage`, `PartyHostOnStage`, `ScanAndSyncOnStage`,
  `FetchingOnStage`).
- **`services` holds the radio, a ranked search and the two rankings** in `playing-with-lyrics`, `hebrew-rtl` and
  `long-titles` (`null` elsewhere); `radio.covers` is a station's uri to its PNG.
