use std::{collections::VecDeque, result, sync::Arc};

use resonate_core::MediaLocation;
use resonate_providers::{Album, Artist, ArtistNames, Named, SongCatalog};
use thiserror::Error;

use crate::{
    AlbumMatch, ArtistMatch, Error, ExploreOffer, RecordingMatch, Reference, ServiceKind,
    SongsAsked,
    elsewhere::{
        albums_named_by, answered_by_names, artists_named_by, name_words_asked, weighed_for,
    },
    explore::offered_by,
};

const MUSICBRAINZ: &str = "musicbrainz";

pub const ALBUMS_OFFERED_AT_MOST: usize = 12;

pub const ARTISTS_OFFERED_AT_MOST: usize = 12;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum SearchSource {
    MusicBrainz,
    Service(ServiceKind),
}

impl SearchSource {
    pub fn all() -> impl Iterator<Item = Self> {
        [Self::MusicBrainz]
            .into_iter()
            .chain(ServiceKind::ALL.into_iter().map(Self::Service))
    }

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::MusicBrainz => MUSICBRAINZ,
            Self::Service(service) => service.scheme(),
        }
    }

    #[must_use]
    pub fn by_key(key: &str) -> Option<Self> {
        Self::all().find(|source| source.key() == key)
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::MusicBrainz => "MusicBrainz",
            Self::Service(service) => service.title(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchOrder(Vec<SearchSource>);

impl Default for SearchOrder {
    fn default() -> Self {
        Self(vec![SearchSource::MusicBrainz])
    }
}

impl SearchOrder {
    #[must_use]
    pub fn of(sources: impl IntoIterator<Item = SearchSource>) -> Self {
        let mut ranked = Vec::new();

        for source in sources {
            if !ranked.contains(&source) {
                ranked.push(source);
            }
        }
        Self(ranked)
    }

    #[must_use]
    pub fn led_by(main: ServiceKind, linked: &[ServiceKind]) -> Self {
        let services = [main].into_iter().chain(linked.iter().copied());

        Self::of(
            services
                .map(SearchSource::Service)
                .chain([SearchSource::MusicBrainz]),
        )
    }

    #[must_use]
    pub fn sources(&self) -> &[SearchSource] {
        &self.0
    }

    #[must_use]
    pub fn place_of(&self, source: SearchSource) -> Option<usize> {
        self.0.iter().position(|held| *held == source)
    }

    pub fn left_out(&self) -> impl Iterator<Item = SearchSource> {
        SearchSource::all().filter(|source| self.place_of(*source).is_none())
    }

    #[must_use]
    pub fn moved(&self, source: SearchSource, onto: usize) -> Self {
        let mut order = self.without(source);

        order.0.insert(onto.min(order.0.len()), source);
        order
    }

    #[must_use]
    pub fn without(&self, source: SearchSource) -> Self {
        Self(
            self.0
                .iter()
                .copied()
                .filter(|held| *held != source)
                .collect(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedAlbum {
    pub location: MediaLocation,
    pub album: Album,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedArtist {
    pub location: MediaLocation,
    pub artist: Artist,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    pub songs: Arc<[ExploreOffer]>,
    pub albums: Arc<[OfferedAlbum]>,
    pub artists: Arc<[OfferedArtist]>,
}

impl Offers {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.albums.is_empty() && self.artists.is_empty()
    }

    #[must_use]
    pub fn songs_alone(self) -> Self {
        Self {
            songs: self.songs,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn still_answering(&self, text: &str) -> Self {
        let words = name_words_asked(text);

        if words.is_empty() {
            return Self::default();
        }

        let songs = self.songs.iter().filter(|offer| {
            let song = &offer.song;
            let artists = song.artists.iter().flat_map(ArtistNames::names);

            let names = [Some(&song.title), song.album.as_ref()]
                .into_iter()
                .flatten()
                .chain(artists);

            answered_by_names(names.map(String::as_str), &words)
        });
        let albums = self.albums.iter().filter(|offered| {
            let album = &offered.album;
            let names = [Some(album.name.as_str()), album.artist.as_deref()];

            answered_by_names(names.into_iter().flatten(), &words)
        });
        let artists = self
            .artists
            .iter()
            .filter(|offered| answered_by_names([offered.artist.name.as_str()], &words));

        Self {
            songs: songs.cloned().collect(),
            albums: albums.cloned().collect(),
            artists: artists.cloned().collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchAnswer {
    pub songs: Arc<[RecordingMatch]>,
    pub albums: Arc<[AlbumMatch]>,
    pub artists: Arc<[ArtistMatch]>,
    pub offers: Offers,
}

impl SearchAnswer {
    fn answers(&self, asked: &SongsAsked) -> bool {
        !self.songs.is_empty()
            || !self.offers.is_empty()
            || !albums_named_by(&self.albums, &asked.words).is_empty()
            || !artists_named_by(&self.artists, &self.songs, &asked.words).is_empty()
    }
}

#[derive(Debug, Error)]
pub enum SearchFailed {
    #[error(transparent)]
    Reference(#[from] Error),
    #[error(transparent)]
    Service(#[from] resonate_providers::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPart {
    Songs,
    Albums,
    Artists,
    Everything,
}

pub trait Searcher: Send + Sync {
    fn source(&self) -> SearchSource;

    fn parts(&self) -> &'static [SearchPart];

    fn ask(
        &self,
        part: SearchPart,
        asked: &SongsAsked,
        so_far: SearchAnswer,
    ) -> result::Result<SearchAnswer, SearchFailed>;
}

struct ByReference(Arc<dyn Reference>);

impl Searcher for ByReference {
    fn source(&self) -> SearchSource {
        SearchSource::MusicBrainz
    }

    fn parts(&self) -> &'static [SearchPart] {
        &[SearchPart::Songs, SearchPart::Albums, SearchPart::Artists]
    }

    fn ask(
        &self,
        part: SearchPart,
        asked: &SongsAsked,
        so_far: SearchAnswer,
    ) -> result::Result<SearchAnswer, SearchFailed> {
        Ok(match part {
            SearchPart::Songs | SearchPart::Everything => SearchAnswer {
                songs: weighed_for(asked, self.0.find_songs(asked)?).into(),
                ..so_far
            },
            SearchPart::Albums => SearchAnswer {
                albums: self.0.find_albums(&asked.words)?.into(),
                ..so_far
            },
            SearchPart::Artists => SearchAnswer {
                artists: self.0.find_artist(&asked.words)?.into(),
                ..so_far
            },
        })
    }
}

struct ByService {
    kind: ServiceKind,
    catalog: SongCatalog,
}

impl Searcher for ByService {
    fn source(&self) -> SearchSource {
        SearchSource::Service(self.kind)
    }

    fn parts(&self) -> &'static [SearchPart] {
        &[SearchPart::Everything]
    }

    fn ask(
        &self,
        _part: SearchPart,
        asked: &SongsAsked,
        so_far: SearchAnswer,
    ) -> result::Result<SearchAnswer, SearchFailed> {
        let service = self.catalog.service();
        let found = service.search(&asked.words)?;

        let offers = Offers {
            songs: found
                .songs
                .into_iter()
                .map(|song| offered_by(&self.catalog, song))
                .collect(),
            albums: found
                .albums
                .into_iter()
                .take(ALBUMS_OFFERED_AT_MOST)
                .map(|album| OfferedAlbum {
                    location: service.location_of(&Named::Album(album.id.clone())),
                    album,
                })
                .collect(),
            artists: found
                .artists
                .into_iter()
                .take(ARTISTS_OFFERED_AT_MOST)
                .map(|artist| OfferedArtist {
                    location: service.location_of(&Named::Artist(artist.id.clone())),
                    artist,
                })
                .collect(),
        };
        Ok(SearchAnswer { offers, ..so_far })
    }
}

#[derive(Clone, Default)]
pub struct Searchers(Vec<Arc<dyn Searcher>>);

impl Searchers {
    #[must_use]
    pub fn ranked(
        order: &SearchOrder,
        reference: Option<&Arc<dyn Reference>>,
        catalogs: &[SongCatalog],
    ) -> Self {
        let searcher = |source: &SearchSource| -> Option<Arc<dyn Searcher>> {
            match source {
                SearchSource::MusicBrainz => {
                    Some(Arc::new(ByReference(Arc::clone(reference?))) as Arc<dyn Searcher>)
                }

                SearchSource::Service(kind) => {
                    let catalog = catalogs
                        .iter()
                        .find(|catalog| catalog.service().scheme().as_str() == kind.scheme())?;
                    Some(Arc::new(ByService {
                        kind: *kind,
                        catalog: catalog.clone(),
                    }))
                }
            }
        };

        Self(order.sources().iter().filter_map(searcher).collect())
    }

    #[must_use]
    pub fn of(searchers: Vec<Arc<dyn Searcher>>) -> Self {
        Self(searchers)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn sources(&self) -> impl Iterator<Item = SearchSource> {
        self.0.iter().map(|searcher| searcher.source())
    }

    #[must_use]
    pub fn begin(self, asked: SongsAsked) -> Option<SearchWalk> {
        (!self.is_empty()).then(|| SearchWalk {
            asked,
            turns: self.0.into(),
            part: 0,
            answer: SearchAnswer::default(),
            unreached: Vec::new(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchStanding {
    InPart,
    Whole,
    Refused,
}

pub struct SearchStep {
    pub by: SearchSource,
    pub answer: SearchAnswer,
    pub standing: SearchStanding,
    pub unreached: Vec<SearchSource>,
    pub failed: Option<SearchFailed>,
    pub onward: Option<SearchWalk>,
}

pub struct SearchWalk {
    asked: SongsAsked,
    turns: VecDeque<Arc<dyn Searcher>>,
    part: usize,
    answer: SearchAnswer,
    unreached: Vec<SearchSource>,
}

impl SearchWalk {
    #[must_use]
    pub fn asking(&self) -> Option<SearchSource> {
        self.turns.front().map(|searcher| searcher.source())
    }

    pub fn step(mut self) -> Option<SearchStep> {
        let searcher = Arc::clone(self.turns.front()?);
        let parts = searcher.parts();
        let part = *parts.get(self.part)?;
        let by = searcher.source();

        let failed = match searcher.ask(part, &self.asked, self.answer.clone()) {
            Ok(answer) => {
                self.answer = answer;
                self.part += 1;
                None
            }

            Err(error) => {
                self.unreached.push(by);
                Some(error)
            }
        };

        if failed.is_none() && self.part < parts.len() {
            return Some(SearchStep {
                by,
                answer: self.answer.clone(),
                standing: SearchStanding::InPart,
                unreached: self.unreached.clone(),
                failed,
                onward: Some(self),
            });
        }

        let answered = self.answer.answers(&self.asked);

        if !answered && self.turns.len() > 1 {
            self.turns.pop_front();
            self.part = 0;
            self.answer = SearchAnswer::default();

            return Some(SearchStep {
                by,
                answer: SearchAnswer::default(),
                standing: SearchStanding::InPart,
                unreached: self.unreached.clone(),
                failed,
                onward: Some(self),
            });
        }

        let refused = failed.is_some() || (!answered && !self.unreached.is_empty());

        Some(SearchStep {
            by,
            answer: self.answer,
            standing: if refused {
                SearchStanding::Refused
            } else {
                SearchStanding::Whole
            },
            unreached: self.unreached,
            failed,
            onward: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use parking_lot::Mutex;
    use resonate_core::SourceId;
    use resonate_providers::{Id, ProviderOp, Song};

    use super::*;
    use crate::songs_asked;

    enum Says {
        Songs(usize),
        Nothing,
        Away,
    }

    struct Told {
        source: SearchSource,
        parts: &'static [SearchPart],
        says: Vec<Says>,
        asked: Arc<Mutex<Vec<(SearchSource, SearchPart)>>>,
    }

    fn a_provider() -> SourceId {
        SourceId::new("tidal").expect("a source")
    }

    fn an_offer(number: usize) -> ExploreOffer {
        let id = Id::new(&number.to_string()).expect("an id");
        let song = Song {
            title: format!("Song {number}"),
            artists: ArtistNames::one("Artist"),
            ..Song::only(id.clone())
        };

        ExploreOffer {
            catalog: "tidal".to_owned(),
            service: "TIDAL".to_owned(),
            location: Named::Song(id).location(&a_provider()),
            keeps: true,
            song,
        }
    }

    impl Searcher for Told {
        fn source(&self) -> SearchSource {
            self.source
        }

        fn parts(&self) -> &'static [SearchPart] {
            self.parts
        }

        fn ask(
            &self,
            part: SearchPart,
            _: &SongsAsked,
            so_far: SearchAnswer,
        ) -> result::Result<SearchAnswer, SearchFailed> {
            self.asked.lock().push((self.source, part));

            let at = self
                .parts
                .iter()
                .position(|held| *held == part)
                .expect("a part it offers");

            match self.says[at] {
                Says::Songs(count) => Ok(SearchAnswer {
                    offers: Offers {
                        songs: (0..count).map(an_offer).collect(),
                        ..so_far.offers.clone()
                    },
                    ..so_far
                }),
                Says::Nothing => Ok(so_far),
                Says::Away => Err(SearchFailed::Service(resonate_providers::Error::Busy {
                    provider: a_provider(),
                    op: ProviderOp::Search,
                })),
            }
        }
    }

    const TIDAL: SearchSource = SearchSource::Service(ServiceKind::Tidal);
    const APPLE: SearchSource = SearchSource::Service(ServiceKind::AppleMusic);
    const WHOLE: &[SearchPart] = &[SearchPart::Everything];
    const APART: &[SearchPart] = &[SearchPart::Songs, SearchPart::Albums];

    type Asked = Arc<Mutex<Vec<(SearchSource, SearchPart)>>>;

    fn walked(
        told: Vec<(SearchSource, &'static [SearchPart], Vec<Says>)>,
    ) -> (Vec<SearchStep>, Asked) {
        let asked = Asked::default();
        let searchers = told
            .into_iter()
            .map(|(source, parts, says)| {
                Arc::new(Told {
                    source,
                    parts,
                    says,
                    asked: Arc::clone(&asked),
                }) as Arc<dyn Searcher>
            })
            .collect();
        let mut walk =
            Searchers::of(searchers).begin(songs_asked("slow water").expect("words worth asking"));
        let mut steps = Vec::new();

        while let Some(mut step) = walk.and_then(SearchWalk::step) {
            walk = step.onward.take();
            steps.push(step);
        }
        (steps, asked)
    }

    fn last(steps: &[SearchStep]) -> &SearchStep {
        steps.last().expect("a step")
    }

    #[test]
    fn the_first_source_to_find_something_answers_and_none_after_it_is_asked() {
        let (steps, asked) = walked(vec![
            (APPLE, WHOLE, vec![Says::Songs(2)]),
            (TIDAL, WHOLE, vec![Says::Songs(3)]),
        ]);

        assert_eq!(last(&steps).by, APPLE);
        assert_eq!(last(&steps).standing, SearchStanding::Whole);
        assert_eq!(last(&steps).answer.offers.songs.len(), 2);
        assert_eq!(*asked.lock(), [(APPLE, SearchPart::Everything)]);
    }

    #[test]
    fn a_source_that_finds_nothing_gives_way_to_the_next() {
        let (steps, _) = walked(vec![
            (APPLE, WHOLE, vec![Says::Nothing]),
            (TIDAL, WHOLE, vec![Says::Songs(1)]),
        ]);

        assert_eq!(steps[0].standing, SearchStanding::InPart);
        assert_eq!(last(&steps).by, TIDAL);
        assert_eq!(last(&steps).standing, SearchStanding::Whole);
        assert!(last(&steps).unreached.is_empty());
    }

    #[test]
    fn a_source_that_is_away_gives_way_to_the_next_and_is_named() {
        let (steps, _) = walked(vec![
            (APPLE, WHOLE, vec![Says::Away]),
            (TIDAL, WHOLE, vec![Says::Songs(1)]),
        ]);

        assert!(steps[0].failed.is_some());
        assert_eq!(last(&steps).by, TIDAL);
        assert_eq!(last(&steps).standing, SearchStanding::Whole);
        assert_eq!(last(&steps).unreached, [APPLE]);
    }

    #[test]
    fn a_search_nobody_answered_is_refused_only_where_a_source_was_away() {
        let (away, _) = walked(vec![
            (APPLE, WHOLE, vec![Says::Away]),
            (TIDAL, WHOLE, vec![Says::Nothing]),
        ]);
        let (empty, _) = walked(vec![
            (APPLE, WHOLE, vec![Says::Nothing]),
            (TIDAL, WHOLE, vec![Says::Nothing]),
        ]);

        assert_eq!(last(&away).standing, SearchStanding::Refused);
        assert_eq!(last(&empty).standing, SearchStanding::Whole);
    }

    #[test]
    fn a_source_refusing_a_later_part_keeps_what_it_found_and_hands_nothing_on() {
        let (steps, asked) = walked(vec![
            (APPLE, APART, vec![Says::Songs(1), Says::Away]),
            (TIDAL, WHOLE, vec![Says::Songs(3)]),
        ]);

        assert_eq!(last(&steps).by, APPLE);
        assert_eq!(last(&steps).standing, SearchStanding::Refused);
        assert_eq!(last(&steps).answer.offers.songs.len(), 1);
        assert_eq!(asked.lock().len(), 2);
    }

    #[test]
    fn a_source_moved_into_the_order_is_asked_and_one_taken_out_is_not() {
        let order = SearchOrder::default();

        let led = order.moved(APPLE, 0);
        let without = led.without(SearchSource::MusicBrainz);

        assert_eq!(order.sources(), [SearchSource::MusicBrainz]);
        assert_eq!(led.sources(), [APPLE, SearchSource::MusicBrainz]);
        assert_eq!(led.moved(APPLE, 9).sources().last(), Some(&APPLE));
        assert_eq!(without.sources(), [APPLE]);
        assert!(
            without
                .left_out()
                .any(|source| source == SearchSource::MusicBrainz)
        );
    }

    #[test]
    fn a_main_service_leads_the_others_linked_and_musicbrainz_comes_last() {
        let order = SearchOrder::led_by(
            ServiceKind::YoutubeMusic,
            &[ServiceKind::AppleMusic, ServiceKind::YoutubeMusic],
        );

        assert_eq!(
            order.sources(),
            [
                SearchSource::Service(ServiceKind::YoutubeMusic),
                APPLE,
                SearchSource::MusicBrainz,
            ]
        );
    }

    #[test]
    fn offers_narrow_to_the_ones_the_words_typed_on_still_name() {
        let offers = Offers {
            songs: (0..3).map(an_offer).collect(),
            ..Offers::default()
        };

        let narrowed = offers.still_answering("art song 2");

        assert_eq!(narrowed.songs.len(), 1);
        assert_eq!(narrowed.songs[0].song.title, "Song 2");
        assert!(offers.still_answering("elsewhere").is_empty());
        assert!(offers.still_answering("  ").is_empty());
    }

    #[test]
    fn every_source_is_read_back_from_its_key() {
        for source in SearchSource::all() {
            assert_eq!(SearchSource::by_key(source.key()), Some(source));
        }

        assert_eq!(SearchSource::by_key("napster"), None);
    }
}
