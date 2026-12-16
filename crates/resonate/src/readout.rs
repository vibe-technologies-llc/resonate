#[cfg(unix)]
use std::io;

use resonate_core::{TrackId, elapsed};
use resonate_engine::{
    Asleep, OutputMode, PlaybackState, Player, PlayerState, RepeatMode, TrackState, Until,
};
use unicode_width::UnicodeWidthChar as _;

use crate::{table::on_one_line, words};

const CLEAR_THE_LINE: &str = "\r\x1b[K";
const WHOLE: f32 = 100.0;
const CUT_SHORT: char = '…';
const LEFT_FOR_THE_CARET: usize = 1;

pub struct Readout {
    live: bool,
    drawn: bool,
    typing: String,
}

impl Readout {
    pub fn over(live: bool) -> Self {
        Self {
            live: live && understands_escapes(),
            drawn: false,
            typing: String::new(),
        }
    }

    pub fn typing(&mut self, typed: String) {
        self.typing = typed;
    }

    pub fn clear(&mut self) {
        if self.drawn {
            crate::said::raw(CLEAR_THE_LINE);
            crate::said::flushed();
            self.drawn = false;
        }
    }

    pub fn draw(&mut self, player: &Player) {
        if !self.live {
            return;
        }

        let state = player.state();
        let billed = state
            .current
            .map(|current| billing(player, current.id))
            .unwrap_or_default();

        crate::said::raw(CLEAR_THE_LINE);

        let line = line_of(&state, &billed, &self.typing);
        let shown = match columns() {
            Some(columns) => within(&line, columns.saturating_sub(LEFT_FOR_THE_CARET)),
            None => line,
        };

        said_on!("{shown}");
        crate::said::flushed();
        self.drawn = true;
    }
}

pub fn billing(player: &Player, track: TrackId) -> String {
    on_one_line(&billed(player, track))
}

pub fn output_mode(mode: OutputMode) -> &'static str {
    match mode {
        OutputMode::BitPerfect => words::main::output_bit_perfect(),
        OutputMode::Repacked => words::main::output_repacked(),
        OutputMode::Dithered => words::main::output_dithered(),
        OutputMode::Converted => words::main::output_converted(),
    }
}

fn billed(player: &Player, track: TrackId) -> String {
    if let Some(digest) = player.digest().filter(|digest| digest.track == track) {
        let tags = &digest.info.tags;
        match (tags.title.as_deref(), tags.artist.as_deref()) {
            (Some(title), Some(artist)) => return words::readout::Billed { artist, title }.said(),
            (Some(title), None) => return title.to_owned(),
            _ => {}
        }
    }
    player
        .queue()
        .iter()
        .find(|row| row.id == track)
        .and_then(|row| {
            row.location
                .as_path()?
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| words::readout::track(track.to_string()))
}

pub fn line_of(state: &PlayerState, billed: &str, typing: &str) -> String {
    let mut line = format!(
        "{} {}  {}",
        glyph(state.playback),
        where_in(state.current),
        words::readout::volume(format!("{:.0}", state.volume.get() * WHOLE))
    );

    if state.shuffle {
        line.push_str("  ");
        line.push_str(words::readout::shuffle());
    }

    match state.repeat {
        RepeatMode::Off => {}

        RepeatMode::Queue => {
            line.push_str("  ");
            line.push_str(words::readout::repeat_queue());
        }

        RepeatMode::Track => {
            line.push_str("  ");
            line.push_str(words::readout::repeat_track());
        }
    }

    if let Some(asleep) = state.sleeping {
        line.push_str("  ");
        line.push_str(&sleeping(asleep));
    }

    if !billed.is_empty() {
        line.push_str("  ");
        line.push_str(&on_one_line(billed));
    }

    if !typing.is_empty() {
        line.push_str("  > ");
        line.push_str(&on_one_line(typing));
    }
    line
}

#[cfg(unix)]
pub(crate) const fn understands_escapes() -> bool {
    true
}

#[cfg(windows)]
pub(crate) fn understands_escapes() -> bool {
    crossterm::ansi_support::supports_ansi()
}

#[cfg(unix)]
fn columns() -> Option<usize> {
    rustix::termios::tcgetwinsize(io::stdout())
        .ok()
        .map(|size| usize::from(size.ws_col))
        .filter(|columns| *columns > 0)
}

#[cfg(windows)]
fn columns() -> Option<usize> {
    crossterm::terminal::size()
        .ok()
        .map(|(columns, _)| usize::from(columns))
        .filter(|columns| *columns > 0)
}

fn within(line: &str, columns: usize) -> String {
    let wide = |text: &str| -> usize { text.chars().filter_map(char::width).sum() };

    if wide(line) <= columns {
        return line.to_owned();
    }

    let room = columns.saturating_sub(CUT_SHORT.width().unwrap_or(1));
    let mut kept = String::with_capacity(line.len());
    let mut taken = 0;

    for letter in line.chars() {
        let width = letter.width().unwrap_or(0);

        if taken + width > room {
            break;
        }

        taken += width;
        kept.push(letter);
    }

    kept.push(CUT_SHORT);
    kept
}

const fn glyph(playback: PlaybackState) -> &'static str {
    match playback {
        PlaybackState::Playing => "▶",
        PlaybackState::Paused => "⏸",
        PlaybackState::Buffering => "…",
        PlaybackState::Idle | PlaybackState::Stopped => "■",
    }
}

fn where_in(current: Option<TrackState>) -> String {
    let Some(track) = current else {
        return "-:--".to_owned();
    };
    let at = elapsed::clock(track.position.to_duration(track.source.rate));
    match track.duration {
        Some(length) => format!(
            "{at} / {}",
            elapsed::clock(length.to_duration(track.source.rate))
        ),
        None => at,
    }
}

fn sleeping(asleep: Asleep) -> String {
    match (asleep.until, asleep.left) {
        (Until::After(_), Some(left)) => words::readout::sleep_in(elapsed::clock(left)),
        (Until::After(after), None) => words::readout::sleep_in(elapsed::clock(after)),
        (Until::EndOfTrack, _) => words::readout::sleep_at_the_end_of_the_track().to_owned(),
        (Until::EndOfQueue, _) => words::readout::sleep_at_the_end_of_the_queue().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use resonate_core::{
        ChannelLayout, Frames, SampleFormat, SampleRate, StreamSpec, TrackId, Volume,
    };

    use super::*;

    fn playing(at_seconds: u64, of_seconds: u64) -> PlayerState {
        let rate = SampleRate::HZ_44100;
        PlayerState {
            playback: PlaybackState::Playing,
            current: Some(TrackState {
                id: TrackId::new(1).expect("an id"),
                source: StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::S16),
                position: Frames::from_duration(Duration::from_secs(at_seconds), rate),
                duration: Some(Frames::from_duration(Duration::from_secs(of_seconds), rate)),
                looped: None,
            }),
            volume: Volume::new(0.8).expect("a volume"),
            ..PlayerState::default()
        }
    }

    #[test]
    fn the_readout_says_where_the_track_is_and_how_loud() {
        assert_eq!(line_of(&playing(83, 296), "", ""), "▶ 1:23 / 4:56  vol 80%");
        assert_eq!(
            line_of(&playing(3_725, 4_000), "", ""),
            "▶ 1:02:05 / 1:06:40  vol 80%"
        );
        assert_eq!(line_of(&PlayerState::default(), "", ""), "■ -:--  vol 100%");
    }

    #[test]
    fn the_readout_names_what_is_switched_on_and_what_is_being_typed() {
        let state = PlayerState {
            shuffle: true,
            repeat: RepeatMode::Queue,
            sleeping: Some(Asleep {
                until: Until::After(Duration::from_secs(1_800)),
                left: Some(Duration::from_secs(754)),
            }),
            ..playing(0, 60)
        };

        assert_eq!(
            line_of(&state, "", ":z tr"),
            "▶ 0:00 / 1:00  vol 80%  shuffle  repeat queue  sleep in 12:34  > :z tr"
        );
    }

    #[test]
    fn a_title_holding_a_newline_or_a_tab_draws_on_one_line() {
        let line = line_of(&playing(0, 60), "Example\nBand\tSlow Water", "a\nb");

        assert_eq!(
            line,
            "▶ 0:00 / 1:00  vol 80%  Example Band Slow Water  > a b"
        );
        assert!(!line.contains(['\n', '\t']));
    }

    #[test]
    fn a_readout_wider_than_the_terminal_is_cut_to_it_so_a_redraw_overwrites_it_whole() {
        let line = "▶ 0:00 / 1:00  vol 80%  shuffle  repeat queue  sleep in 12:34";
        let cut = within(line, 20);

        assert_eq!(within(line, 80), line);
        assert_eq!(cut, "▶ 0:00 / 1:00  vol …");
        assert_eq!(cut.chars().filter_map(char::width).sum::<usize>(), 20);
        assert_eq!(within("▶ 東京 1:00", 6), "▶ 東…");
    }
}
