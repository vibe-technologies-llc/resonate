---
name: run-ios
description: Build, package, install and launch the Resonate iOS app from this Linux machine with xtool. Use whenever the iOS app needs to be built, put on an iPhone, or checked for real - the Swift package cannot build until the Rust library and bindings are generated.
---

# Running the iOS app

## Once per machine

- Swift 6.4 on `PATH` (`swift --version`) and xtool 1.22.2 or later, a package on `PATH` or
  the AppImage (`xtool --version`; an older one on `PATH` may lack Xcode 27 support and is still the
  one the scripts take, so pass them the newer by `--xtool`). `zip` installed, which `--ipa` packs with.
- `xtool setup`: signs in (Apple ID or App Store Connect key) and builds the `darwin` Swift SDK from
  Xcode's `.xip`. `swift sdk list` must show `darwin`. Both steps are interactive: ask the listener.
- `rustup target add aarch64-apple-ios`.
- `usbmuxd` running for a device (`systemctl status usbmuxd`; udev starts it on plug-in).

## Build

```bash
python3 ios/build-native.py --profile debug
cd ios && xtool dev build && python3 app-intents.py --ipa
```

The first command writes `ios/Generated/` (bindings, module map, `libresonate_mobile.a`); rerun it
after any change under `crates/`. `--profile release` builds the optimised archive. `xtool dev
build` leaves `ios/xtool/Resonate.app` (entitlements applied ad hoc); `app-intents.py` writes the
App Intents metadata Siri and Shortcuts read into it, which Xcode would have written (`ios.md`'s
*App Intents metadata*), and `--ipa` packs `ios/xtool/Resonate.ipa` beside it. Give both the same
configuration: `xtool dev build -c release` goes with `app-intents.py -c release`. Never
`xtool dev build --ipa`: it packs the app before the metadata is in it.

## On a device

```bash
python3 ios/install.py
```

One command does the whole run: it takes the xtool on `PATH` (`--xtool PATH` names another), or where
none is installed fetches the latest AppImage from xtool's GitHub release (checked against the release's sha256 digest, kept in `~/.cache/resonate/`, downloaded again only
when the release moves), checks that xtool is signed in and the `darwin` SDK is installed, builds
the native library and the app in release (`-c debug` for debug), writes the App Intents metadata
and installs with `xtool install` (`--udid` picks one of several iPhones). By hand, the same is:

```bash
xtool devices
cd ios && xtool dev build && python3 app-intents.py && xtool install xtool/Resonate.app
```

`xtool install` signs with the listener's team and installs; open the app on the phone, or
`xtool launch org.resonate.ios`. Never `xtool dev run`: it builds the bundle again without the App
Intents metadata, so Siri and Shortcuts would not see the app's intents. A free Apple ID's profile
lasts seven days; the device must trust the developer in Settings › General › VPN & Device
Management the first time. Logs: `idevicesyslog | grep -i resonate` (libimobiledevice).

## A lab scene

A debug build opens one of the lab's scenes (`empty`, `huge-library`, `long-titles`, `hebrew-rtl`,
`playing-with-lyrics`, `offline`, `errors`, `party-guest`; `lab.md`) in place of the phone's own
library, from a launch argument (`ios.md`'s *Lab scenes*):

```bash
python3 ios/install.py --lab hebrew-rtl
```

builds the native library with the scenes (`build-native.py --lab`), the app in debug, installs it and
launches it on the scene. Another scene needs no rebuild and no reinstall:

```bash
xtool launch org.resonate.ios -- -lab offline
```

The `--` matters: without it xtool's own parser refuses `-lab`. Swipe the app away first if it is
already open (whether `xtool launch` ends a running copy is not yet seen). By hand the build is
`python3 ios/build-native.py --lab`, then the usual `xtool dev build`, `app-intents.py` and `xtool
install`. A release refuses `--lab`, and a release app ignores the argument. A scene that cannot be
staged opens the ordinary library and says why in the log: `idevicesyslog | grep -i lab`. A staged
library scans none of the phone's folders and starts no sync, so the phone's own songs stay out of
the scene, but the app's look and stored playback preferences are the phone's.

Arguments beside the scene reach what a tap would (`ios.md`'s *Lab scenes*): `-page NAME` (`home`,
`songs`, `albums`, `artists`, `playlists`, `search`, `settings`, `album`, `artist`, `playlist`, `mix`,
`favourites`, `player`, `lyrics`, `queue`, `statistics`, `equaliser`, `welcome` and the rest of
`LabPage.names`), `-scheme light|dark`, `-text ax3`, `-accent teal`, `-search TEXT`, `-scroll 600`, the Library's `-searching`, `-selecting` and `-filtered`, `-hearted`, and the
system's own `-AppleLanguages "(he)"`. None of them writes a setting:

```bash
uvx pymobiledevice3 developer dvt launch "<bundle> -lab huge-library -page album -scheme light"
```

Capture it with `idevicescreenshot` (libimobiledevice; installed here, 1.4.0):

```bash
idevicescreenshot hebrew-rtl.png
```

It needs the developer disk image mounted (the screenshot service lives on it) and Developer Mode on
(Settings › Privacy & Security). On iOS 17 and later the image is the personalised one:
`ideviceimagemounter list` shows whether it is mounted, and `ideviceimagemounter mount DIR` mounts it
from a directory holding `Image.dmg`, `BuildManifest.plist` and `Firmware/` (Xcode's
`CoreDeviceDDIs` carries it). A mounted image lasts until the phone restarts. What has
worked on a device is `pymobiledevice3` (`uvx pymobiledevice3 ...`): `mounter auto-mount` mounts the image,
`developer dvt launch "<bundle> -lab SCENE"` ends a running copy and opens the scene, and
`developer dvt screenshot FILE` captures it. The bundle's identifier carries the signer's prefix
(`apps list`). `xtool install` stays at *Installing 100%* while Resonate is open on
the phone, since iOS holds the update until the app closes. The next `dvt launch` ends the running copy and so
lets it in; with nothing to launch, end it with `developer dvt kill PID` (the pid from
`developer dvt process-id-for-bundle-id <bundle>`), and `xtool` says *Successfully installed!*. An install that
landed has a new `Path` and a higher `SequenceNumber` in `apps query <bundle>`.

## Putting music on it

Drop files into Files › On My iPhone › Resonate, or choose a folder from the app (Songs or Library,
the folder button). Never point it at the listener's only copy of a library for write tests.
