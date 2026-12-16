# Stream and Download Backends, and Spotify through Soloist Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Split stream backends from download backends, so each service offers either role or both and the listener turns each on or off. Make YouTube Music a stream backend. Add Spotify as a stream backend that plays through Spotify's official Soloist receiver, with the listener's choice of quality up to lossless, and with browsing, search, favourites, playlists, podcasts, discovery and lyrics.

**Architecture:** *Part A (Tasks 1–3)* names the two roles the seam already half-holds. A **stream backend** plays a service's songs in place: its `PlaysInPlace` either hands the engine bytes (`streamed`) or plays them away from the engine (`plays_away`). A **download backend** is its `Provider`, which fetches a song into the library (a want, or *Keep*). Browsing belongs to the service whichever role is on. Each `Reachable` says which roles it offers. A `[backends]` table in `config.toml` turns them off per service, and the binary registers each role only where it is on. YouTube Music gains `streamed`: yt-dlp names the best audio URL and the engine decodes the AAC/MP4 or Opus/WebM it serves. Its *Keep* stays as its download role. *Part B (Tasks 4–18)* is Spotify, a stream backend whose playback happens away from the engine. A new provider crate, `resonate-spotify` (`crates/providers/spotify`), does two jobs. It reads the catalog through the Web API, implementing `PlaysInPlace` with a new `plays_away` answer. It also fetches, runs and drives the Soloist binary over its loopback WebSocket. Soloist plays straight to an output: on Linux the PipeWire node of the sink the shown zone uses (`--pipewire-device`), elsewhere the system output. Resonate's decoder, DSP and equaliser never see Spotify audio. The binary hands the crate an access token through a new `Bearer` seam that `resonate-online`'s existing PKCE account fills. The window gains a *Spotify* entry in the zone switcher, its transport drawn from Soloist's mirror.

**Tech Stack:** Rust 2024, blocking threads (no tokio outside the sync stack), `ureq` through `resonate-fetch`, `tungstenite` 0.30.0 blocking client, `tar` + `flate2` (`rust_backend`) for the Unix archives, `zip` (Windows only) for the Windows one, GPUI, Fluent catalogs (en, fr).

**Spec:** None was written. This plan carries the request: *Spotify support with Spotify Soloist, audio quality selection (including lossless), lyrics, discovery, playlists, favourites, search, recommendations, albums, podcasts, and everything native Spotify and Soloist allows*. It also carries the listener's three answers:
1. **Soloist plays direct.** No capture through the engine.
2. **Desktop now, phones later.** Linux, Windows and macOS only.
3. **The binary is fetched from Spotify on request.** Resonate fetches the official archive into its data folder when the listener asks. A setting can point at the listener's own copy instead.
4. **Stream and download backends are roles chosen per service** (asked mid-planning, from a request to *decouple download backends and stream backends* and make *YTM and Spotify (Soloist) stream backends*). Each service registers either role or both, and the listener can turn each off. YouTube Music streams and still keeps. Spotify streams only.

### What the services allow (researched 2026-12-16), and what follows

**Soloist** is closed source, binary only, and must never be redistributed. Every build expires 90 days after its build date (exit code `10`).
- **Archives** are unversioned and fixed at `https://soloist-builds.spotifycdn.com/`: `soloist_release_x86_64.tar.gz`, `soloist_release_arm64.tar.gz`, `soloist_release_arm32.tar.gz`, `soloist_release_osx_arm64.tar.gz` (macOS 13+) and `soloist_release_windows_x86_64.zip`. The executable inside is `soloist` or `soloist.exe`. There is no checksum.
- **`--version`** prints a line like `soloist 1.3.7.296 build 1786989713 (20260817) (gb24005ef46) (linux/x86_64)`.
- **Flags:** `-n/--device-name` and `-k/--api-key` are required (a per-listener key from `developer.spotify.com/dashboard/soloist`, created by a Premium account). Optional: `-D/--data-dir`, `-C/--cache-dir`, `-z/--cache-size` (`0` or ≥ `100`), `-d/--pipewire-device`, `-i/--initial-volume`, `-w/--ws ADDR:PORT` (port `0` writes `ws.addr` and `ws.port` into the data dir), `-v/--verbose`. There is no config file.
- **Pairing:** the listener picks the device in any official Spotify app. Then `auth_state.logged_in` turns true. The data dir keeps the session.
- **WebSocket commands:** `{"type":"command","command":<name>, ...fields}`. The names are `get_auth_state`, `get_state`, `get_queue{limit}`, `play{uri?}` (track, album, playlist or episode, with no offset), `pause`, `skip_next`, `skip_prev`, `seek{position_ms}`, `set_volume{volume 0–100}`, `set_shuffle{enabled}`, `set_repeat_context{enabled}`, `set_repeat_track{enabled}`, `add_to_queue{uri}` (tracks only), `activate` and `deactivate`. There is no request id. `command_result{command}` means only "dispatched". `error{message}` goes to the sender alone.
- **WebSocket events:** `auth_state`, `playback_state{status idle|playing|paused|buffering, item, context, position{position_ms,timestamp_ms,speed}, volume, is_active, options{shuffle, repeat off|context|track}}`, `track_changed{item}`, `playback_changed{status}`, `position_sync{position}`, `queue_changed{previous[], upcoming[]}` (each entry `{uid, source, item}`, at most 10), `volume_changed`, `device_changed`, `context_changed` and `options_changed`.
- **Entity:** `uri` (may be empty), `entity_type` (`track|episode|artist|album|playlist|show|ad|unknown`), `decorations.identity.name`, `decorations.creators[].entity…name`, `decorations.parent.entity…name`, `decorations.playback.duration_ms` and `decorations.visual_identity.cover[]{url,size}`. Any decoration may be absent.
- **Quality and normalisation** are not in the API. They are the Spotify client's prefs, which Spotifast writes before starting Soloist. Each of `settings/prefs` and `settings/Users/*/prefs` under the data dir gets `audio.play_bitrate_enumeration=<n>` and `audio.play_bitrate_non_metered_enumeration=<n>`, with `n` ∈ {2 Normal, 3 High, 4 Very high, 5 Lossless}; both keys are removed for Spotify's default. `audio.normalize_v2=true|false` is always written. Lossless = 5 is confirmed; 2–4 are inferred from Spotifast's docs.
- **Not offered by Soloist:** a PCM stream, the delivered format, gapless, crossfade, autoplay, and removing or reordering the queue.

**Web API, Personal tier** (formerly Development Mode; the listener's own registered app, as `spotify-client-id` already is):
- **Offered:** `GET /search` (limit at most **10** per type); single and several `tracks|albums|artists|shows|episodes`; `/artists/{id}/albums`, `/albums/{id}/tracks` and `/shows/{id}/episodes`; `GET /me/tracks|albums|shows|episodes`; `PUT|DELETE /me/library` and `GET /me/library/contains` (by `uris`); `GET /me/following?type=artist`; `GET|POST /me/playlists`; `GET /playlists/{id}`; `GET|POST|PUT|DELETE /playlists/{id}/items`; every `/me/player*` route; `GET /me/top/{artists|tracks}` and `GET /me/player/recently-played`.
- **Gone:** `/recommendations`, related artists, audio features, `/browse/*` (new releases, categories, featured), `/artists/{id}/top-tracks`, the `PUT|DELETE` writes on `/me/tracks…` and `/me/following`, and the `/playlists/{id}/tracks` paths. Popularity is gone too.
- **What follows for this plan:**
  - *Discovery* and *recommendations* are built only from what is offered: your top songs over three spans, recently played, and new releases from the artists you follow. There is no "similar to" service. A later plan may add one.
  - *Lyrics* come from Resonate's own lyric providers (LRCLIB, Better Lyrics) by title, artist and length. Spotify's own lyrics live behind a private endpoint that no published API offers, and this plan does not touch it.

## Global Constraints

- **No comments**, in any language or file the comment test walks. Name values; type constraints.
- **Every word a listener reads comes from a catalog**, `words/en/<area>.ftl` and `words/fr/<area>.ftl`, through `resonate-words-build`. A message of two or more variables is a struct. Proper names (*Spotify*, *Soloist*) go in the crate's `PROPER` list. Each crate's prose test must stay green.
- **Errors:** `resonate_providers::{Error, Result}` in the provider crate. One typed variant per failure. `size_of::<Error>() <= 128` stays held. No `String` explanations: a refusal text from Soloist goes to `tracing`.
- **Manifests:** full versions, only the features used. Shared dependencies go in `[workspace.dependencies]`. `[lints] workspace = true`. `tungstenite = { version = "0.30.0", default-features = false, features = ["handshake"] }` (already in the lock). `tar` moves to the workspace at `0.4.46`. `zip` goes in under `cfg(windows)` only: pin the current release, default features off, only its pure-Rust deflate (flate2 `rust_backend`).
- **Network:** the User-Agent is `resonate`. `online = false` stops every request, including the Soloist fetch. A metered connection gates Web API reads as `Reference` reads are. A fetch of Soloist is a download (`download-on-metered`).
- **Soloist is never shipped or redistributed.** It is fetched only on the listener's press or command, only from `https://soloist-builds.spotifycdn.com/`, and only into Resonate's data folder.
- **Secrets:** the Soloist API key, the access token and the refresh token never reach `Debug`, `Display`, a log line or a test snapshot. The key does appear in Soloist's argv. Soloist takes it nowhere else, and the settings note says so.
- **Locks:** `parking_lot` locks, never `std::sync`'s.
- **Formatting:** `rust-formatter`, never `cargo fmt`.
- **Tests run through `cargo nextest run`.** `cargo xtask check` passes before each commit is pushed.
- **Commits:** Conventional Commits, lower case, scope where one fits (`feat(spotify): …`). No attribution lines.
- **Rules:** every backticked name a rules file gains must exist in the source when committed (`every_function_a_rule_names_is_written_somewhere_in_the_source`).

## Review Focus

1. **An account signed in before this plan.** Its refresh token carries the old three scopes. Browsing works. Saving, following, playlist edits and playback must each say *Sign in again to let Resonate …* (`Error::NotGranted`), never a bare 403. Pinned in Task 5 and Task 8.
2. **A Soloist build that expires.** This can happen at start (exit `10` in the first second) or mid-session. Resonate must show *expired* and offer *Fetch again*, and must never respawn it in a loop. Pinned in Task 11.
3. **Resonate killed hard.** Soloist must not play on forever, and the next start must not find its port and name taken. The pidfile sweep ends the old one before a new one starts. Pinned in Task 11.
4. **Spotify and a Resonate zone sounding at once** on the same output, or a WASAPI-exclusive zone holding the device that Soloist wants. Starting either pauses the other. An exclusive zone is paused and released before Spotify plays. Pinned in Task 16.
5. **A YouTube Music stream URL that lapses while it is held.** googlevideo URLs expire after hours, and a song may be paused overnight, seeked late, or queued long before it plays. A range answered 403 after the first must ask yt-dlp for a fresh URL once and carry on at the same offset. It must not end the song as a decode error. Pinned in Task 3.

Empty Soloist decorations (artist names, an ad's empty `uri`, `entity_type` `ad` or `unknown`) are pinned in Task 10 and Task 16 by their own tests.

---

## File Structure

Part A (roles, and YouTube Music streaming):

| File | Change |
|---|---|
| `crates/resonate-providers/src/roles.rs` (new), `src/lib.rs` | `Role`, `Roles` |
| `crates/resonate-library/src/services.rs` | `Reachable::offers() -> Roles` |
| `crates/resonate-core/src/config_key.rs`, `crates/resonate/src/config.rs`, `config/reading.rs`, `config/writing.rs` | the `[backends]` table |
| `crates/resonate/src/providers.rs`, `served.rs` | register each role only where it is on; `plays_songs` and `keeps_songs` follow the roles |
| `crates/resonate-ui/src/settings.rs`, `views/settings/backends.rs` (new), `words/{en,fr}/settings_backends.ftl` (new) | a *Stream* and a *Download* switch per service |
| `crates/providers/ytmusic/src/{tool.rs,in_place.rs,streamed.rs (new)}`, `tests/streamed.rs` (new) | yt-dlp names the URL; a `Seeking` stream that asks again when the URL lapses |

Part B, the new crate `crates/providers/spotify` (`resonate-spotify`). It reaches `resonate-core`, `resonate-providers`, `resonate-fetch` and `resonate-words` only.

| File | Responsibility |
|---|---|
| `src/lib.rs` | `SCHEME`, `Spotify`, re-exports, `mod words` |
| `src/uri.rs` | `SpotifyUri`, `Kind`, mapping to and from `Named` |
| `src/web/asker.rs` | `WebAsker`: bearer, pacing, `Retry-After`, a 401 asked again once, typed status mapping |
| `src/web/read.rs` | serde shapes of the Web API answers, read into the seam's `Song`, `Album`, `Artist`, `Mix` |
| `src/web/catalog.rs` | search, album, artist, show, playlist and track reads |
| `src/web/library.rs` | saved items, follows, `/me/library` writes, playlist edits |
| `src/web/discovery.rs` | top songs, recently played, new from followed |
| `src/in_place.rs` | `impl PlaysInPlace for Spotify` |
| `src/soloist/release.rs` | `Target`, the archive URL, fetch, unpack, `Build` and expiry |
| `src/soloist/prefs.rs` | `Quality` and the prefs files written |
| `src/soloist/socket.rs` | `Command`, `Event`, `Socket` (tungstenite) |
| `src/soloist/mirror.rs` | `Mirror`, `Item`, `Position` and how events fold in |
| `src/soloist/daemon.rs` | `Soloist`: spawn, supervise, the pidfile sweep, restart, `stop_soloist` |
| `src/connect.rs` | `Connect`: play a context from a song, enqueue, keys, find the device id |
| `words/{en,fr}/spotify.ftl` | the crate's words |
| `tests/suite.rs`, `tests/{web,catalog,library,discovery,release,prefs,socket,daemon,connect,withheld}.rs`, `tests/support/{api.rs,soloist.rs,fake_ws.rs}` | the suite: a loopback Web API, a fake `soloist` script (Unix), a fake WebSocket server |

Modified elsewhere:

| File | Change |
|---|---|
| `crates/resonate-providers/src/{sign_in.rs,error.rs,in_place.rs,lib.rs}` | `Bearer`, `Bearing`, `Granted`, `Unbearing`; new errors and ops; `plays_away`, `favour_named`, list edits |
| `crates/resonate-online/src/spotify_account.rs` | wider `SCOPES`, granted scopes recorded, `pub fn bearing` |
| `crates/resonate-core/src/config_key.rs` | six keys |
| `crates/resonate-library/src/services.rs` | `Reachable::Spotify` |
| `crates/resonate/src/{config.rs,config/reading.rs,settings.rs,online.rs,providers.rs,served.rs,spotify.rs,main.rs}` | wiring, the `Bearer` adapter, the CLI |
| `crates/resonate-cli/src/grammar.rs`, `words/*/grammar.ftl` | the `spotify` flags |
| `crates/resonate-ui/src/{settings.rs,served.rs,serving.rs,lyrics.rs}`, `views/{served.rs,transport.rs,zones.rs,lyrics.rs}`, `views/settings/spotify.rs`, new `src/connecting.rs` | the window |
| `Cargo.toml`, `.github/workflows/ci.yml` | member, workspace deps, the layering lines |
| `.claude/rules/{providers.md,binary.md,ui.md,dependencies.md}`, `CLAUDE.md`, `docs/{FEATURES,TESTING,BUGS}.md` | rules and open work |

---

## Part A: Stream and download backends

### Task 1: Roles in the seam, the settings file and the registry

**Files:**
- Create: `crates/resonate-providers/src/roles.rs`
- Modify: `crates/resonate-providers/src/lib.rs`; `crates/resonate-library/src/services.rs`; `crates/resonate-core/src/config_key.rs`; `crates/resonate/src/{config.rs,config/reading.rs,config/writing.rs,providers.rs,served.rs}`
- Test: `crates/resonate-providers` suite; the binary's `providers.rs`, `served.rs` and `config` tests

**Interfaces:**
- Produces:
  - `pub enum Role { Stream, Download }`.
  - `pub struct Roles { pub stream: bool, pub download: bool }`, with these methods:
    - `Roles::NONE`.
    - `fn and(self, other: Roles) -> Roles` (each field ANDed).
    - `fn any(self) -> bool`.
    - `fn word(role: Role) -> &'static str` (`stream`, `download`).
    - `fn read(words: &[&str]) -> Option<Roles>`. An unknown word is `None`.
  - `Reachable::offers(&self) -> Roles`. Each variant states what it offers, matching what it does today: download where `fetches_for_wants()`, stream where its `PlaysInPlace` plays songs. YouTube Music offers `{ stream: false, download: true }` until Task 3 turns its stream on.
  - `ConfigKey::Backends = "backends"`, a table: `[backends] <scheme> = ["stream", "download"]`. A scheme missing from the table keeps every role it offers. A role named that the service does not offer is ignored with a `tracing::warn!`. An unknown word is a `ConfigValue` refusal.
    - `pub fn Config::roles_of(&self, reachable: &Reachable) -> Roles` answers `reachable.offers().and(chosen)`.
    - `config::store_roles(path, scheme: &str, roles: Roles)` writes through `store_in_table`.
  - Registration in `providers.rs`:
    - `fn in_place` keeps a service listed where `roles_of(..).any()`.
    - `fn registry` adds its `Provider` only where `.download`.
    - `ServedBy` carries the `Roles`. Its `plays_songs()` is `service.plays_songs() && roles.stream`, its `plays_away()` is `service.plays_away() && roles.stream`, and its `keeps_songs()` is `service.keeps_songs() && roles.download`.
  - `served.rs`: `NO_SONG_IS_PLAYED_FROM` is replaced by asking `plays_songs()` of the service as registered. `is_played_in_place` answers by the stream role.
  - **Precedence:** a role turned off wins over everything else. A want is never sent to a service whose download role is off. A queue row whose service's stream role is off opens as `Error::NotOffered` under `ProviderOp::Stream` and is skipped as an unplayable row is today.

- [ ] **Step 1: Write the failing tests:**
  - `roles_are_read_from_their_words_and_an_unknown_word_is_refused`.
  - `a_service_missing_from_the_backends_table_keeps_every_role_it_offers`.
  - `a_service_with_download_turned_off_is_asked_for_no_want`: `registry` holds no `Provider` for `tidal` with `[backends] tidal = ["stream"]`, and `in_place` still lists it.
  - `a_service_with_stream_turned_off_is_browsed_but_its_songs_are_not_played`: `ServedBy::plays_songs()` is false and `keeps_songs()` is unchanged.
  - `a_service_with_both_roles_off_is_not_listed`.
  - `a_role_the_service_does_not_offer_is_ignored`: `[backends] monochrome = ["download"]` lists nothing for it.
  - `the_roles_are_written_back_into_the_backends_table_and_read_again`.
- [ ] **Step 2: Run them and see them fail.** Run `cargo nextest run -p resonate-providers roles` and `cargo nextest run -p resonate providers served config`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.** Then run `cargo xtask lint --changed`.
- [ ] **Step 5: Commit** with `feat(providers): stream and download backends as roles chosen per service`.

### Task 2: A Stream and a Download switch for each service in the window

**Files:**
- Create: `crates/resonate-ui/src/views/settings/backends.rs`, `crates/resonate-ui/words/{en,fr}/settings_backends.ftl`
- Modify: `crates/resonate-ui/src/settings.rs` (`Setting::Roles { scheme: String, roles: Roles }`, and `Online::roles: Vec<(String, Roles, Roles)>` holding scheme, offered and chosen), `views/settings/pane.rs` (the group under *Services*), `views/settings/find.rs`, `crates/resonate/src/settings.rs` (writes through `store_roles`, then rebuilds the in-place list as an account change does today)

**Interfaces:**
- Consumes: `Roles` and `store_roles` (Task 1).
- Produces: a *Backends* group listing each reachable service by its title. Each row has a *Stream* switch and a *Download* switch, each drawn only where offered. A row's note names what each role does:
  - *Stream*: *Play its songs here without keeping them*.
  - *Download*: *Keep its songs in your library, for wants and Keep*.
  - With both off: *Turned off*.

- [ ] **Step 1: Write the failing tests:**
  - `each_service_shows_a_switch_for_each_role_it_offers`.
  - `turning_tidals_download_off_writes_the_table_and_takes_its_provider_away`.
  - `the_backend_switches_are_found_by_search`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass,** including `every_word_the_window_shows_is_said_through_its_catalog`.
- [ ] **Step 5: Commit** with `feat(ui): turn each service's stream and download backends on or off`.

### Task 3: YouTube Music becomes a stream backend

**Files:**
- Create: `crates/providers/ytmusic/src/streamed.rs`, `crates/providers/ytmusic/tests/streamed.rs`
- Modify: `crates/providers/ytmusic/src/{tool.rs,in_place.rs,lib.rs}`, `tests/support/mod.rs` (the fake yt-dlp answers `-J` with a format list whose URL is the test's loopback server), `crates/resonate-library/src/services.rs` (`YoutubeMusic` offers both roles)

**Interfaces:**
- Consumes: `Tool` (its `Reaped`, timeouts and cookies); `resonate_fetch::Ranged` and `Ranged::opened_from`; `Streamed::seeking`.
- Produces:
  - `pub(crate) struct Located { url: String, headers: Vec<(String, String)>, length: Option<u64>, media_type: &'static str }`.
    - `fn Tool::located(&self, video: &Id) -> Result<Located>` runs `yt-dlp -J --no-playlist -f "bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio" <music.youtube.com/watch?v=id>` with the account's cookies when signed in.
    - It reads `requested_downloads[0]` (else the chosen `formats[]` entry): `url`, `http_headers`, `filesize` or `filesize_approx`, and `ext`.
    - `media_type` is `audio/mp4` for `m4a`, `audio/webm` for `webm`. Any other `ext` is `NotOffered` under `ProviderOp::Stream`.
  - `pub(crate) struct Lapsing`, which implements `Read + Seek` over `Ranged`:
    - It is held by the video `Id` and the `Tool`.
    - A range answered 403 or 410 after the first byte asks `located` again once, then opens at the same offset.
    - A second lapse within `ASKED_AGAIN_WITHIN_AT_MOST` (60 s) is `Refused { op: Stream, status }`.
  - **Hosts:** a URL is taken only over `https` on `googlevideo.com` or under it, refusing userinfo and lookalikes as `MediaHosts::holds` does for TIDAL. The tests reach loopback the way TIDAL's in-place tests do.
  - On `YtMusic`, `plays_songs()` now answers true (remove the override) and `streamed(song)` is `Streamed::seeking(Lapsing, length, Some(media_type))`. `keeps_songs()` stays true.
  - In the binary, `served.rs`'s `PLAYED_IN_PLACE` gains nothing new (`ytmusic` is already there). `ytmusic` is no longer excluded from the bus's list.

- [ ] **Step 1: Write the failing tests** (`tests/streamed.rs`, `#![cfg(unix)]`):
  - `a_song_is_streamed_from_the_url_yt_dlp_names_with_its_headers_and_seeks`: an m4a fixture served on loopback decodes through `resonate_codec::Sources` (as the binary's `served.rs` tests decode TIDAL), seeks back, and carries the fake's `http_headers`.
  - `an_opus_in_webm_song_streams_where_no_m4a_is_offered`.
  - `a_url_that_lapses_mid_song_is_asked_for_again_and_read_on_from_the_same_byte` (Review Focus 5): the server answers 403 to the second range, the fake yt-dlp is called twice, and the bytes read equal the file.
  - `a_url_lapsing_twice_in_a_minute_ends_the_stream_as_refused`.
  - `a_url_off_youtubes_media_hosts_is_never_fetched`.
  - `a_format_the_engine_cannot_decode_is_not_offered`.
  - In the binary, `a_youtube_music_song_queued_plays_in_place_and_can_still_be_kept`.
- [ ] **Step 2: Run them and see them fail.** Run `cargo nextest run -p resonate-ytmusic streamed::`.
- [ ] **Step 3: Implement.** Update `providers.md`'s *A YouTube Music account* in the same commit: remove the statement that its songs cannot be queued, and name the new tests.
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-ytmusic` and `cargo nextest run -p resonate served`.
- [ ] **Step 5: Commit** with `feat(ytmusic): stream songs in place through the url yt-dlp names`.

## Part B: Spotify, a stream backend played through Soloist

### Task 4: The seam learns bearers, away playback, favourites of any kind and list edits

**Files:**
- Modify: `crates/resonate-providers/src/sign_in.rs`, `src/error.rs`, `src/in_place.rs`, `src/lib.rs`
- Test: `crates/resonate-providers/tests/` (beside the existing seam tests; add to its suite)

**Interfaces:**
- Produces (in `sign_in.rs`):
  - `pub struct Granted(BTreeSet<Box<str>>)`, with `Granted::of(scopes: &str) -> Self` (space-separated) and `fn allows(&self, scope: &str) -> bool`.
  - `pub struct Bearing { pub token: String, pub granted: Granted }`. Its hand-written `Debug` withholds the token.
  - `pub enum Unbearing { SignedOut, Lapsed, Unreached }`.
  - `pub trait Bearer: Send + Sync { fn bearing(&self) -> std::result::Result<Bearing, Unbearing>; fn refused(&self, token: &str); }`. `refused` lapses a token the API answered 401.
- Produces (in `error.rs`):
  - `ProviderOp::Control` and `ProviderOp::List`.
  - `Error::NotGranted { provider: SourceId, op: ProviderOp, scope: &'static str }`, `Error::ToolExpired { provider: SourceId }` and `Error::NotPaired { provider: SourceId }`.
  - `WhyAway`: `NotGranted` maps to `SignInLapsed`, `ToolExpired` to `ToolMissing`, and `NotPaired` to none (the want's, not away).
- Produces (on `PlaysInPlace`, all defaulted):
  - `fn plays_away(&self) -> bool { false }`
  - `fn favour_named(&self, named: &Named, favoured: bool) -> Result<()>`: `Song` delegates to `favour`; anything else is `not_offered(.., ProviderOp::Favourite)`.
  - `fn edits_lists(&self) -> bool { false }`
  - `fn make_list(&self, name: &str) -> Result<Named>`
  - `fn add_to_list(&self, list: &Id, songs: &[Id]) -> Result<()>`
  - `fn remove_from_list(&self, list: &Id, songs: &[Id]) -> Result<()>`
  - The last three default to `not_offered(.., ProviderOp::List)`.

- [ ] **Step 1: Write the failing tests.**
  - `granted_scopes_are_read_from_spotifys_space_separated_list`: `Granted::of("user-library-read  playlist-read-private")` allows both and not `user-library-modify`. `Granted::of("")` allows nothing.
  - `a_bearings_token_never_reaches_its_debug`: `format!("{:?}", Bearing { token: "sekrit".into(), .. })` does not contain `sekrit`.
  - `a_service_that_edits_no_lists_refuses_each_edit_as_not_offered`: a stub `PlaysInPlace` answers `make_list`, `add_to_list` and `remove_from_list` with `Error::NotOffered { op: ProviderOp::List, .. }` and `edits_lists()` false.
  - `favouring_an_album_where_only_songs_are_kept_is_not_offered`: `favour_named(&Named::Album(id), true)` is `NotOffered` under `Favourite`. `favour_named(&Named::Song(id), true)` reaches `favour`.
  - `a_missing_scope_reads_as_a_lapsed_sign_in_and_an_expired_tool_as_a_missing_one`: `why_away()` of each new variant.
  - The existing size guard test stays green.
- [ ] **Step 2: Run them and see them fail.** Run `cargo nextest run -p resonate-providers`. Expected: compile errors naming `Granted`, `Bearing` and `favour_named`.
- [ ] **Step 3: Implement** the interfaces above. Re-export the new types from `lib.rs`. Write each `#[error]` message as an English diagnostic.
- [ ] **Step 4: Run them and see them pass.** Run `cargo nextest run -p resonate-providers`. Then run `cargo xtask lint --changed`, since every implementor of `PlaysInPlace` must still compile.
- [ ] **Step 5: Commit** with `feat(providers): bearers, playing away, favourites of any kind and list edits in the seam`.

### Task 5: The Spotify account grants what playback and the library need, and hands a bearer out

**Files:**
- Modify: `crates/resonate-online/src/spotify_account.rs`, `crates/resonate-online/src/lib.rs`
- Create: `crates/resonate/src/spotify_bearer.rs` (the adapter); modify `crates/resonate/src/online.rs` and `main.rs` (`mod`)
- Test: the existing `spotify_account` tests in `resonate-online`, and a test module in `spotify_bearer.rs`

**Interfaces:**
- Consumes: `Bearer`, `Bearing`, `Granted` and `Unbearing` (Task 4).
- Produces:
  - `SCOPES` becomes: `playlist-read-private playlist-read-collaborative playlist-modify-private playlist-modify-public user-library-read user-library-modify user-follow-read user-top-read user-read-recently-played user-read-playback-state user-modify-playback-state user-read-playback-position`.
  - `pub fn SpotifyAccount::bearing(&self, client: &Client) -> Result<Option<(String, String)>>`, returning (access token, granted scopes). It reads the token answer's `scope`. Where an answer omits it, the scopes held from the last answer that named them stand.
  - `pub fn SpotifyAccount::lapse(&self, token: &str)`.
  - In the binary: `pub struct SpotifyBearer(Arc<SpotifyAccount>, Arc<Client>)`, which implements `Bearer`. `Ok(None)` maps to `SignedOut`. `Error::Refused { op: LookupOp::SpotifyAccount, .. }` maps to `Lapsed`. Any other error maps to `Unreached`, logged with `tracing::warn!`.
- Produces in the binary: `pub fn online::spotify_bearer(config: &Config) -> Option<Arc<dyn Bearer>>`, which is `None` where `spotify-client-id` is empty.

- [ ] **Step 1: Write the failing tests** (`resonate-online`):
  - `a_sign_in_asks_for_every_scope_playback_and_the_library_need`: the authorize address's `scope` parameter equals the new `SCOPES`, with each scope above present.
  - `the_scopes_a_refresh_grants_are_handed_out_with_the_token`: the fake token endpoint answers `scope: "user-library-read"`, and `bearing` answers `Some((token, "user-library-read"))`.
  - `an_answer_naming_no_scopes_keeps_the_ones_last_named`: two refreshes, the second without `scope`. The scopes are those of the first.
  - In the binary, `a_refused_refresh_is_a_lapsed_bearer_and_no_client_is_none`.
- [ ] **Step 2: Run them and see them fail.** Run `cargo nextest run -p resonate-online spotify` and `cargo nextest run -p resonate spotify_bearer`.
- [ ] **Step 3: Implement** the interfaces. Keep `access` private and build `bearing` over it. The scopes live in the same cached session as the token.
- [ ] **Step 4: Run the tests and see them pass.** Also run the existing `a_sign_in_asks_with_pkce_catches_the_redirect_and_keeps_the_refresh_token` and its neighbours.
- [ ] **Step 5: Commit** with `feat(online): ask spotify for playback and library scopes and hand a bearer to providers`.

### Task 6: The `resonate-spotify` crate, its URIs and its paced Web API asker

**Files:**
- Create: `crates/providers/spotify/{Cargo.toml,build.rs,src/lib.rs,src/uri.rs,src/web/mod.rs,src/web/asker.rs,words/en/spotify.ftl,words/fr/spotify.ftl,tests/suite.rs,tests/web.rs,tests/support/api.rs}`
- Modify: root `Cargo.toml` (member; `tungstenite` and `tar` into `[workspace.dependencies]`; `crates/resonate-musicbrainz/Cargo.toml` to `tar.workspace = true`), `.github/workflows/ci.yml` (`layering`: `refuse resonate-spotify gpui` and `only resonate-spotify resonate-core resonate-providers resonate-fetch resonate-words`, beside the ytmusic lines)
- Test: `tests/web.rs`

**Interfaces:**
- Consumes: `Bearer` (Task 4); `resonate_fetch::asking_agent(Patience, Trusted)` and its `Retry-After` reading (`waited_before`).
- Produces:
  - `pub const SCHEME: &str = "spotify"`.
  - `pub enum Kind { Track, Episode, Album, Show, Artist, Playlist }`.
  - `pub struct SpotifyUri { pub kind: Kind, pub id: Box<str> }`:
    - `SpotifyUri::parse(&str) -> Option<Self>` takes `spotify:<kind>:<id>` and `https://open.spotify.com/<kind>/<id>`. The id is base62, 22 characters.
    - `Display` writes `spotify:<kind>:<id>`.
    - `SpotifyUri::named(&self) -> Named`.
    - `SpotifyUri::of(&Named) -> Option<Self>`.
  - The mapping between `SpotifyUri` and the seam's ids:
    - Track `abc` ↔ `Named::Song(Id("abc"))`
    - Episode ↔ `Named::Song(Id("episode:abc"))`
    - Album ↔ `Named::Album(Id("abc"))`
    - Show ↔ `Named::Album(Id("show:abc"))`
    - Artist ↔ `Named::Artist(Id("abc"))`
    - Playlist ↔ `Named::Mix(Id("playlist:abc"))`
  - `pub struct Endpoints { pub api: String }`, with `Endpoints::SPOTIFY.api = "https://api.spotify.com/v1/"`.
  - `pub(crate) struct WebAsker`:
    - `new(bearer: Arc<dyn Bearer>, endpoints: Endpoints)`.
    - `fn get<T: DeserializeOwned>(&self, op: ProviderOp, path: &str, query: &[(&str, &str)]) -> Result<T>`.
    - `fn send(&self, op: ProviderOp, method: Method, path: &str, query: &[(&str, &str)], body: Option<serde_json::Value>) -> Result<Option<serde_json::Value>>`.
    - `fn requiring(&self, scope: &'static str, op: ProviderOp) -> Result<()>`.
    - `pub(crate) enum Method { Post, Put, Delete }`.
  - Status mapping: 401 calls `refused`, then asks again once, then `AuthorizationLapsed`. 403 is `NotGranted` where the scope is missing, else `Refused`. 404 is `NotOffered`. 429 and 503 wait for `Retry-After` up to `WAITED_AT_MOST` (30 s), then answer `TurnedAway { code: 429 }`. `Unbearing::SignedOut` and `Lapsed` are `AuthorizationLapsed`. `Unreached` is `Busy`.
  - Pacing: one request at a time per process (a `Mutex`), `ASKED_APART` 100 ms.

- [ ] **Step 1: Write the failing tests** (`tests/web.rs`, against `support::api::Fake`, a loopback HTTP server answering canned JSON by path and recording each request):
  - `a_spotify_uri_reads_from_either_spelling_and_names_the_seams_location`: `spotify:show:…` → `Named::Album(Id("show:…"))`, and `https://open.spotify.com/playlist/…?si=x` → `Named::Mix(Id("playlist:…"))`. A 21-character id or an unknown kind is `None`.
  - `every_ask_carries_the_bearer_and_the_resonate_agent`: the recorded `Authorization` is `Bearer <token>` and the `User-Agent` is `resonate`.
  - `a_token_refused_once_is_lapsed_and_asked_with_the_next`: the fake answers 401 and then 200. `refused` was called with the first token and the answer reads.
  - `a_write_the_grant_does_not_allow_is_refused_before_it_is_asked`: with `Granted::of("user-library-read")`, `requiring("user-library-modify", Favourite)` is `NotGranted` and the fake saw no request.
  - `a_429_waits_out_retry_after_and_one_past_the_most_is_turned_away`: `Retry-After: 1` succeeds on the second ask. `Retry-After: 999` is `TurnedAway { code: 429 }` without waiting.
  - `a_signed_out_account_asks_nothing`.
- [ ] **Step 2: Run them and see them fail.** Run `cargo nextest run -p resonate-spotify web::`.
- [ ] **Step 3: Implement** the crate skeleton, copying `crates/providers/ytmusic`'s manifest shape (`autotests = false`, one `[[test]] suite`, `build.rs` calling `resonate_words_build::write()`), then `uri.rs` and `asker.rs`. Add the crate's prose test, `every_word_spotify_names_for_a_listener_is_said_through_its_catalog`, with `PROPER = ["Spotify", "Soloist"]`.
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-spotify`. Run the CI layering script locally if it is reachable as a script, or else read the two lines against `cargo tree -p resonate-spotify -e normal`.
- [ ] **Step 5: Commit** with `feat(spotify): a provider crate with spotify's uris and a paced web api asker`.

### Task 7: Search and browse: songs, albums, artists, podcasts and playlists

**Files:**
- Create: `src/web/read.rs`, `src/web/catalog.rs`, `src/in_place.rs`, `tests/catalog.rs`, and fixtures under `tests/fixtures/` (trimmed real answers: search, album, album tracks, artist albums, show, show episodes, playlist, playlist items)

**Interfaces:**
- Consumes: `WebAsker`, `SpotifyUri` and `Endpoints` (Task 6).
- Produces:
  - `pub struct Spotify`, with `Spotify::new(bearer: Arc<dyn Bearer>, connect: Option<Arc<Connect>>) -> Self` and `Spotify::at(bearer, endpoints: Endpoints, connect) -> Self`. `Connect` comes from Task 12. Until then, declare the field as `Option<Arc<Connect>>` with `Connect` a stub `pub struct` in `connect.rs`.
  - `impl PlaysInPlace for Spotify` overrides:
    - `scheme` is `spotify` and `title` is *Spotify*.
    - `artists` answers empty: nothing is listed unasked.
    - `artist`: `/artists/{id}` plus `/artists/{id}/albums?include_groups=album,single,compilation&limit=50`, paged until `ALBUMS_OF_AN_ARTIST_EXPANDED_AT_MOST`.
    - `album`: `/albums/{id}` plus `/albums/{id}/tracks?limit=50` paged. A `show:` id instead reads `/shows/{id}` plus `/shows/{id}/episodes?limit=50` paged, up to `EPISODES_AT_MOST` (500).
    - `mix`: `playlist:<id>` reads `/playlists/{id}` plus `/playlists/{id}/items?limit=100` paged, up to `PLAYLIST_SONGS_AT_MOST` (10 000). Items whose `item` is null, local, or a type other than track or episode are passed over.
    - `search`: one `/search?q=&type=track,album,artist,playlist,show,episode&limit=10`. Shows land in `albums`, episodes in `songs` and playlists in `mixes`.
    - `streamed` is `NotOffered` under `Stream`.
    - `cover` reads the largest `images[]` URL of at least `side` from `i.scdn.co` alone. The cover `Id` is the image's path after `/image/`.
    - `cover_of`, `named_by`, `location_of` and `songs_of` keep their defaults.
    - `plays_songs` stays true (rows draw *Play*). `plays_away` is true. `keeps_songs` stays false.
  - `Song` from a track: title is `name`; artist is `artists[].name` joined `", "`; album, disc and track from the item; length from `duration_ms`; `suffix` is `None`; cover is the album's; `favourite` is `None` here (Task 8 fills it); rating is `Rating::Explicit` where `explicit`.
  - `Song` from an episode: title is `name`; artist is the show's `publisher`; album is the show's name; length from `duration_ms`.
  - `Album` from a show: name, `artist = publisher`, `songs = total_episodes`.

- [ ] **Step 1: Write the failing tests** (`tests/catalog.rs`):
  - `a_search_lists_songs_albums_artists_playlists_shows_and_episodes_from_one_ask`: assert the counts and that one request asked `limit=10` and all six types. A show is an album whose id starts with `show:`.
  - `an_album_is_read_whole_across_pages_with_disc_and_track`: two pages of 50 and 3 make 53 songs in order.
  - `a_podcast_is_an_album_of_its_episodes_newest_first`.
  - `a_playlist_passes_over_local_and_vanished_items_and_keeps_episodes`.
  - `an_artist_lists_its_albums_singles_and_compilations_but_not_its_appearances`.
  - `a_spotify_song_is_never_streamed_and_says_it_plays_away`: `streamed` is `NotOffered`, `plays_away()` is true.
  - `a_cover_from_any_host_but_spotifys_image_host_is_never_asked`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement** `read.rs` (serde structs with `#[serde(default)]` throughout, since a field the Personal tier drops must not fail a read), `catalog.rs` and `in_place.rs`.
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-spotify catalog::`.
- [ ] **Step 5: Commit** with `feat(spotify): search and browse albums, artists, podcasts and playlists`.

### Task 8: The account's library, favourites, follows, playlist edits and discovery

**Files:**
- Create: `src/web/library.rs`, `src/web/discovery.rs`, `tests/library.rs`, `tests/discovery.rs`
- Modify: `src/in_place.rs`

**Interfaces:**
- Consumes: Task 7.
- Produces, as `PlaysInPlace` overrides:
  - **`first_page` and `favourites`**:
    - `artists` from `/me/following?type=artist&limit=50` (cursor-paged, up to `FAVOURITES_AT_MOST` 500).
    - `albums`: `/me/albums`, then `/me/shows` (as `show:` albums), each up to `FAVOURITES_AT_MOST`, newest first.
    - `songs`: `/me/tracks` with `favourite: Some(true)`.
    - `mixes`: first the shelves (below), then `/me/playlists` (up to 500).
  - **Shelves** are `Mix`es whose ids are fixed words, read by `mix`:
    - `top:short`, `top:medium` and `top:long`: `/me/top/tracks?time_range=short_term|medium_term|long_term&limit=50`.
    - `recent`: `/me/player/recently-played?limit=50`, consecutive repeats folded.
    - `new`: for each followed artist (up to `ARTISTS_LOOKED_AT_FOR_NEW` 50), `/artists/{id}/albums?include_groups=album,single&limit=10`. Albums released within `NEW_WITHIN_DAYS` (56) of today (`release_date`, precision `day` or `month`) are kept, newest first, and expanded to their songs up to `NEW_SONGS_AT_MOST` 300.
    - `discover:albums`: albums of `/me/top/artists?time_range=medium_term&limit=20` that are not saved (checked by `/me/library/contains` in batches of 40 URIs), one most recent album per artist, expanded to songs.
    - Each shelf's name and subtitle come from the catalog (*Your top songs this month*, *…this half-year*, *…of all time*, *Recently played*, *New from artists you follow*, *Albums from your top artists you have not saved*).
  - **`keeps_favourites`** is true.
  - **`favour_named`**:
    - Songs, episodes, albums and shows use `PUT` or `DELETE /me/library?uris=<uri>`, requiring `user-library-modify`.
    - An artist uses the same route with its `spotify:artist:` URI, requiring `user-follow-modify`. Add that scope to Task 5's list if it is missing at implementation time; Spotify's `/me/library` follows an artist by its URI.
    - A playlist answers `NotOffered`.
    - `favour(song)` delegates.
  - **The favourite mark on a browse**: `album` and `mix` fill each song's `favourite` from `/me/library/contains`, 40 URIs an ask. A failure leaves `None` and is logged.
  - **`edits_lists`** is true.
    - `make_list(name)` is `POST /me/playlists {"name", "public": false}` and answers `Named::Mix(Id("playlist:<id>"))`.
    - `add_to_list` is `POST /playlists/{id}/items {"uris": [...]}`, 100 a request, in order.
    - `remove_from_list` is `DELETE /playlists/{id}/items {"items": [{"uri"}]}`.
    - Each of the three requires `playlist-modify-private`.

- [ ] **Step 1: Write the failing tests:**
  - `the_first_page_is_followed_artists_saved_albums_and_shows_liked_songs_then_shelves_and_playlists`: assert the order of `mixes`, with the six shelf ids first and then the playlists.
  - `a_song_is_saved_and_removed_through_the_library_route_by_its_uri`: the fake records `PUT /me/library?uris=spotify:track:…`, then `DELETE`.
  - `an_artist_is_followed_by_its_uri_and_a_playlist_cannot_be_favoured`.
  - `an_account_signed_in_with_the_old_scopes_is_told_to_sign_in_again_before_a_write`: with `Granted::of("playlist-read-private playlist-read-collaborative user-library-read")`, `favour_named`, `make_list` and `add_to_list` are each `NotGranted`, and the fake saw no write. (Review Focus 1.)
  - `new_from_followed_keeps_only_releases_of_the_last_eight_weeks_newest_first`: fixture dates relative to a fixed `today` passed through `Spotify::today` (a `fn() -> CivilDate` field the tests set). A `release_date_precision: "year"` release is passed over.
  - `discovery_never_offers_an_album_already_saved`.
  - `a_hundred_and_one_songs_are_added_to_a_playlist_in_two_asks_in_order`.
  - `the_favourite_mark_is_asked_forty_uris_at_a_time`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.** Write the shelf names in `words/{en,fr}/spotify.ftl` (`top-songs-short`, `top-songs-medium`, `top-songs-long`, `recently-played`, `new-from-followed`, `discover-albums`, plus each subtitle).
- [ ] **Step 4: Run the tests and see them pass.**
- [ ] **Step 5: Commit** with `feat(spotify): favourites, follows, playlists made and edited, and discovery shelves`.

### Task 9: Soloist's release: the archive for this machine, fetched, unpacked and dated

**Files:**
- Create: `src/soloist/mod.rs`, `src/soloist/release.rs`, `tests/release.rs`, `tests/support/soloist.rs`
- Modify: crate `Cargo.toml` (`tar`, `flate2`, and `zip` under `cfg(windows)`)

**Interfaces:**
- Consumes: `resonate_fetch::downloading_agent`, `Ranged::opened_from` and resuming as `resonate-musicbrainz::download` uses them; `resonate_core::date::CivilDate::{of_day, day_since_the_epoch}`.
- Produces:
  - `pub const SOLOIST_CDN: &str = "https://soloist-builds.spotifycdn.com/"`.
  - `pub const A_BUILD_LASTS_DAYS: i64 = 90`.
  - `pub const FETCHED_AGAIN_WITHIN_DAYS: i64 = 7`.
  - `pub const ARCHIVE_BYTES_AT_MOST: u64 = 256 * 1024 * 1024`.
  - `pub const PROGRAM_BYTES_AT_MOST: u64 = 200 * 1024 * 1024`.
  - `pub enum Target { LinuxX86_64, LinuxArm64, LinuxArm32, MacArm64, WindowsX86_64 }`:
    - `Target::here() -> Option<Self>` uses `cfg(target_os, target_arch)`. Intel macOS and Windows on ARM64 are `None`.
    - `fn archive(self) -> &'static str` gives the file names listed above.
    - `fn program(self) -> &'static str` is `soloist` or `soloist.exe`.
  - `pub struct Build { pub version: Box<str>, pub built: CivilDate }`:
    - `Build::read(line: &str) -> Option<Build>` takes the first `(YYYYMMDD)` group after `build`.
    - `fn expires(&self) -> CivilDate`.
    - `fn fetch_again(&self, today: CivilDate) -> bool`.
  - `pub fn build_of(program: &Path) -> Result<Build>` runs `--version` with a 10 s bound. A failure to start is `ToolNotRun { op: Download }`. Exit `10` is `ToolExpired`.
  - `pub fn fetched(agent: &ureq::Agent, cdn: &str, target: Target, into: &Path) -> Result<PathBuf>`:
    - It downloads to `<into>/<archive>.partial`, resuming, and refuses past `ARCHIVE_BYTES_AT_MOST`.
    - It unpacks only the one entry whose file name is `target.program()`, wherever it sits in the archive. The entry must be no larger than `PROGRAM_BYTES_AT_MOST`, and its path may hold no `..`.
    - It writes `<into>/<program>.staged` under `resonate_core::writer::Held`, sets mode `0o755` on Unix, and renames over `<into>/<program>`. It then removes the archive and answers the program's path.
    - An archive without the program is `Error::Unreadable { op: Download }`.

- [ ] **Step 1: Write the failing tests** (`tests/release.rs`; the fake CDN serves a tar.gz the test builds with `tar` and `flate2`, holding `soloist_release/soloist` as an sh script printing a version line):
  - `a_version_line_names_its_build_date_and_the_build_lapses_ninety_days_later`: `Build::read("soloist 1.3.7.296 build 1786989713 (20260817) (gb24005ef46) (linux/x86_64)")` has `built` 2026-08-17 and `expires()` 2026-11-15.
  - `a_build_within_a_week_of_lapsing_is_fetched_again`: 2026-11-08 is true, 2026-11-07 false.
  - `the_archive_for_this_machine_is_fetched_and_only_its_program_kept_executable` (Unix).
  - `an_archive_entry_climbing_out_of_the_folder_or_past_the_size_bound_is_refused`.
  - `a_program_that_exits_ten_on_its_version_is_an_expired_build` (Unix, fake script `exit 10`).
  - `a_zip_holding_soloist_exe_is_unpacked` (`#[cfg(windows)]`).
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-spotify release::`. Cross-check Windows with `RUSTFLAGS= cargo xwin check --target x86_64-pc-windows-msvc -p resonate-spotify`.
- [ ] **Step 5: Commit** with `feat(spotify): fetch soloist's archive for this machine and read its build date`.

### Task 10: Soloist's socket and the mirror of what it plays

**Files:**
- Create: `src/soloist/socket.rs`, `src/soloist/mirror.rs`, `tests/socket.rs`, `tests/support/fake_ws.rs`, and `tests/fixtures/soloist/*.json` (one per event, from the documented shapes)

**Interfaces:**
- Consumes: `SpotifyUri`.
- Produces:
  - `pub enum Command { Auth, State, Queue { limit: u8 }, Play(Option<SpotifyUri>), Pause, Next, Previous, Seek(Duration), Volume(u8), Shuffle(bool), RepeatContext(bool), RepeatTrack(bool), Enqueue(SpotifyUri), Activate, Deactivate }`:
    - `fn json(&self) -> String`.
    - `Enqueue` of a non-track URI is unrepresentable: construct it through `Command::enqueue(uri) -> Option<Command>`.
  - `pub enum Status { Idle, Playing, Paused, Buffering }`.
  - `pub enum Repeat { Off, Context, Track }`.
  - `pub enum EntityKind { Track, Episode, Ad, Other }`. Artist, album, playlist, show and unknown are `Other`.
  - `pub struct Item { pub uri: Option<SpotifyUri>, pub kind: EntityKind, pub name: Option<String>, pub creators: Vec<String>, pub parent: Option<String>, pub length: Option<Duration>, pub cover: Option<String> }`. `cover` is the URL of size `large`, else the largest given.
  - `pub struct Position { pub at: Duration, pub stamped_ms: u64, pub speed: f32 }`, with `fn now(&self, now_ms: u64) -> Duration`, clamped to `0..=length`.
  - `pub enum Event { Auth { logged_in: bool, active: bool }, Playback(Box<Playback>), Track(Option<Item>), Status(Status), Position(Position), Queue { upcoming: Vec<Item> }, Volume(u8), Device { active: bool }, Context(Option<Item>), Options { shuffle: bool, repeat: Repeat }, Accepted, Refused }`. `Event::read(text: &str) -> Option<Event>`: an unknown `type` is `None` (logged at debug). `Refused` logs Soloist's `message` with `tracing::warn!` and carries none.
  - `pub struct Mirror { pub logged_in: bool, pub active: bool, pub status: Status, pub item: Option<Item>, pub context: Option<Item>, pub position: Option<Position>, pub volume: u8, pub shuffle: bool, pub repeat: Repeat, pub upcoming: Vec<Item> }`:
    - `fn apply(&mut self, event: Event)`.
    - `fn seekable(&self) -> bool` is false while an ad plays or nothing does.
    - `fn skippable(&self) -> bool` is false while an ad plays.
  - `pub(crate) struct Socket`:
    - `Socket::connect(addr: SocketAddr, within: Duration) -> Result<Socket>`. It refuses any address that is not loopback with `Error::Untrusted`.
    - `fn send(&mut self, command: &Command) -> Result<()>`.
    - `fn next(&mut self, within: Duration) -> Result<Option<Event>>`, a read with a timeout on the underlying `TcpStream`.

- [ ] **Step 1: Write the failing tests:**
  - `every_command_is_written_as_soloists_reference_spells_it`: a table of `Command` mapped to exact JSON, e.g. `Seek(30 s)` → `{"type":"command","command":"seek","position_ms":30000}`, and `RepeatTrack(true)` → `…"set_repeat_track","enabled":true}`.
  - `an_episode_or_album_cannot_be_put_in_soloists_queue`.
  - `a_playback_state_is_read_whole_into_the_mirror`, from the fixture.
  - `an_item_with_no_decorations_is_still_an_item_and_an_ad_is_neither_seekable_nor_skippable` (Review Focus 5): `{"uri":"","entity_type":"ad"}` → `Item { uri: None, kind: Ad, name: None, .. }`, `seekable()` false, `skippable()` false.
  - `the_position_plays_on_from_its_stamp_at_its_speed_and_stops_at_the_length`.
  - `an_event_of_a_type_a_later_build_adds_is_passed_over`.
  - `a_socket_to_any_address_but_loopback_is_never_opened`.
  - `commands_reach_a_live_socket_and_events_come_back_in_order`, against `fake_ws::Fake` (a tungstenite server on `127.0.0.1:0` that records frames and plays scripted events).
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.**
- [ ] **Step 5: Commit** with `feat(spotify): soloist's websocket commands and a mirror of what it plays`.

### Task 11: Running Soloist: quality, normalisation, pairing, supervision and the stale-process sweep

**Files:**
- Create: `src/soloist/prefs.rs`, `src/soloist/daemon.rs`, `tests/prefs.rs`, `tests/daemon.rs`, `tests/withheld.rs`
- Modify: `tests/support/soloist.rs` (the fake gains modes: logs in after N ms, writes `ws.port`, serves the fake socket, exits 10, ignores SIGTERM)

**Interfaces:**
- Consumes: Tasks 9 and 10; ytmusic's `Reaped` and `Living` pattern (copy the shape, not the code: a `static LIVING` of `Weak<Mutex<Child>>`), and `without_a_console_window` on Windows.
- Produces:
  - `pub enum Quality { Spotifys, Normal, High, VeryHigh, Lossless }`, with `fn level(self) -> Option<u8>` giving `None, 2, 3, 4, 5`.
  - `pub fn prefs_written(data: &Path, quality: Quality, normalise: bool) -> std::io::Result<()>`:
    - It covers `settings/prefs` and every `settings/Users/*/prefs` file.
    - Each line whose key is `audio.play_bitrate_enumeration`, `audio.play_bitrate_non_metered_enumeration` or `audio.normalize_v2` is dropped. Then `key=value` lines are appended, both bitrate keys only where `level()` is `Some`.
    - The file is written only where its text changed, staged and renamed. A missing `settings/prefs` is created.
  - `pub struct SoloistKey(String)`, with `Debug` and `Display` withheld.
  - `pub struct Launch { pub program: PathBuf, pub key: SoloistKey, pub device: String, pub data: PathBuf, pub cache: PathBuf, pub output: Option<String>, pub quality: Quality, pub normalise: bool }`.
  - `pub fn device_name(data: &Path, chosen: &str) -> String`. A non-empty `chosen` is used as it is. Otherwise the name is `Resonate (<6 hex>)`, the hex read from or written once to `<data>/instance` (random, from `getrandom` through what the tree already has, else `std::hash::RandomState`).
  - `pub enum Running { Stopped, Starting, Pairing, Ready, Expired, Failed }`.
  - `pub struct Soloist` (cheap to clone, `Arc` inside):
    - `Soloist::started(launch: Launch) -> Result<Soloist>`.
    - `fn running(&self) -> Running`.
    - `fn mirror(&self) -> Mirror`.
    - `fn send(&self, command: Command) -> Result<()>`. Not `Ready` is `NotPaired`. No socket is `Busy`.
    - `fn relaunched(&self, launch: Launch)`.
    - `fn stopped(&self)`.
    - `fn changed_since(&self, seen: u64, within: Duration) -> u64`: waits on a `parking_lot::Condvar` until the mirror's generation passes `seen` or `within` lapses, and answers the generation, for front ends to wait on.
  - `pub fn stop_soloist()`, for every exit path.
  - The arguments, in this order: `--device-name <device> --api-key <key> --ws 127.0.0.1:0 --cache-size 512 --data-dir <data> --cache-dir <cache> [--pipewire-device <output>] --verbose`. stdin is null. stdout and stderr are drained on `resonate-soloist-out`; lines go to `tracing::debug!` with the key replaced by `…`.
  - The supervisor thread is `resonate-soloist`. It works through these steps, in order:
    1. Sweep: read `<data>/resonate.pid` (`<pid> <program path>`). Where that pid lives and its executable is the program, end it and wait up to `ENDED_WITHIN` (3 s). This uses `/proc/<pid>/exe` on Linux, `ps -o comm= -p <pid>` on macOS, and `tasklist /FI "PID eq n"` on Windows.
    2. Write the prefs.
    3. Spawn, then write the pidfile.
    4. Wait up to `PORT_WRITTEN_WITHIN` (10 s) for `ws.port`, then connect.
    5. Send `get_auth_state` and `get_state`. Stay `Pairing` until `Auth { logged_in: true }`, then `Ready`.
    6. Read events into the mirror. Ask `get_queue{limit:10}` on each `Track`.
    7. When the child exits: `10` is `Expired`, with no restart. Any other exit restarts after `RESTARTED_AFTER` (2 s), at most `RESTARTS_AT_MOST` (3) within `RESTARTS_COUNTED_OVER` (5 min), then `Failed`.
  - `relaunched` with changed quality, normalisation, output or name ends the child gracefully (kill, then wait), rewrites the prefs and starts again. Unchanged settings do nothing.

- [ ] **Step 1: Write the failing tests:**
  - `prefs` tests:
    - `lossless_writes_level_five_to_both_bitrate_keys_in_every_users_prefs`.
    - `spotifys_own_quality_removes_both_bitrate_keys_and_keeps_every_other_line`, with `app.locale="en"` kept, quoted and in place.
    - `normalisation_is_always_written`.
    - `unchanged_prefs_are_not_written_again` (the mtime is unchanged).
  - `daemon` tests (`#![cfg(unix)]`, the fake script):
    - `a_soloist_waits_to_be_paired_then_is_ready_and_mirrors_what_plays`.
    - `an_expired_build_is_not_restarted_and_says_so` (Review Focus 2): the fake exits 10 at once. `running()` becomes `Expired` within 2 s, and the fake recorded one start.
    - `a_soloist_that_keeps_failing_is_given_up_after_three_restarts`.
    - `a_soloist_left_by_a_run_that_was_killed_is_ended_before_a_new_one_starts` (Review Focus 3): spawn the fake by hand, write its pidfile, call `started`, and assert the first process is gone and a second runs.
    - `a_pidfile_naming_another_program_is_left_alone`.
    - `changing_the_quality_restarts_soloist_with_the_prefs_written_first`.
    - `the_arguments_are_given_in_the_documented_order_and_name_the_pipewire_node_only_where_one_is_chosen`.
    - `stop_soloist_ends_every_running_one`.
  - `withheld`: `the_api_key_never_reaches_debug_or_a_logged_line`. Capture `tracing` with `tracing-subscriber` while the fake echoes its argv to stderr, and assert the key's text never appears.
  - `a_device_with_no_name_chosen_keeps_one_name_across_runs`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-spotify prefs:: daemon:: withheld::`.
- [ ] **Step 5: Commit** with `feat(spotify): run soloist with the quality chosen, paired, supervised and swept`.

### Task 12: Connect: play a context from a song, queue, and every key Soloist takes

**Files:**
- Create: `src/connect.rs`, `tests/connect.rs`
- Modify: `src/in_place.rs` (the `connect` field is used by `favour` and nothing else here), `src/lib.rs`

**Interfaces:**
- Consumes: `Soloist` (Task 11), `WebAsker` (Task 6), `SpotifyUri`.
- Produces:
  - `pub struct Connect`, with `Connect::new(soloist: Soloist, bearer: Arc<dyn Bearer>, endpoints: Endpoints) -> Arc<Self>`.
  - `pub enum Key { Toggle, Next, Previous, Seek(Duration), Volume(u8), Shuffle(bool), Repeat(Repeat) }`.
  - `fn play(&self, what: &Named, from: Option<&Id>) -> Result<()>`. The cases:
    - A song alone, or no `from`: WS `play{uri}`.
    - Otherwise (album, show, playlist from a given song): Web API `PUT /me/player/play?device_id=<id>` with `{"context_uri": <context>, "offset": {"uri": <song>}}`, requiring `user-modify-playback-state`.
    - An episode with a `resume_point` not `fully_played` adds `"position_ms": resume_position_ms`. Read it through `GET /episodes/{id}`, requiring `user-read-playback-position`.
    - An artist plays its first album's context.
    - Shelves and liked songs have no Spotify context. They play the first song through WS and queue up to `QUEUED_FROM_A_SHELF_AT_MOST` (50) more through `add_to_queue`.
  - `fn device_id(&self) -> Result<String>`: `GET /me/player/devices`, the entry whose `name` equals the launch's device name, cached until a 404 from the play route. No such device is `NotPaired`.
  - `fn enqueue(&self, song: &Id) -> Result<()>`: a track goes by WS `add_to_queue`. An episode goes by `POST /me/player/queue?uri=&device_id=`.
  - `fn press(&self, key: Key) -> Result<()>`:
    - `Toggle` is `pause` or `play` by the mirror's status.
    - `Repeat(Track)` sends `set_repeat_context false`, then `set_repeat_track true`. `Repeat(Off)` sends both false.
    - `Seek`, and `Next` or `Previous` while not skippable, are refused with `NotOffered { op: Control }`.
  - `fn mirror(&self) -> Mirror` and `fn running(&self) -> Running` delegate to the `Soloist`.

- [ ] **Step 1: Write the failing tests** (the fake Web API and fake socket together):
  - `a_song_alone_is_played_by_soloist_itself`.
  - `an_album_from_its_third_song_is_played_on_this_device_with_an_offset`: the fake recorded `PUT /me/player/play?device_id=dev1` with that body.
  - `a_half_heard_episode_starts_where_the_listener_left_it`.
  - `a_shelf_plays_its_first_song_and_queues_the_rest_up_to_fifty`.
  - `an_episode_is_queued_through_the_web_api_and_a_track_through_soloist`.
  - `repeating_one_song_turns_context_repeat_off_first`.
  - `a_device_spotify_does_not_list_is_one_not_paired_yet`.
  - `no_seek_or_skip_is_sent_while_an_advert_plays`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.** Replace Task 7's stub.
- [ ] **Step 4: Run the tests and see them pass.**
- [ ] **Step 5: Commit** with `feat(spotify): play a context from a song, queue and drive soloist`.

### Task 13: The binary: settings, registration and the `spotify` command

**Files:**
- Modify: `crates/resonate-core/src/config_key.rs`; `crates/resonate-library/src/services.rs`; `crates/resonate/src/{config.rs,config/reading.rs,settings.rs,providers.rs,served.rs,online.rs,main.rs,signals.rs,interrupts.rs,window.rs}`; `crates/resonate-cli/src/grammar.rs`; `crates/resonate-cli/words/{en,fr}/grammar.ftl`; `crates/resonate/words/{en,fr}/spotify.ftl`; `crates/resonate/Cargo.toml` (`resonate-spotify` under the `online` feature)
- Create: `crates/resonate/src/spotify.rs` (the windowless `spotify` actions; the existing sign-in, follow and move stay where they are)
- Test: `crates/resonate/src/spotify.rs` tests, `served.rs` tests, `config` tests, and the `resonate-cli` grammar tests

**Interfaces:**
- Consumes: everything above; `online::spotify_bearer` (Task 5).
- Produces:
  - **Keys** in `config_key.rs`:
    - `SpotifySoloist = "spotify-soloist", off`
    - `SpotifySoloistKey = "spotify-soloist-key"`
    - `SpotifySoloistPath = "spotify-soloist-path"` (empty means the fetched copy)
    - `SpotifyQuality = "spotify-quality"`: `spotifys`, `normal`, `high`, `very-high` or `lossless`; default `spotifys`. An unknown value is a `ConfigValue` refusal.
    - `SpotifyNormalise = "spotify-normalise", on`
    - `SpotifyDevice = "spotify-device"` (empty means `Resonate (<hex>)`)
  - Folders: the fetched Soloist is at `<data dir>/soloist/bin/`, its data at `<data dir>/soloist/data/` and its cache at `<cache dir>/soloist/`, through the same `directories` paths the binary already uses for its data.
  - **`Reachable::Spotify`**:
    - It is reachable where `spotify-client-id` and `spotify-refresh-token` are set and `online` is on. `scheme()` is `"spotify"`, `song_catalog_namespace()` is `None`, and `rank()` comes after YouTube Music. `offers()` is `{ stream: true, download: false }`: Spotify is a stream backend alone, and the `[backends]` table (Task 1) can turn it off.
    - `Built::Spotify(Arc<Spotify>)` is in place and has no provider.
    - The `Connect` is built (and Soloist started) only where `spotify-soloist` is on, a key is given and the program exists. Otherwise `Spotify` is browse-only and `plays_away()` answers false.
    - `served.rs` adds `spotify` to `PLAYED_IN_PLACE`. `ServedBy::plays_away` forwards.
    - `providers::stop_the_tools()` also calls `resonate_spotify::stop_soloist()`.
  - **The output node:** on Linux, `Launch::output` is the PipeWire node name of the shown zone's chosen sink (`None` for the default). Elsewhere it is always `None`.
  - **Grammar**, on `spotify`:
    - `--fetch-soloist` fetches into the data folder and prints the build and its expiry date (`day_month_and_year`).
    - `--pair` starts Soloist, prints *Open Spotify on any device and choose "<name>" from its devices*, and waits for `Ready`, the first interrupt or `A_PAIRING_LAPSES_AFTER` (10 min).
    - `--play <URI>` starts Soloist, plays the URI and prints each song's title and artist as it changes, until interrupted.
    - `--status` prints the build, its expiry, `Running`, the device name and whether the grant allows playback.
    - Refusals, typed in the binary's `Error`: `OnlineOff`, `NotSignedInToSpotify` (existing), `NoSoloistKey`, `NoSoloistHere` (no `Target`), `SoloistMissing`, `SoloistExpired` and `SoloistNotPaired`.

- [ ] **Step 1: Write the failing tests:**
  - `each_spotify_setting_is_read_from_the_file_and_a_quality_it_does_not_name_is_refused`.
  - `a_spotify_account_is_served_in_place_and_plays_away_only_where_soloist_is_set_up`.
  - `the_soloist_is_fetched_from_spotifys_cdn_alone`: the binary's fetch path passes `SOLOIST_CDN`.
  - `a_fetch_or_pairing_with_online_off_or_no_key_is_refused_before_anything_is_asked`.
  - `the_spotify_flags_parse_and_conflict_as_the_grammar_says`: `--pair` with `--play` is refused.
  - The grammar's prose tests and `every_heading_a_man_page_carries_is_said_in_the_language_spoken` stay green.
- [ ] **Step 2: Run them and see them fail.** Run `cargo nextest run -p resonate spotify` and `cargo nextest run -p resonate-cli`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.** Then run `cargo xtask lint`, since every feature line must build `resonate` with and without `online`.
- [ ] **Step 5: Commit** with `feat(spotify): register the account, run soloist and drive it from the terminal`.

### Task 14: The window's Spotify settings: Soloist, pairing, quality and normalisation

**Files:**
- Modify: `crates/resonate-ui/src/settings.rs` (`Setting::{SpotifySoloist(bool), SpotifySoloistKey(String), SpotifySoloistPath(String), SpotifyQuality(SpotifyQuality), SpotifyNormalise(bool), SpotifyDevice(String)}`, mapped to the keys; `Online` gains the same fields with a withheld `Debug`), `views/settings/spotify.rs`, `views/settings/find.rs` (keys searchable), `crates/resonate-ui/words/{en,fr}/settings_spotify.ftl`; `crates/resonate/src/settings.rs` (writes)
- Create: `crates/resonate-ui/src/connecting.rs`

**Interfaces:**
- Produces, in `connecting.rs` (re-exported from `resonate-ui`):
  - `pub enum SpotifyQuality { Spotifys, Normal, High, VeryHigh, Lossless }`.
  - `pub enum SoloistShown { Unoffered, Missing, Fetching, Stopped, Pairing { device: String }, Ready { build: String, expires: CivilDate }, Expired, Failed }`.
  - `pub enum ConnectKey { Toggle, Next, Previous, Seek(Duration), Volume(u16), Shuffle(bool), Repeat(ConnectRepeat) }`.
  - `pub enum ConnectRepeat { Off, Context, Track }`.
  - `pub struct ConnectSong { pub title: Option<String>, pub artist: Option<String>, pub album: Option<String>, pub cover: Option<String>, pub advert: bool, pub location: Option<MediaLocation> }`.
  - `pub struct ConnectShown { pub soloist: SoloistShown, pub song: Option<ConnectSong>, pub playing: bool, pub position: Duration, pub length: Option<Duration>, pub volume: u16, pub shuffle: bool, pub repeat: ConnectRepeat, pub upcoming: Vec<ConnectSong>, pub seekable: bool, pub skippable: bool }`.
  - `pub trait Connecting: Send + Sync`:
    - `fn shown(&self) -> ConnectShown`
    - `fn press(&self, key: ConnectKey) -> bool`
    - `fn play(&self, what: &MediaLocation, from: Option<&MediaLocation>) -> bool`
    - `fn enqueue(&self, song: &MediaLocation) -> bool`
    - `fn fetch(&self) -> bool`
    - `fn start(&self) -> bool`
    - `fn stop(&self) -> bool`
  - The binary implements `Connecting` in `crates/resonate/src/spotify.rs` over `Connect` and `Soloist` and installs it as a gpui global beside `Online`.
- **The settings page** gains a *Playing* group below the account:
  - a switch, *Play through Soloist*;
  - the key field, masked like the refresh token, with a note on where to make a key and that Soloist is given it on its command line;
  - *Fetch Soloist* or *Fetch again*, with the build and *Lapses on 15 Nov 2026* (the region's date);
  - the pairing note naming the device;
  - a quality choice (*Spotify's own*, *Normal*, *High*, *Very high*, *Lossless*), with the note *Lossless needs a plan that includes it; Spotify does not tell Resonate what it sends*;
  - *Even out loudness* (normalisation);
  - a device name field;
  - an own-copy path field.
- On a platform `Target::here()` refuses, the group shows only the note *Spotify offers no Soloist for this computer* (`SoloistShown::Unoffered`).

- [ ] **Step 1: Write the failing tests** (gpui tests, in the style of the existing settings-pane tests):
  - `choosing_lossless_writes_the_setting_and_relaunches_soloist`: a fake `Connecting` records a `start` after the write.
  - `an_expired_soloist_offers_to_fetch_again_and_says_when_it_lapsed`.
  - `the_soloist_key_is_never_drawn_in_the_clear`.
  - `a_computer_spotify_offers_no_soloist_for_sees_only_the_note`.
  - `the_spotify_playing_settings_are_found_by_search`.
- [ ] **Step 2: Run them and see them fail.** Run `cargo nextest run -p resonate-ui spotify`.
- [ ] **Step 3: Implement.** Words go in `settings_spotify.ftl`, en and fr.
- [ ] **Step 4: Run the tests and see them pass,** including `every_word_the_window_shows_is_said_through_its_catalog`.
- [ ] **Step 5: Commit** with `feat(ui): set up soloist, its quality and its pairing in the spotify settings`.

### Task 15: The Services pane plays Spotify through Connect, and keeps favourites and playlists

**Files:**
- Modify: `crates/resonate-ui/src/served.rs` (`Serves::plays_away`, `favour_named`, `edits_lists`, `make_list`, `add_to_list`, `remove_from_list`, forwarding the seam's), `src/serving.rs` (`ServerModel::plays_away(&self, location) -> bool`), `views/served.rs`, `crates/resonate/src/served.rs` (`ServedBy` forwards), `crates/resonate-ui/words/{en,fr}/served.ftl`

**Interfaces:**
- Consumes: `Connecting` (Task 14).
- Produces, as behaviour:
  - In a service that `plays_away`, a song row's *Play* calls `Connecting::play(album_or_mix_location, Some(song_location))`, *Play next* and *Add to queue* call `enqueue`, and an album, show or mix header's *Play* calls `play(location, None)`.
  - The engine's queue is never touched for these rows. Where `Connecting` is missing or Soloist is not `Ready`, the row draws *Set up Soloist to play* and the press opens the Spotify settings.
  - A heart on album, show and artist headers calls `favour_named` (a song row's heart already exists).
  - In a service that `edits_lists`, a song row's menu gains *Add to playlist ▸* (the account's own playlists, then *New playlist…*), and a playlist's rows gain *Remove from playlist*.
  - A `NotGranted` refusal toasts *Sign in to Spotify again to let Resonate change your library* (`ui.md`'s plain toasts), with an action opening the Spotify settings.

- [ ] **Step 1: Write the failing tests** (the existing `views/served` test harness with a fake `Serves` and fake `Connecting`):
  - `playing_a_spotify_song_plays_its_album_from_that_song_on_spotify_and_leaves_the_queue_alone`.
  - `a_song_played_away_with_soloist_not_ready_offers_to_set_it_up`.
  - `an_album_header_heart_favours_the_album`.
  - `a_song_is_added_to_a_new_playlist_named_by_the_listener`.
  - `a_write_spotify_did_not_grant_asks_to_sign_in_again`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-ui served`.
- [ ] **Step 5: Commit** with `feat(ui): play spotify through soloist from the services pane and keep its favourites and playlists`.

### Task 16: Spotify in the zone switcher and the transport, never sounding with a zone

**Files:**
- Modify: `crates/resonate-ui/src/views/zones.rs` (`Switcher` gains a `Spotify` entry), `views/transport.rs`, `views/root.rs` and `views/root/made.rs` (polling the mirror), `crates/resonate-ui/words/{en,fr}/zones.ftl` and `transport.ftl`; `crates/resonate/src/spotify.rs` (exclusivity)

**Interfaces:**
- Consumes: `Connecting`, `ConnectShown` and `ConnectKey`.
- Produces:
  - `Switcher` lists *Spotify* after the zones while `soloist` is `Pairing`, `Ready` or `Expired`. Choosing it makes the transport draw `ConnectShown`:
    - title, artist and cover (loaded from its URL through the window's cover loader, `i.scdn.co` only);
    - position, played on between polls as the remote card does, read every `READ_EVERY` (1 s);
    - play/pause, previous and next (disabled while not `skippable`);
    - seek (disabled while not `seekable`);
    - volume, shuffle, and repeat cycling through off, context and track;
    - an ad draws *Advertisement* and no seek.
  - The upcoming list (at most 10) shows in the queue pane, read only, headed *Up next on Spotify*.
  - **Exclusivity** (the binary's `Connecting` implementation):
    - `play` first pauses every zone playing to the same sink. With a WASAPI-exclusive zone, it pauses that zone and waits for its stream to be released (the engine's existing pause releases exclusive streams; wait up to `RELEASED_WITHIN` 1 s).
    - Starting a zone while the mirror is `Playing` sends `pause` to Soloist.

- [ ] **Step 1: Write the failing tests:**
  - `the_spotify_entry_appears_once_soloist_runs_and_its_transport_drives_connect`: a press of next calls `press(ConnectKey::Next)`.
  - `an_advert_draws_no_seek_and_no_next` (Review Focus 5).
  - `the_position_plays_on_between_reads`.
  - In the binary, `playing_on_spotify_pauses_the_zone_sounding_and_a_zone_started_pauses_spotify` (Review Focus 4). Use a `Player::with_backend` test backend and the fake socket, and assert a `pause` frame is sent and `PlayerState.playing` goes false.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-ui zones transport` and `cargo nextest run -p resonate spotify`.
- [ ] **Step 5: Commit** with `feat(ui): spotify as a zone in the switcher with its own transport, never sounding with another`.

### Task 17: Lyrics follow what Spotify plays

**Files:**
- Modify: `crates/resonate-ui/src/lyrics.rs`, `views/lyrics.rs`

**Interfaces:**
- Consumes: `ConnectShown` (Task 14); `resonate_lyrics::Wanted` (`location`, `title`, `artist`, `album`, `duration`); `LyricsModel::follow(asked: Option<Asked>, wanted: Option<Wanted>, cx)`.
- Produces:
  - `pub(crate) fn wanted_from_spotify(song: &ConnectSong, length: Option<Duration>) -> Option<Wanted>`. It is `None` for an advert or a song with no title or no `location`.
  - `Asked` gains a variant (or an `Asked::Away { location: MediaLocation }` sibling) so a song with no `TrackId` is followed.
  - While the switcher shows *Spotify*, the lyrics pane follows `wanted_from_spotify`, and its lit line reads `ConnectShown::position` played on.
  - Nothing is written beside a track: `saving_lyrics.rs` is never reached for a `spotify:` location.

- [ ] **Step 1: Write the failing tests:**
  - `a_song_spotify_plays_is_looked_up_by_title_artist_and_length`.
  - `an_advert_asks_for_no_lyrics`.
  - `spotify_lyrics_are_never_saved_beside_a_file`.
- [ ] **Step 2: Run them and see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and see them pass.** Run `cargo nextest run -p resonate-ui lyrics`.
- [ ] **Step 5: Commit** with `feat(ui): lyrics follow the song spotify plays`.

### Task 18: Rules, the architecture and the open work

**Files:**
- Modify: `.claude/rules/providers.md` (a section near the top, *Stream and download backends*: `Role`, `Roles`, `Reachable::offers`, the `[backends]` table and its precedence; then a section, *A Spotify account played through Soloist*, after YouTube Music: the seam additions, the URI mapping, the Personal tier's routes and limits, the shelves, Soloist's fetch, prefs, supervision, sweep and exclusivity, each naming its tests), `.claude/rules/binary.md` (the `[backends]` table, the six Spotify keys, the `spotify` flags), `.claude/rules/ui.md` (the Spotify switcher entry and transport), `.claude/rules/dependencies.md` (`tungstenite`, `tar`, `zip` and why), `.claude/rules/online.md` (*A Spotify account*: the scopes and `bearing`), `CLAUDE.md` (*Forty-six crates*; the *providers* line of the architecture says stream and download backends; `providers/spotify` in the tree; the layering paragraph names `resonate-spotify`'s reach; the *Wants* line's `spotify` flags), `docs/FEATURES.md`, `docs/TESTING.md`, `docs/BUGS.md`

- [ ] **Step 1: Write the rules.** Name only code that exists.
- [ ] **Step 2: Add the open work,** each entry in the repository's `- [S · 0.20.0] …` form:
  - FEATURES `[L · 0.21.0]`: the phones browse Spotify and drive a Connect device (the second plan).
  - FEATURES `[M]`: a Spotify device as its own MPRIS player and Discord activity.
  - FEATURES `[L]`: Soloist's output captured through the engine on Linux (DSP, equaliser), weighed against Spotify's Developer Policy.
  - FEATURES `[M · blocked: service]`: recommendations, related artists and new releases beyond what the Personal tier offers.
  - TESTING `[S · blocked: registered app]`: no real Soloist build, key or Premium account has driven this. The quality levels 2–4 are inferred from Spotifast and unmeasured, and the delivered format cannot be read.
  - BUGS `[S]`: a Soloist outlives a Resonate killed with `SIGKILL` until the next start sweeps it.
- [ ] **Step 3: Verify.** Run `cargo nextest run -p resonate-words-build`, which checks the rules name only code that exists and that nothing carries a comment. Expected: PASS. Then run `cargo xtask check`. Expected: every step `ok`.
- [ ] **Step 4: Commit** with `docs: spotify through soloist in the rules and the open work`.
