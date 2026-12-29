# Testing and build

Proof and plumbing: what no test, fuzz target, hardware or CI step yet covers, and dependencies and
packaging that need a decision. Format and ordering are in [ROADMAP.md](ROADMAP.md).

## Playback and output

- [S · 0.27.1] The restoration corpus test's 1 kHz cells cannot see a hole narrower than that, though
  AAC's scale-factor bands are 344 to 689 Hz wide (`crates/resonate-dsp/tests/corpus.rs`); its
  128-frame window resolves no less, so narrower cells need a longer one and thresholds set anew
