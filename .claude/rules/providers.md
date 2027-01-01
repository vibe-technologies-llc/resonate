---
paths:
  - "crates/resonate-providers/**/*.rs"
  - "crates/resonate-fetch/**/*.rs"
  - "crates/providers/**/*.rs"
  - "crates/resonate-torbox/**/*.rs"
  - "crates/resonate/src/providers.rs"
  - "crates/resonate/src/served.rs"
  - "crates/resonate-library/src/supply.rs"
  - "crates/resonate-library/src/arriving.rs"
  - "crates/resonate-library/src/filed.rs"
  - "crates/resonate-library/src/keeps.rs"
  - "crates/resonate-signin/**/*.rs"
  - "crates/resonate/src/signing_in.rs"
---

# Providers

A provider turns an identity into media. `resonate-providers` is the seam (`resonate-core` and small utility
crates only, so a provider needing the catalog cannot be written). Crates under `crates/providers/` fill it, the
binary registers them and `resonate-library`'s poll does the rest. `Providers` is the registry: `none()` holds
the `Unprovided` stub, `and` registers one per name, `only` answers a registry of the one named, for a poll only
it can answer.

## What a provider is handed and answers

`Want::identity()` builds an `Identity`: MBIDs (`recording`, `track`, `release`), `isrcs`, search material
(title, artist, album, length, disc, position) and the MusicBrainz `Link`s of track and release (`track_on`
first, then `release_on`).

## Which listing is the song (`listing.rs`)

- **An explicit take is taken; a clean one never is.** `Listed::stated` is what a service says (an `explicit`
  flag says `Explicit` or nothing; OpenSubsonic `explicitStatus`), `Rating::of` falling back on the title's
  qualifier. `Choosing::weigh` drops a `Clean` listing whatever its code, and `ranked` puts every `Explicit`
  listing ahead, even one merely named alike over one holding the wanted code, since clean and explicit takes
  have different ISRCs and a want often names the clean one.
- **A search does the same** (`Found::explicit_first`), and `the_take_worth_offering` ranks MusicBrainz's takes
  likewise.
- **A listing is taken by a code, else only named alike, and the seam decides.** `Choosing::ranked` answers
  listings holding one of `Identity::isrcs` within `LENGTHS_AGREE_WITHIN` (nearest first, so a wrong master is
  not downloaded and then refused for 30 days). Only if none is coded: `named_alike` (length within
  `A_LISTING_NAMED_ALIKE_MAY_DIFFER_BY`, titles equal once `titles::bare` folded, the `lead_artist` one of the
  listing's; a live, remix or acoustic take is no qualifier). Re-releases carry codes MusicBrainz never lists,
  the strict name rule is no guess, and the delivered file is weighed again.
- **`may_be_listed` (a code, or artist and length) is asked before any request.** `wordings` are the search
  strings, stopped at the first holding a coded listing (Monochrome recalls by wording order).
- **`find` answers `Nothing`, `Found(Delivery)` or `Err`.** Finding is not downloading: a stream offer carries
  an `Opening` opened only for the offer taken.
- **`is_the_provider_away`** marks provider errors: `Io`, `Unwelcome`, `StillQueued`, `Untrusted`, `ToolFailed`,
  `ToolNotRun`, `NotTheService` (a page where a document was asked), `Redirected`, and `Refused` 401/403/429
  (exhausted)/500+. `TurnedAway`, 404 and `Busy` are the want's. `ToolNotRun` is the only error read as a
  missing tool. **`StillArriving` is neither miss nor away**: the want stays due.

### Deliveries

- **`Delivery::File`**: audio on disk, copied by the vault and left in place.
- **`Delivery::Stream { key, extension, opening }`** is recorded as taken from `<provider>:<key>`. `open` gives
  `Reading { reader, length }`, `Gone` (404/410) or an `Err`. `length` is what the server said the whole is; the
  phones show it as the total.
- **An `Opening` is whole or resumable.** A resumable one takes the `Held` a caller has (`bytes`, `total`,
  `Validators`). Ask `is_resumable()` before resuming a whole one. Subsonic, Monochrome and a keyed hifi-api
  resume; TIDAL and hosted hifi-api rebuild a FLAC from segments and are whole.
- **`Validators` keep `ETag` (strong or weak) and `Last-Modified` apart.** They conflict only where both name one
  kind and differ, and `joined` fills a missing kind, so a date-validated continuation with a new tag is taken.

## What the infrastructure owns

### The poll

- **Wants are asked `WANTS_ASKED_AT_ONCE` (3) at a time**, fewer if a provider says `downloads_at_once` (the
  narrowest; the keyed server says one). They are claimed (`WANTS_UNHELD`) a lone pressed want first, then
  batches wanted together, oldest first, by disc and position.
- **The first want is asked alone**, so an away provider or refused login is met once (`Away`).
- **A lane hands offers to its own `resonate-keeper` thread** over a channel of none, which opens, downloads,
  keeps or files while the lane searches on. A want stays claimed until it settles.
- **A cancelled poll discards its staging and leaves the want untried.**
- **Every way out of a poll closes it** (`PollProgress::close`), so a nudge is never lost.
- **`PollProgress::wants_changed` makes the next claim reread wants**, so a want added mid-poll is taken up.

### Metered connections

- **A metered connection holds downloads when `download-on-metered` is off** (`stall_downloads_by`). A lane waits
  after claiming, before opening and between chunks (`waits_out_the_meter`); the network read stops behind a full
  channel and `Silence` restarts, so a hold is never a stall or miss. A cancel ends the wait. Only `Metered`
  holds, never unknown. **Playing in place is not a download** and is never gated.

### Foresight and hearing as it arrives

- **A pressed song is searched while its release is read** (`Library::foresee`, every provider, from the `Found`
  alone). Only an offer is kept, for `FORESEEN_FOR` (a stream offer lapses) and at most `WANTS_ASKED_AT_ONCE`
  searches; a find of nothing leaves the poll to ask with the full identity. The poll takes it once.
- **A pressed song is heard from its own download** (`arriving.rs`): the first streamed offer becomes an
  `Arrival` whose thread opens it once, and the keeper reads the same bytes (`opened_for_keeping`), so nothing is
  fetched twice. It plays through `ArrivingSongs` (scheme `arriving`, no read deadline). Not begun for a song
  nobody pressed, a `Delivery::File`, a shut metered gate, nowhere to keep it, past `downloads_at_once` or no
  room to spool.
- **`take_what_arrived` tells `Began`, `Kept` or `Stopped`.** A cancelled poll leaves the arrival playing, offered
  again as foresight. `ARRIVALS_HELD` stay openable.

### When a want is asked again

- `wants.misses` counts consecutive tries nobody answered. `Want::due_at` waits `RETRY_WAITS`, or
  `POLL_AGAIN_AFTER` after an offer not yet held, and is `None` after `TRIES_BEFORE_GIVING_UP`. `want_in` resets
  it.
- **A want is tried only if every provider answered** (`heard_from_every_provider`), so a downed server or wrong
  password never gives a want up.
- **A narrowed registry (`only`) is never "every provider"**, so the inbox poll stamps no miss.
- **An absent provider is asked once a poll** (`Away`): an unreachable host costs one timeout.

### The race

- **Registration order decides.** Rank *n* is asked `n × TURNED_TO_APART` after the start, or at once when every
  earlier one answered. An offer is taken when no earlier provider is still asked, or `WAITED_ON_AFTER_AN_OFFER`
  after the first offer, so a listener's own server beats a faster hosted one and a hang costs little. Each is on
  its own thread; one past `ANSWERS_WITHIN` is left behind (`late`). Other held offers come back unopened
  (`held_back`).
- **A last resort (`Provider::last_resort`, `resonate-ytmusic`) answers only once every provider ahead said no**,
  in every round of the want (`Asking::earlier_rounds_said_no`), since a once-held want is never due again and a
  lossy file would stand for a FLAC for good. Foresight asks `without_last_resorts` and carries what it refused or
  timed out. A declined or `NotTheSong` offer still counts as heard. Alone (`only`) it is asked.
- **A want replacing a lossy song (`Want::replacing`, `library.md`) never asks a last resort.**
- **An offer that cannot be opened falls through**: `Gone` to the next offer, an `Err` to `refused`, notes `Away`,
  and leaves the want unstamped unless a later one keeps. A `Gone` offer is recorded (`Identity::gone`) and its
  provider asked again without it.

### Keeping what arrives

- **`Pumped` reads `CHUNK_BYTES`, at most `CHUNKS_AHEAD` ahead.** `Silence` gives a server `FIRST_BYTES_WITHIN`
  for first bytes (past the keyed server's relay), less between chunks. A stream gone quiet is `Landed::Stalled`:
  `late`, `Away`, and no verdict on the song. A read carrying a provider `Error` is that provider refusing, never
  a miss. Bytes are bounded by `LARGEST_DELIVERY`.
- **Keeping is `Vault::keep_delivered`**, with the import's bit-exact, never-larger promise.
- **A delivery is weighed against the row's length** (`lasts_as_long_as`). `Landed` is `Kept`, `Stalled`,
  `Unkept` (vault or folder failed), `NotTheSong` (wrong length, refused, too large, undecodable) or `Unopened`.
- **`NotTheSong` goes to `refused_offers`** and the next held offer is taken, then the providers after it; the
  want is stamped once. The refusal is declined by later polls for `REFUSALS_REMEMBERED_FOR`; `want_in` forgets
  them.
- **A replacement keeps only a lossless delivery**: a lossy one is `NotTheSong` (filed: `Unfiled::Lossy`). It
  lands as a new track while the lossy one holds the row, and `settle_replacements` runs after an uncancelled
  poll (`PollSummary::replaced`).

### Filing without a vault

- **With no vault, a delivery is filed in the music folder** (`deliver_into`, `DeliveryFolder`). With neither, a
  stream is `unkept`, a file only offered, and a replacement is never asked (`KeptWhere`).
- **Filing** (`filed.rs`) stages `.<name>.<pid>-<n>.resonate-delivery` noted in `staged_writes` before a byte, so
  a killed poll is swept (`sweep_what_a_dead_writer_staged`), hard-links under the first free name and tags.
  Undecodable, wrong length or unclaimable album keys remove it (`unkept`). **It joins the wanted album**
  (`claim_album_keys`), and `pair_what_landed` makes it playable before the next delivery opens.
- **Kept becomes a track row** (`note_delivered`) with the object, `vault_key` and no root (`tracks.root_id` is
  nullable, and every pass over the user's files joins `roots`, so scan, forget, organise and tag never reach
  it). A row held meanwhile keeps its pairing.

### Forgetting a delivery

- `forget_delivered` removes only the rootless row. It resets the want and records a `forgotten_deliveries` row for
  **every delivery the object came from** (`taken_from` and `object_deliveries`), so a provider that brought the
  same audio later is not fetched from again. A stream is declined by key, a file only if unchanged since.

### The window's polls

- The window polls on *Poll now*, when a want is marked and when the soonest is due (`Shelves::next_try`),
  owing polls refused by another pass or process (`poll_owed`). *Poll now*, the inbox poll and `poll --again` use
  `ASKING_EVERY_WANT`; the timer and bare `poll` keep `due_at` to spare network services.
- **It watches the inbox folder**, polling `Prompted::ByTheInbox` once quiet for `INBOX_QUIET_FOR`, and on open
  weighs the newest file against `last_tried`.

## Writing one

1. A crate `crates/providers/<name>/` (`resonate-<name>`) on `resonate-core`, `resonate-providers` and what
   reaches its source. A network provider uses `ureq` through `resonate-fetch`, not `resonate-online`
   (`online.md` for identity).
2. A workspace member and `[workspace.dependencies]` entry.
3. A variant of `ServiceAccount` and `Reachable` with its readiness and rank in `services.rs`, then the binary
   dependency, an arm of `Made::built` (`providers.rs`) and the phones' `Downloads::reached`.
4. `Error::Io` names the provider and a `ProviderOp`; a missing failure gets a new seam variant, never prose.

- **Which services a set of accounts makes, and in which order, is decided once** (`resonate_library::planned`,
  `reachable`, pure since the library may not reach a provider crate). Blank fields are trimmed; Subsonic needs
  server, user and password, Jellyfin a server and password or kept session, TIDAL client id and refresh token.
  A hifi-api key is the `resonate` service *beside* whatever the server names (hosted only while
  `HostedServices::Allowed`). Fixed rank: `resonate`, Subsonic, Jellyfin, TIDAL, hifi-api, Monochrome, YouTube
  Music; the first account of a scheme is kept.
- **Every service offers two roles** (`ServiceKind`, `Roles`): *stream* (`PlaysInPlace` plays it) and *download*
  (`Provider` fetches it). Browsing is the service's whichever is on. `[backends]` turns a role off per scheme
  (`binary.md`): `registry` registers a `Provider` only with download on and a `SongCatalog` with either, and
  `Roled` wraps a service so a turned-off role is `NotOffered`. The *Providers* list writes it and applies at
  once. *Find another version* asks only a service that `delivers_songs`. A role off outranks every other reason
  to use it. The phones hold the same roles (`mobile.md`'s *Stream and download on a phone*).
- **The desktop then orders them as the listener ranked them** (`ServiceOrder`, `provider-order`): the fixed rank
  is only the default, and registration order decides who is asked and taken from. The inbox stays ahead and
  network media servers behind; YouTube Music moved up is still a last resort. The phones hold an order of
  their own (`mobile.md`'s *The order providers are asked in*).
- **`Accounts` is that plan** on the binary: `of(config)` headless, `given` off the window's live `Online`, so a
  changed setting applies at the next poll. `Made` keeps a provider until its login changes. A provider with a
  setting of its own widens `Online`, `SettingsFields` and the plan.

## What every network provider shares

`resonate-fetch` (core, seam and `ureq` only; the layering job holds it) is the HTTP plumbing.

### Agents, timeouts, trust

- `USER_AGENT`; `Patience` (`answered_within`, `broken_off_after`, `resumed_after`, `longest_retry_after`);
  `asking_agent` has a whole-request deadline; `downloading_agent` bounds each read alone (`stall.rs`), keeping
  the response phase's deadline. Every agent carries `timeout_resolve`, resolved on a helper thread so a stuck
  system resolver ends at the budget.
- **`Trusted`** is `BuiltInRoots`, or `SystemStoreToo` for a listener's own server (private CA).
- **A downloading agent asks for uncoded bytes** (identity `Accept-Encoding`), so ranges and `Content-Length`
  count the bytes of the file.

### Redirects

- **No agent follows a redirect itself; a GET follows through `followed`, within the origin asked**
  (`max_redirects(0)`). Same host only, never https to http, port only moving with http-to-https, at most
  `REDIRECTS_FOLLOWED_AT_MOST`, each hop re-sending headers (`Range`, `Authorization`). Else it is refused before
  a byte goes elsewhere (`Unfollowed`, `Error::Redirected`, provider away). A server answering `302` to a LAN or
  loopback address would otherwise choose what is read as audio or JSON. POST and DELETE follow none. Every
  provider's GETs go through it; a `Ranged` resume follows afresh from the original address, and a refused
  redirect is not retried (`PermissionDenied`). `resonate-apple-music` is outside this: its own `ureq` shim
  follows up to ten redirects.

### Errors and retries

- **`unreached` classes a `ureq::Error` once**: refused certificate `Untrusted`; I/O, timeout, DNS, connect, TLS
  `Io`; `BadUri` `Unaddressable` (away); body over limit or protocol error `Unreadable` (the want's).
- **`retry_after` reads seconds or any HTTP date form** (parts checked, two-digit years per RFC 9110); a past or
  bad date leaves the caller's backoff.

### Resuming and seeking

- **`Ranged` resumes a download** up to `RESUMES_AT_MOST` times, asking `Range` and `If-Range` with the first
  strong tag only (never a weak tag or date), and holds the answer to the total seen. A `206` must be one
  interval that continues where asked and matches its `Content-Length` (`Misranged`). A conflicting validator, a
  different total, a `200` where a strong tag does not vouch, or a shorter whole is `Changed`: **a re-transcoded
  file is never joined old head to new tail.** A body ending under its total asks again, so a server capping each
  `206` still yields the whole. `429`/`5xx` wait their `Retry-After`.
- **A saved `Held` is continued only by a `206` that checks out** (`continuing_held`), a `200` starting over;
  else the provider asks with no `Range`.
- **`Seeking` is a stream a decoder can seek**: a seek only moves the place, and the next read asks `Range` with
  the first validators (a replaced file is `Changed`). A short skip (`SKIPPED_RATHER_THAN_ASKED`) reads and
  discards. A server ignoring `Range` is read past the place.

### Reading lists

- `escaped` percent-encodes; `is_a_document` (`text/`, JSON, XML) is an error document, never a song.
- **One odd listing never fails the answer**: `*_readable` deserializers take `null` as empty, pass over an
  unreadable item and read an id as string or number.

## The inbox

`resonate-inbox` is the reference provider: the `inbox` folder, read and never written. A file directly in it
whose stem is the recording MBID, track MBID or ISRC matches.

- **Only audio is offered** (`names_audio`), so a `.cue` or rip log is never delivered.
- **Symlinks are passed over**, checked again with `symlink_metadata`, so a swapped-in link delivers nothing.
- **Most exact name first, then the lossless file** (`Fidelity`).
- **A file still being copied is not delivered** (`StillArriving`, and no lesser file instead). Within
  `SETTLES_FOR` of its modification or change time it waits, and it must also be unchanged between two looks
  (`Sighting`), so a torrent client pausing is not taken for done. Quiet for `SETTLED_ALONE_AFTER` needs no second
  look.
- The listing is reread only if the folder's times moved or it is older than `LISTING_TRUSTED_FOR`.

## A Subsonic server

`resonate-subsonic`: `subsonic`, `subsonic-user`, `subsonic-password`, registered only with all three and
`online`.

- **Asked by recording, then the seam's choice**: `search3` over `wordings`, a song whose `musicBrainzId` is the
  recording taken at once.
- **The log never sees a request address**, which carries user, token and salt; `told` logs `BadUri`/`Http` as a
  sentence.
- **The password never leaves as typed**: each request sends a fresh random salt and `t` = MD5(password+salt).
  `Server`'s `Debug` prints `<withheld>`. `status: failed` is `Unwelcome` for account codes, else `TurnedAway`.
- **The original file is delivered** (keyed by song id). The API answers a failed download with a `200` error
  document, so a text/JSON/XML `Content-Type` is read as one.
- **Private CA trusted** (`SystemStoreToo`).
- **Deadlines**: API requests and the whole search carry `answered_within`; a download only bounds silence. The
  stall connector uses ureq's `unversioned` API, outside semver, so weigh a ureq bump against the stall tests.
- **Paces itself** (`ASKED_APART`; 429/503 asked again after `Retry-After` up to `RETRIES_AT_MOST`). The seam's
  `Pacing` reserves a turn under its lock and sleeps outside; `cool_for` holds every caller. TIDAL and
  Monochrome use the same.

## A Subsonic server played in place

The same server is also a source of its own, browsed through the API and never copied into
`resonate-library` (scheme `subsonic`).

- **Locations**: `<scheme>:track|album|artist|mix/<id>` (`Named`, seam's `in_place.rs`). Only a song is a queue
  row. Every service played in place speaks the seam's `PlaysInPlace` vocabulary.
- **`favourite` is `Some` only where the service says so**; `None` is unknown, never no.
- **A `Song` names every artist its service lists**, never a joined line: `ArtistNames` (never empty, lead
  first). Draw `joined`; match by `lead` or `credits`, never a featured name alone.
- **Browsing**: `artists`, `artist`, `album`, `search`, `song`. `songs_of` expands any `Named`; an artist over
  `ALBUMS_OF_AN_ARTIST_EXPANDED_AT_MOST` albums or `SONGS_OF_AN_ARTIST_EXPANDED_AT_MOST` songs is refused, and
  every expander passes `songs_until` a cancel of its own.
- **Streamed as stored** (`format=raw`), so lossless stays bit-accurate; `Streamed::seeking` over
  `resonate_fetch::Seeking`.
- **`PlayedInPlace` (library's `played_in_place.rs`) is the one `MediaProvider` per scheme**, shared by binary
  and phones, opening through the service its closure finds. A stream not seekable is spooled by the codec
  (`audio.md`).
- **Covers** are `getCoverArt` by the server's `coverArt` name (a song's read off `getSong`).
- **The window's accounts are live, the command line's fixed at start.** `Served::for_the_window` registers one
  `PlayedInPlace` per scheme reading a slot that `serving()` rewrites from the live `Online`, so an account typed
  in Settings plays at once. **One `Made` per process** (`made_once`), so one TIDAL account signs in once and a
  rotated token is handed over once.
- UI is `ui.md`'s *The server pane*, the terminal `resonate served` (`binary.md`), phones `mobile.md`'s
  *Services played in place*.

## A Jellyfin or Emby server

`resonate-jellyfin` (`jellyfin`, `-user`, `-password`), one client for both products (`Flavour`), registered
after Subsonic with all three and `online`; scheme `jellyfin`, no mixes. No real Jellyfin or Emby has been
asked; it is proved against a fake.

- **The password is sent once**, in `Users/AuthenticateByName`; the token is then a header on every request.
  Only the stream address, which a seek re-asks, carries `api_key`. No error carries the token. A 401 signs in
  again once; a 401/403 at sign-in is `Unwelcome`. `Debug` withholds.
- **The device id is the install's own**, a random UUID kept with the Jellyfin state (`jellyfin-device`; phones
  store it in the account's `device` via `minted_jellyfin_devices`), since the server revokes an earlier token of
  the same device. It is never a hostname or setting.
- **Quick Connect** (10.8+) signs in without a password (`quick_connect.rs`): `offered` false under `/emby` or
  for anything but `true`, so a proxy page is no offer. It yields a `KeptSession` (`jellyfin-token`,
  `-user-id`, `-device`). The wait ends `AuthorizationLapsed` on a forgotten secret or after
  `A_QUICK_CONNECT_LAPSES_AFTER`, a cancel is heard at once, and an unanswered poll is asked again.
- **A kept session stands in place of the password** and never falls back to signing in: a 401 is the account
  turned away. **A token and a password never both stand.**
- **Forgetting logs out first** (`log_out`), only with a held session, and a refusal is logged, never blocking
  the forget.
- **Emby** is tried under `/emby` when the plain sign-in is 404.
- **An item id reaches a path only if it is letters, digits, dashes and underscores** (`item_id`), else
  `Unreadable` with no request. Lists are capped (`ARTIST_PAGES_AT_MOST`, `BROWSED_AT_MOST`).
- **Streamed as stored** (`static=true`, no transcode, no download permission). The star is `FavoriteItems`.
- **A want** searches by title alone (the server matches names only), takes a `MusicBrainzRecording` match at
  once, else `Choosing` by title, artist and length (no ISRC listed), and delivers the file through `Ranged`.
- Paces and trusts as Subsonic.

## Other services played in place

TIDAL, hifi-api (hosted, custom, or the keyed Resonate server) and Monochrome implement `PlaysInPlace` too,
named `<scheme>:...` with their provider's name (`tidal`, `hifi-api`, `resonate`, `monochrome`) and registered
by `providers::in_place` in the same order.

- **A browse the API lacks is `NotOffered`**, never away or the want's. A service that lists nothing unasked
  answers `artists` empty.
- **`plays_songs` false (or stream role off) means no route queues its songs**: no *Play* buttons,
  `songs_at` answers no rows, `found_exactly` looks past it.
- **`Streamed::seeking` may be seeked, `onward` may not** (`Seek` is `Unsupported`).
- **A first page is what the listener keeps there** (`first_page`): `artists`, else `favourites`. TIDAL's are
  the account's favourite artists, albums, tracks and **mixes** (newest first; a mix id of safe characters only,
  browsed like an album). Hosted hifi-api, custom hifi-api, Monochrome and the keyed server have none.
- **Favourites** (`keeps_favourites`, `favour`) are the service's own mark (Subsonic `star`, TIDAL
  `favorites/tracks`), never rated into a file or synced. TIDAL's 403/404 on removal is already done. The others
  keep none.
- **TIDAL's catalog is its v1 API** (`catalog.rs`, `AsksV1`), with the account's session, or for hosted hifi-api
  the hosted token and country `US`. Covers come from TIDAL's image host by hex-and-dash ids only, at the least
  drawn side covering the ask.
- **A custom hifi-api is asked by its routes** (`hifi_served.rs`), read tolerantly. **The keyed server** reaches
  only `/search/` and `/file/`, so any album or artist is `NotOffered`.
- **A song is the lossless original** under the same checks as a delivery (`FULL`, unencrypted, on its hosts). A
  BTS manifest's one FLAC is a `Seeking`; DASH segments are remuxed and read onward. **A seek over segments is
  not offered by design**: FLAC offsets are only known after fetching every earlier segment, so the codec spools
  it (`audio.md`; `BLOCKED.md`). Less than the whole lossless track is `NotOffered`. The keyed `/file/` sends the
  key on every range (`Seeking::bearing`).
- **Monochrome is searched, never browsed**, covers `NotOffered`.

## A media server on the network played in place

`resonate-dlna` makes the network's UPnP media servers one played-in-place service (scheme `dlna`, titled
*DLNA*, a proper name). It is no `Provider`. The client lives in `resonate-upnp` (`upnp.md`'s *Media servers on
the network, browsed*), and this crate only turns it into the seam's vocabulary: core, seam and `resonate-upnp`,
no `ureq`, `resonate-fetch` or serde.

- **The tree**: a server is an `Artist` (id its UDN), its root containers albums, a container's items songs and
  its child containers `albums_within` (the one seam addition). Ids are `<udn>/<object id>`, split at the first
  `/`. An artist is never expanded into songs; there are no mixes.
- **A song is played as stored** (`Item::played_from`), and a queued `dlna:` location is found again by UDN
  wherever the server answers now.
- **A server that refuses `Search` is passed over.** A listing is kept `A_LISTING_IS_KEPT_FOR`.
- **Failures**: no search answer `Io`/`NoSuchServer` (away), SOAP fault `TurnedAway`, HTTP status `Refused`,
  unreadable `Unreadable`, off-server address `Unaddressable`.
- **`lists_the_network`** makes the window read the first page only once shown and say servers and folders.
- **Nothing is multicast unasked**: the one `Dlna` a process holds (`Made::media_servers`) searches only when
  asked, and only with `online` on. No MiniDLNA, Plex or Jellyfin server has been asked.

## A TIDAL account

`resonate-tidal` is the listener's own subscription (`tidal-client-id`, `-client-secret`, `-refresh-token`),
registered after the inbox, Resonate server and Subsonic with client id and token and `online`. A delivery is
fetched whole.

- **Asked by link, then code, then name**: the linked track; each code (`filter[isrc]`, taking only a listing
  whose own `isrc` matches, `CODES_ASKED_AT_MOST`, `TRACKS_TRIED_AT_MOST`); then the `wordings` through
  `searchResults` and a `Choosing` (a re-release's codes are often not MusicBrainz's). No `may_be_listed`: no
  request, no sign-in.
- **Signs in with the listener's refresh token alone**; no client id is built in. 400/401 at the token endpoint
  is `Unwelcome`. **A rotated token is handed back** (`telling`, written to `tidal-refresh-token`), and one
  another process rotated is heard before signing in (`heard_elsewhere`). An API 401 signs in again once;
  subStatus 4005 is `TurnedAway`. 403/404 is `Nothing`.
- **Only the whole track, lossless and in the clear** (`HI_RES_LOSSLESS`, `FULL`; encrypted or lossy is
  `Nothing`).
- **Manifests are untrusted and bounded before expansion**: templates are checked against `MediaHosts` before the
  timeline, padding `PADDING_DIGITS_AT_MOST`, URL `URL_BYTES_AT_MOST`, `SEGMENTS_AT_MOST` segments, no URL named
  twice (a template with no `$Number$` would fetch one object thousands of times). Numbers are checked before
  added.
- **Media only from `audio.tidal.com` over https**, no user-info or lookalikes; else `OffItsHosts` before a byte.
  Redirects stay within the origin.
- **A DASH template is filled as the standard spells it**, relative URLs resolved against the `BaseURL`s.
- **Segments are `Ranged` and read ahead** (`SEGMENTS_AHEAD`), each bounded by `LARGEST_SEGMENT`. The first is
  fetched at open, so a refusal falls through to the next offer.
- **What lands is a FLAC, never MP4** (`remux.rs` repacks without decoding, total samples from the timeline).
- **Sign-in** (`SignsIn`, `TidalSignIn`, window or `resonate tidal`) is the device flow, polling at least
  `ASKED_EVERY_AT_LEAST` and widening by `SLOWED_BY` (saturating, so no clock overflows), each poll bounded so a
  cancel is heard. It asks the `r_usr` scope alone, and asks again through an unreached server or a 500+.
  **The verification page is TIDAL's https or nothing**, since the window opens it. `Debug`
  prints no secret; `asker.rs` holds shared pacing and `played.rs` shared playback reading.

## An Apple Music account

`resonate-apple-music` is the Apple Music account backend: Apple ID sign-in (SRP-6a, two-factor), native
ADI/SAP provisioning, the Store session, `media-user-token` cookie sign-in, catalog and account API, and
lossless HLS through FairPlay Streaming (`am-fps`). Scheme `apple-music`, `online` feature; session in the file
`apple-music-session` names (owner-only, 0600), device state and FairPlay certificate beside it.

- **Its HTTP is a shim over `ureq`** (`shim.rs`) holding the sign-in's cookie jar (domain, path and `Secure`
  matched) and trusting the public roots plus Apple's root certificates.
- **`resonate apple-music`** signs in by Apple ID (`--email`, `RESONATE_APPLE_MUSIC_PASSWORD`, `--code`) or a
  cookie (`--cookie`, `--cookie-file`); `--forget` removes it. **Lossless playback needs the password sign-in**:
  FairPlay keys need the Store session, which a cookie-only session lacks.
- **Offers**: search (songs, albums, artists, playlists as `Mix`es), albums, library and playlists, favourites,
  artwork, lyrics, and both roles. Streaming takes the best rendition listed (Hi-Res Lossless to 24/192, then
  Lossless, then AAC; Dolby after decodable ones). A want matches by link, ISRC or words.
- **What streams is a clear fragmented MP4**: `enca` retyped to the real codec, samples decrypted per `senc`,
  encryption boxes removed, offsets shifted. Tags are written into `moov` (`with_tags`), since the stream has
  none. The decoder spools it when a seek is wanted.
- **Radio** is stations first, then Apple's broadcasts (`stations.rs`, `radio.rs`). A station is a `Mix` with id
  `ra.`. `PlaysInPlace::radio` answers live, stations and shows apart, an error only when neither list answered.
  - A **station of songs** gives its next ten each `mix`, so it `goes_on`; `station_from` starts one from a song
    or artist.
  - A **live channel or show** is one AAC stream (never lossless), key from the web licence server. A
    `LiveReader` stays behind the newest segment and holds some ahead, `OffTheAir` after a silent minute.
    **Neither is ever kept.** A station Apple only links to is not listed.
- **A refreshed session is written only over the one it was refreshed from** (`SessionStore::refresh`): a provider
  built before a sign-out or another account's sign-in holds the older session and would otherwise put it back.
  Saving, refreshing and clearing take one lock. `signed_session` makes a session without saving it, so a caller
  that numbers its attempts saves only the one still wanted (`mobile.md`'s *An Apple Music account on a phone*).
- **Sign-in uses a fresh connection per request** (servers 5xx a reused one), and a 5xx restarts the password
  exchange with a new challenge under the other client identity, never replaying the proof. Second-factor pages
  keep the iCloud identity (the iTunes one gets 403).
- **Layering**: core, providers and external crates only. Registered after the inbox and TIDAL where
  `apple-music-session` is set, and signed in from the window's Accounts category (`ui.md`); a session saved by
  the terminal reaches a running window only at next open (no `Reloadable`).

## A hifi-api server

`HifiApi` in `resonate-tidal` is the second way to a TIDAL subscription, registered as `hifi-api` after `Tidal`:
the server the `hifi-api` setting names, else the hosted service **only where `hosted-services` (default on) is
on**, so one switch turns off every third party.

- **The hosted service holds no listener credential.** Tokens are cached, sent only to their issuer or API, and
  asked in this build's name with no borrowed `Origin`/`Referer`. The endpoints are one `Hosting`, which tests
  replace. The manifest URL must be https on `manifest.tidal.com`.
- **Asked by link, then choice**: hosted searches TIDAL's web API by `wordings`; a custom server by each code
  (`/search/?i=`, ISRC checked), then its words where no code lists anything, ranking an uncoded listing below a
  coded one.
- **A queued request (`202` with `requestId`) is polled** for at most `QUEUED_FOR_AT_MOST`, then `DELETE`d and
  `StillQueued`. Our own path is used, never the server's `statusUrl`, and the id only as letters, digits,
  dashes.
- **401 is the server's account (away)**, 403/404 that track.
- **A custom server gets no `Authorization` unless `hifi-secret` is set**: then `Bearer`, only over https or
  loopback (host compared exactly, no user-info).
- **A keyed server is the listener's own `resonate-server` gateway** (`server.md`): search by code, deliver from
  `GET /file/?id=`, which it downloads itself, so the client never asks TIDAL's CDN. It resumes through `Ranged`
  with the key; a 503 means busy (`Busy` after `RESUMES_AT_MOST` asks); 404/403/410 is `Gone`, 401 `Unwelcome`.
- **The key is its own provider, `resonate`** (server `OWN_SERVER`, `RESONATE_WEB_ADDRESS`), asked right after
  the inbox, whatever `hifi-api` names; the key is never sent to that server, and `hosted-services` does not
  touch it. It is a masked settings field (`Setting::HifiSecret`) and withheld from `Debug`. Phones carry it in
  the hifi-api account's `password`.
- **A custom server is trusted with the system store** (`of_the_listeners_server`); hosted, TIDAL API and CDN
  keep built-in roots.

## A Monochrome server

`resonate-monochrome` asks Monochrome's track streamer: the `monochrome` server, else `tracks.monochrome.st`
only where `hosted-services` is on (the binary's `Hosting`). The settings pane's TIDAL group carries *Ask the
hosted services*, and *Forget* there turns it off.

- **Two routes**: `/search/tracks?q=` and `/track/<trackId>` (the whole FLAC). The search takes no ISRC, so it
  is asked in `wordings` and chosen by the seam; `playable: false` skipped; a `trackId` only if all digits.
- A 404/410 is `Gone`, a text/JSON/XML answer `Unreadable`; downloads resume through `Ranged`; paced as
  Subsonic; custom server trusted with the system store.

## A YouTube Music account

`resonate-ytmusic` keeps songs from the listener's account, for what no other service reaches (even songs
MusicBrainz never named). Scheme `ytmusic`, `online`, desktop only (`yt-dlp` cannot run on a phone or ship in a
Flatpak; the phones reach only its signed-out recommendations). Nothing is registered until `youtube-music` is
on and `online = false` outranks it. Registered last. The account and player work goes through `yt-dlp`, a
program of the listener's (`Tool`); search does not.

### Decisions

- **`yt-dlp`, not a Rust client**: YouTube's player changes often and a sidecar is mended by updating it, and
  Premium formats were never proven through a Rust client. No `ffmpeg`: nothing is re-encoded.
- **It never writes to the account**, syncs no playlist on a timer, takes audio only, and **never fills a want a
  better source could** (last resort): a library quietly filling with 160 kbps files because cookies lapsed is
  the failure guarded against. The settings group states that saving files this way breaks YouTube's terms
  (`terms_note`).
- **Measured** (`yt-dlp` 2026.10.26): Premium audio comes from the `web_music` client (album songs list `774`
  Opus and `141` AAC; music videos only lower tiers, so a kept video lands low by nature). `yt-dlp`'s own song
  search names no length or artist, so search is InnerTube's. A `774` download is a webm `.mka` with its `Cues`
  ahead of the clusters, so inserting an element moves every cue position (`library.md`).

### Running the tool

- **`--ignore-config`** on every run (no re-encoding from the user's config), `--no-playlist` per song, the
  `music.youtube.com/watch?v=` address so the `web_music` client is used. `--js-runtimes` only where `deno` is
  absent.
- **A Finder start has a short `PATH`**, so on macOS `searched_path` adds Homebrew's folders for the tool and its
  children.
- A call is bounded by `ASKED_WITHIN` (a listing twice), a download's silence by `LEFT_SILENT_FOR`; over it the
  child is killed.
- **Children stay reachable**: `pre_exec` would need `unsafe`, so `Reaped` lists each; `stop_the_tools` kills
  and refuses more at exit, `interrupt_the_tools` only kills. Sign-out and sign-in interrupt first, because
  `yt-dlp` saves its cookie jar back on exit and could write the old session over the new.
- **A cookie value names a file if it has a separator or extension**, else a browser (an unknown name fails
  loudly rather than writing a jar in the working directory). Cookies are withheld from `Debug` and stderr logs.

### Tiers and verdicts

- **What lands is the stream as served**: `Opus774` (mka), `Aac141` (m4a), `Opus251` (mka); the first two are
  Premium. Never remuxed. A non-zero exit is an `Err` from `read`, never end of file.
- **Lapsed cookies stop the poll, never fall to the free tier** (`COOKIES_LAPSED`: `Unwelcome`,
  `THE_SIGN_IN_LAPSED`, held `A_POLL_LASTS`). A song with no Premium format re-checks `CHECKED_WITH` (an album
  song, since videos have no Premium): gone there too is `THE_SUBSCRIPTION_LAPSED`. Lanes wait on one look. A
  check song taken down is no lost Premium.
- **`ERROR: [youtube] <id>:` is the video's verdict** and reads as gone, whatever the reason, so one video never
  stops a poll. **Except** lines about the account, place or network (`NO_VERDICT_ON_THE_VIDEO`), a failed
  challenge, storyboards only, or a tool that never reached the extractor: these stay `ToolFailed`, or one outage
  would give up every queued song. A lapse is weighed first.
- **Check connection has six answers** (`Connection`): `Premium`, `SignedInWithoutPremium`, `NotSignedIn`,
  `ToolMissing`, `CheckSongGone`, `CouldNotCheck`.
- **One download at a time** without narrowing the poll: `OneAtATime` holds a `Turn` for the reader's life, an
  opening waiting `A_TURN_IS_WAITED_ON_FOR` then `Busy`.

### Searching and playing in place

- **Search is signed out** (InnerTube `search`, Songs filter, paced, client version read from `/sw.js_data`,
  since our User-Agent gets consent pages). A want follows a `YoutubeMusic` link first; YouTube gives no code.
  `MUSIC_EXPLICIT_BADGE` marks explicit.
- **The account's lists are `feed/playlists`** (the library page is refused), *Liked songs* first; a mix is one
  flat `-J`, channel as artist with ` - Topic` cut; no albums or artists.
- **Songs also play in place** (`Roles::BOTH`): `streamed` asks `Tool::located` for m4a or webm only, else
  `NotOffered`, so the engine meets only AAC in MP4 or Opus in WebM.
- **The url is taken only on `googlevideo.com` over https** (`MediaHosts::holds`). The bytes are `Lapsing` over
  `Ranged`, sending `yt-dlp`'s `http_headers` (its User-Agent included, on media requests only); `Debug`
  withholds URL and headers.
- **A lapsed url (403/410) is asked again once** and read on at the offset; a second within
  `ASKED_AGAIN_WITHIN_AT_MOST` ends the stream `Refused`. A new url naming another container or exact length is
  refused; an approximate size is only a fallback.
- The decoder cannot seek a fragmented MP4 after reading to the end.
- `tests/live.rs` is gated by `RESONATE_YTMUSIC_TESTS` (with `_COOKIES`, `_SONG`, `_PLAYLIST`), off in CI; real
  AAC/Opus streams need `RESONATE_YTMUSIC_FFMPEG_TESTS`.

## Signing in to YouTube Music in a window

**A separate program owns the browser engine**: `resonate-signin`, the only executable linking `wry` and `tao`,
so no package of the player gains WebKitGTK. Its library (no `window` feature) is the binary's dependency; the
layering job refuses `wry`, `tao`, `webkit2gtk` and `webview2-com` from the binary's tree.

- `resonate-signin --jar FILE --profile FOLDER` opens Google's sign-in on its own profile (non-persistent on
  macOS) and once `music.youtube.com` holds `LOGIN_INFO` and `SAPISID` writes the jar and exits `SIGNED_IN` (0);
  closed `CLOSED` (3), else `FAILED` (1).
- **The window leads nowhere else**: `may_lead_to` allows only https `google.com`/`youtube.com` and subdomains,
  no user-info or odd host characters. New windows and downloads are refused. Country domains are left out.
- **Only cookies under those two domains are kept**, none with tab, CR or LF (which would forge a jar line).
- **A `__Host-` cookie and a subdomain's host-only cookie stay host-only.**
- **A second sign-in writing the same jar is refused** (`WouldBlock`), and `stop_the_tools` kills the sign-in
  program as the player exits.
- **A domain cookie keeps its dot** (`domain_cookie_of`): wry strips it, which would make `yt-dlp` keep a stale
  rotated `.youtube.com` value beside the new one.
- **The profile and jar are owner-only** (`0700`/`0600`): WebKit keeps the Google session there in plain text.
  The jar is Netscape's, staged under `writer::Held` and replaced.
- **The binary** (`signing_in.rs`) finds the program beside `current_exe` or on `PATH`, points
  `youtube-music-cookies` at the jar on success only, and on sign-out clears the setting only if it names that
  jar, so a listener's own cookies file is never touched.
- The browser and `cookies.txt` routes stay, since Google may tighten its check of embedded engines. Checked by
  hand on Linux (2026-11-09); WebView2 only cross-checked (`docs/BLOCKED.md`). No further `unsafe` exception
  (`dependencies.md`).

## Keeping a song from a service

**A keep is its own queue, not a want** (`keeps.rs`): a want is a release row, which a song MusicBrainz never
heard of lacks. `keep_song`/`keep_playlist` write `kept_songs`, `keep_pending` walks it.
`PlaysInPlace::keeps_songs` says a service offers it.

- **Each artist the service named is credited** (`kept_songs.artists`, one a line), tagged as separate values;
  the album owner and folder are the lead's.
- **A keep is pinned to the video pressed**: asked of that provider alone, filed through `filed` with the length
  check, into the delivery folder only (`NoDeliveryFolder`), not the vault. A blank title is refused
  (`KeptWithNoTitle`). It is given `ANSWERED_ALONE_WITHIN`, since `find` may run the tool twice.
- **It carries the picture its service showed** (`SongToKeep::cover`, only YouTube's picture hosts), written with
  the tags; a failure costs only the picture. A landed keep with none is asked once (`picture_asked`).
- **A song already held is not fetched** (`held_named_alike`; a list puts the held file in its place). A want and
  a keep of one video land one copy, via `vault_objects.taken_from`/`object_deliveries`; the poll declines a
  stream a standing keep holds.
- **A followed or saved-query list of the same name does not block**: the keep takes the first free name.
- **A landing registers its root before asking a read**, and a forgotten folder stays forgotten.
- **Order is remembered** with `youtube-music-keep-order`, since songs land over hours; removed rows stay removed.
- **What gives a row up** (`gone`): `Nothing`, a refused length or decode (`unkept`), `Opened::Gone`. A press
  again brings it back.
- **A failure never heads two passes**: order is `tried, asked, id`; away ends the pass, busy, stall and filing
  failures move the row to the back and count, `KEEP_TRIES_AT_MOST` gives up. **What the listener must mend (a
  lapse, lost Premium, missing tool, unwritable folder) costs no try**, and neither does a cancel.
- **A pass that stopped says why and where** (`WhyAway`, `KeepSummary::stopped`).
- **`keep_pending` holds the poll's lock**; a poll in the same process makes it yield (`yielded`).
- **In the window** a press writes the row and starts a pass on `resonate-keep`. A press during a pass sets
  `Keeps::owed`, never a second pass. A pass runs at open only with work pending and `youtube-music` on (or a
  replacement waiting, asked of whichever service offered the lossless copy). **A service that keeps songs reads
  its first page only once the server pane is shown**, since that page is `yt-dlp` on the cookies and may raise a
  keyring prompt. *Stop*, `online` off, or `youtube-music` off cancels it.

### Songs offered by Explore

An Explore row carries the service's song ID and catalog namespace, its artists cached in
`explore_songs.artists`. A desktop keep remembers both (`A_KEEP_CAN_NAME_ITS_STREAMED_SONG`), so a restarted
pass asks the original catalog; the phones put them in their served download offer. A YouTube Music song is
kept by its video at the best tier, never from the stream it was played from. A service with download off is
not offered as a keep.

### Songs a service recommends

`picks_as` names the `SuggestionAlgorithm` a service stands for, `recommended(artist)` answers its radio beside
that artist: TIDAL's artist radio (account or hosted hifi-api, not a custom server) and YouTube Music's radio of
the first song credited (`library.md`'s *Whose algorithm picks*). **YouTube Music is asked signed out**: a
cookie-less `YtMusic` is added by `with_recommender` only while it is the chosen algorithm, so it touches no
account, runs no `yt-dlp` and needs no switch. The phones do the same. A recommender is no `Provider`.

## The TorBox download client

`resonate-torbox` is a client of TorBox's download API for a feature not built yet. It fills no part of the
seam, no crate depends on it, so its workspace dependency entry waits for its first caller. `Torbox::with(key)`
takes `torbox-key`; it knows nothing of `online`, metering or cancel, which the caller checks. It blocks.

- `add` (magnet, torrent, NZB, web link; `Taking::CachedAlone`), `downloads`, `download`, `link_to`, `fetch`,
  `delete` (deleting the gone is done). `Added::Queued` carries only the hash.
- **`is_ready` is `download_finished` and `download_present`**, not TorBox's *completed*. Listings pass
  `bypass_cache`, else they lag ten minutes.
- **`fetch` is a `Ranged`, asking for its link each time** (links last three hours).
- **The key is in the `Authorization` header except `requestdl`**, which reads it from the query, so no address
  is logged and `Debug` withholds. Links only over https with no user-info.
- **A `File::path` is relative and never climbs**, but its letters are the uploader's: name it for the
  filesystem and check `is_infected`.
- **Asked again only where nothing was done**: a rate limit on any request, a 503 on `GET` alone.
- Proved against a fake from the OpenAPI document; no real key used.
