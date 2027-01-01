---
paths:
  - ".github/**"
  - ".cargo/**"
  - "fuzz/**"
  - "Cargo.toml"
  - "crates/*/benches/**"
  - "dsp-lab/**"
  - "crates/resonate-ui-lab/Cargo.toml"
  - "docs/RESAMPLING.md"
  - "docs/DSP.md"
  - "crates/xtask/**"
  - "android/build-native.py"
  - "ios/build-native.py"
  - "ios/install.py"
  - "ios/building.py"
  - ".claude/settings.json"
---

# Build, CI and fuzzing

## The check runner

**`cargo xtask` runs the checks as CI runs them**, so the lines are written once (`plan.rs`). xtask
reaches no workspace crate, and beyond `thiserror` and `fs4` nothing outside it. The alias is in
`.cargo/config.toml`. Beside `lint`, `test` and `check` there are `fmt` (`fuzz/` and `dsp-lab/` are in
`DETACHED`), `audit`, `unified`, `android`, `ios [--build]`, `sweep` and `help`. Its output words are
English literals, as a log line's are.

- **`lint`, `test` and `check` are quick unless `--full`**: a full check took about 13 minutes.
  - Quick lint is the default-feature line; quick test is nextest's `quick` profile.
  - That profile's `default-filter` (`.config/nextest.toml`) leaves out the heaviest and outside-world
    tests (265 s down to about 63 s). **A slow new test belongs in the filter**, and a test added to a
    filtered group is skipped locally.
  - CI passes `--full`.
- **Full lint** is the default workspace, the same with `--cfg fuzzing` in `target/fuzzing` (so fuzz
  modules are linted without evicting the main cache; Linux only), the headless workspace, the binary
  with its features together and each alone (**a new binary feature goes in `BINARY_FEATURES_*`**), and
  `resonate-sync` without `device`, as the server links it.
- **`lint --one-target-dir`** is CI's: the fuzzing line goes last in the main target directory, reusing its
  dependencies. A checkout that is kept would have its workspace linted again on the next plain run.
- Off desktop Linux (`--target`, or a Windows or Mac host) the `OFF_LINUX` crates and both labs are left
  out, as CI's Windows and macOS jobs leave them.
- `test` wraps nextest in `dbus-run-session` on Linux where it is on the path. The DSP lab runs with
  `--no-default-features --no-tests pass`, so no libsoxr is wanted.
- **The DSP lab and UI lab are in the full gate on Linux**, each with its own clippy and nextest line,
  since no `--workspace` line builds their code.
- **`--changed`** takes files differing from the merge base with `origin/master` (`--since`), maps each
  to its member, and adds dependents (dev edges included).
  - A change under `dsp-lab/`, `resonate-dsp`, `resonate-engine` or their dependents selects the DSP
    lab. `resonate-ui` or `resonate-lab` selects the UI lab (`UI_LAB_NEEDS`), since `cargo tree` does not
    show those edges without the feature. The binary's feature lines run only with the binary.
  - The words-build tests always run (they read the whole tree). A root manifest, lock, toolchain,
    `.cargo/` or `.config/` selects everything.
  - A file no member owns goes to the crates whose tests read it (`READINGS`); one no prefix names is
    every package. `every_file_the_repository_tracks_is_placed_by_an_owner_a_reader_or_a_wide_rule` and
    `every_path_a_crate_reads_above_itself_selects_that_crate` hold the table.
- **`audit` is `cargo audit`, local gate only** (CI does not run it).
  - Warnings are denied, and each known advisory is ignored by RUSTSEC id, never by crate.
  - The database is fetched each run, so it fails offline. Needs `cargo install cargo-audit --locked`.
  - `--changed` does not narrow it.
- **Output** is one line a step, logs in `target/xtask/`; `--verbose` streams, `--keep-going` runs all.

## The build folders

**`cargo xtask sweep` keeps build folders from only growing**: cargo evicts nothing, and rapid phone
work filled the disk.

- **Every checkout's folders are swept**, worktrees included: `target`, `target/fuzzing`,
  `fuzz/target`, `dsp-lab/target`, the phones' `.cargo-target`, Gradle's `build` and `.cxx`,
  `ios/.build`, `ios/xtool`, the IPAs, and a target directory cargo is told to use elsewhere.
- **Each kind has a budget** (`Kind::budget`, `--budget <folder>=<size>`). `target` is 48 GiB since a
  warm worktree copy is about 28; a budget below a day's working set only evicts what the next build
  remakes. The others: `fuzzing` 8 GiB, `fuzz-target` 16, `dsp-lab-target` 4, `android-target` 20,
  `ios-target` 16, `gradle` 4, `cxx` 1, `swift-build` 8, `xtool` 2, IPAs 512 MiB, and `outside-target`
  twice `target`'s, since every checkout may share it. The `fuzz/target` and `dsp-lab/target` budgets are reasoned, not
  measured: check with `--dry-run` after a fuzz build or lab release.
- **An outside target directory is swept only if it is a cargo target directory, holds no checkout and
  is not already swept**, so a misread config or a variable naming `~` never reaches `remove_dir_all`.
- **A unit (one fingerprint's output) is removed whole.** Last use is the newest access or change time
  of its fingerprint, which cargo reads on each freshness check.
- **Rule**: units untouched for `UNTOUCHED_FOR_DAYS` go, then the oldest until within budget; **the
  newest of each group is always kept** (also the last IPA and APK). `--budget-only` skips the age rule.
- **A folder a running build holds is passed over**, by taking the profile's cargo locks. Gradle and
  SwiftPM keep none, so `android/build-native.py` (run mid-Gradle-build) passes `--leave gradle
  --leave cxx`.
- The directory is resolved as cargo resolves it (`CARGO_TARGET_DIR`, then `config.toml`s up to
  `$CARGO_HOME`).
- A folder within budget under `--budget-only` is never locked. What SwiftPM fetched is never swept.
- Hard-linked files are counted once, since removing a unit frees none of them.
- `--dry-run` prints what would go and why.
- **The SessionStart hook runs `--budget-only`**, async. The phone build scripts run `sweep
  --budget-only --refuse-under-floor` and refuse under `FREE_SPACE_FLOOR` (20 GiB); under `CI` both are
  skipped.

## CI

- **`ci.yml` runs what `CLAUDE.md`'s command list runs, and nothing else** (iOS, DSP lab, sweep,
  unified and `ui-lab shoot` aside). **A new command goes into the workflow; a new layering refusal gets
  a line.** The formatter is local only (a hosted runner cannot install `rust-formatter`).
- It runs on pushes to `master`, pull requests and by hand, with `permissions: contents: read`.
- Jobs: clippy via `cargo xtask lint --full --one-target-dir`, `headless` (all crates but the window and the
  measuring ones, under `dbus-run-session`), `measuring`, `workspace` (`resonate`, `resonate-ui`, UI lab), `costs` (DSP bench ceilings),
  `layering`, `fuzz`, `server-package`, Android, and Windows and macOS jobs (`windows.md`, `macos.md`).
  Each Windows and macOS test step runs whatever the earlier one answered, so one run names every
  failure. No job runs `cargo build` before nextest.
- **The measuring crates (`MEASURING_CRATES`: analysis, codec, dsp, library) are tested in a job of their
  own** on each system, and the other job takes the workspace without them (`ALL_BUT_THE_MEASURING_CRATES`),
  so the two lists name the same crates and a new crate lands in the second by itself. They were over half
  the test time and need a third of the build.
- Windows: `windows` lints all but the phones' boundary, binding tool and PipeWire; `windows-tests` and
  `windows-measuring` run all but the window; `windows-arm64` lints only. macOS: `macos`, `macos-tests`
  (engine tests one at a time), `macos-measuring` and `macos-window` (`resonate`, `resonate-ui`). The
  Windows and macOS test jobs turn `resonate/mcp` on in their one line, for the binary's `signals` tests: a
  line of its own built the binary twice. They are the only place those builds run.
- The `headless` job sets the `RESONATE_*_TESTS` switches for what its packages and steps install (bus,
  portal, terminal, hosted PipeWire, vault, engine, server pages), `measuring` those of ffmpeg and the
  encoders, `workspace` the terminal one; the rest need a daemon, sandbox, multicast or device CI lacks.
- **`resonate-signin`'s `window` feature is linted but tested by no job.**
- **DSP ceilings** (`benches/ceilings.tsv`): an unlisted or never-measured name fails; an over-ceiling
  stage is rerun up to `RUNS_AGAIN_OVER_A_CEILING_AT_MOST` times keeping the fastest, since hosted
  runners differ twofold, and ceilings are at least 1.5 times the dearest reading.
- **The layering job** captures each `cargo tree` into a variable first, so a missing crate fails under
  `set -e`, and holds refused names to `cargo metadata`, so a typo fails. Its shapes: `refuse`,
  `refuse_headless` (no default features), `refuse_shipped` (normal edges only, so dev features stay
  out), `only` (what a crate may reach), `only_on` (in one target's tree), `reached_only_by`,
  `reached_by_the_binary_alone`, `reached_directly_on`, plus Windows and macOS tree refusals
  (`dependencies.md` holds the edges).
- **`RUSTFLAGS` is emptied over `target-cpu=native`** on Linux and macOS, but for `headless` and
  `measuring`, which build for `x86-64-v3` as a release does (the analysis tests take about a fifth less).
  Windows cannot set an empty variable, so each Windows job sets its release flags.
- Windows jobs link with `rust-lld` and work on a Dev Drive, since `link.exe` dominated test builds.
- **A push to `master` never cancels the run before it** (PRs do), or caches would never be saved.
- **Rust caches fit GitHub's 10 GB**: only the longest builds save one, on `master` only, shared by
  `shared-key`; others build cold. `CARGO_PROFILE_DEV_DEBUG=0` in CI. Weigh a new cache against the sum.
- CI installs WebKitGTK 4.1 and DejaVu fonts (the window's text-shaping regression needs real shaping,
  not GPUI's fixed-width mock).

### The release workflows

- **`release.yml`** runs on a `v*` tag or by hand (input `tag`; empty builds artifacts only). Only `release` and `publish` get `contents: write`,
  every checkout sets `persist-credentials: false`, and third-party actions beside the keystore are
  pinned by commit SHA (resolve a bump with `gh api repos/<owner>/<repo>/git/ref/tags/<tag>`).
- The signing secrets are `ANDROID_KEYSTORE_BASE64`, `RESONATE_SIGNING_STORE_PASSWORD`,
  `RESONATE_SIGNING_KEY_ALIAS`, `RESONATE_SIGNING_KEY_PASSWORD`, and for Windows and macOS the
  `WINDOWS_CERTIFICATE_*`, `MACOS_CERTIFICATE_*` and `MACOS_NOTARY_*` ones, read only when they exist.
- `release` checks the tag against Cargo's and the recipes' versions and makes a draft (pre-release for
  `-rc`, `-beta`, `-alpha`). Platform jobs build in parallel: Fedora RPMs, DEB, Arch (the
  `packaging/release/` recipes set to the released version first), Windows x86_64 and aarch64 zips and
  installers, the Apple Silicon disk image, the APK.
- `publish` fills the winget, Scoop and Homebrew manifests, writes `SHA256SUMS`, uploads and publishes,
  even if a platform failed: **a published release is immutable**.
- The APK is built unsigned, then aligned (`zipalign -P 16`) and signed in a job that builds nothing; the
  keystore is decoded only in that step, passwords passed as `env:`, and removed whatever happens.
- `RESONATE_RELEASES` is set so assets know which repository to ask for updates (`online.md`).
- Signing is split from building (`release.md`); keys and assets are in `release.md` and
  `packaging.md`.
- `macos-dmg.yml` and `android-apk.yml` build one asset from a branch by hand
  (`gh workflow run macos-dmg.yml --ref <branch>`), unsigned or ad hoc off a tag, and publishing nothing. On a `v*` tag they sign under `release-signing`.

## Android

- The Gradle task builds ARM64 and x86_64 libraries with baseline CPU settings and 16 KB ELF alignment,
  running the host binding tool on Android metadata, so no Linux sound server or GUI library is needed.
- `android` builds the debug APK, lint, JVM tests and `check-native.py`. `android-release` holds the R8
  ARM64 build to `check-release.py` (16 KB alignment, the classes JNA reads by name). `android-emulator`
  runs instrumented tests at API 34 and 36 and uploads reports whether or not it passed.
- The JVM tests run in half the cores' worth of processes, four at most (`testForksAtMost`, 2 GB each).
- Emulator and release jobs only read Gradle's cache, so each resolves dependencies in a dry run with
  retries first (`android/resolve-dependencies.sh`); Maven Central answers runners `429` now and then.
- Gradle runs with configuration and build caches, and Kotlin in-process (no second 4 GB daemon).
  Inputs that change between runs are read through providers so the configuration cache sees them. The
  daemon stops after 15 idle minutes.

## Tests run through nextest

- **`cargo nextest run` is the one runner** (locally, CI, PKGBUILD `check()`), never `cargo test`: each
  test is a process. Libraries set `doctest = false`.
- The Arch containers install it with `pacman`, the Windows and macOS jobs with `taiki-e/install-action`.
- `.config/nextest.toml`: `nextest-version` is the oldest that parses it; never fails fast; slow at 30 s, killed at 5 minutes (longer for the corpus and one paced
  analysis test); CPU-heavy packages first; the `ci` profile runs the engine's tests one at a time on
  macOS.
- **A crate's integration tests are one binary, `suite`** (`autotests = false`), which halved relink
  time. `every_crate_links_its_integration_tests_into_one_suite_that_names_each_file` refuses a second
  binary or an unlisted file. A test that reruns itself names itself through `this_test` or `named`,
  never a typed string, and fails if the child ran no test.
- **A skip fails where its requirement is meant to be present**: suites say `skipped:` through
  `passed_over!`, which panics when their `RESONATE_*_TESTS` switch is `required`. `CLAUDE.md` lists the
  switches and what each needs. CI sets what its images can provide. A skip caused by the machine itself
  (no second filesystem, no user namespace) stays a skip. Opt-in gates (`RESONATE_ONLINE_TESTS`,
  `RESONATE_DRAG_TESTS`, `RESONATE_UI_LAB_REFERENCE_TESTS`, `RESONATE_DSP_RESTORATION_CORPUS`) skip only
  while closed; past one, a missing tool fails.
- A lib or bin with no test sets `test = false`.

## One resolve or the other

**A test's output must not depend on which packages one `cargo` line names**, since cargo unifies
features across the line: gpui turns on `serde_json`'s `preserve_order` and extra `image` formats.

- `xtask test` and `--workspace` include gpui; `--changed`, CI's `-p` lines and the headless jobs do
  not.
- **A feature that changes output is pinned in the root manifest**
  (`serde_json_keeps_keys_in_the_order_they_were_put_in_in_every_build`).
- **`cargo xtask unified`** runs headless packages' tests with the features the full resolve would add,
  without building `resonate-ui`. A failure means a test compared output a unified feature changed: pin
  the feature or make the output independent. It is not in `check` or CI (it rebuilds the headless tree
  against the cache cap).

## Profiles and target

- **The binary is the only default member**, so a bare `cargo build` compiles the player, not the
  WebKitGTK sign-in window, server or phones.
- **A hot loop counts with `wrapping_add` where the count cannot overflow**: a checked addition keeps a
  debug build from vectorising the whole loop, and release is the same bits either way
  (`Phases::sum_into` took a fifth off the analysis tests). Overflow checks and debug assertions stay on.
- **Debug optimises what plays and nothing else**: workspace at 0, dependencies and realtime-path
  crates at 1 (proc-macros and build scripts at 0), DSP, analysis and heavy maths at 3; debug assertions
  stay on. **A crate joining the realtime path takes a
  `[profile.dev.package]` table at 1.**
- Debuginfo is line tables for the workspace only, split from the link: it halved build CPU and binary
  size. Use `CARGO_PROFILE_DEV_DEBUG=full` to debug variables.
- **Release is speed first**: `opt-level = 3`, never `s`/`z` (smaller, but slows what plays). Thin LTO
  by default so a hand build stays quick; `release.yml` and the phone scripts set
  `CARGO_PROFILE_RELEASE_LTO=fat`.
- **Linker stays `rust-lld`.** `wild` was slower; `mold` relinks faster but is a system package no
  recipe carries, so it is opt-in through `RUSTFLAGS`.
- `--profile profiling` is release with symbols.
- **`.cargo/config.toml` sets `target-cpu=native`** so the resampler vectorises; any binary for another
  machine sets `RUSTFLAGS` over it: release assets `x86-64-v3`, Flatpak and CI the baseline, the `-git`
  Arch packages keep native (`packaging.md`).

## Fuzzing

- `fuzz/` is detached from the workspace, so its lints miss libfuzzer's macros. `fuzz/Cargo.toml` lists
  the targets; each target's source says what it holds. **A new hand-rolled parser gets a target**, and a
  target asserts more than "no panic": a round trip, a bound, or that no address or id leaves its origin
  (`upnp`, `dlna`, `catalogue`).
- Bounds worth keeping: `equaliser` (and `store`, `measurement`) hold a built stage's impulse under
  `ESTIMATE_SLACK` of what the preamp cannot take back; `lrc`, `ttml` and `lyricsfile` hold text read to
  the input's size (`fuzz_targets/bounded.rs`); `ttml`'s first byte can ask for deep nesting, since a flat
  mutator never writes it.
- Each timed-lyrics (`SYLT`) stamp format has its own `probe` seed.
- Targets that compare two implementations or readings: `replication` and `bzipped` (against
  `libbz2-rs-sys`), `musicbrainz`, `ipc`, `cast` and `together` (read back as itself, ops converging
  in any order), `journal` (sealed through the seam, so the checksum is not left to guess), `overlay`
  (against a byte-vector model), `padding` (byte for byte).
- **`probe`, `boxes` and `cue` inputs are the file plus three bytes shaping the run** (pipe or seekable,
  DSD handling, extension hint, seeks), so a seed stays a plain playable file.
- **What fuzzing found stays found**: copy a failing input to `crates/resonate-codec/tests/found/`,
  which `tests/found.rs` replays with `fuzz/seeds/probe`.
- Private readers are reached through `#[cfg(fuzzing)]` seams. `mcp` reads envelopes and never
  dispatches, since a tool could touch the filesystem.
- **Run with `-max_len=262144`**: libFuzzer's 4 KiB hides quadratic scans and stack overflows. Grammar
  targets have `fuzz/dictionaries/<target>.dict` (no comments).
- `fuzz/seeds/<target>` is hand-kept; `corpus/` is gitignored. Only a person runs the targets.
- `ape-decoder` and `symphonia-codec-wavpack` wrap on malformed input by design, so their overflow
  checks are off in dev: not a finding.

## The DSP lab

**`dsp-lab/` measures DSP stages and whole engine chains for quality and cost**, outside the workspace.

- References are features, on by default: `soxr` (the system libsoxr, the one C library wanted
  anywhere, never a workspace dependency) and `rubato`. `--no-default-features` needs neither.
- Its lock follows the root's versions (`rubato` is the exception); `cargo xtask fmt` formats it.
- **A chain measured is the chain played**: `Played` goes through `plan_output` and `build_chain`.
- Suites: `resample` (against SoXR's recipes and rubato at several rate pairs), `dither-16` and
  `dither-24`, `eq`, `gain`, `peak` (the true-peak guard), `remix`, `crossfeed`, `sing-along`,
  `convolve` (against direct convolution), `restore`, `chain` (planned chains, bit-perfect to room
  correction) and `stress` (hostile inputs: non-finite and denormal samples, odd block sizes, flush and
  reset).
- Measures put tones on whole FFT bins after a settling time, so a rectangular window leaks nothing, and
  read a channel only where the tone was fed, since a downmix leaves the other near silent.
- The seams: a `Subject` opens a `Running`, so every implementation pays the same buffers; a `Suite`
  names subjects, rate pairs and `Metric`s, each with its better direction and `Tolerance`.
- A new suite is added to `suites::all`. The `stress` suite feeds every subject hostile inputs. A bug it
  finds is also held by a test in `resonate-dsp`.
- `measure SUITE --plots DIR` draws, `time` times, `list` names. A subset run holds only the baseline
  rows it could have measured, and a worker's panic is an error, never an empty result.
- **A claimed latency is not where samples land**, so nulls are aligned by the measured impulse delay.
- **Baseline**: `measure --against dsp-lab/baseline.tsv` fails on a reading worse than tolerance, a kept
  reading no longer measured, or nothing held at all. Dithered chains' THD and IMD are held within
  `AMONG_DITHER` since dither is clock-seeded. Re-record only where a change means to move a figure, and
  say which in the commit.
- **Timing wants an idle machine.** `candidates` is how presets were chosen; a window that wins at
  44.1 to 48 kHz can lose going up.
- `restoration_corpus.py` writes the listener's own corpus (`audio.md`), never committed.
- Not in CI (no libsoxr, meaningless timings). Reports: `docs/DSP.md`, `docs/RESAMPLING.md`; the
  `measure-dsp` and `compare-resamplers` skills.

## The UI lab

- **`resonate-ui-lab` is a member with everything behind its `window` feature.** Detached, it would
  build gpui twice from a drifting lock; a normal edge to `resonate-ui`'s `lab` would put `lab` into
  every `--workspace` binary. So a workspace build resolves it with no edge, and the layering job holds
  both sides.
- `cargo ui-lab` is the alias. `shared_dependencies_use_the_same_feature_sets` holds its shared crates'
  features to the binary's, so builds are shared.
- Only the lab enables `resonate-ui`'s `lab`.
- CI lints and tests it on Linux (`--features resonate-ui-lab/window`) but never shoots: shots need a
  compositor and GPU. `ui-lab check` is local (`lab.md`).
