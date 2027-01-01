# Error handling

Per crate: a `thiserror` `enum Error` and `pub type Result<T>` (provider crates use
`resonate_providers::{Error, Result}`). Variants carry typed domain values; a foreign failure is a
`#[source]` beside a typed op enum (`Daemon { op: PwOp, #[source] source: pipewire::Error }`).

## Rules

- **No stringly explanations** (`String`, `&str`, `Box<str>`, `Cow<str>`, `Box<dyn Error>`, `anyhow`):
  callers must `match`. String newtypes only *identify* (`NodeName`, `TagName`, `PathBuf`).
- **Untypeable text goes to `tracing`** where a foreign API offers only `Display`.
- **A field named `source` is the `#[source]`**; name other values for what they are.
- **`transparent` only where the layer adds no context; `#[from]` only where the lower error has every
  field the upper would add.** Else wrap by hand: `engine::Error::Decode { track, source }`.
- **No `#[non_exhaustive]`**: it forces `_ =>` arms.
- **Remove unconstructed variants** and caller-less getters; a variant lands with the code raising it.
- **`size_of::<Error>() <= 128`**: `result_large_err` is denied and every crate has a guard test. Box
  the *named* foreign error (`Box<rusqlite::Error>`), never `Box<dyn Error>`.

## Structural enforcement

- `codec::Error::Symphonia` has no `#[from]`; `from_symphonia` is the only way in, so typed variants
  cannot rot into a catch-all.
- `engine::Error` cannot grow `Codec(#[from] codec::Error)` beside `Decode` (duplicate `From`), so the
  `TrackId` must be supplied.
