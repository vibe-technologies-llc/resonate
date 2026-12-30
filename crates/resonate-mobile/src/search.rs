use std::{
    cmp::{Ordering, Reverse},
    collections::{HashMap, HashSet},
    num::NonZeroU32,
    ops::Range,
    sync::{Arc, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use resonate_analysis::Verdict;
use resonate_codec::{Codec, LISTED_APART_BY};
use resonate_core::{Energy, MusicalKey, Tempo, folded_letters, is_lettered};
use resonate_library::{
    Agreement, ArtistHeard, Column, Compare, Condition, Direction, FeltSong, Grain, HeardFigures,
    KnownArtists, Reach, SONGS_FELT_OF_LATE_AT_MOST, SavedQuery, Search, Shape, SortOrder,
    Spellings, Term, Tuning, disc_in_folder,
};
use rusqlite::{Connection, params};

use crate::{
    Error, MobilePlayer, Result, StoreOp, Track,
    catalog::{Catalog, read},
    features::{TrackFilter, TrackOrder},
    mixes::KeptOffer,
    words,
};

pub(crate) const LISTED_AT_MOST: u32 = 500;

const STORED_PAGE: i64 = 2_000;

const AN_ORDER_STANDS_FOR: Duration = Duration::from_secs(30);

const A_WALK_PINS_ITS_INDEX_FOR: Duration = Duration::from_secs(10);

const WALKS_PINNED_AT_MOST: usize = 2;

const COMPLETIONS_AT_MOST: usize = 6;

const LETTERS_A_PIECE_INSIDE_A_WORD_NEEDS: usize = 3;

const BETWEEN_KEY_PARTS: char = '\u{1f}';

const MILLISECONDS_A_SECOND: f64 = 1_000.0;

const CD_SAMPLE_RATE: u32 = 44_100;

const CD_SAMPLE_DEPTH: u32 = 16;

const YEAR_DIGITS: usize = 4;

const FIRST_DISC: u32 = 1;

const PICTURED_BY_AT_MOST: usize = 4;

const A_MONTH_OF_PLAYS: Duration = Duration::from_secs(30 * 24 * 60 * 60);

static NOTHING_SUNG: Name = Name { words: Vec::new() };

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SearchColumn {
    Title,
    Artist,
    Album,
    Genre,
    Lyrics,
}

impl From<SearchColumn> for Column {
    fn from(column: SearchColumn) -> Self {
        match column {
            SearchColumn::Title => Self::Title,
            SearchColumn::Artist => Self::Artist,
            SearchColumn::Album => Self::Album,
            SearchColumn::Genre => Self::Genre,
            SearchColumn::Lyrics => Self::Lyrics,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TextRange {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum CollectionOrder {
    #[default]
    Alphabetical,
    Artist,
    Year,
    Added,
    Plays,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct AlbumHit {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub songs: u32,
    pub duration_ms: u64,
    pub artwork_track: u64,
    #[uniffi(default)]
    pub various_artists: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ArtistHit {
    pub name: String,
    pub songs: u32,
    pub albums: u32,
    pub artwork_track: u64,
}

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct LibrarySearch {
    pub tracks: Vec<Track>,
    pub track_count: u32,
    pub albums: Vec<AlbumHit>,
    pub artists: Vec<ArtistHit>,
    pub reads: Vec<String>,
    pub did_you_mean: Option<String>,
    pub completions: Vec<String>,
    #[uniffi(default)]
    pub sung: Option<SungOffer>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SungOffer {
    pub query: String,
    pub songs: u32,
}

#[uniffi::export]
pub fn highlights(query: String, text: String, column: SearchColumn) -> Vec<TextRange> {
    Search::read(&query)
        .lit(&text, column.into())
        .into_iter()
        .map(|run| TextRange {
            start: utf16_units_before(&text, run.start),
            end: utf16_units_before(&text, run.end),
        })
        .collect()
}

#[uniffi::export]
pub fn folded_text(text: String) -> String {
    folded_letters(&text)
}

#[uniffi::export]
pub fn album_key(album: String, artist: String, album_artist: String) -> Option<String> {
    let filed_album = folded_letters(album.trim());

    if filed_album.is_empty() {
        return None;
    }

    let filed_album_artist = folded_letters(album_artist.trim());
    let grouping = if filed_album_artist.is_empty() {
        folded_letters(artist.trim())
    } else {
        filed_album_artist
    };

    Some(keyed(&filed_album, &grouping))
}

#[uniffi::export]
impl MobilePlayer {
    pub fn search_library(&self, text: String, limit: u32) -> Result<LibrarySearch> {
        self.services.searching.search(&self.catalog, &text, limit)
    }

    pub fn search_tracks(&self, text: String, offset: u32, limit: u32) -> Result<Vec<Track>> {
        self.services
            .searching
            .ranked_tracks(&self.catalog, &text, offset, limit)
    }

    pub fn albums(&self, order: CollectionOrder) -> Result<Vec<AlbumHit>> {
        self.services.searching.albums(&self.catalog, order)
    }

    pub fn artists(&self, order: CollectionOrder) -> Result<Vec<ArtistHit>> {
        self.services.searching.artists(&self.catalog, order)
    }

    pub fn pictured_by(&self, filter: TrackFilter) -> Result<Vec<u64>> {
        self.services.searching.pictured_by(&self.catalog, &filter)
    }

    pub fn album(&self, key: String) -> Result<Option<AlbumHit>> {
        self.services.searching.album(&self.catalog, &key)
    }

    pub fn album_tracks(&self, key: String) -> Result<Vec<Track>> {
        self.services.searching.album_tracks(&self.catalog, &key)
    }

    pub fn most_played_by(&self, name: String, limit: u32) -> Result<Vec<Track>> {
        self.services
            .searching
            .most_played_by(&self.catalog, &name, limit)
    }

    pub fn albums_by(&self, name: String) -> Result<Vec<AlbumHit>> {
        self.services.searching.albums_by(&self.catalog, &name)
    }

    pub fn artist_tracks(&self, name: String) -> Result<Vec<Track>> {
        self.services.searching.artist_tracks(&self.catalog, &name)
    }
}

pub(crate) struct Measured {
    pub(crate) songs: u64,
    pub(crate) length_ms: u64,
    pub(crate) covers: Vec<u64>,
}

#[derive(Default)]
pub(crate) struct Searching {
    held: Mutex<Option<Arc<Index>>>,
    building: Mutex<()>,
    sung: Mutex<Option<Arc<Sung>>>,
    studied: Mutex<Option<Arc<Studied>>>,
    ordered: Mutex<Option<Ordered>>,
    walked: Mutex<Vec<Pinned>>,
    pub(crate) offering: Mutex<Option<KeptOffer>>,
}

struct Pinned {
    index: Arc<Index>,
    asked: Instant,
}

fn positioned_page(index: &Index, found: &[usize], offset: usize, limit: usize) -> Vec<Track> {
    found
        .iter()
        .enumerate()
        .skip(offset)
        .take(limit)
        .map(|(position, at)| {
            let mut track = index.rows[*at].track.clone();

            track.queue_id = Some(position as u64);
            track
        })
        .collect()
}

pub(crate) struct Walked {
    pub(crate) tracks: Vec<Track>,
    pub(crate) revision: u64,
}

type Admitted = (Arc<Index>, Arc<Vec<usize>>);

struct Ordered {
    filter: TrackFilter,
    index: Arc<Index>,
    sung: Option<Arc<Sung>>,
    studied: Option<Arc<Studied>>,
    made: Instant,
    found: Arc<Vec<usize>>,
}

impl Ordered {
    fn answers(
        &self,
        filter: &TrackFilter,
        index: &Arc<Index>,
        sung: &Option<Arc<Sung>>,
        asking: Option<&Asking>,
    ) -> bool {
        self.filter == *filter
            && Arc::ptr_eq(&self.index, index)
            && match (
                &self.studied,
                asking.and_then(|asking| asking.studied.as_ref()),
            ) {
                (None, None) => true,
                (Some(held), Some(asked)) => Arc::ptr_eq(held, asked),
                _ => false,
            }
            && match (&self.sung, sung) {
                (None, None) => true,
                (Some(held), Some(asked)) => Arc::ptr_eq(held, asked),
                _ => false,
            }
            && self.made.elapsed() < AN_ORDER_STANDS_FOR
    }
}

impl Searching {
    pub(crate) fn search(
        &self,
        catalog: &Catalog,
        text: &str,
        limit: u32,
    ) -> Result<LibrarySearch> {
        let search = Search::read(text);

        if search.is_empty() {
            return Ok(LibrarySearch::default());
        }

        let index = self.index(catalog)?;
        let asking = self.asking(catalog, &search)?;
        let sung = self.sung_for(catalog, &asking)?;

        let found = index.ranked(&asking, sung.as_deref());
        let shown = limit.min(LISTED_AT_MOST) as usize;

        let tracks = found
            .iter()
            .take(shown)
            .map(|at| index.rows[*at].track.clone())
            .collect();
        let albums = index.albums_among(&found, &asking, shown);
        let artists = index.artists_among(&found, &asking, shown);
        let sung_offer = self.sung_offer(catalog, &index, &search)?;
        let spellings = index.spellings();

        let did_you_mean = (found.is_empty() && sung_offer.is_none())
            .then(|| spellings.did_you_mean(text))
            .flatten();
        let completions = spellings
            .completing(text)
            .into_iter()
            .take(COMPLETIONS_AT_MOST)
            .collect();

        Ok(LibrarySearch {
            tracks,
            track_count: counted(found.len()),
            albums,
            artists,
            reads: search.reads(),
            did_you_mean,
            completions,
            sung: sung_offer,
        })
    }

    fn sung_offer(
        &self,
        catalog: &Catalog,
        index: &Index,
        search: &Search,
    ) -> Result<Option<SungOffer>> {
        let Some(sung) = search.as_sung() else {
            return Ok(None);
        };

        let asking = self.asking(catalog, &sung)?;
        let words = self.sung_for(catalog, &asking)?;

        let songs = index.ranked(&asking, words.as_deref()).len();

        Ok((songs > 0).then(|| SungOffer {
            query: sung.to_string(),
            songs: counted(songs),
        }))
    }

    pub(crate) fn ranked_tracks(
        &self,
        catalog: &Catalog,
        text: &str,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<Track>> {
        let search = Search::read(text);

        if search.is_empty() {
            return Ok(Vec::new());
        }

        let index = self.index(catalog)?;
        let asking = self.asking(catalog, &search)?;
        let sung = self.sung_for(catalog, &asking)?;

        Ok(index
            .ranked(&asking, sung.as_deref())
            .iter()
            .skip(offset as usize)
            .take(limit.min(LISTED_AT_MOST) as usize)
            .map(|at| index.rows[*at].track.clone())
            .collect())
    }

    pub(crate) fn filtered(
        &self,
        catalog: &Catalog,
        filter: &TrackFilter,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<Track>> {
        let Some((index, found)) = self.admitted_in_order(catalog, filter)? else {
            return Ok(Vec::new());
        };

        Ok(found
            .iter()
            .skip(offset as usize)
            .take(limit.min(LISTED_AT_MOST) as usize)
            .map(|at| index.rows[*at].track.clone())
            .collect())
    }

    pub(crate) fn walked(
        &self,
        catalog: &Catalog,
        filter: &TrackFilter,
        offset: u32,
        limit: u32,
        pinned: Option<u64>,
    ) -> Result<Walked> {
        let index = self.pinned_for_a_walk(catalog, pinned)?;
        let revision = index.revision;
        let Some((index, found)) = self.admitted_by(catalog, filter, || Ok(index))? else {
            return Ok(Walked {
                tracks: Vec::new(),
                revision,
            });
        };

        Ok(Walked {
            tracks: found
                .iter()
                .skip(offset as usize)
                .take(limit.min(LISTED_AT_MOST) as usize)
                .map(|at| index.rows[*at].track.clone())
                .collect(),
            revision,
        })
    }

    fn pinned_for_a_walk(&self, catalog: &Catalog, pinned: Option<u64>) -> Result<Arc<Index>> {
        let now = Instant::now();
        let held = {
            let mut walked = self.walked.lock();

            walked.retain(|pin| now.duration_since(pin.asked) < A_WALK_PINS_ITS_INDEX_FOR);
            pinned.and_then(|revision| {
                walked
                    .iter()
                    .find(|pin| pin.index.revision == revision)
                    .map(|pin| Arc::clone(&pin.index))
            })
        };
        let index = match held {
            Some(index) => index,
            None => self.index(catalog)?,
        };

        let mut walked = self.walked.lock();

        match walked
            .iter_mut()
            .find(|pin| Arc::ptr_eq(&pin.index, &index))
        {
            Some(pin) => pin.asked = now,
            None => walked.push(Pinned {
                index: Arc::clone(&index),
                asked: now,
            }),
        }

        if walked.len() > WALKS_PINNED_AT_MOST {
            walked.sort_by_key(|pin| std::cmp::Reverse(pin.asked));
            walked.truncate(WALKS_PINNED_AT_MOST);
        }

        Ok(index)
    }

    pub(crate) fn pictured_by(&self, catalog: &Catalog, filter: &TrackFilter) -> Result<Vec<u64>> {
        let Some((index, found)) = self.admitted_in_order(catalog, filter)? else {
            return Ok(Vec::new());
        };

        Ok(index.pictured_among(&found))
    }

    pub(crate) fn measured(&self, catalog: &Catalog, query: &SavedQuery) -> Result<Measured> {
        let (index, found) = self.saved(catalog, query)?;

        Ok(Measured {
            songs: found.len() as u64,
            length_ms: found
                .iter()
                .map(|at| index.rows[*at].track.duration_ms)
                .sum(),
            covers: index.pictured_among(&found),
        })
    }

    pub(crate) fn heard_lately(&self, catalog: &Catalog, since: i64) -> Result<Vec<(String, u64)>> {
        let connection = catalog.0.lock();
        let mut heard = connection
            .prepare_cached("SELECT d.artist, sum(l.heard_ms) FROM listens l JOIN documents d ON d.id = l.track WHERE l.counted = 1 AND l.began >= ?1 AND d.missing = 0 GROUP BY d.artist")
            .map_err(read_error)?;

        heard
            .query_map(params![since], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    u64::try_from(row.get::<_, i64>(1)?).unwrap_or_default(),
                ))
            })
            .map_err(read_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(read_error)
    }

    pub(crate) fn felt_lately(&self, catalog: &Catalog, since: i64) -> Result<Vec<FeltSong>> {
        let connection = catalog.0.lock();
        let mut felt = connection
            .prepare_cached(
                "SELECT d.title, s.musical_key, s.tempo, sum(l.heard_ms) AS heard
                   FROM listens l
                   JOIN documents d ON d.id = l.track
                   JOIN studies s ON s.track = d.id
                  WHERE l.counted = 1 AND l.began >= ?1 AND d.missing = 0
                    AND s.musical_key IS NOT NULL AND trim(d.title) <> ''
                  GROUP BY d.id
                  ORDER BY heard DESC, d.id
                  LIMIT ?2",
            )
            .map_err(read_error)?;

        let rows = felt
            .query_map(params![since, SONGS_FELT_OF_LATE_AT_MOST], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<f64>>(2)?,
                ))
            })
            .map_err(read_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(read_error)?;

        Ok(rows
            .into_iter()
            .filter_map(|(title, code, bpm)| FeltSong::kept(&title, code, bpm))
            .collect())
    }

    pub(crate) fn saved_page(
        &self,
        catalog: &Catalog,
        query: &SavedQuery,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<Track>> {
        let (index, found) = self.saved(catalog, query)?;

        Ok(positioned_page(&index, &found, offset, limit))
    }

    pub(crate) fn saved_walked(
        &self,
        catalog: &Catalog,
        query: &SavedQuery,
        offset: usize,
        limit: usize,
        pinned: Option<u64>,
    ) -> Result<Walked> {
        let index = self.pinned_for_a_walk(catalog, pinned)?;
        let revision = index.revision;
        let (index, found) = self.saved_by(catalog, query, || Ok(index))?;

        Ok(Walked {
            tracks: positioned_page(&index, &found, offset, limit),
            revision,
        })
    }

    pub(crate) fn saved(
        &self,
        catalog: &Catalog,
        query: &SavedQuery,
    ) -> Result<(Arc<Index>, Vec<usize>)> {
        self.saved_by(catalog, query, || self.index(catalog))
    }

    fn saved_by(
        &self,
        catalog: &Catalog,
        query: &SavedQuery,
        index: impl FnOnce() -> Result<Arc<Index>>,
    ) -> Result<(Arc<Index>, Vec<usize>)> {
        let search = Search::read(query.text.as_deref().unwrap_or_default());
        let index = index()?;
        let asking = self.asking(catalog, &search)?;
        let sung = self.sung_for(catalog, &asking)?;
        let ranked = matches!(query.sort, SortOrder::Relevance | SortOrder::Later(_))
            && !asking.ranked.is_empty();
        let tuning = match query.sort {
            SortOrder::InTune => Tuning::of(&search),
            _ => Tuning::default(),
        };

        let mut found: Vec<(Standing, usize)> = index
            .rows
            .iter()
            .enumerate()
            .filter_map(|(at, row)| {
                asking
                    .standing(&index, row, sung.as_deref().and_then(|sung| sung.of(row)))
                    .map(|standing| (standing, at))
            })
            .collect();

        found.sort_unstable_by(|(one_standing, one), (other_standing, other)| {
            let (one, other) = (&index.rows[*one], &index.rows[*other]);

            let ordered = if ranked {
                in_ranked_order((*one_standing, one), (*other_standing, other))
            } else {
                in_saved_order(query.sort, (one, other), &asking, tuning)
            };
            let directed = match query.reading {
                Direction::Ascending => ordered,
                Direction::Descending => ordered.reverse(),
            };
            directed.then(one.track.id.cmp(&other.track.id))
        });

        let mut found: Vec<usize> = found.into_iter().map(|(_, at)| at).collect();

        if let Some(rows) = query.limit {
            found.truncate(rows);
        }

        Ok((index, found))
    }

    pub(crate) fn admitted_in_order(
        &self,
        catalog: &Catalog,
        filter: &TrackFilter,
    ) -> Result<Option<Admitted>> {
        self.admitted_by(catalog, filter, || self.index(catalog))
    }

    fn admitted_by(
        &self,
        catalog: &Catalog,
        filter: &TrackFilter,
        index: impl FnOnce() -> Result<Arc<Index>>,
    ) -> Result<Option<Admitted>> {
        let asking = (!filter.text.trim().is_empty())
            .then(|| self.asking(catalog, &Search::read(&filter.text)))
            .transpose()?;

        if asking.as_ref().is_some_and(Asking::asks_nothing) {
            return Ok(None);
        }

        let index = index()?;
        let sung = match &asking {
            Some(asking) => self.sung_for(catalog, asking)?,
            None => None,
        };

        if let Some(ordered) = self.ordered.lock().as_ref()
            && ordered.answers(filter, &index, &sung, asking.as_ref())
        {
            return Ok(Some((index, Arc::clone(&ordered.found))));
        }

        let found = Arc::new(Self::admitted_sorted(
            &index,
            filter,
            asking.as_ref(),
            sung.as_deref(),
        ));

        *self.ordered.lock() = Some(Ordered {
            filter: filter.clone(),
            index: Arc::clone(&index),
            sung,
            studied: asking.as_ref().and_then(|asking| asking.studied.clone()),
            made: Instant::now(),
            found: Arc::clone(&found),
        });

        Ok(Some((index, found)))
    }

    fn admitted_sorted(
        index: &Index,
        filter: &TrackFilter,
        asking: Option<&Asking>,
        sung: Option<&Sung>,
    ) -> Vec<usize> {
        let narrowing = Narrowing::of(filter);

        let mut found: Vec<usize> = index
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| narrowing.admits(row))
            .filter(|(_, row)| {
                asking.is_none_or(|asking| {
                    asking
                        .standing(index, row, sung.and_then(|sung| sung.of(row)))
                        .is_some()
                })
            })
            .map(|(at, _)| at)
            .collect();

        found.sort_unstable_by(|one, other| {
            let (one, other) = (&index.rows[*one], &index.rows[*other]);

            let ordered = in_track_order(filter.order, one, other);
            let directed = if filter.descending {
                ordered.reverse()
            } else {
                ordered
            };
            directed.then(one.track.id.cmp(&other.track.id))
        });

        found
    }

    pub(crate) fn albums(
        &self,
        catalog: &Catalog,
        order: CollectionOrder,
    ) -> Result<Vec<AlbumHit>> {
        let index = self.index(catalog)?;
        let mut albums: Vec<&AlbumGroup> = index.albums.iter().collect();

        albums.sort_by(|one, other| album_order(order, one, other));

        Ok(albums.into_iter().map(AlbumGroup::hit).collect())
    }

    pub(crate) fn artists(
        &self,
        catalog: &Catalog,
        order: CollectionOrder,
    ) -> Result<Vec<ArtistHit>> {
        let index = self.index(catalog)?;
        let mut artists: Vec<&ArtistGroup> = index.artists.iter().collect();

        artists.sort_by(|one, other| artist_order(order, one, other));

        Ok(artists.into_iter().map(ArtistGroup::hit).collect())
    }

    pub(crate) fn album(&self, catalog: &Catalog, key: &str) -> Result<Option<AlbumHit>> {
        let index = self.index(catalog)?;

        Ok(index
            .album_at
            .get(key)
            .map(|group| index.albums[*group].hit()))
    }

    pub(crate) fn most_played_by(
        &self,
        catalog: &Catalog,
        name: &str,
        limit: u32,
    ) -> Result<Vec<Track>> {
        let index = self.index(catalog)?;
        let Some(artist) = index.artist_at.get(&folded_letters(name.trim())) else {
            return Ok(Vec::new());
        };

        let mut rows = index.artists[*artist].rows.clone();

        rows.sort_by_key(|at| Reverse(index.rows[*at].plays()));
        rows.truncate(limit.min(LISTED_AT_MOST) as usize);
        Ok(index.tracks_at(&rows))
    }

    pub(crate) fn albums_by(&self, catalog: &Catalog, name: &str) -> Result<Vec<AlbumHit>> {
        let index = self.index(catalog)?;
        let Some(artist) = index.artist_at.get(&folded_letters(name.trim())) else {
            return Ok(Vec::new());
        };

        let mut held: Vec<usize> = index.artists[*artist]
            .rows
            .iter()
            .filter_map(|at| index.rows[*at].album_group)
            .collect();

        held.sort_unstable();
        held.dedup();

        let mut albums: Vec<&AlbumGroup> = held.into_iter().map(|at| &index.albums[at]).collect();

        albums.sort_by(|one, other| album_order(CollectionOrder::Year, one, other));

        Ok(albums.into_iter().map(AlbumGroup::hit).collect())
    }

    pub(crate) fn album_tracks(&self, catalog: &Catalog, key: &str) -> Result<Vec<Track>> {
        let index = self.index(catalog)?;

        Ok(index
            .album_at
            .get(key)
            .map(|group| index.tracks_at(&index.albums[*group].rows))
            .unwrap_or_default())
    }

    pub(crate) fn artist_tracks(&self, catalog: &Catalog, name: &str) -> Result<Vec<Track>> {
        let index = self.index(catalog)?;

        Ok(index
            .artist_at
            .get(&folded_letters(name.trim()))
            .map(|group| index.tracks_at(&index.artists[*group].rows))
            .unwrap_or_default())
    }

    pub(crate) fn index(&self, catalog: &Catalog) -> Result<Arc<Index>> {
        if let Some(index) = self.current(catalog) {
            return Ok(index);
        }

        let _building = self.building.lock();

        if let Some(index) = self.current(catalog) {
            return Ok(index);
        }

        let revision = catalog.revision();
        let stored = Index::stored(catalog)?;

        let index = Arc::new(Index::gathered(stored, revision));

        *self.held.lock() = Some(Arc::clone(&index));

        Ok(index)
    }

    fn current(&self, catalog: &Catalog) -> Option<Arc<Index>> {
        self.held
            .lock()
            .as_ref()
            .filter(|index| index.revision == catalog.revision())
            .map(Arc::clone)
    }

    fn asking(&self, catalog: &Catalog, search: &Search) -> Result<Asking> {
        let mut asking = Asking::of(search, now());

        if asking.asks_of_studies {
            asking.studied = Some(self.studied_by(catalog)?);
        }

        Ok(asking)
    }

    pub(crate) fn studied_by(&self, catalog: &Catalog) -> Result<Arc<Studied>> {
        let connection = catalog.0.lock();
        let stamp =
            Studied::stamp_of(&connection).map_err(|source| Error::store(StoreOp::Read, source))?;
        let mut held = self.studied.lock();

        if let Some(studied) = held.as_ref()
            && studied.stamp == stamp
        {
            return Ok(Arc::clone(studied));
        }

        let studied = Arc::new(
            Studied::read(&connection, stamp)
                .map_err(|source| Error::store(StoreOp::Read, source))?,
        );

        *held = Some(Arc::clone(&studied));

        Ok(studied)
    }

    fn sung_for(&self, catalog: &Catalog, asking: &Asking) -> Result<Option<Arc<Sung>>> {
        if !asking.sings {
            return Ok(None);
        }

        let connection = catalog.0.lock();
        let stamp =
            Sung::stamp_of(&connection).map_err(|source| Error::store(StoreOp::Read, source))?;
        let mut held = self.sung.lock();

        if let Some(sung) = held.as_ref()
            && sung.stamp == stamp
        {
            return Ok(Some(Arc::clone(sung)));
        }

        let sung = Arc::new(
            Sung::read(&connection, stamp).map_err(|source| Error::store(StoreOp::Read, source))?,
        );

        *held = Some(Arc::clone(&sung));

        Ok(Some(sung))
    }
}

#[derive(Debug, Default)]
struct Name {
    words: Vec<Box<str>>,
}

impl Name {
    fn of(text: &str) -> Self {
        Self {
            words: pieces_of(text),
        }
    }

    fn is(&self, pieces: &[Box<str>]) -> bool {
        self.words == pieces
    }

    fn opens_with(&self, pieces: &[Box<str>]) -> bool {
        self.words.starts_with(pieces)
    }

    fn begins_with(&self, pieces: &[Box<str>]) -> bool {
        let Some((last, before)) = pieces.split_last() else {
            return false;
        };

        self.words.starts_with(before)
            && self
                .words
                .get(before.len())
                .is_some_and(|word| word.starts_with(&**last))
    }

    fn holds_the_run(&self, pieces: &[Box<str>]) -> bool {
        !pieces.is_empty() && self.words.windows(pieces.len()).any(|run| run == pieces)
    }

    fn is_in_any_order(&self, sorted: &[Box<str>]) -> bool {
        if self.words.len() != sorted.len() {
            return false;
        }

        let mut words: Vec<&str> = self.words.iter().map(|word| &**word).collect();

        words.sort_unstable();

        words.into_iter().eq(sorted.iter().map(|piece| &**piece))
    }

    fn fit_of(&self, piece: &str, inside: bool) -> Option<Fit> {
        let mut best = None;

        for word in &self.words {
            let fit = if **word == *piece {
                return Some(Fit::WholeWord);
            } else if word.starts_with(piece) {
                Fit::WordPrefix
            } else if inside && word.contains(piece) {
                Fit::Inside
            } else {
                continue;
            };

            best = best.max(Some(fit));
        }

        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Interned(NonZeroU32);

struct Listed {
    raw: Box<str>,
    words: Name,
    parts: Box<[Name]>,
}

impl Listed {
    fn of(text: &str) -> Self {
        let trimmed = text.trim();
        let parts = if trimmed.contains(LISTED_APART_BY) {
            trimmed.split(LISTED_APART_BY).map(Name::of).collect()
        } else {
            Box::default()
        };

        Self {
            raw: Box::from(trimmed),
            words: Name::of(trimmed),
            parts,
        }
    }

    fn is_named(&self, pieces: &[Box<str>]) -> bool {
        if self.parts.is_empty() {
            self.words.is(pieces)
        } else {
            self.parts.iter().any(|part| part.is(pieces))
        }
    }
}

#[derive(Default)]
struct Interner {
    entries: Vec<Listed>,
    at: HashMap<Box<str>, Interned>,
}

impl Interner {
    fn take(&mut self, text: &str) -> Option<Interned> {
        let trimmed = text.trim();

        if trimmed.is_empty() {
            return None;
        }

        if let Some(&id) = self.at.get(trimmed) {
            return Some(id);
        }

        let listed = Listed::of(trimmed);
        let key = listed.raw.clone();
        let id = Interned(NonZeroU32::new(
            u32::try_from(self.entries.len() + 1).ok()?,
        )?);

        self.entries.push(listed);
        self.at.insert(key, id);
        Some(id)
    }

    fn into_entries(self) -> Vec<Listed> {
        self.entries
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Inside,
    WordPrefix,
    WholeWord,
    NamePrefix,
    WholeName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Lyrics = 0,
    Genre = 1,
    Album = 2,
    AlbumArtist = 3,
    Artist = 4,
    Title = 5,
}

impl Field {
    fn reached_by(self, column: Option<Column>) -> bool {
        let Some(column) = column else {
            return self != Self::Lyrics;
        };

        match column {
            Column::Title => self == Self::Title,
            Column::Artist => matches!(self, Self::Artist | Self::AlbumArtist),
            Column::Album => self == Self::Album,
            Column::Genre => self == Self::Genre,
            Column::Lyrics => self == Self::Lyrics,
            Column::AlbumArtist => self == Self::AlbumArtist,
            Column::Composer | Column::Label | Column::Catalogue => false,
        }
    }

    const fn weight(self) -> u32 {
        match self {
            Self::Lyrics => 0,
            Self::Genre => 1,
            Self::Album => 2,
            Self::AlbumArtist | Self::Artist => 3,
            Self::Title => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Standing {
    fit: Fit,
    weight: u32,
}

const UNRANKED: Standing = Standing {
    fit: Fit::WholeName,
    weight: 0,
};

#[derive(Clone, Debug)]
struct Worded {
    column: Option<Column>,
    reach: Reach,
    pieces: Vec<Box<str>>,
    inside: bool,
}

impl Worded {
    fn of(column: Option<Column>, reach: Reach, text: &str, inside: bool) -> Self {
        let pieces = pieces_of(text);
        let inside = inside
            && reach == Reach::Begins
            && pieces
                .iter()
                .all(|piece| piece.chars().count() >= LETTERS_A_PIECE_INSIDE_A_WORD_NEEDS);

        Self {
            column,
            reach,
            pieces,
            inside,
        }
    }

    fn fit(&self, names: &[(Field, &Name)]) -> Option<(Fit, Field)> {
        let reached = || {
            names
                .iter()
                .filter(|(field, _)| field.reached_by(self.column))
        };
        let pieces = self.pieces.as_slice();

        match self.reach {
            Reach::Whole => reached()
                .filter(|(_, name)| name.is(pieces))
                .map(|(field, _)| (Fit::WholeName, *field))
                .max(),
            Reach::Phrase => reached()
                .filter_map(|(field, name)| {
                    let fit = if name.is(pieces) {
                        Fit::WholeName
                    } else if name.opens_with(pieces) {
                        Fit::NamePrefix
                    } else if name.holds_the_run(pieces) {
                        Fit::WholeWord
                    } else {
                        return None;
                    };
                    Some((fit, *field))
                })
                .max(),

            Reach::Begins => {
                let named = reached()
                    .filter_map(|(field, name)| {
                        if name.is(pieces) {
                            Some((Fit::WholeName, *field))
                        } else if name.begins_with(pieces) {
                            Some((Fit::NamePrefix, *field))
                        } else {
                            None
                        }
                    })
                    .max();

                if named.is_some() {
                    return named;
                }

                let mut worst: Option<(Fit, Field)> = None;

                for piece in pieces {
                    let best = reached()
                        .filter_map(|(field, name)| {
                            name.fit_of(piece, self.inside).map(|fit| (fit, *field))
                        })
                        .max()?;

                    worst = Some(worst.map_or(best, |worst| worst.min(best)));
                }
                worst
            }
        }
    }

    fn fits_listed(&self, listed: &Listed) -> bool {
        let pieces = self.pieces.as_slice();

        if pieces.is_empty() {
            return false;
        }

        match self.reach {
            Reach::Whole => listed.is_named(pieces),
            Reach::Phrase => listed.words.holds_the_run(pieces),
            Reach::Begins => pieces
                .iter()
                .all(|piece| listed.words.fit_of(piece, false).is_some()),
        }
    }
}

#[derive(Clone, Debug)]
enum Asks {
    Word(Worded),
    Term(Term),
}

#[derive(Clone, Debug)]
struct Alternative {
    denied: bool,
    all: Vec<Asks>,
}

struct Asking {
    narrowing: Vec<Vec<Alternative>>,
    ranked: Vec<Worded>,
    joined: Option<Joined>,
    sings: bool,
    asks_of_studies: bool,
    studied: Option<Arc<Studied>>,
    now: i64,
}

struct Joined {
    ordered: Vec<Box<str>>,
    sorted: Vec<Box<str>>,
}

impl Asking {
    fn of(search: &Search, now: i64) -> Self {
        let mut narrowing = Vec::new();
        let mut ranked = Vec::new();
        let mut sings = false;
        let mut asks_of_studies = false;

        for clause in &search.clauses {
            if let Some(word) = clause.lone_word()
                && !matches!(
                    word.column,
                    Some(Column::Composer | Column::Label | Column::Catalogue)
                )
            {
                sings |= word.column == Some(Column::Lyrics);
                ranked.push(Worded::of(word.column, word.reach, &word.text, true));
                continue;
            }

            let alternatives = clause
                .any
                .iter()
                .map(|asked| Alternative {
                    denied: asked.denied,
                    all: asked
                        .all
                        .iter()
                        .map(|condition| match condition {
                            Condition::Word(word) => {
                                sings |= word.column == Some(Column::Lyrics);
                                Asks::Word(Worded::of(word.column, word.reach, &word.text, false))
                            }

                            Condition::Term(term) => {
                                asks_of_studies |= is_studied(*term);
                                Asks::Term(*term)
                            }
                        })
                        .collect(),
                })
                .collect();

            narrowing.push(alternatives);
        }

        let joined = (ranked.len() > 1
            && ranked
                .iter()
                .all(|word| word.column.is_none() && word.reach == Reach::Begins))
        .then(|| {
            let ordered: Vec<Box<str>> = ranked
                .iter()
                .flat_map(|word| word.pieces.iter().cloned())
                .collect();
            let mut sorted = ordered.clone();

            sorted.sort_unstable();
            Joined { ordered, sorted }
        });

        Self {
            narrowing,
            ranked,
            joined,
            sings,
            asks_of_studies,
            studied: None,
            now,
        }
    }

    fn asks_nothing(&self) -> bool {
        self.narrowing.is_empty() && self.ranked.is_empty()
    }

    fn standing(&self, index: &Index, row: &Row, sung: Option<&Name>) -> Option<Standing> {
        let names = row.names(sung.unwrap_or(&NOTHING_SUNG));

        let narrowed = self.narrowing.iter().all(|clause| {
            clause.iter().any(|alternative| {
                alternative.holds(&names, index, row, self.now, self.studied.as_deref())
            })
        });

        if !narrowed {
            return None;
        }

        if self.ranked.is_empty() {
            return Some(UNRANKED);
        }

        let mut fit = Fit::WholeName;
        let mut weight = 0;

        for word in &self.ranked {
            let (fitted, field) = word.fit(&names)?;

            fit = fit.min(fitted);
            weight += field.weight();
        }

        let worded = Standing { fit, weight };

        Some(
            self.joined
                .as_ref()
                .and_then(|joined| joined.standing(&names, self.ranked.len()))
                .map_or(worded, |named| named.max(worded)),
        )
    }

    fn name_fit(&self, names: &[(Field, &Name)]) -> Option<Fit> {
        if self.ranked.is_empty() {
            return None;
        }

        let mut fit = Fit::WholeName;

        for word in &self.ranked {
            fit = fit.min(word.fit(names)?.0);
        }

        Some(fit)
    }
}

impl Joined {
    fn standing(&self, names: &[(Field, &Name)], words: usize) -> Option<Standing> {
        names
            .iter()
            .filter(|(field, _)| *field != Field::Lyrics)
            .filter_map(|(field, name)| {
                let fit = if name.is_in_any_order(&self.sorted) {
                    Fit::WholeName
                } else if name.begins_with(&self.ordered) {
                    Fit::NamePrefix
                } else {
                    return None;
                };
                Some(Standing {
                    fit,
                    weight: field.weight() * counted(words),
                })
            })
            .max()
    }
}

impl Alternative {
    fn holds(
        &self,
        names: &[(Field, &Name)],
        index: &Index,
        row: &Row,
        now: i64,
        studied: Option<&Studied>,
    ) -> bool {
        let all = self.all.iter().all(|asks| match asks {
            Asks::Word(word) => match word.column {
                Some(Column::Composer) => row
                    .composer
                    .is_some_and(|id| word.fits_listed(index.listed(id))),
                Some(Column::Label) => row
                    .album_group
                    .and_then(|group| index.albums[group].label)
                    .is_some_and(|id| word.fits_listed(index.listed(id))),
                Some(Column::Catalogue) => row
                    .album_group
                    .and_then(|group| index.albums[group].catalogue)
                    .is_some_and(|id| word.fits_listed(index.listed(id))),
                _ => word.fit(names).is_some(),
            },
            Asks::Term(term) => term_holds(*term, row, now, studied),
        });

        all != self.denied
    }
}

fn is_studied(term: Term) -> bool {
    matches!(
        term,
        Term::Shape(Shape::Fake | Shape::Suspect | Shape::Misnamed)
            | Term::Tempo { .. }
            | Term::TempoBeside { .. }
            | Term::Key { .. }
            | Term::KeyBeside { .. }
            | Term::Energy { .. }
    )
}

fn term_holds(term: Term, row: &Row, now: i64, studied: Option<&Studied>) -> bool {
    match term {
        Term::Added { compare, age } => row
            .added
            .is_some_and(|at| compared(compare.flipped(), at, now.saturating_sub(seconds_of(age)))),

        Term::Plays {
            compare,
            plays,
            within,
        } => {
            let counted = match within {
                Some(age) => {
                    let since = now.saturating_sub(seconds_of(age));
                    row.heard.iter().filter(|at| **at >= since).count()
                }

                None => row.heard.len(),
            };
            compared(compare, counted as u64, u64::from(plays))
        }

        Term::Played { compare, age } => row
            .played()
            .is_some_and(|at| compared(compare.flipped(), at, now.saturating_sub(seconds_of(age)))),
        Term::Year { compare, year } => row.year.is_some_and(|held| compared(compare, held, year)),
        Term::Length {
            compare,
            length,
            grain,
        } => row.track.duration_ms > 0 && lasts(compare, row.track.duration_ms, length, grain),
        Term::Rate { compare, hertz } => compared(compare, row.track.rate, hertz),
        Term::Depth { compare, bits } => row
            .track
            .bits
            .is_some_and(|held| compared(compare, held, u32::from(bits))),
        Term::Codec(codec) => row.codec == codec,
        Term::Shape(shape) => shaped(shape, row, studied),
        Term::Tempo { compare, bpm } => felt(studied, row, |felt| {
            felt.tempo
                .is_some_and(|tempo| within_bounds(tempo, compare, Tempo::read_as(u32::from(bpm))))
        }),
        Term::TempoBeside { bpm } => felt(studied, row, |felt| {
            felt.tempo.is_some_and(|tempo| {
                Tempo::beside(u32::from(bpm))
                    .into_iter()
                    .any(|near| tempo >= f64::from(near.start) && tempo < f64::from(near.end))
            })
        }),
        Term::Key { key, .. } => felt(studied, row, |felt| felt.key == Some(key.code())),
        Term::KeyBeside { key, .. } => felt(studied, row, |felt| {
            felt.key.is_some_and(|held| {
                [key]
                    .into_iter()
                    .chain(key.neighbours())
                    .map(MusicalKey::code)
                    .any(|code| code == held)
            })
        }),
        Term::Energy { compare, level } => felt(studied, row, |felt| {
            felt.energy
                .is_some_and(|energy| within_bounds(energy, compare, Energy::read_as(level)))
        }),
    }
}

fn felt(studied: Option<&Studied>, row: &Row, holds: impl Fn(&Felt) -> bool) -> bool {
    studied
        .and_then(|studied| studied.felt.get(&row.track.id))
        .is_some_and(holds)
}

fn within_bounds(held: f64, compare: Compare, read_as: Range<f32>) -> bool {
    let (from, past) = (f64::from(read_as.start), f64::from(read_as.end));

    match compare {
        Compare::Below => held < from,
        Compare::AtMost => held < past,
        Compare::Exactly => held >= from && held < past,
        Compare::AtLeast => held >= from,
        Compare::Above => held >= past,
    }
}

fn shaped(shape: Shape, row: &Row, studied: Option<&Studied>) -> bool {
    let track = &row.track;

    match shape {
        Shape::Lossless => row.codec.is_lossless(),
        Shape::Lossy => !row.codec.is_lossless() && row.codec != Codec::Unknown,
        Shape::Mono => track.channels == 1,
        Shape::Stereo => track.channels == 2,
        Shape::Multichannel => track.channels > 2,

        Shape::HiRes => {
            row.codec.is_lossless()
                && (track.rate > CD_SAMPLE_RATE
                    || track.bits.is_some_and(|bits| bits > CD_SAMPLE_DEPTH))
        }

        Shape::Favourite => track.favourite,
        Shape::Fake => studied.is_some_and(|studied| studied.fake.contains(&track.id)),
        Shape::Suspect => studied.is_some_and(|studied| studied.suspect.contains(&track.id)),
        Shape::Misnamed => studied.is_some_and(|studied| studied.misnamed.contains(&track.id)),
        Shape::Hidden => false,
    }
}

fn compared<T: PartialOrd>(compare: Compare, held: T, bound: T) -> bool {
    match compare {
        Compare::Below => held < bound,
        Compare::AtMost => held <= bound,
        Compare::Exactly => held == bound,
        Compare::AtLeast => held >= bound,
        Compare::Above => held > bound,
    }
}

fn lasts(compare: Compare, duration_ms: u64, length: Duration, grain: Grain) -> bool {
    let seconds = duration_ms as f64 / MILLISECONDS_A_SECOND;
    let from = length.as_secs_f64();
    let past = from + grain.span().as_secs_f64();

    match compare {
        Compare::Below => seconds < from,
        Compare::AtMost => seconds < past,
        Compare::Exactly => seconds >= from && seconds < past,
        Compare::AtLeast => seconds >= from,
        Compare::Above => seconds >= past,
    }
}

pub(crate) struct Row {
    pub(crate) track: Track,
    title: Name,
    artist: Name,
    owner: Name,
    album: Name,
    genre: Name,
    pub(crate) filed_title: String,
    pub(crate) filed_artist: String,
    pub(crate) filed_album_artist: String,
    pub(crate) filed_album: String,
    pub(crate) filed_genre: String,
    credited: Vec<String>,
    credited_album: Vec<String>,
    year: Option<i32>,
    pub(crate) codec: Codec,
    heard: Vec<i64>,
    added: Option<i64>,
    composer: Option<Interned>,
    pub(crate) album_group: Option<usize>,
}

impl Row {
    fn of(stored: Stored, interner: &mut Interner) -> (Self, (Option<Interned>, Option<Interned>)) {
        let Stored {
            track,
            heard,
            added,
            composer,
            label,
            catalog_number,
        } = stored;

        let owner = match (track.album_artist.trim(), track.album.trim()) {
            ("", "") => "",
            ("", _) => &track.artist,
            (album_artist, _) => album_artist,
        };
        let owner = Name::of(owner);
        let filed_album = folded_letters(track.album.trim());
        let composer = interner.take(&composer);
        let album_credits = if filed_album.is_empty() {
            (None, None)
        } else {
            (interner.take(&label), interner.take(&catalog_number))
        };

        let row = Self {
            title: Name::of(&track.title),
            artist: Name::of(&track.artist),
            owner,
            album: Name::of(&track.album),
            genre: Name::of(&track.genre),
            filed_title: folded_letters(track.title.trim()),
            filed_artist: folded_letters(track.artist.trim()),
            filed_album_artist: folded_letters(track.album_artist.trim()),
            filed_album,
            filed_genre: folded_letters(track.genre.trim()),
            credited: Vec::new(),
            credited_album: Vec::new(),
            year: year_of(&track.date),
            codec: codec_named(&track.codec),
            heard,
            added,
            composer,
            album_group: None,
            track,
        };

        (row, album_credits)
    }

    fn names<'a>(&'a self, sung: &'a Name) -> [(Field, &'a Name); 6] {
        [
            (Field::Title, &self.title),
            (Field::Artist, &self.artist),
            (Field::AlbumArtist, &self.owner),
            (Field::Album, &self.album),
            (Field::Genre, &self.genre),
            (Field::Lyrics, sung),
        ]
    }

    fn plays(&self) -> usize {
        self.heard.len()
    }

    fn played(&self) -> Option<i64> {
        self.heard.iter().max().copied()
    }

    fn artists_credited(&self) -> impl Iterator<Item = &String> {
        self.credited.iter().chain(&self.credited_album)
    }

    fn credit(&mut self, known: &KnownArtists) -> Vec<(String, String)> {
        let own = named_apart(known, &self.track.artist, &self.filed_artist);
        let album = match self.filed_album_artist.is_empty() {
            true => Vec::new(),
            false => named_apart(known, &self.track.album_artist, &self.filed_album_artist),
        };

        self.credited = own.iter().map(|(key, _)| key.clone()).collect();
        self.credited_album = album
            .iter()
            .map(|(key, _)| key.clone())
            .filter(|key| !self.credited.contains(key))
            .collect();

        let mut credits = own;

        for (key, spelling) in album {
            if !credits.iter().any(|(held, _)| *held == key) {
                credits.push((key, spelling));
            }
        }
        credits
    }

    fn grouping_artist(&self) -> (&str, &str) {
        if self.filed_album_artist.is_empty() {
            (&self.track.artist, &self.filed_artist)
        } else {
            (&self.track.album_artist, &self.filed_album_artist)
        }
    }
}

pub(crate) struct AlbumGroup {
    pub(crate) key: String,
    various_artists: bool,
    pub(crate) title: String,
    pub(crate) artist: String,
    title_name: Name,
    artist_name: Name,
    pub(crate) filed_title: String,
    pub(crate) filed_artist: String,
    year: Option<i32>,
    label: Option<Interned>,
    catalogue: Option<Interned>,
    pub(crate) rows: Vec<usize>,
    duration_ms: u64,
    plays: usize,
    added: u64,
    pub(crate) artwork_track: u64,
}

impl AlbumGroup {
    fn first(key: String, row: &Row) -> Self {
        let (artist, filed_artist) = row.grouping_artist();

        Self {
            key,
            various_artists: false,
            title: row.track.album.clone(),
            artist: artist.to_owned(),
            title_name: Name::of(&row.track.album),
            artist_name: Name::of(artist),
            filed_title: row.filed_album.clone(),
            filed_artist: filed_artist.to_owned(),
            year: None,
            label: None,
            catalogue: None,
            rows: Vec::new(),
            duration_ms: 0,
            plays: 0,
            added: 0,
            artwork_track: 0,
        }
    }

    fn settle(&mut self, rows: &[Row], album_credits: &[(Option<Interned>, Option<Interned>)]) {
        self.rows
            .sort_by(|one, other| in_album_order(&rows[*one], &rows[*other]));

        let held = || self.rows.iter().map(|at| &rows[*at]);

        let mut owners: Vec<&str> = held().map(|row| row.grouping_artist().1).collect();

        owners.sort_unstable();
        owners.dedup();

        if owners.len() > 1 {
            let various = words::search::various_artists();

            self.various_artists = true;
            self.artist = various.to_owned();
            self.artist_name = Name::of(various);
            self.filed_artist = folded_letters(various);
        }

        self.year = held().filter_map(|row| row.year).min();
        self.label = self.rows.iter().find_map(|at| album_credits[*at].0);
        self.catalogue = self.rows.iter().find_map(|at| album_credits[*at].1);
        self.duration_ms = held().map(|row| row.track.duration_ms).sum();
        self.plays = held().map(Row::plays).sum();
        self.added = held().map(|row| row.track.id).max().unwrap_or_default();
        self.artwork_track = pictured_among(held());
    }

    pub(crate) fn has_a_picture(&self, rows: &[Row]) -> bool {
        self.rows.iter().any(|at| rows[*at].track.art_revision > 0)
    }

    fn names(&self) -> [(Field, &Name); 3] {
        [
            (Field::Album, &self.title_name),
            (Field::Artist, &self.artist_name),
            (Field::AlbumArtist, &self.artist_name),
        ]
    }

    fn hit(&self) -> AlbumHit {
        AlbumHit {
            key: self.key.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            year: self.year.and_then(|year| u32::try_from(year).ok()),
            songs: counted(self.rows.len()),
            duration_ms: self.duration_ms,
            artwork_track: self.artwork_track,
            various_artists: self.various_artists,
        }
    }
}

pub(crate) struct ArtistGroup {
    pub(crate) name: String,
    pub(crate) filed: String,
    name_words: Name,
    spellings: HashMap<String, usize>,
    pub(crate) rows: Vec<usize>,
    albums: usize,
    year: Option<i32>,
    plays: usize,
    added: u64,
    artwork_track: u64,
}

impl ArtistGroup {
    fn named(filed: String) -> Self {
        Self {
            name: String::new(),
            filed,
            name_words: Name::default(),
            spellings: HashMap::new(),
            rows: Vec::new(),
            albums: 0,
            year: None,
            plays: 0,
            added: 0,
            artwork_track: 0,
        }
    }

    fn settle(&mut self, rows: &[Row], albums: &[AlbumGroup]) {
        self.name = self
            .spellings
            .drain()
            .max_by(|(one, one_rows), (other, other_rows)| {
                (marks_in(one), one_rows, Reverse(one)).cmp(&(
                    marks_in(other),
                    other_rows,
                    Reverse(other),
                ))
            })
            .map(|(spelling, _)| spelling.trim().to_owned())
            .unwrap_or_default();
        self.name_words = Name::of(&self.name);
        self.rows
            .sort_by(|one, other| in_artist_order(&rows[*one], &rows[*other], albums));

        let held = || self.rows.iter().map(|at| &rows[*at]);

        let mut albums_held: Vec<usize> = held().filter_map(|row| row.album_group).collect();

        albums_held.sort_unstable();
        albums_held.dedup();
        self.albums = albums_held.len();
        self.year = held().filter_map(|row| row.year).max();
        self.plays = held().map(Row::plays).sum();
        self.added = held().map(|row| row.track.id).max().unwrap_or_default();
        self.artwork_track = pictured_among(held());
    }

    fn hit(&self) -> ArtistHit {
        ArtistHit {
            name: self.name.clone(),
            songs: counted(self.rows.len()),
            albums: counted(self.albums),
            artwork_track: self.artwork_track,
        }
    }
}

pub(crate) struct Index {
    revision: u64,
    pub(crate) rows: Vec<Row>,
    pub(crate) albums: Vec<AlbumGroup>,
    album_at: HashMap<String, usize>,
    pub(crate) artists: Vec<ArtistGroup>,
    artist_at: HashMap<String, usize>,
    listed: Vec<Listed>,
    spellings: OnceLock<Spellings>,
}

impl Index {
    fn stored(catalog: &Catalog) -> Result<Vec<Stored>> {
        let mut heard: HashMap<u64, Vec<i64>> = HashMap::new();
        let mut after = 0_i64;

        loop {
            let page = {
                let connection = catalog.0.lock();
                let mut listens = connection
                    .prepare_cached("SELECT id, track, began FROM listens WHERE id > ?1 AND counted = 1 AND track IS NOT NULL ORDER BY id LIMIT ?2")
                    .map_err(read_error)?;
                listens
                    .query_map(params![after, STORED_PAGE], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, i64>(1)? as u64,
                            row.get::<_, i64>(2)?,
                        ))
                    })
                    .map_err(read_error)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(read_error)?
            };
            let Some(&(last, _, _)) = page.last() else {
                break;
            };

            after = last;

            for (_, track, began) in page {
                heard.entry(track).or_default().push(began);
            }
        }

        let mut stored = Vec::new();
        let mut after = 0_i64;

        loop {
            let page = {
                let connection = catalog.0.lock();
                let mut documents = connection
                    .prepare_cached("SELECT * FROM documents WHERE missing = 0 AND id > ?1 ORDER BY id LIMIT ?2")
                    .map_err(read_error)?;
                documents
                    .query_map(params![after, STORED_PAGE], |row| {
                        Ok((
                            read(row)?,
                            row.get::<_, Option<i64>>("added")?,
                            row.get::<_, String>("composer")?,
                            row.get::<_, String>("label")?,
                            row.get::<_, String>("catalog_number")?,
                        ))
                    })
                    .map_err(read_error)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(read_error)?
            };
            let Some(last) = page.last().map(|(track, ..)| track.id) else {
                break;
            };

            after = last as i64;
            stored.extend(page.into_iter().map(
                |(track, added, composer, label, catalog_number)| Stored {
                    heard: heard.remove(&track.id).unwrap_or_default(),
                    track,
                    added,
                    composer,
                    label,
                    catalog_number,
                },
            ));
        }
        Ok(stored)
    }

    fn gathered(stored: Vec<Stored>, revision: u64) -> Self {
        let mut interner = Interner::default();
        let mut rows = Vec::with_capacity(stored.len());
        let mut album_credits = Vec::with_capacity(stored.len());

        for stored in stored {
            let (row, credits) = Row::of(stored, &mut interner);

            rows.push(row);
            album_credits.push(credits);
        }

        let (albums, album_at) = albums_of(&mut rows, &album_credits);
        let listed = interner.into_entries();

        let mut artists: Vec<ArtistGroup> = Vec::new();
        let mut artist_at: HashMap<String, usize> = HashMap::new();
        let known = KnownArtists::holding(
            rows.iter()
                .flat_map(|row| [row.track.artist.as_str(), row.track.album_artist.as_str()]),
        );

        for (at, row) in rows.iter_mut().enumerate() {
            for (filed, spelling) in row.credit(&known) {
                let group = *artist_at.entry(filed.clone()).or_insert_with(|| {
                    artists.push(ArtistGroup::named(filed));
                    artists.len() - 1
                });
                let artist = &mut artists[group];

                artist.rows.push(at);
                *artist.spellings.entry(spelling).or_default() += 1;
            }
        }

        for artist in &mut artists {
            artist.settle(&rows, &albums);
        }

        Self {
            revision,
            rows,
            albums,
            album_at,
            artists,
            artist_at,
            listed,
            spellings: OnceLock::new(),
        }
    }

    fn listed(&self, id: Interned) -> &Listed {
        &self.listed[id.0.get() as usize - 1]
    }

    pub(crate) fn artists_heard(&self) -> Vec<ArtistHeard> {
        self.artists
            .iter()
            .map(|group| ArtistHeard {
                name: group.name.clone(),
                plays: group.plays as i64,
                held: group.rows.len() as i64,
                last_played: group
                    .rows
                    .iter()
                    .filter_map(|at| self.rows[*at].played())
                    .max()
                    .map(moment),
            })
            .collect()
    }

    pub(crate) fn genres_of_artists(&self) -> Vec<(String, String)> {
        let mut shelved: HashSet<(&str, &str)> = HashSet::new();

        for row in &self.rows {
            let (artist, genre) = (row.track.artist.trim(), row.track.genre.trim());

            if !artist.is_empty() && !genre.is_empty() {
                shelved.insert((artist, genre));
            }
        }

        shelved
            .into_iter()
            .map(|(artist, genre)| (artist.to_owned(), genre.to_owned()))
            .collect()
    }

    pub(crate) fn years_held(&self) -> Vec<(i32, u64)> {
        let mut held: HashMap<i32, u64> = HashMap::new();

        for year in self.rows.iter().filter_map(|row| row.year) {
            *held.entry(year).or_default() += 1;
        }

        held.into_iter().collect()
    }

    pub(crate) fn genres_held(&self) -> Vec<(String, u64)> {
        let mut held: HashMap<&str, u64> = HashMap::new();

        for row in &self.rows {
            let genre = row.track.genre.trim();

            if !genre.is_empty() {
                *held.entry(genre).or_default() += 1;
            }
        }

        held.into_iter()
            .map(|(genre, rows)| (genre.to_owned(), rows))
            .collect()
    }

    pub(crate) fn genres_of_years(&self) -> Vec<(i32, String, u64)> {
        let mut held: HashMap<(i32, &str), u64> = HashMap::new();

        for row in &self.rows {
            let genre = row.track.genre.trim();

            if let Some(year) = row.year
                && !genre.is_empty()
            {
                *held.entry((year, genre)).or_default() += 1;
            }
        }

        held.into_iter()
            .map(|((year, genre), rows)| (year, genre.to_owned(), rows))
            .collect()
    }

    pub(crate) fn genres_played(&self) -> Vec<(String, u64)> {
        let mut played: HashMap<&str, u64> = HashMap::new();

        for row in &self.rows {
            let genre = row.track.genre.trim();

            if !genre.is_empty() && row.plays() > 0 {
                *played.entry(genre).or_default() += row.plays() as u64;
            }
        }

        played
            .into_iter()
            .map(|(genre, plays)| (genre.to_owned(), plays))
            .collect()
    }

    fn spellings(&self) -> &Spellings {
        self.spellings.get_or_init(|| {
            let mut spellings = Spellings::default();

            for row in &self.rows {
                let track = &row.track;

                spellings.taking(Column::Title, &track.title);
                spellings.taking(Column::Artist, &track.artist);
                spellings.taking(Column::Artist, &track.album_artist);
                spellings.taking(Column::Album, &track.album);
                spellings.taking(Column::Genre, &track.genre);

                if let Some(id) = row.composer {
                    for composer in self.listed(id).raw.split(LISTED_APART_BY) {
                        spellings.taking(Column::Composer, composer);
                    }
                }
            }

            for album in &self.albums {
                if let Some(id) = album.label {
                    spellings.taking(Column::Label, &self.listed(id).raw);
                }
            }
            spellings
        })
    }

    fn ranked(&self, asking: &Asking, sung: Option<&Sung>) -> Vec<usize> {
        let mut found: Vec<(Standing, usize)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(at, row)| {
                asking
                    .standing(self, row, sung.and_then(|sung| sung.of(row)))
                    .map(|standing| (standing, at))
            })
            .collect();

        found.sort_unstable_by(|(one_standing, one), (other_standing, other)| {
            let (one, other) = (&self.rows[*one], &self.rows[*other]);
            in_ranked_order((*one_standing, one), (*other_standing, other))
                .then(one.track.id.cmp(&other.track.id))
        });

        found.into_iter().map(|(_, at)| at).collect()
    }

    fn pictured_among(&self, found: &[usize]) -> Vec<u64> {
        let mut pictured: Vec<usize> = Vec::new();

        for at in found.iter().copied().take(LISTED_AT_MOST as usize) {
            if pictured.len() == PICTURED_BY_AT_MOST {
                break;
            }

            let Some(album) = self.rows[at].album_group else {
                continue;
            };

            if !pictured.contains(&album) && self.albums[album].has_a_picture(&self.rows) {
                pictured.push(album);
            }
        }

        pictured
            .into_iter()
            .map(|album| self.albums[album].artwork_track)
            .collect()
    }

    fn albums_among(&self, found: &[usize], asking: &Asking, most: usize) -> Vec<AlbumHit> {
        let held = first_seen(
            found.iter().filter_map(|row| self.rows[*row].album_group),
            self.albums.len(),
        );

        named_first(held, most, |group| {
            asking.name_fit(&self.albums[group].names())
        })
        .into_iter()
        .map(|group| self.albums[group].hit())
        .collect()
    }

    fn artists_among(&self, found: &[usize], asking: &Asking, most: usize) -> Vec<ArtistHit> {
        let credited = found.iter().flat_map(|row| {
            let row = &self.rows[*row];
            row.artists_credited()
                .filter_map(|filed| self.artist_at.get(filed).copied())
        });
        let held = first_seen(credited, self.artists.len());

        named_first(held, most, |group| {
            asking.name_fit(&[(Field::Artist, &self.artists[group].name_words)])
        })
        .into_iter()
        .map(|group| self.artists[group].hit())
        .collect()
    }

    fn tracks_at(&self, rows: &[usize]) -> Vec<Track> {
        rows.iter().map(|at| self.rows[*at].track.clone()).collect()
    }
}

struct Stored {
    track: Track,
    heard: Vec<i64>,
    added: Option<i64>,
    composer: String,
    label: String,
    catalog_number: String,
}

pub(crate) struct Studied {
    stamp: StudiedStamp,
    fake: HashSet<u64>,
    suspect: HashSet<u64>,
    misnamed: HashSet<u64>,
    felt: HashMap<u64, Felt>,
}

struct Felt {
    tempo: Option<f64>,
    key: Option<u8>,
    energy: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
struct StudiedStamp {
    judged: (i64, i64, i64, i64),
    felt: (f64, f64, f64),
}

impl Studied {
    fn stamp_of(connection: &Connection) -> rusqlite::Result<StudiedStamp> {
        connection.query_row(
            "SELECT count(*), coalesce(sum(CASE verdict WHEN ?1 THEN track ELSE 0 END), 0), coalesce(sum(CASE verdict WHEN ?2 THEN track ELSE 0 END), 0), coalesce(sum(CASE agreement WHEN ?3 THEN track ELSE 0 END), 0), total(track * tempo), total(track * (musical_key + 1)), total(track * energy) FROM studies",
            params![
                Verdict::Fake.as_str(),
                Verdict::Suspect.as_str(),
                Agreement::Disagrees.as_str()
            ],
            |row| {
                Ok(StudiedStamp {
                    judged: (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?),
                    felt: (row.get(4)?, row.get(5)?, row.get(6)?),
                })
            },
        )
    }

    fn felt_of(connection: &Connection) -> rusqlite::Result<HashMap<u64, Felt>> {
        connection
            .prepare(
                "SELECT track, tempo, musical_key, energy FROM studies
                  WHERE tempo IS NOT NULL OR musical_key IS NOT NULL OR energy IS NOT NULL",
            )?
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)? as u64,
                    Felt {
                        tempo: row.get(1)?,
                        key: row
                            .get::<_, Option<i64>>(2)?
                            .and_then(|code| u8::try_from(code).ok()),
                        energy: row.get(3)?,
                    },
                ))
            })?
            .collect()
    }

    fn read(connection: &Connection, stamp: StudiedStamp) -> rusqlite::Result<Self> {
        let mut query =
            connection.prepare("SELECT track, verdict FROM studies WHERE verdict IN (?1, ?2)")?;

        let judged = query
            .query_map(
                params![Verdict::Fake.as_str(), Verdict::Suspect.as_str()],
                |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, String>(1)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let misnamed = connection
            .prepare("SELECT track FROM studies WHERE agreement = ?1")?
            .query_map([Agreement::Disagrees.as_str()], |row| {
                Ok(row.get::<_, i64>(0)? as u64)
            })?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        let held = |verdict: Verdict| {
            judged
                .iter()
                .filter(|(_, judgement)| judgement == verdict.as_str())
                .map(|(track, _)| *track)
                .collect()
        };

        Ok(Self {
            stamp,
            fake: held(Verdict::Fake),
            suspect: held(Verdict::Suspect),
            misnamed,
            felt: Self::felt_of(connection)?,
        })
    }
}

struct Sung {
    stamp: SungStamp,
    words: HashMap<u64, Name>,
}

type SungStamp = (i64, i64, i64);

impl Sung {
    fn stamp_of(connection: &Connection) -> rusqlite::Result<SungStamp> {
        connection.query_row(
            "SELECT count(*), coalesce(sum(asked), 0), coalesce(sum(length(text)), 0) FROM lyrics",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
    }

    fn read(connection: &Connection, stamp: SungStamp) -> rusqlite::Result<Self> {
        let mut query =
            connection.prepare("SELECT track, text FROM lyrics WHERE text IS NOT NULL")?;

        let words = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)? as u64,
                    Name::of(&without_stamps(&row.get::<_, String>(1)?)),
                ))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;

        Ok(Self { stamp, words })
    }

    fn of(&self, row: &Row) -> Option<&Name> {
        self.words.get(&row.track.id)
    }
}

struct Narrowing {
    genre: String,
    artist: String,
    album: String,
    minimum_rate: u32,
    minimum_bits: u32,
    favourites: bool,
    unplayed: bool,
    played: bool,
}

impl Narrowing {
    fn of(filter: &TrackFilter) -> Self {
        Self {
            genre: folded_letters(filter.genre.trim()),
            artist: folded_letters(filter.artist.trim()),
            album: folded_letters(filter.album.trim()),
            minimum_rate: filter.minimum_rate,
            minimum_bits: filter.minimum_bits,
            favourites: filter.favourites,
            unplayed: filter.unplayed,
            played: filter.played,
        }
    }

    fn admits(&self, row: &Row) -> bool {
        (self.genre.is_empty() || row.filed_genre == self.genre)
            && (self.artist.is_empty() || row.credited.contains(&self.artist))
            && (self.album.is_empty() || row.filed_album == self.album)
            && row.track.rate >= self.minimum_rate
            && row.track.bits.unwrap_or(0) >= self.minimum_bits
            && (!self.favourites || row.track.favourite)
            && (!self.unplayed || row.heard.is_empty())
            && (!self.played || !row.heard.is_empty())
    }
}

fn in_track_order(order: TrackOrder, one: &Row, other: &Row) -> Ordering {
    match order {
        TrackOrder::Title => one.filed_title.cmp(&other.filed_title),
        TrackOrder::Album => (&one.filed_album, &one.filed_album_artist)
            .cmp(&(&other.filed_album, &other.filed_album_artist))
            .then_with(|| placed(one).cmp(&placed(other))),
        TrackOrder::Artist => (&one.filed_artist, &one.filed_album)
            .cmp(&(&other.filed_artist, &other.filed_album))
            .then_with(|| placed(one).cmp(&placed(other))),
        TrackOrder::Duration => one.track.duration_ms.cmp(&other.track.duration_ms),
        TrackOrder::Added => one.track.id.cmp(&other.track.id),
        TrackOrder::Plays => one.plays().cmp(&other.plays()),
        TrackOrder::Played => one.played().cmp(&other.played()),
    }
}

fn in_ranked_order(one: (Standing, &Row), other: (Standing, &Row)) -> Ordering {
    let ((one_standing, one), (other_standing, other)) = (one, other);

    other_standing
        .cmp(&one_standing)
        .then(other.track.favourite.cmp(&one.track.favourite))
        .then(other.plays().cmp(&one.plays()))
        .then_with(|| one.filed_title.cmp(&other.filed_title))
}

fn in_saved_order(
    sort: SortOrder,
    (one, other): (&Row, &Row),
    asking: &Asking,
    tuning: Tuning,
) -> Ordering {
    let titles_falling = || other.filed_title.cmp(&one.filed_title);

    match sort {
        SortOrder::Relevance
        | SortOrder::Later(_)
        | SortOrder::AlbumThenTrack
        | SortOrder::Album => in_track_order(TrackOrder::Album, one, other),

        SortOrder::InTune => {
            let studied = asking.studied.as_deref();

            tuning
                .nearer(figures_of(studied, one), figures_of(studied, other))
                .then(other.plays().cmp(&one.plays()))
                .then_with(|| in_track_order(TrackOrder::Album, one, other))
        }

        SortOrder::Title => in_track_order(TrackOrder::Title, one, other),
        SortOrder::Artist => in_track_order(TrackOrder::Artist, one, other),
        SortOrder::DateAdded => one
            .added
            .cmp(&other.added)
            .then(other.track.id.cmp(&one.track.id)),
        SortOrder::Duration => in_track_order(TrackOrder::Duration, one, other),
        SortOrder::Plays => one.plays().cmp(&other.plays()).then_with(titles_falling),
        SortOrder::Played => one.played().cmp(&other.played()).then_with(titles_falling),
        SortOrder::Favourited => one
            .track
            .favourite
            .cmp(&other.track.favourite)
            .then_with(titles_falling),
        SortOrder::Format => in_format_order(one)
            .cmp(&in_format_order(other))
            .then_with(|| placed(one).cmp(&placed(other)))
            .then(one.track.id.cmp(&other.track.id)),

        SortOrder::PlaysThisMonth => {
            let since = asking.now.saturating_sub(seconds_of(A_MONTH_OF_PLAYS));
            let lately = |row: &Row| row.heard.iter().filter(|at| **at >= since).count();
            lately(one)
                .cmp(&lately(other))
                .then(one.plays().cmp(&other.plays()))
                .then_with(titles_falling)
        }
    }
}

fn figures_of(studied: Option<&Studied>, row: &Row) -> HeardFigures {
    studied
        .and_then(|studied| studied.felt.get(&row.track.id))
        .map_or_else(HeardFigures::default, |felt| HeardFigures {
            key: felt.key.and_then(MusicalKey::from_code),
            tempo: felt.tempo,
        })
}

fn in_format_order(row: &Row) -> (bool, i64, u32, u32) {
    (
        row.codec.is_lossless(),
        resonate_library::codec_code(row.codec),
        row.track.bits.unwrap_or(0),
        row.track.rate,
    )
}

fn placed(row: &Row) -> (u32, u32) {
    (
        row.track.disc_number.unwrap_or(FIRST_DISC),
        row.track.track_number.unwrap_or(0),
    )
}

fn in_album_order(one: &Row, other: &Row) -> Ordering {
    let numbered = |row: &Row| row.track.track_number.is_none();

    numbered(one)
        .cmp(&numbered(other))
        .then_with(|| placed(one).cmp(&placed(other)))
        .then_with(|| one.filed_title.cmp(&other.filed_title))
        .then(one.track.id.cmp(&other.track.id))
}

fn in_artist_order(one: &Row, other: &Row, albums: &[AlbumGroup]) -> Ordering {
    let filed = |row: &Row| {
        row.album_group.map(|group| {
            let album = &albums[group];
            (album.year.is_none(), album.year, &album.filed_title, group)
        })
    };

    filed(one)
        .is_none()
        .cmp(&filed(other).is_none())
        .then_with(|| filed(one).cmp(&filed(other)))
        .then_with(|| in_album_order(one, other))
}

pub(crate) fn album_order(
    order: CollectionOrder,
    one: &AlbumGroup,
    other: &AlbumGroup,
) -> Ordering {
    let by_title = || {
        (&one.filed_title, &one.filed_artist, &one.key).cmp(&(
            &other.filed_title,
            &other.filed_artist,
            &other.key,
        ))
    };

    match order {
        CollectionOrder::Alphabetical => by_title(),
        CollectionOrder::Artist => (&one.filed_artist, one.year.is_none(), one.year)
            .cmp(&(&other.filed_artist, other.year.is_none(), other.year))
            .then_with(by_title),
        CollectionOrder::Year => (one.year.is_none(), Reverse(one.year))
            .cmp(&(other.year.is_none(), Reverse(other.year)))
            .then_with(by_title),
        CollectionOrder::Added => other.added.cmp(&one.added).then_with(by_title),
        CollectionOrder::Plays => other.plays.cmp(&one.plays).then_with(by_title),
    }
}

pub(crate) fn artist_order(
    order: CollectionOrder,
    one: &ArtistGroup,
    other: &ArtistGroup,
) -> Ordering {
    let by_name =
        || (one.filed.is_empty(), &one.filed).cmp(&(other.filed.is_empty(), &other.filed));

    match order {
        CollectionOrder::Alphabetical | CollectionOrder::Artist => by_name(),
        CollectionOrder::Year => (one.year.is_none(), Reverse(one.year))
            .cmp(&(other.year.is_none(), Reverse(other.year)))
            .then_with(by_name),
        CollectionOrder::Added => other.added.cmp(&one.added).then_with(by_name),
        CollectionOrder::Plays => other.plays.cmp(&one.plays).then_with(by_name),
    }
}

fn first_seen(groups: impl Iterator<Item = usize>, count: usize) -> Vec<usize> {
    let mut seen = vec![false; count];

    groups
        .filter(|group| !std::mem::replace(&mut seen[*group], true))
        .collect()
}

fn named_first(groups: Vec<usize>, most: usize, fit: impl Fn(usize) -> Option<Fit>) -> Vec<usize> {
    let mut weighed: Vec<(Option<Fit>, usize)> = groups
        .into_iter()
        .map(|group| (fit(group), group))
        .collect();

    weighed.sort_by_key(|(fit, _)| Reverse(*fit));

    weighed
        .into_iter()
        .take(most)
        .map(|(_, group)| group)
        .collect()
}

fn albums_of(
    rows: &mut [Row],
    album_credits: &[(Option<Interned>, Option<Interned>)],
) -> (Vec<AlbumGroup>, HashMap<String, usize>) {
    let mut keys: Vec<String> = Vec::new();
    let mut key_at: HashMap<String, usize> = HashMap::new();
    let mut keyed_rows: Vec<Vec<usize>> = Vec::new();

    for (at, row) in rows.iter().enumerate() {
        if row.filed_album.is_empty() {
            continue;
        }

        let key = keyed(&row.filed_album, row.grouping_artist().1);
        let provisional = *key_at.entry(key.clone()).or_insert_with(|| {
            keys.push(key);
            keyed_rows.push(Vec::new());
            keys.len() - 1
        });

        keyed_rows[provisional].push(at);
    }

    let mut gathering = Gathering::of(keys.len());
    let mut met: HashMap<Meeting, usize> = HashMap::new();

    for (provisional, held) in keyed_rows.iter().enumerate() {
        for at in held {
            for meeting in meetings(&rows[*at]) {
                match met.get(&meeting) {
                    Some(other) => gathering.join(*other, provisional),

                    None => {
                        met.insert(meeting, provisional);
                    }
                }
            }
        }
    }

    let mut albums: Vec<AlbumGroup> = Vec::new();
    let mut group_of_root: HashMap<usize, usize> = HashMap::new();
    let mut album_at: HashMap<String, usize> = HashMap::new();
    let mut by_size: Vec<usize> = (0..keys.len()).collect();

    by_size.sort_by_key(|provisional| (Reverse(keyed_rows[*provisional].len()), *provisional));

    for provisional in by_size {
        let root = gathering.root(provisional);
        let group = *group_of_root.entry(root).or_insert_with(|| {
            let first = &rows[keyed_rows[provisional][0]];

            albums.push(AlbumGroup::first(keys[provisional].clone(), first));
            albums.len() - 1
        });

        album_at.insert(keys[provisional].clone(), group);

        for at in &keyed_rows[provisional] {
            albums[group].rows.push(*at);
            rows[*at].album_group = Some(group);
        }
    }

    for album in &mut albums {
        album.settle(rows, album_credits);
    }

    (albums, album_at)
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Meeting {
    Release(String),
    Sleeve { album: String, folder: String },
}

fn meetings(row: &Row) -> Vec<Meeting> {
    let release = row
        .track
        .release
        .as_deref()
        .map(str::trim)
        .filter(|release| !release.is_empty())
        .map(|release| Meeting::Release(release.to_ascii_lowercase()));
    let sleeve = sleeve_of(&row.track.uri).map(|folder| Meeting::Sleeve {
        album: row.filed_album.clone(),
        folder,
    });

    [release, sleeve].into_iter().flatten().collect()
}

struct Gathering {
    parent: Vec<usize>,
}

impl Gathering {
    fn of(count: usize) -> Self {
        Self {
            parent: (0..count).collect(),
        }
    }

    fn root(&mut self, at: usize) -> usize {
        let mut root = at;

        while self.parent[root] != root {
            root = self.parent[root];
        }

        let mut walked = at;

        while self.parent[walked] != root {
            let next = self.parent[walked];

            self.parent[walked] = root;
            walked = next;
        }
        root
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.root(one), self.root(other));

        if one != other {
            self.parent[one.max(other)] = one.min(other);
        }
    }
}

const ANDROID_TREE: &str = "/tree/";
const ANDROID_DOCUMENT: &str = "/document/";
const SCHEME_ENDS: &str = "://";

fn sleeve_of(uri: &str) -> Option<String> {
    let folder = match uri.split_once(ANDROID_DOCUMENT) {
        Some((before, document)) => {
            let document = unescaped(document);
            let (folder, _) = document.rsplit_once('/')?;
            let tree = before
                .split_once(ANDROID_TREE)
                .map(|(_, tree)| unescaped(tree.split('/').next().unwrap_or_default()));

            if tree.as_deref() == Some(folder) {
                return None;
            }
            folder.to_owned()
        }

        None => {
            let (_, held) = uri.split_once(SCHEME_ENDS)?;
            let (folder, _) = held.rsplit_once('/')?;

            if !folder.contains('/') {
                return None;
            }
            folder
                .split('/')
                .map(unescaped)
                .collect::<Vec<_>>()
                .join("/")
        }
    };

    match folder.rsplit_once('/') {
        Some((parent, last)) if disc_in_folder(last).is_some() => Some(parent.to_owned()),
        _ => Some(folder),
    }
}

fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut kept = Vec::with_capacity(bytes.len());
    let mut at = 0;

    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| bytes.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                kept.push(byte);
                at += 3;
            }

            None => {
                kept.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

fn named_apart(known: &KnownArtists, credit: &str, filed: &str) -> Vec<(String, String)> {
    match known.credited(credit.trim()).as_slice() {
        named @ [_, _, ..] => named
            .iter()
            .map(|name| (folded_letters(name), (*name).to_owned()))
            .collect(),
        _ => vec![(filed.to_owned(), credit.to_owned())],
    }
}

fn keyed(filed_album: &str, filed_artist: &str) -> String {
    format!("{filed_album}{BETWEEN_KEY_PARTS}{filed_artist}")
}

fn pictured_among<'a>(mut rows: impl Iterator<Item = &'a Row> + Clone) -> u64 {
    rows.clone()
        .find(|row| row.track.art_revision > 0)
        .or_else(|| rows.next())
        .map_or(0, |row| row.track.id)
}

fn pieces_of(text: &str) -> Vec<Box<str>> {
    folded_letters(text)
        .split(|letter: char| !is_lettered(letter))
        .filter(|piece| !piece.is_empty())
        .map(Box::from)
        .collect()
}

fn without_stamps(text: &str) -> String {
    let mut words = String::with_capacity(text.len());
    let mut closing = None;

    for letter in text.chars() {
        match (closing, letter) {
            (Some(close), _) if letter == close => closing = None,
            (Some(_), _) => {}
            (None, '[') => closing = Some(']'),
            (None, '<') => closing = Some('>'),
            (None, _) => words.push(letter),
        }
    }

    words
}

fn year_of(date: &str) -> Option<i32> {
    let digits: String = date
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .take(YEAR_DIGITS)
        .collect();

    (digits.len() == YEAR_DIGITS)
        .then(|| digits.parse().ok())
        .flatten()
}

pub(crate) fn codec_named(codec: &str) -> Codec {
    Codec::ALL
        .into_iter()
        .find(|known| known.as_str().eq_ignore_ascii_case(codec))
        .unwrap_or(Codec::Unknown)
}

fn marks_in(spelling: &str) -> usize {
    spelling.chars().filter(|letter| !letter.is_ascii()).count()
}

fn moment(seconds: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds.max(0).unsigned_abs())
}

fn seconds_of(age: Duration) -> i64 {
    i64::try_from(age.as_secs()).unwrap_or(i64::MAX)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, seconds_of)
}

fn read_error(source: rusqlite::Error) -> Error {
    Error::store(StoreOp::Read, source)
}

fn counted(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn utf16_units_before(text: &str, byte: usize) -> u32 {
    counted(
        text.get(..byte)
            .map_or(0, |before| before.encode_utf16().count()),
    )
}

#[cfg(test)]
mod tests {
    use std::{path::Path, time::Instant};

    use rusqlite::params;

    use super::*;

    const SYNTHETIC_ROWS: usize = 20_000;

    const TIMED_RUNS: usize = 5;

    const SEARCH_BUDGET: Duration = if cfg!(debug_assertions) {
        Duration::from_millis(150)
    } else {
        Duration::from_millis(30)
    };

    struct Tagged<'a> {
        title: &'a str,
        artist: &'a str,
        album: &'a str,
        album_artist: &'a str,
        genre: &'a str,
        date: &'a str,
        composer: &'a str,
        label: &'a str,
        catalog_number: &'a str,
        disc: Option<u32>,
        number: Option<u32>,
    }

    const UNTAGGED: Tagged<'static> = Tagged {
        title: "",
        artist: "",
        album: "",
        album_artist: "",
        genre: "",
        date: "",
        composer: "",
        label: "",
        catalog_number: "",
        disc: None,
        number: None,
    };

    fn catalog() -> Catalog {
        Catalog::open(Path::new(":memory:")).expect("a catalog")
    }

    fn song(catalog: &Catalog, tagged: Tagged<'_>) -> Track {
        let track = catalog
            .upsert(Track {
                uri: format!(
                    "content://test/{}-{}.flac",
                    tagged.title,
                    catalog.revision()
                ),
                name: format!("{}.flac", tagged.title),
                title: tagged.title.into(),
                artist: tagged.artist.into(),
                album: tagged.album.into(),
                duration_ms: 200_000,
                rate: 44_100,
                codec: "FLAC".into(),
                ..Track::default()
            })
            .expect("an indexed song");

        catalog
            .0
            .lock()
            .execute(
                "UPDATE documents SET album_artist = ?2, genre = ?3, date = ?4, disc_number = ?5, track_number = ?6, composer = ?7, label = ?8, catalog_number = ?9 WHERE id = ?1",
                params![
                    track.id as i64,
                    tagged.album_artist,
                    tagged.genre,
                    tagged.date,
                    tagged.disc,
                    tagged.number,
                    tagged.composer,
                    tagged.label,
                    tagged.catalog_number
                ],
            )
            .expect("tags");
        catalog.track(track.id).expect("the tagged song")
    }

    fn titles(found: &[Track]) -> Vec<&str> {
        found.iter().map(|track| track.title.as_str()).collect()
    }

    fn library() -> Catalog {
        let catalog = catalog();

        for tagged in [
            Tagged {
                title: "Time",
                artist: "Example Band",
                album: "The Slow Tide of the Moon",
                genre: "Progressive Rock",
                date: "1973-03-01",
                ..UNTAGGED
            },
            Tagged {
                title: "Money",
                artist: "Example Band",
                album: "The Slow Tide of the Moon",
                genre: "Progressive Rock",
                date: "1973",
                ..UNTAGGED
            },
            Tagged {
                title: "Tidal Marks (Live)",
                artist: "Example Band",
                album: "Pulse",
                genre: "Progressive Rock",
                date: "1995",
                ..UNTAGGED
            },
            Tagged {
                title: "Lúna",
                artist: "Sölvi",
                album: "Seabrook",
                genre: "Electronic",
                date: "1997",
                ..UNTAGGED
            },
            Tagged {
                title: "Salt Road",
                artist: "Mira Dale",
                album: "Kelp River",
                genre: "Jazz",
                date: "1959",
                ..UNTAGGED
            },
            Tagged {
                title: "Slow Boat",
                artist: "Kestrel",
                album: "Salt Meadow",
                genre: "Electronic",
                date: "1998",
                ..UNTAGGED
            },
            Tagged {
                title: "Sugar Kiss",
                artist: "Kestrelle",
                album: "Winks & Kisses",
                genre: "Shoegaze",
                date: "2007",
                ..UNTAGGED
            },
            Tagged {
                title: "Money Over Water",
                artist: "Fourth Act",
                album: "Sisters in Oars",
                genre: "Rock",
                date: "1985",
                ..UNTAGGED
            },
            Tagged {
                title: "Restless Machine",
                artist: "Tideline",
                album: "Good Machine",
                genre: "Rock",
                date: "1997",
                ..UNTAGGED
            },
        ] {
            song(&catalog, tagged);
        }
        catalog
    }

    fn searched(catalog: &Catalog, text: &str) -> LibrarySearch {
        Searching::default()
            .search(catalog, text, 100)
            .expect("a search")
    }

    #[test]
    fn words_hold_in_any_order_and_the_whole_name_ranks_first() {
        let catalog = library();

        let found = searched(&catalog, "band example");

        assert_eq!(found.track_count, 3);
        assert_eq!(
            found.artists.first().map(|artist| artist.name.as_str()),
            Some("Example Band")
        );
        assert!(found.reads.is_empty());
    }

    #[test]
    fn an_unaccented_word_finds_the_accented_name() {
        let catalog = library();

        let found = searched(&catalog, "solvi luna");

        assert_eq!(titles(&found.tracks), vec!["Lúna"]);
    }

    #[test]
    fn a_title_named_whole_ranks_above_one_it_begins() {
        let catalog = library();

        let found = searched(&catalog, "money");

        assert_eq!(titles(&found.tracks), vec!["Money", "Money Over Water"]);
    }

    #[test]
    fn a_scope_a_range_a_denial_and_an_alternative_narrow() {
        let catalog = library();

        let jazz = searched(&catalog, "genre:jazz");
        let seventies = searched(&catalog, "year:1970-1979");
        let studio = searched(&catalog, "band -live");
        let either = searched(&catalog, "artist:kestrel or artist:tideline");

        assert_eq!(titles(&jazz.tracks), vec!["Salt Road"]);
        assert_eq!(jazz.reads, vec!["genre:jazz"]);
        assert_eq!(titles(&seventies.tracks), vec!["Money", "Time"]);
        assert_eq!(titles(&studio.tracks), vec!["Money", "Time"]);
        assert_eq!(either.track_count, 3);
    }

    #[test]
    fn a_whole_name_is_only_that_name() {
        let catalog = library();

        let whole = searched(&catalog, "artist:=Kestrel");
        let begun = searched(&catalog, "artist:kestrel");

        assert_eq!(titles(&whole.tracks), vec!["Slow Boat"]);
        assert_eq!(begun.track_count, 2);
    }

    #[test]
    fn a_term_the_documents_cannot_answer_holds_nothing_and_its_denial_everything() {
        let catalog = library();

        let hidden = searched(&catalog, "is:hidden");
        let not_hidden = searched(&catalog, "-is:hidden");
        let measured = searched(&catalog, "is:lossless codec:flac rate:44.1 length:3:20");

        assert_eq!(hidden.track_count, 0);
        assert_eq!(not_hidden.track_count, 9);
        assert_eq!(measured.track_count, 9);
    }

    #[test]
    fn songs_are_found_by_the_age_the_catalog_dated_them_and_an_undated_one_answers_neither_way() {
        let catalog = library();

        {
            let connection = catalog.0.lock();

            connection
                .execute(
                    "UPDATE documents SET added = unixepoch() - 30 * 86400 WHERE title IN ('Time', 'Money')",
                    [],
                )
                .expect("older songs");
            connection
                .execute("UPDATE documents SET added = NULL WHERE title = 'Lúna'", [])
                .expect("an undated song");
        }

        let recent = searched(&catalog, "added:<7d");
        let older = searched(&catalog, "added:>7d");
        let not_recent = searched(&catalog, "-added:<7d");

        assert_eq!(recent.track_count, 6);
        assert!(!titles(&recent.tracks).contains(&"Lúna"));
        assert_eq!(older.track_count, 2);
        assert!(
            titles(&older.tracks)
                .iter()
                .all(|title| ["Time", "Money"].contains(title))
        );
        assert_eq!(not_recent.track_count, 3);
    }

    #[test]
    fn songs_studied_as_fake_or_suspect_are_found_and_a_new_verdict_is_seen_at_once() {
        let catalog = library();
        let studying = |title: &str, verdict: Verdict| {
            catalog
                .0
                .lock()
                .execute(
                    "INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped)
                     SELECT id, ?2, 0.5, 0.1, 0.5, 0 FROM documents WHERE title = ?1
                     ON CONFLICT(track) DO UPDATE SET verdict = excluded.verdict",
                    params![title, verdict.as_str()],
                )
                .expect("a study");
        };
        let searching = Searching::default();

        let searched = |text: &str| searching.search(&catalog, text, 100).expect("a search");

        studying("Time", Verdict::Fake);
        studying("Money", Verdict::Suspect);
        studying("Lúna", Verdict::Genuine);

        let fake = searched("is:fake");
        let suspect = searched("is:suspect");
        let not_fake = searched("-is:fake");

        studying("Time", Verdict::Genuine);
        studying("Lúna", Verdict::Fake);

        let fake_again = searched("is:fake");

        assert_eq!(titles(&fake.tracks), vec!["Time"]);
        assert_eq!(titles(&suspect.tracks), vec!["Money"]);
        assert_eq!(not_fake.track_count, 8);
        assert_eq!(titles(&fake_again.tracks), vec!["Lúna"]);
    }

    #[test]
    fn songs_are_found_by_the_tempo_key_and_energy_their_study_heard_and_a_new_feel_is_seen_at_once()
     {
        let catalog = library();
        let feeling = |title: &str, bpm: Option<f64>, key: Option<&str>, energy: Option<f64>| {
            catalog
                .0
                .lock()
                .execute(
                    "INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, felt_under, tempo, musical_key, key_confidence, energy)
                     SELECT id, 'genuine', 0.5, 0.1, 0.5, 0, 1, ?2, ?3, 0.5, ?4 FROM documents WHERE title = ?1
                     ON CONFLICT(track) DO UPDATE SET tempo = excluded.tempo, musical_key = excluded.musical_key, energy = excluded.energy",
                    params![
                        title,
                        bpm,
                        key.and_then(MusicalKey::parse).map(MusicalKey::code),
                        energy
                    ],
                )
                .expect("a feel");
        };
        let searching = Searching::default();

        let searched = |text: &str| {
            let mut found: Vec<String> = searching
                .search(&catalog, text, 100)
                .expect("a search")
                .tracks
                .into_iter()
                .map(|track| track.title)
                .collect();

            found.sort_unstable();
            found
        };

        feeling("Time", Some(124.4), Some("Am"), Some(0.85));
        feeling("Money", Some(61.8), Some("C"), Some(0.2));
        feeling("Lúna", None, None, None);

        let at_124 = searched("bpm:124");
        let beside_124 = searched("bpm:~124");
        let a_minor = searched("key:Am");
        let beside_a_minor = searched("key:~8A");
        let lively = searched("energy:>=7");
        let calm = searched("energy:<=4");
        let not_at_124 = searched("-bpm:124").len();

        feeling("Lúna", Some(128.0), Some("Em"), Some(0.95));

        assert_eq!(at_124, vec!["Time"]);
        assert_eq!(beside_124, vec!["Money", "Time"]);
        assert_eq!(a_minor, vec!["Time"]);
        assert_eq!(beside_a_minor, vec!["Money", "Time"]);
        assert_eq!(lively, vec!["Time"]);
        assert_eq!(calm, vec!["Money"]);
        assert_eq!(not_at_124, 8);
        assert_eq!(searched("energy:>=7"), vec!["Lúna", "Time"]);
        assert_eq!(searched("key:~8A bpm:~124"), vec!["Lúna", "Money", "Time"]);
    }

    #[test]
    fn songs_whose_audio_was_heard_as_another_song_are_misnamed_and_a_new_hearing_is_seen_at_once()
    {
        let catalog = library();
        let studying = |title: &str| {
            catalog
                .0
                .lock()
                .execute(
                    "INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped)
                     SELECT id, ?2, 0.5, 0.1, 0.5, 0 FROM documents WHERE title = ?1",
                    params![title, Verdict::Genuine.as_str()],
                )
                .expect("a study");
        };
        let hearing = |title: &str, agreement: Agreement| {
            let id: i64 = catalog
                .0
                .lock()
                .query_row(
                    "SELECT id FROM documents WHERE title = ?1",
                    [title],
                    |row| row.get(0),
                )
                .expect("a document");

            catalog
                .keep_agreement(id as u64, agreement)
                .expect("an agreement");
        };
        let searching = Searching::default();

        let searched = |text: &str| searching.search(&catalog, text, 100).expect("a search");

        studying("Time");
        studying("Money");
        studying("Lúna");
        hearing("Time", Agreement::Disagrees);
        hearing("Money", Agreement::Agrees);
        hearing("Lúna", Agreement::Unheard);

        let misnamed = searched("is:misnamed");
        let not_misnamed = searched("-is:misnamed");

        hearing("Money", Agreement::Disagrees);

        let misnamed_again = searched("is:misnamed");

        assert_eq!(titles(&misnamed.tracks), vec!["Time"]);
        assert_eq!(not_misnamed.track_count, 8);
        assert_eq!(titles(&misnamed_again.tracks), vec!["Money", "Time"]);
    }

    #[test]
    fn a_prefix_is_completed_and_a_typo_corrected_from_the_catalog() {
        let catalog = library();

        let completing = searched(&catalog, "tideli");
        let mistyped = searched(&catalog, "tidelnie");

        assert!(
            completing
                .completions
                .iter()
                .any(|offer| offer == "Tideline")
        );
        assert_eq!(mistyped.track_count, 0);
        assert_eq!(mistyped.did_you_mean.as_deref(), Some("Tideline"));
    }

    #[test]
    fn a_fragment_inside_a_word_is_found() {
        let catalog = library();

        let found = searched(&catalog, "stles");

        assert_eq!(titles(&found.tracks), vec!["Restless Machine"]);
    }

    #[test]
    fn highlights_are_counted_in_utf16_units() {
        let accented = highlights("lun".into(), "Sölvi — Lúna".into(), SearchColumn::Title);
        let pictured = highlights("love".into(), "🎵 Love".into(), SearchColumn::Title);
        let elsewhere = highlights("artist:love".into(), "🎵 Love".into(), SearchColumn::Title);

        assert_eq!(accented, vec![TextRange { start: 8, end: 12 }]);
        assert_eq!(pictured, vec![TextRange { start: 3, end: 7 }]);
        assert!(elsewhere.is_empty());
    }

    fn filed(catalog: &Catalog, uri: &str, tagged: Tagged<'_>) -> Track {
        let track = song(catalog, tagged);

        catalog
            .0
            .lock()
            .execute(
                "UPDATE documents SET uri = ?2 WHERE id = ?1",
                params![track.id as i64, uri],
            )
            .expect("a filed song");
        catalog.track(track.id).expect("the filed song")
    }

    #[test]
    fn an_album_split_by_its_credits_or_discs_is_gathered_by_the_folder_holding_it() {
        let catalog = catalog();
        let searching = Searching::default();

        for (uri, title, artist) in [
            (
                "resonate-folder://local/Witcher%203/CD1/01.flac",
                "Geralt of Rivia",
                "Marcin Przybyłowicz",
            ),
            (
                "resonate-folder://local/Witcher%203/CD1/02.flac",
                "Silver for Monsters",
                "Mikolai Stroinski",
            ),
            (
                "resonate-folder://local/Witcher%203/Disc%202/01.flac",
                "Lady of the Lake",
                "Percival",
            ),
            (
                "resonate-folder://local/Elsewhere/01.flac",
                "A Stranger",
                "Percival",
            ),
        ] {
            filed(
                &catalog,
                uri,
                Tagged {
                    title,
                    artist,
                    album: if title == "A Stranger" {
                        "Another Album"
                    } else {
                        "The Witcher 3"
                    },
                    ..UNTAGGED
                },
            );
        }

        let albums = searching
            .albums(&catalog, CollectionOrder::Alphabetical)
            .expect("albums");
        let witcher = albums
            .iter()
            .find(|album| album.title == "The Witcher 3")
            .expect("the witcher");
        let by_percival =
            album_key("The Witcher 3".into(), "Percival".into(), String::new()).expect("a key");
        let reached = searching
            .album_tracks(&catalog, &by_percival)
            .expect("the gathered album");

        assert_eq!(albums.len(), 2);
        assert_eq!(witcher.songs, 3);
        assert_eq!(witcher.artist, words::search::various_artists());
        assert!(witcher.various_artists);
        assert_eq!(reached.len(), 3);
    }

    #[test]
    fn an_album_spread_over_folders_is_gathered_by_its_release_but_one_loose_in_a_root_stays_apart()
    {
        let catalog = catalog();
        let searching = Searching::default();
        let release = "b1a9c0e9-d987-4042-ae91-78d6a3267d69";

        for (uri, album) in [
            ("resonate-folder://local/A/one.flac", "Set (Disc 1)"),
            ("resonate-folder://local/B/two.flac", "Set (Disc 2)"),
            ("resonate-folder://local/three.flac", "Set (Disc 1)"),
        ] {
            let track = filed(
                &catalog,
                uri,
                Tagged {
                    title: uri,
                    artist: "Artist",
                    album,
                    ..UNTAGGED
                },
            );

            if !uri.ends_with("three.flac") {
                catalog
                    .0
                    .lock()
                    .execute(
                        "UPDATE documents SET release = ?2 WHERE id = ?1",
                        params![track.id as i64, release],
                    )
                    .expect("a release");
            }
        }

        let albums = searching
            .albums(&catalog, CollectionOrder::Alphabetical)
            .expect("albums");

        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].songs, 3);
    }

    #[test]
    fn a_song_is_filed_in_the_folder_holding_its_disc_and_nowhere_when_loose_in_a_root() {
        assert_eq!(
            sleeve_of("resonate-folder://local/Witcher%203/CD%202/01.flac").as_deref(),
            Some("local/Witcher 3")
        );
        assert_eq!(sleeve_of("resonate-folder://local/01.flac"), None);
        assert_eq!(
            sleeve_of("content://com.android.externalstorage.documents/tree/primary%3AMusic/document/primary%3AMusic%2FAlbum%2F01.flac").as_deref(),
            Some("primary:Music/Album")
        );
        assert_eq!(
            sleeve_of(
                "content://com.android.externalstorage.documents/tree/primary%3AMusic/document/primary%3AMusic%2F01.flac"
            ),
            None
        );
    }

    #[test]
    fn an_album_artist_is_asked_apart_from_the_songs_artist() {
        let catalog = catalog();

        for tagged in [
            Tagged {
                title: "Guested",
                artist: "Solo Voice",
                album: "Coastlines",
                album_artist: "The Lantern Players",
                ..UNTAGGED
            },
            Tagged {
                title: "Own",
                artist: "Solo Voice",
                album: "Inland",
                ..UNTAGGED
            },
            Tagged {
                title: "Single",
                artist: "Solo Voice",
                ..UNTAGGED
            },
        ] {
            song(&catalog, tagged);
        }

        let asked = |query: &str| {
            let mut titles: Vec<String> = searched(&catalog, query)
                .tracks
                .into_iter()
                .map(|track| track.title)
                .collect();

            titles.sort_unstable();
            titles
        };

        assert_eq!(asked("albumartist:lantern"), ["Guested"]);
        assert_eq!(asked("album-artist:=\"The Lantern Players\""), ["Guested"]);
        assert_eq!(asked("albumartist:=lantern"), Vec::<String>::new());
        assert_eq!(asked("albumartist:solo"), ["Own"]);
        assert_eq!(asked("-albumartist:solo"), ["Guested", "Single"]);
        assert_eq!(asked("artist:lantern"), ["Guested"]);
        assert_eq!(searched(&catalog, "albumartist:lantern").albums.len(), 1);
    }

    #[test]
    fn composer_label_and_catalogue_answer_by_word_phrase_whole_name_and_denial() {
        let catalog = catalog();

        for tagged in [
            Tagged {
                title: "Fugue",
                artist: "Chamber Ensemble",
                album: "Baroque Works",
                composer: "Johann Sebastian Bach; Antonio Vivaldi",
                label: "Blue Note Records",
                catalog_number: "SHVL 804",
                ..UNTAGGED
            },
            Tagged {
                title: "Prelude",
                artist: "Chamber Ensemble",
                album: "Baroque Works",
                composer: "Johann Sebastian Bach; Antonio Vivaldi",
                label: "Blue Note Records",
                catalog_number: "SHVL 804",
                ..UNTAGGED
            },
            Tagged {
                title: "Nocturne",
                artist: "Solo Piano",
                album: "Evening Studies",
                composer: "Frédéric Chopin",
                label: "Warp Records",
                catalog_number: "WARPCD-042",
                ..UNTAGGED
            },
            Tagged {
                title: "Loose Single",
                artist: "Solo Piano",
                composer: "Clara Schumann",
                label: "Blue Note Records",
                catalog_number: "SHVL 804",
                ..UNTAGGED
            },
        ] {
            song(&catalog, tagged);
        }

        let asked = |query: &str| {
            let mut titles: Vec<String> = searched(&catalog, query)
                .tracks
                .into_iter()
                .map(|track| track.title)
                .collect();

            titles.sort_unstable();
            titles
        };

        assert_eq!(asked("composer:bach"), ["Fugue", "Prelude"]);
        assert_eq!(asked("composer:seb"), ["Fugue", "Prelude"]);
        assert_eq!(asked("composer:ach"), Vec::<String>::new());
        assert_eq!(asked("composer:\"johann sebastian\""), ["Fugue", "Prelude"]);
        assert_eq!(asked("composer:\"johann seb\""), Vec::<String>::new());
        assert_eq!(
            asked("composer:=\"Johann Sebastian Bach\""),
            ["Fugue", "Prelude"]
        );
        assert_eq!(asked("composer:=\"Antonio Vivaldi\""), ["Fugue", "Prelude"]);
        assert_eq!(asked("composer:=bach"), Vec::<String>::new());
        assert_eq!(asked("composer:frederic"), ["Nocturne"]);
        assert_eq!(asked("composer:schumann"), ["Loose Single"]);
        assert_eq!(asked("-composer:bach"), ["Loose Single", "Nocturne"]);

        assert_eq!(asked("label:blue"), ["Fugue", "Prelude"]);
        assert_eq!(asked("label:rec"), ["Fugue", "Nocturne", "Prelude"]);
        assert_eq!(asked("label:arp"), Vec::<String>::new());
        assert_eq!(asked("label:\"blue note\""), ["Fugue", "Prelude"]);
        assert_eq!(asked("label:\"blue not\""), Vec::<String>::new());
        assert_eq!(asked("label:=\"Blue Note Records\""), ["Fugue", "Prelude"]);
        assert_eq!(asked("label:=\"Blue Note\""), Vec::<String>::new());
        assert_eq!(asked("-label:blue"), ["Loose Single", "Nocturne"]);

        for key in ["catalogue", "catalog", "catno"] {
            assert_eq!(asked(&format!("{key}:shvl")), ["Fugue", "Prelude"], "{key}");
            assert_eq!(asked(&format!("{key}:804")), ["Fugue", "Prelude"], "{key}");
            assert_eq!(asked(&format!("{key}:hvl")), Vec::<String>::new(), "{key}");
            assert_eq!(
                asked(&format!("{key}:\"shvl 804\"")),
                ["Fugue", "Prelude"],
                "{key}"
            );
            assert_eq!(
                asked(&format!("{key}:=\"SHVL 804\"")),
                ["Fugue", "Prelude"],
                "{key}"
            );
            assert_eq!(
                asked(&format!("{key}:=shvl")),
                Vec::<String>::new(),
                "{key}"
            );
            assert_eq!(asked(&format!("{key}:warpcd")), ["Nocturne"], "{key}");
            assert_eq!(
                asked(&format!("-{key}:shvl")),
                ["Loose Single", "Nocturne"],
                "{key}"
            );
        }

        for bare in ["bach", "vivaldi", "schumann", "warp", "blue", "shvl", "804"] {
            assert_eq!(asked(bare), Vec::<String>::new(), "bare {bare}");
        }

        let searching = Searching::default();
        let index = searching.index(&catalog).expect("an index");

        assert_eq!(index.listed.len(), 7);
    }

    #[test]
    fn did_you_mean_corrects_a_composer_and_a_label_but_never_a_catalogue_number() {
        let catalog = catalog();

        song(
            &catalog,
            Tagged {
                title: "Winter",
                artist: "Chamber Ensemble",
                album: "The Seasons",
                composer: "Johann Sebastian Bach; Antonio Vivaldi",
                label: "Deutsche Grammophon",
                catalog_number: "DG-477-8091",
                ..UNTAGGED
            },
        );

        assert_eq!(
            searched(&catalog, "composer:Vivladi")
                .did_you_mean
                .as_deref(),
            Some("composer:Vivaldi")
        );
        assert_eq!(
            searched(&catalog, "label:Grammophn")
                .did_you_mean
                .as_deref(),
            Some("label:Grammophon")
        );
        assert_eq!(
            searched(&catalog, "catalogue:DG-477-8092").did_you_mean,
            None
        );
        assert_eq!(searched(&catalog, "catno:DG-477-8092").did_you_mean, None);
    }

    #[test]
    fn albums_gather_by_folded_title_and_owner_in_disc_and_track_order() {
        let catalog = catalog();
        let searching = Searching::default();

        for tagged in [
            Tagged {
                title: "Hidden",
                album: "The Pier",
                artist: "Example Band",
                ..UNTAGGED
            },
            Tagged {
                title: "Small Mercies",
                album: "The Pier",
                artist: "Example Band",
                disc: Some(2),
                number: Some(1),
                ..UNTAGGED
            },
            Tagged {
                title: "Mother",
                album: "the pier",
                artist: "Example Band",
                disc: Some(1),
                number: Some(5),
                ..UNTAGGED
            },
            Tagged {
                title: "In the Pier?",
                album: "THE PIER",
                artist: "Third Band",
                album_artist: "Example Band",
                disc: Some(1),
                number: Some(1),
                date: "1979",
                ..UNTAGGED
            },
            Tagged {
                title: "Loose",
                artist: "Example Band",
                ..UNTAGGED
            },
        ] {
            song(&catalog, tagged);
        }

        let albums = searching
            .albums(&catalog, CollectionOrder::Alphabetical)
            .expect("albums");
        let wall = albums.first().expect("the pier");
        let tracks = searching
            .album_tracks(&catalog, &wall.key)
            .expect("the album's tracks");
        let band = searching
            .artist_tracks(&catalog, "EXAMPLE BAND")
            .expect("the artist's tracks");
        let artists = searching
            .artists(&catalog, CollectionOrder::Alphabetical)
            .expect("artists");

        assert_eq!(albums.len(), 1);
        assert_eq!(wall.songs, 4);
        assert_eq!(wall.year, Some(1979));
        assert_eq!(
            titles(&tracks),
            vec!["In the Pier?", "Mother", "Small Mercies", "Hidden"]
        );
        assert_eq!(band.len(), 5);
        assert_eq!(
            artists
                .iter()
                .map(|artist| (artist.name.as_str(), artist.songs, artist.albums))
                .collect::<Vec<_>>(),
            vec![("Example Band", 5, 1), ("Third Band", 1, 1)]
        );
    }

    #[test]
    fn an_album_spelled_two_ways_is_one_page_under_the_key_a_song_names() {
        let catalog = catalog();
        let searching = Searching::default();
        let first = song(
            &catalog,
            Tagged {
                title: "Hush Signal",
                artist: "Sölvi",
                album: "Tidewater",
                number: Some(4),
                date: "1995",
                ..UNTAGGED
            },
        );

        song(
            &catalog,
            Tagged {
                title: "Anchor Hymn",
                artist: "Solvi",
                album: "TIDEWATER ",
                number: Some(1),
                ..UNTAGGED
            },
        );

        let luna = song(
            &catalog,
            Tagged {
                title: "Luna",
                artist: "Sölvi",
                album: "Seabrook",
                date: "1997",
                ..UNTAGGED
            },
        );

        catalog
            .0
            .lock()
            .execute(
                "INSERT INTO listens (track, began, heard_ms, counted) VALUES (?1, 1700000000, 30000, 1), (?1, 1700000600, 30000, 1)",
                [luna.id as i64],
            )
            .expect("two plays");

        let key = album_key(
            first.album.clone(),
            first.artist.clone(),
            first.album_artist.clone(),
        )
        .expect("an album key");
        let album = searching.album(&catalog, &key).expect("the album");
        let tracks = searching
            .album_tracks(&catalog, &key)
            .expect("the album's tracks");
        let albums = searching
            .albums_by(&catalog, "solvi")
            .expect("the artist's albums");

        assert_eq!(album.map(|album| album.songs), Some(2));
        assert_eq!(titles(&tracks), vec!["Anchor Hymn", "Hush Signal"]);
        assert_eq!(
            albums
                .iter()
                .map(|album| album.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Seabrook", "Tidewater"]
        );
        assert_eq!(
            titles(
                &searching
                    .most_played_by(&catalog, "Sölvi", 2)
                    .expect("the most played")
            ),
            vec!["Luna", "Anchor Hymn"]
        );
        assert_eq!(album_key(" ".into(), "Sölvi".into(), String::new()), None);
        assert_eq!(
            album_key("Tidewater".into(), "Solvi".into(), String::new()),
            Some(key)
        );
    }

    #[test]
    fn a_mix_is_pictured_by_the_albums_its_first_rows_fall_on_that_hold_a_picture() {
        let catalog = catalog();
        let searching = Searching::default();
        let mut pictured = Vec::new();

        for (title, album, artwork) in [
            ("One", "Bare", false),
            ("Two", "First", true),
            ("Three", "First", true),
            ("Four", "Second", true),
            ("Five", "Third", true),
            ("Six", "Fourth", true),
            ("Seven", "Fifth", true),
        ] {
            let track = song(
                &catalog,
                Tagged {
                    title,
                    album,
                    artist: "Somebody",
                    ..UNTAGGED
                },
            );

            if artwork {
                catalog
                    .0
                    .lock()
                    .execute(
                        "UPDATE documents SET art_revision = 1 WHERE id = ?1",
                        [track.id as i64],
                    )
                    .expect("a picture");
                pictured.push(track.id);
            }
        }

        let added_first = TrackFilter {
            order: TrackOrder::Added,
            ..TrackFilter::default()
        };

        let covers = searching
            .pictured_by(&catalog, &added_first)
            .expect("the pictures");

        assert_eq!(
            covers,
            vec![pictured[1], pictured[2], pictured[3], pictured[4]]
        );
    }

    #[test]
    fn the_text_a_phone_filters_by_is_folded_as_the_search_index_folds_it() {
        assert_eq!(folded_text("Łódź".into()), folded_text("Lodz".into()));
        assert_eq!(folded_text("Sölvi".into()), folded_text("solvi".into()));
        assert_eq!(folded_text("Straße".into()), folded_letters("Straße"));
    }

    #[test]
    fn the_unknown_artist_holds_only_songs_naming_no_artist() {
        let catalog = library();
        let searching = Searching::default();

        song(
            &catalog,
            Tagged {
                title: "Untitled",
                album: "Demos",
                album_artist: "Somebody",
                ..UNTAGGED
            },
        );
        song(
            &catalog,
            Tagged {
                title: "Nameless",
                ..UNTAGGED
            },
        );

        let unknown = searching
            .artist_tracks(&catalog, "")
            .expect("the unknown artist's tracks");
        let artists = searching
            .artists(&catalog, CollectionOrder::Alphabetical)
            .expect("artists");
        let named = searching
            .search(&catalog, "money", 10)
            .expect("a search")
            .artists;

        assert_eq!(titles(&unknown), vec!["Untitled", "Nameless"]);
        assert!(named.iter().all(|artist| !artist.name.is_empty()));
        assert_eq!(
            artists
                .last()
                .map(|artist| (artist.name.as_str(), artist.songs)),
            Some(("", 2))
        );
    }

    #[test]
    fn a_collaboration_is_listed_under_each_artist_it_credits_and_a_band_stays_one() {
        let catalog = catalog();
        let searching = Searching::default();

        for (title, artist, album_artist) in [
            ("Two", "bbno$", ""),
            ("And", "bbno$ & Ironmouse", "bbno$ & Ironmouse"),
            ("Comma", "bbno$, Ironmouse", ""),
            ("Cross", "bbno$ x Ironmouse", ""),
            ("Guest", "Ironmouse feat. bbno$", ""),
            ("Duo", "Simon & Garfunkel", ""),
            ("Listed", "Ada; Bea", ""),
        ] {
            song(
                &catalog,
                Tagged {
                    title,
                    artist,
                    album: title,
                    album_artist,
                    ..UNTAGGED
                },
            );
        }

        let artists: Vec<(String, u32)> = searching
            .artists(&catalog, CollectionOrder::Alphabetical)
            .expect("artists")
            .into_iter()
            .map(|artist| (artist.name, artist.songs))
            .collect();
        let ironmouse = searching
            .artist_tracks(&catalog, "Ironmouse")
            .expect("Ironmouse's songs");
        let filtered = searching
            .filtered(
                &catalog,
                &TrackFilter {
                    artist: "Ironmouse".into(),
                    ..TrackFilter::default()
                },
                0,
                10,
            )
            .expect("the songs filtered by artist");

        assert_eq!(
            artists,
            vec![
                ("Ada".to_owned(), 1),
                ("bbno$".to_owned(), 5),
                ("Bea".to_owned(), 1),
                ("Ironmouse".to_owned(), 4),
                ("Simon & Garfunkel".to_owned(), 1),
            ]
        );
        assert_eq!(titles(&ironmouse), vec!["And", "Comma", "Cross", "Guest"]);
        assert_eq!(filtered.len(), 4);
    }

    #[test]
    fn a_search_is_read_a_page_at_a_time_in_the_order_it_ranks() {
        let catalog = catalog();
        let searching = Searching::default();

        for number in 1..=7 {
            song(
                &catalog,
                Tagged {
                    title: &format!("Echo {number}"),
                    ..UNTAGGED
                },
            );
        }

        let whole = searching
            .search(&catalog, "echo", 100)
            .expect("a search")
            .tracks;
        let first = searching
            .ranked_tracks(&catalog, "echo", 0, 3)
            .expect("a first page");
        let second = searching
            .ranked_tracks(&catalog, "echo", 3, 3)
            .expect("a second page");
        let last = searching
            .ranked_tracks(&catalog, "echo", 6, 3)
            .expect("a last page");
        let beyond = searching
            .ranked_tracks(&catalog, "echo", 7, 3)
            .expect("an empty page");
        let nothing = searching
            .ranked_tracks(&catalog, "  ", 0, 3)
            .expect("a blank search");

        assert_eq!(titles(&[first, second, last].concat()), titles(&whole));
        assert!(beyond.is_empty());
        assert!(nothing.is_empty());
    }

    #[test]
    fn kept_lyrics_are_searched_without_their_stamps_once_kept() {
        let catalog = library();
        let searching = Searching::default();

        let money = searching
            .search(&catalog, "money", 1)
            .expect("a search")
            .tracks
            .remove(0);

        let before = searching
            .search(&catalog, "lyrics:\"carry the light\"", 10)
            .expect("a lyric search");

        catalog
            .keep_lyrics(
                money.id,
                Some("[00:01.00]Slow water, hold on\n[00:05.00]<00:05.00>Carry the light"),
                None,
                "embedded",
            )
            .expect("kept lyrics");

        let after = searching
            .search(&catalog, "lyrics:\"carry the light\"", 10)
            .expect("a lyric search");
        let stamp = searching
            .search(&catalog, "lyrics:00", 10)
            .expect("a stamp search");

        assert_eq!(before.track_count, 0);
        assert_eq!(titles(&after.tracks), vec!["Money"]);
        assert_eq!(stamp.track_count, 0);
    }

    #[test]
    fn words_typed_bare_are_offered_as_the_lyrics_that_sing_them() {
        let catalog = library();
        let searching = Searching::default();

        let money = searching
            .search(&catalog, "money", 1)
            .expect("a search")
            .tracks
            .remove(0);

        let before = searching
            .search(&catalog, "carry the light", 10)
            .expect("a search");

        catalog
            .keep_lyrics(
                money.id,
                Some("[00:01.00]Slow water, hold on\n[00:05.00]Carry the light"),
                None,
                "embedded",
            )
            .expect("kept lyrics");

        let after = searching
            .search(&catalog, "carry the light", 10)
            .expect("a search");
        let out_of_order = searching
            .search(&catalog, "light the carry", 10)
            .expect("a search");
        let columned = searching
            .search(&catalog, "title:carry", 10)
            .expect("a search");

        assert_eq!(before.sung, None);
        assert_eq!(after.track_count, 0);
        assert_eq!(after.did_you_mean, None);
        assert_eq!(
            after.sung,
            Some(SungOffer {
                query: "lyrics:\"carry the light\"".to_owned(),
                songs: 1,
            })
        );
        assert_eq!(out_of_order.sung, None);
        assert_eq!(columned.sung, None);

        let offered = after.sung.expect("an offer");
        let sung = searching
            .search(&catalog, &offered.query, 10)
            .expect("a lyric search");

        assert_eq!(titles(&sung.tracks), vec!["Money"]);
    }

    #[test]
    fn a_song_indexed_after_a_search_is_found_by_the_next() {
        let catalog = library();
        let searching = Searching::default();

        let before = searching.search(&catalog, "paper", 10).expect("a search");

        song(
            &catalog,
            Tagged {
                title: "Paper Boats",
                artist: "Tideline",
                ..UNTAGGED
            },
        );

        let after = searching.search(&catalog, "paper", 10).expect("a search");

        assert_eq!(before.track_count, 0);
        assert_eq!(titles(&after.tracks), vec!["Paper Boats"]);
    }

    #[test]
    fn recently_played_orders_by_the_latest_counted_listen_and_leaves_the_unheard_last() {
        let catalog = catalog();
        let searching = Searching::default();
        let early = song(
            &catalog,
            Tagged {
                title: "Early",
                artist: "Kestrel",
                ..UNTAGGED
            },
        );
        let late = song(
            &catalog,
            Tagged {
                title: "Late",
                artist: "Kestrel",
                ..UNTAGGED
            },
        );

        song(
            &catalog,
            Tagged {
                title: "Never",
                artist: "Kestrel",
                ..UNTAGGED
            },
        );
        catalog
            .0
            .lock()
            .execute(
                "INSERT INTO listens (track, began, heard_ms, counted) VALUES (?1, 1700000000, 30000, 1), (?2, 1700009000, 30000, 1), (?1, 1700001000, 30000, 1)",
                [early.id as i64, late.id as i64],
            )
            .expect("three plays");

        let recent = TrackFilter {
            order: TrackOrder::Played,
            descending: true,
            ..TrackFilter::default()
        };
        let found = searching
            .filtered(&catalog, &recent, 0, 100)
            .expect("the recently played");

        assert_eq!(titles(&found), vec!["Late", "Early", "Never"]);

        let heard = searching
            .filtered(
                &catalog,
                &TrackFilter {
                    played: true,
                    ..recent
                },
                0,
                100,
            )
            .expect("only the songs heard");

        assert_eq!(titles(&heard), vec!["Late", "Early"]);
    }

    #[test]
    fn every_filter_order_and_direction_holds_and_the_album_filter_folds() {
        let catalog = library();
        let searching = Searching::default();

        for order in [
            TrackOrder::Title,
            TrackOrder::Album,
            TrackOrder::Artist,
            TrackOrder::Duration,
            TrackOrder::Added,
            TrackOrder::Plays,
            TrackOrder::Played,
        ] {
            for descending in [true, false] {
                let filter = TrackFilter {
                    text: "BAND EXAMPLE".into(),
                    album: "the slow tide of the moon".into(),
                    order,
                    descending,
                    ..TrackFilter::default()
                };

                assert_eq!(
                    searching
                        .filtered(&catalog, &filter, 0, 100)
                        .expect("a filtered ordering")
                        .len(),
                    2
                );
            }
        }

        let everything = searching
            .filtered(&catalog, &TrackFilter::default(), 0, 100)
            .expect("every song");
        let paged = searching
            .filtered(&catalog, &TrackFilter::default(), 8, 100)
            .expect("the last page");
        let nothing_read = searching
            .filtered(
                &catalog,
                &TrackFilter {
                    text: "!!!".into(),
                    ..TrackFilter::default()
                },
                0,
                100,
            )
            .expect("a search reading nothing");

        assert_eq!(everything.len(), 9);
        assert_eq!(paged.len(), 1);
        assert!(nothing_read.is_empty());
    }

    #[test]
    fn pages_of_one_filter_share_an_order_that_a_catalog_change_ends() {
        let catalog = library();
        let searching = Searching::default();
        let filter = TrackFilter::default();

        let first = searching
            .filtered(&catalog, &filter, 0, 3)
            .expect("a first page");
        let kept = Arc::clone(
            &searching
                .ordered
                .lock()
                .as_ref()
                .expect("an order kept")
                .found,
        );
        let second = searching
            .filtered(&catalog, &filter, 3, 3)
            .expect("a second page");
        let reused = Arc::clone(
            &searching
                .ordered
                .lock()
                .as_ref()
                .expect("an order kept")
                .found,
        );

        assert!(Arc::ptr_eq(&kept, &reused));
        assert_eq!(first.len() + second.len(), 6);

        song(
            &catalog,
            Tagged {
                title: "Added Later",
                artist: "Someone",
                album: "Elsewhere",
                ..UNTAGGED
            },
        );

        let everything = searching
            .filtered(&catalog, &filter, 0, 100)
            .expect("every song");
        let rebuilt = Arc::clone(
            &searching
                .ordered
                .lock()
                .as_ref()
                .expect("an order kept")
                .found,
        );

        assert!(!Arc::ptr_eq(&kept, &rebuilt));
        assert_eq!(everything.len(), 10);
    }

    #[test]
    fn a_walk_of_pages_reads_every_page_from_the_index_it_began_on_while_the_catalog_moves() {
        let catalog = library();
        let searching = Searching::default();
        let filter = TrackFilter::default();

        let first = searching
            .walked(&catalog, &filter, 0, 3, None)
            .expect("a first page");

        song(
            &catalog,
            Tagged {
                title: "Added Later",
                artist: "Someone",
                album: "Elsewhere",
                ..UNTAGGED
            },
        );

        let pinned = searching
            .walked(&catalog, &filter, 3, 100, Some(first.revision))
            .expect("a later page of the same walk");
        let afresh = searching
            .walked(&catalog, &filter, 0, 100, None)
            .expect("a walk begun after the change");
        let pinned_again = searching
            .walked(&catalog, &filter, 0, 100, Some(first.revision))
            .expect("the first walk read again");

        assert_ne!(first.revision, catalog.revision());
        assert_eq!(pinned.revision, first.revision);
        assert_eq!(first.tracks.len() + pinned.tracks.len(), 9);
        assert!(
            pinned
                .tracks
                .iter()
                .all(|track| track.title != "Added Later")
        );
        assert_eq!(afresh.revision, catalog.revision());
        assert_eq!(afresh.tracks.len(), 10);
        assert_eq!(pinned_again.revision, first.revision);
        assert_eq!(pinned_again.tracks.len(), 9);
    }

    #[test]
    fn a_walk_whose_index_is_no_longer_pinned_is_answered_from_the_catalog_as_it_stands() {
        let catalog = library();
        let searching = Searching::default();
        let filter = TrackFilter::default();

        let first = searching
            .walked(&catalog, &filter, 0, 3, None)
            .expect("a first page");

        searching.walked.lock().clear();
        song(
            &catalog,
            Tagged {
                title: "Added Later",
                artist: "Someone",
                album: "Elsewhere",
                ..UNTAGGED
            },
        );

        let lost = searching
            .walked(&catalog, &filter, 3, 100, Some(first.revision))
            .expect("a page whose pin is gone");

        assert_ne!(lost.revision, first.revision);
        assert_eq!(lost.tracks.len(), 7);
    }

    #[test]
    fn a_walk_of_a_saved_searchs_pages_reads_every_page_from_the_index_it_began_on() {
        let catalog = library();
        let searching = Searching::default();
        let query = SavedQuery {
            sort: SortOrder::Title,
            ..SavedQuery::default()
        };

        let first = searching
            .saved_walked(&catalog, &query, 0, 3, None)
            .expect("a first page");

        song(
            &catalog,
            Tagged {
                title: "Added Later",
                artist: "Someone",
                album: "Elsewhere",
                ..UNTAGGED
            },
        );

        let pinned = searching
            .saved_walked(&catalog, &query, 3, 100, Some(first.revision))
            .expect("a later page of the same walk");
        let afresh = searching
            .saved_walked(&catalog, &query, 0, 100, None)
            .expect("a walk begun after the change");
        let plain = searching
            .saved_page(&catalog, &query, 0, 100)
            .expect("the page as it stands");

        assert_ne!(first.revision, catalog.revision());
        assert_eq!(pinned.revision, first.revision);
        assert_eq!(first.tracks.len() + pinned.tracks.len(), 9);
        assert!(
            pinned
                .tracks
                .iter()
                .all(|track| track.title != "Added Later")
        );
        assert_eq!(
            pinned
                .tracks
                .iter()
                .map(|track| track.queue_id)
                .collect::<Vec<_>>(),
            (3..9).map(Some).collect::<Vec<_>>()
        );
        assert_eq!(afresh.revision, catalog.revision());
        assert_eq!(afresh.tracks.len(), 10);
        assert_eq!(
            afresh
                .tracks
                .iter()
                .map(|track| (track.id, track.queue_id))
                .collect::<Vec<_>>(),
            plain
                .iter()
                .map(|track| (track.id, track.queue_id))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_walk_of_a_saved_searchs_pages_whose_index_is_no_longer_pinned_starts_from_the_catalog_as_it_stands()
     {
        let catalog = library();
        let searching = Searching::default();
        let query = SavedQuery::default();

        let first = searching
            .saved_walked(&catalog, &query, 0, 3, None)
            .expect("a first page");

        searching.walked.lock().clear();
        song(
            &catalog,
            Tagged {
                title: "Added Later",
                artist: "Someone",
                album: "Elsewhere",
                ..UNTAGGED
            },
        );

        let lost = searching
            .saved_walked(&catalog, &query, 3, 100, Some(first.revision))
            .expect("a page whose pin is gone");

        assert_ne!(lost.revision, first.revision);
        assert_eq!(lost.tracks.len(), 7);
    }

    #[test]
    fn a_two_word_search_over_twenty_thousand_songs_answers_within_its_budget() {
        let catalog = catalog();
        let searching = Searching::default();

        {
            let mut connection = catalog.0.lock();

            let transaction = connection.transaction().expect("a transaction");

            for at in 0..SYNTHETIC_ROWS {
                transaction
                    .execute(
                        "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, album_artist, genre, date) VALUES (?1, ?2, ?3, ?4, ?5, 240000, 44100, 'FLAC', ?6, ?7, ?8)",
                        params![
                            format!("content://synthetic/{at}.flac"),
                            format!("{at}.flac"),
                            format!("Song number {at} of the evening"),
                            format!("Performer {}", at % 997),
                            format!("Record {} volume {}", at % 1_499, at % 7),
                            format!("Performer {}", at % 499),
                            ["Rock", "Jazz", "Electronic", "Folk"][at % 4],
                            format!("{}", 1960 + at % 60),
                        ],
                    )
                    .expect("a synthetic song");
            }

            transaction.commit().expect("the synthetic library");
        }

        searching
            .search(&catalog, "warm", 50)
            .expect("the index is built");

        let mut fastest = Duration::MAX;
        let mut found = 0;

        for _ in 0..TIMED_RUNS {
            let began = Instant::now();

            found = searching
                .search(&catalog, "performer 12", 50)
                .expect("a timed search")
                .track_count;
            fastest = fastest.min(began.elapsed());
        }

        assert!(found > 0);
        assert!(
            fastest < SEARCH_BUDGET,
            "a two-word search took {fastest:?}"
        );
    }
}
