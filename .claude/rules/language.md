# Language

Every word a listener reads comes out of a catalog, never a literal where it is drawn. The catalogs
speak English, French and Hebrew (right to left). English supplies the message signatures and the
fallback.

## The Rust catalog

- **`resonate-words` is the runtime and reaches no workspace crate.** One process-wide language
  (`speak`/`spoken`); `negotiated` picks the first language the listener reads that is spoken here.
  Withdrawn codes are mapped (`WITHDRAWN_TAGS`), since glibc still says `iw_IL` for Hebrew; the
  `language` key takes only the current tag.
- On Unix the order is `LANGUAGE`'s list (ignored under `C`/`POSIX`), then `LC_ALL`, `LC_MESSAGES`,
  `LANG`. The lyrics sidecar reads the same list.
- **On Windows and macOS the languages come from `sys-locale`**: a Finder launch has no `LANG`, and a
  terminal's follows the region.
- **`resonate-words-build` writes the functions** from `words/<tag>/<area>.ftl` through each crate's
  `build.rs` (`write()`), included as `mod words`: one `pub(crate)` function per message of zero or one
  variable.
- **`plain` messages are kept once per language** and `&'static`; one missing from the spoken language
  is said in English and logged, one missing from English says its id.
- A message naming the sound system takes `$system`; one naming a speaker selects on `$speaker`.
- **Two or more variables make a struct with named fields** (`BroughtIn { .. }.said()`), never
  positional parameters, which compile with two values swapped.
- **The build refuses** parse errors, comments, attributes, duplicate ids, areas or messages that
  differ from English's, and unknown tags. An unused message is `dead_code`, so clippy refuses it.
- **A count is a Fluent selector**, never `if count == 1`. Hebrew has `one`, `two`, `other`.
- **Catalog numbers are formatted for the region.** A year or code asks not to be grouped
  (`NUMBER($year, useGrouping: "false")`); an id, port or version is passed as text. A measurement
  (dB, kHz) is passed preformatted and keeps its `.`; a size or other decimal quantity goes through
  `resonate_words::decimal`.
- **Right-to-left isolation is Fluent's.** A line joined by hand that opens on a year or a day isolates
  it itself (`format::opening_year`, `format::opening_figures`), since cosmic-text drops the figures.
- **One area per subject, beside the code that says it**, named in snake_case. Settings pane files use
  `settings_<file>.ftl`.
- A proper name (theme, service, font family) and markup are not words.

## The region: numbers and dates

The language says the words; the region says figures and dates.

- **`Conventions`** reads `LC_ALL`, `LC_NUMERIC`, `LANG` for numbers and `LC_ALL`, `LC_TIME`, `LANG`
  for dates (`sys-locale` on Windows and macOS). The phones take the first tag of `speak_languages`.
  A `C`/`POSIX`, empty or unset variable is passed over. Before `settle` it is en-US, so tests read the
  same anywhere. Formatters are per thread, since ICU4X's are not `Sync`.
- **Digits stay Latin and the calendar Gregorian**, matching `CivilDate` and the rest of the screen.
- **ICU4X formats** (`icu_decimal`, `icu_datetime`, compiled data): about 1.1 MB, cheaper than keeping
  our own table of CLDR.
- **Month and weekday names come only from `resonate-words`**, in the spoken language, ordered by the
  region.
- **Display only.** Nothing stored, synced, sent, written to a sheet or the settings file, or told over
  MCP takes a region.

## What is not translated

- An error's `Display` is English, for the log and the terminal's `{error}`; the window never shows
  one. The exception is `resonate-mobile`'s `Error`, which is the phone's sentence and comes from its
  catalog.
- Clap's own errors, `[default: …]` and `[possible values: …]` notes and `help` line; completions;
  log lines; test names.

## Choosing the language and the region

- **`language` in `config.toml`** (`system` or a tag) is read first in `run`; before the grammar is
  parsed, `config::spoken_before_the_grammar` reads that key alone for the help.
- **A change in the pane speaks at once** (`RootView::speak`): menus are rebuilt and windows redrawn.
  So **nothing keeps a worded string past its frame** (a `Field` placeholder is a function).
  A notice already told stays; the terminal keeps the language it started in.
- **`region`** (`system` or a tag with language and region, `de-DE` or `de_DE.UTF-8`) overrides the
  system's; a tag with no region or language is refused as `ConfigValue`. `RegionTag::OFFERED` is the
  pane's short list, named by endonym. The phones have no such setting.
- **A drawn count goes through `format::count`**, never `to_string`. Ids, ports, versions, years,
  track numbers and milliseconds are not counts.
- **Grammar, man pages, desktop entry and metainfo come from `resonate-cli`'s catalog.** The binary's
  `build.rs` writes man pages per language. The entry and metainfo are installed files, held to
  `presented.ftl` by `the_desktop_entry_and_the_metainfo_say_what_the_catalog_says_in_every_language`.
- **The phones choose their own**: `speak_languages(tags)` sets what Rust sends. Android calls it on
  open and on configuration change (`SpokenLanguages`); iOS on open only, as iOS restarts an app whose language changes.
  Their own words are platform resources: Android `strings.xml` (`values-iw` for Hebrew, `<plurals>`),
  iOS `.lproj` strings and stringsdict.

## Adding a language

- A `Language` variant (tag, endonym, which is never translated, `ALL`, `by_tag`).
- `words/<tag>/` per crate; a crate may have none (it speaks English), but a folder must be complete.
- Android `values-<tag>/`, iOS `<tag>.lproj` and `CFBundleLocalizations`.
- The `language` key's man page entry, the desktop entry's and metainfo's tagged keys.
- Packages install `<tag>/*.1` under `man/<tag>/man1`, and a translated `resonate-config.toml(5)` from
  `packaging/<tag>/` (`install-manuals.sh`).

**Hebrew style:**

- No gendered second person: action nouns for buttons and flag help, *יש ל…* for instructions.
- The Online category is *מקוון*; *ברשת* is kept for "on the network".
- A one-letter prefix is never glued to a placeable: a hyphen before a number or Latin name, a
  separate word before other names. No direction marks; the bundle isolates placeables.
- Names, formats, units, commands, flags and keys stay Latin.

**Direction**: the desktop mirrors the window except the transport and plots (`ui.md`'s *Right to
left*). Android keeps the scrubber and media keys left to right (`LeftToRight`), iOS its transport
rows (`leftToRight`).

## The checks

- **A prose literal fails its crate's test** (`resonate_words_build::prose_in` and `prose_of`). Every
  crate a listener hears from has a `said_through_the_catalog` test or one like it; a new one needs it.
- A literal that is a name goes in that test's `PROPER`; a wordless file in `NOT_WORDS`; a code
  identifier is written `stringify!(..)`. `resonate-ui`'s `STILL_TO_MOVE` is empty and stays so.
- The prose walk flags a capitalised word or a word beside a space; a lone lowercase word only where
  it reaches a listener whole (`said!`, `print`, table cells, drawn positions). A `PROPER` or
  `STILL_TO_MOVE` entry that holds no prose fails too.
- Not words, and left in code: an error's `Display`, codec and container names, stored keys, MCP's tool
  descriptions, text matched in another program's output.
- The walk passes over attributes, so `#[error]` sentences in `resonate-mobile` are checked by eye,
  and `no_help_the_grammar_gives_is_a_literal_in_an_attribute` covers the CLI grammar.
- The binary's `mod words` allows dead code unless every feature is on, so only the full-feature clippy
  refuses a dead word there.
- **Phones**: Android's `WordsTest` walks Kotlin; `require` and `error` are exempt, but an exception
  that reaches `report`, and `check`, speak. iOS's `test_strings.py` walks Swift and holds every key a
  view names to the strings files.
