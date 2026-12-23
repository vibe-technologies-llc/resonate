<img src="packaging/resonate.svg" alt="" width="96">

# Resonate

A music player for people who care how their files reach the speaker, on Linux, Windows, macOS,
Android and iOS.

![Resonate's window with a song playing](crates/resonate-ui-lab/references/playing-with-lyrics.png)

| An artist's page | Lyrics |
|---|---|
| ![An artist's page wearing the artist's cover](crates/resonate-ui-lab/references/huge-library.page-artist.png) | ![The lyrics of the song playing](crates/resonate-ui-lab/references/playing-with-lyrics.pane-lyrics.png) |

- **Bit-perfect where the hardware allows.** Resonate switches the output to the file's own rate,
  and resamples with its own high-quality filters where it can't. On Linux it is a native PipeWire
  client.
- **Your whole collection.** Albums, artists, playlists, synced lyrics and fast search. Missing
  details and covers come from MusicBrainz and the Cover Art Archive.
- **Sound, your way.** A parametric equaliser per output device with AutoEq corrections, ReplayGain,
  crossfeed, playback speed and loops.
- **Honest files.** Analysis shows loudness, spectrum, tempo and key, and flags "lossless" files
  made from lossy ones.
- **Every room.** Separate zones on one device, plus UPnP and Google Cast speakers.
- **Your servers.** Plays from Subsonic, Jellyfin, Emby and UPnP media servers.
- **Together, without accounts.** Sync your devices, share playlists and hold listening parties.
- **Quiet to look at.** Neutral greys and one mauve accent, with the colour left to your covers.
  Four neutral dark themes, from pure black to charcoal, lead a set of twenty themes and seven
  accents, light and high contrast included.

It plays FLAC, ALAC, WAV, AIFF, WavPack, Monkey's Audio, DSD, MP3, AAC, Vorbis and Opus, and reads
cue sheets. It speaks English, French and Hebrew.

## Install

Download from the [latest release](https://github.com/vibe-technologies-llc/resonate/releases/latest):

| Platform | File | Good to know |
|---|---|---|
| Arch | `.pkg.tar.zst` | |
| Fedora 44 | `.rpm` | |
| Ubuntu 24.04 | `.deb` | |
| Windows | `-setup.exe` or `.zip` | x64 and ARM64. Unsigned, so SmartScreen asks on first run. |
| macOS 13+ | `.dmg` | Not notarised: allow it under Privacy & Security on first run. |
| Android 14+ | `.apk` | 64-bit ARM. |
| iOS 26+ | `.ipa` | Sideload with your own Apple ID, or add `resonate-altstore.json` to AltStore or SideStore. |

The x86-64 builds need a CPU with AVX2 (x86-64-v3). For an older one, build from source.

## Use

Open Resonate and add your music folder, or work from the terminal:

```sh
resonate album/               # open the window with these queued
resonate play song.flac       # play in the terminal
resonate scan ~/Music         # add a folder to the library
resonate explain song.flac    # show how a file will reach the output
resonate analyse song.flac    # check whether a lossless file really is
```

`resonate --help` lists every command, and `man 5 resonate-config.toml` every setting.

## Build

On Arch:

```sh
sudo pacman -S --needed rust clang pkgconf pipewire libxkbcommon libxkbcommon-x11 wayland \
  fontconfig freetype2 vulkan-icd-loader vulkan-headers
cargo build --release -p resonate
```

The result is tuned to your CPU and may not run on another machine. Recipes for packages are in
[`packaging/`](packaging).

- **Android:** open `android/` in Android Studio, or run
  `android/gradlew -p android :app:installDebug`. It needs SDK 37.1, NDK 30.0.16248370, Python 3 and
  the Rust targets `aarch64-linux-android` and `x86_64-linux-android`.
- **iOS:** `python3 ios/install.py` builds on Linux with
  [xtool](https://github.com/xtool-org/xtool) and installs on an attached iPhone.

[CONTRIBUTING.md](CONTRIBUTING.md) has the checks to run before sending a change.

## Privacy

There are no accounts and no telemetry. Resonate goes online to look up details, covers, lyrics and
new releases, to sync devices and to check for updates. Songs you mark as wanted are asked of hosted
services unless `hosted-services = false`, and song recognition sends Shazam a signature, never the
audio. Discord, scrobbling and your own servers stay off until you set them up. What you sync is
encrypted on your device, so the server can't read it.

`online = false` stops all internet access.

## Licence

AGPL-3.0-or-later. Copyright (C) 2026 Vibe Technologies LLC. See [LICENSE](LICENSE).
