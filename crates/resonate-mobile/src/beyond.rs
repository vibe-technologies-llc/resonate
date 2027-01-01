use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use parking_lot::Mutex;
use resonate_core::title_words;
use resonate_library::{
    ExploreTrack, LookupOp, Offers, Reference, SearchFailed, SearchOrder, SearchSource,
    SearchStanding as Stands, SearchStep, SearchWalk, Searchers, ServiceKind, SongsAsked,
    songs_asked,
};

use crate::{
    Error, MobilePlayer, Result,
    downloads::{DownloadAccount, is_on_a_phone},
    explore::{ExploreSong, held_for_keys},
    features::{Listing, SearchSong, is_a_song_link, searched_songs},
    online_tools::{SearchAlbum, SearchArtist},
    served::{ServedAlbum, ServedArtist},
};

const WALKS_HELD_AT_MOST: usize = 4;
const FOUND_AT_MOST: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SearchAnswers {
    Ready,
    WithoutAnAccount,
    TurnedOff,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SearchPlace {
    pub source: String,
    pub title: String,
    pub rank: Option<u32>,
    pub answers: SearchAnswers,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SearchFrom {
    pub source: String,
    pub title: String,
}

impl From<SearchSource> for SearchFrom {
    fn from(source: SearchSource) -> Self {
        Self {
            source: source.key().to_owned(),
            title: source.title().to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SearchBegun {
    pub walk: u64,
    pub asking: SearchFrom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SearchStanding {
    InPart,
    Whole,
    Refused,
}

impl From<Stands> for SearchStanding {
    fn from(standing: Stands) -> Self {
        match standing {
            Stands::InPart => Self::InPart,
            Stands::Whole => Self::Whole,
            Stands::Refused => Self::Refused,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SearchFound {
    pub answered_by: SearchFrom,
    pub standing: SearchStanding,
    pub songs: Vec<SearchSong>,
    pub albums: Vec<SearchAlbum>,
    pub artists: Vec<SearchArtist>,
    pub offered_songs: Vec<ExploreSong>,
    pub offered_albums: Vec<ServedAlbum>,
    pub offered_artists: Vec<ServedArtist>,
    pub unreached: Vec<SearchFrom>,
    pub refusal: Option<String>,
    pub asking: Option<SearchFrom>,
}

enum Walking {
    Linked(String),
    Ranked(Box<SearchWalk>, Box<SongsAsked>),
}

impl Walking {
    fn asking(&self) -> Option<SearchSource> {
        match self {
            Self::Linked(_) => Some(SearchSource::MusicBrainz),
            Self::Ranked(walk, _) => walk.asking(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Beyond {
    order: Mutex<SearchOrder>,
    next: AtomicU64,
    walks: Mutex<BTreeMap<u64, Option<Walking>>>,
}

impl Beyond {
    fn begun(&self, walking: Walking) -> Option<SearchBegun> {
        let asking = walking.asking()?.into();
        let walk = self.next.fetch_add(1, Ordering::Relaxed);
        let mut walks = self.walks.lock();

        walks.insert(walk, Some(walking));

        while walks.len() > WALKS_HELD_AT_MOST {
            walks.pop_first();
        }
        Some(SearchBegun { walk, asking })
    }

    fn taken(&self, walk: u64) -> Option<Walking> {
        self.walks.lock().get_mut(&walk)?.take()
    }

    fn went_on(&self, walk: u64, onward: Option<Walking>) -> bool {
        let mut walks = self.walks.lock();

        if !walks.contains_key(&walk) {
            return false;
        }

        match onward {
            Some(onward) => walks.insert(walk, Some(onward)),
            None => walks.remove(&walk),
        };
        true
    }
}

fn is_searched_on_a_phone(source: SearchSource) -> bool {
    match source {
        SearchSource::MusicBrainz => true,
        SearchSource::Service(kind) => is_on_a_phone(kind),
    }
}

fn source_named(key: &str) -> Option<SearchSource> {
    SearchSource::by_key(key).filter(|source| is_searched_on_a_phone(*source))
}

fn order_of(keys: &[String]) -> SearchOrder {
    SearchOrder::of(keys.iter().filter_map(|key| source_named(key)))
}

fn keys_of(order: &SearchOrder) -> Vec<String> {
    order
        .sources()
        .iter()
        .map(|source| source.key().to_owned())
        .collect()
}

fn service_named(scheme: &str) -> Option<ServiceKind> {
    ServiceKind::by_scheme(scheme).filter(|kind| is_on_a_phone(*kind))
}

#[uniffi::export]
#[must_use]
pub fn default_search_order() -> Vec<String> {
    keys_of(&SearchOrder::default())
}

#[uniffi::export]
#[must_use]
pub fn search_order_moved(order: Vec<String>, source: String, onto: u32) -> Vec<String> {
    let order = order_of(&order);
    keys_of(&match source_named(&source) {
        Some(source) => order.moved(source, onto as usize),
        None => order,
    })
}

#[uniffi::export]
#[must_use]
pub fn search_order_with(order: Vec<String>, source: String) -> Vec<String> {
    let order = order_of(&order);
    let added = source_named(&source).filter(|source| order.place_of(*source).is_none());
    keys_of(&match added {
        Some(source) => order.moved(source, order.sources().len()),
        None => order,
    })
}

#[uniffi::export]
#[must_use]
pub fn search_order_without(order: Vec<String>, source: String) -> Vec<String> {
    let order = order_of(&order);
    keys_of(&match source_named(&source) {
        Some(source) => order.without(source),
        None => order,
    })
}

#[uniffi::export]
#[must_use]
pub fn search_order_led_by(main: String, linked: Vec<String>) -> Vec<String> {
    let linked: Vec<ServiceKind> = linked
        .iter()
        .filter_map(|scheme| service_named(scheme))
        .collect();
    let order = match (service_named(&main), linked.split_first()) {
        (Some(main), _) => SearchOrder::led_by(main, &linked),
        (None, Some((first, rest))) => SearchOrder::led_by(*first, rest),
        (None, None) => SearchOrder::default(),
    };
    keys_of(&order)
}

#[uniffi::export]
impl MobilePlayer {
    pub fn configure_search_order(&self, order: Vec<String>) {
        *self.services.beyond.order.lock() = order_of(&order);
    }

    pub fn search_places(&self, accounts: Vec<DownloadAccount>) -> Vec<SearchPlace> {
        let order = self.services.beyond.order.lock().clone();
        let services = self.service_backends(accounts);
        let answers = |source: SearchSource| {
            let SearchSource::Service(kind) = source else {
                return SearchAnswers::Ready;
            };
            match services
                .iter()
                .find(|service| service.scheme == kind.scheme() && service.set_up)
            {
                None => SearchAnswers::WithoutAnAccount,

                Some(service) if !service.stream && !service.download => SearchAnswers::TurnedOff,
                Some(_) => SearchAnswers::Ready,
            }
        };
        order
            .sources()
            .iter()
            .copied()
            .chain(
                order
                    .left_out()
                    .filter(|source| is_searched_on_a_phone(*source)),
            )
            .map(|source| SearchPlace {
                source: source.key().to_owned(),
                title: source.title().to_owned(),
                rank: order
                    .place_of(source)
                    .and_then(|place| u32::try_from(place).ok()),
                answers: answers(source),
            })
            .collect()
    }

    pub fn begin_search_beyond(&self, text: String) -> Result<Option<SearchBegun>> {
        self.require_online()?;

        let order = self.services.beyond.order.lock().clone();

        if order.sources().is_empty() {
            return Ok(None);
        }

        if is_a_song_link(&text) {
            return Ok(self.services.beyond.begun(Walking::Linked(text)));
        }

        let Some(asked) = songs_asked(&text) else {
            return Ok(None);
        };
        let reference: Arc<dyn Reference> = Arc::new(self.lookups());

        let walking = Searchers::ranked(&order, Some(&reference), &self.served.catalogs())
            .begin(asked.clone());
        Ok(walking.and_then(|walk| {
            self.services
                .beyond
                .begun(Walking::Ranked(Box::new(walk), Box::new(asked)))
        }))
    }

    pub fn step_search_beyond(&self, walk: u64) -> Result<Option<SearchFound>> {
        self.require_online()?;

        let Some(walking) = self.services.beyond.taken(walk) else {
            return Ok(None);
        };

        let stepped = match walking {
            Walking::Linked(text) => self.linked(text).map(|found| Some((found, None))),
            Walking::Ranked(held, asked) => held
                .step()
                .map(|step| self.found_by(step, &asked))
                .transpose()
                .map(|stepped| {
                    stepped.map(|(found, onward)| {
                        let onward = onward.map(|walk| Walking::Ranked(Box::new(walk), asked));
                        (found, onward)
                    })
                }),
        };
        let (found, onward) = match stepped {
            Ok(Some(stepped)) => stepped,

            Ok(None) => {
                self.services.beyond.went_on(walk, None);
                return Ok(None);
            }

            Err(error) => {
                self.services.beyond.went_on(walk, None);
                return Err(error);
            }
        };
        Ok(self.services.beyond.went_on(walk, onward).then_some(found))
    }

    pub fn end_search_beyond(&self, walk: u64) {
        self.services.beyond.walks.lock().remove(&walk);
    }
}

impl MobilePlayer {
    fn linked(&self, text: String) -> Result<SearchFound> {
        Ok(SearchFound {
            answered_by: SearchSource::MusicBrainz.into(),
            standing: SearchStanding::Whole,
            songs: self.search_online(text)?,
            albums: Vec::new(),
            artists: Vec::new(),
            offered_songs: Vec::new(),
            offered_albums: Vec::new(),
            offered_artists: Vec::new(),
            unreached: Vec::new(),
            refusal: None,
            asking: None,
        })
    }

    fn found_by(
        &self,
        step: SearchStep,
        asked: &SongsAsked,
    ) -> Result<(SearchFound, Option<SearchWalk>)> {
        let SearchStep {
            by,
            answer,
            standing,
            unreached,
            failed,
            onward,
        } = step;
        let songs = searched_songs(asked, answer.songs.to_vec());
        let (offered_songs, offered_albums, offered_artists) = self.rows_offered(answer.offers)?;

        let found = SearchFound {
            answered_by: by.into(),
            standing: standing.into(),
            songs: self.offered(songs, Listing::Searched)?,
            albums: answer
                .albums
                .iter()
                .take(FOUND_AT_MOST)
                .cloned()
                .map(SearchAlbum::from)
                .collect(),
            artists: answer
                .artists
                .iter()
                .take(FOUND_AT_MOST)
                .cloned()
                .map(SearchArtist::from)
                .collect(),
            offered_songs,
            offered_albums,
            offered_artists,
            unreached: unreached.into_iter().map(SearchFrom::from).collect(),
            refusal: failed.map(|failed| self.refusal(by, failed)),
            asking: onward
                .as_ref()
                .and_then(SearchWalk::asking)
                .map(SearchFrom::from),
        };
        Ok((found, onward))
    }

    fn refusal(&self, by: SearchSource, failed: SearchFailed) -> String {
        match (failed, by) {
            (SearchFailed::Reference(source), _) => {
                Error::reference(LookupOp::FindRecording, source).to_string()
            }

            (SearchFailed::Service(source), by) => {
                self.served.refusal_of(by.key(), &source).to_string()
            }
        }
    }

    fn rows_offered(
        &self,
        offers: Offers,
    ) -> Result<(Vec<ExploreSong>, Vec<ServedAlbum>, Vec<ServedArtist>)> {
        if offers.is_empty() {
            return Ok((Vec::new(), Vec::new(), Vec::new()));
        }

        let (mut songs, albums, artists) = self.served.offered(&offers);
        let keys: BTreeSet<String> = songs
            .iter()
            .map(|song| title_words(&song.download.artist))
            .collect();
        let index = self.services.searching.index(&self.catalog)?;

        let held = held_for_keys(&index, &keys);

        for song in &mut songs {
            let wanted = ExploreTrack::named(
                &song.download.title,
                &song.download.artist,
                song.download.duration_ms.map(Duration::from_millis),
            );

            song.download.held = held.iter().any(|held| wanted.is_the_song(held));
        }

        self.served.remember_explore_songs(&songs);
        Ok((songs, albums, artists))
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::Mbid;
    use resonate_library::{AlbumMatch, ArtistMatch, Credit, Recording};
    use resonate_musicbrainz::{Answer, Asked};

    use super::*;
    use crate::{
        downloads::{MusicProvider, ServiceRoles},
        features::ConnectionMeter,
        harness::Harness,
        lantern::Lantern,
    };

    const TYPED: &str = "lit window";
    const RECORDING: &str = "b1a9c0e9-d987-4042-ae91-78d6a3267d69";
    const ALBUM: &str = "1b022e01-4da6-387b-8658-8678046e4cef";
    const ARTIST: &str = "a74b1b7f-71a5-4011-9441-d0b5e4122711";

    fn keys(named: &[&str]) -> Vec<String> {
        named.iter().map(|key| (*key).to_owned()).collect()
    }

    fn searching(order: &[&str]) -> Harness {
        let harness = Harness::new();

        harness.player.configure_online(true);
        harness.player.configure_enrich_on_metered(false);
        harness.player.report_connection(ConnectionMeter::Metered);
        harness.player.configure_search_order(keys(order));
        harness
    }

    fn id(text: &str) -> Mbid {
        Mbid::new(text).expect("an mbid")
    }

    fn credit() -> Vec<Credit> {
        vec![Credit {
            name: "Mira Okafor".to_owned(),
            joined_by: String::new(),
            mbid: None,
        }]
    }

    fn musicbrainz_keeps_a_song_an_album_and_an_artist(harness: &Harness) {
        let kept = harness
            .player
            .syncing
            .layered_lookups()
            .kept
            .expect("the kept answers");
        let asked = songs_asked(TYPED).expect("words");
        let words = asked.words.clone();
        let recording = Recording {
            id: id(RECORDING),
            title: "Lit Window".to_owned(),
            credit: credit(),
            length: None,
            isrcs: Vec::new(),
            releases: Vec::new(),
        };
        let album = AlbumMatch {
            group: id(ALBUM),
            title: "Lit Window".to_owned(),
            credit: credit(),
            kind: None,
            secondary: Vec::new(),
            first_released: None,
            score: 100,
        };
        let artist = ArtistMatch {
            mbid: id(ARTIST),
            name: "Lit Window".to_owned(),
            kind: None,
            disambiguation: None,
            aliases: Vec::new(),
            score: 100,
        };

        for (asked, answer) in [
            (
                Asked::FindSongs(asked),
                Answer::RecordingMatches(vec![recording.into()]),
            ),
            (
                Asked::FindAlbums(words.clone()),
                Answer::Albums(vec![album]),
            ),
            (Asked::FindArtist(words), Answer::Artists(vec![artist])),
        ] {
            assert!(kept.keep(&asked, &answer).expect("the answer kept"));
        }
    }

    fn walked(harness: &Harness, text: &str) -> Vec<SearchFound> {
        let Some(begun) = harness
            .player
            .begin_search_beyond(text.to_owned())
            .expect("a walk")
        else {
            return Vec::new();
        };
        let mut steps = Vec::new();

        while let Some(step) = harness
            .player
            .step_search_beyond(begun.walk)
            .expect("a step")
        {
            steps.push(step);
        }
        steps
    }

    fn by(steps: &[SearchFound]) -> Vec<&str> {
        steps
            .iter()
            .map(|step| step.answered_by.source.as_str())
            .collect()
    }

    #[test]
    fn a_first_source_that_finds_the_song_is_the_only_one_asked() {
        let harness = searching(&["apple-music", "tidal"]);
        let _first = Lantern::served_to(&harness, ServiceKind::AppleMusic);
        let second = Lantern::served_to(&harness, ServiceKind::Tidal);

        let steps = walked(&harness, TYPED);
        let found = &steps[0];

        assert_eq!(by(&steps), ["apple-music"]);
        assert_eq!(found.standing, SearchStanding::Whole);
        assert!(found.asking.is_none() && found.unreached.is_empty());
        assert!(second.asked.lock().is_empty());
        assert_eq!(found.offered_songs.len(), 2);
        assert_eq!(found.offered_songs[0].song.uri, "apple-music:track/1");
        assert!(found.offered_songs[0].song.explicit);
        assert!(found.offered_songs[0].downloads);
        assert_eq!(
            found.offered_songs[0].download.served.as_deref(),
            Some("apple-music:track/1")
        );
        assert_eq!(found.offered_albums[0].uri, "apple-music:album/harbour");
        assert_eq!(found.offered_artists[0].uri, "apple-music:artist/mira");
        assert!(
            harness
                .player
                .explore_download_for("apple-music:track/1".to_owned())
                .is_some()
        );
    }

    #[test]
    fn the_second_source_is_asked_once_the_first_found_nothing() {
        let harness = searching(&["apple-music", "tidal"]);
        let first = Lantern::served_to(&harness, ServiceKind::AppleMusic);
        let _second = Lantern::served_to(&harness, ServiceKind::Tidal);

        first.finds_nothing();

        let steps = walked(&harness, TYPED);

        assert_eq!(by(&steps), ["apple-music", "tidal"]);
        assert_eq!(steps[0].standing, SearchStanding::InPart);
        assert_eq!(
            steps[0].asking.as_ref().map(|next| next.title.as_str()),
            Some("TIDAL")
        );
        assert!(steps[0].offered_songs.is_empty() && steps[0].refusal.is_none());
        assert_eq!(steps[1].standing, SearchStanding::Whole);
        assert!(steps[1].unreached.is_empty());
        assert_eq!(steps[1].offered_songs.len(), 2);
    }

    #[test]
    fn the_second_source_is_asked_once_the_first_was_away_and_the_first_is_named_unreached() {
        let harness = searching(&["apple-music", "tidal"]);
        let first = Lantern::served_to(&harness, ServiceKind::AppleMusic);
        let second = Lantern::served_to(&harness, ServiceKind::Tidal);

        first.goes_away();

        let steps = walked(&harness, TYPED);

        second.goes_away();

        let refused = walked(&harness, TYPED);

        assert_eq!(by(&steps), ["apple-music", "tidal"]);
        assert!(steps[0].refusal.is_some());
        assert_eq!(steps[1].standing, SearchStanding::Whole);
        assert_eq!(steps[1].unreached[0].source, "apple-music");
        assert_eq!(refused[1].standing, SearchStanding::Refused);
        assert_eq!(refused[1].unreached.len(), 2);
    }

    #[test]
    fn musicbrainz_answers_in_three_parts_with_the_rows_a_search_has_always_given() {
        let harness = searching(&["musicbrainz", "apple-music"]);
        let service = Lantern::served_to(&harness, ServiceKind::AppleMusic);

        musicbrainz_keeps_a_song_an_album_and_an_artist(&harness);

        let steps = walked(&harness, TYPED);
        let as_ever = harness
            .player
            .search_online(TYPED.to_owned())
            .expect("the songs");

        assert_eq!(by(&steps), ["musicbrainz"; 3]);
        assert_eq!(steps[0].standing, SearchStanding::InPart);
        assert_eq!(steps[2].standing, SearchStanding::Whole);
        assert_eq!(steps[2].songs, as_ever);
        assert_eq!(steps[2].songs[0].recording, RECORDING);
        assert!(steps[0].albums.is_empty() && steps[1].artists.is_empty());
        assert_eq!(steps[2].albums.len(), 1);
        assert_eq!(steps[2].artists.len(), 1);
        assert!(service.asked.lock().is_empty());
    }

    #[test]
    fn a_service_is_asked_after_a_musicbrainz_that_could_not_be_reached() {
        let harness = searching(&["musicbrainz", "apple-music"]);
        let _service = Lantern::served_to(&harness, ServiceKind::AppleMusic);

        let steps = walked(&harness, TYPED);

        assert_eq!(by(&steps), ["musicbrainz", "apple-music"]);
        assert!(steps[0].refusal.is_some());
        assert_eq!(steps[1].offered_songs.len(), 2);
        assert_eq!(steps[1].unreached[0].source, "musicbrainz");
    }

    #[test]
    fn a_song_of_the_library_is_marked_held_among_the_offers() {
        let harness = searching(&["apple-music"]);
        let _service = Lantern::served_to(&harness, ServiceKind::AppleMusic);
        let mut owned = harness.songs[0].clone();

        owned.title = "Lit Window 1".to_owned();
        owned.artist = "Mira Okafor".to_owned();
        owned.duration_ms = 2_000;
        harness.player.catalog.upsert(owned).expect("a held song");

        let steps = walked(&harness, TYPED);
        let held: Vec<bool> = steps[0]
            .offered_songs
            .iter()
            .map(|song| song.download.held)
            .collect();

        assert_eq!(held, [true, false]);
    }

    #[test]
    fn a_walk_ended_or_an_order_of_nothing_answers_nothing() {
        let harness = searching(&["apple-music"]);
        let _service = Lantern::served_to(&harness, ServiceKind::AppleMusic);
        let begun = harness
            .player
            .begin_search_beyond(TYPED.to_owned())
            .expect("a walk")
            .expect("a source to ask");

        harness.player.end_search_beyond(begun.walk);

        let ended = harness.player.step_search_beyond(begun.walk);

        harness.player.configure_search_order(Vec::new());

        let unasked = harness.player.begin_search_beyond(TYPED.to_owned());

        assert_eq!(begun.asking.title, "Apple Music");
        assert!(matches!(ended, Ok(None)));
        assert!(matches!(unasked, Ok(None)));
    }

    #[test]
    fn a_search_order_is_moved_added_to_and_taken_from_with_strangers_passed_over() {
        let order = keys(&["tidal", "musicbrainz"]);
        let strangers = keys(&["tidal", "nobody", "youtube-music", "tidal"]);

        assert_eq!(default_search_order(), ["musicbrainz"]);
        assert_eq!(
            search_order_moved(order.clone(), "musicbrainz".to_owned(), 0),
            ["musicbrainz", "tidal"]
        );
        assert_eq!(
            search_order_with(order.clone(), "apple-music".to_owned()),
            ["tidal", "musicbrainz", "apple-music"]
        );
        assert_eq!(
            search_order_with(order.clone(), "tidal".to_owned()),
            ["tidal", "musicbrainz"]
        );
        assert_eq!(
            search_order_without(order, "musicbrainz".to_owned()),
            ["tidal"]
        );
        assert_eq!(
            search_order_without(strangers, "nobody".to_owned()),
            ["tidal"]
        );
        assert_eq!(
            search_order_led_by("apple-music".to_owned(), keys(&["tidal", "apple-music"])),
            ["apple-music", "tidal", "musicbrainz"]
        );
        assert_eq!(
            search_order_led_by(String::new(), Vec::new()),
            ["musicbrainz"]
        );
    }

    #[test]
    fn the_places_a_search_may_ask_are_listed_ranked_first_with_why_one_cannot_answer() {
        let harness = searching(&["tidal", "musicbrainz"]);
        let account = DownloadAccount {
            provider: MusicProvider::Subsonic,
            server: "http://127.0.0.1:1".to_owned(),
            user: "listener".to_owned(),
            password: "sesame".to_owned(),
            client_id: String::new(),
            client_secret: String::new(),
            refresh_token: String::new(),
            token: String::new(),
            user_id: String::new(),
            device: String::new(),
        };

        harness.player.configure_service_roles(vec![ServiceRoles {
            scheme: "subsonic".to_owned(),
            stream: false,
            download: false,
        }]);

        let places = harness.player.search_places(vec![account]);
        let ranked: Vec<_> = places
            .iter()
            .filter_map(|place| Some((place.source.as_str(), place.rank?)))
            .collect();
        let answers = |source: &str| {
            places
                .iter()
                .find(|place| place.source == source)
                .map(|place| place.answers)
        };

        assert_eq!(ranked, [("tidal", 0), ("musicbrainz", 1)]);
        assert_eq!(places.len(), 8);
        assert_eq!(answers("musicbrainz"), Some(SearchAnswers::Ready));
        assert_eq!(answers("tidal"), Some(SearchAnswers::WithoutAnAccount));
        assert_eq!(answers("subsonic"), Some(SearchAnswers::TurnedOff));
        assert_eq!(answers("youtube-music"), None);
    }
}
