use std::{
    fs,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use resonate_codec::{MediaInfo, ReplayGain, Sources, TagSet, probe, probe_span};
use resonate_core::{FrameSpan, MediaLocation, folded_letters};
use resonate_dsp::ReplayGainMode;

use crate::queue::QueueItem;

pub(crate) const PLACE_AWAITED_AT_MOST: Duration = Duration::from_secs(1);

const PLACES_ASKED_AT_ONCE: usize = 4;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum GainKind {
    Track,
    Album,
}

impl GainKind {
    pub const fn mode(self) -> ReplayGainMode {
        match self {
            Self::Track => ReplayGainMode::Track,
            Self::Album => ReplayGainMode::Album,
        }
    }

    pub fn taken(mode: ReplayGainMode, tags: &ReplayGain) -> Option<Self> {
        let track = tags.track_gain.map(|_| Self::Track);
        let album = tags.album_gain.map(|_| Self::Album);

        match mode {
            ReplayGainMode::Off => None,
            ReplayGainMode::Track | ReplayGainMode::Auto => track.or(album),
            ReplayGainMode::Album => album.or(track),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AlbumPlace {
    release: Option<String>,
    title: String,
    album_artist: Option<String>,
    disc: u32,
    track: u32,
    track_total: Option<u32>,
}

impl AlbumPlace {
    pub(crate) fn of(tags: &TagSet) -> Option<Self> {
        Some(Self {
            release: tags.musicbrainz_album_id.clone(),
            title: folded_letters(tags.album.as_deref()?),
            album_artist: tags.album_artist.as_deref().map(folded_letters),
            disc: tags.disc_number.unwrap_or(1),
            track: tags.track_number?,
            track_total: tags.track_total,
        })
    }

    fn shares_the_album_of(&self, other: &Self) -> bool {
        match (&self.release, &other.release) {
            (Some(ours), Some(theirs)) => ours == theirs,
            _ => self.title == other.title && self.album_artist == other.album_artist,
        }
    }

    pub(crate) fn is_followed_by(&self, later: &Self) -> bool {
        if !self.shares_the_album_of(later) {
            return false;
        }

        let numbered_on = self.track.checked_add(1) == Some(later.track);

        if later.disc == self.disc {
            return numbered_on;
        }

        let opens_the_next_disc =
            later.track == 1 && self.track_total.is_none_or(|total| total == self.track);

        self.disc.checked_add(1) == Some(later.disc) && (numbered_on || opens_the_next_disc)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowKey {
    location: MediaLocation,
    span: Option<FrameSpan>,
}

impl RowKey {
    pub(crate) fn of(item: &QueueItem) -> Self {
        Self {
            location: item.location.clone(),
            span: item.span,
        }
    }

    fn read(&self, sources: &Sources) -> Option<AlbumPlace> {
        let is_something_else_than_a_file = self
            .location
            .as_path()
            .and_then(|path| fs::metadata(path).ok())
            .is_some_and(|metadata| !metadata.is_file());

        if is_something_else_than_a_file {
            return None;
        }

        let probed = match self.span {
            Some(span) => probe_span(sources, &self.location, span),
            None => probe(sources, &self.location),
        };

        match probed {
            Ok(MediaInfo { tags, .. }) => AlbumPlace::of(&tags),

            Err(error) => {
                tracing::debug!(%error, "a neighbouring row's place on its album could not be read");
                None
            }
        }
    }
}

struct Asked {
    row: RowKey,
    since: Instant,
}

pub(crate) struct Places {
    known: Vec<(RowKey, Option<AlbumPlace>)>,
    asked: Vec<Asked>,
    answer: Sender<(RowKey, Option<AlbumPlace>)>,
    answers: Receiver<(RowKey, Option<AlbumPlace>)>,
}

impl Places {
    pub(crate) fn new() -> Self {
        let (answer, answers) = unbounded();

        Self {
            known: Vec::new(),
            asked: Vec::new(),
            answer,
            answers,
        }
    }

    pub(crate) fn answers(&self) -> Option<&Receiver<(RowKey, Option<AlbumPlace>)>> {
        (!self.asked.is_empty()).then_some(&self.answers)
    }

    pub(crate) fn land(&mut self) {
        while let Ok((row, place)) = self.answers.try_recv() {
            self.asked.retain(|asked| asked.row != row);
            self.note(row, place);
        }
    }

    pub(crate) fn note(&mut self, row: RowKey, place: Option<AlbumPlace>) {
        self.known.retain(|(known, _)| *known != row);
        self.known.push((row, place));
    }

    pub(crate) fn keep_only(&mut self, wanted: &[RowKey]) {
        self.known.retain(|(row, _)| wanted.contains(row));
    }

    pub(crate) fn ask(&mut self, row: RowKey, sources: &Arc<Sources>) {
        if self.asked.len() >= PLACES_ASKED_AT_ONCE
            || self.asked.iter().any(|asked| asked.row == row)
            || self.known.iter().any(|(known, _)| *known == row)
        {
            return;
        }

        let sources = Arc::clone(sources);
        let answer = self.answer.clone();
        let asked_of = row.clone();

        let spawned = thread::Builder::new()
            .name("resonate-album-place".into())
            .spawn(move || {
                let place = asked_of.read(&sources);
                let _ = answer.send((asked_of, place));
            });

        match spawned {
            Ok(_) => self.asked.push(Asked {
                row,
                since: Instant::now(),
            }),

            Err(error) => {
                tracing::warn!(%error, "no thread could be started to read a row's album place");
                self.known.push((row, None));
            }
        }
    }

    pub(crate) fn of(&self, row: &RowKey) -> Option<&AlbumPlace> {
        self.known
            .iter()
            .find(|(known, _)| known == row)
            .and_then(|(_, place)| place.as_ref())
    }

    pub(crate) fn awaits(&self, row: &RowKey) -> bool {
        if self.known.iter().any(|(known, _)| known == row) {
            return false;
        }
        self.asked
            .iter()
            .find(|asked| asked.row == *row)
            .map_or(self.asked.len() < PLACES_ASKED_AT_ONCE, |asked| {
                asked.since.elapsed() < PLACE_AWAITED_AT_MOST
            })
    }

    pub(crate) fn due_in(&self) -> Option<Duration> {
        self.asked
            .iter()
            .map(|asked| PLACE_AWAITED_AT_MOST.saturating_sub(asked.since.elapsed()))
            .filter(|left| !left.is_zero())
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(album: &str, disc: Option<u32>, track: u32, total: Option<u32>) -> AlbumPlace {
        let tags = TagSet {
            album: Some(album.to_owned()),
            disc_number: disc,
            track_number: Some(track),
            track_total: total,
            ..TagSet::default()
        };

        AlbumPlace::of(&tags).expect("an album and a number")
    }

    fn song(track: u32) -> AlbumPlace {
        placed("Low Tide", None, track, None)
    }

    #[test]
    fn the_next_number_on_one_album_follows_and_nothing_else_does() {
        assert!(song(3).is_followed_by(&song(4)));
        assert!(!song(3).is_followed_by(&song(5)));
        assert!(!song(3).is_followed_by(&song(2)));
        assert!(!song(3).is_followed_by(&song(3)));
        assert!(!song(3).is_followed_by(&placed("High Water", None, 4, None)));
    }

    #[test]
    fn an_album_spelled_apart_in_case_and_accents_is_one_album() {
        let spelled = placed("Café Låg", None, 1, None);

        assert!(spelled.is_followed_by(&placed("CAFE LAG", None, 2, None)));
    }

    #[test]
    fn the_first_song_of_the_next_disc_follows_the_last_of_the_one_before() {
        let last = placed("Low Tide", Some(1), 12, Some(12));
        let not_last = placed("Low Tide", Some(1), 7, Some(12));
        let opening = placed("Low Tide", Some(2), 1, Some(9));
        let numbered_on = placed("Low Tide", Some(2), 13, None);

        assert!(last.is_followed_by(&opening));
        assert!(!not_last.is_followed_by(&opening));
        assert!(last.is_followed_by(&numbered_on));
        assert!(!last.is_followed_by(&placed("Low Tide", Some(3), 1, None)));
    }

    #[test]
    fn a_release_id_on_both_outranks_their_titles_and_album_artists_tell_namesakes_apart() {
        let released = |album: &str, release: &str, track| {
            let tags = TagSet {
                album: Some(album.to_owned()),
                musicbrainz_album_id: Some(release.to_owned()),
                track_number: Some(track),
                ..TagSet::default()
            };

            AlbumPlace::of(&tags).expect("an album and a number")
        };
        let by = |artist: &str, track| {
            let tags = TagSet {
                album: Some("Greatest Hits".to_owned()),
                album_artist: Some(artist.to_owned()),
                track_number: Some(track),
                ..TagSet::default()
            };

            AlbumPlace::of(&tags).expect("an album and a number")
        };

        assert!(released("Low Tide", "a", 1).is_followed_by(&released("Low Tide (live)", "a", 2)));
        assert!(!released("Low Tide", "a", 1).is_followed_by(&released("Low Tide", "b", 2)));
        assert!(!by("One", 1).is_followed_by(&by("Another", 2)));
    }

    #[test]
    fn a_song_with_no_album_or_no_number_has_no_place() {
        let unnumbered = TagSet {
            album: Some("Low Tide".to_owned()),
            ..TagSet::default()
        };
        let albumless = TagSet {
            track_number: Some(1),
            ..TagSet::default()
        };

        assert_eq!(AlbumPlace::of(&unnumbered), None);
        assert_eq!(AlbumPlace::of(&albumless), None);
    }
}
