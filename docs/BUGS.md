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

## Sync
- [S · 0.18.0] A deletion from every device made while sync is off is stamped by the ledger's clock
  when sync next runs, not when it was made (`look_at_deletions`; the catalogs' queue keeps a
  `deleted` time the `Catalog` seam does not pass), so a device paired between the two takes the
  deletion though the listener's *every device* was the devices paired then

## Equaliser

## Formats
- [S · 0.18.0] A FLAC with an ID3v1 or APE tag after its audio plays short of its last frame:
  symphonia 0.6.1 finds a frame's end by the next sync or the end of the file, so the tag is read
  as the last frame's tail, its CRC fails and the frame is dropped (`Decoder::open` answers 40,960
  of a 44,100-frame file's samples); re-compression decodes such a file through `Windowed`, ending
  it before the tags, and the codec could bound every FLAC the same way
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
