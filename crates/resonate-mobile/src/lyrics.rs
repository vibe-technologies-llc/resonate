use std::{sync::Arc, time::Duration};

use parking_lot::Mutex;
use resonate_core::SourceId;
use resonate_library::{LookupOp, LyricsAhead, LyricsAsked, Reference};
use resonate_lyrics::{Detail, LyricLine, Lyrics, Timing, Voice, read_document, read_lyrics};

use crate::{
    Error, MobilePlayer, Result, documents::location, enrichment::FETCHED_LYRICS,
    features::milliseconds, party_streamed::streamed_key_of, words,
};

const SHEETS_KEPT: usize = 16;
pub(crate) const LYRICS_AT_MOST: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LyricDetail {
    Unsynced,
    Lines,
    Words,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LyricWord {
    pub text: String,
    pub at_ms: u64,
    pub until_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LyricRow {
    pub text: String,
    pub at_ms: Option<u64>,
    pub heard_at_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub voice: u32,
    pub words: Vec<LyricWord>,
    pub blank: bool,
    pub written: u32,
    pub breathes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LyricSheet {
    pub track_id: u64,
    pub origin: String,
    pub detail: LyricDetail,
    pub two_voices: bool,
    pub end: u32,
    pub written_end: u32,
    pub lines: Vec<LyricRow>,
    pub timing: LyricTiming,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LyricTiming {
    pub ahead_ms: i32,
    pub moved: bool,
    pub said: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LyricNudge {
    Earlier,
    Later,
    AsWritten,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Enum)]
pub enum LyricReads {
    At { line: u32 },
    Spent { line: Option<u32> },
    Evenly,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct LyricWait {
    pub next: u32,
    pub through: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct LyricLetter {
    pub start_utf16: u32,
    pub end_utf16: u32,
    pub share: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct LyricWipe {
    pub line: u32,
    pub sung_utf16: u32,
    pub blend: Option<LyricLetter>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LyricFrame {
    pub line: Option<u32>,
    pub active: Vec<u32>,
    pub voice_one: Option<u32>,
    pub voice_two: Option<u32>,
    pub read_at: Option<u32>,
    pub reads: LyricReads,
    pub waiting: Option<LyricWait>,
    pub ended: bool,
    pub wipes: Vec<LyricWipe>,
}

#[derive(Clone)]
pub(crate) struct Held {
    pub(crate) lyrics: Arc<Lyrics>,
    pub(crate) ahead: LyricsAhead,
}

#[derive(Clone)]
pub(crate) enum Kept {
    Sheet(Held),
    Wordless,
}

#[derive(Default)]
pub(crate) struct KeptSheets(Mutex<Vec<(u64, Kept)>>);

impl KeptSheets {
    fn read(&self, id: u64) -> Option<Kept> {
        let mut held = self.0.lock();

        let at = held.iter().position(|(kept, _)| *kept == id)?;

        if at + 1 == held.len() {
            return held.last().map(|(_, kept)| kept.clone());
        }

        let read = held.remove(at);
        let kept = read.1.clone();

        held.push(read);

        Some(kept)
    }

    pub(crate) fn forget(&self, id: u64) {
        self.0.lock().retain(|(held, _)| *held != id);
    }

    fn moved(&self, id: u64, ahead: LyricsAhead) {
        if let Some((_, Kept::Sheet(held))) = self.0.lock().iter_mut().find(|(kept, _)| *kept == id)
        {
            held.ahead = ahead;
        }
    }

    fn keep(&self, id: u64, kept: Kept) {
        let mut held = self.0.lock();

        held.retain(|(held, _)| *held != id);

        if held.len() >= SHEETS_KEPT {
            held.remove(0);
        }

        held.push((id, kept));
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn keep_lyric_text(&self, id: u64, text: String) -> Result<()> {
        refuse_oversized_lyrics(text.len())?;

        let parsed = read_lyrics(SourceId::new("embedded")?, &text)?;

        if let Some(parsed) = parsed {
            let previous = self.cached_lyrics(id)?;

            if previous
                .as_ref()
                .is_none_or(|held| parsed.detail() > held.lyrics.detail())
            {
                self.catalog
                    .keep_lyrics(id, Some(&text), None, "embedded")?;
                self.remember_lyrics(id, Some(parsed))?;
            }
        }
        Ok(())
    }

    pub fn keep_sidecar_lyrics(&self, id: u64, bytes: Vec<u8>) -> Result<()> {
        refuse_oversized_lyrics(bytes.len())?;

        let track = self.catalog.track(id)?;
        let mut wanted = resonate_lyrics::Wanted::for_media(location(&track.uri)?);

        wanted.title = Some(track.title);
        wanted.artist = Some(track.artist);
        wanted.duration =
            (track.duration_ms > 0).then_some(Duration::from_millis(track.duration_ms));

        if let Some(lyrics) =
            resonate_lyrics::read_sidecar(SourceId::new("sidecar")?, &bytes, &wanted)?
        {
            let previous = self.cached_lyrics(id)?;

            if previous
                .as_ref()
                .is_none_or(|held| lyrics.detail() >= held.lyrics.detail())
            {
                self.catalog.keep_lyrics(
                    id,
                    Some(&resonate_core::text::decoded(&bytes).0),
                    None,
                    "sidecar",
                )?;
                self.remember_lyrics(id, Some(lyrics))?;
            }
        }
        Ok(())
    }

    pub fn lyrics(&self, id: u64, refresh: bool) -> Result<LyricSheet> {
        if let Some(streamed) = streamed_key_of(id) {
            return self.streamed_lyrics(streamed, refresh);
        }

        let track = self.catalog.track(id)?;
        let cached = self.cached_lyrics(id)?;

        if self.services.online.client().is_reaching()
            && (refresh || self.catalog.lyric_text(id)?.is_none())
        {
            let answer = self
                .services
                .online
                .lyrics(&LyricsAsked {
                    title: track.title,
                    artist: track.artist,
                    album: (!track.album.is_empty()).then_some(track.album),
                    length: (track.duration_ms > 0)
                        .then_some(Duration::from_millis(track.duration_ms)),
                })
                .map_err(|source| Error::reference(LookupOp::Lyrics, source));
            match answer {
                Ok(Some(answer)) => {
                    let parsed =
                        parse_lyrics(&answer.text, answer.lyricsfile.as_deref(), FETCHED_LYRICS)?;

                    if let Some(parsed) = parsed
                        && cached
                            .as_ref()
                            .is_none_or(|held| parsed.detail() >= held.lyrics.detail())
                    {
                        self.catalog.keep_lyrics(
                            id,
                            Some(&answer.text),
                            answer.lyricsfile.as_deref(),
                            FETCHED_LYRICS,
                        )?;
                        self.remember_lyrics(id, Some(parsed))?;
                    }
                }

                Ok(None) if cached.is_none() => {
                    self.catalog.keep_lyrics(id, None, None, FETCHED_LYRICS)?
                }

                Ok(None) => {}
                Err(error) if cached.is_none() => return Err(error),
                Err(error) => tracing::debug!(%error, "cached lyrics cover a refused lookup"),
            }
        }

        let held = self.cached_lyrics(id)?;

        Ok(sheet_of(id, held.as_ref()))
    }

    pub fn nudge_lyrics(&self, id: u64, nudge: LyricNudge) -> Result<LyricSheet> {
        if let Some(streamed) = streamed_key_of(id) {
            return Ok(self.streamed_lyrics_nudged(streamed, nudge));
        }

        let ahead = self.catalog.nudge_lyrics(id, |ahead| match nudge {
            LyricNudge::Earlier => ahead.earlier(),
            LyricNudge::Later => ahead.later(),
            LyricNudge::AsWritten => LyricsAhead::ZERO,
        })?;

        self.services.lyrics.moved(id, ahead);

        let held = self.cached_lyrics(id)?;

        Ok(sheet_of(id, held.as_ref()))
    }

    pub fn lyric_frame(&self, id: u64, position_ms: u64) -> LyricFrame {
        if let Some(streamed) = streamed_key_of(id) {
            return self
                .streamed_lyric_frame(streamed, position_ms)
                .unwrap_or_else(unlit);
        }

        let held = match self.services.lyrics.read(id) {
            Some(Kept::Sheet(held)) => Some(held),
            Some(Kept::Wordless) => None,
            None => self.lyrics_from_the_catalog(id).unwrap_or_else(|error| {
                tracing::debug!(%error, "kept lyrics could not be read again");
                None
            }),
        };

        held.map_or_else(unlit, |held| {
            frame_of(&held, Duration::from_millis(position_ms))
        })
    }

    pub fn kept_lyric_frame(&self, id: u64, position_ms: u64) -> Option<LyricFrame> {
        if let Some(streamed) = streamed_key_of(id) {
            return self.streamed_lyric_frame(streamed, position_ms);
        }

        kept_frame(&self.services.lyrics, id, position_ms)
    }
}

fn kept_frame(sheets: &KeptSheets, id: u64, position_ms: u64) -> Option<LyricFrame> {
    Some(match sheets.read(id)? {
        Kept::Sheet(held) => frame_of(&held, Duration::from_millis(position_ms)),
        Kept::Wordless => unlit(),
    })
}

impl MobilePlayer {
    fn cached_lyrics(&self, id: u64) -> Result<Option<Held>> {
        if let Some(Kept::Sheet(held)) = self.services.lyrics.read(id) {
            return Ok(Some(held));
        }
        self.lyrics_from_the_catalog(id)
    }

    fn lyrics_from_the_catalog(&self, id: u64) -> Result<Option<Held>> {
        let lyrics = match self.catalog.lyric_text(id)? {
            Some((Some(text), document, origin)) => {
                parse_lyrics(&text, document.as_deref(), &origin)?
            }

            _ => None,
        };

        self.remember_lyrics(id, lyrics)
    }

    fn remember_lyrics(&self, id: u64, lyrics: Option<Lyrics>) -> Result<Option<Held>> {
        let held = match lyrics {
            Some(lyrics) => Some(Held {
                lyrics: Arc::new(lyrics),
                ahead: self.catalog.lyrics_ahead(id)?,
            }),
            None => None,
        };
        let kept = held.clone().map_or(Kept::Wordless, Kept::Sheet);

        self.services.lyrics.keep(id, kept);

        Ok(held)
    }
}

fn refuse_oversized_lyrics(bytes: usize) -> Result<()> {
    if bytes > LYRICS_AT_MOST {
        return Err(Error::LyricsTooLarge {
            bytes: bytes as u64,
        });
    }
    Ok(())
}

pub(crate) fn parse_lyrics(
    text: &str,
    document: Option<&str>,
    origin: &str,
) -> Result<Option<Lyrics>> {
    let source = if origin == FETCHED_LYRICS {
        resonate_online::lyric_source_of(document)
    } else {
        SourceId::new(origin)?
    };

    if let Some(document) = document
        && let Ok(read) = read_document(source.clone(), document)
        && read.lyrics.is_some()
    {
        return Ok(read.lyrics);
    }
    Ok(read_lyrics(source, text)?)
}

fn row(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

const MILLIS_PER_SECOND: f64 = 1_000.0;

fn timing_of(ahead: LyricsAhead) -> LyricTiming {
    let seconds = f64::from(ahead.millis()) / MILLIS_PER_SECOND;
    let sign = match ahead.millis() {
        0 => "",
        sooner if sooner > 0 => "\u{2212}",
        _ => "+",
    };

    LyricTiming {
        ahead_ms: ahead.millis(),
        moved: !ahead.is_zero(),
        said: words::lyrics::SecondsAhead {
            seconds: format!("{:.1}", seconds.abs()),
            sign,
        }
        .said(),
    }
}

pub(crate) fn sheet_of(id: u64, held: Option<&Held>) -> LyricSheet {
    let Some(Held { lyrics, ahead }) = held else {
        return LyricSheet {
            track_id: id,
            origin: String::new(),
            detail: LyricDetail::Unsynced,
            two_voices: false,
            end: 0,
            written_end: 0,
            lines: Vec::new(),
            timing: timing_of(LyricsAhead::ZERO),
        };
    };
    let ahead = *ahead;
    let mut written = 0;

    let lines: Vec<LyricRow> = lyrics
        .lines()
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let ordinal = written;

            if !line.is_blank() {
                written += 1;
            }

            row_of(line, ordinal, lyrics.breathes_before(index), ahead)
        })
        .collect();

    LyricSheet {
        track_id: id,
        origin: lyrics.source().to_string(),
        detail: match lyrics.detail() {
            Detail::Unsynced => LyricDetail::Unsynced,
            Detail::Lines => LyricDetail::Lines,
            Detail::Words => LyricDetail::Words,
        },
        two_voices: lyrics.lines().iter().any(|line| line.voice == Voice::Two),
        end: row(lines.len()),
        written_end: written,
        lines,
        timing: timing_of(ahead),
    }
}

fn row_of(line: &LyricLine, written: u32, breathes: bool, ahead: LyricsAhead) -> LyricRow {
    LyricRow {
        text: line.text.clone(),
        at_ms: line.at.map(milliseconds),
        heard_at_ms: line.at.map(|at| milliseconds(ahead.back(at))),
        until_ms: line.until.map(milliseconds),
        voice: row(line.voice.index()),
        words: line
            .words
            .iter()
            .map(|word| LyricWord {
                text: word.text.clone(),
                at_ms: milliseconds(word.at),
                until_ms: word.until.map(milliseconds),
            })
            .collect(),
        blank: line.is_blank(),
        written,
        breathes,
    }
}

pub(crate) fn unlit() -> LyricFrame {
    LyricFrame {
        line: None,
        active: Vec::new(),
        voice_one: None,
        voice_two: None,
        read_at: None,
        reads: LyricReads::Evenly,
        waiting: None,
        ended: false,
        wipes: Vec::new(),
    }
}

pub(crate) fn frame_of(held: &Held, heard: Duration) -> LyricFrame {
    let lyrics = &held.lyrics;
    let position = held.ahead.read(heard);

    let line = lyrics.line_at(position);
    let lit = lyrics.voices_in_play(position);
    let waiting = lyrics.waiting_at(position);
    let ended = lyrics.has_ended(position).then_some(lyrics.lines().len());

    let read_at = waiting.map(|waiting| waiting.next).or(ended).or(line);
    let reads = if lyrics.timing() == Timing::Unsynced {
        LyricReads::Evenly
    } else {
        lit.into_iter()
            .flatten()
            .max()
            .or(ended)
            .or_else(|| waiting.is_none().then_some(read_at).flatten())
            .map_or(
                LyricReads::Spent {
                    line: read_at.map(row),
                },
                |line| LyricReads::At { line: row(line) },
            )
    };
    let wipes = lit
        .into_iter()
        .flatten()
        .filter_map(|index| wipe_of(&lyrics.lines()[index], index, position))
        .collect();

    LyricFrame {
        line: line.map(row),
        active: lit.into_iter().flatten().map(row).collect(),
        voice_one: lit[Voice::One.index()].map(row),
        voice_two: lit[Voice::Two.index()].map(row),
        read_at: read_at.map(row),
        reads,
        waiting: waiting.map(|waiting| LyricWait {
            next: row(waiting.next),
            through: waiting.through,
        }),
        ended: ended.is_some(),
        wipes,
    }
}

fn wipe_of(line: &LyricLine, index: usize, position: Duration) -> Option<LyricWipe> {
    let wiped = line.sweep_at(position)?.wiped(&line.text);

    Some(LyricWipe {
        line: row(index),
        sung_utf16: utf16_within(&line.text, wiped.sung_to),
        blend: wiped.blending.map(|blending| LyricLetter {
            start_utf16: utf16_within(&line.text, blending.letter.start),
            end_utf16: utf16_within(&line.text, blending.letter.end),
            share: blending.share,
        }),
    })
}

fn utf16_within(text: &str, bytes: usize) -> u32 {
    if text.is_ascii() {
        return u32::try_from(bytes.min(text.len())).unwrap_or(u32::MAX);
    }

    let units: usize = text
        .char_indices()
        .take_while(|&(at, _)| at < bytes)
        .map(|(_, letter)| letter.len_utf16())
        .sum();

    u32::try_from(units).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::{env, path::Path};

    use super::*;
    use crate::{PlaybackPreferences, Track, catalog::Catalog, features::Services};

    fn player() -> MobilePlayer {
        MobilePlayer {
            playing: crate::zoning::Playing::closed(),
            catalog: Arc::new(Catalog::open(Path::new(":memory:")).expect("a catalog")),
            sources: Arc::new(resonate_codec::Sources::local()),
            preferences: Mutex::new(PlaybackPreferences::default()),
            services: Services::default(),
            playlist_undo: Mutex::new(Vec::new()),
            downloads: crate::downloads::Downloads::default(),
            syncing: crate::sync::Syncing::under(env::temp_dir()),
            enriching: crate::enrichment::Enriching::default(),
            room: crate::room::Room::under(std::env::temp_dir()),
            tagging: crate::tagging::Tagging::under(std::env::temp_dir()),
            history_spool: crate::history::Spool::under(std::env::temp_dir()),
            served: Arc::new(crate::served::Served::default()),
            together: crate::together::Together::default(),
            rendering: crate::rendering::Rendering::default(),
            offered: crate::offering::Offered::untold(),
            releases: resonate_online::KeptRelease::in_folder(&std::env::temp_dir()),
        }
    }

    fn song(player: &MobilePlayer, name: &str) -> u64 {
        player
            .catalog
            .upsert(Track {
                uri: format!("content://test/{name}.flac"),
                title: name.into(),
                ..Track::default()
            })
            .expect("a song")
            .id
    }

    #[test]
    fn a_kept_frame_answers_only_from_a_sheet_already_held() {
        let sheets = KeptSheets::default();
        let lyrics = read_lyrics(
            SourceId::new("embedded").expect("a source name"),
            "[00:01.00]la\n[00:03.00]da\n",
        )
        .expect("readable lyrics")
        .expect("a sheet");

        assert_eq!(kept_frame(&sheets, 7, 1_500), None);

        sheets.keep(
            7,
            Kept::Sheet(Held {
                lyrics: Arc::new(lyrics),
                ahead: LyricsAhead::ZERO,
            }),
        );
        sheets.keep(8, Kept::Wordless);

        let held = kept_frame(&sheets, 7, 1_500).expect("a held sheet's frame");

        assert_eq!(held.read_at, Some(0));
        assert_eq!(kept_frame(&sheets, 8, 1_500), Some(unlit()));
    }

    #[test]
    fn lyrics_past_a_mebibyte_are_refused_whichever_way_they_arrive() {
        let player = player();
        let id = song(&player, "long");
        let sheet = "[00:01.00]la\n".repeat(LYRICS_AT_MOST / 13 + 1);

        let embedded = player.keep_lyric_text(id, sheet.clone());
        let sidecar = player.keep_sidecar_lyrics(id, sheet.into_bytes());

        assert!(matches!(embedded, Err(Error::LyricsTooLarge { .. })));
        assert!(matches!(sidecar, Err(Error::LyricsTooLarge { .. })));
        assert!(player.cached_lyrics(id).expect("a read").is_none());
    }

    #[test]
    fn a_failed_reread_is_asked_again_by_the_next_frame() {
        let player = player();
        let id = song(&player, "unread");
        let unreadable = "[00:01.00]la\n".repeat(60_000);

        player
            .catalog
            .keep_lyrics(id, Some(&unreadable), None, "embedded")
            .expect("a stored text");

        let refused = player.lyric_frame(id, 1_500);

        player
            .catalog
            .keep_lyrics(id, Some("[00:01.00]la"), None, "embedded")
            .expect("a stored text");

        let again = player.lyric_frame(id, 1_500);

        assert_eq!(refused, unlit());
        assert_eq!(again.read_at, Some(0));
    }

    #[test]
    fn lyrics_of_exactly_a_mebibyte_are_not_refused() {
        assert!(refuse_oversized_lyrics(LYRICS_AT_MOST).is_ok());
        assert!(refuse_oversized_lyrics(LYRICS_AT_MOST + 1).is_err());
    }

    fn sung(player: &MobilePlayer, sheet: &str) -> u64 {
        let id = song(player, "sung");

        player
            .keep_lyric_text(id, sheet.into())
            .expect("a readable sheet");

        id
    }

    fn sheet(lines: &[&str]) -> Lyrics {
        Lyrics::synced(
            SourceId::new("held").expect("a lowercase name"),
            lines
                .iter()
                .enumerate()
                .map(|(at, text)| LyricLine::sung(Duration::from_secs(at as u64), *text))
                .collect(),
        )
        .expect("every line is timed")
    }

    fn near(share: f32, expected: f32) -> bool {
        (share - expected).abs() < 1e-4
    }

    #[test]
    fn a_word_being_sung_is_wiped_to_the_letter_it_has_reached() {
        let player = player();
        let id = sung(
            &player,
            "[00:01.00]<00:01.00>Hello <00:02.00>world<00:03.00>\n[00:20.00]Next",
        );

        let sheet = player.lyrics(id, false).expect("the kept sheet");
        let frame = player.lyric_frame(id, 1_500);

        assert_eq!(sheet.detail, LyricDetail::Words);
        assert_eq!(sheet.end, 2);
        assert_eq!(frame.reads, LyricReads::At { line: 0 });
        assert_eq!(frame.read_at, Some(0));
        assert_eq!(frame.voice_one, Some(0));
        assert_eq!(frame.active, vec![0]);
        assert_eq!(
            frame.wipes,
            vec![LyricWipe {
                line: 0,
                sung_utf16: 2,
                blend: Some(LyricLetter {
                    start_utf16: 2,
                    end_utf16: 3,
                    share: 0.5
                }),
            }]
        );
    }

    #[test]
    fn two_singers_are_each_lit_and_the_later_line_is_read() {
        let player = player();
        let id = sung(
            &player,
            "[00:01.00][v1: First singer line]\n[00:02.00][v2: Second singer]\n[00:30.00]Together",
        );

        let sheet = player.lyrics(id, false).expect("the kept sheet");
        let frame = player.lyric_frame(id, 2_500);

        assert!(sheet.two_voices);
        assert_eq!(sheet.lines[1].voice, 1);
        assert_eq!(sheet.detail, LyricDetail::Lines);
        assert_eq!(frame.voice_one, Some(0));
        assert_eq!(frame.voice_two, Some(1));
        assert_eq!(frame.active, vec![0, 1]);
        assert_eq!(frame.reads, LyricReads::At { line: 1 });
        assert_eq!(frame.read_at, Some(1));
        assert!(frame.wipes.is_empty(), "a line-timed sheet wipes nothing");
    }

    #[test]
    fn an_untimed_line_among_timed_ones_is_a_row_with_no_moment_and_is_never_lit() {
        let player = player();
        let id = sung(
            &player,
            "[00:01.00]one\n(chorus)\n[00:02.00]two\n[00:30.00]three",
        );

        let sheet = player.lyrics(id, false).expect("the kept sheet");
        let frame = player.lyric_frame(id, 1_500);
        let later = player.lyric_frame(id, 2_500);

        assert_eq!(
            sheet
                .lines
                .iter()
                .map(|line| line.at_ms)
                .collect::<Vec<_>>(),
            vec![Some(1_000), None, Some(2_000), Some(30_000)]
        );
        assert_eq!(sheet.lines[1].text, "(chorus)");
        assert_eq!(frame.line, Some(0));
        assert_eq!(frame.active, vec![0]);
        assert_eq!(later.line, Some(2));
        assert_eq!(later.active, vec![2]);
    }

    #[test]
    fn a_pause_counts_down_to_the_next_written_line_and_the_light_is_spent() {
        let player = player();
        let id = sung(&player, "[00:01.00]one\n[00:05.00]\n[00:30.00]two");

        let sheet = player.lyrics(id, false).expect("the kept sheet");
        let frame = player.lyric_frame(id, 10_000);
        let waiting = frame.waiting.expect("a pause between verses");

        assert_eq!(
            sheet
                .lines
                .iter()
                .map(|line| (line.blank, line.written))
                .collect::<Vec<_>>(),
            vec![(false, 0), (true, 1), (false, 1)]
        );
        assert_eq!((sheet.end, sheet.written_end), (3, 2));
        assert!(sheet.lines[0].breathes && sheet.lines[2].breathes);
        assert_eq!(waiting.next, 2);
        assert!(
            waiting.through > 0.0 && waiting.through < 1.0,
            "the pause was {} of the way through",
            waiting.through
        );
        assert_eq!(frame.reads, LyricReads::Spent { line: Some(2) });
        assert_eq!(frame.read_at, Some(2));
        assert_eq!(frame.line, Some(1));
        assert!(frame.active.is_empty() && !frame.ended);
    }

    #[test]
    fn past_the_last_line_the_end_of_the_sheet_is_read() {
        let player = player();
        let id = sung(&player, "[00:01.00]one\n[00:05.00]two");

        let sheet = player.lyrics(id, false).expect("the kept sheet");
        let frame = player.lyric_frame(id, 100_000);

        assert!(frame.ended);
        assert_eq!(frame.read_at, Some(sheet.end));
        assert_eq!(frame.reads, LyricReads::At { line: sheet.end });
        assert_eq!(frame.waiting, None);
    }

    #[test]
    fn a_wipe_counts_in_utf16_across_letters_of_three_bytes() {
        let player = player();
        let id = sung(
            &player,
            "[00:01.00]<00:01.00>你好<00:02.00>世界<00:03.00>\n[00:20.00]下一行",
        );

        let frame = player.lyric_frame(id, 2_750);
        let wipe = frame.wipes.first().expect("a line being sung");
        let blend = wipe.blend.expect("a letter half sung");

        assert_eq!(wipe.sung_utf16, 3);
        assert_eq!((blend.start_utf16, blend.end_utf16), (3, 4));
        assert!(near(blend.share, 0.5));
    }

    #[test]
    fn a_wipe_counts_both_halves_of_a_surrogate_pair() {
        let player = player();
        let id = sung(
            &player,
            "[00:01.00]<00:01.00>I 😀 <00:02.00>you<00:03.00>\n[00:20.00]Next",
        );

        let on_the_face = player.lyric_frame(id, 1_750);
        let after_it = player.lyric_frame(id, 2_500);
        let face = on_the_face.wipes[0].blend.expect("the face half sung");
        let letter = after_it.wipes[0].blend.expect("a letter half sung");

        assert_eq!(on_the_face.wipes[0].sung_utf16, 2);
        assert_eq!((face.start_utf16, face.end_utf16), (2, 4));
        assert!(near(face.share, 0.25));
        assert_eq!(after_it.wipes[0].sung_utf16, 6);
        assert_eq!((letter.start_utf16, letter.end_utf16), (6, 7));
    }

    #[test]
    fn a_sheet_read_lately_outlasts_the_sheets_remembered_after_it() {
        let player = player();

        for id in 1..=16 {
            player
                .remember_lyrics(id, Some(sheet(&["a line"])))
                .expect("a sheet remembered");
        }

        let read = player.lyric_frame(1, 500);

        player
            .remember_lyrics(17, Some(sheet(&["another line"])))
            .expect("a sheet remembered");

        assert_eq!(read.active, vec![0]);
        assert!(matches!(
            player.services.lyrics.read(1),
            Some(Kept::Sheet(_))
        ));
        assert!(player.services.lyrics.read(2).is_none());
        assert!(matches!(
            player.services.lyrics.read(17),
            Some(Kept::Sheet(_))
        ));
    }

    #[test]
    fn a_frame_for_a_sheet_no_longer_remembered_reads_it_from_the_catalog() {
        let player = player();
        let id = sung(&player, "[00:01.00]one\n[00:30.00]two");

        for other in 1_000..1_016 {
            player
                .remember_lyrics(other, Some(sheet(&["a line"])))
                .expect("a sheet remembered");
        }

        let forgotten = player.services.lyrics.read(id).is_none();
        let frame = player.lyric_frame(id, 1_500);

        assert!(forgotten);
        assert_eq!(frame.active, vec![0]);
        assert_eq!(frame.reads, LyricReads::At { line: 0 });
    }

    #[test]
    fn a_song_without_words_answers_an_unlit_frame_and_is_remembered_so() {
        let player = player();
        let id = song(&player, "instrumental");

        let frame = player.lyric_frame(id, 1_000);
        let sheet = player.lyrics(id, false).expect("an empty sheet");

        assert_eq!(frame, unlit());
        assert!(matches!(
            player.services.lyrics.read(id),
            Some(Kept::Wordless)
        ));
        assert!(sheet.lines.is_empty());
        assert_eq!((sheet.end, sheet.written_end), (0, 0));
    }

    #[test]
    fn a_sheet_moved_earlier_lights_its_lines_sooner_and_seeks_to_where_they_are_heard() {
        let player = player();
        let id = sung(&player, "[00:01.00]one\n[00:05.00]two\n[00:30.00]three");

        let before = player.lyric_frame(id, 4_200);

        for _ in 0..10 {
            player
                .nudge_lyrics(id, LyricNudge::Earlier)
                .expect("a nudge kept");
        }

        let sheet = player.lyrics(id, false).expect("the kept sheet");
        let moved = player.lyric_frame(id, 4_200);
        let kept = player.kept_lyric_frame(id, 4_200).expect("a held sheet");

        assert_eq!(before.read_at, Some(0));
        assert_eq!(moved.read_at, Some(1));
        assert_eq!(kept, moved);
        assert_eq!(sheet.lines[1].at_ms, Some(5_000));
        assert_eq!(sheet.lines[1].heard_at_ms, Some(4_000));
        assert_eq!(sheet.lines[0].heard_at_ms, Some(0));
        assert_eq!(
            sheet.timing,
            LyricTiming {
                ahead_ms: 1_000,
                moved: true,
                said: "\u{2212}1.0 s".into(),
            }
        );
    }

    #[test]
    fn a_sheet_moved_later_is_kept_for_its_song_and_put_back_as_written() {
        let player = player();
        let id = sung(&player, "[00:01.00]one\n[00:05.00]two\n[00:30.00]three");
        let other = song(&player, "other");

        player
            .keep_lyric_text(
                other,
                "[00:01.00]one\n[00:05.00]two\n[00:30.00]three".into(),
            )
            .expect("a readable sheet");

        let later = player
            .nudge_lyrics(id, LyricNudge::Later)
            .expect("a nudge kept");

        player.services.lyrics.forget(id);

        let read_again = player.lyric_frame(id, 5_050);
        let elsewhere = player.lyric_frame(other, 5_050);
        let put_back = player
            .nudge_lyrics(id, LyricNudge::AsWritten)
            .expect("a nudge kept");

        assert_eq!(later.timing.ahead_ms, -100);
        assert_eq!(later.timing.said, "+0.1 s");
        assert_eq!(later.lines[1].heard_at_ms, Some(5_100));
        assert_eq!(read_again.read_at, Some(0));
        assert_eq!(elsewhere.read_at, Some(1));
        assert_eq!(put_back.timing, timing_of(LyricsAhead::ZERO));
        assert_eq!(put_back.timing.said, "0.0 s");
        assert_eq!(
            player.catalog.lyrics_ahead(id).expect("a read"),
            LyricsAhead::ZERO
        );
        assert_eq!(player.lyric_frame(id, 5_050).read_at, Some(1));
    }

    #[test]
    fn a_sheet_is_moved_no_further_than_the_desktop_moves_one() {
        let player = player();
        let id = sung(&player, "[00:01.00]one\n[00:05.00]two");

        let furthest = (0..400).fold(None, |_, _| {
            Some(
                player
                    .nudge_lyrics(id, LyricNudge::Earlier)
                    .expect("a nudge kept"),
            )
        });

        assert_eq!(
            furthest.expect("nudged").timing.ahead_ms,
            LyricsAhead::MOST_MS
        );
    }

    #[test]
    fn words_kept_after_a_song_was_remembered_wordless_are_read() {
        let player = player();
        let id = song(&player, "late");

        let before = player.lyric_frame(id, 1_500);

        player
            .keep_lyric_text(id, "[00:01.00]one\n[00:30.00]two".into())
            .expect("a readable sheet");

        let after = player.lyric_frame(id, 1_500);

        assert_eq!(before, unlit());
        assert_eq!(after.active, vec![0]);
    }
}
