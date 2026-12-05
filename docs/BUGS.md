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

## Sync
- [S · 0.20.0] A party guest turned out sometimes never reads as turned out: about one run in six
  of `a_guest_turned_out_of_the_room_is_streamed_nothing_more` waits out its 15 s for
  `PartyReach::Ended` (the passing runs take 0.4 s or 5.4 s, so something on the way waits about
  5 s), before and after the party fixes of 0.20.0 alike; the host's `Kick` reaches the server
  (`Rooms::kick` sends `RoomNotice::Ended`), so the guest's `RoomEnded` is lost or read as a
  connection lost on some runs

## Equaliser

## Formats
- [M · blocked: symphonia] A file embedding a huge picture still costs one materialisation:
  symphonia 0.6.1 reads it into its own buffer before `probe_cover_art` can weigh it; its
  `limit_visual_bytes` is honoured by no reader

## Lyrics
- [S · 0.20.0] A queue replaced by another can keep the last song's lyrics: a resumption mints the
  new rows' ids from `TrackId::MAX` down (`Unclaimed::mint`), so the first row of the new queue
  takes the id the old one had, and where the two songs are as long `Asked` is unchanged, so
  `LyricsModel::follow` asks for nothing and the pane and the listening view's card go on showing
  the old sheet, unless a frame happened to be drawn while nothing played between them

## macOS
- [S · blocked: a Mac] The desktop capture reads the aggregate's first input stream, never checked
  to be the tap: `Heard::from` takes `streams(Direction::Input).next()`
  (`crates/resonate-listen/src/coreaudio_capture.rs:62-81`) of the aggregate over the default output
  and the tap (`crates/resonate-apple/src/process_tap.rs:137-170`), so an output with inputs of its
  own, a USB headset, may record its microphone when the listener chose the desktop and send it to a
  recogniser; settling it needs a Mac with such an output

## Windows

## Command line
