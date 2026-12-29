# AGENTS.md

For coding agents other than Claude Code. Claude Code loads `CLAUDE.md` and `.claude/rules/` itself;
any other agent reads them itself, and this file says which, when, and what is not negotiable.

## Read before you touch anything

1. **`CLAUDE.md`**: the project, the crates and how they may depend on each other, the invariants
   the layering protects, the commands. With the rules it is the authority on the design; this file
   does not repeat it.
2. **`.claude/rules/rust-style.md`**, **`.claude/rules/errors.md`** and
   **`.claude/rules/language.md`**: they apply to every Rust file.
3. **Every other `.claude/rules/*.md` whose scope covers a file you are about to change.** Each
   opens with a YAML `paths:` list of globs; a file you edit matching one makes that rules file
   required reading first. One with no `paths:` applies everywhere. `CLAUDE.md`'s table says what
   each covers.

The rules are dense prose written for this: most odd-looking choices in the code have their reason
there, and "simplifying" one away reintroduces the bug it was there for.

## Not negotiable

- **Never write a comment.** No `//`, `///`, `//!` or `/* */`, nor the equivalent in any other
  language, shell and YAML included; no exception for invariants, footguns or protocol quirks. What
  a comment would say goes into the code (a named `const`, a newtype, an enum variant, an extracted
  function) or, for the wider design, into `CLAUDE.md` or `.claude/rules/`. Editing a file that has
  comments, delete those in the code you touch.
- **Format with `rust-formatter`, never `cargo fmt` or `rustfmt`.** It drives nightly rustfmt with
  `StdExternalCrate` grouping and crate-level import merging, and formats `.toml` too; `cargo fmt`
  formats to different rules. `rust-formatter --check` is the read-only check. Where it is not
  installed, say so rather than reaching for `cargo fmt`.
- **Never put the maintainer's name, e-mail address or repository details anywhere**: not a request
  header or User-Agent, payload, URL, fixture, default value or generated code. Software identifies
  itself with the User-Agent `resonate`.
- **Errors are typed.** One `thiserror` `Error` per crate; no `String`/`anyhow`/`Box<dyn Error>` as
  a description; opaque foreign errors paired with an operation enum; no `#[non_exhaustive]`; no
  variant nothing constructs; `size_of::<Error>() <= 128`. `errors.md` has the whole of it.
- **`parking_lot` locks, never `std::sync`'s.** `AHashMap`/`AHashSet` only where keys are our own;
  SipHash wherever they arrive from outside.
- **The crate layering is enforced.** `cargo tree -p <crate>` is the authority; the `layering` job
  in `.github/workflows/ci.yml` refuses the forbidden edges.
- **A stored format is migrated, not broken.** Every store has one `V1`, the released baseline of 0.1.0:
  a SQLite schema change is a step appended to `MIGRATIONS`, and `V1` and existing steps are never
  edited. Delete-and-rescan only for data that cannot be carried forward. The same holds for profiles
  and the config file.
- **Never run a write pass against a real music library.** `organise --apply`, `tag --apply` and
  `vault --import --apply` work on a copy, never on the listener's own files.

## How work is done here

- **Do the work, not a document about it.** No plan files, design docs or handoff write-ups unless
  asked; the review happens in the diff and in git.
- **Anything that edits, commits or pushes runs one agent at a time.** Read-only work (audits,
  search, review) may fan out; work changing the tree does not. Where several agents are used, each
  result is verified by running the project's checks, not by trusting its report, and its diff is
  read for hunks that trace back to nothing asked for.
- **Commit messages are Conventional Commits**: `type(scope): imperative line` in lower case, the
  type one of `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`, `chore` and
  `revert`, the scope optional and naming the area (`fix(ios): keep the queue over a relaunch`,
  `feat: hand a listening party to someone else`, `chore: release 0.10.0`), saying what changed
  for the listener or the code, with a body where the why is not obvious.
- **Playlists are finished.** Do not propose playlist work or reopen a playlist item; playlist code
  changes only because something else broke there.

## Checks

Run before committing; `.github/workflows/ci.yml` runs them, bar the formatter, on every push to
`master` and every pull request, beside the layering refusals (`build.md` has CI, the release
workflow, the profiles and the fuzz targets).

```
cargo xtask check                     # the gate: format check, the advisory audit, the default-feature clippy line, the quick tests; --full for every clippy line, every test and both labs; --changed for what a branch touched
cargo xtask lint                      # the default-feature clippy line, -D warnings; --full for every line CI runs
cargo xtask audit                     # cargo audit over Cargo.lock, a new advisory fails; the known ones are ignored by id in .cargo/audit.toml; local only
cargo xtask test                      # cargo nextest run --workspace --profile quick, under dbus-run-session where there is one; --full for every test
cargo xtask unified                   # headless packages' tests with every direct dependency feature the workspace unifies in; local only
cargo nextest run --workspace --exclude resonate-ui --no-default-features   # the usual inner loop; never `cargo test`
cargo nextest run --workspace                                               # everything, gpui included
dbus-run-session -- cargo nextest run -p resonate-mpris bus::              # the session-bus tests, on a bus of their own
cargo clippy -p resonate-ui-lab --features window --all-targets -- -D warnings   # the UI lab, which no --workspace line builds (build.md)
cargo nextest run -p resonate-ui-lab --features window                      # its grammar, the last-shown file and the comparison
cargo ui-lab shoot playing-with-lyrics --pane lyrics --out lyrics.png         # a scene drawn in a hosted KWin to a PNG; local only (the ui-lab skill)
cargo ui-lab check                                                          # every reference shot again and compared pixel by pixel, a marked copy of each change; `cargo ui-lab record` accepts them; local only
RESONATE_BENCH_CEILINGS=1 cargo bench -p resonate-dsp --bench stages  # DSP costs under ceilings
RUSTFLAGS= cargo xwin check --target x86_64-pc-windows-msvc --workspace --exclude resonate-mobile --exclude resonate-bindgen --exclude resonate-pipewire --all-targets   # Windows; CI's `windows` job runs it natively; `--target aarch64-pc-windows-msvc` is ARM64
RUSTFLAGS= SDKROOT=<MacOSX.sdk> CC_aarch64_apple_darwin=clang AR_aarch64_apple_darwin=llvm-ar CFLAGS_aarch64_apple_darwin="--target=arm64-apple-macos13.0 -isysroot <MacOSX.sdk>" cargo xtask lint --full --target aarch64-apple-darwin   # macOS, types alone; CI's `macos` jobs build and test it natively (`macos.md` has the SDK and the shader file)
cargo xtask fmt --check                                               # rust-formatter --check of the workspace, fuzz/ and dsp-lab/; local only, not in CI
cargo xtask sweep --dry-run                                           # what the build folders' sweep would remove: unused for 7 days, then the oldest past each budget; local only
cd fuzz && cargo +nightly fuzz build                                  # the parsers' fuzz targets
cargo xtask android                                                   # :app:assembleDebug :app:lintDebug :app:testDebugUnitTest, then check-native.py
python3 android/check-release.py --sdk "$ANDROID_HOME"               # after :app:assembleRelease
android/gradlew -p android :app:connectedDebugAndroidTest
cargo xtask ios                                                       # the iOS Python checks and the Swift logic, on the host; local only
cargo xtask ios --build                                               # and the native library and a clean xtool build that fails on a warning; local only
python3 ios/test-logic.py                                             # local only; the Swift logic's tests on the host
python3 ios/build-native.py && (cd ios && xtool dev build && python3 app-intents.py --ipa)  # local only; needs the Darwin SDK
```

Tests needing a PipeWire daemon, a session bus, ffmpeg or the network skip where it is missing
(`CLAUDE.md` lists which, and which host their own).

## Keeping the rules true

The rules are worth reading only while they describe the code, so a change that makes one wrong
updates it **in the same commit**:

- A change to shipped behaviour or a design decision goes into the `.claude/rules/` file whose scope
  covers it, in the same register: what the thing is, the rule, and why (the failure it prevents,
  measured where it was measured).
- A new crate, subcommand or invariant goes into `CLAUDE.md`, moving its crate count; a config key
  into `ConfigKey::ALL`, with any decision behind it in `binary.md`. A new crate with rules of its
  own gets a `.claude/rules/<name>.md` with a `paths:` list and a row in `CLAUDE.md`'s table.
- `docs/ROADMAP.md` holds **open work only**, what is blocked in `docs/BLOCKED.md`, its format in `CLAUDE.md` (bullets such as
  `- [S · 0.2.0] Item`). Drop an item as it lands, add what the work uncovers, write what a landed
  item became into the rules. Versions, branches and releases are in `.claude/rules/release.md`.
- A new command worth running before a commit goes into `CLAUDE.md`'s commands, this file's checks
  and `.github/workflows/ci.yml` together.
- This file names the rules and says how to read them; it does not restate the design. Where it and
  `CLAUDE.md` or `.claude/rules/` disagree, the rules win and this file is fixed.
