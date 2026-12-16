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

## Lyrics

## Window

## Android

## macOS
- [S · blocked: a Mac] The desktop capture reads the aggregate's first input stream, never checked
  to be the tap: `Heard::from` takes `streams(Direction::Input).next()`
  (`crates/resonate-listen/src/coreaudio_capture.rs:62-81`) of the aggregate over the default output
  and the tap (`crates/resonate-apple/src/process_tap.rs:137-170`), so an output with inputs of its
  own, a USB headset, may record its microphone when the listener chose the desktop and send it to a
  recogniser; settling it needs a Mac with such an output

## Windows

## Command line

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
