---
paths:
  - "packaging/**"
---

# Packaging

PKGBUILD, RPM spec, DEB script and Flatpak build the default-feature `resonate` with desktop entry,
icon, metainfo, man pages and completions. Man pages and completions come from the binary's build
script; `resonate-config.toml.5` is hand-written. `install-manuals.sh` installs them per language.

## Windows and macOS

- **`packaging/windows/`** (`windows.md`): `build.ps1 -Architecture` with `-Stage Whole` (default),
  `Programs` or `Package`, `resonate.iss`, `sign.ps1`, `icon.py` (renders the committed `resonate.ico`)
  and the winget and Scoop templates `fill-manifests.sh` fills. `crates/resonate/tests/installer.rs`
  holds script and templates to `AUDIO_EXTENSIONS`, `APP_USER_MODEL_ID` and the build script's
  definitions. Not a package, since the build needs no system library.
- **`packaging/macos/`** (`macos.md`): `build.sh [VERSION] [OUTPUT] [whole|bundle|image]` builds
  `Resonate.app` and the DMG for `aarch64-apple-darwin`. `bundle` writes an unsigned tar (keeps modes;
  `COPYFILE_DISABLE`, since `codesign` refuses extended attributes); `image` signs from it.
  `hdiutil` is retried, as hosted runners find the folder busy. The deployment target is macOS 13.0, and
  `Info.plist` claims audio types at rank `Alternate`, taking no default.
- **`sign.sh`** signs ad hoc with no certificate (Apple Silicon runs only signed code). With
  `RESONATE_MACOS_CERTIFICATE_BASE64`/`_PASSWORD` it uses a keychain of its own (hardened runtime,
  microphone entitlement only); with the three `RESONATE_MACOS_NOTARY_*` it notarises and staples.
  Sign the sign-in window then the bundle; never `--deep`.
- `icon.py` renders the committed `resonate.icns` on Linux. `resonate.rb` is the cask, `fill-cask.sh`
  fills it. `crates/resonate/tests/bundle.rs` holds `Info.plist` and the scripts to the code.

## Rules across recipes

- **Inter and JetBrains Mono come with every package**, as the window embeds neither. Debian's
  `fonts-jetbrains-mono` is only `Recommends` (dropped from testing, so a hard dependency could block
  installing). Flatpak and macOS fetch the same archives under the same checksums.
- **`yt-dlp` and `deno` are suggested, never depended on** (only YouTube Music runs them; recent
  `yt-dlp` needs a JavaScript runtime). Flatpak has neither.
- **`resonate-signin` is a separate package, recommended not required** (it needs WebKitGTK 4.1), built
  with `--package resonate-signin` in its own `cargo` run, apart from `--package resonate --bin
  resonate`, never `--workspace` (`dependencies.md`). Windows and macOS ship it beside the player;
  Flatpak does not.
- **Every recipe sets `RUSTFLAGS`, replacing the checkout's `target-cpu=native`.** Release assets build
  for `x86-64-v3` only and say so; `-git` PKGBUILDs use `native` and keep `aarch64`; Flatpak keeps its
  baseline; macOS empties it.
- `crates/resonate/tests/packaging.rs` holds the recipes: versions, fonts, no debug package, package
  names, x86-64-v3, the Flatpak's sockets. Desktop entry and metainfo `<provides>` are held to
  `MIME_TYPES` (`binary.md`), and the window's `APP_ID` matches `StartupWMClass`.
- **A release names the packages `resonate` and `resonate-server` and attaches no debug package**
  (`debug_package %{nil}`, `'!debug'`). Specs also end `RUSTFLAGS` with `-C debuginfo=0`: full debug
  info under fat LTO got `rustc` killed on the runner. The release PKGBUILD replaces and conflicts with
  the old `resonate-player`; AUR keeps `resonate-player-git`.

## The Linux recipes

- **Specs build `--locked` from a source archive of the tag and run no tests** (CI does). Player and
  server share one `CARGO_TARGET_DIR` in `fedora-rpm` and `arch-package`. `git archive` is trusted via
  `safe.directory` for that call only; `rpmbuild` runs as `rpm-builder`. Cargo fetches during build.
- **`packaging/release/`** holds the non-git Arch recipes: source is GitHub's tag archive
  (`sha256sums` `SKIP`, since its bytes are GitHub's), or a same-named local file, which is how
  `release.yml` builds from its checkout.
- **`packaging/deb/build.sh player|server`** runs on Ubuntu 24.04 with rustup (distro cargo predates
  edition 2024). `Depends` come from `dpkg-shlibdeps` plus run-time-loaded libraries (`pipewire`,
  `libvulkan1` for the player). The server's environment file is a conffile; its maintainer scripts are
  in `deb/server/` and need `init-system-helpers`.
- **Asset names carry no `~`** (`-` instead); Arch packages are renamed `-x86_64_v3.pkg.tar.zst`. One
  failing `release.yml` job leaves the others' assets.
- **Flatpak builds its own checkout** (no `<release>` in metainfo) with network for `cargo fetch`.
  Sandbox grants only what the app uses: home, `xdg-run/pipewire-0`, its MPRIS names, notifications,
  system-bus `org.bluez`, Discord sockets. No x11, as gpui is Wayland-only on Linux.
- **One `resonate.desktop` and `resonate.svg`**; Flatpak renames them to `org.resonate.Resonate`
  (`rename-desktop-file`, `rename-icon`). `mpris.rs` answers `FLATPAK_ID` for `DesktopEntry`.
- **`packaging/.SRCINFO`** is `makepkg --printsrcinfo` of the player's PKGBUILD, for the AUR;
  regenerate when publishing. No test holds it.

## The sync server's packages

`packaging/server/` (`server.md`) holds a hardened systemd unit, environment file and recipes, beside
`release/server/PKGBUILD` and the DEB script's `server`.

- They build `--package resonate-server` only (no PipeWire, GPUI or Vulkan).
- The environment file is `/etc/resonate-server/resonate-server.env`, kept on upgrade. The certificate
  and key are left to the operator.
- `hand-over-credentials.sh` is installed for the unit to run as root, copying the pair into
  `/run/resonate-server-credentials`.
- **An upgrade restarts a running server; an install starts and enables nothing**, in every format
  (`try-restart` from DEB scripts, RPM macros, the Arch `resonate-server.hook` named to run after
  systemd's daemon reload).
- Their versions are held to the workspace's, and every recipe installs the unit, environment file and
  hand-over.
- `crates/resonate-server/tests/packaging.rs` holds the recipes. CI builds the PKGBUILD
  (`server-package`); the release recipes build only in `release.yml`.
