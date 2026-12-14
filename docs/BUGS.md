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
- [M · 0.22.1] Lossy restoration leaves a cut far under the encoder's declared lowpass unrestored,
  taking it for the master's own top (`audio.md`): LAME V5 at 13.8 kHz under 17, libvorbis q6 at 18.9
  and 19.1 kHz under 22 and q9 at 19.6 and 20.2 kHz under 22, so a VBR or Vorbis cut that comes and
  goes with the music is lost; telling a varying cut from a master's steady one would bring them back
- [S · 0.22.1] A master's lowpass within 1 kHz of the encoder's declared one is still read as the
  encoder's wall and extended (b11 under LAME at 320 kbit/s: 20.06 kHz under 20.5, 13.1 dB over the
  original); ffmpeg's AAC at 256 kbit/s still finds one wall where the encoder kept the top, 12 dB over
- [S · 0.22.1] Lossy restoration fills gated noise bursts that dip 20 to 28 dB and come back as slice
  holes: one such excerpt takes libvorbis q9 8,044 dB a minute further from its original and fails
  the corpus test on the 25-excerpt corpus (`corpus::real_music_is_restored_where_its_encoder_cut_and_nowhere_else`);
  a cue that tells a gate from a coded hole is wanted
- [M · 0.22.1] The restoration corpus's *loud where kept* is over its 10 % for eight settings (worst
  libvorbis q9 at 17.8 %, LAME at 320 kbit/s and V2 rising once masters' walls stopped bounding the
  window), so `corpus::real_music_is_restored_where_its_encoder_cut_and_nowhere_else` fails on the
  26-excerpt corpus beside the gated bursts; which of the two each setting's excess is was not split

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

## Android
- [S · 0.22.1] In a right-to-left language a slider with the 4 dp track (`CommitSlider`'s
  `ThinTrack`, which draws from the left) fills from the other side than its thumb, on Appearance's
  *Player background* and the playback buffer and wherever else a slider is not held left to right
- [S · 0.22.1] In Hebrew a figure with its unit reorders: *70 %* and *500 ms* put the unit first,
  and Audio output's *Current stream* and *This output takes* lines mix up the rate, depth and
  channel parts, since none is isolated as `Bidi` isolates a figure or a joined line
- [S · 0.22.1] In Hebrew a speed reads *×0.5* for *0.5×* on the speed sheet and on Now Playing's
  speed button, since `speedReading` is not held left to right through `Bidi.leftToRight` as
  `android.md` asks of a figure with a sign
- [S · 0.22.1] On a 360 dp phone the party page's six reactions wrap, leaving the last alone on a
  second row

## macOS
- [S · blocked: a Mac] The desktop capture reads the aggregate's first input stream, never checked
  to be the tap: `Heard::from` takes `streams(Direction::Input).next()`
  (`crates/resonate-listen/src/coreaudio_capture.rs:62-81`) of the aggregate over the default output
  and the tap (`crates/resonate-apple/src/process_tap.rs:137-170`), so an output with inputs of its
  own, a USB headset, may record its microphone when the listener chose the desktop and send it to a
  recogniser; settling it needs a Mac with such an output

## Windows

## Command line
