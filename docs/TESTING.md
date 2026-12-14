# Testing and build

Proof and plumbing: what no test, fuzz target, hardware or CI step yet covers, and dependencies and
packaging that need a decision. Format and ordering are in [ROADMAP.md](ROADMAP.md).

## Playback and output
- [S · 0.22.1] The restoration corpus test's cut detector reads an original whose top falls off as
  kept, and its 1 kHz cells cannot see a hole narrower than that, though AAC's scale-factor bands
  are 344 to 689 Hz wide (`crates/resonate-dsp/tests/corpus.rs`)
- [S · 0.23.0] Named setups and the channel fold on the iPhone (`OutputSetupsSection`, the *Channels*
  picker) compile with no warning and their logic passes on the host (`ios/check-build.py`,
  `ios/test-logic.py`), but have never been seen on a device; Android's were seen on the emulator in
  English, Hebrew, dark and at font scale 2, a setup stored before the fold reading as the file's own
  channels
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

## iOS
- [M · blocked: hardware] The Core Audio tests (`resonate-coreaudio`'s `stream`: a tone through
  the shared sink, a hog-mode rate switch and its restoration, a 24-bit ramp read back bit for bit
  through a loopback device) need an output device, and the hog and bit-exact halves a device named
  *BlackHole*; they skip without one, so they have run nowhere
- [S · blocked: Xcode's processor] `ios/app-intents.py` is held by a fixture of `Siri.swift`'s const
  values and its own output, never by Apple's: it was compared with `appintentsmetadataprocessor`
  by hand, on another xtool app's fixtures (a plain intent, a `String` parameter, App Shortcuts),
  and `AudioPlaybackIntent` as `AudioStarting` was never set beside Apple's output for it. The
  processor is an arm64 Mach-O

## Identification
- [S · blocked: registered key] AcoustID never reached with a real key; its fixture is written from
  the documentation and `tests/live.rs` has no AcoustID test

## Catalog
- [S · blocked: flatpak] Trashing through the portal is proved from a `bwrap` sandbox built to
  Flatpak's pattern (`.flatpak-info`, a filtering `xdg-dbus-proxy`, `bwrapinfo.json`), not from a
  `flatpak run` of the real manifest: no `flatpak` is installed here, so the document portal and the
  manifest's own permissions have never been in the path

## Mobile catalog
- [S · 0.22.1] The look for new releases is proved on iOS by the host alone (`NewReleasesTests`):
  neither the *New releases* shelf on Home nor the notice a release raises has been seen on an iPhone
- [S · 0.22.1] Wrapped recalled in December is proved on the iPhone by the host alone
  (`WrappedReminderTests`): the status offer and the deck it opens over the screen standing have not
  been seen on a device; Android's snackbar and deck were seen on the emulator over Home and Output

## Device sync

## Providers and network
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

## Tooling
- [S · 0.23.0] `cargo xtask sweep`'s budgets (`build.md`'s *The build folders*) are set from one
  session's sizes, and `fuzz-target` (16 GiB) and `dsp-lab-target` (4 GiB) from reasoning alone: whether
  a day of phone iteration leaves every folder under its budget, what one real fuzz build and one lab
  release leave, and whether the sweep's own wake at a session start stays cheap on a busy disk (3 to
  35 s measured), is unseen
- [S · 0.23.0] The UI lab's shot waits a fixed three seconds to settle, so a loaded machine can
  catch a cover mid-fade: `cargo ui-lab check` shoots a reference twice before calling it changed
  and `record` keeps a shot only once two agree; the window telling when its covers are decoded and
  no motion runs would make one shot enough
- [S · 0.23.0] The UI lab's references (`crates/resonate-ui-lab/references/`) were recorded on one
  machine's GPU: whether another GPU or Mesa version draws them to the pixel is unmeasured, so the
  exact comparison's tolerances may need loosening once a second machine checks them
- [L · 0.23.0] Android screenshot tests cover Now Playing and the library's songs shelf alone
  (`android.md`'s *Previews and screenshots*): each other screen wants the same split, a state class
  and a presses interface, a stage composable, a preview and a test per scene in light and dark. Left:
  the library's albums, artists and playlists (each reading `catalogRead` through the view model),
  Now Playing's lyrics pane (`playing-with-lyrics`, the reader learning the scene's `lyrics`), the
  mini player, Home's feed and shelves, search, the album, artist and playlist pages, the queue,
  zones, speed, bookmarks and signal-path sheets, settings, the party screens (`party-guest`, the
  reader learning `party`) and the `offline` and `errors` banners (the reader learning `failure` and
  `online`)
- [S · 0.23.0] Android's songs shelf takes its count from its rows, so `huge-library`'s screenshot
  reads the hundred songs the lab export holds rather than its 3,000: the count wants to arrive
  apart from the rows
- [S · 0.23.0] Android's screenshot references were recorded and verified on this machine alone:
  CI's runner verifies them under `:app:testDebugUnitTest`, and a font that moves pixels there
  fails until the comparison is widened or the references are recorded where they are verified
- [S · 0.23.0] Android lab scenes: a debug build opens no scene, where iOS opens one from `-lab`
  (`ios.md`'s *Lab scenes*); an intent extra read through `MobilePlayer.staged`, the native library
  built with `resonate-mobile`'s `lab` feature, would let the emulator show a scene with no reinstall
- [S · 0.23.0] iOS's lab launch is compiled in a debug build alone: `python3 ios/check-build.py`
  has not been run in release since it landed, so `LabStage`'s ordinary path under `#else` is read
  but not compiled
- [S · blocked: hardware] iOS lab scenes on a device: `python3 ios/install.py --lab hebrew-rtl`
  installs a debug build that opens the scene and `xtool launch org.resonate.ios -- -lab offline`
  changes scene with no reinstall (whether `xtool launch` ends a running copy is unseen);
  `idevicescreenshot` captures it once the iOS 17+ personalised developer disk image is mounted with
  `ideviceimagemounter` and Developer Mode is on (whether `screenshotr` answers on iOS 26 through
  libimobiledevice 1.4.0 is unseen); a staged library showing no failure banner from the Swift
  side's own work, with online shown on and the native client off, is unseen

## Testing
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

## Release
- [S · 0.20.1] The signed legs have not run. The `release-signing` environment holds the Android
  keystore and admits `v*` tags alone, and every leg run from a branch passed (`android-apk.yml`,
  `macos-dmg.yml`, `release.yml`: the build and sign jobs apart, an empty environment name read as
  none), but no `v*` tag has yet reached a signing job: `apksigner sign` with the release keystore,
  `build.ps1 -Stage` and the macOS `image` stage under a certificate. A throwaway tag would burn a
  release name (releases are immutable), so the next release's tag is the run. The repository's own
  copies of the four Android secrets stay while `release/0.15` to `release/0.17` sign from them.
  Done when a release's signed APK installs over the one before.

## Dependencies
- [S · blocked: flacenc] `heapless` 0.8.0, which `flacenc` 0.5.1 (the latest, and upstream's
  `main`) brings, carries nine unsound advisories fixed in 0.9.4 (RUSTSEC-2026-0574 to 0582), ignored
  by id in `.cargo/audit.toml` until a `flacenc` on `heapless` 0.9 is published
- [S · blocked: gpui] `cargo audit`'s other warnings are other crates' trees, each ignored by id in
  `.cargo/audit.toml`: zbus 5 under gpui's accesskit, beside `resonate-mpris`'s zbus 6 (two
  built), with `zvariant`, `zvariant_derive` and `zbus_names` unmaintained since they were merged into
  zbus 6; `ttf-parser` under gpui's `usvg`; and the
  build-time `paste` (lofty) and `basic-toml` (uniffi's askama)

## Later: Structure
- [S] A test's output can differ between its crate's own build and a workspace build that unifies
  other crates' features (gpui turns on `serde_json`'s `preserve_order`, which reordered the lab
  exports' keys until they were sorted on writing): nothing runs a fixture compared as text under
  the workspace's feature set beside its crate's own, so the next one is found only by a loaded
  whole run failing
- [M · blocked: jxl-oxide reading jxl-encoder's ANS-coded output] The vault builds two JPEG XL
  encoders, `zune-jpegxl` for a cover's pixels and `jxl-encoder` for a JPEG's transcode. Measured on
  600 to 1400 px covers, `jxl-encoder` 0.3.4's lossless effort 7 is about half zune's size (0.6 to
  2.6 s a cover; effort 9 a further 20 % for ten times the time) and would let a cover with an ICC
  profile become JXL too, and libjxl's `djxl` reads it back bit for bit; but `jxl-oxide` 0.12.6, which
  validates every cover and draws it back, fails from effort 3 up (`UnexpectedEof` rendering ANS
  entropy coding), and without ANS the output is no smaller than zune's and twenty times slower

## Later: Packaging
- [S · blocked: tooling] The sync server's RPM spec has never run: no `rpmbuild` here, and its
  workflow job (`fedora-server-rpm`) fires on a release or a manual dispatch alone

## Later: Together on the phones

- [S] A song streamed to a desktop guest is proved over loopback and the relay in
  `together.rs`, never at a real party: whether a song's start stalls on a slow link, and the window
  showing its tags, cover and lyrics
- [S] A song streamed to a phone guest is proved between two phones in one process over loopback
  (`resonate-mobile`'s `together.rs`), never on a real Android phone or iPhone on a mobile link
- [S] Trying Wrapped, shared playlists and parties on a real iPhone: they build clean and their logic is tested, but the views have never run.
- [S] A party between two real devices in different places, measuring the offset by ear or by loopback.
