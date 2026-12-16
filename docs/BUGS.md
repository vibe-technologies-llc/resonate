# Bugs

Defects: shipped behaviour that is wrong, lossy, unsafe or slower than it claims. Format and
ordering are in [ROADMAP.md](ROADMAP.md).

## Security
- [M · blocked: design] A device that joins a shared playlist after a hostile editor compacted it
  takes the forged member keys from the snapshot: the first key heard for a `MemberId` stands, so
  devices that already held the list keep the true keys, but a newcomer's first is the forger's, and
  a removal it later makes seals the other members' seats to them; closing it needs `Member` ops
  signed by the member's own key, a change of the op format
- [S · blocked: design] A host on the network may take several addresses and so pass the media server's
  per-neighbour share of its answers (`door.rs`); nothing on a LAN names a host better than its address

## Catalog
- [M · blocked: platform] On macOS and Windows a retag that grows a hard-linked track's head while it
  plays still shifts the bytes under the decoder: neither can tell who holds a file
  (`Shifting::readers_can_be_asked` is false), so the copy is written back over the same inode as
  before rather than refusing every such write; Linux and Android wait for the readers under a lease

## Search
- [M · 0.19.1] Searching for an artist the library does not hold yet finds nothing: the search
  should reach the artist and their releases on the services set up, as it reaches an unheld song or
  album, but answers with no artist at all

## Sync

## Providers and network
- [S · 0.20.1] Spotify's Soloist keeps playing when Resonate is killed with `SIGKILL` (or loses power
  to a crash that skips `stop_the_tools`): it is a child of its own, and only the next start sweeps
  it through its pidfile, so music goes on with no window
- [S · 0.20.1] The pause a Resonate zone is sent for Spotify, and Spotify's for a zone, can overlap
  for a moment: the watcher polls the zones every 100 ms, and a zone a listener restarts within 300 ms
  of Spotify's play is taken for the one Resonate itself paused and stays in the set it counts as
  sounding, so both sound; a zone started between Spotify's play being sent and the mirror's
  `playback_state` showing it playing is not seen as beginning either
- [S · 0.20.1] The window's Pause and Stop on a shown Spotify send `Key::Toggle`, not `Key::Pause`,
  so a mirror that is stale (Soloist has paused and the event is not yet in) can start Spotify
  instead of pausing it
- [S · 0.20.1] A *Load*, *Insert* or *Clear* of the queue still reaches the hidden zone while Spotify
  is shown, and a *Load* that autoplays starts that zone, which the watcher then answers by pausing
  Spotify
- [S · 0.20.1] Spotify started from another app never pauses a zone: the watcher pauses Spotify for a
  zone that begins, but nothing watches Soloist's mirror for Spotify beginning to sound on its own, so
  only a play pressed in Resonate's window pauses the zones
- [S · 0.20.1] A zone holding its device is never released when its pause returned early: `Release`
  retires the output of a paused zone only, so a zone that was not yet paused when it arrived keeps its
  bit-perfect device until the listener pauses it and Spotify plays over it
- [S · 0.20.1] A desktop Play/Pause media key while Spotify is shown reaches the hidden zone's MPRIS
  player and starts it, and the watcher then pauses Spotify, so the key switches the source instead of
  pausing Spotify
- [M · blocked: symphonia] A song of fragmented MP4 (YouTube Music's AAC) cannot be sought once its
  decoder has read to the end: isomp4 answers "no atom pending read"; a seek in mid-song works, and a
  seek back after the end does not

## Equaliser

## Formats
- [M · blocked: symphonia] A file embedding a huge picture still costs one materialisation:
  symphonia 0.6.1 reads it into its own buffer before `probe_cover_art` can weigh it; its
  `limit_visual_bytes` is honoured by no reader

## macOS
- [S · blocked: a Mac] The desktop capture reads the aggregate's first input stream, never checked
  to be the tap: `Heard::from` takes `streams(Direction::Input).next()`
  (`crates/resonate-listen/src/coreaudio_capture.rs:62-81`) of the aggregate over the default output
  and the tap (`crates/resonate-apple/src/process_tap.rs:137-170`), so an output with inputs of its
  own, a USB headset, may record its microphone when the listener chose the desktop and send it to a
  recogniser; settling it needs a Mac with such an output

## Windows

## Command line
