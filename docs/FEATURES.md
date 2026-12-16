# Features

Gaps: what is not built, a limit by design, an unsupported format or a behaviour the listener cannot
reach. Format and ordering are in [ROADMAP.md](ROADMAP.md).

## Android parity
- [M · blocked: hardware] Android offers no DoP: a marked stream needs the USB bit-perfect mixer at a
  32-bit word (Oboe-rs has no packed 24-bit one) and a DAC that decodes it to prove the markers
  arrive untouched

## iOS parity
- [L · blocked: xtool] The iOS icon has no appearance variants of its own: Dark, Clear and Tinted
  come from a compiled `Assets.car` (an `AppIcon` set with dark and tinted renditions, or an Icon
  Composer `.icon`, whichever `actool` compiles, which only Xcode has), and xtool 1.24 turns
  `iconPath` into loose PNGs and compiles no catalog, so the system derives every look from the
  flat drawing (full-bleed, mark bright on a near-black ground, so the derived looks read; the
  tint lands on the greyscale and loses each accent's hue). A real variant set needs a catalog
  written by hand the way `app-intents.py` writes Siri's metadata (the CoreUI format is
  undocumented and nothing here can read one back without a device), each accent alternate
  carrying its own variants
- [M · blocked: Apple] iOS has no CarPlay: the CarPlay audio entitlement is granted by Apple to a
  paid team on request, and a free signing cannot carry it
- [M · blocked: Apple] iOS zones share one output: `AVAudioSession` sends the app to one route at
  a time, so a second zone adds a queue of its own and a handover but no second room (both zones'
  RemoteIO units mix into that route) unless it plays on a network renderer, which the next entry
  keeps from a free signing
- [M · blocked: Apple] An iPhone signed for free finds no network renderer and no Cast receiver:
  the SSDP search and the mDNS browse are multicast from the library's own sockets, which needs the
  `com.apple.developer.networking.multicast` entitlement Apple grants a paid team on request; a
  renderer given by the address of its description and a receiver given by its address or name (the
  zones sheet's *Add a renderer by address* and *Add a receiver by address*) are reached without it
- [S · blocked: Apple] An iPhone signed for free offers its catalog on the network but nothing finds
  it: SSDP's answers and announcements are multicast, which need the same entitlement, and the
  server's port changes on every start, so a control point given its address loses it after the next
- [M · blocked: Xcode's processor] Siri's model has no skills from Resonate: iOS 27.3 lets an app
  ship a `Skills.skillsbundle` (a folder a skill, each a `SKILL.md` of YAML frontmatter, `name`,
  `description` and `allowed-tools` naming its tool intents, over instructions in Markdown) that
  Xcode's `appintentsskillsprocessor` compiles into a binary store of `LinkMetadataDT`'s
  (`SkillsStorage`, a header, a schema version and tables), and that processor is an arm64 Mach-O
  whose output nothing here can write or read back; the eight tool intents stand without one
- [M · blocked: rust nightly] Pointer authentication (an `arm64e` slice) is not adopted: the Rust
  library builds for `aarch64-apple-ios` on stable, and `arm64e-apple-ios` needs a nightly
  `build-std`

## Windows parity
- [M · blocked: hardware] Windows has played on a physical machine (a listener's, beside what
  `windows.md` records under QEMU/KVM); what a plain run there did not settle is still unseen:
  WASAPI exclusive playback at every rate and word on a real DAC, device hot-plug, the render cycle's timing, microphone and loopback capture (a loopback endpoint that
  stays silent while nothing plays, a microphone's autoconverted format), the window under
  per-monitor DPI and IME, the window's icon in the accent (`WM_SETICON` on the taskbar button), the recycle bin, the terminal keys, the window's named pipe (its
  owner-only security descriptor against another account), the ARM64 files (cross-built on an x64
  runner, never started), the installer's Start menu shortcut, the default-app selection and the
  `resonate://` link handler (whether a browser's shared or party link starts or reaches the window),
  a toast (whether one shows once a shortcut carries
  `org.resonate.Resonate`, its image from a `file:///` cover, its three buttons reaching the
  transport, a replacement when the cover lands), the connection's `NetworkCostType` (a metered
  hotspot, the change event) and the System Media Transport Controls (whether a `MediaPlayer` with its
  command manager off claims the session for an unpackaged process, the media keys and the overlay's
  buttons, seek bar, shuffle and repeat reaching the transport, the cover read through `StorageFile`,
  the title, artist and album on the overlay and the lock screen), the stream thread in MMCSS's
  `Pro Audio` class, the endpoint volume's change notification and its scalar level, the console
  tests on a real endpoint, a tag write carrying NTFS alternate streams and the DACL and owner, and a
  toast shown from the zip under the process's own AppUserModelID
- [S · blocked: hardware] The YouTube Music sign-in window (`resonate-signin`) on WebView2 is
  cross-checked only: whether Google lets the sign-in through there, whether its HttpOnly cookies
  are handed over and whether `yt-dlp` reads the jar as it did on Linux; where it fails the window
  is not offered on Windows (`providers.md`'s *Signing in to YouTube Music in a window*)
- [S · blocked: certificate] The Windows archives and installers are not Authenticode signed, so
  SmartScreen warns on a first run: no code-signing certificate exists. `sign.ps1` and `release.yml`
  sign with `WINDOWS_CERTIFICATE_BASE64` and `WINDOWS_CERTIFICATE_PASSWORD` once they are set

## macOS parity
- [L · blocked: hardware] The macOS build has run on one Mac, a MacBook Pro M4 under macOS 26, from
  the disk image: the window, drag and drop, playback, play and pause and the volume work there
  (`macos.md`). What a plain run there did not settle is still unseen: hog mode (taking a
  device, moving its nominal rate and then its physical format, each read back within 1.5 s, and
  putting all four back, mixing turned off and on again), whether the HAL unit's converter carries
  16-bit and packed 32-bit client words to an unmixed integer device bit for bit (and 24 bits
  through Float32 where a device keeps mixing), surround layouts in the device's channel order, the
  buffer size asked for, the callback's host time as the moment a buffer
  reaches the device, a device's volume and mute (element 0 or the stereo pair, and whether a
  settable scalar is the device's own), listeners for hot-plug and a rate another program moved, a
  microphone through the HAL input unit and its permission prompt, the desktop's sound through a
  process tap and its aggregate device (the *System Audio Recording* prompt, the tap's format, a
  macOS older than 14.2 refused by name), song-change notifications (the permission prompt, the
  buttons, the cover attached, a press reaching the zone that raised it), `resonate play` running
  the main loop for the media keys, playing on with the window closed, the measuring sweep, Now Playing
  (whether setting the playback state alone makes an unbundled process the Now Playing app, the
  media keys, the cover, the seek bar), the window's menu key equivalents while a field holds the
  caret and Control-Space against the system's input-source switch, the wordmark's new room after
  the traffic lights, files and `resonate://` links from Finder at a cold start, the
  socket a second launch reaches the window on (and its path under an unusually long home), Finder's
  Trash through `trashItemAtURL` and its *Put Back*, the machine kept awake, the language list,
  FAT and exFAT volumes named portably, the YouTube Music sign-in window on WKWebView, and the disk
  image's document types and link scheme registering
- [S · blocked: certificate] The macOS disk image is signed ad hoc and not notarised, so Gatekeeper
  refuses a first run until it is opened from *Privacy & Security*: no Developer ID exists.
  `sign.sh` and `release.yml` sign and notarise once `MACOS_CERTIFICATE_BASE64`,
  `MACOS_CERTIFICATE_PASSWORD`, `MACOS_NOTARY_KEY_BASE64`, `MACOS_NOTARY_KEY_ID` and
  `MACOS_NOTARY_ISSUER` are set

## Playback and output
- [M · blocked: pipewire-rs] A rebind or turn inside a row that moves the rate while
  `force-graph-rate` pins it (on by default), or switches the pin, still reopens the PipeWire stream:
  the pin is the node's `node.rate` property, which only `pw_stream_update_properties` moves, and
  pipewire-rs 0.10.1 (and its main branch) does not wrap it; no param, `Props` key or per-node
  metadata reaches a node's properties, and the `settings` metadata's `clock.force-rate` would force
  every client's graph and outlive a crash
- [M · blocked: Oboe] A turn of rate, word or channel count inside a row (the song's own rate while
  *Match the song's sample rate* is on, or a route moving between mixed, exclusive and bit-perfect)
  still closes the Oboe stream and opens another: an open stream's rate, format and channel count
  are fixed, and the callback is typed by them

## Formats
- [M · blocked: ape-decoder] A 32-bit stereo Monkey's Audio, integer or float, is refused:
  `ape-decoder` 0.3.2 narrows the side channel to 32 bits before undoing it
- [M · blocked: symphonia-codec-wavpack] A `.wvc` correction file beside a hybrid WavPack is never
  opened, so the file plays and is billed as lossy: 0.1.1, the only release, reads a held zero's
  correction from the wrong range
- [L · blocked: symphonia] Opus mapping families 2, 3 and 255 are refused by its `OpusHead` reader;
  families 2 and 3 would also need projection decoding

## Tagging
- [M · blocked: lofty] `.caf` has no writer (lofty 0.26.0 has no such file type); `.oga` alone could
  be mapped to Vorbis by hand; `.mka` is written by hand (`library.md`) and has no way to take a
  picture back out

## Providers and network
- [L · 0.21.0] The phones do not browse Spotify or drive a Connect device: the desktop's Spotify
  (browse, search, library, playlists, shelves, Soloist) is the first plan, and Android and iOS take
  the Web API crate and a Connect device of the listener's next, since Soloist itself runs only on
  the desktop targets
- [M · 0.21.0] A Spotify device is not its own MPRIS player and Discord activity: its song, position
  and transport are drawn in the window from Soloist's mirror alone, so the desktop's media keys,
  the shell's now-playing and Discord (`mpris.md`, `discord.md`) do not know what it plays
- [S · 0.21.0] The window's Soloist is started with no output (`Launch::output` is `None`), so it
  follows the system's default sink; the PipeWire node of the zone shown should be passed as
  `--pipewire-device` so Spotify plays where the zone does
- [L · blocked: Apple] An Apple Music library cannot be synced: reading a listener's library and
  playlists needs a MusicKit developer token, issued only to a paid Apple Developer membership, and
  a user token only Apple's own sign-in hands out, which neither the desktop nor Android can show;
  a public playlist's link is followed as it is
- [M · blocked: service] Spotify recommendations, related artists and the new releases beyond a
  followed artist's last eight weeks: the Personal tier removed `/recommendations`, related artists,
  audio features and `/browse/*` for apps made now, so *Discover* is only the top songs, the recently
  played, the followed artists' new albums and albums by the top artists not yet saved

## Search
- [M · blocked: service] A pasted Spotify, TIDAL or Apple Music playlist link lists only the songs its
  public page holds (TIDAL's embed page fifty, the others at most a hundred), since none offers a keyless
  route past it (their APIs want a registered client or the listener's sign-in; a Spotify account signed
  in reads its own and its collaborative playlists whole); Spotify's and Apple Music's name no ISRC either,
  so each of their songs is found by the strict title and artist search
- [L · blocked: service] A lyric reaches only a row the catalog holds; no keyless service indexes
  lyric text (LRCLIB's text search finds none)

## Language
- [S · blocked: gpui] In a right-to-left window gpui places a tooltip at the pointer whatever the
  direction, a field's `left` and `right` move the caret in the text's logical order, and a strip that
  scrolls across stays left to right, since its scroll reaches only rightward overflow: gpui builds
  every layout left to right (its `to_taffy` passes no direction)

## Identification
- [M · blocked: encoders] The quantiser steps are weighed only on the encoders this machine has
  (ffmpeg's AAC and MP2, faac, LAME, libvorbis, ffmpeg's Vorbis, twolame and libopus; fdk AAC on an
  earlier one): no Apple or FhG AAC, no FhG or other MP3 encoder and no aoTuV Vorbis; fdk AAC at 320
  kbps missed five of 36 loud masters there with the cause not found (a power-law lattice per scale
  factor band, each band's scale factor searched, is untried without fdkaac to weigh it on)

## Later: Sources and providers
- [L] Soloist's output is not captured through the engine on Linux, so the equaliser, DSP and
  zones' sinks never touch Spotify: capture would put the stream through `resonate-listen` and the
  engine, to be weighed against Spotify's Developer Policy before it is built
- [M · blocked: service] A Spotify playlist the account only follows is read off its public page,
  at most a hundred songs with no ISRC and nothing where it is private: Spotify's development mode
  answers `403` on `/playlists/<id>/items` unless the account owns or collaborates on it, and extended
  quota, which lifts that, is open only to organisations with 250 000 monthly listeners
- [S · blocked: TIDAL's CDN] A TIDAL song a DASH manifest delivers in segments seeks only once the
  codec has spooled it whole: the codec seeks by byte, and the remuxed FLAC's offsets are the sum of
  every earlier segment's `mdat`, which the manifest's timeline (times alone) does not give; asking
  each segment's head with a `Range` would map them, but whether TIDAL's segment hosts answer one is
  not known from here, and without it the map costs fetching every earlier segment, as the spool
  already does
- [M · blocked: services] The Bandcamp and Discogs links an `Identity` carries are read by nothing;
  no provider asks either
- [M · blocked: servers] Subsonic matches a recording id or ISRC but not the release-track id the
  inbox accepts: the API's `musicBrainzId` names the recording; nothing in a song names the release
  track

## Later: The vault
- [L · blocked: flacenc] `flacenc` 0.5.1, the latest, caps the Rice parameter at 14, the rate at 96
  kHz and the depth at 24 bits: a 24-bit rip loses to `flac -8` by ~15 % and is kept; a 192 kHz rip
  is never a FLAC
- [M · blocked: jxl-encoder] A progressive JPEG cover, and one with a `COM` segment, stays a JPEG in
  the vault: `jxl-encoder` 0.3.4, the latest, refuses the first and rebuilds the second one byte long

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
- [S · blocked: hardware] The phones' *Measure* (a sweep through an `AudioTrack` or an `AVAudioPlayerNode` of its
  own beside the engine, recorded by the microphone and fitted by `fit_recorded_sweep`; `eq.md`) is
  proved on the host against a known filter, and its Kotlin on the JVM, but not heard through a real
  phone's speaker and microphone: the iOS path is built and not run, the Android path was run end to end on an
  emulator, whose virtual microphone proves the path and says nothing of the sound, and neither phone corrects its own microphone or speaker
  except by a calibration file the listener has
- [M · blocked: encoders] Lossy restoration's thresholds are measured on real music from LAME,
  ffmpeg's AAC, FAAC and libvorbis (`dsp-lab/restoration_corpus.py`, `audio.md`), not on Fraunhofer,
  Apple, Nero or libfdk encodes: none of those encoders is installed here
- [S · blocked: source] Apple's AAC declares no lowpass (`resonate_core::Encoder`, `audio.md`) since
  it has no public source to read a ladder from, so a master's lowpass under it is still read as a
  wall; libvorbis outside stereo at 40 to 50 kHz, multistream Opus, and any release later than
  ffmpeg's Lavf 63.21, FAAC 2.2 or libopus 1.6 likewise declare none
- [S · blocked: service] AutoEq is the only online correction source. The one keyless public source of measurements
  found, squig.link (`/data/phone_book.json` and REW text per device, the CrinGraph tool's
  convention every squig site copies), has no documented API or terms and names no rig or
  compensation, so a correction fitted toward a target from it would be a guess about the rig
  (`eq.md`); a download of its text already fits through `--fit-measurement`
- [M · blocked: symphonia] A downmix folds by position, or unplaced channels in turn: a stream's own
  downmix coefficients are not read, because the only decoded stream that could carry them is a
  multichannel AAC whose program config element (`matrix_mixdown_idx`, `pseudo_surround`)
  symphonia-codec-aac 0.6.1 refuses (`aac: program config`, and more than two channels is `aac too
  complex`)

## Later: Network output
- [L · blocked: Apple] AirPlay 2 cannot be played to: its pairing, encryption and buffered audio
  are Apple's own, with no published specification to build against

## Later: Lyrics
- [L · blocked: gpui] The sung line cannot grow as it lights: gpui 0.3.0 on Linux draws a glyph on a
  whole pixel vertically (`SUBPIXEL_VARIANTS_Y = 1`) and cosmic-text hints every size, so a type
  size in motion shimmers and hops; the line only brightens
- [M · blocked: format] Where a sheet gives a line no end (a plain LRC never; only an enhanced one
  with a closing stamp, or a Lyricsfile), when it goes out is guessed from its text length: a held
  note can be put out under the dots early
- [L · blocked: sources] `Lyrics` holds no translation beside the original. Only an LRC line marked
  `[v1:]` or `[v2:]` names its singer; elsewhere a second voice is read off overlapping lines alone
  and a third is folded onto the two

## Later: Listen and recognition
- [M · blocked: Shazam] Reached through an undocumented endpoint (`amp.shazam.com`); a change on its
  side stops recognition
