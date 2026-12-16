use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, SystemTime},
};

use resonate_core::{
    CivilDate, Frames, MediaLocation, PlaylistId, SECONDS_PER_DAY, TrackId, seconds_since_the_epoch,
};
use resonate_engine::{
    Asleep, LISTED_APART_BY, MediaInfo, PlaybackState, PlayerState, QueueItem, RepeatMode,
    StreamDigest, TagSet, Until,
};
use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use crate::{
    fitted::{LYRICS_BYTES_AT_MOST, field, fitted},
    host::Heard,
};

pub(crate) const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
const NO_PLAYLIST: &str = "/org/resonate/playlist/none";
const TRACK_PREFIX: &str = "/org/resonate/track/";
const PLAYLIST_PREFIX: &str = "/org/resonate/playlist/";

const MICROS_PER_SECOND: u128 = 1_000_000;
const SECONDS_PER_HOUR: i64 = 3_600;
const SECONDS_PER_MINUTE: i64 = 60;

pub(crate) fn track_path(track: TrackId) -> OwnedObjectPath {
    let path = format!("{TRACK_PREFIX}{}", track.get());
    ObjectPath::try_from(path).map_or_else(
        |_| no_track(),
        |path| OwnedObjectPath::from(path.to_owned()),
    )
}

pub(crate) fn track_of(path: &str) -> Option<TrackId> {
    TrackId::new(path.strip_prefix(TRACK_PREFIX)?.parse().ok()?).ok()
}

pub(crate) fn no_track() -> OwnedObjectPath {
    ObjectPath::from_static_str_unchecked(NO_TRACK).into()
}

pub(crate) fn playlist_path(playlist: PlaylistId) -> OwnedObjectPath {
    let path = format!("{PLAYLIST_PREFIX}{}", playlist.get());
    ObjectPath::try_from(path).map_or_else(
        |_| no_playlist(),
        |path| OwnedObjectPath::from(path.to_owned()),
    )
}

pub(crate) fn playlist_of(path: &str) -> Option<PlaylistId> {
    PlaylistId::new(path.strip_prefix(PLAYLIST_PREFIX)?.parse().ok()?).ok()
}

pub(crate) fn no_playlist() -> OwnedObjectPath {
    ObjectPath::from_static_str_unchecked(NO_PLAYLIST).into()
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

impl PlaybackStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }

    pub fn read(status: &str) -> Option<Self> {
        [Self::Playing, Self::Paused, Self::Stopped]
            .into_iter()
            .find(|candidate| candidate.as_str() == status)
    }
}

impl From<PlaybackState> for PlaybackStatus {
    fn from(playback: PlaybackState) -> Self {
        match playback {
            PlaybackState::Playing | PlaybackState::Buffering => Self::Playing,
            PlaybackState::Paused => Self::Paused,
            PlaybackState::Idle | PlaybackState::Stopped => Self::Stopped,
        }
    }
}

pub(crate) const fn sounding(playback: PlaybackState) -> bool {
    matches!(playback, PlaybackState::Playing | PlaybackState::Buffering)
}

pub(crate) fn playing_digest<'a>(
    state: &PlayerState,
    digest: Option<&'a Arc<StreamDigest>>,
) -> Option<&'a StreamDigest> {
    let current = state.current?;
    digest
        .filter(|digest| digest.track == current.id)
        .map(Arc::as_ref)
}

pub(crate) fn loop_status(repeat: RepeatMode) -> &'static str {
    match repeat {
        RepeatMode::Off => "None",
        RepeatMode::Track => "Track",
        RepeatMode::Queue => "Playlist",
    }
}

pub(crate) fn repeat_mode(status: &str) -> Option<RepeatMode> {
    match status {
        "None" => Some(RepeatMode::Off),
        "Track" => Some(RepeatMode::Track),
        "Playlist" => Some(RepeatMode::Queue),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum SleepMode {
    Off,
    After,
    EndOfTrack,
    EndOfQueue,
}

impl SleepMode {
    pub(crate) const ALL: [Self; 4] = [Self::Off, Self::After, Self::EndOfTrack, Self::EndOfQueue];

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::After => "after",
            Self::EndOfTrack => "end-of-track",
            Self::EndOfQueue => "end-of-queue",
        }
    }

    pub(crate) fn read(mode: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| candidate.as_str() == mode)
    }

    pub(crate) const fn of(until: Until) -> Self {
        match until {
            Until::After(_) => Self::After,
            Until::EndOfTrack => Self::EndOfTrack,
            Until::EndOfQueue => Self::EndOfQueue,
        }
    }

    pub(crate) const fn until(self, seconds: u64) -> Option<Until> {
        match self {
            Self::Off => None,
            Self::After => Some(Until::After(Duration::from_secs(seconds))),
            Self::EndOfTrack => Some(Until::EndOfTrack),
            Self::EndOfQueue => Some(Until::EndOfQueue),
        }
    }

    pub(crate) fn every_one() -> String {
        Self::ALL
            .into_iter()
            .map(Self::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub(crate) type Sleep = (String, u64);

pub(crate) fn sleep_status(asleep: Option<Asleep>) -> Sleep {
    let Some(asleep) = asleep else {
        return (SleepMode::Off.as_str().to_owned(), 0);
    };

    (
        SleepMode::of(asleep.until).as_str().to_owned(),
        asleep.left.map_or(0, |left| left.as_secs()),
    )
}

pub(crate) fn sleep_asked(until: Option<Until>) -> Sleep {
    sleep_status(until.map(|until| Asleep {
        until,
        left: what_is_left(until),
    }))
}

pub(crate) fn sleep_timer(mode: &str, seconds: u64) -> Option<Asleep> {
    let until = SleepMode::read(mode)?.until(seconds)?;

    Some(Asleep {
        until,
        left: what_is_left(until),
    })
}

const fn what_is_left(until: Until) -> Option<Duration> {
    match until {
        Until::After(left) => Some(left),
        Until::EndOfTrack | Until::EndOfQueue => None,
    }
}

pub(crate) fn micros(frames: Frames, rate: u32) -> i64 {
    let rate = u128::from(rate.max(1));
    let micros = u128::from(frames.get()) * MICROS_PER_SECOND / rate;
    i64::try_from(micros).unwrap_or(i64::MAX)
}

pub(crate) fn frames(micros: u64, rate: u32) -> Frames {
    let micros = u128::from(micros);
    let rate = u128::from(rate.max(1));
    Frames(u64::try_from(micros * rate / MICROS_PER_SECOND).unwrap_or(u64::MAX))
}

pub(crate) fn metadata(
    state: &PlayerState,
    digest: Option<&Arc<StreamDigest>>,
    art: Option<String>,
    heard: Option<Heard>,
) -> HashMap<String, OwnedVariant> {
    let mut fields = HashMap::new();
    let Some(current) = state.current else {
        insert(&mut fields, "mpris:trackid", no_track().into_inner());
        return fields;
    };

    insert(
        &mut fields,
        "mpris:trackid",
        track_path(current.id).into_inner(),
    );

    if let Some(duration) = current.duration {
        insert(
            &mut fields,
            "mpris:length",
            micros(duration, current.source.rate.hz()),
        );
    }

    absorb_plays(&mut fields, heard);

    let Some(digest) = playing_digest(state, digest) else {
        return fields;
    };

    insert(
        &mut fields,
        "xesam:url",
        digest.location.to_uri_within(digest.span),
    );

    if let Some(art) = art {
        insert(&mut fields, "mpris:artUrl", art);
    }

    title_by_file(&mut fields, &digest.location);
    absorb_tags(&mut fields, &digest.info.tags);
    fields
}

fn title_by_file(fields: &mut HashMap<String, OwnedVariant>, location: &MediaLocation) {
    if let Some(stem) = location.stem() {
        insert(fields, "xesam:title", field(&stem));
    }
}

pub(crate) fn queued_metadata(
    item: &QueueItem,
    state: &PlayerState,
    digest: Option<&Arc<StreamDigest>>,
    media: Option<&MediaInfo>,
    art: Option<String>,
    heard: Option<Heard>,
) -> HashMap<String, OwnedVariant> {
    if state.current.is_some_and(|current| current.id == item.id) {
        return metadata(state, digest, art, heard);
    }

    let mut fields = HashMap::new();

    insert(
        &mut fields,
        "mpris:trackid",
        track_path(item.id).into_inner(),
    );
    insert(
        &mut fields,
        "xesam:url",
        item.location.to_uri_within(item.span),
    );
    title_by_file(&mut fields, &item.location);
    absorb_plays(&mut fields, heard);

    if let Some(art) = art {
        insert(&mut fields, "mpris:artUrl", art);
    }

    let Some(media) = media else {
        return fields;
    };

    if let Some(duration) = media.duration {
        insert(
            &mut fields,
            "mpris:length",
            micros(duration, media.spec.rate.hz()),
        );
    }

    absorb_tags(&mut fields, &media.tags);
    fields
}

pub(crate) fn unlisted_metadata(asked: &OwnedObjectPath) -> HashMap<String, OwnedVariant> {
    let mut fields = HashMap::new();

    insert(&mut fields, "mpris:trackid", asked.clone().into_inner());
    fields
}

fn absorb_plays(fields: &mut HashMap<String, OwnedVariant>, heard: Option<Heard>) {
    let Some(heard) = heard else {
        return;
    };

    insert(
        fields,
        "xesam:useCount",
        i32::try_from(heard.plays).unwrap_or(i32::MAX),
    );

    if let Some(played) = heard.played {
        insert(fields, "xesam:lastUsed", utc_stamp(played));
    }

    insert(
        fields,
        "xesam:userRating",
        if heard.favourite {
            FAVOURITE_RATING
        } else {
            UNRATED
        },
    );
}

const FAVOURITE_RATING: f64 = 1.0;
const UNRATED: f64 = 0.0;
const LEAST_MONTH: u32 = 1;
const MOST_MONTH: u32 = 12;
const LEAST_DAY: u32 = 1;
const MOST_DAY: u32 = 31;

fn listed(names: &str) -> Vec<String> {
    field(names)
        .split(LISTED_APART_BY)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn exists(year: u32, month: u32, day: u32) -> bool {
    let date = CivilDate {
        year: i64::from(year),
        month: i64::from(month),
        day: i64::from(day),
    };
    date.day_since_the_epoch().map(CivilDate::of_day) == Some(date)
}

pub(crate) fn iso_8601(date: &str) -> Option<String> {
    let date = date.trim();
    let digits = |from: usize, to: usize| -> Option<u32> {
        let run = date.get(from..to)?;
        run.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| run.parse().ok())
            .flatten()
    };
    let year = digits(0, 4)?;
    let rest = date.get(4..).unwrap_or_default();
    let parted = rest.starts_with(['-', '.', '/']);
    let at = |field: usize| if parted { 5 + 3 * field } else { 4 + 2 * field };

    let month = digits(at(0), at(0) + 2).filter(|month| (LEAST_MONTH..=MOST_MONTH).contains(month));
    let day = month
        .and_then(|month| Some((month, digits(at(1), at(1) + 2)?)))
        .filter(|(month, day)| (LEAST_DAY..=MOST_DAY).contains(day) && exists(year, *month, *day))
        .map(|(_, day)| day);
    Some(format!(
        "{year:04}-{:02}-{:02}T00:00:00Z",
        month.unwrap_or(LEAST_MONTH),
        day.unwrap_or(LEAST_DAY)
    ))
}

pub fn utc_stamp(at: SystemTime) -> String {
    let seconds = seconds_since_the_epoch(at);
    let date = CivilDate::of_day(seconds.div_euclid(SECONDS_PER_DAY));
    let time_of_day = seconds.rem_euclid(SECONDS_PER_DAY);
    let hour = time_of_day / SECONDS_PER_HOUR;
    let minute = time_of_day % SECONDS_PER_HOUR / SECONDS_PER_MINUTE;
    let second = time_of_day % SECONDS_PER_MINUTE;

    format!(
        "{:04}-{:02}-{:02}T{hour:02}:{minute:02}:{second:02}Z",
        date.year, date.month, date.day
    )
}

fn absorb_tags(fields: &mut HashMap<String, OwnedVariant>, tags: &TagSet) {
    if let Some(title) = tags.title.as_deref() {
        insert(fields, "xesam:title", field(title));
    }

    if let Some(artist) = tags.artist.as_deref() {
        insert(fields, "xesam:artist", listed(artist));
    }

    if let Some(album) = tags.album.as_deref() {
        insert(fields, "xesam:album", field(album));
    }

    if let Some(album_artist) = tags.album_artist.as_deref() {
        insert(fields, "xesam:albumArtist", listed(album_artist));
    }

    if let Some(genre) = tags.genre.as_deref() {
        insert(fields, "xesam:genre", listed(genre));
    }

    if let Some(created) = tags.date.as_deref().and_then(iso_8601) {
        insert(fields, "xesam:contentCreated", created);
    }

    if let Some(lyrics) = tags.lyrics.as_deref() {
        insert(
            fields,
            "xesam:asText",
            fitted(lyrics, LYRICS_BYTES_AT_MOST).into_owned(),
        );
    }

    if let Some(track) = tags
        .track_number
        .and_then(|value| i32::try_from(value).ok())
    {
        insert(fields, "xesam:trackNumber", track);
    }

    if let Some(disc) = tags.disc_number.and_then(|value| i32::try_from(value).ok()) {
        insert(fields, "xesam:discNumber", disc);
    }

    if let Some(composer) = tags.credits.composer.as_deref() {
        insert(fields, "xesam:composer", listed(composer));
    }

    if let Some(lyricist) = tags.credits.lyricist.as_deref() {
        insert(fields, "xesam:lyricist", listed(lyricist));
    }

    if let Some(comment) = tags.comment.as_deref() {
        insert(fields, "xesam:comment", vec![field(comment)]);
    }

    if let Some(beats) = tags
        .beats_per_minute
        .and_then(|value| i32::try_from(value).ok())
    {
        insert(fields, "xesam:audioBPM", beats);
    }
}

fn insert<'a, T: Into<Variant<'a>>>(
    fields: &mut HashMap<String, OwnedVariant>,
    key: &str,
    value: T,
) {
    let value: Variant<'a> = value.into();
    match OwnedVariant::try_from(value) {
        Ok(owned) => {
            fields.insert(key.to_owned(), owned);
        }

        Err(error) => tracing::debug!(%error, key, "a metadata field would not convert"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    #[test]
    fn a_date_is_offered_as_iso_8601_to_the_precision_it_was_written_and_nonsense_as_nothing() {
        assert_eq!(iso_8601("1971").as_deref(), Some("1971-01-01T00:00:00Z"));
        assert_eq!(iso_8601("1971-10").as_deref(), Some("1971-10-01T00:00:00Z"));
        assert_eq!(
            iso_8601("1971-10-30").as_deref(),
            Some("1971-10-30T00:00:00Z")
        );
        assert_eq!(
            iso_8601("19711030").as_deref(),
            Some("1971-10-30T00:00:00Z")
        );
        assert_eq!(
            iso_8601("1971.10.30 12:00").as_deref(),
            Some("1971-10-30T00:00:00Z")
        );
        assert_eq!(
            iso_8601("1971-13-40").as_deref(),
            Some("1971-01-01T00:00:00Z")
        );
        assert_eq!(iso_8601("Oct 1971"), None);
    }

    #[test]
    fn a_day_the_month_does_not_have_falls_to_the_first_and_a_leap_day_stands() {
        assert_eq!(
            iso_8601("2021-02-30").as_deref(),
            Some("2021-02-01T00:00:00Z")
        );
        assert_eq!(
            iso_8601("2021-04-31").as_deref(),
            Some("2021-04-01T00:00:00Z")
        );
        assert_eq!(
            iso_8601("2021-02-29").as_deref(),
            Some("2021-02-01T00:00:00Z")
        );
        assert_eq!(
            iso_8601("2020-02-29").as_deref(),
            Some("2020-02-29T00:00:00Z")
        );
        assert_eq!(
            iso_8601("1900-02-29").as_deref(),
            Some("1900-02-01T00:00:00Z")
        );
        assert_eq!(
            iso_8601("2000-02-29").as_deref(),
            Some("2000-02-29T00:00:00Z")
        );
        assert_eq!(iso_8601(""), None);
    }

    #[test]
    fn names_a_tag_lists_apart_are_offered_apart() {
        assert_eq!(listed("Ada; Ben"), vec!["Ada", "Ben"]);
        assert_eq!(listed("Simon & Garfunkel"), vec!["Simon & Garfunkel"]);
    }

    fn at(seconds: i64) -> SystemTime {
        let magnitude = Duration::from_secs(seconds.unsigned_abs());
        if seconds < 0 {
            UNIX_EPOCH - magnitude
        } else {
            UNIX_EPOCH + magnitude
        }
    }

    fn count(fields: &HashMap<String, OwnedVariant>, key: &str) -> Option<i32> {
        i32::try_from(fields.get(key)?.try_clone().ok()?).ok()
    }

    fn reads(fields: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
        String::try_from(fields.get(key)?.try_clone().ok()?).ok()
    }

    #[test]
    fn a_position_converts_to_microseconds_and_back_without_drifting() {
        for (frames, rate) in [(44_100_u64, 44_100), (0, 48_000), (96_000, 96_000)] {
            let micros = micros(Frames(frames), rate);

            assert_eq!(super::frames(micros.unsigned_abs(), rate), Frames(frames));
        }

        assert_eq!(micros(Frames(44_100), 44_100), 1_000_000);
    }

    #[test]
    fn every_loop_status_the_spec_names_maps_both_ways() {
        for repeat in [RepeatMode::Off, RepeatMode::Track, RepeatMode::Queue] {
            assert_eq!(repeat_mode(loop_status(repeat)), Some(repeat));
        }

        assert_eq!(repeat_mode("Sideways"), None);
    }

    #[test]
    fn every_sleep_mode_this_build_names_maps_both_ways() {
        for until in [
            Until::After(Duration::from_secs(900)),
            Until::EndOfTrack,
            Until::EndOfQueue,
        ] {
            let (mode, seconds) = sleep_asked(Some(until));

            assert_eq!(
                sleep_timer(&mode, seconds).map(|asleep| asleep.until),
                Some(until)
            );
        }
    }

    #[test]
    fn a_timer_nobody_set_reads_as_off_and_reads_back_as_nothing() {
        assert_eq!(sleep_status(None), ("off".to_owned(), 0));
        assert_eq!(sleep_asked(None), ("off".to_owned(), 0));
        assert_eq!(sleep_timer("off", 0), None);
        assert_eq!(sleep_timer("tomorrow", 0), None);
    }

    #[test]
    fn a_timer_with_no_clock_behind_it_has_no_seconds_left_to_say() {
        let asleep = Asleep {
            until: Until::EndOfQueue,
            left: None,
        };

        assert_eq!(sleep_status(Some(asleep)), ("end-of-queue".to_owned(), 0));
    }

    #[test]
    fn buffering_reads_as_playing_rather_than_as_a_state_of_its_own() {
        assert_eq!(
            PlaybackStatus::from(PlaybackState::Buffering),
            PlaybackStatus::Playing
        );
        assert_eq!(
            PlaybackStatus::from(PlaybackState::Playing),
            PlaybackStatus::Playing
        );
        assert_eq!(
            PlaybackStatus::from(PlaybackState::Paused),
            PlaybackStatus::Paused
        );
        assert_eq!(
            PlaybackStatus::from(PlaybackState::Idle),
            PlaybackStatus::Stopped
        );
        assert_eq!(
            PlaybackStatus::from(PlaybackState::Stopped),
            PlaybackStatus::Stopped
        );
    }

    #[test]
    fn a_status_read_back_off_the_bus_is_the_one_that_was_written() {
        for status in [
            PlaybackStatus::Playing,
            PlaybackStatus::Paused,
            PlaybackStatus::Stopped,
        ] {
            assert_eq!(PlaybackStatus::read(status.as_str()), Some(status));
        }

        assert_eq!(PlaybackStatus::read("Sideways"), None);
    }

    #[test]
    fn what_the_bus_calls_playing_is_what_the_desktop_is_told_there_is_sound_for() {
        for playback in [
            PlaybackState::Idle,
            PlaybackState::Buffering,
            PlaybackState::Playing,
            PlaybackState::Paused,
            PlaybackState::Stopped,
        ] {
            assert_eq!(
                sounding(playback),
                PlaybackStatus::from(playback) == PlaybackStatus::Playing
            );
        }
    }

    #[test]
    fn a_track_path_read_back_names_the_track_it_was_built_from() {
        let track = TrackId::new(7).expect("7 is non-zero");

        assert_eq!(track_of(track_path(track).as_str()), Some(track));
        assert_eq!(track_of(no_track().as_str()), None);
        assert_eq!(track_of("/org/resonate/track/0"), None);
        assert_eq!(track_of("/org/resonate/track/x"), None);
    }

    #[test]
    fn a_playlist_path_read_back_names_the_playlist_it_was_built_from() {
        let playlist = PlaylistId::new(4).expect("4 is non-zero");

        assert_eq!(
            playlist_of(playlist_path(playlist).as_str()),
            Some(playlist)
        );
        assert_eq!(playlist_of(no_playlist().as_str()), None);
        assert_eq!(playlist_of("/org/resonate/track/4"), None);
    }

    #[test]
    fn a_queued_track_nothing_has_decoded_still_carries_its_file() {
        let item = QueueItem {
            id: TrackId::new(3).expect("3 is non-zero"),
            location: MediaLocation::local("/music/Example Band/Slow Water.flac"),
            span: None,
        };
        let fields = queued_metadata(&item, &PlayerState::default(), None, None, None, None);

        assert_eq!(
            fields
                .get("xesam:title")
                .and_then(
                    |value| String::try_from(value.try_clone().expect("a cloneable value")).ok()
                ),
            Some("Slow Water".to_owned())
        );
        assert!(fields.contains_key("xesam:url"));
        assert!(fields.contains_key("mpris:trackid"));
    }

    #[test]
    fn a_track_without_a_digest_still_carries_the_id_clients_key_on() {
        let state = PlayerState::default();
        let fields = metadata(&state, None, None, None);

        assert_eq!(fields.len(), 1);
        assert!(fields.contains_key("mpris:trackid"));
    }

    #[test]
    fn a_row_the_catalog_holds_carries_its_count_and_a_row_it_does_not_carries_neither_key() {
        let item = QueueItem {
            id: TrackId::new(3).expect("3 is non-zero"),
            location: MediaLocation::local("/music/Example Band/Slow Water.flac"),
            span: None,
        };
        let state = PlayerState::default();

        let unheard_of = queued_metadata(&item, &state, None, None, None, None);

        assert_eq!(count(&unheard_of, "xesam:useCount"), None);
        assert_eq!(reads(&unheard_of, "xesam:lastUsed"), None);

        let never_played = queued_metadata(
            &item,
            &state,
            None,
            None,
            None,
            Some(Heard {
                plays: 0,
                played: None,
                favourite: false,
            }),
        );

        assert_eq!(count(&never_played, "xesam:useCount"), Some(0));
        assert_eq!(reads(&never_played, "xesam:lastUsed"), None);

        let played = queued_metadata(
            &item,
            &state,
            None,
            None,
            None,
            Some(Heard {
                plays: 7,
                played: Some(at(1_000_000_000)),
                favourite: false,
            }),
        );

        assert_eq!(count(&played, "xesam:useCount"), Some(7));
        assert_eq!(
            reads(&played, "xesam:lastUsed").as_deref(),
            Some("2001-09-09T01:46:40Z")
        );
    }

    #[test]
    fn the_epoch_itself_is_the_first_second_of_nineteen_seventy() {
        assert_eq!(utc_stamp(at(0)), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn a_leap_day_and_the_seconds_either_side_of_it_are_each_their_own_date() {
        assert_eq!(utc_stamp(at(1_709_164_799)), "2024-02-28T23:59:59Z");
        assert_eq!(utc_stamp(at(1_709_164_800)), "2024-02-29T00:00:00Z");
        assert_eq!(utc_stamp(at(1_709_251_199)), "2024-02-29T23:59:59Z");
        assert_eq!(utc_stamp(at(1_709_251_200)), "2024-03-01T00:00:00Z");
    }

    #[test]
    fn a_year_and_a_month_roll_over_on_the_second_after_the_one_that_ends_them() {
        assert_eq!(utc_stamp(at(946_684_799)), "1999-12-31T23:59:59Z");
        assert_eq!(utc_stamp(at(946_684_800)), "2000-01-01T00:00:00Z");
        assert_eq!(utc_stamp(at(1_675_209_599)), "2023-01-31T23:59:59Z");
        assert_eq!(utc_stamp(at(1_675_209_600)), "2023-02-01T00:00:00Z");
    }

    #[test]
    fn a_century_divisible_by_four_hundred_leaps_and_one_that_is_not_does_not() {
        assert_eq!(utc_stamp(at(951_782_400)), "2000-02-29T00:00:00Z");
        assert_eq!(utc_stamp(at(4_107_542_399)), "2100-02-28T23:59:59Z");
        assert_eq!(utc_stamp(at(4_107_542_400)), "2100-03-01T00:00:00Z");
    }

    #[test]
    fn an_instant_before_the_epoch_counts_backwards_rather_than_stopping_at_it() {
        assert_eq!(utc_stamp(at(-1)), "1969-12-31T23:59:59Z");
        assert_eq!(utc_stamp(at(-14_182_940)), "1969-07-20T20:17:40Z");
        assert_eq!(utc_stamp(at(-2_208_988_800)), "1900-01-01T00:00:00Z");
        assert_eq!(utc_stamp(at(-2_203_891_201)), "1900-02-28T23:59:59Z");
        assert_eq!(utc_stamp(at(-2_203_891_200)), "1900-03-01T00:00:00Z");
    }

    #[test]
    fn a_part_of_a_second_before_the_epoch_lands_in_the_second_it_falls_inside() {
        assert_eq!(
            utc_stamp(UNIX_EPOCH - Duration::from_millis(500)),
            "1969-12-31T23:59:59Z"
        );
        assert_eq!(
            utc_stamp(UNIX_EPOCH + Duration::from_millis(500)),
            "1970-01-01T00:00:00Z"
        );
    }

    #[test]
    fn a_round_number_of_seconds_reads_as_the_date_it_is_known_to_be() {
        assert_eq!(utc_stamp(at(1_000_000_000)), "2001-09-09T01:46:40Z");
        assert_eq!(utc_stamp(at(2_000_000_000)), "2033-05-18T03:33:20Z");
        assert_eq!(utc_stamp(at(2_147_483_648)), "2038-01-19T03:14:08Z");
        assert_eq!(utc_stamp(at(4_000_000_000)), "2096-10-02T07:06:40Z");
    }

    #[test]
    #[cfg(unix)]
    fn a_time_further_ahead_than_a_year_has_digits_for_is_answered_rather_than_overflowing() {
        let furthest = UNIX_EPOCH
            .checked_add(Duration::from_secs(i64::MAX.unsigned_abs()))
            .expect("the platform clock reaches the end of a signed count of seconds");

        assert_eq!(utc_stamp(furthest), "292277026596-12-04T15:30:07Z");
    }

    #[test]
    fn every_day_of_a_leap_year_reads_back_as_the_day_it_was_counted_from() {
        let start_of_2024 = 1_704_067_200;
        let mut expected = (1_i64, 1_i64);
        let lengths = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

        for day in 0..366 {
            let stamp = utc_stamp(at(start_of_2024 + day * SECONDS_PER_DAY));

            assert_eq!(
                stamp,
                format!("2024-{:02}-{:02}T00:00:00Z", expected.0, expected.1)
            );

            let length = lengths[expected.0 as usize - 1];

            expected = if expected.1 == length {
                (expected.0 + 1, 1)
            } else {
                (expected.0, expected.1 + 1)
            };
        }

        assert_eq!(expected, (13, 1));
    }
}
