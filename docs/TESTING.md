# Testing and build

Proof and plumbing: what no test, fuzz target, hardware or CI step yet covers, and dependencies and
packaging that need a decision. Format and ordering are in [ROADMAP.md](ROADMAP.md).

## The suites

- [S · 0.28.1] The scenes exported for Android's previews are stale in a year other than the one they
  were written in (`the_scenes_exported_for_the_android_previews_are_what_the_scenes_load_to`): the
  lab stamps its songs as added now while Wrapped is read at a fixed moment, so *above CD quality* is
  counted in `long-titles` and `hebrew-rtl` from 1 January 2027 and was not before

## Later: Lossy restoration

- [S] The restoration corpus test's 1 kHz cells cannot see a hole narrower than that, though
  AAC's scale-factor bands are 344 to 689 Hz wide (`crates/resonate-dsp/tests/corpus.rs`); its
  128-frame window resolves no less, so narrower cells need a longer one and thresholds set anew
