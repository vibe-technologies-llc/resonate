# Features

Gaps: what is not built, a limit by design, an unsupported format or a behaviour the listener cannot
reach. Format and ordering are in [ROADMAP.md](ROADMAP.md).

## Playback and sound

- [M · 0.27.0] ReplayGain has no automatic mode, album gain while an album plays in order and track
  gain otherwise
- [M · 0.27.0] There is no left and right balance, channel swap or polarity switch
- [S · 0.28.0] A Cast receiver or UPnP renderer is shown only the cover a song's own file carries:
  art the library fetched, a picture in the album's folder and the vault's covers never reach it

## Providers and network
- [L · 0.27.0] The phones do not browse Spotify or drive a Connect device: the desktop's Spotify
  (browse, search, library, playlists, shelves, Soloist) is the first plan, and Android and iOS take
  the Web API crate and a Connect device of the listener's next, since Soloist itself runs only on
  the desktop targets
- [M · 0.27.0] A Spotify device is not its own MPRIS player and Discord activity: its song, position
  and transport are drawn in the window from Soloist's mirror alone, so the desktop's media keys,
  the shell's now-playing and Discord (`mpris.md`, `discord.md`) do not know what it plays
- [S · 0.27.0] The window's Soloist is started with no output (`Launch::output` is `None`), so it
  follows the system's default sink; the PipeWire node of the zone shown should be passed as
  `--pipewire-device` so Spotify plays where the zone does


## Library

- [M · 0.27.0] Organise names a file from eight fields only (`Field`, `organise.rs`): no genre,
  composer, label or codec, and nothing for a part to appear only where its field is held

## Later: Sources and providers

- [M] Nothing downloads through TorBox yet: `resonate-torbox` adds, follows, fetches and deletes
  downloads and the settings hold its key, but no part of the app calls it
- [L] Soloist's output is not captured through the engine on Linux, so the equaliser, DSP and
  zones' sinks never touch Spotify: capture would put the stream through `resonate-listen` and the
  engine, to be weighed against Spotify's Developer Policy before it is built

## Later: Equaliser and DSP extras

- [L] Sing-along cancels the centre of a stereo song, so a voice panned off the centre, a centred
  instrument and a mono or surround song are not reduced: a source separation model in place of the
  centre cancellation would take the voice alone, in any layout
- [M] *Fit the preamp*'s solved bound sits 3.29 dB over the decode on average over twenty-three
  library songs under the bench's six curves (0.65 to 8.20; `RESONATE_BENCH_SONGS`): 2.64 for the
  five curves that keep what came together, 6.58 for the turned phase, refused the figures since a
  chirp through two narrow all-passes passed under them by 3 dB (`eq.md`). The five need a joint
  figure that knows the groups' phases rather than their envelopes, each group's real and imaginary
  parts apart; the turned phase needs figures that stay sound under a narrow all-pass (pricing them
  at the groups' transient factors still let a sweep 0.97 dB under). A finer reading above 10 kHz is
  now worth at most 0.20 dB
- [M] *Fit the preamp*'s bound still passes under a song made of the signs of a chain's response, a
  full-scale binary burst: by 2.60 dB through a linear-phase bass lift that keeps what came
  together, 1.19 through eight all-passes of Q 1, 0.66 through four of Q 2 and through a dispersive
  burst, 0.30 through two narrow all-passes beside a bell; that response clipped at three times full
  scale passes under by 0.65 (`eq.md`). The node factors divide by the band's own L1, so they are a
  measure, not a proof; dropping that division would charge every chain the 1 to 2 a band-limited
  response carries whatever the curve
- [M] A LAME or Vorbis hole longer than lossy restoration's 1,024-frame window is filled only in its
  last held slices once its band is heard again: the return check cost 6 to 12 points of holes
  filled on those encoders (`audio.md`), which more lookahead or another cue would win back
