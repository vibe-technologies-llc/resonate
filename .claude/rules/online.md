---
paths:
  - "crates/resonate-online/**/*.rs"
  - "crates/resonate/src/online.rs"
---

# The online crate

`resonate-online` is the one `Reference` for enrichment, the one network `LyricProvider`, the one AutoEq
`Corrections`, and the printers, recognisers and `Scrobbler`s behind their seams. The binary composes it behind
the `online` feature; the mobile boundary composes it for the phones behind a runtime switch (on when unset).
Without the feature `cargo tree -p resonate` has no HTTP client.

## Nothing about the listener leaves without their say

- **`Switch::Online` (`online`, default true) gates every request.** Off, `online::reference` is `None` and
  `resonate enrich` says `Error::OnlineOff` (`Error::NoReference` without the feature).
- **Credentials are the listener's and empty by default** (`acoustid-key`, `audd-token`,
  `listenbrainz-token`, `lastfm-*`). No AcoustID key: no fingerprint leaves. AudD sends a clip only with a
  token. Shazam needs no key but is asked only when the listener asks to listen, or `identify-by-sound` is on.
- **Only ListenBrainz and Last.fm send something about the listener** (counted plays), under a token or session
  they signed in for.
- **`online` gates the internet, not the local network**: the MediaServer (`resonate offer`,
  `share-catalog-on-network`) is served with it off.

## The client

- **One `Client` serves every host with the User-Agent `resonate`** (`resonate_fetch::USER_AGENT`, as the
  providers). GETs follow redirects keeping it; POSTs and uploads return a redirect as a refusal.
- **Reachability is read for each request.** `Client::reach` off: `Error::Offline`, nothing sent. The binary
  also keeps the switch in `online::REACHING`, set every time the process client is handed out, so turning it off
  before the client exists still holds. Library errors keep `Offline` and `Metered` apart from `Unreachable`.
- **A metered connection stops lookups unless allowed.** `Client::gated_by` takes a `Gate` built from
  `enrich-on-metered` (shut by default) on the desktop and `configure_enrich_on_metered` on the phones. It is
  read before and after taking a turn; `Error::Metered` sends nothing. Only `Meter::Metered` shuts it, never
  `Unknown`.
- **`Host::is_an_enrichment` draws the line**: ListenBrainz, Last.fm, Shazam, AudD and Spotify's accounts host
  are not gated (a counted play, a listen the listener asked for, a sign-in). A typed search is gated like a
  pass's.
- **A held-back pass says why.** The phones end it `EnrichmentStop::Metered` or `Offline`, never unreachable,
  and `of_a_lookup` tells a failed lookup the same way.
- **Pacing reserves a slot before the request, one queue per process** (no sleep after a call). The
  `*_INTERVAL`s in `client.rs` are the per-host decisions. Only `Client::on_clock` (tests) gets its own queue.
- **The listener goes first.** A `Client::yielding` twin (same agent, queue and switch) waits while any listener
  call holds a host (`Listening`), reserves nothing ahead, so a listener waits at most the rest of one interval.
  It gives up after `PACING_WITHIN` of a busy host. Background passes (window, `enrich`, after `scan`, MCP) use
  the yielding pair; anything a listener waits on (`online::Asking`) asks as the listener.
- **Busy (503, 429, 502, 504): `BUSY_RETRIES` more tries, the wait doubling up to `RETRY_AFTER_AT_MOST`.** A
  `Retry-After` is the host's cooldown as named (at most `COOLING_AT_MOST`). Within `PACING_WITHIN` the call waits
  it out; past it the call ends and nobody asks the host early.
- **The back-off ladder is per host, not per thread** (`Pacing::backed_off`), and a non-busy answer resets it.
- **A host busy through every retry is asked once afterwards**, until it answers something else.
- **Status is read, never raised** (`http_status_as_error(false)`): 404 is `Ok(None)`, other failures
  `Error::Refused`.
- **Bodies are capped after decompression** (`LARGEST_DOCUMENT`, `LARGEST_PICTURE`, `LARGEST_INDEX`,
  `LARGEST_PROFILE`), so a gzip bomb cannot pass. Past it: `TooLarge`.
- **An address is never logged**: a key rides in some queries (Last.fm's `api_key`). Log host and op only.
- **HTTPS only**; a redirect to plain is `Unreachable`. Only test loopback servers are plain.
- **`ureq::Error` is classified once** (`Error::from_ureq`). To the library, `Unreachable` ends a pass;
  `TooLarge` is warned, stamped asked like a miss and counts toward no `REFUSALS_THAT_END_A_PASS`. The lyric
  and eq seams keep a status as `Refused` so a 429 can be backed off from.
- **Queries are escaped once, in `query.rs`**, so a quote or `&` in a title reaches a service as words.
- **Pacing and retry sleeps are bounded apart from HTTP's deadline**, ending in unreachable with the cooldown
  kept.
- **`Client::cancellable` gives a pass its own cancel flag.** Waits check it within 250 ms, and a sent request
  runs on a thread of its own that is abandoned (`unless_cancelled`), so joining a cancelled pass never waits
  on a DNS lookup or a connection. Without this a phone's closing engine held the next one shut.

## MusicBrainz

Searches answer candidates; the strict taking rule is in `enrich.rs`. Each query's shape is pinned byte for
byte by tests.

- **A query names only what the ask carries.** A release query carries no track count or date (naming them
  hides the pressing one track wider; the library weighs both). An artist is asked by `arid:` where known. The
  release-group index spells `releasegroup:`/`firstreleasedate:`; an unknown Lucene field matches nothing
  rather than failing.
- **A release is asked whole in one request** (`RELEASE_INCLUDES`). `stated` drops `[no label]`/`[none]`; a
  track artist is kept only if it differs from the release's; a non-MBID `id` is `Unreadable`.
- **A recording is asked by mbid, ISRC or search.** `ISRC_INCLUDES` omit release-groups (that endpoint answers
  400). One ISRC names every take, and telling them apart is the caller's. A release's track keeps every ISRC
  (`codes`). The search duration window (`LENGTH_MAY_DIFFER_BY_MS`, 10 s) is wider than what the library takes.
- **A release search answer places each recording.** The index spells the track list `track` with no
  `position`, so `placed` uses `track-offset` + 1; `isrcs` come with it, so no second request.
- **A recording is placed, a release group counted.** `/recording?inc=media` answers only the medium the
  recording is on, so its `track-count` is unread; `/release-group?inc=media` counts every medium (`counted`).

### The listener's words (`find_songs`)

- **Ask `SONGS_FOUND_AT_MOST` (100) at a time**, since the library ranks by releases and covers lead in a
  smaller slice (*creep* at 25 left Radiohead out). The answer is read under `LARGEST_SONG_SEARCH`.
- **A query names no release field.** `status:`, `primarytype:`, `date:` narrow the `releases` listed on each
  recording, which is the ranking signal.
- **Equal scores are shuffled each time**, so the plain coded search adds `tag:*`: tagged recordings are the
  ones people know.
- **A title-by-artist reading is tried first and taken only if borne out** (`songs_by_search`): the artist is
  required, loosely spelt; among ISRC-coded recordings first (uncoded answers lead with bootlegs). It is taken
  only where one recording is `answered_by` that artist and title; otherwise the plain way, keeping what the
  artist sang after it (*stand by me* is no *stand* by *me*).
- **The plain way**: as an artist's name and among coded recordings (`songs_credited_search`,
  `songs_coded_search`); then loosely spelt (`Spelt::Loosely`); then loose dismax (`songs_search`).
- **Every word is required in title or credit** (`+(recording:word artist:word)`), with the title phrase
  boosted. One OR group over all words let *Morning After Dark* drown in partial matches.
- **The answer's order is not its rank**; the library ranks. `find_albums` asks the same two ways of
  `/release-group/`, and the library decides which are albums.

### Artists, groups and pressings

- **Release groups are browsed, not searched** (`release_groups_of`, `BROWSE_PAGE` up to `GROUPS_AT_MOST`;
  `Discography::unread` is the rest). Secondary types are filtered by the library, not here. Tests point every
  host at a loopback server through `Client::answering_at`.
- **A group's songs come from its official pressings in one request** (`releases_of_group`, `PRESSINGS_READ`).
  The browse caps a page near 500 tracks, so a box set answers fewer pressings, never none.
- **An artist's pressings are browsed a page at a time** (`releases_of_artist`). `ArtistPressings::read_to`
  counts from the offset before unmappable releases are dropped, so the next page starts right.
- **A page URL is looked up for the artist filing it** (`artist_at`, `/url?resource=`). One filed under two
  artists names neither.
- **Artist profile, genres and links are one request.** Aliases are deduplicated by folded form; each link URL
  is kept once under its first relation.

## Covers and portraits

- **A front is asked at 1200 px, then as uploaded, then at 500** (the last only if the original is over
  `LARGEST_PICTURE`), for the release and then its group (`fronts_of`, `front_among`). 500 px was visibly soft.
  The Internet Archive derives thumbnails hours after an upload, and a 404 is stamped a miss for
  `COVERS_ASKED_AGAIN_AFTER`, so asking 1200 alone would lose a new cover for a month. A release with no front
  costs two requests, never three.
- **A search result's sleeve is the 250 px thumbnail only** (`Online::thumbnail`): it is never kept, and larger
  covers would cost megabytes. The phones ask it through `online_cover` (`ios.md`'s *The Search tab*).
- **`Reference::portrait` walks the artist's links** until one answers (image relations, Wikidata, Wikipedia,
  Apple Music, Spotify, Deezer, SoundCloud). A link to any source counts toward `may_be_pictured`, so
  `look_again_for_portraits` asks artists enriched before a source existed.
- **A refusal under 500 is a miss** (a taken-down page or a region block is about the link); 429 is not.
- **A failing source does not end the walk**; only `Unreachable` does.
- **Commons, scaled by the server** (`commons::named`, `scaled`, `PORTRAIT_WIDTH`); a format `sniff` cannot read
  is a miss that counts toward no refusals.
- **Wikidata** is asked when no image relation exists (`P18`; std `HashMap` since keys are off the network; only
  `Q` + digits; `preferred` over `normal`, never `deprecated`).
- **Wikipedia leads to the entity**, and an English article also gives the artist biography (disambiguation
  pages skipped).
- **A sleeve is no portrait.** Apple Music, Spotify and SoundCloud `og:image`s are taken only if they are
  artist pictures; Deezer only by MusicBrainz's link, its placeholder and unknown-id document counting as
  misses. Deezer comes late: its CDN answers 403 on some networks.
- **Picture hosts are checked** (`shared::on_host`): https, and a host of letters, digits, `-`, `.` only.

## Links to a song, an album and a stream

- **`streamed_at`** (`deezer::streamed`) asks Deezer by ISRC, else by artist and title; a hit must fold to the
  asked names and agree in length, and only a `deezer.com` link is answered.
- **`song_linked`** reads a pasted link (`linked::named_at`). Deezer is asked its API; everything else through
  song.link's *page*, since its API refuses keyless requests. The Deezer twin is asked when there is one, for
  ISRCs; a failed twin lookup keeps what the page said. The library weighs the result (`follow_link`).
- **`album_linked`** goes the same way through album.link, answering `Barcode`s, searched under every
  leading-zero spelling (`Barcode::spellings`). The library weighs the barcode, not the score.
- **`artist_linked`** names what Deezer's `/artist/<n>` bills; a MusicBrainz link asks nothing.

### Playlist links

`playlist_linked` reads songs without a request per song (except TIDAL's codes), and a playlist with no title
names nothing. Every scraped page reads at most `PLAYLIST_SONGS_AT_MOST` songs.

- **Deezer**: `/playlist/<n>` then `/tracks` pages.
- **ListenBrainz**: the JSPF, each recording by its MusicBrainz identifier.
- **Spotify**: the public embed page's `__NEXT_DATA__` (title, artists, length; no ISRC; first fifty to a
  hundred, no continuation). A signed-in account asks the Web API first; only a `403` falls to this page.
- **TIDAL**: the public `embed.tidal.com` page (`tidal.com/playlist` holds only the name); markup, not JSON;
  first fifty, no login. The embed has no ISRC but each item names its track, so `Embed::coded_by` reads the
  `isrcCode` from the track page's `MusicRecording` JSON-LD. A failing page stops the asking and the rest go
  uncoded to the strict search.
- **Apple Music**: the public page's `serialized-server-data`; songs only; no ISRC or continuation.
- **YouTube**: the public page's `ytInitialData`, walked (`uploads_in`) since the layout moves; no ISRC. The
  rest comes from the page's own continuation token beside the rows (not the section-level one) posted to
  `youtubei/v1/browse` with the page's key and client version (as a `WEB` client with no other identity), until none, repeated or empty, at most
  `UPLOADS_AT_MOST`; a failed continuation keeps what was read.
- **A Deezer profile** (`profile_linked`) lists only playlists the user created and their loved tracks, not
  ones they follow.

## A Spotify account

`spotify_account.rs` reads what a listener signed in to with **an app they registered** at
developer.spotify.com. It is not a provider (it obtains no media). No client ID or refresh token: nothing is
offered or asked.

- **`SpotifyGrants` is read before every question**, so a sign-in, sign-out or another process's write is heard.
  Grant types print no secret.
- **PKCE with no client secret, asking read scopes only** (`SCOPES`). A sign-in left `A_SIGN_IN_LAPSES_AFTER`
  is `Lapsed`, and a refusal is taken only under the right `state`.
- **It comes back over one fixed loopback redirect** (`SPOTIFY_REDIRECT`): Spotify refuses `localhost` and wants an exact
  match; a taken port fails before anything is asked. Requests with another path or `state` are waited past.
- **No socket may hold the redirect back**: connections are read without blocking, each head bounded by
  `A_REQUEST_ARRIVES_WITHIN`, at most `REQUESTS_HEARD_AT_ONCE`, so idle pre-opened sockets cannot delay it.
- **A rotated refresh token is handed back** (`SpotifyGrants::renewed`) and used from then on. A `401` lapses the
  access token and asks once more. A refused refresh is `Refused` under `LookupOp::SpotifyAccount`, which tells
  the front end to sign in again.
- **A read weighs the API host's metered gate before refreshing**; the sign-in host itself is ungated.
- **Offered**: liked songs first, then every playlist listed, owned or followed. Lists are read whole with
  ISRCs; **a page failing part way fails the read**, so mirroring never acts on half a list.
- **Spotify's limits (November 2026).** A listener's app stays in *development mode* (Premium owner, five
  accounts), where a playlist the account neither owns nor collaborates on answers `403`, so a followed
  playlist falls to the public page and a private one is unread. Nothing has been run against the real service
  (`docs/BLOCKED.md`); fixtures come from the reference, and the live test needs `RESONATE_ONLINE_TESTS`,
  `RESONATE_SPOTIFY_CLIENT_ID` and `RESONATE_SPOTIFY_TOKEN_FILE`.

## ListenBrainz

- **Only what was heard is posted**, under the listener's token: `listen_type` `single` or `import`, stamped when
  the listen *began*. `status` other than `ok` is `Unreadable`; an HTTP status is `Refused`. `playing_now` is
  told as a track starts and never counted.
- **A favourite is a love** (`score` 1, 0 when taken back), weighed against `loves_told` per service; a track
  with no recording MBID is never told. A 4xx other than 401/403/408/429 marks the love told so it cannot block
  the rest. Every favourite held when a token is first given is told.
- **`token_held` asks `validate-token`**, the one GET carrying `Authorization`.
- **`submitting.rs` runs one thread per configured service** (`LANES`), so a slow Last.fm holds back nothing
  told to ListenBrainz. A watcher starts a lane when an account appears in the settings file. A lane backs off
  by doubling up to `WAITED_AT_MOST`; `Error::AlreadySubmitting` (another process) waits without backing off.
  Loves and playing-now have their own `Pace`. A 401/403 holds the token until the file names another.
- **History is read back 1000 at a time** (`ListenBrainzHistory`, no token). `max_ts` is exclusive and a bulk
  import puts more listens in a second than a page, so the next page asks one past the edge second and passes
  over those already read (`Edge`). A stamp the clock cannot hold, or not a whole non-negative number, is passed
  over, never a panic.

## Last.fm

- **History** (`LastfmHistory`): `user.getrecenttracks` by page, the playing track (no `date`) passed over.
- **Scrobbles go under a session the listener signed in for, signed by an application the listener
  registered.** No key or secret ships with Resonate (a built-in one was declined), and no password reaches it.
- Every call is a signed form POST (`api_sig` MD5 of sorted fields plus secret). Batches are at most
  `SCROBBLED_AT_ONCE` (`Scrobbler::at_once`), so the library marks after each request.
- Errors are read by code: invalid session or key is `Refused` 401 (the submitter holds the session back), rate
  limit 429, service down 503.
- **Last.fm loves by name**, not recording: `Loved` carries `LovedNames` from the catalog; a recording no track
  names any more is marked told.
- **Sign-in is Last.fm's own approval page** (`approval_asked`, then `approved` polling `getSession` every
  `ASKED_EVERY`, error 14 meaning wait). No callback, so it works over SSH (`resonate lastfm`). Only the session
  key is stored. The window asks through `Scrobblers::lastfm_approval`. Every type holding a token or secret
  prints `<withheld>` in `Debug`.

## Lyrics: LRCLIB and Better Lyrics, scored per song

- **Both are asked and the best `Score` kept** (`lyrics::told`): `Detail`, then two singers over one, then
  sheet-given ends; a tie keeps the earlier. LRCLIB is asked first, Better Lyrics only if the first is not
  `Score::BEST`. A failure is returned only if nobody answered.
- **`OnlineLyrics` reads the kept row before asking and keeps what it is told**, keyed by location and span. A
  row not `is_due` answers without a request (a kept miss too); a due one is asked again and the better of the
  two shown; a failed request falls back to the kept row. The window and the library pass ask through one `lyrics::told`.
- **The kept document names its service**: one starting `<` is Better Lyrics' TTML, else LRCLIB's.
- **LRCLIB**: `/get` is exact, a 404 falls to `/search`, which takes the names and length that fit, best by
  `Worded` then nearest length. Instrumental or wordless is a kept miss. A `lyricsfile` is kept only where it
  says more than its lines.
- **Better Lyrics** is keyless and answers only what it has cached, so a `401` reads as nothing known. Its rate
  limit sets `BETTER_LYRICS_INTERVAL`. An answer under `MATCHED_AT_LEAST` or of another length is passed over.
  It is kept as LRC (`lrc_of`, second singer under `[v2: …]`) plus the TTML where it says more.

## Recognising a clip

- **`Recognisers` asks `Shazam` (wherever `online` is on), then `Audd` (with a token).** AcoustID cannot match a
  clip (`analysis.md`). The first to name it wins; a silent clip goes nowhere.
- **Shazam is sent a signature, never audio** (`signature_of`), with fresh UUIDs and a zeroed location. Cover
  and page links are taken only over https on `mzstatic.com` and `shazam.com`. Its endpoint is undocumented and
  the likeliest to change.
- **AudD is sent the clip** (mono WAVE, `LARGEST_CLIP`), only with the listener's token; `song_link` only on
  `lis.tn`.
- **`ByEar` names a file nothing else can**, registered after `AcoustId` and answering only while
  `identify-by-sound` is on (a switch off costs no study). It signs a twelve-second excerpt with Shazam, then
  resolves the ISRC or a phrase search to recordings within length. It is `Certainty::Nearly`: fills what the
  file never named, touches nothing it named.

## The latest release

- **`releases.rs` asks GitHub's `releases/latest`** as a gated lookup. Drafts and pre-releases are not
  answered, a page off `github.com` is replaced by the tag's, and 404 is no release.
- **The repository is named by the build, never written in the tree**: `RESONATE_RELEASES` via `option_env!`,
  set by `release.yml`. A checkout, `-git` or Flatpak build asks nothing (`resonate update` is
  `NoReleasesNamed`).
- **Kept and re-asked once a day** for desktop and phones (`KeptRelease`, file `latest-release`). The file is a
  cache read as untrusted: an unholdable stamp or a page off GitHub discards it, so it needs no migration. A
  failed ask keeps what was heard; nothing is asked while not reaching. Callers: `latest_release` (binary) and
  `newer_release` (phones).

## Public file sharing

`Reference::share_file` is an explicit listener action: an anonymous multipart upload to 0x0.st with `secret`
for a hard-to-guess path. At most 512 MiB, a generic filename keeping only an alphanumeric extension (never
the local path), gated by online and metering, ten-minute deadline, no redirects, never retried (a lost
response must not duplicate a public upload), only https 0x0.st URLs accepted. No account or deletion token is
kept.

## Fixtures and the live test

Mapping is proved over captured answers in `tests/fixtures/` (captured whole; AudD's written from its docs).
`tests/live.rs` runs only under `RESONATE_ONLINE_TESTS` and shares one client so pacing holds.

## Mobile composition

The phones compose the same `Online` (lyrics, AutoEq, ListenBrainz, Last.fm, Shazam, AudD, providers) through
`resonate-mobile` over its document catalog, sharing one paced client. They never invent local paths for
granted document URIs (`android.md`).

## The binary's half

- **`crates/resonate/src/online.rs` is the only file naming `resonate_online`'s types**, with a twin of stubs for
  the build without the feature, so the binary reads the same names either way.
- **An AutoEq answer is kept only once it reads**: an index naming no device or a profile that makes no
  correction (a captive portal's page) is `Unreadable`, never cached.
- **`reference` hands `Online` to `musicbrainz::layered`** (`musicbrainz.md`); with `online` off it is the kept
  layers alone. One `Arc<Client>` (`online::CLIENT`, with its `YIELDING` twin) serves the process.
