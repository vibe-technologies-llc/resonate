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

**`cargo xtask` runs the checks the way CI runs them**, so the lines are written once
(`crates/xtask`, a workspace member reaching no workspace crate and only `thiserror` and `fs4` (the
sweep's free space) outside it, run through the `xtask` alias in `.cargo/config.toml`).

**Locally `lint`, `test` and `check` are quick unless `--full` is given** (`Depth`): a full check
took about thirteen minutes on a 24-thread machine, six of them in twelve clippy lines and four and
a half in a test run whose longest tests (the analysis crate's codec-grid and reference tests, at up
to 164 s each) held the whole run, so iterating was the cost. Quick `lint` is the default-feature
line alone; quick `test` is `cargo nextest run --profile quick` (`QUICK_PROFILE`) without the labs.
The `quick` profile in `.config/nextest.toml` holds a `default-filter` leaving out the heaviest
groups: `resonate-analysis`' `suite` and its `steps`, `celt`, `granules`, `subbands` and `split`
modules, the library's `studies`, `stored` and `schema::released`, the server's `suite`, sync's
`nearby`, UPnP's `renderer`, Cast's `receiver`, the phones' `enrichment` and `lab`, the DSP crate's
`suite`, `resample` and `restore`, and the tests needing the outside world (MPRIS's `bus`,
PipeWire's hosted `reconnect`, `teardown` and `formats`, the codec's `encoded`, the library's
`lossless`, `cues`, `keeps` and `retag`). That took the run from 265 s to about 63 s, all but 4 %
of the tests still run. A test added to one of those groups is left out locally too, and a slow new test
belongs in the filter. `--full` is every line, every test and both labs, and CI's clippy jobs pass
it; a plain `cargo nextest run` uses the default profile, so a crate's own run is whole and its
filters are never intersected away. `plan.rs` holds every line: full `lint` is the
default-feature workspace, that same line again with `--cfg fuzzing` in a target directory of its own
(`target/fuzzing`, `FUZZING_CFG`; on Linux only, so the crates' `fuzzing` modules that
`cargo +nightly fuzz build` compiles are linted as it compiles them and the main build cache is not
evicted), the headless workspace without `resonate-ui`, and the binary with
`BINARY_FEATURES_TOGETHER` and each of `BINARY_FEATURES_ALONE`, so a feature added to the binary is
added there, and `SYNC` alone without its default features, the crate as `resonate-server` links it
(every other line unifies `device` back on through the binary, `resonate-driven` or a
dev-dependency, `sync.md`); off desktop Linux (a `--target` that is not one, or a Windows or Mac host) `OFF_LINUX`
is left out, as CI's Windows and macOS jobs leave it. `test` is `cargo nextest run --workspace`,
wrapped in `dbus-run-session` on Linux where it is on the path; `unified` (`unified.rs`,
`plan::unified`) derives every direct external dependency feature the full workspace resolve turns
on over the headless resolve and runs the affected headless packages' tests with those features on,
without building `resonate-ui` (*One resolve or the other*, below); `audit` is `cargo audit` over
`Cargo.lock`; `check` is `fmt --check`, `audit`, `lint` and `test`; `android` and `ios` call the phones' own steps. CI's four clippy jobs run `cargo xtask
lint --full --locked --verbose` (the arm64 one with `--target aarch64-pc-windows-msvc`). **The DSP lab is
in the full gate on Linux**: `lint` ends with `clippy --manifest-path dsp-lab/Cargo.toml --all-targets
--no-default-features` and `test` with `nextest run --manifest-path dsp-lab/Cargo.toml
--no-default-features --no-tests pass` (the references are off, so no libsoxr is wanted and a filter
passed on that matches nothing there is no failure), so a change breaking the lab's build fails
`check` and CI's clippy jobs. The lab is no workspace member, so `--changed` names it
`resonate-dsp-lab` (`DSP_LAB`): a file under `dsp-lab/` selects it, and so does a change to
`resonate-dsp` or `resonate-engine` or anything depending on them. Off Linux (a `--target` that is not desktop
Linux, a Windows or Mac host) it is left out.
**The UI lab is in the full gate on Linux too**: `lint` ends with `clippy --package resonate-ui-lab
--all-targets --features window` and `test` with `nextest run --package resonate-ui-lab --features window
--no-tests pass` (`UI_LAB`, `UI_LAB_FEATURES`), since a plain `--workspace` line resolves the member
with no edge and builds nothing of it (*The UI lab*, below). Unlike the DSP lab it is a member, so a
file under `crates/resonate-ui-lab` selects it as one, and `UI_LAB_NEEDS` (`resonate-ui` and
`resonate-lab`, the two edges `cargo tree` does not show without the feature) adds it whenever either is
in the selection, `resonate-ui`'s dependents included. Every other line drops it from its packages, and off Linux
it is left out as the DSP lab is.

- **`--changed`** (`changed.rs`) takes the files differing from the merge base with `origin/master`
  (`--since <rev>`), the working tree and untracked files included, gives each to the member whose
  folder holds it, adds every workspace package depending on one (`cargo tree --invert`, dev
  edges included), and lints and tests those; `RULES_AND_COMMENTS` is always tested, since the
  comment and rules-name checks read the whole tree. A root manifest, the lock,
  `rust-toolchain.toml`, `.cargo/` or `.config/` is every package. **A file no member holds goes to
  the crates whose tests read it**: `READINGS` is a table of path prefix to readers, the longest
  prefix naming a file deciding (`packaging` is `resonate`, `resonate-cli`, `resonate-server` and
  `resonate-ui`; `.github` is `resonate`; `fuzz/seeds/<name>` the one crate replaying that folder;
  `.claude/rules`, `ios/Resonate/Info.plist` and the lab scenes Android's JVM tests read
  (`android/app/src/test/resources/lab`, which `resonate-mobile`'s `lab::` writes and compares) the phones' boundary; `docs` and the root's prose
  nobody), and a file no prefix names is every package, so a new top-level folder is slow, never
  skipped. The table rots only if a test reads a path it does not name, so two tests hold it:
  `every_file_the_repository_tracks_is_placed_by_an_owner_a_reader_or_a_wide_rule` and
  `every_path_a_crate_reads_above_itself_selects_that_crate`, which scans every crate's sources
  for a `../../<top-level folder>` path and fails where the reading crate is not selected by it.
  A crate reading a sibling crate's files (`include_str!("../../resonate-eq/…")`) is covered by the
  dependency edge instead. The binary's feature lines come only with
  the binary, and `SYNC`'s line only with `resonate-sync`.
- **`audit` gates on advisories** (`plan::audit`, one step named `advisories`). It is `cargo audit`
  rather than `cargo deny`: the lock is the whole question, the tool reads one small config
  (`.cargo/audit.toml`, found from the workspace root the step runs in) and the advisory database
  is its only input, where `cargo deny` would add a licence and source policy nobody asked for.
  The config denies every warning (`[output] deny = ["warnings"]`), so an unmaintained or unsound
  crate fails like a vulnerability does, and **each known advisory is ignored by its RUSTSEC id,
  never by crate**, so a second advisory against the same crate still fails: the nine `heapless` 0.8
  advisories under `flacenc` (0.5.1, the latest, still takes `heapless` 0.8), and `paste`,
  `basic-toml`, `ttf-parser`, zbus_names, zvariant and zvariant_derive under
  gpui's and the build's trees. An id leaves the list when its crate leaves the lock. The tool is a
  requirement like nextest (`cargo install cargo-audit --locked`; `Error::NoCargoAudit` says so
  before any step runs), and the database is fetched on every run, so the step fails offline
  rather than passing on a stale copy; `--changed` does not narrow it, since a new advisory is
  against the lock, not a changed file. **CI does not run it**: CI runs `cargo xtask lint`, not
  `check`, so the step is the local gate only.
- **Output** is one line a step, each kept whole in `target/xtask/NN-<step>.log` (cleared at the
  start of a run, under `CARGO_TARGET_DIR` where set); a failure shows its last
  `LINES_SHOWN_OF_A_FAILURE` lines with cargo's and nextest's progress taken out, and a passing
  nextest its summary line. `--verbose` streams instead; `--keep-going` runs every step though one
  fails. It speaks to whoever runs the checks, so its words are English literals, as an error's
  `Display` and a log line are (`language.md`).

## The build folders

**`cargo xtask sweep` keeps the build folders from only growing** (`sweep.rs` and `sweep/`): cargo
keeps every artifact a changed feature set, `RUSTFLAGS` or dependency bump fingerprints anew and
nothing evicts one, so rapid work on the phones filled the disk. It reads cargo-sweep's rule and is
written here, since xtask reaches nothing but `thiserror` and `fs4`.

- **The folders are every checkout's** (`folders::checkouts`: the workspace root, then each entry of
  `git worktree list --porcelain` but a bare one and one gone from disk, so an agent's worktree and
  its copy of `target` are swept from any checkout): `target`, `target/fuzzing` (a target directory
  of its own, told by its `CACHEDIR.TAG`, so `target` neither measures nor sweeps it), `fuzz/target`
  and `dsp-lab/target` (the detached workspaces' own, `cargo +nightly fuzz build` putting its
  profiles under a triple folder, which `profiles_of` finds), `android/.cargo-target`,
  `ios/.cargo-target`, Gradle's `build` and `.cxx` in `android` and in each
  module beside a `build.gradle.kts`, `ios/.build`, `ios/xtool` and the IPAs in `ios/`. Each kind
  has a budget (`Kind::budget`, `--budget <folder>=<size>`): `target` 48 GiB, since a worktree's warm
  copy is about 28 GiB and the main checkout's passed 39 in a day of merging and checking, and a
  budget under a day's working set would only evict what the next check builds again (at a budget
  of nothing, a warm 28 GiB keeps 5.5 as the newest of each output: one build of a package serves
  several lint lines and test builds, each its own unit of one group, so eviction is in practice
  oldest-first, the newest of each group its last line); `fuzzing` 8 GiB (clippy alone, about 4); `fuzz-target`
  16 GiB and `dsp-lab-target` 4 GiB, which are reasoned from what each build holds and not yet measured (`cargo xtask
  sweep --dry-run` after a fuzz build or a lab release is the check): `fuzz/target` is nightly
  release builds with the sanitizer and coverage instrumentation, `debug = 1`, of 43 binaries over
  one dependency graph of the library crates, so its warm tree is a few GiB of dependencies and some
  hundred MiB of linked binaries, and 16 GiB is a nightly or `RUSTFLAGS` bump kept beside the
  last; `dsp-lab/target` held 713 MB after one clippy, and its dev profile (optimised
  dependencies), release (`codegen-units = 1`, thin LTO) and libsoxr's C build are each a
  generation of about that size, so 4 GiB keeps two; `android-target` 20 GiB
  (two ABIs in two profiles and the host's binding tool); `ios-target` 16 GiB (one triple, the
  binding tool in release and the host fallback); `gradle` 4 GiB, `cxx` 1 GiB, `swift-build` 8 GiB,
  `xtool` 2 GiB, `ipa` 512 MiB.
- **A target directory cargo is told to use elsewhere is swept too** (`outside.rs`): one kind,
  `outside-target`, 96 GiB, twice `target` since it stands for the main checkout's and every
  worktree's that share it. Each checkout's directory is resolved as cargo does:
  `CARGO_TARGET_DIR` (then `CARGO_BUILD_TARGET_DIR`) against the working directory, else the
  `target-dir` of `[build]` (or a dotted `build.target-dir`) in the nearest `.cargo/config.toml`
  (or `config`) of the checkout or a parent, else `$CARGO_HOME`'s, relative to the parent of the
  `.cargo` folder holding it, with `{workspace-root}` and `{cargo-cache-home}` filled and any other
  `{template}` passed over. A folder several checkouts name is swept once. **It is passed over unless
  it is a cargo target directory** (a `CACHEDIR.TAG` or a profile holding a `.cargo-lock`,
  `units::is_a_cargo_target`), holds no checkout, and is no folder already swept (`target` itself
  when the variable names it): a misread config or a variable naming `~` never reaches `remove_dir_all`.
- **A unit is what one fingerprint describes, removed whole.** This cargo keeps a unit in
  `<profile>/build/<package>/<hash>/` beside its `fingerprint/`; an older cargo's
  `.fingerprint/<package>-<hash>/` takes with it every entry of `deps/` and `build/` named by the
  same sixteen-digit hash (`old_hash_of`); `incremental/<crate>-<hash>/` is a unit of its own, since
  rustc's hash there names no fingerprint. A profile is a folder holding a `.cargo-lock`, directly
  under the target or under a triple (`profiles_of`). A cargo unit was last used at the newest access
  or change time of its fingerprint's files, which cargo reads on every freshness check, so under
  `relatime` a build that found the unit fresh moves them at least once a day (cargo-sweep reads the
  access time alone, which `noatime` freezes); an incremental or other unit at the newest of every
  file in it. Another folder's units are its entries at a depth (`Shape::Plain`): two in Gradle's
  `build` (`intermediates/dex`, `outputs/apk`) and `.cxx` (`Debug/<hash>`), two in `ios/.build` but
  what SwiftPM fetched (`checkouts`, `repositories`, `artifacts`, never swept), one in `ios/xtool`,
  and each IPA.
- **The rule** (`choice::chosen`): every unit no build touched within `UNTOUCHED_FOR_DAYS` (7,
  `--older-than`) goes, then the oldest until the folder is within its budget. **The newest unit of
  each group is kept by both** (`newest_of_each_group`): a cargo unit's group is its profile
  (`debug`, `aarch64-linux-android/release`), its package and the targets its fingerprint names
  (`lib-…`, `test-lib-…`, `run-build-script-…`), so what the last build of each target and profile
  made stays and only what a later build superseded goes; an incremental unit's is its profile and
  crate; the newest IPA and the unit holding the newest APK are kept the same way. `--budget-only`
  leaves the window out. A folder still past its budget with only the newest left says so.
- **A folder a running build holds is passed over.** Every `.cargo-*lock` of each profile is taken
  with a non-blocking `try_lock` (a build holds `.cargo-lock`, `.cargo-build-lock` and
  `.cargo-artifact-lock` for its whole length; `cargo run` lets go before the program starts, so the
  sweep never finds its own checkout held) and kept while the folder is swept, so a build started
  meanwhile waits for it; the folder is measured again under the locks. Measuring needs none, so a
  folder within its budget under `--budget-only` is never locked, and a dry run lets each go at
  once. Gradle and SwiftPM keep no such lock, so `android/build-native.py`, which Gradle's
  `buildRust` task runs mid-build, passes `--leave gradle --leave cxx`.
- **Sizes**: a file's length, a file of several hard links counted once in a folder and not at all
  in a unit, since cargo hard-links its uplifted outputs beside the unit and removing the unit frees
  none of it. The walk takes each entry's type from the directory and stats only files, relative to
  their folder. Each folder is a thread.
- **Output**: one line a folder, only where something went or a folder is still past its budget,
  so a tree within its budgets prints nothing; `--dry-run` prints every folder, what would go and
  why, and the largest units that would (`UNITS_LISTED_A_FOLDER`). The words are English literals,
  as the runner's are.
- **The hook and the scripts.** `.claude/settings.json`'s SessionStart hook (`startup`, `async`,
  so a session never waits on the walk) runs `cargo xtask sweep --budget-only`, so a session start
  evicts only from a folder past its budget, never by age. `android/build-native.py`,
  `ios/build-native.py` and `ios/install.py` (through `swept_before_building` in `ios/building.py`)
  run `sweep --budget-only --refuse-under-floor` before they build: with less free than
  `FREE_SPACE_FLOOR` left after it (20 GiB, the largest phone budget, so a cold build can grow
  `android/.cargo-target` to its budget without filling the disk; `--free-space-floor` on each
  script, `--floor` on xtask), xtask lists every folder largest first and fails, and the script does
  not start. Under `CI` the scripts skip both: a runner is fresh, and its free space is the
  runner's to judge.

## CI

- **`.github/workflows/ci.yml` runs what `CLAUDE.md`'s command list runs, and nothing it does not**
  (push to `master`, pull requests, `workflow_dispatch`; `archlinux` containers; the token reads
  the repository and nothing more, `permissions: contents: read`): clippy through `cargo xtask lint
  --full --locked --verbose` (default features, the same with `--cfg fuzzing`, the workspace headless, the binary without `ui` and with each feature alone, and
  `resonate-sync` without `device`, so code dead without a feature is warned), headless tests of every crate but the window (built and run
  by `headless` under `dbus-run-session` so the MPRIS bus tests run) and, in
  the whole-workspace job, only the tests of `resonate` and `resonate-ui`, two of the three crates whose
  default features the headless job does not build (the third, `resonate-signin`, whose `window`
  feature is a default, is linted by the full clippy and tested by no job); no job runs `cargo build` before `cargo nextest run`,
  which builds what it needs, and library crates set `doctest = false` since none holds a doctest, the DSP
  bench under its ceilings (`benches/ceilings.tsv`: with `RESONATE_BENCH_CEILINGS` set the bench fails
a measured name with no ceiling and, run whole rather than filtered by words, a listed ceiling it
never measured; a stage whose fastest of `RUNS` is over its ceiling is run again, up to
`RUNS_AGAIN_OVER_A_CEILING_AT_MOST` (30) more times, keeping the fastest, before it is called over,
since a hosted runner busy for a whole stage read one resampler at nearly twice its usual cost while a
stage that has grown dearer stays over every time; a ceiling is at least one and a half times the dearest the
hosted runners read, since they differ by twofold between themselves), the layering refusals, the fuzz build, the sync server's package
  (`server-package`), on Windows (`windows-latest`) the `windows` job (clippy with `--all-targets` of the workspace but the phones'
  boundary, its binding tool and PipeWire, then the same headless and per-feature clippy lines as
  Linux) beside `windows-tests` (the tests of every crate but the window, then the
  binary's `signals` test with `mcp` on, which `--no-default-features` leaves out, whatever the first
  answered; the library, codec, vault and MCP integration suites run there, gated per test; `windows.md`)
  and `windows-arm64` (the same clippy lines for `aarch64-pc-windows-msvc`, never run), and on macOS
  (`macos-latest`, Apple Silicon) the `macos` job (the same clippy lines) beside `macos-tests` (the headless tests and the `signals` test
  `windows-tests` runs, with its excludes, `resonate-engine`'s tests taken apart and run one at a time, `macos.md`) and `macos-window` (the tests of `resonate` and `resonate-ui`, since
  the window builds for macOS on a Mac alone), each test step run whatever the one before
  answered, so one run names every failure of a build no machine here can run (`macos.md`). A command added to `CLAUDE.md` goes into the workflow (iOS, the DSP lab, `cargo xtask sweep`, `cargo xtask unified` and the UI lab's `shoot` aside); a crate added to the
  layering refusals gets a line. Every `cargo tree` result is captured into `held` on a line of its own, so a crate that does not exist or a target that stops resolving fails the job under `set -e`, never a refusal that checks nothing. A refused name is held to the packages `cargo metadata` knows over every target, read once at the job's start, so a typo or a renamed crate in a refusal fails the job (`check`). The layering job has eight shapes: `refuse`, `refuse_headless` (no
  default features), `refuse_shipped` (normal edges alone, so a dev-dependency's features stay out:
  `resonate-server` and `resonate-sync`'s `device` stack, `sync.md`), `only` (the workspace crates a crate may reach), `only_on` (the same in one
  target's tree), `reached_only_by` (`cargo tree -i`: the workspace crates that may reach a crate, `resonate-cast`, `resonate-online`, `resonate-sync`), `reached_by_the_binary_alone` (`reached_only_by` with the binary; `mcp`, `discord`),
  `reached_directly_on` (the workspace crates that may name a crate, in one target's tree), and one `cargo tree --target x86_64-pc-windows-msvc`
  refusal that holds PipeWire, Wayland and `rustix` out of the binary's Windows tree; `resonate-mpris`'s direct normal edges are checked
  for `resonate-codec`, and `resonate-win32`'s Windows tree reaches no workspace crate while only the
  binary, `resonate-wasapi`, `resonate-codec`, `resonate-mpris` and `resonate-discord` reach it directly; `resonate-linux`
  reaches no workspace crate and only `resonate-codec` and the binary reach it directly, and it stays out of the
  binary's Windows and macOS trees. The macOS lines read
  `cargo tree --target aarch64-apple-darwin`: PipeWire, Wayland, WASAPI, `resonate-win32` and the
  `windows` crate stay out of the binary's tree; `resonate-apple` reaches no workspace crate there
  or on iOS, and is named by `resonate-coreaudio`, `resonate-listen`, `resonate-mpris` and `resonate-codec` (on iOS by
  `resonate-coreaudio` and `resonate-mobile`) alone; `resonate-coreaudio` reaches core, audio, words
  and `resonate-apple` alone; `resonate-listen` reaches those and `resonate-dsp` there, never a
  backend crate. `RUSTFLAGS` is emptied over `target-cpu=native` in the Linux and macOS jobs; the
  Windows jobs cannot empty it, since a variable set to the empty string is removed there and the
  checkout's `target-cpu=native` would apply, so each sets the flags its release asset builds with
  (`windows.md`'s *Release*): `-C target-cpu=x86-64-v3` for `windows` and `-C target-cpu=generic` for
  `windows-arm64`, both with `-C target-feature=+crt-static`. Every Windows job links with
  `rust-lld.exe` (`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER`, the host's build scripts included
  in the ARM64 one), since `link.exe` spent most of a test build linking the sixty-odd test
  binaries, and works on a Dev Drive (`samypr100/setup-dev-drive`: ReFS, trusted so Defender does
  not scan each file written, the checkout copied there and every step run in
  `DEV_DRIVE_WORKSPACE`). The `fuzz` job installs `cargo-fuzz` with `cargo install`, and `layering`
  installs `git`, `python` and `rustup` alone, the only things `cargo tree` and the package list need. The formatter is local
  only: a hosted runner cannot install `rust-formatter`.
- **A push to `master` never cancels the run before it; a pull request's does**
  (`cancel-in-progress` only for `pull_request`): GitHub keeps one run going and the newest one
  waiting, so a run always finishes and saves its cache: a cancelled job saves none, and the
  Windows, macOS and Android builds, longer than the gap between pushes, would compile cold every
  time.
- **The Rust caches fit the repository's 10 GB, which is all GitHub gives without billing**, so
  only the jobs whose build is the longest keep one, each saved by one job on `master` alone
  (`save-if`) and whatever the tests answered (`cache-on-failure`), and read by the others of its
  platform through `shared-key` (the registry, build scripts and proc-macros, which `cargo check`
  and `cargo build` share): `linux`, saved by `workspace` and read by `clippy`; `headless`'s
  own; `windows`, saved by `windows-tests` and read by `windows`; `macos`, saved by `macos-tests` and
  read by `macos` and `macos-window`; `android`, saved by `android` (both ABIs, debug) and read by
  `android-emulator`. `costs`, `layering`, `fuzz`, `windows-arm64` and `android-release` keep none:
  each builds cold in less time than the slowest job takes warm. Each cache also holds about
  0.7 GB of registry beside `target`, and CI sets `CARGO_PROFILE_DEV_DEBUG=0`, since line tables
  only serve a backtrace and cost every link and cache. A new cache job is weighed against this sum.
- **`release.yml` builds the release assets and runs on a `v*` tag push or a manual run** (input
  `tag`, empty builds artifacts only). The workflow holds `contents: read`; only `release` and `publish` raise it to `contents: write`, and they reach the API through `GH_TOKEN`, so every `actions/checkout` sets `persist-credentials: false` and no build step runs beside a token in `.git/config`. The `release` job holds the tag to
  `v` plus Cargo's version and the recipes' versions, and creates the GitHub release as a draft
  (pre-release when the tag has `-rc`, `-beta` or `-alpha`). The workflow sets `RESONATE_RELEASES` to `github.repository` for every job, so each release asset names the repository it asks about newer releases (`online.md`'s *The latest release*). Parallel jobs follow: `fedora-rpm` (`fedora:44`,
  player and server RPMs and SRPMs), `ubuntu-deb` (`ubuntu:24.04`, rustup stable,
  `packaging/deb/build.sh`), `arch-package` (`archlinux:latest`, `makepkg` as a build user from a
  `git archive` of the tag, the `packaging/release/` recipes, each set to the released version first so
  a recipe left behind still builds the tag), `windows-programs` then `windows-zip` (`windows-latest`, a matrix of
  `x86_64` and `aarch64`, each `packaging/windows/build.ps1 -Architecture`: the programs built, then on a runner of its own signed and packed into the zip and the Inno Setup installer, signed where the certificate secrets exist), `macos-bundle` then `macos-dmg` (`macos-latest`, `packaging/macos/build.sh` for Apple Silicon alone: the application built, then on a runner of its own put in a disk image, signed ad hoc, or with a Developer ID and notarised where the secrets exist) and `android-release` then `android-apk`; the jobs that sign hold every secret and build nothing (`release.md`'s *Signing apart from the build*); `publish` collects
  every artifact, fills the winget and Scoop manifests from the Windows files (`fill-manifests.sh`) and the Homebrew cask from the disk image (`fill-cask.sh`), writes `SHA256SUMS`, uploads all to the release and publishes it, since a published
  release is immutable; a job that failed leaves the others' assets, `publish` running whenever `release` succeeded. Everything but the APK, the Windows ARM64 archive and the Apple Silicon disk image is x86-64-v3
  (`packaging.md`). Secrets, held by the `release-signing` environment (`release.md` says what to set): `ANDROID_KEYSTORE_BASE64` (the release
  keystore, base64), `RESONATE_SIGNING_STORE_PASSWORD`, `RESONATE_SIGNING_KEY_ALIAS`,
  `RESONATE_SIGNING_KEY_PASSWORD`; the Windows signing job reads `WINDOWS_CERTIFICATE_BASE64` and `WINDOWS_CERTIFICATE_PASSWORD` when they exist and signs nothing when they do not; the macOS signing job reads `MACOS_CERTIFICATE_BASE64`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_NOTARY_KEY_BASE64`, `MACOS_NOTARY_KEY_ID` and `MACOS_NOTARY_ISSUER` when they exist and signs ad hoc when they do not (`packaging.md`). `android-release` runs `assembleRelease` with no signing variable and `android/check-release.py` over the unsigned APK; `android-apk` downloads it, runs `zipalign -P 16`, decodes the keystore to `$RUNNER_TEMP/release.jks`
  in the one step that runs `apksigner sign` (the passwords passed as `env:` references, never on the command line), runs
  `apksigner verify` and `zipalign -c -P 16`, and removes the keystore whatever happens. The three third-party actions beside the keystore (`setup-android`, `rust-cache`, `setup-gradle`) are pinned by full commit SHA of the release tag they were taken from, never a movable tag; a bump resolves the new tag with `gh api repos/<owner>/<repo>/git/ref/tags/<tag>` (dereferencing an annotated tag to its commit).

- **`macos-dmg.yml` builds the macOS disk image alone, on a manual run**, so a Mac can try the
  branch before any release: the
  `macos-bundle` and `macos-dmg` jobs of `release.yml` over the checked-out branch, the version the manifest names,
  the image uploaded as the artifact `resonate-macos` and nothing published. On a
  branch the application is signed ad hoc and no environment is named; on a `v*` tag the signing
  job takes `release-signing`.
  `gh workflow run macos-dmg.yml --ref <branch>` starts it.

- **`android-apk.yml` builds the Android APK alone, on a manual run**: the `android-release`
  and `android-apk` jobs of `release.yml` over the checked-out ref, named by the version
  the root manifest names and uploaded as the artifact `resonate-android-apk`, nothing published.
  Run on a `v*` tag it signs under `release-signing` (the keystore secrets, `apksigner verify`,
  the keystore removed whatever happens); run on a branch it names no environment and uploads
  `resonate-<version>-unsigned.apk`, aligned and held to `android/check-release.py`.
  `gh workflow run android-apk.yml --ref <branch>` starts it.

- **One runner builds and runs the headless suite.** The `headless` job runs
  `dbus-run-session -- cargo nextest run --locked --profile ci --workspace --exclude resonate-ui --no-default-features`
  in the checkout with the pinned toolchain and its own cargo cache.

CI and the release jobs install WebKitGTK 4.1 (`webkit2gtk-4.1`, Fedora's `webkit2gtk4.1-devel`,
Ubuntu's `libwebkit2gtk-4.1-dev`) for `resonate-signin`'s window.

The CI image installs DejaVu fonts so the window's kerning and ellipsis regression can render
through the platform text system; GPUI's fixed-width mock cannot reproduce a name clipped at its
shaped width.

## Android

Three Android jobs run side by side. `android` builds the Compose APK against compile SDK 37.1, runs
Android lint, the JVM tests and `check-native.py`; `android-release` builds the release variant (R8, ARM64 alone, unsigned there) and holds it to
`android/check-release.py`, which takes the signed `app-release.apk` where it exists and the unsigned
one otherwise (16 KB zip and ELF alignment, no other ABI, the JNA and boundary classes R8 must keep
by name); `android-emulator`, a matrix of two, instruments an x86_64 emulator at API 34, the
minimum, or API 36, Compose UI tests included, its debug APK built for x86_64 alone
(`-Presonate.debugAbis=x86_64`, a comma-separated list the debug variant's ABIs default to both
without), each run's report and result XML uploaded as `resonate-android-tests-api-<level>` whether or not it passed, since the log names no failing test. The emulator and release jobs only read Gradle's cache, which
`android` writes, so each resolves its own task in a dry run first (`android/resolve-dependencies.sh TASK`,
five attempts, waiting longer between each), and `android` resolves both so the cache holds them: the
test runner's and the release variant's own libraries were otherwise fetched as the task began, with
no second try, and Maven Central answers a hosted runner `429` now and then. The emulator and its
system image are installed in a step that tries three times, since the runner action gives up on a
download that arrives broken. The Gradle task compiles ARM64 and x86_64 Rust libraries with baseline CPU settings, NDK
r30 LTS and 16 KB ELF alignment, running the host binding tool against Android ELF metadata, so no
Linux sound server or GUI libraries are needed.

**Gradle keeps what it can and lets go of the machine.** `android/gradle.properties` turns on the
configuration cache and the build cache, so a build whose scripts and inputs are unchanged skips
configuring and a task whose inputs were seen before (lint's analysis, Kotlin, the JVM tests) is
taken from `~/.gradle/caches/build-cache-1` after a clean or a branch switch; on CI `setup-gradle`
carries that folder with the rest of Gradle's home. A test task taken from the cache ran on the same
inputs, Roborazzi's references among them. The build script reads what may change between runs
through providers (the root manifest's version through `providers.fileContents`, the signing
properties and variables through `providers.gradleProperty` and `providers.environmentVariable`), so
the configuration cache sees each as an input. Kotlin compiles inside the Gradle daemon
(`kotlin.compiler.execution.strategy=in-process`, still incremental), so no Kotlin daemon starts: it
would be a second JVM taking the Gradle daemon's 4 GB heap and holding it for up to two idle hours.
The Gradle daemon stops after 15 idle minutes (`org.gradle.daemon.idletimeout`), not the default
three hours.

## Tests run through nextest

- **`cargo nextest run` is the one test runner**, locally, in every CI job and in the PKGBUILDs'
  `check()` (`checkdepends=('cargo-nextest')`); nothing runs `cargo test`. Each test is a process of
  its own, every binary's tests at once, so a test's globals, threads and environment never meet
  another's (a Mac refuses a process past about two thousand threads, `macos.md`). No crate holds a
  doctest (every library sets `doctest = false`), which nextest would not run. The Arch containers
  install it with `pacman` (`cargo-nextest`, in `ARCH_PACKAGES`), the Windows and macOS jobs with
  `taiki-e/install-action`.
- **`.config/nextest.toml`**: `nextest-version` holds the oldest version the config parses under.
  The default profile never fails fast and calls a test slow at 30 s and kills it at five minutes,
  so a hung test fails its job long before the job's timeout. The CPU-heavy packages start first
  (`priority`: `resonate-analysis` at 100, the library, the phones' boundary, UPnP, Cast and the
  engine at 50), so the long tests are not the tail of a run whose sum of test time is about sixteen
  times its length on sixteen threads. `resonate-dsp`'s `corpus::` is killed at thirty minutes
  instead, since it reads as much as the corpus folder it is given holds. `resonate-analysis`'s
  `a_study_alone_and_the_study_inside_an_analysis_are_one_answer` is killed at ten minutes, since
  one of its three whole studies is paced to a quarter of a core (`analysis.md`): a hosted Mac
  took it from 142 to 171 s and once past five minutes, Windows 116 to 154 s. The `ci` profile, which every CI line names (`--profile ci`),
  prints each failure again at the end and on macOS puts `resonate-engine`'s tests in the
  `engine-alone` group (one at a time, `macos.md`).
- **A crate's integration tests are one binary, `suite`**: `autotests = false` and one `[[test]]`
  at `tests/suite.rs`, which names each `tests/*.rs` as a module (and holds a module two files share,
  `support`, `shelf`, `blocking`), since every test binary links the whole dependency tree again;
  merging the 66 binaries into 28 roughly halved the time a change in `resonate-core` takes to
  relink every test. A crate with a single file keeps Cargo's inferred binary.
  `every_crate_links_its_integration_tests_into_one_suite_that_names_each_file`
  (`resonate-words-build`'s `suites.rs`) refuses a second binary and a file the suite never
  compiles. A test runs within its file's module, so its name is `bus::…`, `keeps::…`; a test
  that starts its own binary again (a hosted daemon, a bus of its own, a process killed part way)
  asks its own thread for the name (`this_test`: libtest names each test's thread by the test, so
  no typed string can outlive a rename) and names another test through the function itself
  (`named(&the_function)`, which a rename breaks at compile time). The parent reads the child's
  report for one test run (`ran_one_test`), since a name under `--exact` that matches nothing runs
  nothing and exits 0, and fails when the child was not found to run one. The PipeWire suite's hosted
  runs print the child's stderr beside its stdout (`told_by`, the child run with `RUST_BACKTRACE=1`),
  so the panic behind a failed run under the hosted daemon is seen.
- **A skip fails where its requirement is meant to be present.** A suite that prints
  `skipped: <the missing requirement>` and passes says so through `passed_over!` (a macro in its
  `suite.rs`; a single-file crate holds it itself), which panics when the file's `REQUIRED_BY`
  switch is `required`, as `RESONATE_COREAUDIO_TESTS` and `RESONATE_SYNC_NEARBY_TESTS` already did.
  The switches: `RESONATE_MPRIS_BUS_TESTS` (a session bus, and `dbus-run-session` for the tests that
  host their own), `RESONATE_MPRIS_PORTAL_TESTS` (`trash::`'s portal), `RESONATE_MPRIS_SANDBOX_TESTS` (`trash::`'s sandbox: `bwrap`, `xdg-dbus-proxy` and a kernel that lets them unshare),
  `RESONATE_TERMINAL_TESTS` (`setsid`, a pseudo-terminal, `/dev/full`), `RESONATE_CONSOLE_TESTS` (Windows:
  ConPTY and an audio endpoint), `RESONATE_PIPEWIRE_STREAM_TESTS` (a running PipeWire daemon with a
  sink), `RESONATE_PIPEWIRE_HOSTED_TESTS` and `RESONATE_LISTEN_HOSTED_TESTS` (`pipewire`, `pw-cli`,
  `pw-link` to host a daemon), `RESONATE_LISTEN_CAPTURE_TESTS` (a running daemon `pactl` can load a
  null sink into), `RESONATE_CODEC_ENCODED_TESTS` (ffmpeg, `flac`, `metaflac`, `wavpack`, `mac`,
  `lame`), `RESONATE_ANALYSIS_REFERENCES_TESTS` (ffmpeg with libvorbis, `fpcalc`, `lame`; `faac`,
  `fdkaac`, `twolame` and ffmpeg's libopus stay optional), `RESONATE_DSP_RESTORATION_TESTS`,
  `RESONATE_LIBRARY_FFMPEG_TESTS`, `RESONATE_VAULT_TESTS`, `RESONATE_ENGINE_FFMPEG_TESTS` and
  `RESONATE_YTMUSIC_FFMPEG_TESTS` (ffmpeg with libopus, and `flac` for the vault), `RESONATE_CAST_MULTICAST_TESTS` (mDNS answered over multicast),
  `RESONATE_SERVER_PAGES_TESTS` (`node`, for the served pages' script), `RESONATE_SERVER_FIREFOX_TESTS`
  (`firefox` on the path; a snap Firefox stays a skip) and `RESONATE_SERVER_SYSTEMD_TESTS` (a host
  running systemd, for the DEB maintainer scripts),
  with `RESONATE_COREAUDIO_TESTS` and `RESONATE_SYNC_NEARBY_TESTS`. A skip that is the machine's
  doing and no tool's (a user who writes through a read-only mode, no second filesystem, no user
  namespace) stays a skip. A suite behind an opt-in gate (`RESONATE_ONLINE_TESTS`,
  `RESONATE_DRAG_TESTS`, `RESONATE_UI_LAB_REFERENCE_TESTS`, `RESONATE_DSP_RESTORATION_CORPUS`)
  skips only while the gate is closed: past it, a missing tool fails.
  The `headless` job sets the switches for what `ARCH_PACKAGES` installs (and the portal's tools, which its own step adds) and a hosted daemon needs
  (the bus, portal, terminal, hosted PipeWire, ffmpeg and encoder switches, and the server's pages
  with the `nodejs` its own step adds) and the `workspace` job sets
  `RESONATE_TERMINAL_TESTS`; the rest name something CI has no way to provide (a running
  daemon, a sandbox the container's seccomp allows, multicast, a sound device) and are set by hand where it exists.
  A lib or bin target holding no test sets `test = false` (`resonate-driven`, the server's and the
  sign-in window's binaries, `resonate-bindgen`), so no empty harness is linked.

## One resolve or the other

**A test's output must not depend on which packages one `cargo` line names**, since cargo unifies a
dependency's features across everything the line builds: gpui turns on `serde_json`'s
`preserve_order` and `image`'s `dds`, `exr`, `ff`, `hdr`, `ico`, `pnm`, `qoi`, `tga` and `tiff`,
so a crate's own build and a build holding gpui read the same bytes differently where a feature
changes what is read or written. Which run holds which resolve:

- `cargo xtask test` and `nextest run --workspace` hold the whole workspace's, gpui in; `--changed`
  and CI's `-p` lines hold the named packages' alone, gpui only when a gpui crate is named.
- CI's `headless`, `windows-tests` and `macos-tests` lines leave `resonate-ui` out and run
  `--no-default-features`, so no gpui is in them; its `workspace` job runs `resonate`,
  `resonate-ui` and `resonate-ui-lab` alone (`-p`), so no crate's text fixture is read under gpui's
  features there. The whole-workspace resolve is local (`cargo xtask check`).
- **A feature that changes an output is pinned in the root manifest**, so every resolve agrees:
  `serde_json` takes `preserve_order` there (`serde_json_keeps_keys_in_the_order_they_were_put_in_in_every_build`
  fails the build of any crate that drops it), and a map put in `json!` is kept in insertion order
  wherever it is built. A file written from such a map is still sorted on writing where it is
  committed (`lab.md`'s export), so it does not follow a scene's code order.
- The other features gpui unifies in change no text a test compares: `image`'s extra decoders are
  reached only through a format the code names (`a_picture_in_a_format_the_vocabulary_does_not_name_is_never_drawn_as_one_it_does`),
  `jiff`'s bundled zone data and `roxmltree`'s `positions` change no output. **`cargo xtask unified`
  checks them without building `resonate-ui`** (`unified::resolved`, `plan::unified`): it compares
  `cargo tree --workspace` against `--exclude resonate-ui --no-default-features` by package name
  and version (so two majors like `zbus` 5 and 6 never cross), keeps every extra feature of a
  dependency a headless package directly names (skipping transitive-only dependencies Cargo cannot
  name on `--features`), expands to every headless package depending on an affected one, and runs
  one `cargo nextest run --no-default-features` over them with `--features <dependency>?/<feature>`
  (weak syntax so an inactive optional dependency in another package stays off), under
  `dbus-run-session` on Linux where present. A test that fails there compared output a unified
  feature changed, so the feature is pinned or the output made independent of it. It stays its own
  subcommand, out of `cargo xtask check` (whose `test` already runs the full `--workspace` resolve)
  and out of CI (its own feature hash rebuilds the headless tree beside `headless` against the
  10 GB cache cap).

## Profiles and target

- **The binary is the one default member** (`default-members = ["crates/resonate"]`), so a bare
  `cargo build`, `run`, `check` or `clippy` compiles the player and nothing else: every member had
  been a default, so a bare build compiled `resonate-signin`'s window (gtk-rs, WebKitGTK),
  `resonate-bindgen` (uniffi's generator), `resonate-mobile`, the server and xtask too, and a bare
  `cargo run` failed, six binaries being there to choose from. Measured cold on 24 threads: 3 min
  56 s and 4 636 CPU seconds for every member, 3 min 18 s and 4 005 for the player. Every line
  `cargo xtask`, CI, the recipes and the phones' scripts run names `--workspace` or its packages, so
  none moved.

- **A debug build optimises what plays and nothing else**, since an unoptimised resampler cannot
  keep up with the music while an unoptimised window, catalog or network crate only compiles
  faster: `[profile.dev]` is `opt-level = 0`, and `[profile.dev.build-override]` keeps proc-macros
  and build scripts at `opt-level = 0` with `debug = false`; every normal dependency (`package."*"`)
  except uniffi's binding generator (at 0) and the crates on the realtime path (`resonate-core`, `-audio`,
  `-engine`, `-codec`, `-pipewire`, `-wasapi`, `-coreaudio`, `-apple`, `-listen`, `-upnp`'s live
  stream and `-mobile`'s Oboe callback, `realtime.md`) are at 1, while `resonate-dsp`,
  `resonate-analysis` and the heavy external dependencies (`rustfft`, `realfft`, `flacenc`,
  `libzstd-rs-sys`, `zune-jpegxl`...) stay at 3 (`resonate-vault` inherits 0 while its encoders
  stay at 3); debug assertions stay on. A crate joining the realtime path takes a
  `[profile.dev.package]` table at 1. At 1, `resonate-library` alone took 51 s to build where 0
  takes 13 s; the window's own spectrum transform (`spectrum.rs`) is the cost a debug build pays.
- **Debuginfo is `line-tables-only` for the workspace and none for dependencies, split out of the
  link** (`split-debuginfo = "unpacked"`; Cargo leaves it off on Windows MSVC, whose only stable
  choice is `packed`): a panic's backtrace still names file and line in our code from the line
  tables kept in the binary, and a dependency's frame keeps its name. The rest of the DWARF stays in
  each object instead of being copied into every test binary, which had made the binary 691 MB,
  most of it `.debug_info` and `.debug_str`. Measured cold over `cargo nextest run --workspace
  --no-run` on sixteen threads against `opt-level = 1` everywhere with line tables in every crate:
  2 872 CPU seconds against 4 298, 223 s against 393, `target` 15 GB against 22, the binary 347 MB
  against 691; a new item in `resonate-core` rebuilt every test binary in 71 s against 89, in
  `resonate-library` the binary in 9.5 s against 17.4, in `resonate-engine` in 14 s against 23. An
  item added to `resonate-ui` cost the same 26 CPU seconds under both, its 158 000 lines being one
  crate. A debugger session that needs variables builds with `CARGO_PROFILE_DEV_DEBUG=full`.
- **The release profile is speed first**: `opt-level = 3`, never `"s"` or `"z"`. Measured on the
  binary (89.3 MB, 3 min 56 s cold): fat LTO took 82.4 MB at 9 min 46 s and lld's `--icf=all` 86.0
  MB. The profile keeps thin LTO, so a release built by hand stays quick; what ships takes fat:
  `release.yml` and both phones' build scripts set `CARGO_PROFILE_RELEASE_LTO=fat`. `"s"` took 68.2 MB and is refused, since it slows what plays.
- **The linker stays `rust-lld`, rustc's default on x86-64 Linux.** Measured over the headless test
  build (`cargo test --no-run --workspace --exclude resonate-ui --no-default-features`, 61 links,
  16 threads, every link timed through a wrapper, one target directory each): cold build `rust-lld`
  190.6 s, `wild` 0.11.0 193.0 s, `mold` 3.0.0 182.8 s; after touching `resonate-core`'s `lib.rs`,
  `rust-lld` 33.8 and 33.3 s, `wild` 37.3 and 51.9 s (summed link time 108 s against 191 s), `mold`
  14.6 s (one run). `wild` is slower than the default here and is not pursued. `mold` shortens a
  relink after a change in core by more than half and a cold build by 4 per cent, but it is a
  system package none of the Fedora, DEB, Flatpak and Arch recipes carry and no crate brings, and a
  `.cargo/config.toml` naming it would break every build without it, so a build that wants it
  sets it in a `RUSTFLAGS` of its own (the measurement turned the default off with `-C linker-features=-lld` and put a directory holding `mold` as `ld` first on the linker's search path with `-C link-arg=-B`).
- **`--profile profiling`** is release with symbols for `perf` and `cargo flamegraph`.
- **`.cargo/config.toml` sets `target-cpu=native`** so the resampler vectorises. The `-git` Arch packages
  keep it; the release assets build for `x86-64-v3` (the macOS disk image for `aarch64-apple-darwin`'s own baseline, `RUSTFLAGS` emptied), the Flatpak and CI for the baseline, and
  anything producing a binary for another machine sets `RUSTFLAGS` back over it (`packaging.md`).

## Fuzzing

- **The hand-rolled parsers are fuzzed from outside the workspace**: `fuzz/`'s `[workspace]` table
  detaches it, so workspace lints do not reach libfuzzer's macros. Forty targets: `listens` (the ListenBrainz JSON lines `history --import-file` reads, holding that each listen kept names a song and an artist and a refusal names a line the input has), `together` (what a shared list and a party say, a party's range asked and answered (a cut's and every refusal), their reading back and that ops converge whichever order they cross), `probe`, `boxes`,
  `cue` (beside the sheet's reading, `SheetText`'s `own` and `edited` over every field and scope, the edit read back), `rating` (the lofty reads a retag preview makes, `rating_in` and `Counted::read_in`, the input's first byte choosing the extension), `lrc`, `lyricsfile`, `ttml`, `playlist`, `search`, `uri`, `decoded`, `equaliser` (a profile's text round trip, then the stage built from it at 44.1, 96 and 192 kHz with `fitted_preamp` and an impulse through it), `store` (`Store::read_in` over a file's bytes, an import held to `BOOST_AT_MOST_DB` and its stage run the same way), `targets` (`BuiltIn::parse`), `mcp`, `sync`,
  `rewriter` (the vault's `bare` over every container and `declared_digest`), `unpacking` (zstd frame
  indexing and the reader, and the vault's `standing::of_a_flac` and `of_a_packed_wave`), `padding` (the tag writer's padded heads and its Matroska rewrite, then a picture attached to what the rewrite laid, held byte for byte to the tags and the picture laid together as a keep writes them, kind 5), `journal` (an undo journal,
  sealed by the seam so the checksum is not the fuzzer's to guess, and a whole copy's trailer and record read off a file), `overlay` (the write overlay
  driven against a byte-vector model, then landed), `cover` (`Drawing::of` and its scalings), `transcode` (the vault's JPEG-to-JXL transcode and its reconstruction),
  `pages` (the shared-page, Spotify, YouTube, TIDAL embed, song.link and Apple Music readers), `manifest` (TIDAL's BTS and
  DASH documents), `kept` (the analysis cache reader), `sofa` (an HRIR set through `hdf5-reader`, whole and streamed from a held source), `musicbrainz`
  (a lookup and an answer read back as themselves, and a line of the export's COPY text), `replication`
  (an input opening as bzip2 read whole as a replication packet through `packet_read`, bzip2 and
  tar, holding that one read is the sequence asked, and every input as `pending_data` rows and their
  JSON alone, seeded with the packets `tests/mirror.rs` replicates; `mibz2` sets up its decoder for
  each packet, so a packet runs at about a dozen inputs a second), `bzipped` (any bytes through
  the crate's two `mibz2` readers, `bzip2_decoded` and `bzip2_decoded_across`, beside
  `libbz2-rs-sys`: the two agree, and agree with the reference wherever it reads, but for a
  randomised block, `dependencies.md`; seeded with small streams, one of blocks of 1, several one
  after another, cut, flipped and trailed ones), `upnp` (an SSDP
  answer, a renderer's description, a chunked body, a SOAP answer, an address and the stream server's request head (`serve::read_a_request_head`), holding that no
  control address leaves the host that described the renderer; and what a control point asks the
  media server: an `M-SEARCH`, a request head and path, a GENA head, a `SearchCriteria`, an object
  id, a `Range` span and a SOAP request answered against an empty catalog, the answer reading as XML),
  `dlna` (a media server's DIDL-Lite listing, bare and inside a SOAP answer to Browse, holding every entry
  to an id and a title and every address to the server's host, `upnp.md`), `cast` (a Cast frame's protobuf and the
  JSON in it, read back as itself), `server` (the sync server's invitation page request, the
  gateway's request head and its `Range` header over a total, holding that a span lies within it; the
  input's first eight bytes are the total), `ipc` (the frames `resonate-mpris`'s `wire.rs` carries
  over a Windows pipe or a Mac's socket, read as requests and as replies and held to re-encode to
  the same bytes), `stun` (an answer on the QUIC socket, `binding_answer`), `measurement`
  (`read_response`: a measurement or calibration file, holding its points ascending and every
  interpolation finite, then `fit` of it to each built-in target, its stage run as `equaliser` runs one) and `catalogue` (the AutoEq index, holding that no `DeviceId` leaves its
  folder).
- **`probe`'s input is the file and its last three bytes are the run's shape**, so a seed stays a
  plain file a player opens (`fuzz_targets/held.rs`, its `MediaProvider`, is shared with `boxes` and
  `cue`): the last byte's low bit serves it as a pipe (`held::Arrival::Piped`: no seek, no length,
  the spool path), the next asks DSD as samples rather than DoP, the six above hint an extension off
  `AUDIO_EXTENSIONS` (zero hints none); the two before it are seeks, each a 256th of the length, then
  a seek back to the start and `settle_the_spool`. Beside `probe_stream`, `probe_cover_art` and `probe_span` the target runs `probe_scanned` and `probe_pictured` (both pictures). `cue` resolves every `FILE` line against names a
  folder could list through `the_one_a_cue_names`, `the_best_a_cue_names`, `the_folder_a_cue_names`.
- **What a fuzz run found stays found**: a failing input is copied into
  `crates/resonate-codec/tests/found/` and `tests/found.rs` probes and decodes each, holding every
  block to what a decoder makes (a WavPack packet claiming hours of a hole once asked for 16 GiB in
  one block); the same test replays `fuzz/seeds/probe`. **The hand-written SYLT reader has a seed in
  each stamp format**: `tone-id3.mp3` times its words in milliseconds (Latin-1), `tone-sylt-frames.mp3`
  in MPEG frames (UTF-16 with a byte-order mark, no USLT beside it), and
  `the_probe_seeds_reach_the_timed_lyrics_reader_in_either_stamp_format` holds both to reading as
  timed words.
  `equaliser` holds that what it writes of an EqualizerAPO profile reads back the same, and the stage the profile builds keeps an impulse finite and under `ESTIMATE_SLACK` times the loudest point the deepest preamp cannot take back (`fuzz_targets/stage.rs`, shared by `equaliser`, `store` and `measurement`; `stacked-boosts.txt`, 32 bands at +40 dB, is why the bound is the peak left over rather than full scale). `lrc`,
  `lyricsfile`, `ttml`, `playlist`, `mcp`, `ipc`, `stun` and the targets above that reach a private reader use seams compiled only under `#[cfg(fuzzing)]`; `mcp` reads
  lines and envelopes and never dispatches, a tool being free to touch the filesystem.
- **A run is at `-max_len=262144`, libFuzzer's 4 KiB hiding what only a large input costs**: the
  quadratic scans and the nesting that overflows a stack need tens of kilobytes. A target with a
  grammar has a dictionary beside the others in `fuzz/dictionaries/<target>.dict` (`lrc`, `ttml`,
  `lyricsfile`: stamps, tags, elements, attributes, offset-time units, entities, YAML's escapes and
  anchors), passed as `-dict=dictionaries/<target>.dict`; a dictionary holds no comment, as no other
  source does. `lrc`, `ttml` and `lyricsfile` hold the lyrics they read to `fuzz_targets/bounded.rs`: no
  line longer than the input, the text of the lines and the words together no longer than the input
  (`lyricsfile`), than the input times the 64 nested paragraphs a TTML may hold, each read once
  for every paragraph around it (`ttml`), or than the 1 MiB of text an LRC set may keep, a line
  repeating once for each stamp on it (`lrc`). `ttml`'s input opens with its shape where the first
  byte is 0, 1 or 2 (nest `p`, `span` or `div`) and the next two, little-endian, say how deep: the
  target nests that many into a fixed scaffold, since a flat mutator never writes sixty thousand
  matched pairs; any other first byte is the document. With the bound `Unread::TooDeep` reverted it
  finds the overflow of the paragraph walk in seconds, and `nested-past-the-stack.bin` is the input
  it found.
- **`fuzz/seeds/<target>`** holds the smallest file of each thing a target reads, a second corpus
  folder; a grown `corpus/` is gitignored. Seeds are added by hand; nothing but a person runs the
  targets.
- **`ape-decoder` and `symphonia-codec-wavpack` wrap on malformed input by design**, so their
  overflow checks are off in `[profile.dev]`: an overflow panic inside either is not a finding;
  `fuzz run -O` says what a release build would do.

## The DSP lab

- **`dsp-lab/` measures `resonate-dsp`'s stages and the engine's whole chains for quality and cost,
  from outside the workspace**: its own `[workspace]` table, like `fuzz/`, so no workspace build,
  lint or `cargo tree` sees its references. It reaches `resonate-core`, `resonate-dsp` and
  `resonate-engine` by path, `realfft` for spectra and `clap` for its grammar. Its two references are
  features, both on by default: `soxr` links the system libsoxr through `pkg-config` (the one C
  library wanted anywhere, since that library is what is measured; nothing in the workspace may
  depend on it) and `rubato` is pure Rust. `--no-default-features` builds and tests with neither.
  `cargo xtask fmt` formats it beside `fuzz/` (`DETACHED` in `plan.rs`), and its `Cargo.lock` is
  raised with the workspace's: every crate both name sits at the version the root lock holds
  (`rubato`, which the lab measures at 5.1.0 against the workspace's 0.16.2, is the one that differs).
- **The seams.** A `Subject` names a setting and opens a `Running` (f64 interleaved in, pushed then
  finished, with the latency it claims), so every implementation pays the same buffers. `Stage`
  makes one of any `Processor` and its `Driven` drives it block by block. `Resonate` covers the
  resampler's levels, phases and `Tuned` candidates. `Recipe` (SoXR) and `Rubato` (FFT, two sincs,
  cubic polynomial) are the references. `Played` is a whole chain: a source, a sink's
  `SinkFormats` and an `EngineConfig` go through `plan_output` and `build_chain` with the engine's
  block, the input is rounded to the source's words and the output to the sink's (`in_words`), so a
  chain measured is the chain played. A `Running` that can be reset says so (`starts_over`: `Driven`
  resets its `Processor`, `Playing` its `Chain`, a reference cannot), which
  `ran_again_after_a_reset` reads. A `Suite` names its subjects, its rate `Pair`s, its `Metric`s
  and how it measures one subject at one pair. Each `Metric` carries the way that is better and a
  `Tolerance`, and `suites::all` is the one list a suite is added to. `measured_everywhere` shares
  the subject-pair cases among every core; `timed` runs them one at a time.
- **The suites.** `resample` is the resampler against SoXR and rubato (below). `dither-16` and
  `dither-24` cover each kind and shaping: noise to Nyquist and A-weighted, where shaping moves it,
  the harmonics of a one-step tone, noise modulation across levels, the grid and the frames to
  silence. `eq` covers single bands of every kind and whole curves against
  `Profile::magnitude_db_on`, and the impulse against the design. `gain` is the gain heard against
  the gain asked and the overs a hot input makes. `peak` is the true-peak guard against `Overs`
  (an inter-sample over, a +1 dBFS tone, a null under the ceiling), each output's peak read whole,
  never from a cut that would itself ring past the ceiling. `remix` is every matrix heard
  tone by tone against `Remix::gain`. `crossfeed` covers the direct and crossed paths, the crossed
  delay and a centred source's spread. `sing-along` is a centred source at 50 Hz and 1 kHz and a
  hard-panned one in its own channel and what of it reaches the other. `convolve` is against direct convolution at the response's
  rate and redrawn. `restore` covers repair and extension on noise walled at 16 kHz. `chain` is
  eleven planned chains, from bit-perfect to room correction, with THD, THD+N, A-weighted dynamic
  range, SMPTE IMD, the response's spread, the gain asked and heard, latency and a null where the
  rate and layout do not change. `stress` borrows every subject of ours the other suites hold, at
  each one's own rates among eight (`Borrowed`, named `<suite>: <subject>`), and feeds each the
  same generated inputs: full-scale noise, a 0 dBFS square, Nyquist, a DC step, impulses, a sweep,
  a tone under every word, a NaN and an infinity, silence and 12 s of silence after noise. It
  counts what is not finite and what falls under f32's normal range, reads the loudest sample,
  what silence and a tail leave, what a NaN leaves a second on against a clean run, the null
  across blocks of 1, 37, 1 024 and 4 096 frames and after a flush and a reset, and the frames
  beyond the input times the ratio. Two bugs it found when first run are held by tests in
  `resonate-dsp` as well (`blocks_shorter_than_the_filter_hand_on_the_track_whole_and_alike`,
  `a_convolver_reset_after_its_flush_flushes_the_whole_tail_again`). Its readings are bit for bit
  but a chain's and a dither's reset, which read the dither's own noise.
- **The measures** (`analysis/`): tones sit on whole FFT bins (`on_the_bins`) at 2^16 frames
  widened with the rate (`analysed_frames`), analysed after 0.75 s of settling, so a rectangular
  window leaks nothing. The response is a multitone of 48 log-spaced bins at random phases, THD
  counts harmonics 2 to 10, and THD+N everything from 20 Hz to 20 kHz but the fundamental. A tone
  fed to one channel is read on that channel alone (`heard_where_fed`), since a downmix leaves the
  other near silent.
- **A claimed latency is not where the samples land.** The true-peak guard, the resampler,
  restoration and the sing-along hold their delay back and hand the samples on aligned (measured 0). The convolver
  hands them on a partition late (measured as claimed). So every null is aligned by the delay an
  impulse measures (`held_back`), never by the claim, and both are tabled.
- **Readings become a baseline.** `measure --tsv FILE` writes every reading as `suite`, rates,
  subject, metric key and value apart by tabs, and `--record FILE` writes the same as a baseline.
  `--against FILE` names each reading worse than the baseline by more than its tolerance, and each
  kept reading no longer measured (a case that was not run or a metric a case no longer gives),
  then fails; it fails as well when nothing at all was held, and a worker's panic is an error
  (`WorkerPanicked`), never an empty result. A run of fewer suites or with `--only` holds only the
  baseline rows those could have measured (`in_scope`), so a subject deleted from a suite that ran
  fails whatever was named. `dsp-lab/baseline.tsv` is the committed baseline,
  recorded on this machine with the default features. Everything is seeded but the engine's
  dither, which is seeded from the clock, so the THD and SMPTE IMD of a chain whose plan dithers (`dither_to` is set: `THD_LOUD_DITHERED`,
  `IMD_DITHERED`, a few bins at the dither floor, which moved 6.8 and 4 dB over six runs) are held
  within `AMONG_DITHER` (10 dB) and every other reading, a bit-perfect or float chain's included,
  within its own tolerance (`THD_LOUD`, `IMD`, `DECIBELS`, 0.5 dB). A `Tolerance` allows its absolute
  figure or a relative share of the baseline, the share capped at `relative_at_most` (`LEVEL`: 2 %
  and at most 1 dB; `SHARE`, a ripple or deviation: 10 %). Re-record
  only where a change is meant to move a figure, and say which in the commit.
- **The resample suite is the old comparison, unchanged in arithmetic**: nineteen settings
  (Resonate's four levels, High and Very high each intermediate and minimum, SoXR's eight recipes,
  VHQ steep, intermediate and minimum) plus rubato's four, at seven rate pairs. SoXR runs on one
  thread. Tones sit on a 1/64 Hz grid so every phase reduces exactly (`signal::phase_at`), and the
  least-squares fit (`fit::Window`) reads levels down to the f64 floor over the settled middle
  0.6 s of 1.2 s. rubato is queued chunk by chunk. Its `output_delay` is trimmed and its tail
  pumped with empty partial chunks until it has given `ceil(ratio × input)` frames, as SoXR does,
  and a chunk may give none, so only `EMPTY_PUMPS_AT_MOST` in a row is a stall. Its report and
  plots are the old tool's to the byte for the rows it had.
- **Timing wants an idle machine**: `time [SUITE..]` times throughput as the best of five runs over
  4 s of noise in 1 024-frame blocks, and construction as the first build in the process and the
  best of nine after, in each subject's own layout (stereo by default). `candidates FILE
  [--no-timing]` measures and times one candidate per line, kernels and recipes, in one table: a
  rejection, a ringing, a pre-echo and a latency for each pair (`tuning.rs`, a `Resonate::Tuned`
  through `Resampler::with_params`). That is how every preset was chosen: a window that wins at
  44.1 to 48 kHz can lose going up. `design_window.py` (numpy alone) prints a level's window as
  `resample.rs` holds it, to the bit.
- **`restoration_corpus.py` writes the restoration's real-music corpus** (`audio.md`): it cuts an
  excerpt of each lossless file it is given (`--seconds`, from `--at` of the track, kept at 44.1 or
  48 kHz, any other rate taken to 48 kHz) and encodes it with every encoder found (`lame`, ffmpeg's
  `aac` and `libvorbis`, `faac`), writing `corpus.tsv` (original, encode, codec, encoder, setting
  and the encode's own rate) beside them. The sources are only read; the folder is the listener's
  and never committed.
- **Not in CI**: a hosted runner has no libsoxr and its timings would mean nothing.
  `docs/DSP.md` is the report of every suite, `docs/dsp/` its plots, and `docs/RESAMPLING.md` the
  resampler's own report with `docs/resampling/` its plots. The `measure-dsp` skill runs the lab
  and holds it to the baseline after a DSP change; the `compare-resamplers` skill refreshes the
  resampler's report.

## The UI lab

- **`crates/resonate-ui-lab` is a workspace member whose whole body hangs off its `window`
  feature**, never a detached crate like `dsp-lab/`: a detached one builds gpui into a target of its
  own (many GB, a long cold build) from a lock of its own that drifts from the root's, and a member
  whose normal edges named `resonate-ui`'s `lab` would unify that feature into every `--workspace`
  build, so the binary `cargo nextest run --workspace` links would carry the lab and its
  `resonate-ui` would no longer be the one `cargo run` builds. So its one binary, `ui-lab`, has
  `required-features = ["window"]` and every dependency is optional behind `window`: a workspace
  build, lint or test resolves the package with no edge and builds nothing of it, and
  `cargo tree --workspace` still shows `resonate-ui` with no `lab`. The layering job holds both
  sides: `only resonate-ui-lab` (no workspace crate without the feature) and `reached_only_by
  resonate-ui-lab` (nothing reaches it), beside the refusals that keep `resonate-lab` out of what
  ships.
- **It is built and run through `cargo ui-lab`** (`.cargo/config.toml`'s alias, `run --package
  resonate-ui-lab --features window`). On Linux, optional dependencies under `window` bring the
  shared crates to the binary's default feature sets. The lab's smallvec build dependency selects
  the host features of the binary's word build. The workspace's fluent-syntax declaration takes
  its empty default so the word builder shares its copy with fluent-bundle.
  `shared_dependencies_use_the_same_feature_sets` runs locked `cargo tree` for each package
  separately, compares the feature sets of each shared package over normal and build edges,
  and names every difference outside the two expected cases. Only the lab
  enables `resonate-ui`'s `lab`, and the binary alone uses toml_edit at runtime with `display`
  and `parse`. Both share toml_edit's host copy with `parse` alone. On x86-64 Linux, the
  `cargo build` unit graphs counted 112 lab units outside the binary's graph before alignment.
  The lab binary, the scene library, and `resonate-ui` and its two build-script units with `lab`
  account for the five remaining. GPUI and its platform and renderer units are shared.
- **CI builds, lints and tests it on Linux**: the `clippy` job's `cargo xtask lint --full` runs `cargo
  clippy --package resonate-ui-lab --all-targets --features window` as its last line (clippy
  wraps every workspace member it compiles, so `resonate-ui`'s `on_stage.rs` is linted there too),
  and the `workspace` job names `-p resonate-ui-lab --features resonate-ui-lab/window` beside
  `resonate` and `resonate-ui`, so the lab's tests share that job's one build rather than a resolve
  of their own (the window and the binary tested there carry `lab`, which only adds). `cargo xtask
  test --full` runs the lab's own nextest line as its last step, a resolve of its own locally, so
  `cargo xtask check --full` covers what both jobs do. Its shot needs a compositor, a GPU and KDE's tools, so no job shoots, and the reference check
  (`ui-lab check`, `lab.md`) is local: its suite (`tests/suite.rs`, `required-features =
  ["window"]`, so a `--workspace` line builds none of it) runs the check only under
  `RESONATE_UI_LAB_REFERENCE_TESTS`, which no job sets. The Windows and macOS jobs never build it.
