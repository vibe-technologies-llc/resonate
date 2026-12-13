# Bugs

Defects: shipped behaviour that is wrong, lossy, unsafe or slower than it claims. Format and
ordering are in [ROADMAP.md](ROADMAP.md).

## Security
- [M · blocked: design] A device that joins a shared playlist after a hostile editor compacted it
  takes the forged member keys from the snapshot: the first key heard for a `MemberId` stands, so
  devices that already held the list keep the true keys, but a newcomer's first is the forger's, and
  a removal it later makes seals the other members' seats to them; closing it needs `Member` ops
  signed by the member's own key, a change of the op format
- [S · blocked: design] A host on the network may take several addresses and so pass the media server's
  per-neighbour share of its answers (`door.rs`); nothing on a LAN names a host better than its address

## Catalog
- [M · blocked: platform] On macOS and Windows a retag that grows a hard-linked track's head while it
  plays still shifts the bytes under the decoder: neither can tell who holds a file
  (`Shifting::readers_can_be_asked` is false), so the copy is written back over the same inode as
  before rather than refusing every such write; Linux and Android wait for the readers under a lease

## Search

## Sync

## Equaliser

## Formats
- [M · blocked: symphonia] A file embedding a huge picture still costs one materialisation:
  symphonia 0.6.1 reads it into its own buffer before `probe_cover_art` can weigh it; its
  `limit_visual_bytes` is honoured by no reader

## Language
- [M · 0.22.1] The French catalogs read in places as a word-for-word machine translation: the window's
  *bit-perfect* chip said *Un peu parfait*, a setting's note opens *Sur,* for *On,*, a sample rate is a
  *taux*, `settings_find.ftl`'s hints keep English word order (*Un DSD stream emballé comme DoP*);
  every `words/fr` area, Android's `values-fr` and iOS's `fr.lproj` want a read by someone fluent, with
  the audio terms French audio writing uses (*fréquence d'échantillonnage*, *bit-perfect* kept)

## Lyrics

## Window
- [S · 0.23.0] A Hebrew lyric line being swept, and a search match or palette entry whose text wraps,
  still break through gpui's wrapper, which takes a right-to-left run's glyphs as running left to right
  (the first letter alone, then the rest overflowing): they are `StyledText::with_highlights`, and
  `kit::paragraph` carries one run where they need a highlight per word or letter (`ui.md`'s
  *Right to left*)

## macOS
- [S · blocked: a Mac] The desktop capture reads the aggregate's first input stream, never checked
  to be the tap: `Heard::from` takes `streams(Direction::Input).next()`
  (`crates/resonate-listen/src/coreaudio_capture.rs:62-81`) of the aggregate over the default output
  and the tap (`crates/resonate-apple/src/process_tap.rs:137-170`), so an output with inputs of its
  own, a USB headset, may record its microphone when the listener chose the desktop and send it to a
  recogniser; settling it needs a Mac with such an output

## Windows

## Command line
