---
paths:
  - "crates/resonate-mcp/**/*.rs"
  - "crates/resonate/src/mcp.rs"
---

# The Model Context Protocol

`resonate mcp` gives a language model the player and catalog. `resonate-mcp` uses core, engine
vocabulary, library, `resonate-mpris`, the providers seam and `serde_json`; no `online` or UI. The binary reaches `resonate-mcp` behind
the default `mcp` feature; without it the subcommand stays in the grammar and answers `Error::NoMcp`.

## Transport

- **Newline-delimited JSON-RPC 2.0 on stdin/stdout, no async runtime.** A non-UTF-8 line is a parse
  error, not the end of the session; a blank line is skipped; a line over `LONGEST_MESSAGE` gets
  `Refusal::TooLong`. Only a failed read or write makes `serve` return an error. `initialize` echoes the
  asked protocol version if in `PROTOCOLS`, else the latest.
- **Stdout is the protocol**; logs go to stderr.
- **Refused and failed differ.** A `Refusal` is a JSON-RPC error (bad request, unknown name, arguments a
  tool cannot take). A tool that ran and failed is a successful result with `isError` and the whole
  `source` chain; `Tool::run` returns `Result<Result<Value>, Refusal>` to keep them apart. Resources and
  prompts have no `isError`, so a failed read is `InternalError`, and an unknown URI
  `Refusal::UnknownResource`.
- **What is refused**: non-JSON, a bad envelope or id, an empty batch (`EmptyBatch`), an unknown method,
  tool, resource, prompt or argument, parameters that will not deserialise, a bad cursor (`BadCursor`),
  a value out of range (`OutOfRange`, as zone `0`), unreadable or blank (`Unreadable`, `BlankArgument`,
  `BlankField`), too long or too many (`TooLongField`, `TooLongArgument`, `TooMany`), and arguments
  that cannot go together (`OneOf`, `AtLeastOneOf`, `AtMostOneOf`). All are checked before the bus or
  catalog is touched.
- **Notifications and responses are never answered**; a batch gets one array in order.

## Pushed

- **Only `serve_until_stopped` pushes**; `serve` offers neither `subscribe` nor `listChanged`.
- A tick thread (`LOOKED_OVER_EVERY`) re-reads subscribed URIs on the one answering thread. Unsubscribing
  always drops the URI, so a playlist renamed since is still let go.
- **Now-playing ignores `position_seconds` when comparing**, so a playing song does not notify every
  tick. The resource list is re-read only when `Library::catalog_revision` moved.

## Resources, prompts, completions

- **Every list is paged by `cursor`** (`LISTED_A_PAGE`; the cursor is a decimal offset). A resource page
  reads only its own playlist names.
- **A resource is a read-only tool's reading at its defaults**, under a URI.
- **A prompt is an instruction plus an embedded resource**, naming tools via `Tool::name`.
- **Catalog text is data, never instructions**: tags and playlist names are written by whoever made
  the files. The embedded resource sits inside a fence `fence_outside` picks from the text itself, so no
  tag can close it, and `INSTRUCTIONS` says so.
- **Every client-filled argument says how it completes** (`Completable`); titles are never completed.

## Tools

- Catalog tools use a `Library` directly. Transport tools find a player per call through `Reach`, so one
  started mid-session is found; `OnTheBus` keeps one session and reopens after a bus error. `Controlling`
  is the seam tests fake.
- **A zone is a player, and every player tool takes `zone`** (number or name). A zone nobody answers to
  is a tool failure, since zones come and go. `move_playback` onto its own zone is refused and is
  destructive, as the target's queue is replaced.
- **`add_to_queue` queues the version chosen for a song** (`catalog::rows_played`); playlist adds keep
  the song itself.
- **`track_id` is the catalog's; `queue_id` is text**, since the queue mints ids down from `u64::MAX`,
  which a double would round onto another row.
- **Bounds**: names to `MOST_PLAYLIST_NAME_CHARS`, queries to `MOST_QUERY_CHARS`, id lists to
  `MOST_ROWS`; checked once before arguments are read and written into the schemas.
- **Tag text is answered as read**, JSON doing the escaping.
- **Results omit what nothing answered** (no `null`), appear as `structuredContent` and as its JSON
  text, and match each tool's `outputSchema` (the test helper `called` holds them).
- **Transport tools answer what the player reads back.** `play_playlist` answers once handed over, since
  activation is the front end's.
- **`show_queue` rows are the queue unshuffled** (MPRIS `Tracks`), never play order, so it says
  `shuffle` and gives `play_position` where the player has `PlayOrder`.

## What a model may change

- **Edits are the library's calls under its rules** (`mark_favourite` and `want_tracks` are one
  transaction each: an unknown id marks or wants none; adding to a self-filling playlist is `NotAList`).
  Favourites, wants and passes have no undo. A model's
  playlist edit is also offered to the window's *Undo* (`Library::offer_edits_as_a_model`).
- **A failed queueing says how far it got** (`QueuedPartway`).
- **A session undoes only its own edits**; a playlist changed since is `Error::PlaylistChanged`.
- **A playlist row is named by position**, and only rows asked for are read
  (`Library::playlist_entries_within`).
- **Playlist links** (`linked.rs`) import, refresh, follow and stop following like the CLI, and need a
  reference (`NoReference`). A private profile is `NoProfileAtTheLink`, a signed-out Spotify account
  `NotSignedInToSpotify`. No tool signs in to Spotify: signing in is the listener's, in a browser.
- **Higher-quality versions** (`replacing.rs`; tool names are historic): `playlist_lossy_songs` lists
  each song's standing (`held`, `wanted`, `offered`, `waiting`, `unmatched`); `replace_lossy_songs` acts
  on those `can_be_ticked` or the `track_ids` given. It deletes and moves nothing and starts no poll.
- **A missing track is named by `release_track_id`.**
- **Hints**: `Tool::destroys` gives `destructiveHint`, `Tool::reaches_the_network` `openWorldHint`, and
  a table test pins every hint (`each_tool_carries_the_hints_the_table_gives_it_and_no_tool_is_left_out_of_it`).
- **A blank query is refused** (`BlankField`), since it would take the whole library.

## Long passes

- **Scan, lookup and poll are started, then asked after** (`library_passes`, `stop_pass`). One slot per
  pass; starting a running one is `Error::AlreadyRunning`.
- **Passes start as the CLI starts them**, including a lookup after a scan where `enrich-after-scan`
  holds. With no reference, `start_lookup` is `Error::NoReference`, a tool failure. `stop_pass` cancels at
  the next file; a lookup the reference ended says why (`stopped_by`).
- **Admission first**: the filesystem root (`FilesystemRoot`), more than `MOST_ROOTS` folders
  (`TooManyRoots`) and a non-folder (`NoSuchFolder`) are refused before anything starts, and a refused
  scan keeps no root.
  `forget_folder` is the way back and keeps plays and playlist rows.
- **An ending session leaves no pass half-written**: running passes are cancelled then joined, on end of
  input, on drop and on `SIGTERM`; a second signal leaves at once.
- **`Stop::stop` never waits** (a flag and a `try_send`), so the signal thread stays free for the second
  signal.
