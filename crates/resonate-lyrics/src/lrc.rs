use std::{iter, time::Duration};

use resonate_core::{
    SourceId, folded_letters,
    lrc::{
        Bracket, Identified, VoiceMarker, brackets, heads_a_timed_line, moment, span, unescaped,
        voice_marked,
    },
};

use crate::{
    Credits, Error, LyricLine, LyricOp, Lyrics, Result, SungWord, Voice, Wanted,
    lyricsfile::MOST_WORDS, model::MOST_LINES,
};

pub(crate) const LARGEST_SHEET: usize = 512 * 1024;
const LARGEST_SET: usize = 1024 * 1024;
const LONGEST_WORD_STAMP: usize = 32;
const LENGTH_MAY_DIFFER_BY: Duration = Duration::from_secs(30);

pub(crate) struct Sheet {
    pub(crate) declared: Declared,
    pub(crate) lyrics: Option<Lyrics>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Declared {
    title: Option<String>,
    artist: Option<String>,
    length: Option<Duration>,
}

impl Declared {
    pub(crate) const fn about(
        title: Option<String>,
        artist: Option<String>,
        length: Option<Duration>,
    ) -> Self {
        Self {
            title,
            artist,
            length,
        }
    }

    pub(crate) fn names_another_track(&self, wanted: &Wanted) -> bool {
        disagree(self.title.as_deref(), wanted.title.as_deref())
            || disagree(self.artist.as_deref(), wanted.artist.as_deref())
            || runs_for_another_length(self.length, wanted.duration)
    }

    pub(crate) fn lasts_another_length_than(&self, wanted: Option<Duration>) -> bool {
        runs_for_another_length(self.length, wanted)
    }
}

fn disagree(declared: Option<&str>, wanted: Option<&str>) -> bool {
    let (Some(declared), Some(wanted)) = (declared, wanted) else {
        return false;
    };

    let (declared_text, wanted_text) = (declared, wanted);
    let (declared, wanted) = (folded(declared), folded(wanted));

    if declared.is_empty() || wanted.is_empty() || transliterated(&declared, &wanted) {
        return false;
    }

    if declared == wanted {
        return false;
    }

    if declared.chars().chain(wanted.chars()).any(is_unspaced) {
        return !declared.contains(&wanted) && !wanted.contains(&declared);
    }

    !one_names_a_run_of_the_others_words(&words(declared_text), &words(wanted_text))
}

fn words(text: &str) -> Vec<String> {
    folded_letters(text)
        .replace(['\'', '\u{2019}'], "")
        .split(|glyph: char| !glyph.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn one_names_a_run_of_the_others_words(one: &[String], other: &[String]) -> bool {
    let (shorter, longer) = if one.len() <= other.len() {
        (one, other)
    } else {
        (other, one)
    };

    shorter.is_empty() || longer.windows(shorter.len()).any(|run| run == shorter)
}

const fn is_unspaced(glyph: char) -> bool {
    matches!(
        glyph as u32,
        0x0E00..=0x0E7F | 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
    )
}

fn transliterated(one: &str, other: &str) -> bool {
    one.is_ascii() != other.is_ascii()
}

fn runs_for_another_length(declared: Option<Duration>, wanted: Option<Duration>) -> bool {
    let (Some(declared), Some(wanted)) = (declared, wanted) else {
        return false;
    };

    declared.abs_diff(wanted) > LENGTH_MAY_DIFFER_BY
}

pub(crate) fn folded(text: &str) -> String {
    folded_letters(text)
        .chars()
        .filter(|glyph| glyph.is_alphanumeric())
        .collect()
}

pub(crate) fn read(source: SourceId, text: &str) -> Result<Sheet> {
    if text.len() > LARGEST_SHEET {
        return Err(beyond_what_a_sheet_holds(source));
    }

    let mut reading = Reading::new(source);

    for line in lines_of(text) {
        reading.absorb(line)?;
    }
    reading.finish()
}

pub(crate) fn lines_of(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    iter::from_fn(move || {
        let current = rest.take().filter(|current| !current.is_empty())?;
        let Some(end) = current.find(['\n', '\r']) else {
            return Some(current);
        };

        let after = &current[end..];
        let ending = if after.starts_with("\r\n") { 2 } else { 1 };

        rest = Some(&after[ending..]);
        Some(&current[..end])
    })
}

fn beyond_what_a_sheet_holds(provider: SourceId) -> Error {
    Error::Unreadable {
        provider,
        op: LyricOp::Parse,
    }
}

struct Stamped {
    text: String,
    words: Vec<(Duration, String)>,
    ends: Option<Duration>,
}

impl Stamped {
    fn read(line: &str) -> Option<Self> {
        let mut words: Vec<(Duration, String)> = Vec::new();
        let mut lead = String::new();
        let mut gathering = String::new();
        let mut sung_from: Option<Duration> = None;
        let mut stamped = false;
        let mut rest = line;

        while let Some(opens) = rest.find('<') {
            let (before, after) = rest.split_at(opens);

            gathering.push_str(before);

            let opened = &after[1..];
            let reach = opened.floor_char_boundary(LONGEST_WORD_STAMP + 1);

            let stamp = opened[..reach].find('>').and_then(|closes| {
                let inside = &opened[..closes];
                let tail = &opened[closes + 1..];
                Some((moment(inside).or_else(|| span(inside))?, tail))
            });
            let Some((at, tail)) = stamp else {
                gathering.push('<');
                rest = &after[1..];
                continue;
            };

            stamped = true;

            let word = std::mem::take(&mut gathering);

            match sung_from {
                Some(from) if !word.is_empty() => words.push((from, word)),
                Some(_) => {}
                None => lead.push_str(&word),
            }

            sung_from = Some(at);
            rest = tail;
        }

        if !stamped {
            return None;
        }

        gathering.push_str(rest);

        let mut ends = None;

        match sung_from {
            Some(from) if !gathering.trim().is_empty() => words.push((from, gathering)),
            Some(at) => ends = Some(at),
            None => {}
        }

        if let Some((_, first)) = words.first_mut() {
            *first = format!("{lead}{first}").trim_start().to_owned();
        }

        for at in 1..words.len() {
            if words[at - 1].1.ends_with(char::is_whitespace) {
                let spaced = words[at].1.trim_start().to_owned();

                words[at].1 = spaced;
            }
        }

        if let Some((_, last)) = words.last_mut() {
            last.truncate(last.trim_end().len());
        }

        let text = if words.is_empty() {
            lead.trim().to_owned()
        } else {
            words.iter().map(|(_, word)| word.as_str()).collect()
        };

        Some(Self { text, words, ends })
    }

    fn first_sung(&self) -> Option<Duration> {
        self.words.first().map(|(at, _)| *at)
    }
}

struct Timed {
    at: Duration,
    text: String,
    voice: Voice,
    words: Vec<(Duration, String)>,
    ends: Option<Duration>,
}

fn moved(at: Duration, from: Duration, to: Duration) -> Duration {
    if to >= from {
        at.saturating_add(to - from)
    } else {
        at.saturating_sub(from - to)
    }
}

struct Reading {
    source: SourceId,
    timed: Vec<Timed>,
    plain: Vec<(usize, String)>,
    declared: Declared,
    credits: Credits,
    shift: i64,
    held: usize,
    words: usize,
}

impl Reading {
    fn new(source: SourceId) -> Self {
        Self {
            source,
            timed: Vec::new(),
            plain: Vec::new(),
            declared: Declared::default(),
            credits: Credits::default(),
            shift: 0,
            held: 0,
            words: 0,
        }
    }

    fn hold(&mut self, text: &str, words: usize) -> Result<()> {
        self.held = self.held.saturating_add(text.len());
        self.words = self.words.saturating_add(words);

        let lines = self.timed.len() + self.plain.len();

        if self.held > LARGEST_SET || lines >= MOST_LINES || self.words > MOST_WORDS {
            return Err(beyond_what_a_sheet_holds(self.source.clone()));
        }

        Ok(())
    }

    fn absorb(&mut self, line: &str) -> Result<()> {
        let mut rest = line.trim_start_matches('\u{feff}').trim();
        let mut moments = Vec::new();
        let mut identified = false;
        let mut heading: Vec<&str> = Vec::new();
        let mut heads_a_timed_line_from_here = None;

        while let Some((inside, tail)) = brackets(rest) {
            match Bracket::read(inside) {
                Bracket::Moment(at) => moments.push(at),

                Bracket::Identifying { tag, value } => {
                    self.identify(tag, value);
                    identified = true;
                }

                Bracket::Text
                    if moments.is_empty()
                        && *heads_a_timed_line_from_here
                            .get_or_insert_with(|| heads_a_timed_line(tail)) =>
                {
                    heading.push(&rest[..rest.len() - tail.len()]);
                }

                Bracket::Text => break,
            }

            rest = tail.trim_start();
        }

        let (voice, sung) = voiced_text(rest.trim());
        let sung = unescaped(sung);
        let headed;

        let text = if heading.is_empty() {
            sung
        } else {
            headed = heading
                .into_iter()
                .chain([sung])
                .collect::<Vec<_>>()
                .join(" ");
            headed.as_str()
        };
        let stamped = Stamped::read(text);

        if moments.is_empty()
            && let Some(first) = stamped.as_ref().and_then(Stamped::first_sung)
        {
            moments.push(first);
        }

        if !moments.is_empty() {
            let first = moments[0];
            let text = stamped
                .as_ref()
                .map_or(text, |stamped| stamped.text.as_str());

            let words_in_text = stamped.as_ref().map_or(0, |stamped| stamped.words.len());

            for at in moments {
                self.hold(text, words_in_text)?;

                let (words, ends) = match &stamped {
                    Some(stamped) => (
                        stamped
                            .words
                            .iter()
                            .map(|(sung, word)| (moved(*sung, first, at), word.clone()))
                            .collect(),
                        stamped.ends.map(|ends| moved(ends, first, at)),
                    ),
                    None => (Vec::new(), None),
                };

                self.timed.push(Timed {
                    at,
                    text: text.to_owned(),
                    voice,
                    words,
                    ends,
                });
            }

            return Ok(());
        }

        let text = unescaped(rest.trim());

        if !identified && !text.is_empty() {
            self.hold(text, 0)?;
            self.plain.push((self.timed.len(), text.to_owned()));
        }

        Ok(())
    }

    fn identify(&mut self, tag: Identified, value: &str) {
        let value = value.trim();

        if value.is_empty() {
            return;
        }
        match tag {
            Identified::Offset => {
                if let Ok(shift) = value.parse() {
                    self.shift = shift;
                }
            }

            Identified::Length => {
                if let Some(length) = span(value) {
                    self.declared.length = Some(length);
                }
            }

            Identified::Title => self.declared.title = Some(value.to_owned()),
            Identified::Artist => self.declared.artist = Some(value.to_owned()),
            Identified::Album => self.credits.album = Some(value.to_owned()),
            Identified::Author => self.credits.words_by = Some(value.to_owned()),
            Identified::Transcriber => self.credits.sheet_by = Some(value.to_owned()),
            Identified::Editor => self.credits.editor = Some(value.to_owned()),
            Identified::Version => self.credits.version = Some(value.to_owned()),
        }
    }

    fn finish(self) -> Result<Sheet> {
        let Self {
            source,
            timed,
            plain,
            declared,
            credits,
            shift,
            held: _,
            words: _,
        } = self;

        if timed.is_empty() {
            let plain = plain.into_iter().map(|(_, text)| text);

            return Ok(Sheet {
                declared,
                lyrics: worth_drawing(Lyrics::plain(source, plain).credited(credits)),
            });
        }

        let mut asides = plain.into_iter().peekable();
        let mut lines = Vec::new();

        for (index, timed) in timed.into_iter().enumerate() {
            while let Some((_, text)) = asides.next_if(|(after, _)| *after <= index) {
                lines.push(LyricLine::untimed(text));
            }

            lines.push(lyric_of(timed, shift));
        }

        lines.extend(asides.map(|(_, text)| LyricLine::untimed(text)));

        Ok(Sheet {
            declared,
            lyrics: worth_drawing(Lyrics::synced(source, lines)?.credited(credits)),
        })
    }
}

fn lyric_of(timed: Timed, shift: i64) -> LyricLine {
    let at = shifted(timed.at, shift);
    let line = if timed.words.is_empty() {
        LyricLine::sung(at, timed.text)
    } else {
        LyricLine::worded(
            at,
            timed
                .words
                .into_iter()
                .map(|(sung, word)| SungWord::sung(shifted(sung, shift), word))
                .collect(),
        )
    };
    let line = match timed.ends {
        Some(ends) => line.ending(shifted(ends, shift)),
        None => line,
    };

    line.voiced(timed.voice)
}

fn voiced_text(text: &str) -> (Voice, &str) {
    match voice_marked(text) {
        Some((VoiceMarker::One, words)) => (Voice::One, words),
        Some((VoiceMarker::Two, words)) => (Voice::Two, words),
        None => (Voice::One, text),
    }
}

fn worth_drawing(lyrics: Lyrics) -> Option<Lyrics> {
    (!lyrics.is_empty()).then_some(lyrics)
}

fn shifted(at: Duration, shift: i64) -> Duration {
    let by = Duration::from_millis(shift.unsigned_abs());

    if shift.is_negative() {
        at.saturating_add(by)
    } else {
        at.saturating_sub(by)
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::{MediaLocation, lrc::escaped_for_lrc};

    use super::*;
    use crate::Timing;

    fn source() -> SourceId {
        SourceId::new("held").expect("a lowercase name")
    }

    fn sheet(text: &str) -> Sheet {
        read(source(), text).expect("nothing failed")
    }

    #[test]
    fn a_line_of_nothing_but_opened_stamps_is_read_in_one_pass() {
        let opened = "<".repeat(512 * 1024);
        let started = std::time::Instant::now();

        let read = Stamped::read(&format!("<00:01.00>{opened}"));

        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(read.map(|stamped| stamped.text.len()), Some(opened.len()));
    }

    #[test]
    fn a_line_of_empty_brackets_ahead_of_a_stamp_is_read_in_one_pass() {
        let markers = "[]".repeat(262_000);
        let started = std::time::Instant::now();

        let read = read(source(), &format!("{markers}[00:01.00]sung"));

        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        assert!(read.expect("within the bounds").lyrics.is_some());
    }

    #[test]
    fn a_line_of_markers_with_no_stamp_after_them_is_read_in_one_pass() {
        let markers = "[]".repeat(262_000);
        let started = std::time::Instant::now();

        let read = read(source(), &format!("{markers}sung"));

        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        assert!(read.expect("within the bounds").lyrics.is_some());
    }

    #[test]
    fn a_line_of_a_thousand_stamps_and_a_thousand_word_stamps_is_refused_quickly() {
        let line = format!(
            "{}{}",
            "[00:01.00]".repeat(1_000),
            "<00:01.00>w".repeat(1_000)
        );
        let started = std::time::Instant::now();

        let refused = refused(&line);

        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        assert!(refused);
    }

    #[test]
    fn the_words_of_a_sheet_stop_at_the_most_a_lyricsfile_holds() {
        const WORDS_A_LINE: usize = 1_000;

        let words = "<0:01>w".repeat(WORDS_A_LINE);
        let moments = MOST_WORDS / WORDS_A_LINE;

        let at_the_most = format!("{}{words}", "[0:01]".repeat(moments));
        let past_it = format!("{}{words}", "[0:01]".repeat(moments + 1));

        let sheet = sheet(&at_the_most);

        assert_eq!(
            sheet
                .lyrics
                .expect("lines")
                .lines()
                .iter()
                .map(|line| line.words.len())
                .sum::<usize>(),
            MOST_WORDS
        );
        assert!(refused(&past_it));
    }

    #[test]
    fn a_word_stamp_is_still_read_where_a_bracket_was_left_open_before_it() {
        let read = Stamped::read("<00:01.00>a < b <00:02.50>c").expect("a stamped line");

        assert_eq!(
            read.words,
            vec![
                (Duration::from_secs(1), "a < b ".to_owned()),
                (Duration::from_millis(2_500), "c".to_owned()),
            ]
        );
    }

    fn lyrics(text: &str) -> Option<Lyrics> {
        sheet(text).lyrics
    }

    fn about(title: Option<&str>, artist: Option<&str>) -> Wanted {
        Wanted {
            title: title.map(str::to_owned),
            artist: artist.map(str::to_owned),
            ..Wanted::for_media(MediaLocation::local("/music/Slow Water.flac"))
        }
    }

    fn lasting(seconds: u64) -> Wanted {
        Wanted {
            duration: Some(Duration::from_secs(seconds)),
            ..Wanted::for_media(MediaLocation::local("/music/Slow Water.flac"))
        }
    }

    fn credits(text: &str) -> Credits {
        sheet(text).lyrics.expect("a set").credits().clone()
    }

    fn plain(lyrics: &Lyrics) -> Vec<&str> {
        lyrics
            .lines()
            .iter()
            .map(|line| line.text.as_str())
            .collect()
    }

    fn timed(lyrics: &Lyrics) -> Vec<(Duration, &str)> {
        lyrics
            .lines()
            .iter()
            .map(|line| (line.at.expect("a timed line"), line.text.as_str()))
            .collect()
    }

    fn refused(text: &str) -> bool {
        matches!(read(source(), text), Err(Error::Unreadable { .. }))
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn spelled(line: &LyricLine) -> Vec<(&str, Duration)> {
        line.words
            .iter()
            .map(|word| (word.text.as_str(), word.at))
            .collect()
    }

    #[test]
    fn a_line_stamped_word_by_word_is_read_as_its_words_and_ends_where_the_last_stamp_says() {
        let lyrics = lyrics(
            "[00:12.00]<00:12.00>Sunlight, <00:12.60>the <00:12.90>fireflies<00:14.10>\n\
             [00:15.00]Sways in silence",
        )
        .expect("the sheet holds lines");
        let line = &lyrics.lines()[0];

        assert_eq!(lyrics.detail(), crate::Detail::Words);
        assert_eq!(line.text, "Sunlight, the fireflies");
        assert_eq!(
            spelled(line),
            [
                ("Sunlight, ", millis(12_000)),
                ("the ", millis(12_600)),
                ("fireflies", millis(12_900))
            ]
        );
        assert_eq!(line.until, Some(millis(14_100)));
        assert!(lyrics.lines()[1].words.is_empty());
        assert_eq!(lyrics.lines()[1].text, "Sways in silence");
    }

    #[test]
    fn stamps_written_with_spaces_around_them_and_no_closing_stamp_still_read_as_words() {
        let lyrics = lyrics("[00:01.00] <00:01.00> every <00:01.50> lamp you lit")
            .expect("the sheet holds lines");
        let line = &lyrics.lines()[0];

        assert_eq!(line.text, "every lamp you lit");
        assert_eq!(
            spelled(line),
            [("every ", millis(1_000)), ("lamp you lit", millis(1_500))]
        );
        assert_eq!(line.until, None);
    }

    #[test]
    fn a_line_of_stamps_with_no_moment_of_its_own_is_sung_from_its_first_word() {
        let lyrics = lyrics("<00:03.00>all <00:03.40>that\n<00:05.00>you <00:05.30>see")
            .expect("the sheet holds lines");

        assert_eq!(lyrics.timing(), Timing::Synced);
        assert_eq!(lyrics.lines()[0].at, Some(millis(3_000)));
        assert_eq!(lyrics.lines()[1].at, Some(millis(5_000)));
        assert_eq!(lyrics.lines()[1].text, "you see");
    }

    #[test]
    fn a_stamped_line_sung_twice_carries_its_words_to_the_second_moment_and_the_offset_moves_both()
    {
        let lyrics =
            lyrics("[offset:500]\n[00:10.00][01:10.00]<00:10.00>la <00:10.50>la<00:11.00>")
                .expect("the sheet holds lines");

        assert_eq!(
            spelled(&lyrics.lines()[0]),
            [("la ", millis(9_500)), ("la", millis(10_000))]
        );
        assert_eq!(
            spelled(&lyrics.lines()[1]),
            [("la ", millis(69_500)), ("la", millis(70_000))]
        );
        assert_eq!(lyrics.lines()[1].until, Some(millis(70_500)));
    }

    #[test]
    fn syllables_an_id3_sylt_frame_times_are_read_as_the_words_of_their_line() {
        let lyrics = lyrics(
            "[00:01.000]<00:01.000>Sun<00:01.400>light <00:01.900>the fireflies\n\
             [00:05.000]<00:05.000>Sways<00:05.600> in silence\n",
        )
        .expect("the sheet holds lines");

        assert_eq!(lyrics.lines()[0].text, "Sunlight the fireflies");
        assert_eq!(
            spelled(&lyrics.lines()[0]),
            [
                ("Sun", millis(1_000)),
                ("light ", millis(1_400)),
                ("the fireflies", millis(1_900))
            ]
        );
        assert_eq!(lyrics.lines()[1].text, "Sways in silence");
    }

    #[test]
    fn an_id3_sylt_line_led_by_a_bracket_the_reader_would_take_is_read_as_its_text() {
        let lyrics = lyrics(
            "[00:01.000]\\[offset:5] sunlight\n\
             [00:09.000]\\[00:09.00] the fireflies\n\
             [00:12.000][Chorus] sways\n",
        )
        .expect("the sheet holds lines");

        assert_eq!(
            timed(&lyrics),
            [
                (millis(1_000), "[offset:5] sunlight"),
                (millis(9_000), "[00:09.00] the fireflies"),
                (millis(12_000), "[Chorus] sways"),
            ]
        );
    }

    #[test]
    fn a_voiced_line_carries_its_stamps_and_an_angle_that_is_no_stamp_is_text() {
        let lyrics =
            lyrics("[00:02.00][v2: <00:02.00>second <00:02.40>singer]\n[00:05.00]I <3 you <b>")
                .expect("the sheet holds lines");

        assert_eq!(lyrics.lines()[0].voice, Voice::Two);
        assert_eq!(lyrics.lines()[0].text, "second singer");
        assert_eq!(lyrics.lines()[0].words.len(), 2);
        assert_eq!(lyrics.lines()[1].text, "I <3 you <b>");
        assert!(lyrics.lines()[1].words.is_empty());
    }

    #[test]
    fn a_sheet_larger_than_any_lyric_is_refused_before_a_line_of_it_is_read() {
        assert!(refused(&"every lamp you lit\n".repeat(64 * 1024)));
    }

    #[test]
    fn a_line_carrying_more_moments_than_a_set_holds_is_refused_rather_than_repeated() {
        let repeated = format!("{}every lamp you lit", "[00:00.00]".repeat(50_000));

        assert!(repeated.len() <= LARGEST_SHEET);
        assert!(refused(&repeated));
    }

    #[test]
    fn a_timestamped_file_is_read_as_a_synced_set_in_the_order_it_is_sung() {
        let lyrics = lyrics("[00:10.00]and every window on the quay\n[00:05.50]each road I know\n[00:00.00]every lamp you lit\n")
            .expect("a set");

        assert_eq!(lyrics.timing(), Timing::Synced);
        assert_eq!(
            timed(&lyrics),
            [
                (Duration::ZERO, "every lamp you lit"),
                (Duration::from_millis(5_500), "each road I know"),
                (Duration::from_secs(10), "and every window on the quay"),
            ]
        );
    }

    #[test]
    fn voice_markers_are_read_without_becoming_lyric_text() {
        let lyrics = lyrics(
            "[00:01.00][v1: First singer]\n[00:02.00][v2: Second singer]\n[00:03.00]Together",
        )
        .expect("a set");

        assert_eq!(
            plain(&lyrics),
            ["First singer", "Second singer", "Together"]
        );
        assert_eq!(
            lyrics
                .lines()
                .iter()
                .map(|line| line.voice)
                .collect::<Vec<_>>(),
            [Voice::One, Voice::Two, Voice::One]
        );
    }

    #[test]
    fn several_moments_in_front_of_one_line_sing_it_at_each_of_them() {
        let lyrics = lyrics("[00:04.00][01:04.00]every lamp you lit").expect("a set");

        assert_eq!(
            timed(&lyrics),
            [
                (Duration::from_secs(4), "every lamp you lit"),
                (Duration::from_secs(64), "every lamp you lit"),
            ]
        );
    }

    #[test]
    fn a_moment_is_read_whether_its_fraction_is_hundredths_thousandths_or_absent() {
        let lyrics =
            lyrics("[00:01]one\n[00:02.5]two\n[00:03.25]three\n[00:04:75]four\n[00:05.125]five")
                .expect("a set");

        assert_eq!(
            timed(&lyrics).iter().map(|(at, _)| *at).collect::<Vec<_>>(),
            [
                Duration::from_secs(1),
                Duration::from_millis(2_500),
                Duration::from_millis(3_250),
                Duration::from_millis(4_750),
                Duration::from_millis(5_125),
            ]
        );
    }

    #[test]
    fn a_moment_past_the_hour_is_read_with_its_hours_where_its_fraction_says_so() {
        let lyrics =
            lyrics("[59:59.50]before\n[1:02:03.45]after\n[1:02:03]hundredths").expect("a set");

        assert_eq!(
            timed(&lyrics),
            [
                (Duration::from_millis(62_030), "hundredths"),
                (Duration::from_millis(3_599_500), "before"),
                (Duration::from_millis(3_723_450), "after"),
            ]
        );
    }

    #[test]
    fn a_metadata_bracket_is_not_a_line_and_its_text_is_not_sung() {
        let lyrics = lyrics("[ti:Slow Water]\n[ar:Example Band]\n[al:Low Tide: remastered]\n[00:01.00]sunlight the fireflies")
            .expect("a set");

        assert_eq!(
            timed(&lyrics),
            [(Duration::from_secs(1), "sunlight the fireflies")]
        );
    }

    #[test]
    fn an_offset_shifts_every_moment_and_a_positive_one_sings_the_line_earlier() {
        let earlier = lyrics("[offset:+500]\n[00:10.00]every lamp you lit").expect("a set");
        let later = lyrics("[offset:-500]\n[00:10.00]every lamp you lit").expect("a set");

        assert_eq!(timed(&earlier)[0].0, Duration::from_millis(9_500));
        assert_eq!(timed(&later)[0].0, Duration::from_millis(10_500));
    }

    #[test]
    fn an_offset_larger_than_the_first_moment_lands_on_zero_rather_than_wrapping() {
        let lyrics = lyrics("[offset:+9000]\n[00:01.00]every lamp you lit").expect("a set");

        assert_eq!(timed(&lyrics)[0].0, Duration::ZERO);
    }

    #[test]
    fn a_file_with_no_moments_at_all_is_read_as_an_unsynced_set() {
        let lyrics = lyrics("every lamp you lit\n\neach road I know\n").expect("a set");

        assert_eq!(lyrics.timing(), Timing::Unsynced);
        assert_eq!(plain(&lyrics), ["every lamp you lit", "each road I know"]);
    }

    #[test]
    fn an_untimed_line_among_timed_ones_is_kept_where_it_was_written() {
        let lyrics = lyrics(
            "[Verse 1]\n[00:05.00]every lamp you lit\n(all that you do)\n[00:10.00]each road I know\n\nWritten by Roger",
        )
        .expect("a set");

        assert_eq!(lyrics.timing(), Timing::Synced);
        assert_eq!(
            lyrics
                .lines()
                .iter()
                .map(|line| (line.at, line.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (None, "[Verse 1]"),
                (Some(Duration::from_secs(5)), "every lamp you lit"),
                (None, "(all that you do)"),
                (Some(Duration::from_secs(10)), "each road I know"),
                (None, "Written by Roger"),
            ]
        );
    }

    #[test]
    fn an_untimed_line_follows_its_timed_line_when_the_timed_lines_are_out_of_order() {
        let lyrics =
            lyrics("[00:20.00]second\nnote on the second\n[00:05.00]first\nnote on the first")
                .expect("a set");

        assert_eq!(
            plain(&lyrics),
            ["first", "note on the first", "second", "note on the second"]
        );
    }

    #[test]
    fn untimed_lines_leave_the_timed_line_beside_them_lit_to_its_own_end() {
        let lyrics = lyrics("[00:00.00]every lamp you lit\n(chorus)\n[00:04.00]each road I know")
            .expect("a set");

        assert_eq!(
            lyrics.voices_in_play(Duration::from_millis(3_900)),
            [Some(0), None]
        );
        assert_eq!(
            lyrics.voices_in_play(Duration::from_secs(4)),
            [Some(2), None]
        );
    }

    #[test]
    fn a_moment_with_nothing_behind_it_is_a_break_rather_than_a_line() {
        let lyrics = lyrics("[00:01.00]every lamp you lit\n[00:20.00]\n[00:30.00]each road I know")
            .expect("a set");

        assert_eq!(lyrics.lines().len(), 3);
        assert!(lyrics.lines()[1].is_blank());
    }

    #[test]
    fn a_file_holding_nothing_worth_drawing_answers_with_nothing() {
        assert!(lyrics("").is_none());
        assert!(lyrics("[ti:Slow Water]\n[ar:Example Band]\n").is_none());
        assert!(lyrics("[00:01.00]\n[00:02.00]   \n").is_none());
    }

    #[test]
    fn a_bracket_that_is_neither_a_moment_nor_an_id_tag_is_the_line_it_was_written_on() {
        let lyrics = lyrics("[Chorus]\nevery lamp you lit\n[Verse 2: Roger]\neach road I know")
            .expect("a set");

        assert_eq!(
            plain(&lyrics),
            [
                "[Chorus]",
                "every lamp you lit",
                "[Verse 2: Roger]",
                "each road I know",
            ]
        );
    }

    #[test]
    fn a_line_led_by_a_bracket_the_reader_would_take_is_read_back_as_text_once_escaped() {
        let texts = [
            "[offset:30000] x",
            "[ti:Another Song] x",
            "[00:09.00] x",
            "[v2: x] y",
            "[Chorus] [00:12.00]x",
            "[v1: x]",
            "[length:3:00] x",
            "\\[already] x",
            "\\\\[twice] x",
            "[",
        ];

        for text in texts {
            let sheet = format!(
                "[00:01.00]{}\n[00:02.00][v2: {}]\n{}\n",
                escaped_for_lrc(text),
                escaped_for_lrc(text),
                escaped_for_lrc(text)
            );
            let read = lyrics(&sheet).expect("a set");

            assert_eq!(read.lines()[0].text, text, "{sheet}");
            assert_eq!(read.lines()[0].at, Some(Duration::from_secs(1)), "{sheet}");
            assert_eq!(read.lines()[1].text, text, "{sheet}");
            assert_eq!(read.lines()[1].voice, Voice::Two, "{sheet}");
            assert_eq!(read.lines().len(), 3, "{sheet}");
            assert_eq!(read.lines()[2].text, text, "{sheet}");
            assert_eq!(read.lines()[2].at, None, "{sheet}");
        }

        assert_eq!(escaped_for_lrc("every lamp you lit"), "every lamp you lit");
        assert_eq!(escaped_for_lrc("a [bracket] inside"), "a [bracket] inside");
        assert_eq!(escaped_for_lrc("[Chorus] x"), "[Chorus] x");
        assert_eq!(escaped_for_lrc("[v2: x] y"), "[v2: x] y");
    }

    #[test]
    fn a_marker_written_by_hand_is_text_and_a_backslash_before_it_is_left_as_written() {
        let read = lyrics("[00:01.00][Chorus] x\n[00:02.00]\\[Chorus] y\n").expect("a set");

        assert_eq!(read.lines()[0].text, "[Chorus] x");
        assert_eq!(read.lines()[1].text, "\\[Chorus] y");
    }

    #[test]
    fn a_marker_in_front_of_a_sung_line_is_sung_with_it() {
        let lyrics = lyrics("[00:01.00][Chorus] every lamp you lit").expect("a set");

        assert_eq!(
            timed(&lyrics),
            [(Duration::from_secs(1), "[Chorus] every lamp you lit")]
        );
    }

    #[test]
    fn a_marker_ahead_of_the_stamps_still_lets_them_time_the_line() {
        let lyrics = lyrics("[Chorus] [00:12.00]every lamp you lit\n[00:15.00]each road I know")
            .expect("a set");

        assert_eq!(
            timed(&lyrics),
            [
                (Duration::from_secs(12), "[Chorus] every lamp you lit"),
                (Duration::from_secs(15), "each road I know"),
            ]
        );
    }

    #[test]
    fn an_id_tag_the_reader_keeps_is_still_not_a_line_of_its_own() {
        let sheet = sheet(
            "[by:a stranger]\n[re:an editor]\n[ve:1.0]\n[length:03:20]\n[00:01.00]sunlight the \
             fireflies",
        );
        let lyrics = sheet.lyrics.expect("a set");

        assert_eq!(
            timed(&lyrics),
            [(Duration::from_secs(1), "sunlight the fireflies")]
        );
        assert_eq!(lyrics.credits().sheet_by.as_deref(), Some("a stranger"));
        assert_eq!(sheet.declared.length, Some(Duration::from_secs(200)));
    }

    #[test]
    fn a_sheet_of_nothing_but_id_tags_holds_nothing_worth_drawing() {
        assert!(lyrics("[by:a stranger]\n[re:an editor]\n[ve:1.0]\n[length:03:20]").is_none());
    }

    #[test]
    fn what_a_sheet_says_about_its_own_making_is_kept_beside_the_lines() {
        let credits = credits(
            "[al:Low Tide]\n[au:Another Band]\n[by:a stranger]\n[re:LRCGET]\n[ve:0.5]\n\
             [00:01.00]sunlight the fireflies",
        );

        assert_eq!(credits.album.as_deref(), Some("Low Tide"));
        assert_eq!(credits.words_by.as_deref(), Some("Another Band"));
        assert_eq!(credits.sheet_by.as_deref(), Some("a stranger"));
        assert_eq!(credits.editor.as_deref(), Some("LRCGET"));
        assert_eq!(credits.version.as_deref(), Some("0.5"));
    }

    #[test]
    fn the_tool_tag_names_the_editor_the_way_the_re_tag_does() {
        let credits = credits("[tool:LRCGET]\n[00:01.00]sunlight the fireflies");

        assert_eq!(credits.editor.as_deref(), Some("LRCGET"));
    }

    #[test]
    fn a_sheet_that_credits_nobody_credits_nobody() {
        assert_eq!(
            credits("[ti:Slow Water]\n[00:01.00]sunlight the fireflies"),
            Credits::default()
        );
    }

    #[test]
    fn a_declared_length_is_read_however_it_is_written() {
        for (written, milliseconds) in [
            ("03:20", 200_000),
            ("3:20.50", 200_500),
            ("0:59", 59_000),
            ("1:03:20", 3_800_000),
        ] {
            let sheet = sheet(&format!(
                "[length:{written}]\n[00:01.00]sunlight the fireflies"
            ));

            assert_eq!(
                sheet.declared.length,
                Some(Duration::from_millis(milliseconds)),
                "{written}"
            );
        }
    }

    #[test]
    fn a_length_no_arithmetic_can_hold_leaves_the_sheet_declaring_none() {
        for written in [
            "",
            "   ",
            "the whole side",
            "200",
            "99999999999999999999:01",
        ] {
            let sheet = sheet(&format!(
                "[length:{written}]\n[00:01.00]sunlight the fireflies"
            ));

            assert_eq!(sheet.declared.length, None, "{written}");
        }
    }

    #[test]
    fn a_sheet_running_to_another_length_is_not_about_this_track() {
        let sheet = sheet("[length:03:20]\n[00:01.00]sunlight the fireflies");

        assert!(sheet.declared.names_another_track(&lasting(23 * 60 + 31)));
    }

    #[test]
    fn a_length_rounded_to_the_second_by_one_and_ripped_by_the_other_still_agrees() {
        let sheet = sheet("[length:23:31]\n[00:01.00]sunlight the fireflies");

        assert!(!sheet.declared.names_another_track(&lasting(23 * 60 + 33)));
    }

    #[test]
    fn a_length_is_weighed_to_the_tolerance_the_reader_names_and_no_further() {
        let sheet = sheet("[length:03:20]\n[00:01.00]sunlight the fireflies");
        let declared = Duration::from_secs(200);
        let at_the_edge = (declared + LENGTH_MAY_DIFFER_BY).as_secs();

        assert!(!sheet.declared.names_another_track(&lasting(at_the_edge)));
        assert!(
            sheet
                .declared
                .names_another_track(&lasting(at_the_edge + 1))
        );
    }

    #[test]
    fn a_sheet_that_declares_no_length_is_about_whatever_it_sits_beside() {
        let sheet = sheet("[00:01.00]sunlight the fireflies");

        assert!(!sheet.declared.names_another_track(&lasting(200)));
    }

    #[test]
    fn a_track_whose_length_is_unknown_is_not_something_a_sheet_can_contradict() {
        let sheet = sheet("[length:03:20]\n[00:01.00]sunlight the fireflies");

        assert!(!sheet.declared.names_another_track(&about(None, None)));
    }

    #[test]
    fn what_a_sheet_says_it_is_comes_off_its_id_tags() {
        let sheet = sheet("[ti:Slow Water]\n[AR:Example Band]\n[00:01.00]sunlight the fireflies");

        assert_eq!(sheet.declared.title.as_deref(), Some("Slow Water"));
        assert_eq!(sheet.declared.artist.as_deref(), Some("Example Band"));
    }

    #[test]
    fn a_sheet_declaring_the_track_it_sits_beside_is_the_one_it_names() {
        let sheet = sheet("[ti:Slow Water]\n[ar:Example Band]\n[00:01.00]sunlight the fireflies");

        assert!(
            !sheet
                .declared
                .names_another_track(&about(Some("Slow Water"), Some("Example Band")))
        );
    }

    #[test]
    fn a_sheet_naming_another_song_is_not_about_this_track() {
        let sheet = sheet("[ti:Slow Water]\n[00:01.00]sunlight the fireflies");

        assert!(
            sheet
                .declared
                .names_another_track(&about(Some("Time"), None))
        );
    }

    #[test]
    fn a_sheet_naming_another_singer_of_the_same_song_is_not_about_this_track() {
        let sheet = sheet("[ti:Small Mercies]\n[ar:Another Band]\n[00:01.00]it goes like this");

        assert!(
            sheet
                .declared
                .names_another_track(&about(Some("Small Mercies"), Some("Third Band")))
        );
    }

    #[test]
    fn punctuation_case_and_a_longer_naming_of_the_same_track_all_still_agree() {
        let sheet = sheet("[ti:slow water]\n[ar:Example Band]\n[00:01.00]sunlight the fireflies");

        assert!(!sheet.declared.names_another_track(&about(
            Some("Slow Water (Live at the Quarry)"),
            Some("Example Band feat. Another Band")
        )));
    }

    #[test]
    fn a_name_written_in_another_script_or_without_its_marks_still_agrees() {
        let romanised = sheet("[ti:Kukla]\n[ar:Marcin Przybylowicz]\n[00:01.00]la");

        assert!(
            !romanised
                .declared
                .names_another_track(&about(Some("Кукла"), Some("Marcin Przybyłowicz")))
        );

        let marked = sheet("[ti:Kıskanç]\n[00:01.00]la");

        assert!(
            !marked
                .declared
                .names_another_track(&about(Some("KISKANC"), None))
        );

        let cyrillic = sheet("[ti:Кукла]\n[00:01.00]la");

        assert!(
            cyrillic
                .declared
                .names_another_track(&about(Some("Звезда"), None))
        );
    }

    #[test]
    fn a_short_title_agrees_with_a_longer_one_only_by_whole_words() {
        let short = sheet("[ti:It]\n[00:01.00]la");

        assert!(
            short
                .declared
                .names_another_track(&about(Some("Bit of Luck"), None))
        );
        assert!(
            short
                .declared
                .names_another_track(&about(Some("Sit Down"), None))
        );
        assert!(!short.declared.names_another_track(&about(Some("It"), None)));
        assert!(
            !short
                .declared
                .names_another_track(&about(Some("It Takes Two"), None))
        );

        let apostrophe = sheet("[ti:Dont Stop]\n[00:01.00]la");

        assert!(
            !apostrophe
                .declared
                .names_another_track(&about(Some("Don't Stop Believin'"), None))
        );

        let glued = sheet("[ti:ABCD]\n[00:01.00]la");

        assert!(
            !glued
                .declared
                .names_another_track(&about(Some("AB/CD"), None))
        );
    }

    #[test]
    fn a_title_in_a_script_with_no_spaces_still_agrees_by_what_it_holds() {
        let sheet = sheet("[ti:愛]\n[00:01.00]la");

        assert!(
            !sheet
                .declared
                .names_another_track(&about(Some("愛の歌"), None))
        );
        assert!(
            sheet
                .declared
                .names_another_track(&about(Some("空の歌"), None))
        );
    }

    #[test]
    fn a_sheet_ended_by_a_lone_carriage_return_is_read_line_by_line() {
        let lyrics = lyrics("[00:01.00]one\r[00:02.00]two\r\n[00:03.00]three\n").expect("lyrics");

        assert_eq!(lyrics.lines().len(), 3);
        assert_eq!(lyrics.lines()[1].text, "two");
        assert_eq!(
            lines_of("a\r\rb\r\n\r\nc\n").collect::<Vec<_>>(),
            ["a", "", "b", "", "c"]
        );
        assert_eq!(lines_of("").count(), 0);
        assert_eq!(lines_of("a\n").count(), 1);
    }

    #[test]
    fn a_sheet_that_declares_nothing_is_about_whatever_it_sits_beside() {
        let sheet = sheet("[00:01.00]sunlight the fireflies");

        assert!(
            !sheet
                .declared
                .names_another_track(&about(Some("Time"), Some("Example Band")))
        );
        assert!(!sheet.declared.names_another_track(&about(None, None)));
    }

    #[test]
    fn a_track_the_player_cannot_name_is_not_something_a_sheet_can_contradict() {
        let sheet = sheet("[ti:Slow Water]\n[ar:Example Band]\n[00:01.00]sunlight the fireflies");

        assert!(!sheet.declared.names_another_track(&about(None, None)));
    }

    #[test]
    fn a_moment_no_arithmetic_can_hold_is_not_a_moment() {
        for overflowing in [
            "[99999999999999999999:01.00]every lamp you lit",
            "[18446744073709551615:01.00]every lamp you lit",
        ] {
            let lyrics = lyrics(overflowing).expect("a set");

            assert_eq!(lyrics.timing(), Timing::Unsynced);
            assert_eq!(plain(&lyrics), [overflowing]);
        }
    }
}
