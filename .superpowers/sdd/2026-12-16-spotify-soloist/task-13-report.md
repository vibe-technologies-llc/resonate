# Task 13 report

Status: DONE_WITH_CONCERNS. Commit: feat(spotify): register the account, run soloist and drive it from the terminal.
RED was not captured separately (tests written alongside code). GREEN: resonate spotify/config/providers/served 193; resonate-ui + resonate + resonate-mobile 2623; resonate --no-default-features 417; resonate-cli, -core, -spotify, -words-build, -providers 580; resonate-library services 13; rust-formatter clean; `cargo xtask lint --changed --since d51dfe9ab` every line ok.

## What changed
- core: `SpotifyQuality` (new, `parse`/`as_str`), six `ConfigKey`s (two switches).
- library: `ServiceAccount::Spotify`, `Reachable::Spotify(SpotifyLogin)`, `SoloistSetup` (Debug withholds); scheme `spotify`, rank 7, `offers()` stream only, namespace None.
- providers (`resonate-providers`): new `Error::Metered { provider, op }`.
- spotify crate: `Spotify::gated(Gate)` / `WebAsker::gated` (reads `get` and `picture` refused with `Metered` while the gate is shut; writes still go), `plays_away()` now `connect.is_some()`, `soloist::fetched_by_default`.
- binary: Config fields + reading + man page (en, fr), `SoloistFolders`, `Made` builds `Spotify` with the lookups `Gate` (`metered::lookups`), bearer (`online::spotify_bearer_named`), and a `Connect` over one `Soloist` only where soloist is on, key given and program is a file. `spotify_bearer` gates removed. `stop_the_tools` calls `stop_soloist`. `spotify --fetch-soloist|--pair|--play URI|--status` in `spotify.rs`, words en/fr, errors `NoSoloistKey`, `NoSoloistHere`, `SoloistMissing`, `SoloistExpired`, `SoloistNotPaired`, `NotASpotifyUri`.
- binary.md updated.

## How the window reaches Connect and Soloist (Task 14)
`providers::Made.connected: Mutex<Option<Connected { soloist, connect }>>`; `providers::spotify_connection(settings) -> Option<(Soloist, Arc<Connect>)>` (currently `cfg_attr(not(test), expect(dead_code))`; Task 14 removes the gate). A Spotify rebuilt for a changed setting `relaunched`s the same Soloist; soloist off or account away calls `Soloist::stopped()` (`Made::let_go_of_spotify`); `stop_soloist()` only in `stop_the_tools`. Fetch for the window: `spotify::fetching` is private, `fetch_soloist(config)` is the CLI form.

## Decisions and concerns
- `served.rs`: `spotify` is NOT in `PLAYED_IN_PLACE` (browsing goes through `Serves`, not `Sources`) nor the MPRIS list; `NEVER_STREAMED` also keeps it out of a headless `Served::sources`. Test `a_spotify_song_never_reaches_the_engine_or_the_bus_whatever_is_registered`.
- Headless commands (`Served::of`, MCP, sync) browse with no Soloist (`Accounts::browsing`); only `in_place_named_for_the_window` and `in_place_given` (window) start it, because a second process's start sweeps the first's Soloist. The same holds for `spotify --pair/--play/--status` while a window runs (documented in binary.md).
- Output node: `Launch::output` is `None` for registered Soloist (the shown zone's sink is a runtime window choice, not known at registration). Only the `spotify` CLI passes `config.sink`. Task 18 FEATURES.md line: `[M]` pass the shown zone's PipeWire node to Soloist and relaunch when the zone's sink changes.
- `resonate_ui::Online` gained the six data fields now (Task 14 listed them) because `Accounts::given(online)` needs them; `Switch` matches in `switched.rs` set them; the six keys sit in the existing `Group::Spotify` key list so the "every switch held by one group" test passes. Task 14 adds `Setting` variants and the pane.
- `--status` starts Soloist for up to 15 s to read `Running` (otherwise it would always read Stopped).
- Metered gate: Web reads use the shared lookups gate (`enrich-on-metered`); `Connect`'s own reads (devices, episode resume) are playback control and are not gated.
- `.github/workflows/ci.yml` not touched (no `reached_by_the_binary_alone resonate-spotify` line); `cargo xtask audit` not run (cargo-audit absent).
- `resonate-mobile` matches gained `Metered` (ProviderAway) and `Spotify` (no provider).

## Fix round 1
1. `--status` is passive: `status_in` starts nothing, prints build/expiry, device name (or the no-key hint `status-no-key`), whether `resonate_spotify::soloist::running_in(data, program)` (new, read-only, same identity check as the sweep) finds a living Soloist, and the grant. `STATUS_WAITS_FOR` and the unused status words removed. Tests: `a_status_run_leaves_a_running_soloist_alone` (binary), `a_running_soloist_is_read_from_the_pidfile_without_being_touched` (crate). binary.md says `--pair`/`--play` end a window's Soloist.
2. Connect reads stay ungated (ruled).
3. Real: `client()` configured the global lookups gate inside `CLIENT.get_or_init`, so a bearer built first with a default Config set `enrich-on-metered` off. Now `standing_client()` initialises with `metered::lookups()` only and `client(config)` configures the gate once (`LOOKUPS_SET`); `spotify_bearer_named` uses `standing_client`. Test `a_bearer_built_first_leaves_the_listeners_metered_setting_in_force` (online.rs).
Commands: nextest resonate spotify/online/config/providers 178 pass; resonate-spotify 98; --no-default-features 417; words-build 33; rust-formatter clean; xtask lint --changed ok.
