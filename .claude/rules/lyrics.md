---
paths:
  - "crates/resonate-lyrics/**/*.rs"
  - "crates/resonate-ui/src/lyrics.rs"
  - "crates/resonate-ui/src/views/lyrics.rs"
  - "crates/resonate-codec/src/sylt.rs"
  - "crates/resonate-core/src/lrc.rs"
  - "crates/resonate-online/src/lrclib.rs"
  - "crates/resonate-online/src/betterlyrics.rs"
  - "crates/resonate-online/src/lyrics.rs"
  - "crates/resonate-library/src/sung.rs"
  - "crates/resonate-mobile/src/lyrics.rs"
  - "crates/resonate/src/tagging.rs"
  - "crates/resonate-ui/src/models/saving_lyrics.rs"
  - "crates/resonate-mobile/src/saving_lyrics.rs"
---

# Lyrics

`resonate-lyrics` holds the vocabulary and the provider seam; `resonate-ui` draws it. It depends on no gpui,
engine or library crate, so it is tested without a window.

## The vocabulary

- **`Lyrics` is flat `LyricLine`s, `Synced` or `Unsynced`.** A line has an optional moment and a `Voice` (two
  only where a timed LRC line names it). `Wanted` is the track a provider is asked about; `carried` is the
  file's own text.
- **`line_at` and `voices_in_play` differ on purpose.** The pane centres on `line_at` (the last passed line, so a
  long instrumental holds its place) and lights `voices_in_play`. Each voice stays lit to its next line or
  `LIT_AT_MOST`, so one singer entering does not put out the other. With neither active the set dims and stays.
- **A synced set may hold untimed asides** (section heads, credits, translations). Each stays after the timed
  line written before it, whatever moment that line is sung at (`placed`), and `Lyrics::stands` gives it that
  line's moment so `passed` stays a partition point. An aside is never lit, read at or waited on
  (`LyricLine::can_be_lit`), never ends its neighbour early, and is not a seek target. A synced set with no
  timed line is refused (`Error::NoLineTimed`).
- **`Credits` are what a sheet says about its own making.** Embedded sets carry them unchecked.
- **A line may carry words**, each with a moment and an end. A word is a byte range of the line
  (`LyricLine::worded`), so there is no second copy to disagree. `Lyrics::detail` (`Unsynced`, `Lines`, `Words`)
  drives the ranking and the pane's badge. `LyricLine::sweep_at` gives the `Sweep`; `Lyrics::within` shifts a
  line onto a cue row's clock.
- **`Sweep::wiped` is the one wipe**, for the desktop's highlight and the phones' `LyricWipe` alike. `Wiped`
  names byte offsets; a caller that indexes otherwise converts them.
- **The desktop sweeps a word-timed line as one `kit::highlighted` text**, coloured by runs alone, so it breaks
  where the unswept line breaks (right-to-left too, `ui.md`'s *Right to left*).
- **A closing mark never wraps alone.** gpui breaks before any non-word character, so `kept_with_its_marks`
  turns the space before that word into a newline (same byte length, so a sweep's offsets hold).
- **The lyrics pane and the listening view draw the same `lyric_sheet`** after the same `follow_the_words`.
  `Presented::OnTheStage` changes only inks, reading side and edges.
- **A synced line goes out once sung.** Sheets carry starts, so `span_of` guesses a length from the letters
  (`SUNG_PER_LETTER`, clamped to `SUNG_AT_LEAST`..`LIT_AT_MOST`). It goes out only where the next line is at
  least `A_BREATH_AT_LEAST` later, else it stays lit to that line, so a verse does not flicker. The same holds
  across the two voices (`answered`). An end the sheet gives is exact. A timed blank line is a pause, never in
  play.
- **`waiting_at` and `breathes_before` describe a gap.** They live beside `LIT_AT_MOST` because the arithmetic
  must agree.

## The clock

- **A line is lit at the moment heard, and no pane corrects for latency.** Every lyric clock reads
  `PlayerState`'s position, which the engine publishes as the frame heard (`audio.md`, *What the engine
  publishes*): the desktop through `Heard::of` and `keep_time`, the phones through `position_ms` given to
  `lyric_frame`. Ring, chain and device latency are taken off once, for the seek bar, MPRIS and words alike.
- **A sheet's `[offset:]` and the per-song `LyricsAhead`** (the phones' `nudge_lyrics`) move words against that
  clock, for a sheet timed wrong, never for the output.

## Providers

- **`Sidecar` and `Embedded` are the local providers.** `Sidecar` reads `.lyricsfile.yaml`/`.yml`, `.lrc` or
  `.txt` beside a local file or in a lyrics folder. `Embedded` reads `Wanted::carried` (`TagSet::lyrics`: `USLT`,
  `LYRICS`, `UNSYNCEDLYRICS`, `©lyr`). `read_lyrics` is the one public door, so tag and service text share the
  bounds. The sidecar wins ties over the file's own text.
- **ID3 `SYLT` is written as LRC by `resonate-codec`'s `sylt.rs`** (syllables become a word-timed line) and
  outranks an unsynchronised frame beside it. A frame timed in MPEG frames is converted by `mpa::FrameClock`,
  counted from the first sample heard; on another codec or a non-lyrics content type it is unread. UTF-16 with
  no mark is big-endian. `MOST_SYLLABLES` bounds it, and of several languages the first stands. A retag frames a
  sheet back as `SYLT` (`sylt::timed`, `library.md`), so read and write agree.
- **Network providers are in `resonate-online`** (`OnlineLyrics`, LRCLIB and Better Lyrics, scored per song),
  appended with `Lyricists::and` where `online` is on (`online.md`). The catalog keeps what they find in
  `lyrics_kept`, keyed `(path, span_start)` like `tracks`, and reads a kept row before any request; a miss is
  remembered (`MISSED_AGAIN_AFTER`, `sung.rs`). A kept document is a Lyricsfile or TTML in one column:
  `read_document` takes one starting with `<` as TTML. `read_lyricsfile` is in this crate, so a build without
  `online` reads the sidecar.
- **A refusal is not an answer.** `Lyricists::local` registers the two behind `Unsourced`, which `has_a_source`
  discounts, so "no source configured" differs from "no words". A refusing provider is logged and the walk goes
  on; it is reported only if nothing else answered. **The most finely timed set wins**, not the first: a later
  answer replaces only on a higher `Detail`, and a word-timed set ends the walk.
- **The pane's lookup is one task** (`LyricsModel::_find`), dropped when the row leaves the queue, so it cannot
  land the last track's words over none. `follow` asks again only when `Asked` (the row's `TrackId`, length,
  whether the digest is its own) moves. That holds because the engine never reuses a replaced queue's ids
  (`audio.md`, *Ids*).

### Which sheet is the song's

- **A sidecar is checked against its track; an embedded set never is.** `lrc::read` gives `Declared` from
  `[ti:]`, `[ar:]`, `[length:]`, and a sheet declaring another track is passed over. Names fold with core's
  `folded_letters` and agree when equal or one is a run of whole words of the other (unspaced scripts by
  containment). Where only one side ASCII-folds, the check stands aside. A sheet declaring nothing, or a row
  nothing has named, is read as is.
- **A declared length is only a backstop** (`LENGTH_MAY_DIFFER_BY`, 30 s): remasters move a length slightly and
  different songs are often within half a minute.
- **A cut row gets its share of the file's words** (`Wanted::cut_of_the_file`, `Lyrics::within`). An unsynced set
  gives no row, and a cut with no `rate` gives nothing, not the album. The whole-file sheet is checked against
  the whole file first (`Wanted::of_the_whole_file`, using the album, `file_artist` and `file_duration`), never
  against the row, whose title an album `[ti:]` would contradict.
- **A Lyricsfile is the richest sidecar.** It is read to `LARGEST_LYRICSFILE` and refused past it, not cut. One
  declaring another song, or not parsing, gives way to the `.lrc` beside it.
- **`Rank` is the whole precedence**: `.lrc` over `.txt`; then how the name was found (stem, whole name, stem
  plus language, `<artist> - <title>`, `<title>`); then the listener's language order; then where found. Folders
  are `WITHIN` (`lyrics`, `lyric`, `lrc`, any case). Names compare for equality after `lrc::folded`, not
  containment, or every sheet holding the title would go to every track. Names compare lossily, so non-UTF-8
  names still match.
- **A sidecar is read to `LARGEST_SIDECAR`, cut at a line break before its encoding is judged**, or a UTF-8 file
  cut inside a letter would be guessed a legacy code page.
- **Only a regular file is opened** (`regular.rs`, non-blocking on Unix), so a FIFO named `Song.lrc` cannot block
  the lookup. An unreadable candidate is logged and the walk goes on.
- **A `.txt` is words only if it reads as sung** (`reads_as_sung`: line length, letter share, links, `name: value`
  fields), so a rip log is no lyric. A `.txt` with stamps and every `.lrc` are read as always.
- **Language follows the locale only when asked** (`lyrics-language-from-locale`, off by default).
  `choosing_by_the_locale` reads `languages_the_listener_reads` (`language.md`); a listener of neither gets the
  first by name.
- **A folder walk is cached** (`Walked`, `FOLDERS_WALKED`) while the folder's mtime is unchanged and older than
  the walk by `TIMESTAMPS_SETTLE_IN`, because coarse inode clocks stamp a folder written in the same tick.

## Writing a fetched sheet beside the track

- **Fetched words leave the catalog only when asked, as a sidecar the reader takes back** (`beside.rs`). A
  Lyricsfile goes to `<stem>.lyricsfile.yaml`; anything else, TTML included (no sidecar reads it), goes to the
  kept LRC text in `<stem>.lrc`, never a `.txt` that might read as a document. No audio file is touched.
- **A sheet already there is the listener's.** Any sheet of that name beside the track or in a `WITHIN` folder
  refuses the write (`Error::SidecarStands`) unless `Standing::Replaced`; one saying the same text is
  `Beside::AlreadySaid`. A richer ending is never hidden behind a plainer one (`Error::SidecarOutranked`). A name
  over `NAME_BYTES_AT_MOST` is refused, since a cut name would never be read back.
- **`SheetsBeside` decides over names alone**, so the desktop's folder walk and a phone's granted-folder listing
  refuse and replace alike.
- **The write is staged and renamed.** `.<name>.<pid>.resonate-staging`, held with `Held` and synced. Leaving a
  sheet alone renames with `renamed_over_nothing`, which refuses an existing name atomically, so a sheet that
  lands meanwhile is never overwritten. A dead writer's staging is swept by the next write (`writer_of`).
- **Tags are the second home, through the retag** (`library.md`'s *Fetched lyrics go into a file's tags only
  when the listener asks*), undone by `tag --undo`.
- **Only a file of its own has a sidecar**: a row cut from a shared file and a non-local location are skipped
  (`binary.md`'s `tag --lyrics`, `ui.md`'s *Lyrics beside the file*).
- **The phones always save an `.lrc`** (`mobile.md`'s *Saving lyrics beside a song or into its tags*).

## The LRC reader

- **`lrc::lines_of` is the one line splitter** (`\n`, `\r\n`, lone `\r`), since an old Mac sheet reads as one
  line with `str::lines`.
- **Only the closed set in `Identified::NAMED` makes a bracket a tag** (`ti`, `ar`, `length` to `Declared`; `al`,
  `au`, `by`, `re`/`tool`, `ve` to `Credits`; `offset` shifts). Any other bracket that is not a moment is
  content and prints; ahead of a line's stamps it heads that line.
- **An unparsable value is as if unwritten.** A bad `[length:]` declares none, never zero, which would make every
  sheet name another track. A moment is tried as `moment` first so `[00:04:75]` keeps its hundredths.
- **Text after a stamp is escaped only where the reader would mis-take it** (`escaped_for_lrc`, one backslash),
  and `unescaped` undoes exactly that. So a hand-written `\[Chorus]` stays, and an online `[offset:30000] x`
  reads back as text.
- **The bracket grammar and escape live in `resonate_core::lrc`**, shared with the codec's `SYLT` writer, which
  may not reach this crate (its `serde` would land under `resonate-musicbrainz`). Sheet reading stays here.
- **Untrusted input is bounded**: `LARGEST_SHEET`, `LARGEST_SET`, `MOST_LINES` (also for a Lyricsfile and plain
  text) and `MOST_WORDS`, counted per repeat before cloning, since a line repeats once per stamp. Brackets are
  scanned once and a `>` is sought only within `LONGEST_WORD_STAMP`, so hostile lines stay linear. Past a bound:
  `Error::Unreadable`.
- **A `<…>` stamp inside a line times the word after it** (enhanced LRC); anything else such as `I <3 you` stays
  text. A trailing stamp is the line's end. The search index strips stamps (`sung_words`).
- **An untimed line among timed ones is an aside**, in file order. A sheet with no stamp is unsynced.
- **`[v1: words]` / `[v2: words]` after a stamp names the voice**; none is voice one.

## The TTML reader

- **Apple's lyric TTML** (`read_ttml`): a `<p>` is a line, a timed `<span>` a word (syllables are separate parts
  with no space). Every clock and offset-time form is read, counted against the root's frame and tick rates
  (`Clocks`). `<body dur>` is the declared length.
- **Voices are the declared agents in declaration order**: the first person is voice one, other persons voice
  two, a group voice one. Declaration order, not singing order, so a duet opened by the second-billed singer
  still reads right.
- **Spans with a `ttm:role`** (backing vocals, translation, romanisation) are not read.
- **A line with no `begin` makes the set unsynced.** Bounds: `LARGEST_LYRICSFILE`, `MOST_LINES`, `MOST_WORDS`,
  a node limit, no DTD, and `MOST_DEPTH` nesting, checked before any walk recurses (a 4 MiB file can nest
  hundreds of thousands deep and overflow the stack).
