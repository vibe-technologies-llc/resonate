use std::{
    cmp::Reverse,
    collections::HashSet,
    iter,
    time::{Duration, SystemTime},
};

use ahash::AHashSet;
use resonate_core::{AlbumId, ArtistId, Isrc, ReleaseTrackId, WantId, titles, words_of_a_name};
use rusqlite::{OptionalExtension as _, Transaction, params};

use crate::{
    AlbumMatch, ArtistMatch, ByArtist, Column, Credit, Error, Issued, Mbid, RecordingMatch,
    RecordingRelease, Release, Result, Search, StoreOp,
    enrich::{self, SOUNDTRACK},
    enriched,
    linked::LENGTHS_AGREE_WITHIN,
    spelt_alike, store,
};

pub const FOUND_ELSEWHERE_AT_MOST: usize = 12;

pub const ALBUMS_FOUND_ELSEWHERE_AT_MOST: usize = 12;

pub(crate) const ALBUM_KINDS: [&str; 2] = [AN_ALBUM, AN_EP];

pub const ARTISTS_FOUND_ELSEWHERE_AT_MOST: usize = 4;

const FEWEST_LETTERS_ASKED_ELSEWHERE: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sung {
    pub query: String,
    pub tracks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Covering {
    pub album: AlbumId,
    pub release: Mbid,
    pub group: Option<Mbid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uncovered<T> {
    pub wanted: T,
    pub covering: Option<Covering>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub recording: Mbid,
    pub title: String,
    pub artist: String,
    pub length: Option<Duration>,
    pub release: Option<RecordingRelease>,
    pub releases: Vec<RecordingRelease>,
    pub performer: Option<Performer>,
    pub isrcs: Vec<Isrc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Performer {
    Held(ArtistId),
    Elsewhere(ArtistFound),
}

impl Found {
    pub fn from(&self, release: &RecordingRelease) -> Self {
        Self {
            release: Some(release.clone()),
            ..self.clone()
        }
    }

    pub fn in_the_order_worth_offering(&self) -> Vec<&RecordingRelease> {
        in_the_order_worth_offering(&self.releases)
    }

    fn answers(&self, words: &[String]) -> bool {
        let named = words_of_names(
            [self.title.as_str(), self.artist.as_str()]
                .into_iter()
                .chain(self.releases.iter().map(|release| release.title.as_str())),
        );
        every_word_begins_one(words, &named)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistFound {
    pub mbid: Mbid,
    pub name: String,
}

pub(crate) fn folded_words_asked(text: &str) -> Vec<String> {
    words_asked(text)
        .iter()
        .flat_map(|word| word.split_whitespace())
        .map(store::folded_letters)
        .filter(|word| !word.is_empty())
        .collect()
}

pub(crate) fn name_words_asked(text: &str) -> Vec<String> {
    words_asked(text)
        .iter()
        .flat_map(|word| words_of_a_name(word))
        .collect()
}

fn words_of_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    names.into_iter().flat_map(words_of_a_name).collect()
}

fn every_word_begins_one(words: &[String], named: &[String]) -> bool {
    words
        .iter()
        .all(|word| named.iter().any(|name| name.starts_with(word.as_str())))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumFound {
    pub group: Mbid,
    pub title: String,
    pub artist: String,
    pub kind: Option<String>,
    pub first_released: Option<String>,
}

impl AlbumMatch {
    fn is_an_album(&self) -> bool {
        self.kind
            .as_deref()
            .is_some_and(|kind| ALBUM_KINDS.contains(&kind))
            && self
                .secondary
                .iter()
                .all(|secondary| secondary == SOUNDTRACK)
    }

    fn answers(&self, words: &[String]) -> bool {
        answered_by_name(&self.title, &self.credited_as(), words)
    }
}

pub(crate) fn answered_by_names<'a>(
    names: impl IntoIterator<Item = &'a str>,
    words: &[String],
) -> bool {
    every_word_begins_one(words, &words_of_names(names))
}

fn answered_by_name(title: &str, artist: &str, words: &[String]) -> bool {
    answered_by_names([title, artist], words)
}

pub(crate) fn albums_kept_named_by(kept: Vec<AlbumFound>, text: &str) -> Vec<AlbumFound> {
    let words = name_words_asked(text);

    if words.is_empty() {
        return Vec::new();
    }

    let mut seen = AHashSet::new();
    kept.into_iter()
        .filter(|album| answered_by_name(&album.title, &album.artist, &words))
        .filter(|album| {
            seen.insert((
                store::folded_letters(&album.title),
                store::folded_letters(&album.artist),
            ))
        })
        .take(ALBUMS_FOUND_ELSEWHERE_AT_MOST)
        .collect()
}

pub(crate) fn albums_named_by(matches: &[AlbumMatch], text: &str) -> Vec<AlbumFound> {
    let words = name_words_asked(text);

    if words.is_empty() {
        return Vec::new();
    }

    let mut seen = AHashSet::new();
    let mut named = Vec::new();

    for matched in matches {
        if !matched.is_an_album() || !matched.answers(&words) {
            continue;
        }

        let artist = matched.credited_as();
        let key = (
            store::folded_letters(&matched.title),
            store::folded_letters(&artist),
        );

        if !seen.insert(key) {
            continue;
        }

        named.push(AlbumFound {
            group: matched.group.clone(),
            title: matched.title.clone(),
            artist,
            kind: matched.kind.clone(),
            first_released: matched.first_released.clone(),
        });
    }

    named
}

struct CreditedOn<'a> {
    found: ArtistFound,
    recordings: HashSet<&'a Mbid>,
    releases: usize,
    first: usize,
}

pub(crate) fn artists_named_by(
    named: &[ArtistMatch],
    credited: &[RecordingMatch],
    text: &str,
) -> Vec<ArtistFound> {
    let words = name_words_asked(text);

    if words.is_empty() {
        return Vec::new();
    }

    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    artists_answering(named, &words)
        .into_iter()
        .chain(artists_credited(credited, &words))
        .filter(|found| {
            ids.insert(found.mbid.clone()) && names.insert(store::folded_letters(&found.name))
        })
        .collect()
}

fn artists_answering(named: &[ArtistMatch], words: &[String]) -> Vec<ArtistFound> {
    let mut answering: Vec<&ArtistMatch> = named
        .iter()
        .filter(|matched| {
            iter::once(&matched.name)
                .chain(&matched.aliases)
                .any(|spelt| every_word_begins_one(words, &words_of_a_name(spelt)))
        })
        .collect();

    answering.sort_by_key(|matched| Reverse(matched.score));
    answering
        .into_iter()
        .map(|matched| ArtistFound {
            mbid: matched.mbid.clone(),
            name: matched.name.clone(),
        })
        .collect()
}

fn artists_credited(matches: &[RecordingMatch], words: &[String]) -> Vec<ArtistFound> {
    let mut credited: Vec<CreditedOn<'_>> = Vec::new();

    for (place, matched) in matches.iter().enumerate() {
        for credit in &matched.credit {
            let Some(mbid) = &credit.mbid else {
                continue;
            };

            if !every_word_begins_one(words, &words_of_a_name(&credit.name)) {
                continue;
            }

            let at = match credited.iter().position(|seen| seen.found.mbid == *mbid) {
                Some(at) => at,

                None => {
                    credited.push(CreditedOn {
                        found: ArtistFound {
                            mbid: mbid.clone(),
                            name: credit.name.clone(),
                        },
                        recordings: HashSet::new(),
                        releases: 0,
                        first: place,
                    });
                    credited.len() - 1
                }
            };
            let on = &mut credited[at];

            if on.recordings.insert(&matched.recording) {
                on.releases += matched.releases.len();
            }
        }
    }

    credited.sort_by_key(|on| (Reverse(on.releases), on.first));
    credited.into_iter().map(|on| on.found).collect()
}

pub(crate) fn artist_of_found(tx: &Transaction<'_>, found: &ArtistFound) -> Result<ArtistId> {
    let id = store::artist_named(tx, &found.name, Some(&found.mbid))?;

    tx.execute(
        "UPDATE artists SET found_elsewhere = ?2
          WHERE id = ?1
            AND found_elsewhere IS NULL
            AND id NOT IN (SELECT artist_id FROM tracks WHERE artist_id IS NOT NULL)
            AND id NOT IN (SELECT artist_id FROM albums WHERE artist_id IS NOT NULL)
            AND id NOT IN (SELECT artist_id FROM track_credits)",
        params![id, store::to_nanos(SystemTime::now())],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;

    Ok(ArtistId::new(id as u64)?)
}

pub fn in_the_order_worth_offering(releases: &[RecordingRelease]) -> Vec<&RecordingRelease> {
    let mut offered: Vec<&RecordingRelease> = releases.iter().collect();

    offered.sort_by_key(|release| worth(release));
    offered
}

fn worth(release: &RecordingRelease) -> (Standing, Meant, bool, String) {
    (
        standing_of(&release.issued),
        meant_as(&release.issued),
        release.date.is_none(),
        release.date.clone().unwrap_or_default(),
    )
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct SongsAsked {
    pub words: String,
    pub typed: String,
    pub by: Option<ByArtist>,
}

pub(crate) fn words_asked(text: &str) -> Vec<String> {
    match ByArtist::read(text) {
        Some(by) => words_typed(&by.words()),
        None => words_typed(text),
    }
}

fn words_typed(text: &str) -> Vec<String> {
    Search::read(text)
        .clauses
        .iter()
        .filter_map(|clause| clause.lone_word())
        .filter(|word| {
            word.column.is_none_or(|column| {
                matches!(column, Column::Title | Column::Artist | Column::Album)
            })
        })
        .map(|word| word.text.clone())
        .filter(|word| !word.trim().is_empty())
        .collect()
}

pub fn asks_elsewhere(text: &str) -> bool {
    songs_asked(text).is_some()
}

pub fn songs_asked(text: &str) -> Option<SongsAsked> {
    let words = words_asked(text);
    let letters = words
        .iter()
        .flat_map(|word| word.chars())
        .filter(|letter| letter.is_alphanumeric())
        .count();
    let lowered = |words: &str| {
        words
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" ")
    };

    (letters >= FEWEST_LETTERS_ASKED_ELSEWHERE).then(|| SongsAsked {
        words: lowered(&words.join(" ")),
        typed: lowered(&words_typed(text).join(" ")),
        by: ByArtist::read(text).map(|by| ByArtist {
            title: lowered(&by.title),
            artist: lowered(&by.artist),
        }),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Likeness {
    Same,
    Spelt,
    Within,
    Apart,
}

fn letters_of(text: &str) -> String {
    store::folded_letters(text)
        .chars()
        .filter(|letter| letter.is_alphanumeric())
        .collect()
}

fn likeness(typed: &str, named: &str) -> Likeness {
    if typed.is_empty() || named.is_empty() {
        return Likeness::Apart;
    }

    if typed == named {
        return Likeness::Same;
    }

    if named.contains(typed) || typed.contains(named) {
        return Likeness::Within;
    }

    Likeness::Apart
}

pub fn weighed_for(asked: &SongsAsked, matches: Vec<RecordingMatch>) -> Vec<RecordingMatch> {
    let Some(by) = &asked.by else {
        return matches;
    };

    if !matches.iter().any(|matched| by.answered_by(matched)) {
        return matches;
    }

    let artist = letters_of(&by.artist);
    let title = letters_of(&by.title);
    let as_credited = |matched: &RecordingMatch| {
        let likeness = std::iter::once(matched.credited_as())
            .chain(matched.credit.iter().map(|credit| credit.name.clone()))
            .map(|name| likeness(&artist, &letters_of(&name)))
            .min()
            .unwrap_or(Likeness::Apart);
        match likeness > Likeness::Spelt && by.credits(matched) {
            true => Likeness::Spelt,
            false => likeness,
        }
    };
    let as_titled = |matched: &RecordingMatch| likeness(&title, &letters_of(&matched.title));

    let nearest_artist = matches.iter().map(as_credited).min();
    let mut kept: Vec<RecordingMatch> = matches
        .into_iter()
        .filter(|matched| Some(as_credited(matched)) == nearest_artist)
        .collect();

    let nearest_title = kept.iter().map(as_titled).min();

    if nearest_title.is_some_and(|nearest| nearest < Likeness::Apart) {
        kept.retain(|matched| as_titled(matched) < Likeness::Apart);
        kept.sort_by_key(as_titled);
    }

    kept
}

pub fn still_answering(found: &[Found], text: &str) -> Vec<Found> {
    let words = name_words_asked(text);

    if words.is_empty() {
        return Vec::new();
    }

    found
        .iter()
        .filter(|found| found.answers(&words))
        .cloned()
        .collect()
}

pub fn albums_still_answering(albums: &[AlbumFound], text: &str) -> Vec<AlbumFound> {
    let words = name_words_asked(text);

    if words.is_empty() {
        return Vec::new();
    }

    albums
        .iter()
        .filter(|album| answered_by_name(&album.title, &album.artist, &words))
        .cloned()
        .collect()
}

pub fn artists_still_answering(artists: &[ArtistFound], text: &str) -> Vec<ArtistFound> {
    let words = name_words_asked(text);

    if words.is_empty() {
        return Vec::new();
    }

    artists
        .iter()
        .filter(|artist| answered_by_name("", &artist.name, &words))
        .cloned()
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Coded {
    ByAnIsrc,
    Uncoded,
}

fn is_worth_offering(matched: &RecordingMatch) -> bool {
    let issued_officially = matched
        .releases
        .iter()
        .any(|release| standing_of(&release.issued) != Standing::Otherwise);
    matched.releases.is_empty() || issued_officially || !matched.isrcs.is_empty()
}

fn the_take_worth_offering(
    matched: &RecordingMatch,
) -> (titles::Rating, Coded, Standing, Meant, Reverse<usize>) {
    let coded = match matched.isrcs.is_empty() {
        true => Coded::Uncoded,
        false => Coded::ByAnIsrc,
    };
    let (standing, meant) = matched
        .releases
        .iter()
        .map(|release| (standing_of(&release.issued), meant_as(&release.issued)))
        .min()
        .unwrap_or((Standing::Otherwise, Meant::Otherwise));
    (
        titles::rating_in_the_title(&matched.title),
        coded,
        standing,
        meant,
        Reverse(matched.releases.len()),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Named,
    SpeltTitle,
    Answered,
    Partly,
}

fn word_answers(word: &str, named: &[String]) -> bool {
    named
        .iter()
        .any(|name| name.starts_with(word) || spelt_alike(word, name))
}

fn same_words(one: &[String], other: &[String]) -> bool {
    let mut one = one.to_vec();
    let mut other = other.to_vec();

    one.sort_unstable();
    other.sort_unstable();
    one == other || one.concat() == other.concat()
}

fn fit_of(matched: &RecordingMatch, asked: &SongsAsked) -> Fit {
    let titled = words_of_a_name(titles::without_guests(titles::without_its_rating(
        &matched.title,
    )));

    if let Some(by) = &asked.by
        && by.answered_by(matched)
    {
        return title_fit(&titled, &words_of_a_name(&by.title));
    }

    let words = words_of_a_name(&asked.typed);
    let credited = words_of_a_name(&matched.credited_as());
    let named: Vec<String> = titled.iter().chain(&credited).cloned().collect();

    if !words.is_empty() && is_by_the_artist_named(matched, &credited, &words) {
        return Fit::Named;
    }

    if !words.is_empty() {
        let fit = std::iter::once(titled.clone())
            .chain(std::iter::once(named.clone()))
            .chain(matched.credit.iter().map(|credit| {
                titled
                    .iter()
                    .cloned()
                    .chain(words_of_a_name(&credit.name))
                    .collect()
            }))
            .map(|named| title_fit(&named, &words))
            .min()
            .unwrap_or(Fit::Partly);

        if fit < Fit::Answered {
            return fit;
        }
    }
    match !words.is_empty() && words.iter().all(|word| word_answers(word, &named)) {
        true => Fit::Answered,
        false => Fit::Partly,
    }
}

fn is_by_the_artist_named(matched: &RecordingMatch, credited: &[String], typed: &[String]) -> bool {
    same_words(credited, typed)
        || matched
            .credit
            .iter()
            .any(|credit| same_words(&words_of_a_name(&credit.name), typed))
}

fn title_fit(named: &[String], typed: &[String]) -> Fit {
    if same_words(named, typed) {
        Fit::Named
    } else if named.len() == typed.len()
        && typed
            .iter()
            .all(|word| named.iter().any(|name| spelt_alike(word, name)))
    {
        Fit::SpeltTitle
    } else {
        Fit::Answered
    }
}

fn codes_alike(offered: &RecordingMatch, takes: &[RecordingMatch]) -> Vec<Isrc> {
    let lasts_alike = |take: &RecordingMatch| match (offered.length, take.length) {
        (Some(offered), Some(take)) => offered.abs_diff(take) <= LENGTHS_AGREE_WITHIN,
        _ => take.recording == offered.recording,
    };
    let mut codes: Vec<Isrc> = Vec::new();

    for code in offered.isrcs.iter().chain(
        takes
            .iter()
            .filter(|take| lasts_alike(take))
            .flat_map(|take| &take.isrcs),
    ) {
        if !codes.contains(code) {
            codes.push(code.clone());
        }
    }
    codes
}

struct Takes {
    named: (String, String),
    first: usize,
    same: Vec<RecordingMatch>,
}

pub(crate) fn found_among(
    matches: Vec<RecordingMatch>,
    asked: Option<&SongsAsked>,
    held: impl Fn(&Mbid) -> bool,
) -> Vec<Found> {
    recordings_among(matches, asked, held)
        .into_iter()
        .map(|matched| Found {
            performer: leading_performer(&matched.credit),
            release: meant_release(&matched.releases).cloned(),
            artist: matched.credited_as(),
            releases: matched.releases,
            recording: matched.recording,
            title: matched.title,
            length: matched.length,
            isrcs: matched.isrcs,
        })
        .collect()
}

pub fn ranked_songs(asked: &SongsAsked, matches: Vec<RecordingMatch>) -> Vec<RecordingMatch> {
    recordings_among(weighed_for(asked, matches), Some(asked), |_| false)
}

fn recordings_among(
    matches: Vec<RecordingMatch>,
    asked: Option<&SongsAsked>,
    held: impl Fn(&Mbid) -> bool,
) -> Vec<RecordingMatch> {
    let mut takes: Vec<Takes> = Vec::new();

    for (place, matched) in matches.into_iter().enumerate() {
        if held(&matched.recording) || !is_worth_offering(&matched) {
            continue;
        }

        let named = (
            store::folded_letters(titles::without_its_rating(&matched.title)),
            store::folded_letters(&matched.credited_as()),
        );
        match takes.iter_mut().find(|seen| seen.named == named) {
            Some(seen) => seen.same.push(matched),
            None => takes.push(Takes {
                named,
                first: place,
                same: vec![matched],
            }),
        }
    }

    if let Some(asked) = asked {
        takes.sort_by_cached_key(|takes| {
            let fit = takes
                .same
                .iter()
                .map(|matched| fit_of(matched, asked))
                .min()
                .unwrap_or(Fit::Partly);
            let released_on = takes
                .same
                .iter()
                .flat_map(|matched| matched.releases.iter().map(|release| &release.id))
                .collect::<HashSet<_>>()
                .len();
            (fit, Reverse(released_on), takes.first)
        });
    }

    let mut found = Vec::new();

    for Takes { same, .. } in takes {
        let Some(matched) = same.iter().min_by_key(|take| the_take_worth_offering(take)) else {
            continue;
        };
        let isrcs = codes_alike(matched, &same);
        let matched = matched.clone();

        found.push(RecordingMatch { isrcs, ..matched });

        if found.len() == FOUND_ELSEWHERE_AT_MOST {
            break;
        }
    }

    found
}

fn leading_performer(credit: &[Credit]) -> Option<Performer> {
    credit.iter().find_map(|credit| {
        credit.mbid.clone().map(|mbid| {
            Performer::Elsewhere(ArtistFound {
                mbid,
                name: credit.name.clone(),
            })
        })
    })
}

const AN_ALBUM: &str = "Album";
const AN_EP: &str = "EP";
const A_SINGLE: &str = "Single";
const A_SOUNDTRACK: &str = "Soundtrack";
const OFFICIAL: &str = "Official";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    Official,
    Unstated,
    Otherwise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Meant {
    Album,
    Ep,
    Single,
    Unstated,
    Otherwise,
}

fn standing_of(issued: &Issued) -> Standing {
    match issued.status.as_deref() {
        Some(OFFICIAL) => Standing::Official,
        None => Standing::Unstated,
        Some(_) => Standing::Otherwise,
    }
}

fn meant_as(issued: &Issued) -> Meant {
    let plain = issued.secondary.iter().all(|kind| kind == A_SOUNDTRACK);
    match issued.kind.as_deref() {
        None => Meant::Unstated,
        Some(AN_ALBUM) if plain => Meant::Album,
        Some(AN_EP) if plain => Meant::Ep,
        Some(A_SINGLE) if plain => Meant::Single,
        Some(_) => Meant::Otherwise,
    }
}

pub(crate) fn meant_release(releases: &[RecordingRelease]) -> Option<&RecordingRelease> {
    releases.iter().min_by_key(|release| worth(release))
}

pub(crate) fn album_of_release(
    tx: &Transaction<'_>,
    release: &Release,
    now: SystemTime,
) -> Result<AlbumId> {
    let held: Option<i64> = tx
        .query_row(
            "SELECT id FROM albums WHERE mbid = ?1 ORDER BY id LIMIT 1",
            params![release.id.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    if let Some(held) = held {
        return Ok(AlbumId::new(held as u64)?);
    }

    let credited = release.credited_as();
    let owner = match credited.trim() {
        "" => None,
        named => Some(store::artist_named(
            tx,
            named,
            release
                .credit
                .first()
                .and_then(|credit| credit.mbid.as_ref()),
        )?),
    };
    let id: i64 = tx
        .query_row(
            "INSERT INTO albums (title, artist_id, mbid, found_elsewhere)
             VALUES (?1, ?2, ?3, ?4) RETURNING id",
            params![
                release.title,
                owner,
                release.id.as_str(),
                store::to_nanos(now)
            ],
            |row| row.get(0),
        )
        .map_err(|source| Error::store(StoreOp::Insert, source))?;
    let album = AlbumId::new(id as u64)?;

    enriched::land_release(
        tx,
        album,
        release,
        enrich::Pressing::Fitted(enrich::Fit::Exact),
        now,
    )?;

    Ok(album)
}

pub(crate) fn release_track_of(
    tx: &Transaction<'_>,
    album: AlbumId,
    recording: &Mbid,
) -> Result<Option<ReleaseTrackId>> {
    let row: Option<i64> = tx
        .query_row(
            "SELECT id FROM release_tracks
              WHERE album_id = ?1 AND recording_mbid = ?2
              ORDER BY disc, position LIMIT 1",
            params![album.get() as i64, recording.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    row.map(|row| ReleaseTrackId::new(row as u64).map_err(Error::from))
        .transpose()
}

pub(crate) fn want_in(
    tx: &Transaction<'_>,
    release_track: ReleaseTrackId,
    now: SystemTime,
) -> Result<WantId> {
    let row = release_track.get() as i64;
    let known = tx
        .query_row(
            "SELECT 1 FROM release_tracks WHERE id = ?1",
            params![row],
            |_| Ok(()),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    if known.is_none() {
        return Err(Error::UnknownReleaseTrack(release_track));
    }

    wanted(tx, row, now)?;
    tx.execute(
        "UPDATE wants SET tried = NULL, misses = 0
          WHERE release_track_id = ?1 AND offered IS NULL",
        params![row],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    tx.execute(
        "DELETE FROM refused_offers
          WHERE want_id = (SELECT id FROM wants WHERE release_track_id = ?1)",
        params![row],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;
    tx.execute(
        "DELETE FROM dismissed_missing
          WHERE (album_id, disc, position, folded) IN
                (SELECT album_id, disc, position, folded FROM release_tracks WHERE id = ?1)",
        params![row],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;
    want_of(tx, row)
}

pub(crate) fn rearmed(
    tx: &Transaction<'_>,
    release_track: ReleaseTrackId,
    now: SystemTime,
) -> Result<WantId> {
    let row = release_track.get() as i64;

    wanted(tx, row, now)?;
    tx.execute(
        "UPDATE wants SET offered = NULL, tried = NULL, misses = 0 WHERE release_track_id = ?1",
        params![row],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    want_of(tx, row)
}

pub(crate) fn wanted(tx: &Transaction<'_>, row: i64, now: SystemTime) -> Result<()> {
    tx.execute(
        "INSERT INTO wants (release_track_id, wanted) VALUES (?1, ?2)
         ON CONFLICT(release_track_id) DO NOTHING",
        params![row, store::to_nanos(now)],
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))?;
    Ok(())
}

fn want_of(tx: &Transaction<'_>, row: i64) -> Result<WantId> {
    let id: i64 = tx
        .query_row(
            "SELECT id FROM wants WHERE release_track_id = ?1",
            params![row],
            |row| row.get(0),
        )
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    Ok(WantId::new(id as u64)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Credit;

    const ONE: &str = "83d91898-7763-47d7-b03b-b92132375c47";
    const TWO: &str = "5b11f4ce-a62d-471e-81fc-a69a8278c7da";
    const THREE: &str = "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d";
    const FOUR: &str = "2c4f6a8e-1b3d-4e5f-9a7c-0d2e4f6a8b1c";

    fn mbid(text: &str) -> Mbid {
        Mbid::new(text).expect("a well-formed mbid")
    }

    fn released(id: &str, date: Option<&str>) -> RecordingRelease {
        RecordingRelease {
            id: mbid(id),
            title: format!("release {id}"),
            date: date.map(str::to_owned),
            disc: None,
            position: None,
            issued: Issued::default(),
        }
    }

    fn matched(
        id: &str,
        title: &str,
        artist: &str,
        releases: Vec<RecordingRelease>,
    ) -> RecordingMatch {
        RecordingMatch {
            recording: mbid(id),
            score: 100,
            title: title.to_owned(),
            credit: vec![Credit {
                name: artist.to_owned(),
                joined_by: String::new(),
                mbid: None,
            }],
            length: None,
            isrcs: Vec::new(),
            releases,
        }
    }

    #[test]
    fn only_the_names_a_search_asks_for_are_asked_elsewhere() {
        assert_eq!(words_asked("lantern example"), vec!["lantern", "example"]);
        assert_eq!(
            words_asked("title:lantern artist:\"example band\" year:1971 -live genre:rock"),
            vec!["lantern", "example band"]
        );
        assert!(words_asked("year:1971 is:hires").is_empty());
        assert!(words_asked("lyrics:\"sunlight the fireflies\"").is_empty());
    }

    #[test]
    fn a_search_is_asked_elsewhere_only_once_it_names_enough_to_find() {
        assert!(asks_elsewhere("lantern"));
        assert!(asks_elsewhere("ab c"));
        assert!(!asks_elsewhere("ab"));
        assert!(!asks_elsewhere("year:1971"));
        assert!(!asks_elsewhere(""));
    }

    #[test]
    fn a_song_found_twice_is_offered_once_and_what_the_catalog_holds_not_at_all() {
        let low_tide = || vec![issued(ONE, "1971-10-30", "Album", &[], "Official")];
        let found = found_among(
            vec![
                matched(ONE, "Lantern", "Example Band", low_tide()),
                matched(TWO, "lantern", "Example Band", low_tide()),
                matched(THREE, "Lantern (live)", "Example Band", low_tide()),
            ],
            None,
            |recording| recording.as_str() == THREE,
        );

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].recording.as_str(), ONE);
        assert_eq!(found[0].artist, "Example Band");
    }

    #[test]
    fn a_found_song_is_performed_by_the_first_credited_artist_musicbrainz_identifies() {
        let released = || vec![issued(ONE, "2015-06-15", "Single", &[], "Official")];
        let mut collaboration = matched(ONE, "Lantern Tonight", "Another Band", released());

        collaboration.credit = vec![
            Credit {
                name: "Another Band".to_owned(),
                joined_by: " & ".to_owned(),
                mbid: None,
            },
            Credit {
                name: "Third Band".to_owned(),
                joined_by: String::new(),
                mbid: Some(mbid(TWO)),
            },
        ];

        let unidentified = matched(THREE, "Lantern", "Example Band", released());

        let found = found_among(vec![collaboration, unidentified], None, |_| false);

        assert_eq!(found[0].artist, "Another Band & Third Band");
        assert_eq!(
            found[0].performer,
            Some(Performer::Elsewhere(ArtistFound {
                mbid: mbid(TWO),
                name: "Third Band".to_owned(),
            }))
        );
        assert_eq!(found[1].performer, None);
    }

    fn issued(
        id: &str,
        date: &str,
        kind: &str,
        secondary: &[&str],
        status: &str,
    ) -> RecordingRelease {
        RecordingRelease {
            issued: Issued {
                kind: Some(kind.to_owned()),
                secondary: secondary.iter().map(|&kind| kind.to_owned()).collect(),
                status: Some(status.to_owned()),
            },
            ..released(id, Some(date))
        }
    }

    #[test]
    fn of_a_songs_takes_the_one_coded_and_on_its_album_is_offered_and_one_nobody_can_deliver_is_not()
     {
        const FOUR: &str = "f3bba4cd-8018-468b-902e-bc8f029593e5";
        const FIVE: &str = "a31e069b-1025-4700-971d-c6cfe937e31a";

        let compiled = matched(
            ONE,
            "Teardrop",
            "Another Band",
            vec![issued(ONE, "2001", "Album", &["Compilation"], "Official")],
        );
        let bootlegged = matched(
            TWO,
            "Teardrop (live)",
            "Another Band",
            vec![issued(TWO, "1998", "Album", &["Live"], "Bootleg")],
        );
        let unreleased = matched(THREE, "Angel", "Another Band", Vec::new());
        let mut on_the_album = matched(
            FOUR,
            "Teardrop",
            "Another Band",
            vec![
                issued(FOUR, "2006", "Album", &["Compilation"], "Official"),
                issued(FOUR, "1998-04-20", "Album", &[], "Official"),
            ],
        );

        on_the_album.isrcs = vec![resonate_core::Isrc::new("GBAAA9800322").expect("an isrc")];

        let mut coded_live = matched(
            FIVE,
            "Teardrop (live)",
            "Another Band",
            vec![issued(FIVE, "2006", "Album", &["Live"], "Bootleg")],
        );

        coded_live.isrcs = vec![resonate_core::Isrc::new("GBAAA0600010").expect("an isrc")];

        let found = found_among(
            vec![compiled, bootlegged, unreleased, on_the_album, coded_live],
            None,
            |_| false,
        );

        assert_eq!(
            found
                .iter()
                .map(|found| (found.recording.as_str(), found.title.as_str()))
                .collect::<Vec<_>>(),
            [
                (FOUR, "Teardrop"),
                (THREE, "Angel"),
                (FIVE, "Teardrop (live)")
            ]
        );
    }

    fn numbered(n: usize) -> String {
        format!("{n:08x}-0000-4000-8000-000000000000")
    }

    fn on_releases(n: usize, title: &str, artist: &str, releases: usize) -> RecordingMatch {
        matched(
            &numbered(n),
            title,
            artist,
            (0..releases)
                .map(|release| issued(&numbered(1000 + release), "1999", "Album", &[], "Official"))
                .collect(),
        )
    }

    #[test]
    fn the_original_title_outranks_variants_with_guests_and_a_mistyped_title() {
        let mut original = on_releases(1, "Promiscuous (feat. Timbaland)", "Nelly Furtado", 40);

        original.credit[0].joined_by = " feat. ".to_owned();
        original.credit.push(Credit {
            name: "Timbaland".to_owned(),
            joined_by: String::new(),
            mbid: None,
        });

        let remix = on_releases(2, "Promiscuous (Remix)", "Nelly Furtado", 100);

        for query in [
            "promiscuous",
            "promiscious",
            "nelly furtado promiscuous",
            "promiscious by nelly furtado",
        ] {
            let asked = songs_asked(query).expect("a search");
            let found = found_among(vec![remix.clone(), original.clone()], Some(&asked), |_| {
                false
            });

            assert_eq!(found[0].recording, original.recording, "{query}");
        }

        let original = on_releases(3, "Morning After Dark", "Timbaland", 40);
        let remix = on_releases(4, "Morning After Dark (Remix)", "Timbaland", 100);
        let asked = songs_asked("morning after dark").expect("a search");

        let found = found_among(vec![remix, original.clone()], Some(&asked), |_| false);

        assert_eq!(found[0].recording, original.recording);

        let radio = on_releases(5, "Morning After Dark (Radio Edit)", "Timbaland", 100);
        let found = found_among(vec![radio.clone(), original.clone()], Some(&asked), |_| {
            false
        });

        assert_eq!(found[0].recording, original.recording);

        let asked = songs_asked("morning after dark radio edit").expect("a search");
        let found = found_among(vec![original, radio.clone()], Some(&asked), |_| false);

        assert_eq!(found[0].recording, radio.recording);
    }

    #[test]
    fn repeated_search_answers_do_not_inflate_a_recordings_popularity() {
        let original = on_releases(1, "Morning After Dark", "Timbaland", 40);
        let variant = on_releases(2, "Morning After Dark", "Timbaland feat. SoShy", 20);
        let mut answers = vec![variant; 4];

        answers.push(original.clone());

        let asked = songs_asked("morning after dark").expect("a search");
        let found = found_among(answers, Some(&asked), |_| false);

        assert_eq!(found[0].recording, original.recording);
    }

    #[test]
    fn a_song_titled_with_the_words_and_on_the_most_releases_leads_whoever_is_named_after_them() {
        let asked = songs_asked("stand by me").expect("words worth asking");
        let mut answer: Vec<RecordingMatch> = (0..15)
            .map(|n| on_releases(n, &format!("Song {n}"), "The Stand by Me", 1))
            .collect();

        answer.push(on_releases(20, "Stand by Me", "Vivian Vance Kelly", 3));
        answer.push(on_releases(21, "Stand by Me", "Ben E. King", 40));
        answer.push(on_releases(22, "Stand Up, Sit Down", "Akili and Me", 1));

        let found = found_among(answer, Some(&asked), |_| false);

        assert_eq!(found.len(), FOUND_ELSEWHERE_AT_MOST);
        assert_eq!(
            found
                .iter()
                .take(3)
                .map(|found| found.artist.as_str())
                .collect::<Vec<_>>(),
            ["Ben E. King", "Vivian Vance Kelly", "The Stand by Me"]
        );
        assert!(found.iter().all(|found| found.artist != "Akili and Me"));
    }

    #[test]
    fn an_artist_the_words_name_whole_leads_with_its_songs_released_most_however_the_words_are_ordered()
     {
        let mut answer: Vec<RecordingMatch> = (0..14)
            .map(|n| on_releases(n, &format!("Glass Harbour {n}"), "Marlow Fenn", 20 + n))
            .collect();

        answer.extend((0..14).map(|n| {
            on_releases(
                100 + n,
                "Marlow Fenn",
                &format!("Tribute Band {n}"),
                1 + n % 3,
            )
        }));

        for typed in ["marlow fenn", "fenn marlow"] {
            let asked = songs_asked(typed).expect("words worth asking");
            let found = found_among(answer.clone(), Some(&asked), |_| false);

            assert_eq!(found.len(), FOUND_ELSEWHERE_AT_MOST);
            assert!(
                found.iter().all(|found| found.artist == "Marlow Fenn"),
                "{typed}"
            );
            assert_eq!(found[0].title, "Glass Harbour 13", "{typed}");
        }
    }

    #[test]
    fn a_song_titled_with_the_words_still_leads_an_artist_named_after_them_on_fewer_releases() {
        let asked = songs_asked("lantern").expect("words worth asking");
        let found = found_among(
            vec![
                on_releases(1, "Days", "Lantern", 4),
                on_releases(2, "Lantern", "Tideline", 130),
                on_releases(3, "Nights", "Lantern", 2),
            ],
            Some(&asked),
            |_| false,
        );

        assert_eq!(
            found
                .iter()
                .map(|found| found.artist.as_str())
                .collect::<Vec<_>>(),
            ["Tideline", "Lantern", "Lantern"]
        );
    }

    fn credited_to(mut matched: RecordingMatch, artist: &str) -> RecordingMatch {
        matched.credit[0].mbid = Some(mbid(artist));
        matched
    }

    #[test]
    fn the_artists_a_search_names_lead_by_the_releases_their_songs_are_on_and_a_namesake_is_left_out()
     {
        let answer = vec![
            credited_to(on_releases(1, "Quiet Pier", "Marlow Fenn", 2), THREE),
            credited_to(on_releases(2, "Glass Harbour", "Marlow Fenn", 40), ONE),
            credited_to(on_releases(2, "Glass Harbour", "Marlow Fenn", 40), ONE),
            credited_to(on_releases(3, "Salt Road", "Marlow Fenn Trio", 25), TWO),
            credited_to(on_releases(4, "Low Tide", "Marlow Fenn", 30), ONE),
        ];

        let found = artists_named_by(&[], &answer, "marlow fenn");

        assert_eq!(
            found
                .iter()
                .map(|found| (found.name.as_str(), found.mbid.as_str()))
                .collect::<Vec<_>>(),
            [("Marlow Fenn", ONE), ("Marlow Fenn Trio", TWO)]
        );
    }

    fn artist_named(id: &str, name: &str, score: u8, aliases: &[&str]) -> ArtistMatch {
        ArtistMatch {
            mbid: mbid(id),
            name: name.to_owned(),
            score,
            kind: None,
            disambiguation: None,
            aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
        }
    }

    #[test]
    fn the_artists_found_by_name_lead_those_the_songs_credit_and_none_is_named_twice() {
        let named = [
            artist_named(THREE, "Quartet of the Pier", 60, &["Marlow Fenn Four"]),
            artist_named(ONE, "Marlow Fenn", 100, &[]),
            artist_named(TWO, "Harbour Lights", 90, &[]),
        ];
        let credited = [
            credited_to(on_releases(1, "Quiet Pier", "Marlow Fenn", 40), ONE),
            credited_to(on_releases(2, "Low Tide", "MARLOW FENN", 30), TWO),
            credited_to(on_releases(3, "Salt Road", "Marlow Fenn Trio", 25), FOUR),
        ];

        let found = artists_named_by(&named, &credited, "marlow fenn");

        assert_eq!(
            found
                .iter()
                .map(|found| (found.name.as_str(), found.mbid.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Marlow Fenn", ONE),
                ("Quartet of the Pier", THREE),
                ("Marlow Fenn Trio", FOUR)
            ]
        );
        assert!(artists_named_by(&named, &credited, "year:1971").is_empty());
    }

    #[test]
    fn a_song_on_the_most_releases_leads_a_hundred_answers_however_far_down_they_put_it() {
        let asked = songs_asked("harbour lights").expect("words worth asking");
        let mut answer: Vec<RecordingMatch> = (0..99)
            .map(|n| on_releases(n, "Harbour Lights", &format!("Cover Band {n}"), 1 + n % 3))
            .collect();

        answer.insert(63, on_releases(500, "Harbour Lights", "Third Band", 354));

        let found = found_among(answer, Some(&asked), |_| false);

        assert_eq!(found.len(), FOUND_ELSEWHERE_AT_MOST);
        assert_eq!(found[0].artist, "Third Band");
    }

    #[test]
    fn a_word_typed_without_its_apostrophe_or_mistyped_still_answers_a_found_song() {
        let lantern = songs_asked("lantern").expect("words worth asking");
        let found = found_among(
            vec![
                on_releases(1, "Days", "Lantern", 1),
                on_releases(2, "Lantern", "Tideline", 130),
            ],
            Some(&lantern),
            |_| false,
        );

        assert_eq!(found[0].artist, "Tideline");

        let dont = songs_asked("dont stop me now").expect("words worth asking");
        let found = found_among(
            vec![
                on_releases(1, "Can’t Stop Me Now", "Pitbull", 11),
                on_releases(2, "Keep Rowing Now", "Third Band", 249),
            ],
            Some(&dont),
            |_| false,
        );

        assert_eq!(found[0].artist, "Third Band");

        let mistyped = songs_asked("harbour lights").expect("words worth asking");
        let found = found_among(
            vec![
                on_releases(1, "Harbour Slights", "Fourth Band", 2),
                on_releases(2, "Harbour Lights", "Third Band", 353),
            ],
            Some(&mistyped),
            |_| false,
        );

        assert_eq!(found[0].artist, "Third Band");

        assert_eq!(
            still_answering(
                &found_among(vec![on_releases(3, "Can't", "Someone", 1)], None, |_| false),
                "cant"
            )
            .len(),
            1
        );
    }

    #[test]
    fn a_found_song_carries_the_codes_of_every_take_of_it_as_long_as_it() {
        let isrc = |code: &str| resonate_core::Isrc::new(code).expect("an isrc");
        let mut album = on_releases(1, "Harbour Lights", "Third Band", 3);

        album.length = Some(Duration::from_secs(355));
        album.isrcs = vec![isrc("GBUM71029604"), isrc("GBCEE0400076")];

        let mut remaster = on_releases(2, "Harbour Lights", "Third Band", 2);

        remaster.length = Some(Duration::from_secs(358));
        remaster.isrcs = vec![isrc("GBCEG7900018")];

        let mut live = on_releases(3, "Harbour Lights", "Third Band", 1);

        live.length = Some(Duration::from_secs(301));
        live.isrcs = vec![isrc("GBCEE0500364")];

        let found = found_among(vec![album, remaster, live], None, |_| false);

        assert_eq!(
            found[0].isrcs,
            [
                isrc("GBUM71029604"),
                isrc("GBCEE0400076"),
                isrc("GBCEG7900018")
            ]
        );
    }

    #[test]
    fn a_song_is_placed_on_its_album_before_a_single_or_a_compilation_that_came_out_first() {
        let releases = vec![
            issued(ONE, "1971-01-01", "Single", &[], "Official"),
            issued(TWO, "1970-06-01", "Album", &["Compilation"], "Official"),
            issued(THREE, "1971-10-30", "Album", &[], "Official"),
        ];

        assert_eq!(
            meant_release(&releases).map(|release| release.id.as_str()),
            Some(THREE)
        );
    }

    #[test]
    fn a_found_song_offers_every_release_it_is_on_the_one_it_would_be_placed_on_first() {
        let found = found_among(
            vec![matched(
                ONE,
                "Lantern",
                "Example Band",
                vec![
                    issued(ONE, "1971-01-01", "Single", &[], "Official"),
                    issued(TWO, "1970-06-01", "Album", &["Compilation"], "Official"),
                    issued(THREE, "1971-10-30", "Album", &[], "Official"),
                ],
            )],
            None,
            |_| false,
        );
        let [found] = found.as_slice() else {
            panic!("one song was found");
        };

        let offered: Vec<&str> = found
            .in_the_order_worth_offering()
            .into_iter()
            .map(|release| release.id.as_str())
            .collect();

        assert_eq!(offered, vec![THREE, ONE, TWO]);
        assert_eq!(
            found.release.as_ref().map(|release| release.id.as_str()),
            Some(THREE)
        );

        let chosen = found.from(&found.releases[0]);

        assert_eq!(
            chosen.release.as_ref().map(|release| release.id.as_str()),
            Some(ONE)
        );
        assert_eq!(chosen.recording, found.recording);
    }

    #[test]
    fn an_official_release_is_placed_before_a_bootleg_of_the_same_album() {
        let releases = vec![
            issued(ONE, "1970-01-01", "Album", &[], "Bootleg"),
            issued(TWO, "1972-01-01", "Album", &[], "Official"),
        ];

        assert_eq!(
            meant_release(&releases).map(|release| release.id.as_str()),
            Some(TWO)
        );
    }

    #[test]
    fn a_soundtrack_is_an_album_and_an_ep_comes_before_a_single() {
        let soundtrack = vec![
            issued(ONE, "2001-01-01", "Single", &[], "Official"),
            issued(TWO, "2002-01-01", "Album", &["Soundtrack"], "Official"),
        ];
        let smaller = vec![
            issued(ONE, "2001-01-01", "Single", &[], "Official"),
            issued(THREE, "2002-01-01", "EP", &[], "Official"),
        ];

        assert_eq!(
            meant_release(&soundtrack).map(|release| release.id.as_str()),
            Some(TWO)
        );
        assert_eq!(
            meant_release(&smaller).map(|release| release.id.as_str()),
            Some(THREE)
        );
    }

    #[test]
    fn a_song_is_wanted_from_the_release_it_first_came_out_on() {
        let releases = vec![
            released(ONE, Some("1995-05-01")),
            released(TWO, None),
            released(THREE, Some("1971-10-30")),
        ];

        assert_eq!(
            meant_release(&releases).map(|release| release.id.as_str()),
            Some(THREE)
        );
        assert_eq!(
            meant_release(&[released(TWO, None)]).map(|release| release.id.as_str()),
            Some(TWO)
        );
        assert!(meant_release(&[]).is_none());
    }

    #[test]
    fn a_search_is_asked_in_one_spelling_however_it_was_typed() {
        assert_eq!(
            songs_asked("Example  Band").map(|asked| asked.words),
            Some("example band".to_owned())
        );
        assert_eq!(
            songs_asked("Hey A B by  Mira Vale"),
            Some(SongsAsked {
                words: "hey a b mira vale".to_owned(),
                typed: "hey a b by mira vale".to_owned(),
                by: Some(ByArtist {
                    title: "hey a b".to_owned(),
                    artist: "mira vale".to_owned(),
                }),
            }),
            "the word naming the artist is not asked for"
        );
        assert_eq!(
            songs_asked("example band year:1971"),
            songs_asked("EXAMPLE band")
        );
        assert_eq!(songs_asked("ab"), None);
    }

    #[test]
    fn songs_asked_for_by_an_artist_keep_the_nearest_artist_and_the_titles_that_match() {
        let you_f_o = matched(
            "11111111-1111-4111-8111-111111111111",
            "Hey A B",
            "Mira Vale",
            Vec::new(),
        );
        let remixed = matched(
            "22222222-2222-4222-8222-222222222222",
            "Hey A.B. (Remix)",
            "Mira Vale",
            Vec::new(),
        );
        let another = matched(
            "33333333-3333-4333-8333-333333333333",
            "God Loves You",
            "Mira Vale",
            Vec::new(),
        );
        let near_name = matched(
            "44444444-4444-4444-8444-444444444444",
            "Hey A B",
            "Mirra Vale",
            Vec::new(),
        );

        let answered = vec![another.clone(), remixed.clone(), near_name, you_f_o.clone()];

        for typed in [
            "hey ab by mira vale",
            "Hey A.B. by Mira Vale",
            "mira vale - hey a b",
        ] {
            let asked = songs_asked(typed).expect("words worth asking");

            assert_eq!(
                weighed_for(&asked, answered.clone()),
                vec![you_f_o.clone(), remixed.clone()],
                "{typed}"
            );
        }

        let unknown_title = songs_asked("silver rain by mira vale").expect("words worth asking");

        assert_eq!(
            weighed_for(&unknown_title, answered.clone()),
            answered,
            "a reading no answer bears out weighs nothing"
        );

        let misread = songs_asked("stand by me").expect("words worth asking");
        let plain_answer = vec![
            matched(ONE, "Stand by Me", "Ben E. King", Vec::new()),
            matched(TWO, "Teenage Frustration", "The Stand by Me", Vec::new()),
            matched(THREE, "P.I.C.", "≠ME", Vec::new()),
        ];

        assert_eq!(
            weighed_for(&misread, plain_answer.clone()),
            plain_answer,
            "a title holding by is not narrowed to whoever is called what follows it"
        );

        let plain = songs_asked("hey a b").expect("words worth asking");

        assert_eq!(weighed_for(&plain, answered.clone()), answered);
    }

    fn found(id: &str, title: &str, artist: &str, release: &str) -> Found {
        let mut released = released(id, None);

        released.title = release.to_owned();
        Found {
            recording: mbid(id),
            title: title.to_owned(),
            artist: artist.to_owned(),
            length: None,
            release: Some(released.clone()),
            releases: vec![released],
            performer: None,
            isrcs: Vec::new(),
        }
    }

    #[test]
    fn songs_found_for_fewer_words_are_narrowed_to_those_still_answering_more() {
        let answered = [
            found(ONE, "Time", "Example Band", "The Far Side of the Lake"),
            found(TWO, "Lantern", "Example Band", "Tideline"),
            found(THREE, "Example Moon", "Another Band", "Example Moon"),
        ];

        let narrowed = still_answering(&answered, "example band fa");
        let by_release = still_answering(&answered, "example tide");
        let accented = still_answering(&answered, "LÁNT");

        assert_eq!(narrowed, vec![answered[0].clone()]);
        assert_eq!(by_release, vec![answered[1].clone()]);
        assert_eq!(accented, vec![answered[1].clone()]);
        assert!(still_answering(&answered, "").is_empty());
        assert!(still_answering(&answered, "harbour").is_empty());
    }

    #[test]
    fn albums_and_artists_found_for_fewer_words_are_narrowed_to_those_still_answering_more() {
        let album = |title: &str, artist: &str| AlbumFound {
            group: Mbid::new(ONE).expect("an mbid"),
            title: title.to_owned(),
            artist: artist.to_owned(),
            kind: Some("Album".to_owned()),
            first_released: None,
        };
        let albums = [
            album("Tideline", "Example Band"),
            album("Example Moon", "Another Band"),
        ];
        let artists = [ArtistFound {
            mbid: Mbid::new(TWO).expect("an mbid"),
            name: "Example Band".to_owned(),
        }];

        assert_eq!(
            albums_still_answering(&albums, "example tide"),
            vec![albums[0].clone()]
        );
        assert_eq!(
            artists_still_answering(&artists, "example ba"),
            artists.to_vec()
        );
        assert!(artists_still_answering(&artists, "example band lantern").is_empty());
        assert!(albums_still_answering(&albums, "").is_empty());
    }
}
