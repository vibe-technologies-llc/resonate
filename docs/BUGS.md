# Bugs

Defects: shipped behaviour that is wrong, lossy, unsafe or slower than it claims. Format and
ordering are in [ROADMAP.md](ROADMAP.md).

## Library

- [S · 0.27.0] A second `tag --undo --apply` strips a cover the first one put back: `undone`
  (`retag.rs`) keeps only whether the file was pictured, so putting the run back writes no picture
- [M · 0.27.0] `dedupe` and an organise that merges copies delete the bookmarks and chosen versions
  of the copy taken away: `history_handed_over` (`copies.rs`) moves plays, the favourite and listens
  alone, and the row's deletion cascades to `bookmarks`, `versions_chosen` and `versions_held`
- [S · 0.27.0] A file on another disc cannot be put in its own disc's trash where the home trash
  cannot be made: `bin_for` (`trash.rs`) makes the home trash before it compares devices
- [S · 0.27.0] Two different songs a service reports in the same second are credited as one:
  `credited` (`traded.rs`) keys a listen by the service and its unix second alone

## Sync, shared playlists and parties

- [M · 0.27.0] A shared playlist's row placed again and again between the same two neighbours can
  get a place longer than the 4,096 bytes `LONGEST_PLACE` reads back, since `Place::between` has no
  ceiling: the edit is then refused wherever it is decoded
- [S · 0.27.0] A paired device can grow another's memory without end: `kept_from` and
  `holdings_within` (`peer.rs`) gather every answer of a listing with no ceiling on their count or
  bytes
- [M · 0.27.0] One holder of a party's link can take all 1,024 seats of its room
  (`SEATS_BOUND_AT_MOST`, `rooms.rs`), so nobody else can join
- [S · 0.27.0] One guest can fill a party's whole list of asked-for songs: `PartySaid::Ask` is
  neither paced, as chat is, nor capped for each guest
- [S · 0.27.0] A closed space still takes staged uploads: `stage` and `staged` (`store.rs`) never
  read `closed`, which only the finished snapshot is refused by
- [S · 0.27.0] The server's kept search answers can outgrow their budget: `Searches` counts bodies
  alone, not the target and content type kept beside each

## Playback

- [M · 0.27.0] A sound setting changed while playing can skip new audio: when the callback has
  already read past the splice point, `pass_over_what_was_spliced_away` (`ring.rs`) still drops the
  whole stale run counted from that point, not from where it reads, and `available_frames` counts it
  the same way
- [S · 0.27.0] Switching sides of an equaliser A/B test inside an A-B loop leaves the queued seam
  where it was, so the loop's turn is noted early: `hear_the_other_arm` never calls
  `follow_the_seams_past_a_splice`
- [S · 0.27.0] A seek past the end of the song is refused yet still ends an A-B loop: `Engine::seek`
  leaves the loop before `judge_the_seek`
- [M · 0.27.0] A seek to the head of a later link of a chained Ogg Opus file appears to lose its
  pre-skip twice, about 6.5 ms: `restart` skips it and `fill` trims it again. Read in the code and
  not reproduced, so a test comparing the samples with an unsought decode comes first

## Network renderers

- [S · 0.27.0] A second connection to a stream that drops before it is served ends the one playing:
  `Feed::serve` counts it, superseding the first, before its head is written
- [S · 0.27.0] A Cast receiver is asked for its status every 2 s where `cast.md` says 500 ms, so one
  that is gone is noticed after about 12 s rather than 3: settle which is meant and make
  `STATUS_ASKED_EVERY` and the rule agree
- [S · 0.27.0] A Cast position that falls on a whole second is read as a truncated one and moves the
  clock by up to half a second: `Feed::ahead_by` tells a UPnP reading from a Cast one by its
  fraction being zero

## Window

- [S · 0.27.0] Playing one playlist and then another at once can end on the first:
  `with_playlist_entries` and `queue_the_playlists` (`playlist_actions.rs`) detach their reads
  instead of keeping them through `gathers`

## Phones

- [M · 0.27.0] Android moves the wrong song when the playing one ends during a drag in the queue:
  `Reorder` keeps the list and anchor it began with while the rows drawn and `firstUpNext` move on
- [S · 0.27.0] An exclusive output on Android that answers after its opening timed out clears the
  next opening's offer: `exclusive_refused` (`oboe_state.rs`) does not check the claim, as its
  siblings do
- [S · 0.27.0] A widget's skip on a cold start whose queue could not be resumed still seeks and
  plays before giving up the foreground, and `resumedForASkip` stays set, so a later one in the same
  service never tries again (`PlaybackService.kt`)
- [S · 0.27.0] A library search on Android that failed once shows its failure again as soon as the
  same words are retyped, before it is asked: `typedText` leaves `failedQuery` set
- [S · 0.27.0] Android's `poll` does not count a sleep timer among what holds the two-second
  background pace, though `android.md` says it does: settle which is meant

## Equaliser

- [S · 0.27.0] A measurement refused for too few points can name more than it needed (*found 10*, at
  least 8): `read_response` reports the count before repeats are dropped

## Later: Equaliser

- [M] *Fit the preamp* can leave the preamp at unity when a long correction tail raises a peak
  above full scale. A matched noise burst at −1.65 dBTP before correction reached +3.40 dBTP
  through a unity direct tap and a quiet, two-second diffuse tail starting 0.25 s later.
  The bound gave −0.41 dBTP, a 3.81 dB shortfall. Tail-only and whole-response binary bursts
  exceeded the bound by 11.11 and 13.74 dB through the bench's ten-second room with its smile curve.
  Pricing the late response by its whole-signal L1 covered the bursts but raised the twelve
  ten-second room bounds by 18.97–32.64 dB and put a tone 32.20 dB below its bound. Find a tighter
  transient price that the kept song figures can support, or determine what the study needs to
  keep to support one (`eq.md`)

## Later: Lossy restoration

- [M] Lossy restoration leaves a cut far under the encoder's declared lowpass unrestored,
  taking it for the master's own top (`audio.md`): LAME V5 at 13.8 kHz under 17, libvorbis q6 at 18.9
  and 19.1 kHz under 22 and q9 at 19.6 and 20.2 kHz under 22, so a VBR or Vorbis cut that comes and
  goes with the music is lost; telling a varying cut from a master's steady one would bring them back (the
  cues already tried are in `audio.md`); the corpus test fails for libvorbis q6 on a corpus where it
  cuts half the encodes
- [S] A master's lowpass within 600 Hz of LAME's declared one is still read as the
  encoder's wall and extended (20.06 kHz under 320 kbit/s' 20.5, 13.1 dB over the original): LAME's
  own walls lie there too, so its position cannot tell them apart; ffmpeg's AAC at 256 kbit/s still
  finds a rare wall where the encoder kept the top, 9 dB over
