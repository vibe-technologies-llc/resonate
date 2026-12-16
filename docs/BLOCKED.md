# Blocked

Work that waits on something outside this tree: hardware, an upstream crate, a service, an account,
a format. Nothing here is worked until its blocker moves; an entry whose blocker has moved goes back
to the file for its kind, with a target. Each `##` is that kind and each `###` a category. Format
and ordering are in [ROADMAP.md](ROADMAP.md).

## Bugs

### Security

- [M · blocked: design] A device that joins a shared playlist after a hostile editor compacted it
  takes the forged member keys from the snapshot: the first key heard for a `MemberId` stands, so
  devices that already held the list keep the true keys, but a newcomer's first is the forger's, and
  a removal it later makes seals the other members' seats to them; closing it needs `Member` ops
  signed by the member's own key, a change of the op format
- [S · blocked: design] A host on the network may take several addresses and so pass the media server's
  per-neighbour share of its answers (`door.rs`); nothing on a LAN names a host better than its address

### Catalog

- [M · blocked: platform] On macOS and Windows a retag that grows a hard-linked track's head while it
  plays still shifts the bytes under the decoder: neither can tell who holds a file
  (`Shifting::readers_can_be_asked` is false), so the copy is written back over the same inode as
  before rather than refusing every such write; Linux and Android wait for the readers under a lease

### Formats

- [M · blocked: symphonia] A file embedding a huge picture still costs one materialisation:
  symphonia 0.6.1 reads it into its own buffer before `probe_cover_art` can weigh it; its
  `limit_visual_bytes` is honoured by no reader
- [M · blocked: symphonia] A song of fragmented MP4 (YouTube Music's AAC) cannot be sought once its
  decoder has read to the end: isomp4 answers "no atom pending read"; a seek in mid-song works, and a
  seek back after the end does not

### Window

- [M · blocked: cosmic-text] A name read right to left that opens on a figure (*2001 שירים*) is drawn
  without it on Linux: cosmic-text 0.19 drops the figures leading such a line. The window's own
  lines isolate theirs (`format::opening_year`, and every catalog's placeables), a tag's text does not

### macOS

- [S · blocked: a Mac] The desktop capture reads the aggregate's first input stream, never checked
  to be the tap: `Heard::from` takes `streams(Direction::Input).next()`
  (`crates/resonate-listen/src/coreaudio_capture.rs:62-81`) of the aggregate over the default output
  and the tap (`crates/resonate-apple/src/process_tap.rs:137-170`), so an output with inputs of its
  own, a USB headset, may record its microphone when the listener chose the desktop and send it to a
  recogniser; settling it needs a Mac with such an output

## Features

### Android parity

- [M · blocked: hardware] Android offers no DoP: a marked stream needs the USB bit-perfect mixer at a
  32-bit word (Oboe-rs has no packed 24-bit one) and a DAC that decodes it to prove the markers
  arrive untouched

### iOS parity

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
  RemoteIO units mix into that route) unless it plays on a network renderer, which the entry below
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

### Windows parity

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

### macOS parity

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

### Playback and output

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

### Formats

- [M · blocked: ape-decoder] A 32-bit stereo Monkey's Audio, integer or float, is refused:
  `ape-decoder` 0.3.2 narrows the side channel to 32 bits before undoing it
- [M · blocked: symphonia-codec-wavpack] A `.wvc` correction file beside a hybrid WavPack is never
  opened, so the file plays and is billed as lossy: 0.1.1, the only release, reads a held zero's
  correction from the wrong range
- [L · blocked: symphonia] Opus mapping families 2, 3 and 255 are refused by its `OpusHead` reader;
  families 2 and 3 would also need projection decoding

### Tagging

- [M · blocked: lofty] `.caf` has no writer (lofty 0.26.0 has no such file type); `.oga` alone could
  be mapped to Vorbis by hand; `.mka` is written by hand (`library.md`) and has no way to take a
  picture back out

### Providers and network

- [L · blocked: Apple] An Apple Music library cannot be synced: reading a listener's library and
  playlists needs a MusicKit developer token, issued only to a paid Apple Developer membership, and
  a user token only Apple's own sign-in hands out, which neither the desktop nor Android can show;
  a public playlist's link is followed as it is
- [M · blocked: service] Spotify recommendations, related artists and the new releases beyond a
  followed artist's last eight weeks: the Personal tier removed `/recommendations`, related artists,
  audio features and `/browse/*` for apps made now, so *Discover* is only the top songs, the recently
  played, the followed artists' new albums and albums by the top artists not yet saved

### Search

- [M · blocked: service] A pasted Spotify, TIDAL or Apple Music playlist link lists only the songs its
  public page holds (TIDAL's embed page fifty, the others at most a hundred), since none offers a keyless
  route past it (their APIs want a registered client or the listener's sign-in; a Spotify account signed
  in reads its own and its collaborative playlists whole); Spotify's and Apple Music's name no ISRC either,
  so each of their songs is found by the strict title and artist search
- [L · blocked: service] A lyric reaches only a row the catalog holds; no keyless service indexes
  lyric text (LRCLIB's text search finds none)

### Language

- [S · blocked: gpui] In a right-to-left window gpui places a tooltip at the pointer whatever the
  direction, a field's `left` and `right` move the caret in the text's logical order, and a strip that
  scrolls across stays left to right, since its scroll reaches only rightward overflow: gpui builds
  every layout left to right (its `to_taffy` passes no direction)

### Identification

- [M · blocked: encoders] The quantiser steps are weighed only on the encoders this machine has
  (ffmpeg's AAC and MP2, faac, LAME, libvorbis, ffmpeg's Vorbis, twolame and libopus; fdk AAC on an
  earlier one): no Apple or FhG AAC, no FhG or other MP3 encoder and no aoTuV Vorbis; fdk AAC at 320
  kbps missed five of 36 loud masters there with the cause not found (a power-law lattice per scale
  factor band, each band's scale factor searched, is untried without fdkaac to weigh it on)

### Later: Sources and providers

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
- [S · blocked: a TorBox account] `resonate-torbox` is proved against a fake server alone: whether TorBox's
  download hosts answer a `Range`, or redirect to a host the client then refuses, is not known

### Later: The vault

- [L · blocked: flacenc] `flacenc` 0.5.1, the latest, caps the Rice parameter at 14, the rate at 96
  kHz and the depth at 24 bits: a 24-bit rip loses to `flac -8` by ~15 % and is kept; a 192 kHz rip
  is never a FLAC
- [M · blocked: jxl-encoder] A progressive JPEG cover, and one with a `COM` segment, stays a JPEG in
  the vault: `jxl-encoder` 0.3.4, the latest, refuses the first and rebuilds the second one byte long

### Later: Equaliser and DSP extras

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

### Later: Network output

- [L · blocked: Apple] AirPlay 2 cannot be played to: its pairing, encryption and buffered audio
  are Apple's own, with no published specification to build against

### Later: Lyrics

- [L · blocked: gpui] The sung line cannot grow as it lights: gpui 0.3.0 on Linux draws a glyph on a
  whole pixel vertically (`SUBPIXEL_VARIANTS_Y = 1`) and cosmic-text hints every size, so a type
  size in motion shimmers and hops; the line only brightens
- [M · blocked: format] Where a sheet gives a line no end (a plain LRC never; only an enhanced one
  with a closing stamp, or a Lyricsfile), when it goes out is guessed from its text length: a held
  note can be put out under the dots early
- [L · blocked: sources] `Lyrics` holds no translation beside the original. Only an LRC line marked
  `[v1:]` or `[v2:]` names its singer; elsewhere a second voice is read off overlapping lines alone
  and a third is folded onto the two

### Later: Listen and recognition

- [M · blocked: Shazam] Reached through an undocumented endpoint (`amp.shazam.com`); a change on its
  side stops recognition

## Performance

### iOS

- [M · blocked: an iPhone] Opening Now Playing still holds the main thread: the longest gap between frames is 93 to
  105 ms the first time and about 80 ms after, and opening its lyrics 41 to 51 ms (a 120 Hz iPhone, release,
  3,000 songs, three runs; 146 to 155, 115 to 130 and 45 to 62 ms with the navigation stack). What is left is
  the cover's own views being built and laid out in the zoom's first frame, its glass (about 13 ms) and
  `TransportRow`'s `ViewThatFits` (about 6 ms) the largest parts with a name; resolving its symbols ahead of
  the first opening gained nothing
- [M · blocked: an iPhone] Showing a Library shelf again holds the main thread 55 to 75 ms, about 46 of them the shelf's band,
  masthead and `List` being made with no rows at all; keeping every visited shelf mounted would save it at
  the cost of each one's updates
- [M · blocked: an iPhone] Pushing an album or an artist holds the main thread 54 to 78 ms and swiping back 40 to 45, and Up next
  opens in about 70 (a 120 Hz iPhone, release, 3,000 songs)

### Performance and scale

- [L · blocked: gpui] Every frame the visualiser or lyrics pane asks for is a whole-window GPU
  paint: gpui 0.3.0, its repository's `main`, draws the scene whole; damage tracking open upstream (zed
  #62455)

## Testing

### Playback and output

- [L · blocked: hardware] No forced graph rate change proved against hardware (the only card here
  offers 48 kHz alone), nor DoP against a DAC that decodes it
- [S · blocked: hardware] A zone handover's alignment is proved against a fake graph whose
  callbacks run late by varying amounts while their device timestamps stay true (within two
  frames); no two devices here are heard side by side, so how closely two real sound cards meet
  (how true their own timestamps and latency readings are, and clock drift over the overlap) has
  not been measured
- [S · blocked: hardware] A phone driven from another device is proved on the host over a real engine
  and the peer wire alone: audio focus asked for a play pressed elsewhere (`soundBegan`) and the
  iPhone's session activated for one (`SessionAsked`) have not been heard on a device
- [S · blocked: hardware] Android zones on two outputs are proved on the host alone: no USB DAC or
  Bluetooth device is attached here, so whether Android plays two Oboe streams asking two device ids
  (`setDeviceId`) on those two devices at once, rather than routing media to one, has not been heard
- [S · blocked: hardware] Android's *Curves for other outputs* page (`OutputCurvesScreen`) has not
  been seen: the emulator offers one output, so no other output keeps a curve and the equaliser
  never shows the row; its arithmetic is held by `OutputCurvesTest` alone
- [S · blocked: hardware] The phones' signal path on Now Playing (`signal_path.rs`, `SignalPathSheet`) was
  seen on the emulator's speaker alone: a route change to a USB DAC or Bluetooth redrawing it is proved
  by host tests, and the iPhone's sheet has been built and its words tested but never seen on a device
- [S · blocked: hardware] An iPhone following the song's rate (`follow-song-rate`) is not proved on
  a USB DAC: no device is attached here, so neither the route taking `preferredSampleRate` nor the
  gap of the RemoteIO reopen it causes has been heard
- [S · blocked: hardware] Learning what a device plays is proved against loopback fakes alone
  (`resonate-upnp/tests/renderer.rs`, `resonate-cast/tests/receiver.rs`): no streamer or receiver
  has been tried, so whether a real one that cannot decode a rate says `ERROR_OCCURRED` or
  `IDLE`/`ERROR`, stops fetching or lets its clock stand within the 10 s a trial lasts is unheard
- [S · blocked: hardware] No Google Cast receiver has been played to: the Cast stream is proved
  against a loopback fake alone (`resonate-cast/tests/receiver.rs`), and no Chromecast, Nest
  speaker or speaker group is on the network here, so whether the Default Media Receiver takes an
  endless `LIVE` FLAC from the player's address, how `currentTime` runs on it, and the TLS 1.2
  handshake of an older receiver have not been heard
- [S · blocked: hardware] Cast on a phone has never been heard against a real receiver: the
  phones' receivers are proved on the host by what `resonate-mobile` holds of them (an address
  parsed, held, refused when it is neither an address nor a name, listed with the renderers and
  forgotten) and by `resonate-cast`'s loopback fake alone, so the mDNS browse over Wi-Fi (Android's
  `MulticastLock` held), a receiver given by name from a phone, a Default Media Receiver fetching
  the phone's stream across the network and an iPhone's browse being refused without the multicast
  entitlement have not been seen
- [S · blocked: hardware] A phone's zone on a network renderer is proved on the host alone, over a
  fake renderer on loopback: no renderer is on this network and neither phone ran it, so the
  search over Wi-Fi (Android's `MulticastLock` held), a renderer fetching the phone's stream across
  the network, playback with the screen off (no Wi-Fi lock is taken) and an iPhone's search being
  refused without the multicast entitlement have not been seen

### iOS

- [M · blocked: hardware] The Core Audio tests (`resonate-coreaudio`'s `stream`: a tone through
  the shared sink, a hog-mode rate switch and its restoration, a 24-bit ramp read back bit for bit
  through a loopback device) need an output device, and the hog and bit-exact halves a device named
  *BlackHole*; they skip without one, so they have run nowhere
- [S · blocked: Xcode's processor] `ios/app-intents.py` is held by a fixture of `Siri.swift`'s const
  values and its own output, never by Apple's: it was compared with `appintentsmetadataprocessor`
  by hand, on another xtool app's fixtures (a plain intent, a `String` parameter, App Shortcuts),
  and `AudioPlaybackIntent` as `AudioStarting`, `ToolIntent` as
  `com.apple.link.systemProtocol.ToolIntent` and a parameter's `description` as
  `parameterDescription` were never set beside Apple's output for them (read from the identifiers
  and coding keys of Xcode 27.3's `LinkMetadataDT` and its tool count validator). The processor is
  an arm64 Mach-O
- [S · blocked: hardware] Siri's model calling Resonate's intents as tools is unseen: no iPhone on
  iOS 27.3 with Apple Intelligence has asked Siri to queue, play next, search the library or say
  what is playing, so neither that iOS reads the tools from `app-intents.py`'s metadata nor how the
  model fills `music` and `query` from the descriptions has been watched, nor that iOS 26 ignores
  the extra system protocol

### Identification

- [S · blocked: registered key] AcoustID never reached with a real key; its fixture is written from
  the documentation and `tests/live.rs` has no AcoustID test

### Catalog

- [S · blocked: flatpak] Trashing through the portal is proved from a `bwrap` sandbox built to
  Flatpak's pattern (`.flatpak-info`, a filtering `xdg-dbus-proxy`, `bwrapinfo.json`), not from a
  `flatpak run` of the real manifest: no `flatpak` is installed here, so the document portal and the
  manifest's own permissions have never been in the path

### Providers and network

- [S · blocked: a listener's account] `resonate-ytmusic`'s gated live test (`tests/live.rs`,
  `RESONATE_YTMUSIC_TESTS`, with `RESONATE_YTMUSIC_COOKIES`, `RESONATE_YTMUSIC_SONG`,
  `RESONATE_YTMUSIC_PLAYLIST`) has never been run: it lists an album song, reads the head of its best
  tier and reads a playlist of the account, and nothing here holds an account or has run it at all
- [S · blocked: NetworkManager] `resonate-mpris`'s `metered.rs` has only been run against a
  stand-in `org.freedesktop.NetworkManager` on a private bus: the `Metered` values a real manager
  sends for a phone hotspot or a connection the listener marked metered, and that it announces a
  change as a `PropertiesChanged` on the manager object, were taken from its documentation
- [S · blocked: network] That the hosted hifi service still answers a request carrying neither
  `Origin` nor `Referer` is proved by its gated live test alone (`RESONATE_HIFI_LIVE_TESTS`), which
  nothing here has run
- [S · blocked: an account without Opus 774] A kept song's AAC tier (`Aac141`, `.m4a`) has not been
  measured: nothing here has downloaded one, so whether the tag writer takes DASH's fragmented MP4 and
  the decoder probes it is unproved; it is reached only where `774` is absent
- [S · blocked: registered app] No real Spotify account has been read: the sign-in and the reads are
  proved against a fake server on loopback whose fixtures are written from the published Web API
  reference, and `resonate-online`'s gated live test (`RESONATE_ONLINE_TESTS`,
  `RESONATE_SPOTIFY_CLIENT_ID`, `RESONATE_SPOTIFY_TOKEN_FILE`) has never run; a registered app's
  development mode (`403` on a playlist the account only follows), `SPOTIFY_REDIRECT` accepted as
  registered and the rotation of its refresh tokens are as Spotify documents them, unmeasured; on a
  phone, the browser reaching the boundary's loopback listener (an `ASWebAuthenticationSession` on
  iOS, a browser in front of a backgrounded process on Android) has not been seen on a device
- [S · blocked: network] YouTube Music's radio as the suggestion algorithm has not been seen whole:
  the exit this machine reaches the network by was answered with no song for a search and with the
  seed alone for a radio, signed out, so what `recommended` reads is proved against pages written as
  the site's own player is served them (`resonate-ytmusic`'s `tests/provider.rs`); nor has a song
  been played in place through a real `yt-dlp` and its media host from here
- [S · blocked: a registered app] No real Soloist build, API key or Premium account has driven
  `resonate-spotify`: its suite runs against a fake `soloist`, a fake WebSocket and a loopback Web
  API. Quality level 5 (*Lossless*) is the only one confirmed to move the client's prefs; levels 2 to
  4 (*Normal*, *High*, *Very high*) are inferred from Spotifast's documentation and unmeasured, and
  the format Soloist delivers cannot be read from it

### Testing

- [S · blocked: a second compositor] The drag test has run on KWin alone: no other compositor
  (`sway`, `weston`, `mutter`, `cage`, `labwc`) is installed here, so another's data-device and
  drag-icon behaviour is untried
- [M · blocked: network namespaces] Hole punching is proved over loopback alone; two devices
  behind real NATs, a phone on a mobile network and a Linux desktop, have not been driven against a
  live server. NATs built from user namespaces and nftables need a `veth` pair, which the running
  kernel here has no module for (no `/lib/modules`) and no root to load
- [S · blocked: network namespaces] Nearby meeting over IPv6 is proved over the loopback and the
  datagram path alone; the link local multicast group and a peer dialled by a link local address with
  its scope have not crossed a real interface (nor an IPv6-only network)
- [S · blocked: a phone] Android's background sync is proved by its rules in tests and by forced
  job runs on the emulator alone: when a real phone's Doze, standby buckets and maker's battery
  savers let the 15-minute wake run, and a carry-on finishing songs mid-transfer after the app is
  left, have not been seen
- [S · blocked: a device] The listening test is proved on the host alone (`resonate abx`'s session and
  keys, the boundary's object, the window's group under the test platform and the phones' wording): the commands it sends are checked at the
  engine's published settings, but no run has been heard on PipeWire with a real song, nor the
  sections driven on an emulator or an iPhone
- [M · blocked: hardware] A microphone recording not proved against real sound reaching a microphone
- [M · blocked: screen reader] No front end has been heard with a screen reader: the desktop's cells,
  links, lyric lines, plots, bars, cards, headings, dialogs, the caret and selection and the menu a
  reader follows are built and read back in tests only (Orca over AT-SPI; gpui's test platform never
  activates the tree), and neither TalkBack on the Compose screens nor VoiceOver on the SwiftUI app
  has read the accessibility work of 0.4.0 (the lyric elements, the adjustable bars, the hidden
  background under Now Playing, the announcements), and the iOS landscape and iPad layouts (Now
  Playing's two columns, the Library tab's split view, the sheets' form and page sizes, and the
  accessibility-size layouts in each) have been proved by their rules in tests and a clean build,
  never seen on an iPhone turned on its side or an iPad
- [M · blocked: hardware] The iOS Home feed and the Library's four shelves are proved by their logic
  in tests and a clean build, and the Library's tab row was rebuilt after it juddered on an iPhone;
  still to be seen there: the row's one capsule sliding across after a shelf's scroll view is
  swapped and following a drag, the Library's own search field hidden until a shelf scrolls up or is
  pulled down at its top, under a bar of one height, its recent searches while focused, the thumb
  appearing from `onScrollGeometryChange` on a `List` and the frame after a drag moves the Songs
  window, the selection bar against the minimising tab bar and the mini
  player, each shelf's toolbar, *Jump back in*'s tiles sizing themselves in their row, the
  *Recently added* carousel coming to rest on a cover and its play button over a bright one, and
  the album and playlist grids' columns at each width
- [S · blocked: hardware] Now Playing's opening rest ending as `PresentationProbe` hears the zoom
  end (and resting again as the cover closes), the cover's bucket estimated before the first
  opening and the volume driver mounted after the zoom are proved by a clean build alone: whether a
  representable's controller is told `viewDidAppear` as the full-screen cover's zoom ends, and the
  frame rate of the zoom with them, are still to be seen in Instruments on an iPhone
- [S · blocked: hardware] The lyrics moving Now Playing's controls away (`ControlsTuck`) is proved by
  `LyricFootTests` and a clean build: the slide and fade, the pane reaching under the band, the
  fade mask moving with them and the controls coming back after `HANDS_OFF` are still to be seen on
  an iPhone
- [S · blocked: hardware] The sideloaded IPA and its AltStore source are proved by their shape in
  tests: no release has yet been added as a source to SideStore or AltStore, signed with a free
  Apple ID and installed, so the declared permissions matching what AltStore reads from the IPA and
  the Enhanced Security entitlements passing a free profile are unseen
- [S · blocked: hardware] The iPhone Duo's poses are proved by their rules in tests and a clean
  build against the iOS 27.2 SDK, never seen on a Duo or the Duo simulator (Xcode's Device Hub needs a
  Mac): Now Playing's columns meeting at the fold held as a book, the cover above the fold and the
  controls below it on a table, Up next stopping short of the fold, and the inner screen edge to edge
- [S · blocked: a desktop] The desktop's colour scheme and text scale are proved on how a
  value is read alone: no GNOME or KDE session is reachable from the agent shell, so the portal's
  `color-scheme` and `SettingChanged`, GNOME's `text-scaling-factor` and KDE's `font` point size
  (taken against an ordinary ten) have not been read from a live portal, and the light palettes have
  been held by the contrast tests but not looked at in a window
- [S · blocked: a GPU render node] The committed `ui-lab` references predate the tracks listing's present columns and the
  sidebar's centred icons, so `ui-lab check` fails on most of them; taking them again
  (`cargo ui-lab record`) needs a machine with a GPU render node, which KWin's virtual backend
  composites through

### Dependencies

- [S · blocked: flacenc] `heapless` 0.8.0, which `flacenc` 0.5.1 (the latest, and upstream's
  `main`) brings, carries nine unsound advisories fixed in 0.9.4 (RUSTSEC-2026-0574 to 0582), ignored
  by id in `.cargo/audit.toml` until a `flacenc` on `heapless` 0.9 is published
- [S · blocked: gpui] `cargo audit`'s other warnings are other crates' trees, each ignored by id in
  `.cargo/audit.toml`: zbus 5 under gpui's accesskit, beside `resonate-mpris`'s zbus 6 (two
  built), with `zvariant`, `zvariant_derive` and `zbus_names` unmaintained since they were merged into
  zbus 6; `ttf-parser` under gpui's `usvg`; and the
  build-time `paste` (lofty) and `basic-toml` (uniffi's askama)

### Later: Structure

- [M · blocked: jxl-oxide reading jxl-encoder's ANS-coded output] The vault builds two JPEG XL
  encoders, `zune-jpegxl` for a cover's pixels and `jxl-encoder` for a JPEG's transcode. Measured on
  600 to 1400 px covers, `jxl-encoder` 0.3.4's lossless effort 7 is about half zune's size (0.6 to
  2.6 s a cover; effort 9 a further 20 % for ten times the time) and would let a cover with an ICC
  profile become JXL too, and libjxl's `djxl` reads it back bit for bit; but `jxl-oxide` 0.12.6, which
  validates every cover and draws it back, fails from effort 3 up (`UnexpectedEof` rendering ANS
  entropy coding), and without ANS the output is no smaller than zune's and twenty times slower

### Later: Packaging

- [S · blocked: tooling] The sync server's RPM spec has never run: no `rpmbuild` here, and its
  workflow job (`fedora-server-rpm`) fires on a release or a manual dispatch alone

### Later: Together on the phones

- [S · blocked: hardware] A song streamed to a desktop guest is proved over loopback and the relay in
  `together.rs`, never at a real party: whether a song's start stalls on a slow link, and the window
  showing its tags, cover and lyrics
- [S · blocked: hardware] A song streamed to a phone guest is proved between two phones in one process over loopback
  (`resonate-mobile`'s `together.rs`), never on a real Android phone or iPhone on a mobile link
- [S · blocked: hardware] Trying Wrapped, shared playlists and parties on a real iPhone: they build clean and their logic is tested, but the views have never run.
- [S · blocked: hardware] A party between two real devices in different places, measuring the offset by ear or by loopback.
