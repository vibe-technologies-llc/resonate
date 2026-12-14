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

## Playback and output
- [M · 0.22.1] Lossy restoration reads a master's own lowpass as an encoder's wall where the encoder
  kept the top (LAME V0, ffmpeg's AAC at 256 kbit/s, libvorbis q6 and q9): in the stage's spectrum the
  floor above either is the same flat -66 to -75 dB, so 2 to 8 of 26 real tracks gain a wall and an
  extension about 26 dB over what the original had there (`audio.md`). Handing the stage the
  encoder's lowpass (the LAME tag, or one inferred from codec and bitrate) through codec and engine
  would leave a wall well under it alone
- [S · 0.22.1] Lossy restoration fills gated noise bursts that dip 20 to 28 dB and come back as slice
  holes: one such excerpt takes libvorbis q9 8,044 dB a minute further from its original and fails
  the corpus test on the 25-excerpt corpus (`corpus::real_music_is_restored_where_its_encoder_cut_and_nowhere_else`);
  a cue that tells a gate from a coded hole is wanted

## Catalog
- [M · blocked: platform] On macOS and Windows a retag that grows a hard-linked track's head while it
  plays still shifts the bytes under the decoder: neither can tell who holds a file
  (`Shifting::readers_can_be_asked` is false), so the copy is written back over the same inode as
  before rather than refusing every such write; Linux and Android wait for the readers under a lease

## Search

## Sync

## Equaliser

## Formats
- [M · blocked: symphonia] A file embedding a huge picture still costs one materialisation:
  symphonia 0.6.1 reads it into its own buffer before `probe_cover_art` can weigh it; its
  `limit_visual_bytes` is honoured by no reader

## Lyrics

## Window
- [S · 0.22.1] The Listen sheet's earlier hearings keep their scroll offset when the sheet closes
  (`heard_earlier`'s handle is never rewound), so it reopens part way down the list, where the
  microphones beside it open at their top

## macOS
- [S · blocked: a Mac] The desktop capture reads the aggregate's first input stream, never checked
  to be the tap: `Heard::from` takes `streams(Direction::Input).next()`
  (`crates/resonate-listen/src/coreaudio_capture.rs:62-81`) of the aggregate over the default output
  and the tap (`crates/resonate-apple/src/process_tap.rs:137-170`), so an output with inputs of its
  own, a USB headset, may record its microphone when the listener chose the desktop and send it to a
  recogniser; settling it needs a Mac with such an output

## Windows

## Command line
