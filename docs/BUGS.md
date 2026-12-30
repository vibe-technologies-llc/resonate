# Bugs

Defects: shipped behaviour that is wrong, lossy, unsafe or slower than it claims. Format and
ordering are in [ROADMAP.md](ROADMAP.md).

## Playback

- [S] Three of `resonate-codec`'s `encoded::` tests fail with ffmpeg 8.1.4 and are not in the quick
  suite: a seek to the start of an Opus song in Matroska lands on frame 720
  (`a_seek_into_the_first_moments_of_opus_in_matroska_hears_what_decoding_from_the_start_hears`), one
  to frame 22050 lands on 22271 (`a_matroska_segment_declares_the_length_its_track_does_not`), and an
  encode names no bitrate profile (`every_encoder_the_workspace_claims_is_recognised_by_the_probe`).
  Find whether the files or the reading of them changed

## Phones

- [M] A status or a failure said while any Android sheet but the queue's is open is hidden behind it
  until the sheet closes: each `ModalBottomSheet` is a window above the shell's banners and none but
  `QueueSheetBody` draws `StatusNotice` (`SongSheet`, `TagEditorSheet`, `SharingSheet`, `ZonesSheet`
  and a dozen more)

## Analysis

- [M · 0.27.1] A song faac 2.2 encoded at 64 kbps and decoded back to FLAC is not told as lossy: its
  AAC lattice reads 0.0027, no higher than its control, so
  `faacs_and_fdk_aacs_decoded_back_to_flac_land_on_aacs_steps_whatever_blocks_they_choose` fails
  where faac 2.2 is installed. Weigh what that encoder does differently at low rates (`analysis.md`)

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
