# Rust style

Strict: a violation is a defect.

## Formatting

- **`rust-formatter`, never `cargo fmt`/`rustfmt`** (`--check` is read-only, exits 1 with a diff). It
  runs nightly rustfmt (`rust-formatter.toml`), since stable lacks `StdExternalCrate` grouping and import
  merging; `rust-toolchain.toml` keeps cargo on stable.
- Imports: `std`, external, `crate`; one `use` per root crate. The formatter reorders, so re-read a
  `use` line before string-matching.

## Comments

**Never write a comment**, whatever the invariant or footgun. Name the value
(`const SIXTEEN_BIT_FLOOR_DB`), type the constraint (newtype, variant, `NonZero`), extract a function,
or put design facts in `CLAUDE.md`, `.claude/rules/` or `docs/`.

- `no_source_in_the_workspace_carries_a_comment` (`crates/resonate-words-build/tests/comments.rs`)
  refuses one in any language or config file in the tree; Markdown, `.js`, `.iss` and `.desktop` are not
  walked.
- Allowed only: a shebang on the first line of `.py` and `.sh`, and `// swift-tools-version:` on the
  first line of a `.swift` file.

## Collections and sync

- **`ahash` only without DoS risk**: `AHashMap`/`AHashSet` for keys we produced; the standard hasher for
  untrusted keys and where an API demands `RandomState`.
- **`BTreeMap`/`BTreeSet`** where order matters (a stable device list).
- **`parking_lot::{Mutex, RwLock}`, never `std::sync`'s**; `std::sync::{Arc, atomic}` as usual.

## A lint that fires only on some machines

**A lint whose firing depends on installed toolchain components is allowed, never expected.**
`missing_const_for_thread_local` fires on Android only where `rust-src` is installed, so an `expect`
is unfulfilled on CI; `regional.rs` uses `cfg_attr(target_os = "android", allow(...))`.

## Text read from a file

**A listener's file text goes through `resonate_core::text`, never assumed UTF-8.**

- `text::decoded` reads a UTF-16 mark, else UTF-8, else `chardetng`'s guess, and returns the
  `TextEncoding` so a writer can restore it.
- `text::restored` answers the whole file, original bytes untouched where the text still reads from
  them, and `None` where writing would lose or change a letter. `text::encoded` is for a fragment.
- Self-defining formats (XSPF, Lyricsfile, ID3 frame encoding byte) are read as defined.
- It lives in core because codec, library, lyrics and equaliser all read text and none sees the others.

## A name made from a listener's name

**A staging, journal, copy or candidate name built around a file's name goes through
`resonate_core::naming::named_within`**, which cuts on a letter to stay within `NAME_BYTES_AT_MOST`.

- A reader (`journal::kept_by`, `writing::staged_by`) takes a prefix of the track's stem as naming it
  only where the name sits at the limit; a cut whole copy matching several files stays put
  (`Mended::Unplaced`).

## A file another run may sweep

**A staging file, journal or whole copy another run may take away is held under
`resonate_core::writer::Held` for its whole life, and a sweeper asks `writer::writer_of`.**

- A held `flock` proves a living writer in any pid namespace; a `/proc` pid cannot (Flatpak sandboxes
  pids). On Windows an open handle is the hold, since a byte-range lock would refuse the writer's own
  reopenings.
- An unheld file is swept after `UNHELD_AND_UNTOUCHED_FOR`, sooner if its stamped pid is gone; on a
  filesystem that refuses locks the stamp alone decides.
- `Held::made` creates a fresh name. `Held::taken_over` truncates a fixed one, so it refuses while a
  writer holds it and where the filesystem cannot lock. `Held::resumed` keeps the bytes and tolerates
  that.
- The stamped pid in a name only keeps names apart and serves the lockless fallback. Tag writes, journals,
  the vault, organise, exports, drop-ins, the analysis cache and re-compression all stage this way; a new
  staged file does too.

## Rules name code that exists

- `every_function_a_rule_names_is_written_somewhere_in_the_source`
  (`crates/resonate-words-build/tests/rules.rs`) fails on a backticked code-shaped name no source
  holds. Another program's or a crate feature's name goes in that test's two lists, and a listed name
  no rule uses fails too.
- `crates/resonate-mobile/src/catalog_steps_tests.rs` holds that the step numbers rules give for the
  phones' `MIGRATIONS` are right, and that every migration name is backticked in some rule.
