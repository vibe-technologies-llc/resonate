---
paths:
  - "crates/resonate-online/**/*.rs"
  - "crates/resonate/src/online.rs"
---

# The online crate

`resonate-online`: the one `Reference` for enrich, the one network `LyricProvider`, the one
`Corrections` for AutoEq, plus the printers, recognisers and `Scrobbler` behind their seams. The binary composes it behind the `online` feature, and the mobile boundary composes it for Android and iOS
behind its persisted runtime switch, enabled by default when unset. `cargo tree -p resonate --no-default-features` has no HTTP
client; `cargo tree -p resonate-library` has no `ureq`/`serde`. Android capture modules in
`resonate-listen` are excluded while its recognizer vocabulary remains available.

**Nothing about the listener leaves without their say.** `Config::is_on(Switch::Online)` (`online`, default
true) gates every request: `online::reference` is `None` when off, so `resonate enrich` says
`Error::OnlineOff` (build without the feature: `Error::NoReference`). `acoustid-key`,
`audd-token`, `listenbrainz-token` and the `lastfm-` keys are empty by default, listener-set only.
No AcoustID key: no fingerprint leaves. AudD: a clip only with a token. Shazam: no key, only a
signature, when the listener asks to listen or `identify-by-sound` is on and a lookup has nothing
else to name a track by. ListenBrainz and Last.fm alone send something about the listener (every
counted play), only under a token or session the listener signed in for. `online` gates the internet
and not the local network: the catalog offered as a MediaServer (`resonate offer`, the window's
`share-catalog-on-network`) is served with it off.

## The client

- **One `Client` serves every host with the User-Agent `resonate`.** The agent takes the same
  `resonate_fetch::USER_AGENT` as the provider clients. GETs follow redirects with the fixed
  User-Agent (`gets_send_the_same_user_agent_through_redirects`). POSTs and uploads return
  redirect statuses as refusals (`posts_send_the_user_agent_and_refuse_redirects`).
- **Reachability is checked for each request.** `Client::reach` is a switch
  `exchange` reads before taking a turn: off, `Error::Offline` with nothing sent
  (`Setting::Switched(Switch::Online, _)` and forgetting the key call `online::reach`). The binary also keeps it in `online::REACHING`, set on
  the process client every time it is handed out, so a switch turned off before the client was first
  made still holds. Every other seam's error reads `Offline` as `NetworkDown`; the library's keeps
  `Error::Offline` and `Error::Metered` apart from `Unreachable`.
- **A metered connection stops the lookups unless the listener allows them.** `Client::gated_by`
  takes a `resonate_core::Gate` (a `Metering` plus a switch), the one the binary builds from
  `enrich-on-metered` (shut while metered by default; `metered.rs` there) and the phones from
  `configure_enrich_on_metered`. `exchange` reads it beside `reach`, before and after taking a
  turn: a shut gate is `Error::Metered { host, op }` with nothing sent, read everywhere `Offline`
  is (library `Metered` beside `Offline`, each ending a pass with its own reason; the lyric, eq and listen
  vocabularies' unreachable; `tidal.rs` and `youtube.rs` stop asking further). **`Host::is_an_enrichment`
  draws the line**: every host is gated except ListenBrainz and Last.fm (a counted play is the
  listener's own record, not enrichment), Shazam and AudD (the listener asked to listen) and Spotify's
  accounts host (a sign-in; a read weighs the gate of its API host first). A
  listener's own search gated the same as a pass's, so a metered connection answers a typed search
  with the same refusal until the switch is on; the yielding twin shares the gate. **Unknown is not
  metered**: a gate is shut only by `Meter::Metered`, never `Unknown` or `Unmetered`, so a build
  with no detector, a machine with no NetworkManager and a fresh `Client` behave as before
  (`a_metered_connection_stops_a_lookup_before_anything_is_sent`,
  `a_lookup_is_asked_when_metered_lookups_are_allowed_or_the_connection_is_not_metered`,
  `a_metered_connection_leaves_scrobbling_and_listening_alone`). The phones' enrichment pass reads
  the same gate through `Asking::held_back` and ends `EnrichmentStop::Metered` (a switched-off network
  `Offline`), never unreachable, and a lookup failing as the library's `Metered` or `Offline` is told as
  that by `failure::of_a_lookup` (`a_pass_on_a_connection_the_meter_shuts_stops_metered_not_offline`,
  `a_lookup_a_switched_off_network_or_a_metered_connection_held_back_is_not_told_unreachable`).
- **Pacing reserves a slot (no sleep after a call), one queue per process.** `Client::pace`
  reserves from a `Pacing` (`BTreeMap<Host, Instant>` behind a `parking_lot::Mutex`): next slot =
  later of now and last slot + host interval, written back under the lock, slept towards outside
  it. Every `Client::default` client shares `EVERY_CLIENT_IN_THE_PROCESS`; only a
  test's `Client::on_clock` gets its own (asserted on a `Faked` `Clock`'s record of sleeps). The
  `*_INTERVAL` constants in `client.rs` are the per-host decisions.
- **The listener goes first; a yielding client waits.** A client is a `Listener` or, from
  `Client::yielding`, its `Yielding` twin (shares agent, queue, `reach` switch). A
  listener's `exchange` holds a `Listening` guard on the host from before its first slot through
  every busy retry (`Turns::listening`); dropping stamps `listener_answered` and wakes the
  `Paced::answered` condvar. A yielding caller waits while any listener is counted, then asks only
  once the host is free (later of: last slot + interval, any `cooling`, listener's answer +
  interval), reserving nothing ahead: a listener waits at most the rest of one interval, never
  behind the pass. A yielding call waits at most `PACING_WITHIN` (30 s) while the listener keeps a host busy
  (`a_listener_asks_back_to_back_while_a_yielding_client_waits_for_it`,
  `a_yielding_client_waits_a_whole_interval_after_the_listeners_answer`). The switch is re-read
  after the wait.
  Binary: `online::Asking` says which a caller is; `client_for(config, InTheBackground)` is the one
  yielding twin of the process client; `reference`, `reference_asked_for`, `fingerprinters` take an
  `Asking`. A lookup pass gets the yielding pair wherever it starts (window's
  `Lookups::for_the_pass`, `resonate enrich`, the lookup after `resonate scan`, the MCP server);
  whatever a listener waits on (search, artist page, want, followed link, `share`, `analyse
  --recognise`) asks as the listener.
- **Busy: three more tries, wait doubling; `Retry-After` in seconds or an HTTP date, kept whole.**
  Busy = 503, 429, 502, 504; `BUSY_RETRIES`, `RETRY_AFTER_BY_DEFAULT`, the doubling topping out at
  `RETRY_AFTER_AT_MOST`. A wait the host names is the host's cooldown as named (at most
  `COOLING_AT_MOST`, a day): within `PACING_WITHIN` the call waits it out, past it the call ends and
  no call asks the host before it is over
  (`a_retry_after_past_the_pacing_deadline_ends_the_call_and_keeps_the_host_cooling`). **The
  ladder is the host's, not the thread's**: `Pacing::backed_off` records each wait as the host's
  `cooling` and climbs one doubling step per host, so threads hearing the same busy answer wait out
  the same wait and the next one starts higher; a non-busy answer resets it
  (`threads_hearing_the_same_busy_answer_climb_one_ladder_between_them`). The
  fourth answer is returned whatever it says. **A host busy through every retry is asked once, not
  four times, until it answers anything else** (`Pacing`'s `stayed_busy`; `retries_owed`): the
  library gets `Refused` at once. **A `Retry-After` on the returned answer is still waited on**
  (`cooling`, taken by `reserve`). `CONNECT_WITHIN`/`ANSWER_WITHIN` bound a request.
- **Status read, never raised; bodies capped.** The agent is `http_status_as_error(false)`: 404 =
  `Ok(None)`, other failure = `Error::Refused { status }`. The body is read via `Body::as_reader`
  one byte past the caller's cap (`LARGEST_DOCUMENT`, `LARGEST_PICTURE`, `LARGEST_INDEX`,
  `resonate_eq::LARGEST_PROFILE`); past it = `Error::TooLarge`. The cap is weighed *after* the gzip
  decoder (ureq's `limit` wraps the socket beneath it:
  `a_cap_bounds_the_body_as_it_is_decoded_rather_than_as_it_arrived`). `Client::json` on a
  non-matching body: `Error::Unreadable`.
- **An address is never logged**: a key rides in some queries (Last.fm's `api_key`), so the busy
  retry and an unreadable answer log the host and op alone
  (`the_address_asked_is_never_logged_since_a_key_may_ride_in_its_query`).
- **No plain HTTP.** `https_only` (redirect to plain = `Unreachable`); only tests' loopback servers
  are plain (`Carried::Plain`).
- **`ureq::Error` classified once, into four shapes** (`Error::from_ureq`): status = `Refused`;
  `Io`, timeout, unknown host, connect/proxy/TLS failure = `Unreachable`; `BodyExceedsLimit` =
  `TooLarge`; else `Unreadable`. `From<Error> for resonate_library::Error` drops the host: the
  library ends a pass on `Unreachable`; `TooLarge` is warned, stamped asked like a miss, and counts
  toward no `REFUSALS_THAT_END_A_PASS` (asking again would not shrink the document).
  `into_lyric_error`, `into_eq_error`, `into_listen_error` map onto the lyrics, eq and listen errors;
  a status stays a `Refused { provider, op, status }` on the lyric and eq seams (a 429 from LRCLIB or
  GitHub can be backed off from), only `Unreadable` and `TooLarge` read as `Unreadable`
  (`the_library_and_the_lyric_crate_each_read_the_error_in_their_own_vocabulary`).
- **Queries are escaped once, in `query.rs`** (`escape_query`, `lucene_quoted`, `Params`): an
  ampersand or quote in a title reaches a service as words, not syntax.

## MusicBrainz

Searches answer candidates; the strict taking rule lives in `enrich.rs`. `Wording::Phrase`/
`Wording::Words` = Lucene phrases / loose `dismax`; the `a_*_query_names_only_what_was_asked` tests
pin each byte.

- **A query names only what the ask carries.** A release query carries no track count or date (the
  library weighs both; naming them hides the pressing one track wider); artist by `arid:` where its
  id is known. A release group is searched under `releasegroup:`/`firstreleasedate:` where the
  release index spells `release`/`date` (an unknown Lucene field matches nothing rather than
  failing).
- **A release is asked whole in one request** (`RELEASE_INCLUDES`), mapped by
  `ReleaseDoc::into_release`. `stated` drops `[no label]`, `[none]`; a track's credit is kept as
  `ReleaseTrack::artist` only if it differs from the release's `credited_as`; non-mbid `id` =
  `Error::Unreadable`.
- **A recording is asked three ways through one document**: mbid; ISRC (`/isrc/<code>`;
  `ISRC_INCLUDES` omit release-groups, which that endpoint answers 400 to; one ISRC names every take
  released under it, telling them apart is the caller's); search. **A release's track keeps every
  code its recording is registered under** (`ReleaseTrack::isrcs`, through `codes`, which drops what
  `Isrc::new` will not hold). The search duration window `LENGTH_MAY_DIFFER_BY_MS` is wider than the
  five seconds `enrich.rs` accepts (service gives the neighbourhood, library decides inside).
- **The listener's words** (`find_songs`, the window's search for a song the catalog lacks) are
  asked `SONGS_FOUND_AT_MOST` (100) at a time, since the library ranks what comes back by the
  releases each recording is on and a title many artists recorded leads with covers in any smaller
  slice (*creep* answered 25 at a time left Radiohead out). A hundred recordings with their release
  lists run to a megabyte or more, so `songs_found` reads under `LARGEST_SONG_SEARCH` (16 MiB), not
  `LARGEST_DOCUMENT`. **A query names no field of a release**: `status:`, `primarytype:`, `date:` and
  the like narrow the `releases` listed on each recording to the matching ones (`status:official
  primarytype:album` cut *Creep* from 191 releases to 7), which is the signal the ranking reads.
  **A hundred of hundreds of equal scores is a different hundred each time**, so the plain-words
  coded search adds an optional `tag:*`, a field of the recording: the recordings people have
  tagged are the ones they know (`a_title_many_artists_recorded_and_a_typo_of_one_find_the_original_first`,
  live). `find_songs` is `found_for` over an `ask` closure, tested offline over
  canned answers. Words are split by `resonate_core::words_of_a_name`, so *don't* is sent as
  *dont*. The order of asking:
  1. **Words read as a title by an artist are asked as that first, and taken only where an answer
     bears the reading out** (`songs_by_search`): the artist is required (each word of
     `SPELT_LOOSELY_FROM` letters or more spelt loosely), the title only ranks. Asked first among
     recordings naming an ISRC (`+isrc:*`, `Coded::Required`: MusicBrainz scores every recording of
     a title alike, so uncoded answers lead with compilations and bootlegs), then without; taken
     only where one recording is `ByArtist::answered_by` (credits the typed artist exactly or
     `spelt_alike`, a leading *the* aside, and names the typed title). Else the plain way below, and
     what the reading's artist sang is kept after that answer (*stand by me* is no song *stand* by
     an artist *me*).
  2. **Plain words are asked as an artist's name and among coded recordings**
     (`songs_credited_search`, then `songs_coded_search`), the coded answer kept where one recording
     holds every word in its title or credit (`answers_every_word`, `Spelt::AsTyped`); **else asked
     again with words of `SPELT_LOOSELY_FROM` letters or more spelt loosely** (`Spelt::Loosely`,
     `w~`); else the loose dismax words (`songs_search`).
  **Every word of the coded search is required in either title or credit**, one
  `+(recording:word artist:word)` per word, with the whole title phrase boosted. Grouping all
  title words and all artist words under one required OR admitted any single word, letting
  *Morning After Dark* search tens of thousands of partial matches and lose its original before
  ranking. Fuzzy words keep the same per-word requirements.
  The order of the answer is not its rank: the library ranks. **`find_albums` asks the same two ways
  of `/release-group/`** (`albums_credited_search`, then `albums_search`, each
  `ALBUMS_FOUND_AT_MOST`), reading `primary-type`, `secondary-types`, `first-release-date` into an
  `AlbumMatch`; the library decides which are albums.
- **A search answer is read for where each recording sits.** The index spells a medium's track list
  `track` (lookup: `tracks`) with no `position`, so `placed` falls back to `track-offset` + 1 (checked: an offset a position cannot hold passes its
  medium over, `a_track_offset_past_what_a_position_holds_passes_its_medium_over`);
  `isrcs` pass the same filter, so a search-identified track learns its code with no second request.
- **A recording is placed, a release group counted; neither answer is the other's.**
  `/recording?inc=media` answers only the medium the recording is *on*; its `track-count` is
  deliberately unread. `/release-group?inc=media` returns every medium of every release, so
  `counted` sums them into `GroupRelease::track_count`, which `closest_release` needs.
- **An artist's release groups are browsed, not searched; paged, capped.** `release_groups_of`
  browses narrowed to `DISCOGRAPHY_KINDS`, `BROWSE_PAGE` per page up to `GROUPS_AT_MOST`; the rest
  is `Discography::unread` (a `from` reads the next stretch). Secondary types stay the library's
  `worth_keeping` alone; this crate keeps every group handed.
  The look for new releases asks it once an artist (`library.md`'s *New releases*), and a test
  serves it over loopback (`an_artists_release_groups_are_browsed_whole_with_each_first_release_date`,
  `a_metered_connection_or_one_switched_off_asks_nothing_of_an_artists_release_groups`) through the
  test-only `Client::answering_at`, which points every host at the server.
- **A group's songs come off its official pressings, one request** (`releases_of_group`, at most
  `PRESSINGS_READ`; unmappable pressing left out). The browse caps a page at 500 tracks, so a box
  set answers fewer pressings, never none. Which pressing speaks for the group: the library's
  (`songs::pressing_of`).
- **An artist's pressings: browsed a page at a time, every group at once** (`releases_of_artist`:
  `/release?artist=…&status=official&type=album|ep|single`, 100 asked per page). The service cuts a
  page with recordings at about 500 tracks, so a page holds what fits (The Beatles' 2 217 releases
  in 28); `ArtistPressings` carries `credited` (`release-count`) and `read_to`, counted from the
  offset before unmappable releases are dropped, so the next page starts where this ended.
- **A page is looked up for the artist MusicBrainz files it under** (`artist_at`:
  `/url?resource=<page>&inc=artist-rels`, page escaped whole). Unknown page = 404 = `None`; filed
  under two artists names neither (`LinkedUrlDoc::the_artist`). Which page spelling to ask: the
  library's (`ArtistLink::pages`).
- **Artist profile, genres, links: one request.** `genres` = tags with positive count, heaviest
  first. `aliases` keep each spelling once by `folded` form, dropping any folding to the billed
  name. `links` carry every relation's URL once, under the first relation naming it (MusicBrainz
  lists one URL under several types; `a_url_listed_under_two_relations_is_linked_once_under_the_first`);
  `resonate_library::portrait_urls` walks the `Relation::Image` ones.

## Covers and portraits

**The front is asked at the largest thumbnail, then as uploaded, then under the cap.**
`coverart::front` asks `/<kind>/<mbid>/front-1200`, where that is a 404 `/<kind>/<mbid>/front`, and
only where the original is `Error::TooLarge` (past `LARGEST_PICTURE`, 8 MiB) `/<kind>/<mbid>/front-500`
(`fronts_of`, walked by `front_among`), first for the release and then for its group (the archive
redirects to the image: no index first). 1200 px is asked because the phones draw a cover across a
whole screen and a high-density desktop at twice its points, where 500 px was visibly soft; the
original is not asked first because it is often several megabytes and sometimes past the cap. The
Internet Archive derives the 250, 500 and 1200 thumbnails hours after an upload, and until then
only the original is served; a 404 is a settled miss that `land_cover` stamps for
`COVERS_ASKED_AGAIN_AFTER`, so a new cover asked for at 1200 alone would stay missing for a month.
A 404 as uploaded means no front at all, so a release without one still costs two requests, never
three (`a_release_with_no_front_costs_two_requests_and_never_a_third`); a thumbnail past the cap is
passed over like a miss, any other failure ends the walk. Bytes
sniffed by `ImageFormat::sniff`: no picture = `Error::Unreadable`. Paced at
`COVER_ARCHIVE_INTERVAL` (100 ms).

**A search result's sleeve is the 250 px thumbnail, nothing larger** (`Online::thumbnail`,
`coverart::thumbnail`, `thumbnail_of`): `/release/<mbid>/front-250`, then
`/release-group/<mbid>/front-250`, each asked only where its id is known, a thumbnail past the cap
passed over like a miss. It is drawn at a row's or a shelf card's size and never kept, so the larger
fronts would cost a search's dozen covers megabytes for nothing; a cover uploaded within hours has
no thumbnail yet and reads as none until the next launch. The phones ask it through
`online_cover` (`ios.md`'s *The Search tab*).

`Reference::portrait` takes `&[Link]`, walking until one answers: every `image` relation (Commons;
all tried, the first may be a shop's photograph), Wikidata, Wikipedia, Apple Music, Spotify,
Deezer, SoundCloud. A link to any source counts toward `may_be_pictured`, so a catalog enriched
before a source joined is asked again by `look_again_for_portraits`.

- **A refusal under 500 is a miss** (`passed_over_when_refused`): a taken-down page or a CDN not
  serving a region is a fact about that link. 429 is no miss, leaving the artist asked again.
- **A failing source does not end the walk.** `Walk::tried` keeps the first other failure, asks the
  next source; only if nothing answers is it what the library is told (`Walk::ended`).
  `Unreachable` alone ends the walk.
- **Commons alone, scaled by the server.** `commons::named` reads `File:` page, `index.php?title=`,
  `Special:FilePath/`, `upload.wikimedia.org` shapes; `commons::scaled` writes
  `Special:FilePath/<name>?width=` at `PORTRAIT_WIDTH`; other URLs: `None`. **A portrait in a format
  `ImageFormat::sniff` cannot read is a miss** and counts toward nothing in the artist's refusal
  count (`commons::drawable`). `commons::file_path` does not escape (a URL's name is already
  escaped).
- **Wikidata where no image relation is held.** The document is narrowed to `P18` by name; the
  entities map is std's `HashMap` (keys come off a network). `wikidata::entity` refuses anything not
  `Q` + digits. **A claim's rank is weighed**: `preferred`, then `normal`, never `deprecated`. The
  answered file name goes through `query::escape_query` into a path.
- **A Wikipedia article leads to its entity** by `wbgetentities` on `Host::Wikidata` with the
  sitelink; `wikipedia::page` reads the language off the host (mobile `m.` passed over, `zh-yue`
  written `zh_yue`) and the title off `/wiki/`. **An English Wikipedia article also supplies a short
  artist summary**: `Reference::artist_biography` (`wikipedia::summary` on `Host::Wikipedia` under
  `LookupOp::Biography`, `/api/rest_v1/page/summary/<title>`) reads `SummaryDoc::extract` and passes
  over disambiguation pages (`a_wikipedia_summary_reads_its_extract_and_skips_disambiguation_pages`).
- **Apple Music: the artist's own picture off the page MusicBrainz links**, `og:image` read by
  `shared.rs`; `squared` asks mzstatic for a centred square crop. **A sleeve is no portrait**:
  `squared` takes only a picture in an `AMCArtistImages…` or `Features…` bucket or named
  `pr_source`.
- **Spotify, SoundCloud: the artist's page on the service**, `og:image`, taken only if an *artist*
  image (`i.scdn.co/image/ab676161…`, a sleeve being `ab67616d…`; an `avatars-…` file on
  `sndcdn.com`).
- **Deezer, by the link MusicBrainz holds**; public API, no key; no search by name. **Its
  placeholder is no picture**: a hash segment of `NOTHING_HASHED` and the `DataException` document
  for an unknown number are misses. Deezer comes late: its picture CDN answers 403 on some networks.
- Picture hosts checked by `shared::on_host`: https; host = what stands before the first `/`, `?`,
  `#` or backslash; letters, digits, `-`, `.` only.

## Links to a song, an album and a stream

- **`Reference::streamed_at` = `deezer::streamed`**, for a share the catalog holds no link for: by
  ISRC where there is one, else (also on an unknown ISRC's `DataException`) a plain-words search of
  artist + title (needs a non-blank artist). A hit needs title and artist folding to the asked ones
  through `folded_letters` and length within `LENGTHS_AGREE_WITHIN` where both known; only a
  `https://www.deezer.com/` link is answered.
- **`Reference::song_linked` = `linked::named_at`**: what a pasted link names (ISRCs, length, title,
  artist as `LinkNames`); weighing is `Library::follow_link` (`library.md`). A Deezer track is asked
  of Deezer's API. **Every other service is read through song.link's page, not its API** (which
  answers keyless requests `401 PUBLIC_API_ACCESS_DEPRECATED`): `page_data` cuts the `__NEXT_DATA__`
  JSON out of the page at `SongLink::page`; `Song::read` takes an `entityData` only of `type`
  `song`. The page names no ISRC for Apple Music or YouTube, so its `deezer|song|<n>` twin is asked
  whenever there is one, its code added after the page's. A page naming no code still names title
  and artist (how a YouTube upload is found); only one naming neither a code nor both names is
  nothing.
- **`Reference::album_linked` = `linked::album_named_at`**, answering `AlbumNames` (the `Barcode`s)
  via album.link's page under the same `Host::SongLink` pace; `releases_by_barcode` searches the
  release index's `barcode` under every leading-zero spelling (`Barcode::spellings`; UPC-A as twelve
  digits or EAN as thirteen). The Deezer twin's `upc` is added unless the same code a leading zero
  apart. The library weighs the barcode, not the score (`Library::follow_album_link`); a MusicBrainz
  link asks neither.
- **`Reference::artist_linked` = the name Deezer's `/artist/<n>` bills**, from the `ArtistDoc` a
  portrait uses; a MusicBrainz artist link asks nothing, its id in hand
  (`an_artist_page_names_the_artist_it_is_of_and_an_empty_answer_names_nobody`).
- **`Reference::playlist_linked` reads a playlist's songs without a request a song.**
  - Deezer: `/playlist/<n>` gives the title and first tracks inline; `/playlist/<n>/tracks` pages of
    `PLAYLIST_SONGS_A_PAGE` follow until `nb_tracks` or `PLAYLIST_SONGS_AT_MOST` (1 000).
  - ListenBrainz: `/1/playlist/<mbid>`'s JSPF, each recording read off an `identifier` naming
    `musicbrainz.org/recording/<mbid>`.
  - Spotify: the public `/embed/playlist/<id>` page, whose `__NEXT_DATA__` (`shared::next_data`)
    holds `name` and a `trackList` of title, `subtitle` (artists as billed) and milliseconds; no
    ISRC; at most what Spotify puts on the embed (fifty to a hundred), with no continuation and no
    keyless route past it (its Web API wants a registered client: *A Spotify account* below). A
    signed-in account asks the Web API first; only what it refuses to list (`403`) falls to this page.
  - TIDAL (`Host::TidalEmbed`, the others' pace): the public `embed.tidal.com/playlists/<uuid>` page,
    asked with no login, key or token (`tidal.com/playlist/<uuid>` itself is a shell that holds only
    the name). The page is server-rendered markup, not JSON: the name is the anchor in
    `h1.media-album`, each song a `<list-item product-type="track">` whose `slot="title"` span is the
    title, `slot="artist"` anchors the artists (joined `, `, as billed) and `slot="duration"` a clock
    (`youtube::clock`); an item of another `product-type`, or with no title or no artist, is passed
    over, and `shared::unescaped` reads the page's escapes (`&#39;`, `&quot;`). The page's
    `tidalMediaSessionMetadata` script lists previews, not the playlist, and is not read. The embed
    lists the first fifty songs and offers no continuation, and TIDAL's OpenAPI wants a registered
    client or the listener's sign-in (`providers.md`), which a pasted link never asks for. **The embed
    names no ISRC, but each item's `product-id` is the track**: `Embed::coded_by` asks
    `tidal.com/track/<id>` (`Host::Tidal`, the others' pace) for each song and reads the `isrcCode`
    of the page's `MusicRecording` JSON-LD (`isrc_in`, schema.org structured data, not the app
    bundle), so `follow_names` tries the catalog's ISRC first and the strict search after. This is
    the one playlist read that asks a request a song; it costs what the strict search's own
    per-song MusicBrainz request costs and saves it for a song held or found by code. A song page
    that fails (any error but `Offline`, which ends the read) stops the asking and the remaining
    songs go uncoded to the strict search; one with no code is passed over
    (`a_track_page_names_its_isrc_in_its_structured_data_and_nothing_else_does`,
    `each_song_of_the_embed_page_keeps_the_track_it_is`,
    `a_tidal_playlist_names_its_title_and_each_song_by_its_title_artists_and_length`,
    `a_link_to_a_tidal_playlist_names_its_songs_off_the_public_embed_page`, live, which asks that
    most songs name a code). **Every scraped page (Spotify's embed, TIDAL's, Apple's) reads at most
    `PLAYLIST_SONGS_AT_MOST` songs**, so a page of fifty thousand items asks TIDAL for a thousand
    song pages and no more
    (`a_page_of_fifty_thousand_items_stops_at_the_most_a_playlist_is_read_to`).
  - Apple Music: the public `/<storefront>/playlist/<id>` page (`apple::playlist_named`), whose
    `serialized-server-data` script holds sections by `itemKind`: `containerDetailHeaderLockup`
    `title` is the name, each `trackLockup` a song (a `contentDescriptor` kind other than `song`
    passed over); no ISRC, no continuation in the page's data and no keyless route past it (Apple's
    catalog API wants a developer token) (`a_link_to_an_apple_music_playlist_names_its_songs_off_the_public_page`,
    live).
  - YouTube (`Host::Youtube`, the others' pace): the public `/playlist?list=<id>` page's
    `ytInitialData`, name at `metadata.playlistMetadataRenderer.title`; the whole document is walked
    for entries (`uploads_in`) since the layout moves: a `lockupViewModel` of
    `LOCKUP_CONTENT_TYPE_VIDEO` or the older `playlistVideoRenderer`, each a `ListedSong::Uploaded`;
    the page holds the first hundred. **The rest is asked of the page's own continuation**: the
    `continuationCommand` token sitting beside the rows in their array (`token_after`; the
    section-level continuation elsewhere in the page is a different list and is not taken) is posted
    as JSON to `/youtubei/v1/browse?key=` with the `INNERTUBE_API_KEY` and
    `INNERTUBE_CONTEXT_CLIENT_VERSION` the page itself carries (`Asking::read`, each cut to the
    characters a key or a version holds), a `WEB` client and no other identity, under
    `LARGEST_CONTINUATION` since the answer echoes the page. Only the answer's
    `onResponseReceivedActions` is read (`continuation_read`), each answer adding its uploads and
    naming the next token, until none, a token already asked, an answer adding nothing, an error
    (a failed continuation keeps what was read; `Offline` alone fails the read) or
    `UPLOADS_AT_MOST` (1 000). An upload names no ISRC
    (`a_page_holding_more_than_it_lists_names_the_continuation_beside_its_uploads_and_how_to_ask`,
    `a_continuation_adds_its_uploads_once_and_names_the_next_only_where_it_has_one`,
    `a_youtube_playlist_names_its_title_and_each_upload_by_its_title_channel_and_length`,
    `a_link_to_a_youtube_playlist_names_its_uploads_off_the_public_page`, live, a playlist of over a
    hundred).
  A playlist with no title names nothing.
- **`Reference::profile_linked` reads a public Deezer profile keylessly** (`deezer::profile_named`):
  `/user/<id>` for the name (none: private or unknown, nothing named), then `/user/<id>/playlists`
  pages of `PROFILE_PLAYLISTS_A_PAGE` until no `next`, at most `PROFILE_PLAYLISTS_AT_MOST` (500),
  keeping those whose `creator.id` is the profile's or that are its `is_loved_track` playlist; a
  playlist it only follows is not its own
  (`a_profile_offers_the_playlists_it_made_and_its_loved_tracks_and_none_it_only_follows`, live:
  `a_public_deezer_profile_names_the_playlists_it_made_and_its_loved_tracks`).

## A Spotify account

`spotify_account.rs` is what a listener signed in to with an app they registered at
developer.spotify.com reads; it is not a provider (it obtains no media) and adds nothing a want
does not already do. **No client ID, or no refresh token, is no account: nothing is offered and
nothing asked** (`no_account_asks_nothing_of_the_api_and_a_pasted_link_keeps_its_public_page`).

- **`Online::with_spotify` takes a `SpotifyAccount`, which reads a `SpotifyGrants` before every
  question**, so a sign-in, a sign-out or a second process's write is heard at the next read. A
  grant's refresh token that differs from the one given and the one rotated to starts a new
  session; `SpotifyGrant`, `SpotifySignedIn` and `SpotifyAuthorizing` print no secret.
- **The sign-in is PKCE over one loopback redirect** (`SpotifySignIn`): `authorizing` binds
  `SPOTIFY_REDIRECT` (`http://127.0.0.1:43879/spotify`, one fixed address every device registers
  once: Spotify refuses `localhost` and wants an exact match, and a bound port that is taken is
  `SpotifySignInError::NoPlaceToComeBack` before anything is asked), writes the `authorize` address
  (`S256` challenge, a fresh `state`, `SCOPES`: `playlist-read-private playlist-read-collaborative
  playlist-modify-private playlist-modify-public user-library-read user-library-modify
  user-follow-read user-follow-modify user-top-read user-read-recently-played
  user-read-playback-state user-modify-playback-state user-read-playback-position`, what playback and
  the library's writes need: `a_sign_in_asks_for_every_scope_playback_and_the_library_need`), and `authorized` answers the browser's one request and posts the code with its
  verifier to `/api/token` (no secret, no `Authorization`). A request of any other path or `state` is
  answered and waited past, so another page cannot end or feed the sign-in
  (`a_sign_in_asks_with_pkce_catches_the_redirect_and_keeps_the_refresh_token`). **No socket holds
  the redirect back**: every connection is read without blocking, each head given
  `A_REQUEST_ARRIVES_WITHIN` (2 s) over all to be whole, at most `REQUESTS_HEARD_AT_ONCE` (8) at once
  (the oldest let go for a new one), all read again every `LOOKED_AT_EVERY` beside the cancel and the
  lapse, so a local process or a browser's idle pre-opened socket delays the redirect by no more
  than one look (`sockets_that_say_nothing_never_hold_the_redirect_back`). A cancel is heard
  within `LOOKED_AT_EVERY`; `A_SIGN_IN_LAPSES_AFTER` (10 min) of silence is `Lapsed`, `error=` with
  the right state `Denied`
  (`a_sign_in_refused_cancelled_or_left_alone_ends_with_no_token`).
- **A rotated refresh token is handed back** (`SpotifyGrants::renewed`): PKCE's refresh answers a new
  one, so it is used from then on whatever the settings still say. The access token is kept for its
  `expires_in` less `RENEWED_BEFORE_IT_LAPSES`; a `401` lapses it and asks once more
  (`a_token_is_renewed_once_when_refused_and_a_rotated_one_handed_back`). A refresh Spotify refuses
  (`invalid_grant`, also what a token past its six months gets) is `Refused` under
  `LookupOp::SpotifyAccount`, which is how a front end says to sign in again
  (`a_refresh_token_refused_is_said_as_the_accounts_refusal`). The token's host is no enrichment and
  a sign-in goes through a metered connection; a *read* is, so `access` weighs the API host's gate
  before refreshing (`a_switch_off_or_a_metered_connection_sends_nothing`).
- **`SpotifyAccount::bearing` hands a token out with the scopes it carries** as plain text: the
  token answer's `scope`, kept in the session and, where a later answer names none, the ones last
  named stand (`the_scopes_a_refresh_grants_are_handed_out_with_the_token`,
  `an_answer_naming_no_scopes_keeps_the_ones_last_named`). `resonate-online` does not reach
  `resonate-providers`, so the binary's `SpotifyBearer` (`spotify_bearer.rs`) is the `Bearer` over it:
  no account is `Unbearing::SignedOut`, a refused refresh `Lapsed`, anything else `Unreached`,
  logged (`a_refused_refresh_is_a_lapsed_bearer_and_no_client_is_none`); `Bearer::refused` is
  `SpotifyAccount::lapse`, which drops the access token only while it is the one refused, so a
  token renewed meanwhile is kept (`a_lapse_of_a_token_already_replaced_leaves_the_new_one`).
  An answer that never names `scope` leaves the scopes empty, which means granted nothing, not unknown: reads never check scopes, so browsing works and a write says to sign in again
  (`a_refresh_that_names_no_scope_still_hands_out_its_token_with_nothing_granted`). Only a `400` or
  `401` of the token endpoint is `Lapsed`; a `429` or any other refusal is `Unreached`.
  `online::spotify_bearer` is `None` with no client ID. An account signed in before the scopes
  widened holds a refresh token granting the old three: its `Granted` lacks the new ones, and each
  caller says *sign in again* rather than meeting a bare 403.

- **`Reference::profile_linked(ProfileLink::SpotifyAccount)` names the account** (`/me`'s
  `display_name`, else its `id`) with the liked songs first (`PlaylistLink::SpotifyLiked`,
  `https://open.spotify.com/collection/tracks`), then every playlist `/me/playlists` lists, owned or
  followed, private included, up to `PLAYLISTS_READ_AT_MOST`
  (`a_signed_in_account_offers_its_liked_songs_and_every_playlist_it_lists`).
- **A list is read whole, page by page, each song as `ListedSong::Named` with its ISRC**:
  `/playlists/<id>/items` (`item`, the older `track` beside it) and `/me/tracks`, `ASKED_A_PAGE` (50)
  at a time up to `SONGS_READ_AT_MOST`; an episode, a gap and a local file's missing code are passed
  over or left to the strict search. **A page that fails part way fails the read**, so mirroring never
  acts on half a list (`a_page_failing_part_way_fails_the_read_rather_than_answering_a_short_list`).
- **What Spotify's Web API allows a listener's own app, as read in November 2026.** A registered app
  stays in *development mode* unless its owner is an organisation with 250 000 monthly listeners; its
  owner needs Premium, and at most five allow-listed accounts may sign in. There
  `GET /playlists/<id>/items` answers `403` unless the account owns or collaborates on the playlist,
  so **a followed playlist falls to the public page** (`Online::spotify_playlist`: at most what the
  embed holds, no ISRC, each song to the strict search; a private one someone else owns is unread),
  and an app with extended quota reads it whole unchanged
  (`a_playlist_the_api_will_not_list_is_read_off_the_public_page_with_no_token`). `external_ids` was
  removed from a track in February 2026 and restored in March. No request has been made of the real
  service (`docs/BLOCKED.md`); the fixtures (`spotify_*.json`) are written from the published
  reference and `a_signed_in_spotify_account_names_its_playlists_and_its_liked_songs_with_their_isrcs`
  is the live test, under `RESONATE_ONLINE_TESTS`, `RESONATE_SPOTIFY_CLIENT_ID` and
  `RESONATE_SPOTIFY_TOKEN_FILE`.

## ListenBrainz

- **What was heard is posted as JSON under the listener's token, nothing else about them.**
  `ListenBrainz` is the `Scrobbler` handed to the library's `submit_listens`.
  `Posted::authorization` is the one header a body carries that others leave `None`; `listen_type` =
  `single` for one, `import` for several. A listen's moment is when it *began* (`listens.began`);
  `media_player`, `submission_client` and its version name this build. `status` other than `ok` =
  `Unreadable`; an HTTP status = `Refused` (the library tells a malformed batch, 400, from a refused
  token, 401, by it). **What is playing is told as it starts**: `Scrobbler::playing_now` posts a
  `playing_now` listen with no `listened_at`, shown by the service, never counted.
- **A favourite is a love; a token is asked who holds it.** `Scrobbler::love` posts `score` 1, or 0
  for `Love::TakenBack`; a track with no recording MBID is never told. `Library::tell_loves` weighs
  favourites against `loves_told` per `ListeningService`, telling the difference either way, at most
  `LOVES_TOLD_AT_ONCE` per call. A love refused with any 4xx but 401, 403, 408, 429 is noted told so
  it cannot block the rest; any other failure returns at once, the love asked again. A favourite is
  a state: every one held when a token is first given is told. `Scrobbler::token_held` asks
  `validate-token` via `Client::json_as` (the one GET carrying an `Authorization`), answering
  `TokenHeld::By` the user, or `Unknown` (also for 400, 401, 403).
- **The binary's half is a thread per configured service, following the file.** `submitting.rs`
  starts one `resonate-submit` lane per configured service in `LANES` for the window and every
  playing command, each a thread of its own with its own `Telling`, so a slow or stalled Last.fm
  holds back nothing told to ListenBrainz
  (`a_stalled_lastfm_leaves_listenbrainz_told_what_was_heard`), and a refused session only its own
  lane. While any service is unconfigured and a settings file path exists, one watcher thread checks
  it every `UNCONFIGURED_LOOKED_AT_EVERY` (10 s) and spawns that service's lane once an account
  appears; a lane whose account later disappears backs off to `UNCONFIGURED_LOOKED_AT_EVERY`.
  Dropping `Submitting` drops the one sender every lane and watcher waits on, ending them all. After `FIRST_AFTER`, then every `SUBMITTED_EVERY`, a lane asks `Library::submit_listens`,
  doubling the wait per failure up to `WAITED_AT_MOST`; loves have their own `Pace`. A round
  another process is telling (`Error::AlreadySubmitting`, `library.md`) waits its turn without
  backing off (`a_round_another_process_is_submitting_waits_its_turn_without_backing_off`). Every
  `PLAYING_LOOKED_AT_EVERY` a lane tells a new row via `Library::billed_as` as playing now: once
  per row, not while paused, never for a file the catalog names nothing for; `lapses` tells again
  after a resume, a repeat or a seek back; playing now has a `Pace` of its own with no wait, so a
  failure backs it off as one of listens does
  (`what_is_playing_is_told_at_once_until_the_service_fails_and_then_backs_off`). Each lane follows
  the file as `Followed` does (`config::submitting_in` reads `online`, `listenbrainz-token` and the
  three `lastfm-` keys into `Accounts`, `Account::of` taking its service's); a client is built once
  per account. A 401 or 403 to listens or loves (`TOKEN_REFUSED`) holds that token back until the
  file names another. A lane is `lane`, handed its account, its client and what plays as boxed
  closures, so a test drives two with fake services.

- **A listener's history is read back, a thousand at a time** (`history.rs`, `ListenBrainzHistory`,
  `LookupOp::History`): `GET /1/user/<user>/listens?count=1000`, then, until a page is short, `max_ts`
  one past the earliest `listened_at` of a full page, since `max_ts` is exclusive and a bulk import
  puts more listens in one second than a page holds. The listens of that second the page held are
  kept (`Edge`) and passed over once each on the next page
  (`listens_sharing_the_second_a_full_page_ends_on_are_read_once_each_from_the_next`); a full page
  all of the one second it was asked to include moves on past it
  (`a_full_page_all_of_one_second_moves_on_past_it_rather_than_asking_it_again`). Each listen's recording MBID is
  `additional_info.recording_mbid`, else `mbid_mapping.recording_mbid`, its length `duration_ms`; a
  listen naming no title or artist is passed over. Public: no token is sent, the user being named
  (`a_page_of_listenbrainz_listens_names_each_song_and_where_the_next_page_starts`). **A stamp the
  clock cannot hold is passed over, never a panic**: a listen or a Last.fm scrobble whose seconds
  overflow `SystemTime` is left out and the rest of the page read, and the next page's `max_ts`
  saturates rather than overflowing
  (`a_listen_stamped_past_what_the_clock_holds_is_passed_over_and_the_rest_are_read`,
  `a_full_page_stamped_past_the_clock_moves_on_rather_than_overflowing`,
  `a_scrobble_stamped_past_what_the_clock_holds_is_passed_over_and_the_rest_are_read`). A
  `listened_at` that is not a whole non-negative number (below zero, a fraction, text, absent) is read
  as no stamp, passed over with a `tracing` line and left out of the page's earliest second, so the rest
  of the page is read (`a_listen_stamped_below_zero_or_with_a_fraction_is_passed_over_and_the_rest_are_read`).

## Last.fm

- **A listener's history is read back, two hundred a page** (`LastfmHistory`):
  `user.getrecenttracks` (unsigned, the application's key, `format=json`) by page number until
  `@attr.totalPages`; the track playing now carries no `date` and is passed over, and an empty
  `mbid` is none. An error in the answer is `Refused`
  (`a_page_of_lastfm_scrobbles_leaves_out_the_song_playing_now_and_names_the_next_page`).

- **What was heard is scrobbled under a session the listener signed in for, signed by an
  application the listener registered.** `LastFm` is the second `Scrobbler`
  (`ListeningService::LastFm`; the catalog's `submissions` and `loves_told` rows are per service).
  Every call is a form POST to `Host::LastFm`: `api_sig` = MD5 of every field but `format`, sorted
  by name, written name then value, then the application's secret (`Fields::signature`),
  `format=json` after. `track.scrobble` one request per batch of at most `SCROBBLED_AT_ONCE` (50), the size `LastFm` answers `Scrobbler::at_once`, so the library marks the mark after each request, each listen numbered
  (`artist[i]`, `track[i]`, `timestamp[i]` when it began, …); `track.updateNowPlaying` for what
  plays; `user.getInfo` answers who holds the session. An error in the answer is read by its code
  (`refused`): invalid session, key or authentication = `Refused` 401 (the submitter holds that
  session back), rate limit 429, service down 503, the rest unreadable. **A favourite is loved there
  by its names**: `Library::tell_loves` hands each `Scrobbler::love` a `Loved`: the recording and the
  `LovedNames` (title, artist) of the catalog track carrying it (`THE_NAMES_OF_A_RECORDING`).
  Last.fm signs `track.love`/`track.unlove` with `artist` and `track`; a recording no track names any
  more is told nothing and marked told. ListenBrainz reads the recording alone.
- **A session is allowed on Last.fm's own page; no password reaches Resonate.**
  `resonate_online::approval_asked` signs `auth.getToken` under the listener's key and secret and
  answers a `LastfmApproving`: the page `https://www.last.fm/api/auth/?api_key=<key>&token=<token>`
  and `approved(cancelled)`, which signs `auth.getSession` with the token every `ASKED_EVERY` (3 s),
  error 14 (not yet authorised) meaning keep waiting, until a session, a cancel or
  `A_SIGN_IN_LAPSES_AFTER` (Spotify's ten minutes; `Ok(None)` for both). No callback address is
  involved, so the browser need not be on the same machine (`resonate lastfm` prints the address,
  tries to open it and waits, so it works over SSH). The token lasts sixty minutes on Last.fm's side and
  Resonate stops waiting well before. `auth.getMobileSession` (a password in Resonate) is gone, and
  **the application stays the listener's own**: no key or secret ships with Resonate, a built-in one
  having been declined. The session key alone is stored
  (`lastfm-session`); `--forget` clears it. The window asks it through `Scrobblers::lastfm_approval`
  (a `LastfmSignIn` of key and secret in, a `LastfmApproval` out), which the binary's `ByToken`
  answers with `lastfm_approval`. These types, `lastfm::Application`,
  `lastfm::Session` and the window's `settings::Online` print no secret in `Debug`
  (`<withheld>` for every token, password and secret:
  `an_application_and_a_session_print_neither_secret_nor_session_key`,
  `the_online_settings_print_no_secret`).

## Lyrics: LRCLIB and Better Lyrics, scored per song

- **Each song is asked of both services and the best answer kept** (`lyrics::told`). LRCLIB is
  asked first (`Service::ASKED_IN_TURN`), Better Lyrics after unless the first already scores
  `Score::BEST`. `Score` orders what a set gives, read off the set itself: `Detail` (unsynced,
  lines, words), then two singers over one, then sheet-given ends; a tie keeps the earlier service
  (`two_singers_word_by_word_outscore_one_and_words_outscore_lines`). A service that fails is
  logged and the next asked; the failure is returned only where nobody answered.
- **`OnlineLyrics` reads what the catalog kept before asking, and keeps what it is told.** It refuses a
  `Wanted` with no title or artist. `Library::kept_lyrics` is read first, keyed by the `Wanted`'s
  location and `Wanted::span`: a kept row not `KeptLyrics::is_due` answers without a request (its
  words, or nothing for a kept miss); a due one is asked again, the higher `Score` of kept and
  answer going to the pane (`richer`), a failed request falling back to the kept. No library: keeps
  nothing.
- **Window and lookup ask one way**: `lyrics::told` is the whole question, mapped by `OnlineLyrics`
  into a lyric error and by `Reference::lyrics` into the library's. **The kept document names its
  service** (`lyrics::source_of`, `resonate_online::lyric_source_of`): one starting with `<` is
  Better Lyrics' TTML, anything else LRCLIB's.
- **`/get` is exact, `/search` weighed.** 404 on `/get` falls through to `/search`; `pick` takes
  answers that `names` the track and `lasts_about` as long within `LENGTH_MAY_DIFFER_BY`, best by
  `Worded` (synced, plain, wordless, instrumental), then nearest length. An `instrumental` or
  wordless answer is `None`, kept as a miss. `LyricText` = `syncedLyrics` else `plainLyrics` (else
  the lyricsfile's lines), with the answer's `lyricsfile` beside it **only where that document says
  more than its lines** (one written from an LRC times no word and is the LRC again at four times
  the size).
- **A Lyricsfile is read by `resonate-lyrics`** (`lyrics.md`); LRCLIB's answer goes through the same
  `read_lyricsfile`, a kept document is read back through `read_document`, one no longer reading
  falls back to the kept LRC text.
- **Better Lyrics is asked `/getLyrics` by song, artist, album and whole seconds**
  (`betterlyrics::told`); it answers Apple's TTML, word-timed with singers more often than LRCLIB.
  Keyless, it answers only what it has cached: a `401` (uncached, a key wanted) reads as nothing
  known, like a 404, and is kept as a miss. No key is sent or offered. Paced at
  `BETTER_LYRICS_INTERVAL` (4 s; the service allows 15 a window per address, then `429` with
  `Retry-After`). An answer is passed over where its `score` (present on a fresh match only) is
  under `MATCHED_AT_LEAST`, or its `<body dur>` is another length than the track's
  (`LENGTH_MAY_DIFFER_BY`, the reader's). Kept as `LyricText`: the lines as LRC (`lrc_of`, a second
  singer's lines under `[v2: …]`) for search and fallback, and the TTML beside them where it says
  more than its lines.

## Recognising a clip

- **Two services behind `resonate-listen`'s `Recogniser`, asked in order.** `online::recognisers`
  registers `Shazam` wherever `online` is on and `Audd` where `audd-token` holds one (not AcoustID,
  which cannot match a clip: `analysis.md`). `Recognisers::recognise` takes the first that names the
  song; a silent clip goes nowhere (`Error::NothingHeard`); a refusal is a `tracing` record and a
  name in `Recognition::refused`, not the end of the walk.
- **`Client::exchange` is the one loop for GET and POST**, `Posted` body or none. A POST carries
  `Content-Language: en_US`, and `Content-Encoding: gzip` only where `Posted::packed_form` made it.
- **Shazam is asked a signature, never audio.** `Shazam::recognise` posts `signature_of` the clip's
  mono mix (a signature that cannot be written is `Error::Unsigned`, `resonate_listen::Error::Unsigned`
  for a listener, not a silent nothing; one with too few peaks is still not asked) with fresh `uuid` v4 ids, a zeroed location, UTC and this build's agent. Empty `matches`
  = nothing heard. The cover (`coverarthq`) comes from `AppleArtwork` only over https on
  `mzstatic.com` or a subdomain (`shared::on_host`); the song's page only over https on
  `shazam.com`, else `Heard::link` is `None`. The endpoint is undocumented, likeliest to change;
  `shazam_answers_a_clip_it_does_not_know_with_nothing_rather_than_a_refusal` is the live test that
  notices.
- **AudD gets the clip itself, only with a token the listener typed**: mono mix as 16-bit WAVE in
  `multipart/form-data`, refusing a clip past `LARGEST_CLIP`. `status` other than `success` =
  `Refused` with the service's error code; `null` result = nothing heard. `song_link` is kept only
  over https on `lis.tn`.
- **A file nothing else can name is named by ear, where the listener said so.** `ByEar` is a
  `Fingerprints` registered after `AcoustId` wherever `online` is on, answering only while the shared
  `identify-by-sound` switch is on (`Fingerprints::answers`, weighed by
  `Fingerprinters::has_a_source` and `recognise`: a switch off costs no study). It signs a
  twelve-second `resonate_analysis::excerpt` with `Shazam::signed`, then turns what Shazam names into
  recordings: its ISRC via `recordings_of_isrc`, takes within its own `LENGTHS_AGREE_WITHIN` of the
  file's length scored whole, else a `find_recording` phrase search. The pass weighs them as any
  recognition (`Certainty::Nearly`: a name the file never gave is filled, none it gave touched).

## Fixtures and the live test

**Mapping is proved over captured answers; services are reached only on request.**
`tests/fixtures/` holds a captured document per shape, pulled into each module's tests by
`include_str!`, so document-to-model runs on every test run with no network. Captured whole, not
cut down; the AudD ones were written from the service's documentation. `tests/live.rs` is gated on
`RESONATE_ONLINE_TESTS` and shares one client so pacing holds across its tests.

## Mobile composition

Android and iOS compose the same `Online`, LRCLIB and Better Lyrics, AutoEq, ListenBrainz, Last.fm, Shazam, AudD and
network-provider implementations through `resonate-mobile`, over its document catalog. It shares one paced client
for metadata services and follows that client's online gate. It never invents local paths for granted
document URIs or imports the PipeWire capture implementation. Android orchestration, account storage and
cache rules are in `android.md`.

## The binary's half

**`crates/resonate/src/online.rs` is the only file naming `resonate_online`'s types, and has a twin
for the build without it.** Under the feature: `reference` answers an `Online` only where
`Config::is_on(Switch::Online)`; `corrections` = `Corrected::uncorrected()` + an `AutoEq` under the same
condition; `lyricists` = `Lyricists::local_choosing_by_the_locale` + an `OnlineLyrics` (the last two get
the library where there is one); `fingerprinters` and `recognisers` register the printers and
recognisers above. `reference_asked_for` and `corrections_asked_for` = the same two or
`Error::OnlineOff` (the second asks `Corrected::has_a_source`). **An AutoEq answer is kept only once
it reads**: an index naming no device, or a profile `read_profile` makes no correction of (a captive
portal's page), is `Unreadable`, never cached for the index's 30 days or a device's 90. Without the
feature the twins answer `None`, `Error::NoReference`, `Corrected::uncorrected()` and the stubs, so
the binary reads the same names either way. **`reference` hands `Online` to `musicbrainz::layered`**, which puts the kept answers, the local
copy of MusicBrainz and the synced devices before it (`musicbrainz.md`); with `online` off the
reference is those layers alone, and only where a copy is held. All is built over the one `Arc<Client>` in
`online::CLIENT` (made on first use, with `online::YIELDING` holding its yielding
twin): one agent and its connections per process.

A failed optional Deezer twin lookup preserves the names and codes already read from song.link.

## The latest release

`releases.rs` asks GitHub's API (`Host::GitHub`, `api.github.com`, the others' pace and gated like
any lookup, metered included) `/repos/<owner>/<name>/releases/latest` under
`LookupOp::LatestRelease`, with the User-Agent `resonate`. **The repository is named by the build,
never written in the tree**: `Repository::of_this_build` reads `RESONATE_RELEASES` (`owner/name`, held by
`Repository::named`) with `option_env!`, which `release.yml` sets to `github.repository` for every
job, the APK's native library included, so a build from a checkout, the `-git` recipes and the
Flatpak name none and ask nothing (the window and Android's Settings say so; `resonate update` is
`Error::NoReleasesNamed`). A draft or pre-release is no answer (the endpoint
names neither), a page off `https://github.com/` is replaced by the tag's own, a 404 is no release,
and a body that is not a release is `Unreadable`. `Version` orders as semantic versioning does: a
leading `v` and build metadata are dropped, a pre-release sorts below its release, its identifiers
numeric before named and a shorter run first
(`versions_order_as_semantic_versioning_orders_them`,
`the_latest_release_is_asked_of_the_repository_saying_only_what_this_build_is`), and
`Version::outdates_this_build` compares one with `Version::of_this_build`
(`only_a_later_version_outdates_this_build`).

**What was heard is kept and asked again once a day, here, for the desktop and the phones alike**
(`releases/kept.rs`): `KeptRelease::in_folder` names `latest-release` in a data folder (the binary's,
`binary.md`, or the phone's player folder), written as `checked <unix seconds>`, then `latest` and
`page` where a release was heard. `KeptRelease::newer_lately(now, reaching, ask)` answers from the
file until `ASKED_AGAIN_AFTER` (a day) has passed or the clock went back before it, then calls `ask`
and writes what it heard; a failed ask keeps what was heard before and writes nothing, and while
not `reaching` nothing is asked. Only a release whose version `outdates_this_build` is answered.
`KeptRelease::heard_now` writes an answer asked outside the pacing (`resonate update`). The file is
read as untrusted: a stamp no clock holds (`checked_add` refuses it) or a `page` that is not under
`RELEASE_PAGES` (https GitHub) makes the whole file unreadable
(`a_stamp_past_what_a_clock_holds_or_a_page_off_github_is_passed_over`). The file is
a cache: unreadable, it is asked again, and a write that fails is logged and asked again, so it
needs no migration and no error crosses (`the_releases_are_asked_at_most_once_a_day`, against a
server on loopback, `nothing_is_asked_while_offline_and_a_failed_ask_keeps_what_was_heard`,
`a_clock_set_back_past_the_last_ask_asks_again`). The binary's `online::latest_release` (the
`online` switch, `client_for`) and the phones' `newer_release` (the shared client, so the lookup
gate's metered rule holds, `android.md`) are the two callers.

## Public file sharing

`Reference::share_file` is an explicit listener action implemented by 0x0.st (`Host::NullPointer`) anonymous multipart uploads with `secret` for hard-to-guess paths. The client streams at most 512 MiB with a generic filename retaining only an alphanumeric extension, never the local path. Online and metering gates apply before sending. Uploads have a ten-minute deadline, follow no redirects and are never retried automatically, so a lost response does not duplicate a public upload. Only HTTPS file URLs on 0x0.st are accepted, under a 4096-byte response cap. No account or deletion token is kept.

Pacing and retry sleeps are bounded separately from HTTP's deadline. A turn beyond `PACING_WITHIN`
or a Retry-After longer than that ends the call as unreachable with a timed-out cause, preserving
the host cooldown so a later call never asks early. `Client::cancellable` gives a pass its own
cancellation flag without changing the shared online switch; condvar waits and its retry sleeps
check that flag within 250 ms, and so does a request already sent: a cancellable client sends and
reads on a thread of its own (`unless_cancelled`) and leaves it behind, its late answer dropped, so
nothing that joins a cancelled pass waits for a name lookup, a connection (`CONNECT_WITHIN`, 10 s)
or an answer (`ANSWER_WITHIN`, 30 s) (`a_cancel_ends_a_request_whose_answer_never_comes`). Without
it a phone's closing engine held the next one shut for as long as the network hung. A client with
no flag sends on the caller's thread and keeps the whole `ANSWER_WITHIN`.
