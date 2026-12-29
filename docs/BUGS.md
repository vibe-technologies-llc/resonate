# Bugs

Defects: shipped behaviour that is wrong, lossy, unsafe or slower than it claims. Format and
ordering are in [ROADMAP.md](ROADMAP.md).

## Playback and output

- [M · 0.27.1] Lossy restoration leaves a cut far under the encoder's declared lowpass unrestored,
  taking it for the master's own top (`audio.md`): LAME V5 at 13.8 kHz under 17, libvorbis q6 at 18.9
  and 19.1 kHz under 22 and q9 at 19.6 and 20.2 kHz under 22, so a VBR or Vorbis cut that comes and
  goes with the music is lost; telling a varying cut from a master's steady one would bring them back (the
  cues already tried are in `audio.md`), and until then the corpus test fails for libvorbis q6 on a
  corpus where it cuts half the encodes
- [S · 0.27.1] A master's lowpass within 600 Hz of LAME's declared one is still read as the
  encoder's wall and extended (20.06 kHz under 320 kbit/s' 20.5, 13.1 dB over the original): LAME's
  own walls lie there too, so its position cannot tell them apart; ffmpeg's AAC at 256 kbit/s still
  finds a rare wall where the encoder kept the top, 9 dB over
- [S · 0.27.1] Lossy restoration fills gated noise bursts that dip 20 to 28 dB and come back as slice
  holes: one such excerpt takes libvorbis q9 8,044 dB a minute further from its original and fails
  the corpus test on the 25-excerpt corpus (`corpus::real_music_is_restored_where_its_encoder_cut_and_nowhere_else`);
  a cue that tells a gate from a coded hole is wanted, and neither how often the band dipped before
  nor how deep it dips is one (`audio.md`)
- [M · 0.27.1] The restoration corpus's *loud where kept* is over its 10 % for eight settings (worst
  libvorbis q9 at 17.8 %, LAME at 320 kbit/s and V2 rising once masters' walls stopped bounding the
  window), so `corpus::real_music_is_restored_where_its_encoder_cut_and_nowhere_else` fails on the
  26-excerpt corpus beside the gated bursts; which of the two each setting's excess is was not split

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
