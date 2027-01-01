---
paths:
  - "**/Cargo.toml"
  - "crates/resonate-linux/**/*.rs"
---

# Dependencies and manifests

- **Full versions, only used features** (`default-features = false` plus a list). A declared
  dependency nothing imports is a defect. `same-file`, `hdf5-writer` and `wasapi` have no features worth
  selecting.
- **Shared dependencies live in `[workspace.dependencies]`**, members writing `foo.workspace = true`; new
  crates go in `crates/<name>/`, listed in `workspace.members`.
- **Edition 2024, resolver 3**; members inherit `edition.workspace` and `version.workspace`.
- **Every member has `[lints] workspace = true`**, else `unsafe_code = "forbid"` and
  `result_large_err = "deny"` do not apply. `forbid` is never downgraded locally; a binding needing
  `unsafe` is raised (that ruled out `pipewire::thread_loop`).
- **rustls stays on `ring`** although 0.23.48 deprecates that provider for lacking post-quantum key
  exchange: the only one with it is `aws-lc-rs`, a C library. Each crate reaching rustls takes it through
  one `ring_provider` under `#[expect(deprecated)]`.

## The `unsafe` exceptions

The listener approved four crates, each allowing `unsafe_code` with its own lints and keeping
`result_large_err` denied. No other crate weakens `forbid`.

- `resonate-mobile`: UniFFI scaffolding and the owned-descriptor bridge (`mobile.md`).
- `resonate-win32`: Win32 and COM calls no safe crate wraps, behind a safe API (`windows.md`'s *The
  Win32 exception*).
- `resonate-apple`: Core Audio, AudioToolbox and other Apple calls, behind a safe API.
- `resonate-linux`: Linux calls neither `rustix` nor `nix` wraps.

Each reaches no workspace crate (mobile aside), is empty off its platform, and makes each `unsafe`
block one call whose preconditions its types make true.

### `resonate-linux`

- Modules are gated to Linux and Android (the heap one to glibc); its `libc` and `thiserror` are
  dependencies on those targets only, and no C is built. Reached by `resonate-codec` and, on glibc, the
  binary.
- **`Lease`** is a write lease (`F_SETLEASE`) borrowed for the file's life, so it cannot name a closed
  descriptor.
- **Taking a lease must never raise `SIGIO`**, whose default kills the process: `Lease::taken` sets the
  signal to `SIGURG` first (`F_SETSIG`, declared by hand since `libc` lacks it), then clears the owner.
- **`map_large_blocks_alone` fixes glibc's mmap threshold** at `BLOCKS_MAPPED_FROM` (128 KiB). glibc
  otherwise raises it after large frees, so covers and study buffers stay in arenas: the window's heap
  held 257 MB with 82 MB in use, and fixed it ends at 108 MB. It costs page faults in a study. An arena
  cap was measured and not worth it. musl has no such threshold and bionic another allocator. Playback's
  callback allocates nothing (`realtime.md`). The binary calls it once logging stands.

### `resonate-apple`

- Objects are owned by guards (a unit disposes itself and frees its callback data once; raw
  `AudioUnit`s never leave the crate). A listener callback gets a number looked up in a registry, so one
  firing after its guard dropped finds nothing.
- `NowPlaying` holds no Objective-C object and posts to the main queue, never synchronously, so it is
  `Send` and `Sync`.
- A property is read into a value of exactly its size; a hog is released on drop only while this process
  still holds it, and a refusal is logged.
- The portable sequencing also compiles under `test`, so it runs on any host against a fake.
- `objc2` framework crates stay on the 0.6 line gpui uses. Some calls are declared by hand to avoid
  deprecated or duplicate crates (`mach_absolute_time`, the tap calls macOS 14.2 added, the path monitor,
  `clonefile`).
- Reached by `resonate-coreaudio`, `-listen`, `-mpris` and `-codec` on macOS and by `-coreaudio` and
  `-mobile` on iOS.

### `resonate-win32`

- `wasapi`, `windows` and `windows-core` are written once in `[workspace.dependencies]` so our crates
  build one copy. `Win32_System_Console` is only under the `console` feature (tests).
- Its sequencing compiles under `test` on every host, with `HResult` standing for the Windows error.
- Reached by `resonate-wasapi`, `-codec`, `-mpris`, `-discord` and the binary.

## Platform dependencies

- Elsewhere Windows goes through safe crates (`wasapi`, `thread-priority`, `interprocess`, `keepawake`,
  `windows` through its safe Runtime projections, `ctrlc`, `crossterm`, `fs4`, `trash`, `same-file`),
  each a `cfg(windows)` target dependency. macOS also takes
  `keepawake`, `trash` (`NsFileManager`, since the default scripts Finder and asks for permission;
  `coinit_apartmentthreaded` is inert there) and `sys-locale`.
- The layering job keeps PipeWire, Wayland, `rustix` and `signal-hook` out of the Windows binary.
- **The Windows version resource is written with `win-resource-builder`**, pure Rust, since the
  alternatives need a resource compiler. **Its `images` feature stays off** (it builds C through
  `libdeflater`), so the icon is `icon_resources.rs`.

## gpui

- **gpui and `gpui_platform` are git dependencies of gpui's own repository** (not Zed's, which no
  longer moves), pinned by `rev`; bump both together.
- Linux gets `wayland` only. macOS needs `font-kit` (else `gpui_platform_macos` draws no text) and
  `runtime_shaders` (no Metal toolchain at build).
- `cargo nextest run -p resonate-ui` checks a bump. Its scheduler refuses cross-thread wakes, so such
  tests call `allow_parking()`, and a parked executor needs `run_until_parked_with_frame` to draw.

## The layering

A boundary is a `refuse` or `only` line in the CI layering job; add one here and there. Every `only`
line admits `resonate-words`. `cargo tree` is the authority.

- **`resonate-audio`**: core plus channel and ring crates; no PipeWire, codec, DSP or UI. The engine
  reexports its contracts.
- **`resonate-core`**: no symphonia, PipeWire, gpui or serde (else `resonate-dsp` stops being a leaf). It
  holds what mutually blind crates share (text decoding, `Calendar`, `Metering`, the move that never
  replaces).
- **`resonate-words`** reaches no workspace crate; `resonate-words-build` is a build dependency (and a
  dev-dependency, for the prose check).
- **`-codec`, `-dsp`, `-pipewire` never depend on each other.** `-dsp` stays off `-eq` (the arithmetic is
  `core::eq`). `-analysis` reaches `-dsp`.
- **`-lyrics`, `-eq`, `-listen`, `-analysis`**: no gpui, engine, library or `ureq`.
- **`-listen`** is a capture client of its own per platform, never the playback backend (which is its
  dev-dependency, pinning node names). It takes `-dsp` on macOS because the HAL input unit does not
  resample. HTTP recognisers are `resonate-online`'s, handed in by the binary.
- **`-coreaudio`**: core, audio, words and `-apple`; no PipeWire, WASAPI, codec, DSP or gpui; portable
  halves test on every host. The engine takes it on macOS only, mobile on iOS.
- **`-mpris`**: no gpui or library; `resonate-codec` is only its dev-dependency (`tests/bus.rs`
  implements a `MediaProvider`). `-engine` takes `-lyrics` as a dev-dependency only.
- **`-ui`**: no `resonate-codec` edge and no image decoding of its own; `resonate-codec::Drawing` does it.
- **`-mobile`** composes the engine and the network crates, never PipeWire, gpui, MPRIS or Discord IPC. PipeWire is a
  Linux-target dependency of the engine and `-listen`, and capture is compiled for Linux only. Its
  `-vault`, `-server`, `serde_json` and `tokio` are dev-dependencies, so none reaches a phone's library.
- **`-online`** is composed by the binary and mobile alone, behind a CLI feature: `cargo tree -p
  resonate-library` and `-p resonate --no-default-features` have no HTTP client or `serde_json`.
  `-mcp` and `-discord` are binary-only. `-mcp` has no `-online`, gpui or UI; `-discord` has no gpui,
  library or HTTP client.
- **A provider crate** reaches core, the seam and (if networked) `resonate-fetch`. `resonate-dlna` reaches
  `resonate-upnp` instead, which already hand-writes SSDP, SOAP and DIDL-Lite; it is binary-only.
  Network providers take `ureq` and serde themselves and `-fetch` for shared plumbing, never `-online`.
  `-fetch` is core, the seam, `ureq` and the certificate crates. Nothing depends on `-torbox`.
- **`resonate-apple-music`** reaches `-core` and `-providers` only (no `-fetch`: its Apple roots, cookie
  jar and HTTP shim are its own). Apple's roots stand beside the public ones, never replace them.
  `resonate-apple-music` is reached by the binary behind `online` and by `resonate-mobile`.
- **`-upnp`**: core and audio; no `ureq`, serde or rustls (`mio` for its server, safe API only; the
  engine and codec are dev-dependencies). **`-cast`**: core, audio, upnp; no `ureq`,
  serde or `serde_json`, so a build without `online` still casts and renders.
- **`-library`** reaches `-dsp` for re-compression.
- **`-lab`**: core, audio, codec, words; dev or `lab`-feature only, so nothing ships it (`lab.md`).
- **`-musicbrainz`**: core and library, with `resonate-fetch` and `ureq` only under `download` (on for
  the binary's `online`, off for phones); no gpui, engine, `-online`, `-sync` or serde.
- **`-cli`**: words only, so the man pages come from the grammar that parses.
- **`-signin`**: core only; `wry` and `tao` come only under `window`. **A `--workspace` build merges
  `window` into the library the player links**, so recipes build `--package resonate --bin resonate` and
  the sign-in program separately (`no_recipe_builds_the_player_beside_the_sign_in_windows_engine`).
- **`-sync`**: core only, no serde or library. Its `device` feature is off in the workspace and off for
  the server, whose tree so has no `mdns-sd`, `if-addrs` or `rcgen`. `-library` takes no `quinn` or
  `tokio`. The binary, `-driven` and mobile name `device`.
- **`-server`** also takes `-tidal` (and so `ureq` and serde) for its hifi-api gateway.
- **`-driven`** is the one crate seeing both sides of `Controlled`.

## Feature flags that are not optional

`default-features = false` silently drops things that matter; check before trimming.

- **`symphonia`**: `opt-simd`, `pcm`, `id3v1`/`id3v2`/`ape` (else ordinary MP3s fail to probe),
  `aiff`/`caf`. WavPack, Monkey's Audio and DSD have no flag.
- **`symphonia-codec-wavpack`** is GPL-3.0-or-later and misreads some 32-bit/float extended bits, so
  `wavpack.rs` wraps it; weigh bumps against `tests/encoded.rs`.
- **`ape-decoder`** wraps arithmetic by design and narrows a 32-bit side channel, so `ape.rs` refuses
  that shape.
- **`rusqlite`**: `bundled`, `cache`, `hooks`, `functions`.
- **`pipewire`** `v0_3_50`: node rate and target (bit-perfect), requested quantum, buffered time. It is a
  minimum daemon version, which `packaging/PKGBUILD` states.
- **`ahash`**: `std`, `runtime-rng`.
- **`tracing-subscriber`**: `env-filter` and default `tracing-log` (gpui logs via `log`).
- **`lofty`** (tag writer only; symphonia reads): `id3v2_compression_support`, without which it did not
  compile.
- **`notify`**: on macOS needs `macos_fsevent`, or the crate does not build there (`macos_kqueue`
  holds a descriptor per file).
- **`x25519-dalek`** `precomputed-tables`: without it the debug build fails to compile on AVX-512 IFMA
  hosts.
- **`jiff`**: Android adds `tzdb-concatenated`, phones `tzdb-bundle-always`, Windows
  `tzdb-bundle-platform`; Linux and macOS use the system database.
- **`smallvec`** is held at 1.16, gpui's line, whose type gpui's API hands out.
- **`preserve_order`** on `serde_json` is the root manifest's, so a crate's own build orders maps as a
  workspace build does (`build.md`'s *One resolve or the other*).

## Why these crates

- **`ureq`** is the one HTTP client: `rustls-no-provider` (the default pulls `aws-lc-rs`), not `json`, so
  bodies are read through a bounded reader before parsing. `gzip` only reads, so `flate2` handles
  AcoustID's packed body and sync's deflate.
- **Certificates**: `rustls-native-certs` and `webpki-root-certs`, for private CAs beside the public
  set; not ureq's `platform-verifier`, which fails with an empty system store.
- **Every `Deserialize` struct is private and mapped by hand**, so a renamed field breaks one mapping.
- **`image`** asks for exactly the five formats `CoverArt` names and is read by magic bytes first, never
  guessed (`a_picture_is_read_by_its_bytes_before_the_type_it_declares`).
- **`jxl-encoder`** (`jpeg-reencoding`; AGPL, which this project is) is vault's JPEG transcode;
  `jxl-oxide` reads it back, so no second decoder joins.
- **`rustix`** for OS calls with no `unsafe`; **`serde-saphyr`** is `deserialize` only, so a build without
  `online` still reads a sidecar Lyricsfile.
- **`opus-rs`** rather than bindings (`forbid`, and one less thing to link). **`proptest`** is `std` only
  (defaults fork per case). **`hdf5-reader`** has no `rayon` or `lz4`.
- **`wayland-protocols`** `staging` for the clipboard, in `resonate-ui` alone at gpui's versions.
- **`quinn`**'s platform verifier, `log` and `bloom` stay off; the client confines tokio to one
  current-thread runtime. **`ring`** does sync's sealing and HKDF; **`x25519-dalek`** the one thing `ring`
  lacks, sealing a new code to those who stay after a removal.
- **`zstd`** `rust-backend` (listener's decision) compiles no C and keeps level 19 and dictionaries; the
  encoder's output is pinned by test. Its x86 assembly loop is gated on the host architecture, so an x86-64
  build on an ARM host would not link; no build does that.
- **`mibz2`** for the MusicBrainz export (listener's decision) though young and full of `unsafe`: it
  decodes across cores where the read is 7.5 GB. The `bzipped` fuzz target and `bzipped/tests.rs` hold it
  to `libbz2-rs-sys`; it refuses randomised blocks, which no bzip2 since 0.9.5 writes.
- **`serde-saphyr`** and **`roxmltree`** (lyrics) have node and depth limits for network documents.
- **`unicode-bidi`** gives the UI a line's first strong direction.
- **`rustfft`**, **`realfft`** follow symphonia's `opt-simd` version. **`wide`** is the polyphase sum, as
  LLVM would not reliably pack it.
- **`rusty-chromaprint`**: AcoustID needs that exact print. **`rayon`** crews: `forbid` rules out a
  scoped pool of our own.
- **`quinn`/`tokio`** are the sync stack only, since hole punching needs UDP; `tokio-tungstenite` carries
  the same frames where UDP is blocked.
- **`hdf5-reader`/`hdf5-writer`** move together.
- **`toml_edit`**, not `toml`: rewriting the listener's file must keep comments and order.
- **`imbl`** is the queue's persistent vectors, so publishing shares it.
- **`mdns-sd`** is pure Rust with its own daemon thread.
- **`resvg`** is held at gpui's `usvg` line so one SVG stack is built; bump with gpui.
- **`uniffi`** `macro-scaffolding` in mobile (without it exports are dead code), `cli` in bindgen only.
- **`oboe`** is Android only; **`objc2-core-audio-types`** is plain structs, so a dev-dependency on
  every host, while `objc2` comes only on Apple targets.

## C-backed crates kept, and duplicates third parties force

- **`rusqlite`** `bundled`: one SQLite with FTS5, triggers and the update hook on every host. `hooks` feeds
  `db::watch_the_names`; `functions` registers `words_of`.
- **`ring`**: the TLS provider for `ureq`, `quinn` and casting; sync reuses it for sealing rather than link
  a second provider.
- Duplicates we cannot remove, each gone when its dependent moves:
  - `parking_lot` 0.12 (`wgpu-sync`, `crossterm`, `hdf5-reader`) beside 0.13, which `RecursiveRwLock`
    needs; so `lock_api` and `parking_lot_core` too.
  - `md-5` 0.10 (`ape-decoder`, `flacenc`); `miniz_oxide` 0.8 (`png`) beside 0.9.
  - `windows` 0.62 (gpui, AccessKit, `keepawake`, `trash`, `thread-priority`) beside 0.101.
  - `digest`, `block-buffer`, `crypto-common` follow `md-5`.
  - gpui's `rand` 0.9 and `getrandom` 0.3.
  - `wide` 0.7 and `safe_arch` 0.7 (`imbl`, `zenjpeg`) beside 1.x.
  - `objc2` 0.5 (gpui's `accesskit_macos`) on macOS.
  - `thiserror` 1 (`filedescriptor`; the sign-in window's gtk crates).
  - `resvg`/gpui text stack: gpui's `cosmic-text` keeps older `fontdb`.
- `if-addrs` is held at `mdns-sd`'s line so we build one copy.
- A `--workspace` build lists the sign-in window's duplicates; they are not the player's.
