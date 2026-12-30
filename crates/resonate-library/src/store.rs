use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ahash::{AHashMap, AHashSet};
use resonate_codec::{
    Codec, CoverArt, ImageFormat, LISTED_APART_BY, PacketDigest, ReplayGain, Sources, TagSet,
    Walked, probe_cover_art,
};
use resonate_core::{
    AlbumId, ArtistId, Decibels, FrameSpan, Frames, MediaLocation, PlaylistId, SampleFormat,
    ShareHosts, StreamSpec, TrackId, naming, path_text, title_words,
    titles::{Rating, bare, rating_in_the_title},
    words_of_a_name,
};
pub use resonate_core::{folded_letters, is_lettered};
use resonate_providers::{A_LISTING_NAMED_ALIKE_MAY_DIFFER_BY, led_by, spelt_as};
use resonate_vault::{Form, VaultKey};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use unicode_normalization::UnicodeNormalization as _;

use crate::{
    Column, CoverSource, Direction, EncodedColumn, Error, Isrc, Mbid, OrderedColumn,
    REFRESH_SPREAD, Relation, Result, RowOrder, Service, SortOrder, Spellings, StoreOp, copies,
    credits,
    forgetting::{Forgetting, Rows, forget_rows},
    synced::HeldRow,
};

const UNIT_SEPARATOR: char = '\u{1f}';
const SLEEVE_TIER: &str = "sleeve";
const RELEASE_TIER: &str = "release";
const ARTISTS_FOLD_WANTED_MARKER: &str = "artists_fold_wanted";
const INDEX_REFOLD_WANTED_MARKER: &str = "index_refold_wanted";
const ALBUM_KEYS_COMPOSED_WANTED_MARKER: &str = "album_keys_composed_wanted";
const TITLE_WORDS_WANTED_MARKER: &str = "title_words_wanted";
const YEAR_DIGITS: usize = 4;
const DATE_DIGITS: [usize; 3] = [YEAR_DIGITS, 6, 8];
macro_rules! the_picture_of {
    ($album:literal) => {
        concat!("coalesce(", $album, ".cover_key, ", $album, ".cover_print)")
    };
}
pub(crate) use the_picture_of;
macro_rules! portrayed {
    ($artist:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM artist_portraits p WHERE p.artist_id = ",
            $artist,
            ".id)"
        )
    };
}
pub(crate) use portrayed;

pub const ORPHANS: &str = concat!(
    "
DELETE FROM albums
 WHERE id NOT IN (SELECT album_id FROM tracks WHERE album_id IS NOT NULL)
   AND (found_elsewhere IS NULL
        OR id NOT IN (SELECT rt.album_id FROM wants w
                        JOIN release_tracks rt ON rt.id = w.release_track_id));
DELETE FROM artists
 WHERE found_elsewhere IS NULL
   AND id NOT IN (SELECT artist_id FROM tracks WHERE artist_id IS NOT NULL)
   AND id NOT IN (SELECT artist_id FROM albums WHERE artist_id IS NOT NULL)
   AND id NOT IN (SELECT artist_id FROM track_credits);
DELETE FROM lyric_keys_let_go
 WHERE EXISTS (SELECT 1 FROM tracks t
                WHERE t.path = lyric_keys_let_go.path AND t.span_start = lyric_keys_let_go.span_start);
DELETE FROM lyrics_kept WHERE (path, span_start) IN (SELECT path, span_start FROM lyric_keys_let_go);
DELETE FROM lyrics_refused
 WHERE (path, span_start) IN (SELECT path, span_start FROM lyric_keys_let_go);
DELETE FROM lyrics_ahead WHERE (path, span_start) IN (SELECT path, span_start FROM lyric_keys_let_go);
DELETE FROM lyric_keys_let_go;
DELETE FROM likenesses
 WHERE picture NOT IN (SELECT ",
    the_picture_of!("a"),
    " FROM albums a
                        WHERE a.cover_key IS NOT NULL OR a.cover_print IS NOT NULL);
"
);

pub struct TrackRecord {
    pub root_id: i64,
    pub path: PathBuf,
    pub sleeve: Option<PathBuf>,
    pub existing: Option<TrackId>,
    pub file_size: u64,
    pub modified: SystemTime,
    pub sheet_modified: Option<SystemTime>,
    pub spec: StreamSpec,
    pub codec: Codec,
    pub duration: Option<Frames>,
    pub span: Option<FrameSpan>,
    pub tags: TagSet,
    pub embeds_a_picture: bool,
    pub named_by_its_stem: bool,
    pub numbered_by_its_stem: bool,
    pub packets: Option<PacketDigest>,
    pub walked: Option<Walked>,
}

#[derive(Clone, Copy)]
struct Grouped {
    id: i64,
    owner: Option<i64>,
    year: Option<i64>,
    declared: Declared,
}

#[derive(Clone, Copy)]
struct Declared {
    barcode: bool,
    catalog_number: bool,
    label: bool,
    tagged_tracks: bool,
}

struct Declaration<'a> {
    barcode: Option<&'a str>,
    catalog_number: Option<&'a str>,
    label: Option<&'a str>,
    tagged_tracks: Option<i64>,
}

impl<'a> Declaration<'a> {
    fn of(tags: &'a TagSet) -> Self {
        Self {
            barcode: named(tags.barcode.as_deref()),
            catalog_number: named(tags.catalog_number.as_deref()),
            label: named(tags.label.as_deref()),
            tagged_tracks: tags.track_total.map(i64::from),
        }
    }

    fn fills(&self, held: Declared) -> bool {
        (self.barcode.is_some() && !held.barcode)
            || (self.catalog_number.is_some() && !held.catalog_number)
            || (self.label.is_some() && !held.label)
            || (self.tagged_tracks.is_some() && !held.tagged_tracks)
    }

    fn over(&self, held: Declared) -> Declared {
        Declared {
            barcode: held.barcode || self.barcode.is_some(),
            catalog_number: held.catalog_number || self.catalog_number.is_some(),
            label: held.label || self.label.is_some(),
            tagged_tracks: held.tagged_tracks || self.tagged_tracks.is_some(),
        }
    }
}

#[derive(Clone, Copy)]
struct KnownArtist {
    id: i64,
    identified: bool,
    marks: usize,
    sorted: bool,
}

struct Held {
    id: i64,
    name: String,
    key: String,
    identified: bool,
}

impl Held {
    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            key: row.get(2)?,
            identified: row.get(3)?,
        })
    }

    fn settled(&self) -> bool {
        self.key == folded_letters(&self.name)
    }
}

#[derive(Clone, Copy)]
struct Billing<'a> {
    name: &'a str,
    mbid: Option<&'a str>,
    sort: Option<&'a str>,
}

impl<'a> Billing<'a> {
    fn of(name: &'a str, mbid: Option<&'a str>, sort: Option<&'a str>) -> Self {
        match credits::lead_of_a_list(name) {
            Some(lead) => Self {
                name: lead,
                mbid: None,
                sort: None,
            },
            None => Self {
                name,
                mbid,
                sort: named(sort),
            },
        }
    }

    const fn named(name: &'a str, mbid: Option<&'a str>) -> Self {
        Self {
            name,
            mbid,
            sort: None,
        }
    }
}

#[derive(Default)]
pub struct Cache {
    artists: HashMap<String, KnownArtist>,
    albums: HashMap<String, Grouped>,
    covered: AHashSet<i64>,
    sorted_albums: AHashSet<i64>,
    owed_covers: Vec<(i64, PathBuf)>,
}

impl Cache {
    pub fn take_owed_covers(&mut self) -> OwedCovers {
        OwedCovers(std::mem::take(&mut self.owed_covers))
    }
}

pub struct OwedCovers(Vec<(i64, PathBuf)>);

pub struct ReadCovers(Vec<(i64, CoverArt)>);

impl OwedCovers {
    pub fn read_through(self, sources: &Sources) -> ReadCovers {
        let mut read: Vec<(i64, CoverArt)> = Vec::new();

        for (album, path) in self.0 {
            if read.iter().any(|(held, _)| *held == album) {
                continue;
            }
            match probe_cover_art(sources, &MediaLocation::local(&path)) {
                Ok(Some(art)) => read.push((album, art)),
                Ok(None) => {}

                Err(error) => {
                    tracing::debug!(%error, path = %path.display(), "no cover art could be read");
                }
            }
        }
        ReadCovers(read)
    }
}

impl ReadCovers {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub fn land_covers(tx: &Transaction<'_>, cache: &mut Cache, read: ReadCovers) -> Result<()> {
    for (album, art) in read.0 {
        let bettered = held_picture(tx, album, Some(CoverSource::Archive))?
            .is_some_and(|archived| betters(&archived, &art));

        if !cover_present(tx, album)? && !bettered {
            let landed = cached(
                tx,
                "UPDATE albums SET cover_source = ?1 WHERE id = ?2 AND cover_path IS NULL",
                params![cover_source_code(CoverSource::File), album],
            )
            .map_err(|source| Error::store(StoreOp::Update, source))?;

            if landed > 0 {
                keep_the_cover(tx, album, &art)?;
            }
        }

        cache.covered.insert(album);
    }
    Ok(())
}

pub fn reconcile_artists(connection: &mut Connection) -> Result<usize> {
    if !marker_pending(connection, ARTISTS_FOLD_WANTED_MARKER)? {
        return Ok(0);
    }

    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    if !marker_pending(&tx, ARTISTS_FOLD_WANTED_MARKER)? {
        return Ok(0);
    }

    let unsettled = artists_folding_together(&tx)?;
    let mut merged = 0;

    for (key, mut sharing) in unsettled {
        sharing.sort_by_key(|held| (Reverse(marks_in(&held.name)), held.id));

        let spelling = sharing[0].name.clone();

        sharing.sort_by_key(|held| (usize::from(!held.identified), held.id));

        let (keeps, gone) = sharing
            .split_first()
            .expect("a group holds at least one row");

        for held in gone {
            take_over_artist(&tx, held.id, keeps.id)?;
            merged += 1;
        }

        let rekeyed = keeps.key != key;

        rekey_artist(&tx, keeps.id, &key, &spelling)?;

        if !gone.is_empty() || rekeyed {
            reindex_the_tracks_of(&tx, keeps.id)?;
        }
    }

    tx.execute_batch("DROP TABLE artists_fold_wanted")
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    tx.commit()
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    if merged > 0 {
        tracing::info!(merged, "artists were keyed by the fold of their names");
    }

    Ok(merged)
}

pub fn refold_the_index(connection: &mut Connection) -> Result<usize> {
    if !marker_pending(connection, INDEX_REFOLD_WANTED_MARKER)? {
        return Ok(0);
    }

    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    if !marker_pending(&tx, INDEX_REFOLD_WANTED_MARKER)? {
        return Ok(0);
    }

    let stale: Vec<(Indexable, Option<i64>)> = {
        let mut statement = tx
            .prepare(
                "SELECT t.id, t.title, t.artist, a.title, t.genre, t.artist_id,
                        f.title, f.artist, f.album
                   FROM tracks t
                   JOIN tracks_fts f ON f.rowid = t.id
                   LEFT JOIN albums a ON a.id = t.album_id",
            )
            .map_err(|source| Error::store(StoreOp::Prepare, source))?;
        statement
            .query_map([], |row| {
                let track = Indexable {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    artist: row.get(2)?,
                    album: row.get(3)?,
                    genre: row.get(4)?,
                };
                let indexed: [Option<String>; 3] = [row.get(6)?, row.get(7)?, row.get(8)?];
                Ok((track, row.get::<_, Option<i64>>(5)?, indexed))
            })
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .map_err(|source| Error::store(StoreOp::Query, source))?
            .into_iter()
            .filter(|(track, _, indexed)| {
                let now = [
                    Some(track.title.as_str()),
                    track.artist.as_deref(),
                    track.album.as_deref(),
                ];
                now.iter().zip(indexed).any(|(source, held)| {
                    folded_letters(source.unwrap_or_default())
                        != held.as_deref().unwrap_or_default()
                })
            })
            .map(|(track, artist, _)| (track, artist))
            .collect()
    };
    let refolded = stale.len();

    for (track, artist) in stale {
        index_row(
            &tx,
            track.id,
            &track.title,
            track.artist.as_deref().unwrap_or_default(),
            track.album.as_deref().unwrap_or_default(),
            &indexed_genre_of(&tx, track.genre.as_deref(), artist)?,
        )?;
    }

    tx.execute_batch("DROP TABLE index_refold_wanted")
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    tx.commit()
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;
    tracing::info!(refolded, "the search index was folded again");

    Ok(refolded)
}

fn artists_folding_together(connection: &Connection) -> Result<Vec<(String, Vec<Held>)>> {
    let mut statement = connection
        .prepare("SELECT id, name, key, mbid IS NOT NULL FROM artists")
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let held = statement
        .query_map([], Held::read)
        .and_then(Iterator::collect::<rusqlite::Result<Vec<Held>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let mut folded: AHashMap<String, Vec<Held>> = AHashMap::new();

    for one in held {
        folded
            .entry(folded_letters(&one.name))
            .or_default()
            .push(one);
    }

    Ok(folded
        .into_iter()
        .filter(|(_, sharing)| sharing.len() > 1 || !sharing[0].settled())
        .collect())
}

pub(crate) fn take_over_artist(tx: &Transaction<'_>, gone: i64, keeps: i64) -> Result<()> {
    for statement in [
        "UPDATE tracks SET artist_id = ?2 WHERE artist_id = ?1",
        "UPDATE albums SET artist_id = ?2 WHERE artist_id = ?1",
        "UPDATE OR IGNORE artist_genres SET artist_id = ?2 WHERE artist_id = ?1",
        "UPDATE OR IGNORE artist_links SET artist_id = ?2 WHERE artist_id = ?1",
        "UPDATE OR IGNORE artist_releases SET artist_id = ?2 WHERE artist_id = ?1",
        "UPDATE OR IGNORE track_credits SET artist_id = ?2 WHERE artist_id = ?1",
        "UPDATE OR IGNORE dismissed_releases SET artist_id = ?2 WHERE artist_id = ?1",
    ] {
        tx.execute(statement, params![gone, keeps])
            .map_err(|source| Error::store(StoreOp::Update, source))?;
    }

    cached(
        tx,
        "UPDATE artists SET
             favourite       = coalesce(min(artists.favourite, o.favourite),
                                        artists.favourite, o.favourite),
             tagged_sort     = coalesce(artists.tagged_sort, o.tagged_sort)
          FROM (SELECT * FROM artists WHERE id = ?1) AS o
         WHERE artists.id = ?2",
        params![gone, keeps],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    cached(
        tx,
        "UPDATE OR IGNORE artist_portraits SET artist_id = ?2 WHERE artist_id = ?1",
        params![gone, keeps],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    cached(
        tx,
        "DELETE FROM artist_portraits WHERE artist_id = ?1",
        params![gone],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;
    cached(tx, "DELETE FROM artists WHERE id = ?1", params![gone])
        .map(drop)
        .map_err(|source| Error::store(StoreOp::Delete, source))
}

fn rekey_artist(tx: &Transaction<'_>, artist: i64, key: &str, name: &str) -> Result<()> {
    cached(
        tx,
        "UPDATE artists SET key = ?2, name = ?3 WHERE id = ?1",
        params![artist, key, name],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub const fn format_code(format: SampleFormat) -> i64 {
    match format {
        SampleFormat::S16 => 0,
        SampleFormat::S24 => 1,
        SampleFormat::S32 => 2,
        SampleFormat::F32 => 3,
    }
}

pub(crate) const fn format_named_by(code: i64) -> Option<SampleFormat> {
    match code {
        0 => Some(SampleFormat::S16),
        1 => Some(SampleFormat::S24),
        2 => Some(SampleFormat::S32),
        3 => Some(SampleFormat::F32),
        _ => None,
    }
}

pub fn format_from_code(code: i64, track: TrackId) -> Result<SampleFormat> {
    format_named_by(code).ok_or(Error::UnknownEncoding {
        track,
        column: EncodedColumn::SampleFormat,
        code,
    })
}

pub fn vault_format_of(key: VaultKey, code: i64) -> Result<SampleFormat> {
    format_named_by(code).ok_or(Error::UnknownVaultEncoding {
        key,
        column: EncodedColumn::SampleFormat,
        code,
    })
}

pub const fn codec_code(codec: Codec) -> i64 {
    match codec {
        Codec::Unknown => 0,
        Codec::Flac => 1,
        Codec::Alac => 2,
        Codec::Pcm => 5,
        Codec::Aac => 6,
        Codec::Mp3 => 7,
        Codec::Vorbis => 8,
        Codec::Opus => 9,
        Codec::Dsd => 10,
        Codec::WavPack => 11,
        Codec::MonkeysAudio => 12,
        Codec::WavPackHybrid => 13,
        Codec::Adpcm => 14,
    }
}

pub const fn sort_code(sort: SortOrder) -> i64 {
    sort.code() as i64
}

pub const fn sort_of(playlist: PlaylistId, code: i64) -> Result<SortOrder> {
    if code >= 0 && code <= u8::MAX as i64 {
        Ok(SortOrder::coded(code as u8))
    } else {
        Err(Error::UnknownOrder {
            playlist,
            column: OrderedColumn::Sort,
            code,
        })
    }
}

pub const fn row_order_code(order: RowOrder) -> i64 {
    match order {
        RowOrder::Album => 0,
        RowOrder::Artist => 1,
        RowOrder::Title => 2,
        RowOrder::Length => 3,
        RowOrder::File => 4,
    }
}

pub const fn row_order_of(playlist: PlaylistId, code: i64) -> Result<RowOrder> {
    match code {
        0 => Ok(RowOrder::Album),
        1 => Ok(RowOrder::Artist),
        2 => Ok(RowOrder::Title),
        3 => Ok(RowOrder::Length),
        4 => Ok(RowOrder::File),
        code => Err(Error::UnknownOrder {
            playlist,
            column: OrderedColumn::KeptOrder,
            code,
        }),
    }
}

pub const fn direction_code(direction: Direction) -> i64 {
    direction.code() as i64
}

pub const fn direction_of(
    playlist: PlaylistId,
    column: OrderedColumn,
    code: i64,
) -> Result<Direction> {
    let coded = if code >= 0 && code <= u8::MAX as i64 {
        Direction::coded(code as u8)
    } else {
        None
    };
    match coded {
        Some(direction) => Ok(direction),
        None => Err(Error::UnknownOrder {
            playlist,
            column,
            code,
        }),
    }
}

pub const fn image_format_code(format: ImageFormat) -> i64 {
    match format {
        ImageFormat::Jpeg => 0,
        ImageFormat::Png => 1,
        ImageFormat::Webp => 2,
        ImageFormat::Gif => 3,
        ImageFormat::Bmp => 4,
    }
}

pub fn image_format_from_code(code: i64, album: AlbumId) -> Result<ImageFormat> {
    match code {
        0 => Ok(ImageFormat::Jpeg),
        1 => Ok(ImageFormat::Png),
        2 => Ok(ImageFormat::Webp),
        3 => Ok(ImageFormat::Gif),
        4 => Ok(ImageFormat::Bmp),
        code => Err(Error::UnknownImageFormat { album, code }),
    }
}

pub const fn cover_source_code(source: CoverSource) -> i64 {
    match source {
        CoverSource::File => 0,
        CoverSource::Archive => 1,
        CoverSource::Vault => 2,
    }
}

pub const fn cover_source_of(album: AlbumId, code: i64) -> Result<CoverSource> {
    match code {
        0 => Ok(CoverSource::File),
        1 => Ok(CoverSource::Archive),
        2 => Ok(CoverSource::Vault),
        code => Err(Error::UnknownCoverSource { album, code }),
    }
}

pub const fn vault_form_code(form: Form) -> i64 {
    match form {
        Form::Flac => 0,
        Form::Wave => 1,
        Form::Kept => 2,
    }
}

pub const fn vault_form_of(code: i64) -> Result<Form> {
    match code {
        0 => Ok(Form::Flac),
        1 => Ok(Form::Wave),
        2 => Ok(Form::Kept),
        code => Err(Error::UnknownVaultForm { code }),
    }
}

pub const fn relation_code(relation: Relation) -> i64 {
    match relation {
        Relation::Streaming => 0,
        Relation::FreeStreaming => 1,
        Relation::PurchaseForDownload => 2,
        Relation::PurchaseForMailOrder => 3,
        Relation::Homepage => 4,
        Relation::Wikipedia => 5,
        Relation::Wikidata => 6,
        Relation::Discogs => 7,
        Relation::AllMusic => 8,
        Relation::Image => 9,
        Relation::SocialNetwork => 10,
        Relation::Lyrics => 11,
        Relation::Youtube => 12,
        Relation::YoutubeMusic => 13,
        Relation::Soundcloud => 14,
        Relation::Bandcamp => 15,
        Relation::LastFm => 16,
        Relation::Other => 17,
    }
}

pub const fn relation_of(code: i64) -> Result<Relation> {
    match code {
        0 => Ok(Relation::Streaming),
        1 => Ok(Relation::FreeStreaming),
        2 => Ok(Relation::PurchaseForDownload),
        3 => Ok(Relation::PurchaseForMailOrder),
        4 => Ok(Relation::Homepage),
        5 => Ok(Relation::Wikipedia),
        6 => Ok(Relation::Wikidata),
        7 => Ok(Relation::Discogs),
        8 => Ok(Relation::AllMusic),
        9 => Ok(Relation::Image),
        10 => Ok(Relation::SocialNetwork),
        11 => Ok(Relation::Lyrics),
        12 => Ok(Relation::Youtube),
        13 => Ok(Relation::YoutubeMusic),
        14 => Ok(Relation::Soundcloud),
        15 => Ok(Relation::Bandcamp),
        16 => Ok(Relation::LastFm),
        17 => Ok(Relation::Other),
        code => Err(Error::UnknownLinkCode {
            column: EncodedColumn::Relation,
            code,
        }),
    }
}

pub const fn service_code(service: Service) -> i64 {
    match service {
        Service::Spotify => 0,
        Service::Tidal => 1,
        Service::AppleMusic => 2,
        Service::Deezer => 3,
        Service::Qobuz => 4,
        Service::AmazonMusic => 5,
        Service::Youtube => 6,
        Service::YoutubeMusic => 7,
        Service::Bandcamp => 8,
        Service::Soundcloud => 9,
        Service::Beatport => 10,
        Service::SevenDigital => 11,
        Service::Discogs => 12,
        Service::Wikipedia => 13,
        Service::Wikidata => 14,
        Service::AllMusic => 15,
        Service::LastFm => 16,
        Service::WikimediaCommons => 17,
        Service::Facebook => 18,
        Service::Instagram => 19,
        Service::Twitter => 20,
        Service::Other => 21,
    }
}

pub const fn service_of(code: i64) -> Result<Service> {
    match code {
        0 => Ok(Service::Spotify),
        1 => Ok(Service::Tidal),
        2 => Ok(Service::AppleMusic),
        3 => Ok(Service::Deezer),
        4 => Ok(Service::Qobuz),
        5 => Ok(Service::AmazonMusic),
        6 => Ok(Service::Youtube),
        7 => Ok(Service::YoutubeMusic),
        8 => Ok(Service::Bandcamp),
        9 => Ok(Service::Soundcloud),
        10 => Ok(Service::Beatport),
        11 => Ok(Service::SevenDigital),
        12 => Ok(Service::Discogs),
        13 => Ok(Service::Wikipedia),
        14 => Ok(Service::Wikidata),
        15 => Ok(Service::AllMusic),
        16 => Ok(Service::LastFm),
        17 => Ok(Service::WikimediaCommons),
        18 => Ok(Service::Facebook),
        19 => Ok(Service::Instagram),
        20 => Ok(Service::Twitter),
        21 => Ok(Service::Other),
        code => Err(Error::UnknownLinkCode {
            column: EncodedColumn::Service,
            code,
        }),
    }
}

pub fn portrait_format_of(code: i64, artist: ArtistId) -> Result<ImageFormat> {
    match code {
        0 => Ok(ImageFormat::Jpeg),
        1 => Ok(ImageFormat::Png),
        2 => Ok(ImageFormat::Webp),
        3 => Ok(ImageFormat::Gif),
        4 => Ok(ImageFormat::Bmp),
        code => Err(Error::UnknownPortraitFormat { artist, code }),
    }
}

pub(crate) const fn codec_named_by(code: i64) -> Option<Codec> {
    match code {
        0 => Some(Codec::Unknown),
        1 => Some(Codec::Flac),
        2 => Some(Codec::Alac),
        5 => Some(Codec::Pcm),
        6 => Some(Codec::Aac),
        7 => Some(Codec::Mp3),
        8 => Some(Codec::Vorbis),
        9 => Some(Codec::Opus),
        10 => Some(Codec::Dsd),
        11 => Some(Codec::WavPack),
        12 => Some(Codec::MonkeysAudio),
        13 => Some(Codec::WavPackHybrid),
        14 => Some(Codec::Adpcm),
        _ => None,
    }
}

pub fn codec_from_code(code: i64, track: TrackId) -> Result<Codec> {
    codec_named_by(code).ok_or(Error::UnknownEncoding {
        track,
        column: EncodedColumn::Codec,
        code,
    })
}

pub fn vault_codec_of(key: VaultKey, code: i64) -> Result<Codec> {
    codec_named_by(code).ok_or(Error::UnknownVaultEncoding {
        key,
        column: EncodedColumn::Codec,
        code,
    })
}

pub fn span(start: i64, frames: Option<i64>) -> Option<FrameSpan> {
    let start = Frames(start.max(0) as u64);
    match frames {
        Some(frames) => Some(FrameSpan::between(
            start,
            start.saturating_add(Frames(frames.max(0) as u64)),
        )),
        None if start == Frames::ZERO => None,
        None => Some(FrameSpan::starting(start)),
    }
}

pub const fn span_columns(span: Option<FrameSpan>) -> (i64, Option<i64>) {
    match span {
        Some(span) => (
            span.start().get() as i64,
            match span.frames() {
                Some(frames) => Some(frames.get() as i64),
                None => None,
            },
        ),
        None => (0, None),
    }
}

pub fn to_nanos(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_nanos()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_nanos())
            .map_or(i64::MIN, |nanos| nanos.saturating_neg()),
    }
}

pub fn from_nanos(nanos: i64) -> SystemTime {
    match u64::try_from(nanos) {
        Ok(nanos) => UNIX_EPOCH + Duration::from_nanos(nanos),
        Err(_) => UNIX_EPOCH - Duration::from_nanos(nanos.unsigned_abs()),
    }
}

pub fn decibels(value: Option<f64>) -> Option<Decibels> {
    Decibels::new(value? as f32).ok()
}

pub fn album_key(title: &str, owner: Option<&str>) -> String {
    composed(&format!(
        "{}{UNIT_SEPARATOR}{}",
        title.to_lowercase(),
        owner.unwrap_or_default().to_lowercase()
    ))
}

pub fn sleeve_key(title: &str, folder: &Path) -> String {
    composed(&format!(
        "{UNIT_SEPARATOR}{SLEEVE_TIER}{UNIT_SEPARATOR}{}{UNIT_SEPARATOR}{}",
        title.to_lowercase(),
        folder.display()
    ))
}

fn composed(key: &str) -> String {
    key.nfc().collect()
}

pub fn compose_the_album_keys(connection: &mut Connection) -> Result<usize> {
    if !marker_pending(connection, ALBUM_KEYS_COMPOSED_WANTED_MARKER)? {
        return Ok(0);
    }

    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    if !marker_pending(&tx, ALBUM_KEYS_COMPOSED_WANTED_MARKER)? {
        return Ok(0);
    }

    let decomposed: Vec<String> = {
        let mut statement = tx
            .prepare("SELECT key FROM album_keys")
            .map_err(|source| Error::store(StoreOp::Prepare, source))?;
        statement
            .query_map([], |row| row.get::<_, String>(0))
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .map_err(|source| Error::store(StoreOp::Query, source))?
            .into_iter()
            .filter(|key| composed(key) != *key)
            .collect()
    };
    let rekeyed = decomposed.len();

    for key in decomposed {
        let named = composed(&key);
        match album_keyed(&tx, &named)? {
            Some(_) => cached(&tx, "DELETE FROM album_keys WHERE key = ?1", params![key])
                .map(drop)
                .map_err(|source| Error::store(StoreOp::Delete, source))?,
            None => re_key_album(&tx, &key, &named)?,
        }
    }

    tx.execute_batch("DROP TABLE album_keys_composed_wanted")
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    tx.commit()
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    if rekeyed > 0 {
        tracing::info!(rekeyed, "album keys were composed as every new key is");
    }

    Ok(rekeyed)
}

pub fn release_key(release: &str) -> String {
    format!(
        "{UNIT_SEPARATOR}{RELEASE_TIER}{UNIT_SEPARATOR}{}",
        release.to_lowercase()
    )
}

pub fn is_keyed_by_its_folder(key: &str) -> bool {
    tier_of(key) == Some(SLEEVE_TIER)
}

fn tier_of(key: &str) -> Option<&str> {
    key.strip_prefix(UNIT_SEPARATOR)?
        .split(UNIT_SEPARATOR)
        .next()
}

fn grouping_keys(
    tags: &TagSet,
    sleeve: Option<&Path>,
    title: &str,
    owner: Option<&str>,
) -> Vec<String> {
    if let Some(release) = named(tags.musicbrainz_album_id.as_deref()) {
        return vec![release_key(release)];
    }

    let mut naming = Vec::new();

    if !tags.compilation
        && let Some(owner) = named(tags.album_artist.as_deref())
    {
        naming.push(album_key(title, Some(owner)));
    }

    if let Some(folder) = sleeve {
        naming.push(sleeve_key(title, folder));
    }

    if naming.is_empty() {
        naming.push(album_key(title, owner));
    }

    naming
}

fn named(value: Option<&str>) -> Option<&str> {
    let named = value?.trim();

    (!named.is_empty()).then_some(named)
}

fn stated(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

pub fn mbid_in(text: Option<&str>) -> Option<Mbid> {
    let text = named(text)?;
    match Mbid::new(text) {
        Ok(mbid) => Some(mbid),

        Err(error) => {
            tracing::debug!(%error, text, "a MusicBrainz id tag holds no id");
            None
        }
    }
}

pub fn isrc_in(text: Option<&str>) -> Option<Isrc> {
    let text = named(text)?;
    match Isrc::new(text) {
        Ok(isrc) => Some(isrc),

        Err(error) => {
            tracing::debug!(%error, text, "an ISRC tag holds no recording code");
            None
        }
    }
}

fn attribution(tags: &TagSet) -> (Option<Billing<'_>>, Option<Billing<'_>>) {
    let album_artist = stated(tags.album_artist.as_deref()).map(|name| {
        Billing::of(
            name,
            tags.musicbrainz_album_artist_id.as_deref(),
            tags.album_artist_sort.as_deref(),
        )
    });
    let artist = stated(tags.artist.as_deref()).map(|name| {
        Billing::of(
            name,
            tags.musicbrainz_artist_id.as_deref(),
            tags.artist_sort.as_deref(),
        )
    });

    if tags.compilation {
        return (None, artist.or(album_artist));
    }

    let owner = album_artist.or(artist);
    (owner, owner)
}

pub fn apply(
    tx: &Transaction<'_>,
    cache: &mut Cache,
    record: &TrackRecord,
    generation: i64,
    extract_cover_art: bool,
) -> Result<bool> {
    if delivered_at(tx, record)? {
        tracing::debug!(
            path = %record.path.display(),
            "leaving a delivered row to the delivery rather than to the root it was walked under"
        );
        return Ok(false);
    }

    let (owner, performer) = attribution(&record.tags);
    let owner_id = match owner {
        Some(billed) => Some(artist(tx, cache, billed)?),
        None => None,
    };

    let performer_id = match performer {
        Some(billed) if owner.is_none_or(|owner| owner.name != billed.name) => {
            Some(artist(tx, cache, billed)?)
        }

        _ => owner_id,
    };

    let album_id = match stated(record.tags.album.as_deref()) {
        Some(title) => Some(album(
            tx,
            cache,
            title,
            owner.map(|billed| billed.name),
            owner_id,
            record,
            extract_cover_art,
        )?),
        None => None,
    };

    follow_a_cut_that_moved(tx, record)?;

    let stored = track(tx, record, performer_id, album_id, generation)?;

    index(tx, &stored, record)?;
    entries_follow_the_length(tx, record)?;
    Ok(true)
}

fn entries_follow_the_length(tx: &Transaction<'_>, record: &TrackRecord) -> Result<()> {
    let (span_start, span_frames) = span_columns(record.span);

    cached(
        tx,
        "UPDATE playlist_entries SET span_frames = ?3
          WHERE path = ?1 AND span_start = ?2 AND span_frames IS NOT ?3",
        params![path_text(&record.path), span_start, span_frames],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    Ok(())
}

fn follow_a_cut_that_moved(tx: &Transaction<'_>, record: &TrackRecord) -> Result<()> {
    let (Some(existing), Some(span)) = (record.existing, record.span) else {
        return Ok(());
    };
    let path = path_text(&record.path);
    let (span_start, _) = span_columns(Some(span));
    let id = existing.get() as i64;

    let held: Option<(i64, Option<i64>, Option<String>)> = queried(
        tx,
        "SELECT span_start, track_number, tagged_title FROM tracks WHERE id = ?1 AND path = ?2",
        params![id, path],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
    .map_err(|source| Error::store(StoreOp::Query, source))?;
    let Some((was_at, number, title)) = held else {
        return Ok(());
    };

    if was_at == span_start {
        return Ok(());
    }

    let same_number = number.is_some() && number == record.tags.track_number.map(i64::from);
    let same_title = title.is_some() && title == record.tags.title;

    if !same_number && !same_title {
        return Ok(());
    }

    let taken: bool = queried(
        tx,
        "SELECT EXISTS (SELECT 1 FROM tracks WHERE path = ?1 AND span_start = ?2)",
        params![path, span_start],
        |row| row.get(0),
    )
    .map_err(|source| Error::store(StoreOp::Query, source))?;

    if taken {
        return Ok(());
    }

    cached(
        tx,
        "UPDATE tracks SET span_start = ?2 WHERE id = ?1",
        params![id, span_start],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;

    for following in CUT_FOLLOWERS {
        cached(tx, following, params![path, was_at, span_start])
            .map_err(|source| Error::store(StoreOp::Update, source))?;
    }
    Ok(())
}

const CUT_FOLLOWERS: [&str; 4] = [
    "UPDATE playlist_entries SET span_start = ?3 WHERE path = ?1 AND span_start = ?2",
    "UPDATE OR IGNORE lyrics_kept SET span_start = ?3 WHERE path = ?1 AND span_start = ?2",
    "UPDATE OR IGNORE lyrics_ahead SET span_start = ?3 WHERE path = ?1 AND span_start = ?2",
    "UPDATE OR IGNORE lyrics_refused SET span_start = ?3 WHERE path = ?1 AND span_start = ?2",
];

fn delivered_at(tx: &Transaction<'_>, record: &TrackRecord) -> Result<bool> {
    let path = path_text(&record.path);
    let (span_start, _) = span_columns(record.span);
    tx.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM tracks
                         WHERE path = ?1 AND span_start = ?2 AND root_id IS NULL)",
    )
    .and_then(|mut statement| statement.query_row(params![path, span_start], |row| row.get(0)))
    .map_err(|source| Error::store(StoreOp::Query, source))
}

pub fn register_root(tx: &Transaction<'_>, canonical: &Path) -> Result<i64> {
    let held = roots_held(tx)?;

    if let Some((_, outer)) = held
        .iter()
        .find(|(_, held)| canonical != held && canonical.starts_with(held))
    {
        return Err(Error::RootInsideRoot {
            path: canonical.to_path_buf(),
            inside: outer.clone(),
        });
    }

    let text = path_text(canonical);

    cached(
        tx,
        "INSERT INTO roots (path) VALUES (?1) ON CONFLICT(path) DO NOTHING",
        params![text],
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))?;

    let id = queried(
        tx,
        "SELECT id FROM roots WHERE path = ?1",
        params![text],
        |row| row.get::<_, i64>(0),
    )
    .map_err(|source| Error::store(StoreOp::Query, source))?;

    let taken_in: Vec<i64> = held
        .iter()
        .filter(|(_, held)| canonical != held && held.starts_with(canonical))
        .map(|(inner, _)| *inner)
        .collect();

    take_in(tx, id, &taken_in)?;

    Ok(id)
}

pub(crate) fn register_root_beside_a_walk(tx: &Transaction<'_>, canonical: &Path) -> Result<()> {
    let widens = roots_held(tx)?
        .iter()
        .any(|(_, held)| canonical != held && held.starts_with(canonical));

    if widens {
        return Ok(());
    }
    register_root(tx, canonical).map(drop)
}

pub(crate) fn root_paths(connection: &Connection) -> Result<Vec<PathBuf>> {
    let mut statement = connection
        .prepare("SELECT path FROM roots")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map([], |row| row.get::<_, String>(0).map(|path| path_of(&path)))
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn hosts_of_roots(connection: &Connection) -> Result<ShareHosts> {
    root_paths(connection).map(ShareHosts::rooting)
}

fn roots_held(tx: &Transaction<'_>) -> Result<Vec<(i64, PathBuf)>> {
    let mut statement = tx
        .prepare("SELECT id, path FROM roots ORDER BY path")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, path_of(&row.get::<_, String>(1)?)))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn take_in(tx: &Transaction<'_>, root: i64, taken: &[i64]) -> Result<()> {
    if taken.is_empty() {
        return Ok(());
    }

    let scoped = taken
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");

    tx.execute(
        &format!("UPDATE tracks SET root_id = ?1 WHERE root_id IN ({scoped})"),
        params![root],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    tx.execute_batch(&format!("DELETE FROM roots WHERE id IN ({scoped})"))
        .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) const STATEMENTS_CACHED: usize = 128;

pub(crate) fn cached(
    connection: &rusqlite::Connection,
    sql: &str,
    bound: impl rusqlite::Params,
) -> rusqlite::Result<usize> {
    connection.prepare_cached(sql)?.execute(bound)
}

pub(crate) fn queried<T>(
    connection: &rusqlite::Connection,
    sql: &str,
    bound: impl rusqlite::Params,
    read: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<T> {
    connection.prepare_cached(sql)?.query_row(bound, read)
}

pub struct Reached(Vec<i64>);

impl Reached {
    pub fn of(mut ids: Vec<i64>) -> Self {
        ids.sort_unstable();
        Self(ids)
    }

    fn holds(&self, id: i64) -> bool {
        self.0.binary_search(&id).is_ok()
    }
}

const fn unreached_in(generation: i64) -> i64 {
    -generation
}

fn scoped(roots: &[i64]) -> String {
    roots
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

pub fn mark_the_unreached(
    tx: &Transaction<'_>,
    roots: &[i64],
    generation: i64,
    reached: &Reached,
) -> Result<u64> {
    if roots.is_empty() {
        return Ok(0);
    }

    let unwritten: Vec<i64> = tx
        .prepare(&format!(
            "SELECT id FROM tracks WHERE root_id IN ({}) AND seen != ?1",
            scoped(roots)
        ))
        .and_then(|mut statement| {
            statement
                .query_map(params![generation], |row| row.get(0))
                .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        })
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let mut marked = 0;

    for id in unwritten.into_iter().filter(|id| !reached.holds(*id)) {
        marked += cached(
            tx,
            "UPDATE tracks SET seen = ?1 WHERE id = ?2",
            params![unreached_in(generation), id],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;
    }
    Ok(marked as u64)
}

pub fn prune(tx: &Transaction<'_>, roots: &[i64], generation: i64) -> Result<u64> {
    if roots.is_empty() {
        return Ok(0);
    }

    let scoped = scoped(roots);

    copies::unreached_links_hand_over_their_history(tx, &scoped, generation)?;

    let removed = forget_rows(
        tx,
        Forgetting::Unreached,
        &[Rows::Unreached {
            roots: &scoped,
            generation,
        }],
    )?;
    let superseded = superseded_in_the_vault(tx, &scoped, generation)?;

    Ok(removed + superseded)
}

fn superseded_in_the_vault(tx: &Transaction<'_>, scoped: &str, generation: i64) -> Result<u64> {
    let unseen: Vec<(i64, String)> = tx
        .prepare(&format!(
            "SELECT id, path FROM tracks WHERE seen = -?1 AND root_id IN ({scoped})
                AND vault_key IS NOT NULL"
        ))
        .and_then(|mut statement| {
            statement
                .query_map(params![generation], |row| Ok((row.get(0)?, row.get(1)?)))
                .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        })
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let supersedable: Vec<Rows<'_>> = unseen
        .into_iter()
        .filter(|(_, path)| path_of(path).exists())
        .map(|(id, _)| Rows::Row(id))
        .collect();
    forget_rows(tx, Forgetting::Superseded, &supersedable)
}

pub fn word_the_titles(connection: &mut Connection) -> Result<()> {
    if !marker_pending(connection, TITLE_WORDS_WANTED_MARKER)? {
        return Ok(());
    }

    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    if !marker_pending(&tx, TITLE_WORDS_WANTED_MARKER)? {
        return Ok(());
    }

    tx.execute_batch(
        "UPDATE tracks SET title_words = words_of(title) WHERE title_words IS NULL;
         DROP TABLE IF EXISTS title_words_wanted;",
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    tx.commit()
        .map_err(|source| Error::store(StoreOp::Transaction, source))
}

pub fn settle_the_credits_if_owed(connection: &mut Connection) -> Result<()> {
    if !credits_owed(connection)? {
        return Ok(());
    }

    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    if !credits_owed(&tx)? {
        return Ok(());
    }

    sweep_orphans(&tx)?;
    tx.commit()
        .map_err(|source| Error::store(StoreOp::Transaction, source))
}

fn credits_owed(connection: &Connection) -> Result<bool> {
    connection
        .query_row("SELECT owed FROM settle_owed", [], |row| row.get(0))
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn marker_pending(connection: &Connection, marker: &str) -> Result<bool> {
    queried(
        connection,
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?1)",
        params![marker],
        |row| row.get(0),
    )
    .map_err(|source| Error::store(StoreOp::Query, source))
}

pub fn sweep_orphans_if_owed(tx: &Transaction<'_>) -> Result<()> {
    match credits_owed(tx)? {
        true => sweep_orphans(tx),
        false => Ok(()),
    }
}

pub fn sweep_orphans(tx: &Transaction<'_>) -> Result<()> {
    credits::credit_the_members(tx)?;
    tx.execute_batch(ORPHANS)
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    tx.execute("UPDATE settle_owed SET owed = 0", [])
        .map(drop)
        .map_err(|source| Error::store(StoreOp::Update, source))
}

pub fn sized_files_under(connection: &Connection, root: i64) -> Result<Vec<(PathBuf, i64)>> {
    let mut statement = connection
        .prepare(
            "SELECT path, MAX(file_size) FROM tracks
              WHERE root_id = ?1 AND vault_key IS NULL GROUP BY path",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let found = statement
        .query_map(params![root], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    Ok(found
        .into_iter()
        .map(|(path, size)| (path_of(&path), size))
        .collect())
}

pub fn rooted_paths_at(
    connection: &Connection,
    path: &str,
    from: &str,
    past: &str,
) -> Result<Vec<(i64, PathBuf)>> {
    let mut statement = connection
        .prepare(
            "SELECT DISTINCT root_id, path FROM tracks
             WHERE root_id IS NOT NULL AND vault_key IS NULL
               AND (path = ?1 OR (path >= ?2 AND path < ?3))",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let found = statement
        .query_map(params![path, from, past], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    Ok(found
        .into_iter()
        .map(|(root, path)| (root, path_of(&path)))
        .collect())
}

pub fn spellings(connection: &Connection) -> Result<Spellings> {
    let mut spellings = Spellings::default();

    let mut rows = connection
        .prepare("SELECT title, artist, genre, composer FROM tracks")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let mut read = rows
        .query([])
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    while let Some(row) = read
        .next()
        .map_err(|source| Error::store(StoreOp::Query, source))?
    {
        let title: String = row
            .get(0)
            .map_err(|source| Error::store(StoreOp::Query, source))?;
        let artist: Option<String> = row
            .get(1)
            .map_err(|source| Error::store(StoreOp::Query, source))?;
        let genre: Option<String> = row
            .get(2)
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        let composer: Option<String> = row
            .get(3)
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        spellings.taking(Column::Title, &title);

        if let Some(composer) = composer {
            for composer in composer.split(LISTED_APART_BY) {
                spellings.taking(Column::Composer, composer);
            }
        }

        if let Some(artist) = artist {
            spellings.taking(Column::Artist, &artist);
        }

        if let Some(genre) = genre {
            spellings.taking(Column::Genre, &genre);
        }
    }

    for (column, named) in [
        (Column::Artist, "SELECT name FROM artists"),
        (Column::Album, "SELECT title FROM albums"),
        (Column::Genre, "SELECT name FROM artist_genres"),
        (
            Column::Label,
            "SELECT label FROM albums WHERE label IS NOT NULL",
        ),
    ] {
        let mut statement = connection
            .prepare(named)
            .map_err(|source| Error::store(StoreOp::Prepare, source))?;

        let found = statement
            .query_map([], |row| row.get::<_, String>(0))
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        for name in found {
            spellings.taking(column, &name);
        }
    }

    Ok(spellings)
}

pub(crate) const WORDS_OF: &str = "words_of";

pub(crate) const LISTS_WORDS: &str = "lists_words";

pub(crate) const HOLDS_WORDS: &str = "holds_words";

pub(crate) const SPREAD_OF: &str = "spread_of";

const FIBONACCI_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

pub(crate) fn spread_of(artist: i64) -> i64 {
    let mixed = u128::from(artist.cast_unsigned().wrapping_mul(FIBONACCI_MULTIPLIER) >> 32);
    i64::try_from((mixed * REFRESH_SPREAD.as_nanos()) >> 32).unwrap_or_default()
}

pub(crate) fn words_of(text: &str) -> String {
    folded_letters(text)
        .split(|glyph: char| !glyph.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn lists_words(list: &str, words: &str) -> bool {
    list.split(LISTED_APART_BY)
        .any(|listed| words_of(listed) == words)
}

pub(crate) fn holds_words(text: &str, pieces: &str, phrased: bool) -> bool {
    let folded = folded_letters(text);
    let held: Vec<&str> = folded
        .split(|letter: char| !is_lettered(letter))
        .filter(|token| !token.is_empty())
        .collect();
    let asked: Vec<&str> = pieces.split(' ').collect();

    match phrased {
        true => held.windows(asked.len()).any(|run| run == asked.as_slice()),
        false => asked
            .iter()
            .all(|piece| held.iter().any(|token| token.starts_with(piece))),
    }
}

pub(crate) fn marks_in(name: &str) -> usize {
    name.chars().filter(|letter| !letter.is_ascii()).count()
}

fn artist(tx: &Transaction<'_>, cache: &mut Cache, billed: Billing<'_>) -> Result<i64> {
    let key = folded_letters(billed.name);
    let mbid = mbid_in(billed.mbid);
    let marks = marks_in(billed.name);

    if let Some(known) = cache.artists.get_mut(&key) {
        if !known.identified
            && let Some(mbid) = &mbid
        {
            fill_artist_mbid(tx, known.id, mbid)?;
            known.identified = true;
        }

        if marks > known.marks {
            respell_artist(tx, known.id, billed.name)?;
            known.marks = marks;
        }

        if !known.sorted
            && let Some(sort) = billed.sort
        {
            note_the_tagged_sort(tx, known.id, sort)?;
            known.sorted = true;
        }

        return Ok(known.id);
    }

    let known = match held_artist(tx, &key)? {
        Some(held) => {
            let held_marks = marks_in(&held.name);

            if marks > held_marks {
                respell_artist(tx, held.id, billed.name)?;
            }

            if !held.identified
                && let Some(mbid) = &mbid
            {
                fill_artist_mbid(tx, held.id, mbid)?;
            }

            if let Some(sort) = billed.sort {
                note_the_tagged_sort(tx, held.id, sort)?;
            }
            KnownArtist {
                id: held.id,
                identified: held.identified || mbid.is_some(),
                marks: marks.max(held_marks),
                sorted: billed.sort.is_some(),
            }
        }

        None => queried(
            tx,
            "INSERT INTO artists (key, name, mbid, tagged_sort) VALUES (?1, ?2, ?3, ?4)
                 RETURNING id, mbid IS NOT NULL",
            params![
                key,
                billed.name,
                mbid.as_ref().map(Mbid::as_str),
                billed.sort
            ],
            |row| {
                Ok(KnownArtist {
                    id: row.get(0)?,
                    identified: row.get(1)?,
                    marks,
                    sorted: billed.sort.is_some(),
                })
            },
        )
        .map_err(|source| Error::store(StoreOp::Insert, source))?,
    };

    cache.artists.insert(key, known);
    Ok(known.id)
}

pub(crate) fn artist_named_in(tx: &Transaction<'_>, name: &str, mbid: Option<&str>) -> Result<i64> {
    artist(tx, &mut Cache::default(), Billing::named(name, mbid))
}

fn held_artist(tx: &Transaction<'_>, key: &str) -> Result<Option<Held>> {
    queried(
        tx,
        "SELECT id, name, key, mbid IS NOT NULL FROM artists WHERE key = ?1",
        params![key],
        Held::read,
    )
    .optional()
    .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn artist_named(tx: &Transaction<'_>, name: &str, mbid: Option<&Mbid>) -> Result<i64> {
    let key = folded_letters(name);

    if let Some(held) = held_artist(tx, &key)? {
        if !held.identified
            && let Some(mbid) = mbid
        {
            fill_artist_mbid(tx, held.id, mbid)?;
        }

        return Ok(held.id);
    }

    queried(
        tx,
        "INSERT INTO artists (key, name, mbid) VALUES (?1, ?2, ?3) RETURNING id",
        params![key, name, mbid.map(Mbid::as_str)],
        |row| row.get(0),
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

fn respell_artist(tx: &Transaction<'_>, artist: i64, name: &str) -> Result<()> {
    cached(
        tx,
        "UPDATE artists SET name = ?1 WHERE id = ?2",
        params![name, artist],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn note_the_tagged_sort(tx: &Transaction<'_>, artist: i64, sort: &str) -> Result<()> {
    cached(
        tx,
        "UPDATE artists SET tagged_sort = ?1 WHERE id = ?2 AND tagged_sort IS NOT ?1",
        params![sort, artist],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn fill_artist_mbid(tx: &Transaction<'_>, artist: i64, mbid: &Mbid) -> Result<()> {
    cached(
        tx,
        "UPDATE artists SET mbid = ?1 WHERE id = ?2 AND mbid IS NULL",
        params![mbid.as_str(), artist],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn album(
    tx: &Transaction<'_>,
    cache: &mut Cache,
    title: &str,
    owner: Option<&str>,
    owner_id: Option<i64>,
    record: &TrackRecord,
    extract_cover_art: bool,
) -> Result<i64> {
    let naming = grouping_keys(&record.tags, record.sleeve.as_deref(), title, owner);
    let year = record.tags.date.as_deref().and_then(year);
    let mbid = mbid_in(record.tags.musicbrainz_album_id.as_deref());
    let release_group = mbid_in(record.tags.musicbrainz_release_group_id.as_deref());
    let declaration = Declaration::of(&record.tags);

    let kept = kept_where_it_was(tx, record, title, &naming)?;
    let held = kept.or_else(|| naming.iter().find_map(|key| cache.albums.get(key).copied()));

    let id = match held {
        Some(mut held) => {
            if held.owner.is_some() && held.owner != owner_id {
                disown(tx, held.id)?;
                held.owner = None;
            }

            if let Some(year) = year
                && held.year.is_none()
            {
                fill_year(tx, held.id, year)?;
                held.year = Some(year);
            }

            if declaration.fills(held.declared) {
                fill_declared(tx, held.id, &declaration)?;
                held.declared = declaration.over(held.declared);
            }

            if kept.is_some() {
                lend_the_free_names(tx, cache, &naming, held)?;
            } else {
                name_the_album(tx, cache, &naming, held)?;
            }
            held.id
        }

        None => {
            let declared = Tagged {
                title,
                owner_id,
                year,
                mbid: mbid.as_ref().map(Mbid::as_str),
                release_group: release_group.as_ref().map(Mbid::as_str),
                declaration: &declaration,
            };
            let grouped = match album_already_named(tx, &naming)? {
                Some(held) => fill_album(tx, held, &declared)?,
                None => make_album(tx, &declared)?,
            };

            name_the_album(tx, cache, &naming, grouped)?;
            grouped.id
        }
    };

    if let Some(sort) = named(record.tags.album_sort.as_deref())
        && cache.sorted_albums.insert(id)
    {
        note_the_album_tagged_sort(tx, id, sort)?;
    }

    if extract_cover_art && !cache.covered.contains(&id) && owe_a_cover(tx, cache, id, record)? {
        cache.covered.insert(id);
    }
    Ok(id)
}

struct Tagged<'a> {
    title: &'a str,
    owner_id: Option<i64>,
    year: Option<i64>,
    mbid: Option<&'a str>,
    release_group: Option<&'a str>,
    declaration: &'a Declaration<'a>,
}

pub(crate) fn album_received_in(
    tx: &Transaction<'_>,
    title: &str,
    track_artist: Option<&str>,
    tags: &TagSet,
) -> Result<i64> {
    let album_artist = named(tags.album_artist.as_deref());
    let owner = if tags.compilation {
        None
    } else {
        album_artist.or(track_artist)
    };
    let owner_id = owner
        .map(|name| {
            let identity = album_artist
                .filter(|album_artist| *album_artist == name)
                .and(tags.musicbrainz_album_artist_id.as_deref());
            artist_named_in(tx, name, identity)
        })
        .transpose()?;

    let naming = grouping_keys(tags, None, title, owner);
    let year = tags.date.as_deref().and_then(year);
    let mbid = mbid_in(tags.musicbrainz_album_id.as_deref());
    let release_group = mbid_in(tags.musicbrainz_release_group_id.as_deref());
    let declaration = Declaration::of(tags);

    let grouped = match album_already_named(tx, &naming)? {
        Some(held) => {
            let mut grouped = grouped_album(tx, held)?;

            if grouped.owner.is_some() && grouped.owner != owner_id {
                disown(tx, grouped.id)?;
                grouped.owner = None;
            }

            if let Some(year) = year
                && grouped.year.is_none()
            {
                fill_year(tx, grouped.id, year)?;
            }

            if declaration.fills(grouped.declared) {
                fill_declared(tx, grouped.id, &declaration)?;
            }
            grouped
        }

        None => make_album(
            tx,
            &Tagged {
                title,
                owner_id,
                year,
                mbid: mbid.as_ref().map(Mbid::as_str),
                release_group: release_group.as_ref().map(Mbid::as_str),
                declaration: &declaration,
            },
        )?,
    };

    name_the_album(tx, &mut Cache::default(), &naming, grouped)?;

    Ok(grouped.id)
}

fn grouped_album(tx: &Transaction<'_>, id: i64) -> Result<Grouped> {
    queried(
        tx,
        "SELECT id, artist_id, year, barcode IS NOT NULL, catalog_number IS NOT NULL,
                label IS NOT NULL, tagged_tracks IS NOT NULL
           FROM albums WHERE id = ?1",
        params![id],
        grouped_row,
    )
    .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn album_keyed(tx: &Transaction<'_>, key: &str) -> Result<Option<i64>> {
    queried(
        tx,
        "SELECT album_id FROM album_keys WHERE key = ?1",
        params![key],
        |row| row.get(0),
    )
    .optional()
    .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn keys_of(tx: &Transaction<'_>, album: i64) -> Result<Vec<String>> {
    let mut statement = tx
        .prepare_cached("SELECT key FROM album_keys WHERE album_id = ?1 ORDER BY key")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map(params![album], |row| row.get(0))
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn key_album(tx: &Transaction<'_>, key: &str, album: i64) -> Result<()> {
    cached(
        tx,
        "INSERT INTO album_keys (key, album_id) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET album_id = excluded.album_id",
        params![key, album],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

pub(crate) fn re_key_album(tx: &Transaction<'_>, was: &str, now: &str) -> Result<()> {
    cached(
        tx,
        "UPDATE album_keys SET key = ?2 WHERE key = ?1",
        params![was, now],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn note_the_album_tagged_sort(tx: &Transaction<'_>, album: i64, sort: &str) -> Result<()> {
    cached(
        tx,
        "UPDATE albums SET tagged_sort = ?1 WHERE id = ?2 AND tagged_sort IS NOT ?1",
        params![sort, album],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn fill_album(tx: &Transaction<'_>, album: i64, tagged: &Tagged<'_>) -> Result<Grouped> {
    queried(
        tx,
        "UPDATE albums SET
             title          = ?2,
             artist_id      = CASE WHEN artist_id IS ?3 THEN artist_id END,
             year           = coalesce(year, ?4),
             mbid           = coalesce(?5, mbid),
             release_group  = coalesce(?6, release_group),
             barcode        = coalesce(?7, barcode),
             catalog_number = coalesce(?8, catalog_number),
             label          = coalesce(?9, label),
             tagged_tracks  = coalesce(?10, tagged_tracks)
         WHERE id = ?1
         RETURNING id, artist_id, year, barcode IS NOT NULL,
                   catalog_number IS NOT NULL, label IS NOT NULL,
                   tagged_tracks IS NOT NULL",
        params![
            album,
            tagged.title,
            tagged.owner_id,
            tagged.year,
            tagged.mbid,
            tagged.release_group,
            tagged.declaration.barcode,
            tagged.declaration.catalog_number,
            tagged.declaration.label,
            tagged.declaration.tagged_tracks,
        ],
        grouped_row,
    )
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn kept_where_it_was(
    tx: &Transaction<'_>,
    record: &TrackRecord,
    title: &str,
    naming: &[String],
) -> Result<Option<Grouped>> {
    let Some(folder) = record.sleeve.as_deref() else {
        return Ok(None);
    };
    let sleeve = sleeve_key(title, folder);

    if !naming.contains(&sleeve) {
        return Ok(None);
    }

    let Some(was) = album_of_the_row(tx, record)? else {
        return Ok(None);
    };

    for key in naming {
        match album_keyed(tx, key)? {
            Some(named) if *key != sleeve || named == was => return Ok(None),
            _ => {}
        }
    }

    let held = queried(
        tx,
        "SELECT id, artist_id, year, barcode IS NOT NULL, catalog_number IS NOT NULL,
                    label IS NOT NULL, tagged_tracks IS NOT NULL, title
               FROM albums WHERE id = ?1",
        params![was],
        |row| Ok((grouped_row(row)?, row.get::<_, String>(7)?)),
    )
    .optional()
    .map_err(|source| Error::store(StoreOp::Query, source))?;
    Ok(held
        .filter(|(_, called)| called.to_lowercase() == title.to_lowercase())
        .map(|(grouped, _)| grouped))
}

fn album_of_the_row(tx: &Transaction<'_>, record: &TrackRecord) -> Result<Option<i64>> {
    let path = path_text(&record.path);
    let (span_start, _) = span_columns(record.span);
    tx.prepare_cached("SELECT album_id FROM tracks WHERE path = ?1 AND span_start = ?2")
        .and_then(|mut statement| {
            statement
                .query_row(params![path, span_start], |row| row.get(0))
                .optional()
        })
        .map(Option::flatten)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn lend_the_free_names(
    tx: &Transaction<'_>,
    cache: &mut Cache,
    naming: &[String],
    grouped: Grouped,
) -> Result<()> {
    for key in naming {
        cached(
            tx,
            "INSERT INTO album_keys (key, album_id) VALUES (?1, ?2) ON CONFLICT(key) DO NOTHING",
            params![key, grouped.id],
        )
        .map_err(|source| Error::store(StoreOp::Insert, source))?;

        if album_keyed(tx, key)? == Some(grouped.id) {
            cache.albums.insert(key.clone(), grouped);
        }
    }

    Ok(())
}

fn album_already_named(tx: &Transaction<'_>, naming: &[String]) -> Result<Option<i64>> {
    for key in naming {
        if let Some(held) = album_keyed(tx, key)? {
            return Ok(Some(held));
        }
    }

    Ok(None)
}

fn name_the_album(
    tx: &Transaction<'_>,
    cache: &mut Cache,
    naming: &[String],
    grouped: Grouped,
) -> Result<()> {
    for key in naming {
        if cache.albums.insert(key.clone(), grouped).is_some() {
            continue;
        }

        cached(
            tx,
            "INSERT INTO album_keys (key, album_id) VALUES (?1, ?2) ON CONFLICT(key) DO NOTHING",
            params![key, grouped.id],
        )
        .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }

    Ok(())
}

fn make_album(tx: &Transaction<'_>, tagged: &Tagged<'_>) -> Result<Grouped> {
    let grouped = queried(
        tx,
        "INSERT INTO albums (title, artist_id, year, mbid, release_group,
                                 barcode, catalog_number, label, tagged_tracks)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             RETURNING id, artist_id, year, barcode IS NOT NULL,
                       catalog_number IS NOT NULL, label IS NOT NULL,
                       tagged_tracks IS NOT NULL",
        params![
            tagged.title,
            tagged.owner_id,
            tagged.year,
            tagged.mbid,
            tagged.release_group,
            tagged.declaration.barcode,
            tagged.declaration.catalog_number,
            tagged.declaration.label,
            tagged.declaration.tagged_tracks,
        ],
        grouped_row,
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))?;

    Ok(grouped)
}

fn grouped_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Grouped> {
    Ok(Grouped {
        id: row.get(0)?,
        owner: row.get(1)?,
        year: row.get(2)?,
        declared: Declared {
            barcode: row.get(3)?,
            catalog_number: row.get(4)?,
            label: row.get(5)?,
            tagged_tracks: row.get(6)?,
        },
    })
}

fn disown(tx: &Transaction<'_>, album: i64) -> Result<()> {
    cached(
        tx,
        "UPDATE albums SET artist_id = NULL WHERE id = ?1",
        params![album],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn fill_year(tx: &Transaction<'_>, album: i64, year: i64) -> Result<()> {
    cached(
        tx,
        "UPDATE albums SET year = ?1 WHERE id = ?2 AND year IS NULL",
        params![year, album],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

fn fill_declared(tx: &Transaction<'_>, album: i64, declared: &Declaration<'_>) -> Result<()> {
    cached(
        tx,
        "UPDATE albums SET
             barcode        = coalesce(barcode, ?1),
             catalog_number = coalesce(catalog_number, ?2),
             label          = coalesce(label, ?3),
             tagged_tracks  = coalesce(tagged_tracks, ?4)
         WHERE id = ?5",
        params![
            declared.barcode,
            declared.catalog_number,
            declared.label,
            declared.tagged_tracks,
            album
        ],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub const A_SMALL_COVER_BELOW: u32 = 1000;
const BETTERED_BY_AT_LEAST: u32 = 2;

pub fn betters(candidate: &CoverArt, held: &CoverArt) -> bool {
    let (Some(held), Some(candidate)) = (held.shorter_side(), candidate.shorter_side()) else {
        return false;
    };
    held < A_SMALL_COVER_BELOW && candidate >= held.saturating_mul(BETTERED_BY_AT_LEAST)
}

pub(crate) fn keep_the_cover(
    connection: &rusqlite::Connection,
    album: i64,
    art: &CoverArt,
) -> Result<()> {
    cached(
        connection,
        "INSERT INTO album_covers (album_id, format, art) VALUES (?1, ?2, ?3)
             ON CONFLICT (album_id) DO UPDATE SET format = excluded.format, art = excluded.art",
        params![album, image_format_code(art.format), art.bytes],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub(crate) fn let_go_of_the_cover(connection: &rusqlite::Connection, album: i64) -> Result<()> {
    cached(
        connection,
        "DELETE FROM album_covers WHERE album_id = ?1",
        params![album],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) fn held_picture(
    connection: &rusqlite::Connection,
    album: i64,
    source: Option<CoverSource>,
) -> Result<Option<CoverArt>> {
    let held = queried(
        connection,
        "SELECT c.art FROM album_covers c JOIN albums a ON a.id = c.album_id
              WHERE a.id = ?1 AND a.cover_path IS NULL
                AND (?2 IS NULL OR a.cover_source = ?2)",
        params![album, source.map(cover_source_code)],
        |row| row.get::<_, Vec<u8>>(0),
    )
    .optional()
    .map_err(|source| Error::store(StoreOp::Query, source))?;
    Ok(held.and_then(|bytes| {
        Some(CoverArt {
            format: ImageFormat::sniff(&bytes)?,
            bytes,
        })
    }))
}

fn cover_present(tx: &Transaction<'_>, album: i64) -> Result<bool> {
    queried(
        tx,
        "SELECT (cover_print IS NOT NULL AND cover_source = ?2) OR cover_path IS NOT NULL
               FROM albums WHERE id = ?1",
        params![album, cover_source_code(CoverSource::File)],
        |row| row.get::<_, bool>(0),
    )
    .optional()
    .map(|present| present.unwrap_or(true))
    .map_err(|source| Error::store(StoreOp::Query, source))
}

fn owe_a_cover(
    tx: &Transaction<'_>,
    cache: &mut Cache,
    album: i64,
    record: &TrackRecord,
) -> Result<bool> {
    if cover_present(tx, album)? {
        return Ok(true);
    }

    if record.embeds_a_picture {
        cache.owed_covers.push((album, record.path.clone()));
    }
    Ok(false)
}

const RETAGGED: &str = "(NOT (tracks.named_by_its_stem AND excluded.named_by_its_stem)
    AND (tracks.tagged_title  IS NOT excluded.tagged_title
      OR tracks.tagged_artist IS NOT excluded.tagged_artist))";

const ANSWERED_AND_UNCHANGED: &str = "tracks.answered IS NOT NULL
    AND tracks.file_size      =  excluded.file_size
    AND tracks.modified       =  excluded.modified
    AND tracks.sheet_modified IS excluded.sheet_modified
    AND tracks.span_frames    IS excluded.span_frames";

static UPSERT_TRACK: LazyLock<String> = LazyLock::new(|| {
    format!(
        "INSERT INTO tracks (
             root_id, path, title, artist, artist_id, album_id, track_number, disc_number,
             duration, sample_rate, channels, sample_format, codec,
             rg_track_gain, rg_track_peak, rg_album_gain, rg_album_peak,
             file_size, modified, sheet_modified, added, seen, span_start, span_frames,
             mbid, artist_mbid, release_track_mbid, isrc, tagged_title, tagged_artist,
             genre, lyrics, release_title, asked, answered, named_by_its_stem, packets,
             title_sort, artist_sort, numbered_by_its_stem, track_total, walked, explicit,
             composer
         ) VALUES (
             ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
             ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26,
             ?27, ?28, ?29, ?30, ?31, ?32, NULL, NULL, NULL, ?33, ?34, ?35, ?36, ?37, ?38, ?39, ?40,
             ?41
         )
         ON CONFLICT(path, span_start) DO UPDATE SET
             root_id            = excluded.root_id,
             title              = CASE
                 WHEN tracks.answered IS NULL                            THEN excluded.title
                 WHEN {RETAGGED} THEN excluded.title
                 ELSE tracks.title END,
             artist             = CASE
                 WHEN tracks.answered IS NULL                            THEN excluded.artist
                 WHEN {RETAGGED} THEN excluded.artist
                 ELSE tracks.artist END,
             artist_id          = CASE
                 WHEN tracks.answered IS NULL                            THEN excluded.artist_id
                 WHEN {RETAGGED} THEN excluded.artist_id
                 ELSE tracks.artist_id END,
             album_id           = excluded.album_id,
             track_number       = CASE
                 WHEN {ANSWERED_AND_UNCHANGED} THEN tracks.track_number
                 ELSE excluded.track_number END,
             numbered_by_its_stem = CASE
                 WHEN {ANSWERED_AND_UNCHANGED} THEN tracks.numbered_by_its_stem
                 ELSE excluded.numbered_by_its_stem END,
             disc_number        = CASE
                 WHEN {ANSWERED_AND_UNCHANGED} THEN tracks.disc_number
                 ELSE excluded.disc_number END,
             duration           = excluded.duration,
             sample_rate        = excluded.sample_rate,
             channels           = excluded.channels,
             sample_format      = excluded.sample_format,
             codec              = excluded.codec,
             rg_track_gain      = excluded.rg_track_gain,
             rg_track_peak      = excluded.rg_track_peak,
             rg_album_gain      = excluded.rg_album_gain,
             rg_album_peak      = excluded.rg_album_peak,
             file_size          = excluded.file_size,
             modified           = excluded.modified,
             sheet_modified     = excluded.sheet_modified,
             seen               = excluded.seen,
             span_frames        = excluded.span_frames,
             mbid               = CASE
                 WHEN {ANSWERED_AND_UNCHANGED} THEN tracks.mbid
                 WHEN excluded.mbid IS NOT NULL                          THEN excluded.mbid
                 WHEN {RETAGGED} THEN NULL
                 ELSE tracks.mbid END,
             artist_mbid        = CASE
                 WHEN {ANSWERED_AND_UNCHANGED} THEN tracks.artist_mbid
                 WHEN excluded.artist_mbid IS NOT NULL                   THEN excluded.artist_mbid
                 WHEN {RETAGGED} THEN NULL
                 ELSE tracks.artist_mbid END,
             release_track_mbid = CASE
                 WHEN {ANSWERED_AND_UNCHANGED} THEN tracks.release_track_mbid
                 WHEN excluded.release_track_mbid IS NOT NULL            THEN excluded.release_track_mbid
                 WHEN {RETAGGED} THEN NULL
                 ELSE tracks.release_track_mbid END,
             isrc               = CASE
                 WHEN {ANSWERED_AND_UNCHANGED} THEN tracks.isrc
                 WHEN excluded.isrc IS NOT NULL                          THEN excluded.isrc
                 WHEN {RETAGGED} THEN NULL
                 ELSE tracks.isrc END,
             tagged_title       = excluded.tagged_title,
             tagged_artist      = excluded.tagged_artist,
             named_by_its_stem  = excluded.named_by_its_stem,
             packets            = excluded.packets,
             walked             = excluded.walked,
             title_sort         = excluded.title_sort,
             artist_sort        = excluded.artist_sort,
             track_total        = excluded.track_total,
             genre              = excluded.genre,
             explicit           = excluded.explicit,
             composer           = excluded.composer,
             lyrics             = excluded.lyrics,
             probe_again        = 0,
             vault_key          = CASE
                 WHEN tracks.file_size   = excluded.file_size
                  AND tracks.modified    = excluded.modified
                  AND tracks.span_frames IS excluded.span_frames THEN tracks.vault_key
                 ELSE NULL END,
             vault_path         = CASE
                 WHEN tracks.file_size   = excluded.file_size
                  AND tracks.modified    = excluded.modified
                  AND tracks.span_frames IS excluded.span_frames THEN tracks.vault_path
                 ELSE NULL END,
             vault_bits         = CASE
                 WHEN tracks.file_size   = excluded.file_size
                  AND tracks.modified    = excluded.modified
                  AND tracks.span_frames IS excluded.span_frames THEN tracks.vault_bits
                 ELSE NULL END,
             asks               = CASE
                 WHEN {RETAGGED} THEN 0
                 ELSE tracks.asks END,
             refusals           = CASE
                 WHEN {RETAGGED} THEN 0
                 ELSE tracks.refusals END,
             answered           = CASE
                 WHEN {RETAGGED} THEN NULL
                 ELSE tracks.answered END
         RETURNING id, title, artist, artist_id"
    )
});

fn track(
    tx: &Transaction<'_>,
    record: &TrackRecord,
    artist_id: Option<i64>,
    album_id: Option<i64>,
    generation: i64,
) -> Result<Stored> {
    let ReplayGain {
        track_gain,
        track_peak,
        album_gain,
        album_peak,
    } = record.tags.heard_gain();
    let now = to_nanos(SystemTime::now());
    let path = path_text(&record.path);
    let (span_start, span_frames) = span_columns(record.span);

    queried(
        tx,
        UPSERT_TRACK.as_str(),
        params![
            record.root_id,
            path,
            title(record),
            record.tags.artist,
            artist_id,
            album_id,
            record.tags.track_number,
            record.tags.disc_number,
            record.duration.map(|frames| frames.get() as i64),
            i64::from(record.spec.rate.hz()),
            i64::from(record.spec.channel_count().get()),
            format_code(record.spec.format),
            codec_code(record.codec),
            track_gain.map(|gain| f64::from(gain.get())),
            track_peak.map(f64::from),
            album_gain.map(|gain| f64::from(gain.get())),
            album_peak.map(f64::from),
            i64::try_from(record.file_size).unwrap_or(i64::MAX),
            to_nanos(record.modified),
            record.sheet_modified.map(to_nanos),
            now,
            generation,
            span_start,
            span_frames,
            mbid_in(record.tags.musicbrainz_track_id.as_deref()).map(|mbid| mbid.to_string()),
            mbid_in(record.tags.musicbrainz_artist_id.as_deref()).map(|mbid| mbid.to_string()),
            mbid_in(record.tags.musicbrainz_release_track_id.as_deref())
                .map(|mbid| mbid.to_string()),
            isrc_in(record.tags.isrc.as_deref())
                .as_ref()
                .map(Isrc::as_str),
            record.tags.title,
            record.tags.artist,
            record.tags.genre,
            record.tags.lyrics,
            record.named_by_its_stem,
            record.packets.map(|digest| digest.0.cast_signed()),
            named(record.tags.title_sort.as_deref()),
            named(record.tags.artist_sort.as_deref()),
            record.numbered_by_its_stem,
            record.tags.track_total.map(i64::from),
            record.walked.as_ref().map(Walked::written),
            record.tags.explicit,
            named(record.tags.credits.composer.as_deref()),
        ],
        |row| {
            Ok(Stored {
                id: row.get(0)?,
                title: row.get(1)?,
                artist: row.get(2)?,
                artist_id: row.get(3)?,
            })
        },
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

struct Stored {
    id: i64,
    title: String,
    artist: Option<String>,
    artist_id: Option<i64>,
}

fn index(tx: &Transaction<'_>, stored: &Stored, record: &TrackRecord) -> Result<()> {
    index_row(
        tx,
        stored.id,
        &stored.title,
        &indexed_artist(
            stored.artist.as_deref(),
            record.tags.album_artist.as_deref(),
        ),
        record.tags.album.as_deref().unwrap_or_default(),
        &indexed_genre_of(tx, record.tags.genre.as_deref(), stored.artist_id)?,
    )
}

pub(crate) fn index_row(
    tx: &Transaction<'_>,
    id: i64,
    title: &str,
    artist: &str,
    album: &str,
    genre: &str,
) -> Result<()> {
    cached(tx, "DELETE FROM tracks_fts WHERE rowid = ?1", params![id])
        .map_err(|source| Error::store(StoreOp::Delete, source))?;

    let owner = album_owner_of(tx, id)?;
    let artist = indexed_artist(Some(artist), owner.as_deref());
    let sung = sung_by(tx, id)?;
    cached(
        tx,
        "INSERT INTO tracks_fts (rowid, title, artist, album, genre, lyrics)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            id,
            folded_letters(title),
            folded_letters(&artist),
            folded_letters(album),
            folded_letters(genre),
            sung,
        ],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

const THE_OWNER_OF_A_TRACKS_ALBUM: &str = "SELECT ar.name
       FROM tracks t
       JOIN albums a ON a.id = t.album_id
       JOIN artists ar ON ar.id = a.artist_id
      WHERE t.id = ?1";

fn album_owner_of(tx: &Transaction<'_>, id: i64) -> Result<Option<String>> {
    queried(tx, THE_OWNER_OF_A_TRACKS_ALBUM, params![id], |row| {
        row.get(0)
    })
    .optional()
    .map_err(|source| Error::store(StoreOp::Query, source))
}

const THE_WORDS_A_TRACK_SINGS: &str = "SELECT coalesce(t.lyrics, k.text)
       FROM tracks t
       LEFT JOIN lyrics_kept k ON k.path = t.path AND k.span_start = t.span_start
      WHERE t.id = ?1";

fn sung_by(tx: &Transaction<'_>, id: i64) -> Result<String> {
    let held: Option<String> = queried(tx, THE_WORDS_A_TRACK_SINGS, params![id], |row| row.get(0))
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?
        .flatten();

    Ok(held.as_deref().map(sung_words).unwrap_or_default())
}

pub(crate) fn index_what_is_sung(
    tx: &Transaction<'_>,
    path: &str,
    span_start: i64,
    text: Option<&str>,
) -> Result<()> {
    cached(
        tx,
        "UPDATE tracks_fts SET lyrics = ?1
          WHERE rowid IN (SELECT id FROM tracks
                           WHERE path = ?2 AND span_start = ?3 AND lyrics IS NULL)",
        params![text.map(sung_words).unwrap_or_default(), path, span_start],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub(crate) fn sung_words(text: &str) -> String {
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

    folded_letters(&words)
}

struct Indexable {
    id: i64,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    genre: Option<String>,
}

pub(crate) fn reindex_the_tracks_of(tx: &Transaction<'_>, artist: i64) -> Result<()> {
    let given = genres_of_the_artist(tx, Some(artist))?;
    let mut statement = tx
        .prepare(
            "SELECT t.id, t.title, t.artist, a.title, t.genre
               FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
              WHERE t.artist_id = ?1",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let held: Vec<Indexable> = statement
        .query_map(params![artist], |row| {
            Ok(Indexable {
                id: row.get(0)?,
                title: row.get(1)?,
                artist: row.get(2)?,
                album: row.get(3)?,
                genre: row.get(4)?,
            })
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    drop(statement);

    for track in held {
        index_row(
            tx,
            track.id,
            &track.title,
            track.artist.as_deref().unwrap_or_default(),
            track.album.as_deref().unwrap_or_default(),
            &indexed_genre(track.genre.as_deref(), &given),
        )?;
    }

    Ok(())
}

pub(crate) fn reindex_the_track(tx: &Transaction<'_>, id: i64) -> Result<()> {
    let held = tx
        .query_row(
            "SELECT t.title, t.artist, a.title, t.genre, t.artist_id
               FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
              WHERE t.id = ?1",
            params![id],
            |row| {
                Ok((
                    Indexable {
                        id,
                        title: row.get(0)?,
                        artist: row.get(1)?,
                        album: row.get(2)?,
                        genre: row.get(3)?,
                    },
                    row.get::<_, Option<i64>>(4)?,
                ))
            },
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;
    let Some((track, artist)) = held else {
        return Ok(());
    };

    index_row(
        tx,
        id,
        &track.title,
        track.artist.as_deref().unwrap_or_default(),
        track.album.as_deref().unwrap_or_default(),
        &indexed_genre_of(tx, track.genre.as_deref(), artist)?,
    )
}

pub(crate) fn reindex_the_tracks_on(tx: &Transaction<'_>, album: i64) -> Result<()> {
    let mut statement = tx
        .prepare(
            "SELECT t.id, t.title, t.artist, a.title, t.genre, t.artist_id
               FROM tracks t JOIN albums a ON a.id = t.album_id
              WHERE t.album_id = ?1",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let held: Vec<(Indexable, Option<i64>)> = statement
        .query_map(params![album], |row| {
            Ok((
                Indexable {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    artist: row.get(2)?,
                    album: row.get(3)?,
                    genre: row.get(4)?,
                },
                row.get(5)?,
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    drop(statement);

    for (track, artist) in held {
        index_row(
            tx,
            track.id,
            &track.title,
            track.artist.as_deref().unwrap_or_default(),
            track.album.as_deref().unwrap_or_default(),
            &indexed_genre_of(tx, track.genre.as_deref(), artist)?,
        )?;
    }

    Ok(())
}

pub(crate) fn indexed_genre_of(
    tx: &Transaction<'_>,
    tagged: Option<&str>,
    artist: Option<i64>,
) -> Result<String> {
    Ok(indexed_genre(tagged, &genres_of_the_artist(tx, artist)?))
}

fn genres_of_the_artist(tx: &Transaction<'_>, artist: Option<i64>) -> Result<Vec<String>> {
    let Some(artist) = artist else {
        return Ok(Vec::new());
    };

    let mut statement = tx
        .prepare("SELECT name FROM artist_genres WHERE artist_id = ?1 ORDER BY weight DESC, name")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let named = statement
        .query_map(params![artist], |row| row.get::<_, String>(0))
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    Ok(named)
}

fn indexed_genre(tagged: Option<&str>, given: &[String]) -> String {
    let mut named: Vec<&str> = Vec::with_capacity(given.len() + 1);

    named.extend(tagged.map(str::trim).filter(|genre| !genre.is_empty()));

    for genre in given {
        let genre = genre.trim();

        if !genre.is_empty() && !named.iter().any(|held| held.eq_ignore_ascii_case(genre)) {
            named.push(genre);
        }
    }

    named.join(" ")
}

fn indexed_artist(artist: Option<&str>, album_artist: Option<&str>) -> String {
    let artist = artist.unwrap_or_default();
    let album_artist = album_artist.unwrap_or_default();

    match (artist, album_artist) {
        (artist, "") => artist.to_owned(),
        ("", album_artist) => album_artist.to_owned(),
        (artist, album_artist) if artist.contains(album_artist) => artist.to_owned(),
        (artist, album_artist) => format!("{artist} {album_artist}"),
    }
}

fn title(record: &TrackRecord) -> String {
    record.tags.title.clone().unwrap_or_else(|| {
        record
            .path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
}

pub fn path_text(path: &Path) -> Cow<'_, str> {
    naming::composed_text(path_text::encoded(path))
}

pub fn path_of(text: &str) -> PathBuf {
    path_text::decoded(text)
}

pub fn year(date: &str) -> Option<i64> {
    let digits: String = date.chars().take_while(char::is_ascii_digit).collect();

    if !DATE_DIGITS.contains(&digits.len()) {
        return None;
    }
    digits[..YEAR_DIGITS].parse().ok()
}

pub fn replay_gain(
    track_gain: Option<f64>,
    track_peak: Option<f64>,
    album_gain: Option<f64>,
    album_peak: Option<f64>,
) -> ReplayGain {
    ReplayGain {
        track_gain: decibels(track_gain),
        track_peak: track_peak.map(|peak| peak as f32),
        album_gain: decibels(album_gain),
        album_peak: album_peak.map(|peak| peak as f32),
    }
}

pub(crate) struct HeldAlike {
    pub(crate) track: TrackId,
    pub(crate) span: Option<FrameSpan>,
    pub(crate) held: HeldRow,
}

macro_rules! a_held_copy {
    ($narrowed:literal) => {
        concat!(
            "SELECT t.id, t.path, t.span_start, t.span_frames, t.vault_path, t.title,
                    t.artist, a.key, t.duration, t.sample_rate,
                    t.hidden, t.alternative_of IS NOT NULL
               FROM tracks t LEFT JOIN artists a ON a.id = t.artist_id
              WHERE ",
            $narrowed,
            " AND t.duration IS NOT NULL AND t.sample_rate > 0
              AND abs(t.duration * 1.0 / t.sample_rate - ?2) <= ?3"
        )
    };
}

const LENGTH_PREFILTER_SLACK_SECS: f64 = 0.001;

pub(crate) const HELD_BY_THEIR_FIRST_WORDS: &str =
    a_held_copy!("t.title_words >= ?1 AND t.title_words < ?1 || '!'");

pub(crate) const HELD_BY_THEIR_ARTIST: &str =
    a_held_copy!("t.artist_id = (SELECT id FROM artists WHERE key = ?1)");

const HELD_FROM_A_DELIVERY: &str = "SELECT t.id, t.path, t.span_start, t.span_frames, t.vault_path
       FROM tracks t
      WHERE t.vault_key IN (SELECT key FROM vault_objects WHERE taken_from = ?1
                            UNION
                            SELECT key FROM object_deliveries WHERE taken_from = ?1)";

struct Candidate {
    shown_last: bool,
    a_lesser_copy: bool,
    alike: HeldAlike,
}

struct NamedAlike<'a> {
    bare: String,
    lead: String,
    length: Duration,
    rating: Rating,
    title: &'a str,
}

impl NamedAlike<'_> {
    fn stood_for_by(&self, title: &str, credit: Option<&str>, key: Option<&str>) -> bool {
        let spelt = spelt_as(bare(title));
        let held_rating = rating_in_the_title(title);
        let cleaned = held_rating == Rating::Clean && self.rating != Rating::Clean;

        spelt == self.bare
            && !cleaned
            && (key.map(spelt_as).as_ref() == Some(&self.lead)
                || credit.map(|credit| spelt_as(led_by(credit))).as_ref() == Some(&self.lead))
    }

    fn lasts_as_long_as(&self, frames: Option<i64>, rate: i64) -> bool {
        frames.is_some_and(|frames| {
            rate > 0
                && Duration::try_from_secs_f64(frames as f64 / rate as f64).is_ok_and(|heard| {
                    heard.abs_diff(self.length) <= A_LISTING_NAMED_ALIKE_MAY_DIFFER_BY
                })
        })
    }

    fn first_words(&self) -> Vec<String> {
        let title = bare(self.title);
        let mut asked = vec![title_words(title), words_of_a_name(title).join(" ")];

        asked.dedup();
        asked
    }
}

fn held_alike_at(row: &rusqlite::Row<'_>) -> rusqlite::Result<HeldAlike> {
    Ok(HeldAlike {
        track: TrackId::new(row.get::<_, i64>(0)?.cast_unsigned())
            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, 0))?,
        span: span(row.get(2)?, row.get(3)?),
        held: HeldRow {
            path: path_of(&row.get::<_, String>(1)?),
            within_the_vault: row.get::<_, Option<String>>(4)?.as_deref().map(path_of),
        },
    })
}

fn candidate_at(
    row: &rusqlite::Row<'_>,
    song: &NamedAlike<'_>,
) -> rusqlite::Result<Option<Candidate>> {
    let title: String = row.get(5)?;
    let credit: Option<String> = row.get(6)?;
    let key: Option<String> = row.get(7)?;

    if !song.stood_for_by(&title, credit.as_deref(), key.as_deref())
        || !song.lasts_as_long_as(row.get(8)?, row.get(9)?)
    {
        return Ok(None);
    }
    Ok(Some(Candidate {
        shown_last: row.get(10)?,
        a_lesser_copy: row.get(11)?,
        alike: held_alike_at(row)?,
    }))
}

pub(crate) fn held_from_a_delivery(
    connection: &Connection,
    taken_from: &str,
) -> Result<Vec<HeldAlike>> {
    let mut statement = connection
        .prepare_cached(HELD_FROM_A_DELIVERY)
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    statement
        .query_map(params![taken_from], held_alike_at)
        .and_then(|rows| rows.collect::<rusqlite::Result<_>>())
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn held_named_alike(
    connection: &Connection,
    title: &str,
    lead: &str,
    length: Duration,
) -> Result<Vec<HeldAlike>> {
    let song = NamedAlike {
        bare: spelt_as(bare(title)),
        lead: spelt_as(lead),
        length,
        rating: rating_in_the_title(title),
        title,
    };

    if song.bare.is_empty() || song.lead.is_empty() {
        return Ok(Vec::new());
    }

    let mut found: AHashMap<TrackId, Candidate> = AHashMap::new();
    let lead_key = folded_letters(lead.trim());
    let first_words = song.first_words();
    let length_secs = song.length.as_secs_f64();
    let slack_secs =
        A_LISTING_NAMED_ALIKE_MAY_DIFFER_BY.as_secs_f64() + LENGTH_PREFILTER_SLACK_SECS;

    let asked = first_words
        .iter()
        .map(|words| (HELD_BY_THEIR_FIRST_WORDS, words))
        .chain([(HELD_BY_THEIR_ARTIST, &lead_key)]);

    for (sql, value) in asked {
        let mut statement = connection
            .prepare_cached(sql)
            .map_err(|source| Error::store(StoreOp::Prepare, source))?;

        let candidates = statement
            .query_map(params![value, length_secs, slack_secs], |row| {
                candidate_at(row, &song)
            })
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        for candidate in candidates.into_iter().flatten() {
            found.insert(candidate.alike.track, candidate);
        }
    }

    let mut held: Vec<Candidate> = found.into_values().collect();

    held.sort_by_key(|held| (held.shown_last, held.a_lesser_copy, held.alike.track));
    Ok(held.into_iter().map(|held| held.alike).collect())
}

#[cfg(test)]
mod tests {
    use resonate_core::{ChannelLayout, SampleRate};
    use rusqlite::Connection;

    use super::*;
    use crate::schema;

    const ALBUM: &str = "Tideline";

    fn dated(date: Option<&str>) -> TrackRecord {
        TrackRecord {
            root_id: 1,
            path: PathBuf::from("/music/Tideline/Lantern.wav"),
            sleeve: Some(PathBuf::from("/music/Tideline")),
            existing: None,
            file_size: 0,
            modified: UNIX_EPOCH,
            sheet_modified: None,
            spec: StreamSpec::new(
                SampleRate::HZ_44100,
                ChannelLayout::Stereo,
                SampleFormat::S16,
            ),
            codec: Codec::Pcm,
            duration: None,
            span: None,
            tags: TagSet {
                album: Some(ALBUM.to_owned()),
                date: date.map(str::to_owned),
                ..TagSet::default()
            },
            embeds_a_picture: false,
            named_by_its_stem: false,
            numbered_by_its_stem: false,
            packets: None,
            walked: None,
        }
    }

    fn laid_out() -> Connection {
        let connection = Connection::open_in_memory().expect("a catalog");

        crate::schema::configure(&connection, crate::schema::Role::Writing).expect("the pragmas");
        crate::schema::lay_out(&connection).expect("the schema applies");
        connection
    }

    #[test]
    fn the_orphan_sweep_reads_only_the_lyric_keys_a_track_let_go() {
        let connection = laid_out();

        for statement in ORPHANS
            .split(';')
            .filter(|statement| statement.contains("lyric"))
        {
            let plan: Vec<String> = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {statement}"))
                .and_then(|mut plan| plan.query_map([], |row| row.get::<_, String>(3))?.collect())
                .expect("a plan");

            for table in ["lyrics_kept", "lyrics_refused", "lyrics_ahead"] {
                assert!(
                    !plan.iter().any(|step| step == &format!("SCAN {table}")),
                    "{statement} reads every row of {table}: {plan:?}"
                );
            }
        }
    }

    #[test]
    fn a_lyric_goes_with_the_track_that_held_its_key_and_stays_where_one_holds_it_again() {
        let mut connection = laid_out();

        connection
            .execute_batch(
                "INSERT INTO tracks (id, path, title, sample_rate, channels, sample_format, codec,
                                     file_size, modified, added, seen)
                 VALUES (1, '/music/kept.flac', 'Kept', 44100, 2, 16, 1, 1, 1, 1, 1),
                        (2, '/music/moved.flac', 'Moved', 44100, 2, 16, 1, 1, 1, 1, 1),
                        (3, '/music/gone.flac', 'Gone', 44100, 2, 16, 1, 1, 1, 1, 1),
                        (4, '/music/back.flac', 'Back', 44100, 2, 16, 1, 1, 1, 1, 1);
                 INSERT INTO lyrics_kept (path, span_start, text, taken)
                 VALUES ('/music/kept.flac', 0, 'la', 1), ('/music/moved.flac', 0, 'la', 1),
                        ('/music/gone.flac', 0, 'la', 1), ('/music/back.flac', 0, 'la', 1),
                        ('/elsewhere/played.flac', 0, 'la', 1);
                 INSERT INTO lyrics_refused (path, span_start, refused, refusals)
                 VALUES ('/music/gone.flac', 0, 1, 1), ('/music/kept.flac', 0, 1, 1);
                 INSERT INTO lyrics_ahead (path, span_start, ahead_ms)
                 VALUES ('/music/moved.flac', 0, 50), ('/music/kept.flac', 0, 50);
                 UPDATE tracks SET path = '/music/elsewhere.flac' WHERE id = 2;
                 DELETE FROM tracks WHERE id IN (3, 4);
                 INSERT INTO tracks (id, path, title, sample_rate, channels, sample_format, codec,
                                     file_size, modified, added, seen)
                 VALUES (5, '/music/back.flac', 'Back', 44100, 2, 16, 1, 1, 1, 1, 1);",
            )
            .expect("a catalog whose tracks moved and went");

        let transaction = connection.transaction().expect("a write");

        sweep_orphans(&transaction).expect("the sweep");
        transaction.commit().expect("the sweep is kept");

        let paths = |table: &str| -> Vec<String> {
            connection
                .prepare(&format!("SELECT path FROM {table} ORDER BY path"))
                .and_then(|mut query| {
                    query
                        .query_map([], |row| row.get(0))
                        .and_then(Iterator::collect)
                })
                .expect("the rows")
        };

        assert_eq!(
            paths("lyrics_kept"),
            vec!["/music/back.flac".to_owned(), "/music/kept.flac".to_owned()]
        );
        assert_eq!(paths("lyrics_refused"), vec!["/music/kept.flac".to_owned()]);
        assert_eq!(paths("lyrics_ahead"), vec!["/music/kept.flac".to_owned()]);
        assert!(paths("lyric_keys_let_go").is_empty());
    }

    #[test]
    fn a_held_copy_is_looked_for_along_the_indexes_of_its_words_and_its_artist() {
        let connection = Connection::open_in_memory().expect("a catalog");

        crate::schema::configure(&connection, crate::schema::Role::Writing).expect("the pragmas");
        crate::schema::lay_out(&connection).expect("the schema applies");

        for (sql, index) in [
            (HELD_BY_THEIR_FIRST_WORDS, "tracks_by_title_words"),
            (HELD_BY_THEIR_ARTIST, "tracks_by_artist "),
        ] {
            let plan: Vec<String> = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .and_then(|mut plan| {
                    plan.query_map(params!["song", 180.0, 2.0], |row| row.get::<_, String>(3))?
                        .collect()
                })
                .expect("a plan");

            assert!(plan.iter().any(|step| step.contains(index)), "{plan:?}");
        }
    }

    #[test]
    fn a_cover_is_owed_inside_the_write_and_read_only_once_it_is_over() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");

        let tx = connection.transaction().expect("a transaction");
        let mut cache = Cache::default();
        let pictured = |path: &str| TrackRecord {
            path: PathBuf::from(path),
            embeds_a_picture: true,
            ..dated(None)
        };

        let id = album(
            &tx,
            &mut cache,
            ALBUM,
            None,
            None,
            &pictured("/nowhere/one.flac"),
            true,
        )
        .expect("the album is stored");

        album(
            &tx,
            &mut cache,
            ALBUM,
            None,
            None,
            &pictured("/nowhere/two.flac"),
            true,
        )
        .expect("the album is stored");
        album(&tx, &mut cache, ALBUM, None, None, &dated(None), true).expect("the album is stored");

        let owed = cache.take_owed_covers();

        assert_eq!(
            owed.0,
            [
                (id, PathBuf::from("/nowhere/one.flac")),
                (id, PathBuf::from("/nowhere/two.flac"))
            ]
        );
        assert!(cache.take_owed_covers().0.is_empty());

        let read = owed.read_through(&Sources::local());

        assert!(read.is_empty(), "a file that is not there gave a cover");

        land_covers(&tx, &mut cache, read).expect("nothing to land lands");

        assert!(!cache.covered.contains(&id));
    }

    #[test]
    fn an_artist_taken_over_hands_its_dismissed_releases_to_the_one_that_keeps() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch("PRAGMA foreign_keys = ON;")
            .expect("foreign keys are kept");

        let tx = connection.transaction().expect("a transaction");

        tx.execute_batch(
            "INSERT INTO artists (id, key, name) VALUES (1, 'silvo mor', 'Silvo Mor');
             INSERT INTO artists (id, key, name) VALUES (2, 'silvo mór', 'Silvo Mór');
             INSERT INTO dismissed_releases (artist_id, mbid)
                  VALUES (1, 'b0a5a0e4-0000-4000-8000-000000000001');",
        )
        .expect("two spellings of one artist");

        take_over_artist(&tx, 1, 2).expect("the artist is taken over");

        let held: Vec<i64> = tx
            .prepare("SELECT artist_id FROM dismissed_releases")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()
            })
            .expect("the dismissals read");

        assert_eq!(held, vec![2]);
    }

    fn year_of(scanned: [Option<&str>; 2]) -> Option<i64> {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");

        let tx = connection.transaction().expect("a transaction");
        let mut cache = Cache::default();

        for date in scanned {
            album(&tx, &mut cache, ALBUM, None, None, &dated(date), false)
                .expect("the album is stored");
        }

        tx.query_row("SELECT year FROM albums", [], |row| row.get(0))
            .expect("one album was grouped")
    }

    #[test]
    fn an_artists_songs_fall_due_again_together_and_another_artists_on_another_day() {
        let spread = i64::try_from(REFRESH_SPREAD.as_nanos()).expect("a spread in range");
        let spreads: Vec<i64> = (1..=64).map(spread_of).collect();

        assert_eq!(spread_of(7), spread_of(7));
        assert!(spreads.iter().all(|one| (0..spread).contains(one)));
        assert!(
            spreads.windows(2).all(|pair| pair[0] != pair[1]),
            "two artists next to each other fall due together: {spreads:?}"
        );

        let first_half = spreads.iter().filter(|one| **one < spread / 2).count();

        assert!(
            (16..=48).contains(&first_half),
            "the artists bunch at one end of the spread: {first_half} of 64"
        );
    }

    #[test]
    fn an_album_takes_the_year_a_track_declares_whichever_of_them_was_scanned_first() {
        assert_eq!(year_of([Some("1971-10-30"), None]), Some(1971));
        assert_eq!(year_of([None, Some("1971-10-30")]), Some(1971));
        assert_eq!(year_of([None, None]), None);
    }

    fn billed_to(names: [&str; 2]) -> (Connection, Vec<(String, String)>) {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");

        {
            let tx = connection.transaction().expect("a transaction");
            let mut cache = Cache::default();

            for name in names {
                artist(&tx, &mut cache, Billing::named(name, None)).expect("the artist is stored");
            }

            tx.commit().expect("the transaction commits");
        }

        let held = artists_in(&connection);
        (connection, held)
    }

    fn artists_in(connection: &Connection) -> Vec<(String, String)> {
        let mut statement = connection
            .prepare("SELECT key, name FROM artists ORDER BY id")
            .expect("the artists read back");
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .and_then(Iterator::collect::<rusqlite::Result<Vec<(String, String)>>>)
            .expect("the artists read back")
    }

    #[test]
    fn a_name_is_folded_to_its_letters_with_the_marks_taken_off_and_the_rest_spelled_out() {
        assert_eq!(folded_letters("Marcin Przybyłowicz"), "marcin przybylowicz");
        assert_eq!(folded_letters("Marcin Przybylowicz"), "marcin przybylowicz");
        assert_eq!(folded_letters("Sölvi"), "solvi");
        assert_eq!(folded_letters("Nöble Crüe"), "noble crue");
        assert_eq!(folded_letters("Silvo Mór"), "silvo mor");
        assert_eq!(folded_letters("Blue Öyster Cult"), "blue oyster cult");
        assert_eq!(folded_letters("Æther"), "aether");
        assert_eq!(folded_letters("Straße"), "strasse");
    }

    #[test]
    fn turkish_dotless_and_dotted_i_both_fold_onto_the_plain_one() {
        assert_eq!(folded_letters("Kıskanç"), "kiskanc");
        assert_eq!(folded_letters("KISKANÇ"), "kiskanc");
        assert_eq!(folded_letters("kiskanc"), "kiskanc");
        assert_eq!(folded_letters("İstanbul"), "istanbul");
        assert_eq!(folded_letters("ISTANBUL"), "istanbul");
        assert_eq!(folded_letters("ıslak"), "islak");
    }

    #[test]
    fn folding_a_name_twice_says_what_folding_it_once_said() {
        for name in ["Marcin Przybyłowicz", "Sölvi", "Straße", "細野晴臣", "ΑΒΓ"] {
            let once = folded_letters(name);

            assert_eq!(
                folded_letters(&once),
                once,
                "{name} folds differently twice"
            );
        }
    }

    #[test]
    fn two_spellings_of_one_name_are_one_artist_billed_under_the_marked_spelling() {
        for order in [
            ["Marcin Przybyłowicz", "Marcin Przybylowicz"],
            ["Marcin Przybylowicz", "Marcin Przybyłowicz"],
        ] {
            let (_, held) = billed_to(order);

            assert_eq!(
                held,
                vec![(
                    "marcin przybylowicz".to_owned(),
                    "Marcin Przybyłowicz".to_owned()
                )],
                "{order:?} was billed to two artists"
            );
        }
    }

    #[test]
    fn a_catalog_keyed_before_the_fold_is_folded_back_into_one_artist_when_it_is_opened() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name) VALUES
                     (1, 'marcin przybylowicz', 'Marcin Przybylowicz'),
                     (2, 'marcin przybyłowicz', 'Marcin Przybyłowicz');
                 INSERT INTO roots (id, path) VALUES (1, '/music');
                 INSERT INTO albums (id, title, artist_id) VALUES (1, 'Blood', 2);
                 INSERT INTO album_keys (key, album_id) VALUES ('a', 1);
                 INSERT INTO artist_genres (artist_id, name, weight) VALUES
                     (1, 'soundtrack', 1), (2, 'soundtrack', 1), (2, 'folk', 1);
                 INSERT INTO artist_releases (artist_id, mbid, title, folded) VALUES
                     (1, 'f5093c06-23e3-404f-aeaa-40f72885ee3a', 'Blood', 'blood'),
                     (2, 'f5093c06-23e3-404f-aeaa-40f72885ee3a', 'Blood', 'blood'),
                     (2, '9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d', 'Hearts of Stone',
                      'hearts of stone');",
            )
            .expect("a catalog keyed the old way");

        let merged = reconcile_artists(&mut connection).expect("the artists reconcile");

        assert_eq!(merged, 1);
        assert_eq!(
            artists_in(&connection),
            vec![(
                "marcin przybylowicz".to_owned(),
                "Marcin Przybyłowicz".to_owned()
            )]
        );
        assert_eq!(
            connection
                .query_row("SELECT artist_id FROM albums WHERE id = 1", [], |row| row
                    .get::<_, i64>(
                    0
                ))
                .expect("the album kept an owner"),
            1
        );
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM artist_genres", [], |row| row
                    .get::<_, i64>(0))
                .expect("the genres read back"),
            2
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT count(*), min(artist_id), max(artist_id) FROM artist_releases",
                    [],
                    |row| Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?
                    ))
                )
                .expect("the releases read back"),
            (2, 1, 1)
        );
        assert_eq!(
            reconcile_artists(&mut connection).expect("a settled catalog reconciles"),
            0
        );
    }

    #[test]
    fn the_artists_are_read_for_folding_only_while_a_step_has_left_the_fold_owed() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name) VALUES
                     (1, 'marcin przybylowicz', 'Marcin Przybylowicz'),
                     (2, 'marcin przybyłowicz', 'Marcin Przybyłowicz');
                 DROP TABLE artists_fold_wanted;",
            )
            .expect("a catalog keyed the old way, its fold not owed");

        let marked = |connection: &Connection| {
            connection
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'artists_fold_wanted')",
                    [],
                    |row| row.get::<_, bool>(0),
                )
                .expect("the schema reads back")
        };

        assert_eq!(reconcile_artists(&mut connection).expect("nothing owed"), 0);
        assert_eq!(artists_in(&connection).len(), 2);

        connection
            .execute_batch("CREATE TABLE artists_fold_wanted (since INTEGER) STRICT;")
            .expect("a step owes the fold");

        assert_eq!(
            reconcile_artists(&mut connection).expect("the artists reconcile"),
            1
        );
        assert_eq!(artists_in(&connection).len(), 1);
        assert!(!marked(&connection), "the owed fold was not marked done");
    }

    #[test]
    fn an_artist_folded_into_another_hands_on_its_favourite_and_its_portrait() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name, mbid, favourite)
                 VALUES
                     (1, 'marcin przybylowicz', 'Marcin Przybylowicz',
                      '8d8e1d53-2a0a-4b53-9f0b-d1d4e7c1b3a8', 900),
                     (2, 'marcin przybyłowicz', 'Marcin Przybyłowicz', NULL, 500),
                     (3, 'adam skorupa', 'Adam Skorupa', NULL, NULL),
                     (4, 'adam skórupa', 'Adam Skórupa', NULL, 700);
                 INSERT INTO artist_portraits (artist_id, format, portrait)
                 VALUES (2, 1, x'89'), (3, 0, x'01'), (4, 1, x'02');",
            )
            .expect("a catalog keyed the old way");

        assert_eq!(
            reconcile_artists(&mut connection).expect("the artists reconcile"),
            2
        );

        let held = |id: i64| {
            connection
                .query_row(
                    "SELECT r.favourite, p.portrait, p.format
                       FROM artists r LEFT JOIN artist_portraits p ON p.artist_id = r.id
                      WHERE r.id = ?1",
                    params![id],
                    |row| {
                        Ok((
                            row.get::<_, Option<i64>>(0)?,
                            row.get::<_, Option<Vec<u8>>>(1)?,
                            row.get::<_, Option<i64>>(2)?,
                        ))
                    },
                )
                .expect("the artist that was kept")
        };

        assert_eq!(held(1), (Some(500), Some(vec![0x89]), Some(1)));
        assert_eq!(held(3), (Some(700), Some(vec![0x01]), Some(0)));
    }

    #[test]
    fn the_tracks_of_a_folded_artist_are_found_by_every_genre_it_now_holds() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name, mbid) VALUES
                     (1, 'marcin przybylowicz', 'Marcin Przybylowicz',
                      '8d8e1d53-2a0a-4b53-9f0b-d1d4e7c1b3a8'),
                     (2, 'marcin przybyłowicz', 'Marcin Przybyłowicz', NULL);
                 INSERT INTO artist_genres (artist_id, name, weight) VALUES
                     (1, 'soundtrack', 1), (2, 'folk', 1);
                 INSERT INTO roots (id, path) VALUES (1, '/music');
                 INSERT INTO tracks (id, root_id, path, title, artist, artist_id, sample_rate,
                                     channels, sample_format, codec, file_size, modified,
                                     added, seen)
                 VALUES
                     (10, 1, '/music/a.flac', 'Blood', 'Marcin Przybylowicz', 1,
                      44100, 2, 0, 0, 1, 0, 0, 0),
                     (20, 1, '/music/b.flac', 'Wine', 'Marcin Przybyłowicz', 2,
                      44100, 2, 0, 0, 1, 0, 0, 0);",
            )
            .expect("a catalog keyed the old way");

        let tx = connection.transaction().expect("a transaction");

        reindex_the_tracks_of(&tx, 1).expect("the first artist's tracks index");
        reindex_the_tracks_of(&tx, 2).expect("the second artist's tracks index");
        tx.commit().expect("the index commits");

        reconcile_artists(&mut connection).expect("the artists reconcile");

        let found = |genre: &str| {
            connection
                .prepare("SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?1 ORDER BY rowid")
                .and_then(|mut statement| {
                    statement
                        .query_map(params![format!("genre:{genre}")], |row| {
                            row.get::<_, i64>(0)
                        })
                        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
                })
                .expect("the index answers")
        };

        assert_eq!(found("folk"), [10, 20]);
        assert_eq!(found("soundtrack"), [10, 20]);
    }

    #[test]
    fn a_date_written_with_no_separators_names_the_year_it_starts_with() {
        assert_eq!(year("1975"), Some(1975));
        assert_eq!(year("1975-06-01"), Some(1975));
        assert_eq!(year("197506"), Some(1975));
        assert_eq!(year("19750601"), Some(1975));
        assert_eq!(year("197"), None);
        assert_eq!(year("19750"), None);
        assert_eq!(year("banana"), None);
    }
}
