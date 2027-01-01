use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};

use parking_lot::Mutex;
use resonate_core::{MediaLocation, ZoneId};
use resonate_engine::{Command, Placement, QueueItem, QueueRows, Unclaimed};
use resonate_providers::{Mix, Named};

use crate::{
    Error, MobilePlayer, Result,
    served::{ServedSong, Service},
};

const SONGS_LEFT_BEFORE_MORE: usize = 4;
const EDITS_TRIED: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Station {
    pub uri: String,
    pub name: String,
    pub tagline: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RadioShelves {
    pub live: Vec<Station>,
    pub stations: Vec<Station>,
    pub shows: Vec<Station>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum StationKind {
    OfSongs,
    Live,
    Show,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct StationPage {
    pub station: Station,
    pub kind: StationKind,
    pub songs: Vec<ServedSong>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    Loading,
    Queued,
}

struct Tuned {
    tuning: u64,
    station: MediaLocation,
    given: BTreeSet<MediaLocation>,
    standing: Standing,
    asked_at: Option<MediaLocation>,
}

enum Stands {
    NotYetQueued,
    LeftBehind,
    WellSupplied,
    RunningOut { playing: MediaLocation },
}

impl Tuned {
    fn stands(&self, queue: &QueueRows, at: Option<usize>) -> Stands {
        if !queue.iter().any(|item| self.given.contains(&item.location)) {
            return match self.standing {
                Standing::Loading => Stands::NotYetQueued,
                Standing::Queued => Stands::LeftBehind,
            };
        }

        let Some((at, playing)) = at.and_then(|at| Some((at, &queue.get(at)?.location))) else {
            return Stands::WellSupplied;
        };
        let left = queue.len().saturating_sub(at.saturating_add(1));

        if left >= SONGS_LEFT_BEFORE_MORE || self.asked_at.as_ref() == Some(playing) {
            return Stands::WellSupplied;
        }
        Stands::RunningOut {
            playing: playing.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct Owed {
    zone: ZoneId,
    tuning: u64,
    station: MediaLocation,
}

#[derive(Default)]
pub(crate) struct Stations {
    tuned: Mutex<BTreeMap<ZoneId, Tuned>>,
    tunings: AtomicU64,
}

impl Stations {
    fn tune(&self, zone: ZoneId, station: MediaLocation, given: BTreeSet<MediaLocation>) {
        let tuning = self.tunings.fetch_add(1, Ordering::Relaxed);

        self.tuned.lock().insert(
            zone,
            Tuned {
                tuning,
                station,
                given,
                standing: Standing::Loading,
                asked_at: None,
            },
        );
    }

    pub(crate) fn leave(&self, zone: ZoneId) {
        self.tuned.lock().remove(&zone);
    }

    fn leave_if_still(&self, owed: &Owed) {
        let mut held = self.tuned.lock();

        if held
            .get(&owed.zone)
            .is_some_and(|tuned| tuned.tuning == owed.tuning)
        {
            held.remove(&owed.zone);
        }
    }

    fn owes(&self, zone: ZoneId, queue: &QueueRows, at: Option<usize>) -> Option<Owed> {
        let mut held = self.tuned.lock();

        let tuned = held.get_mut(&zone)?;
        match tuned.stands(queue, at) {
            Stands::NotYetQueued => None,

            Stands::LeftBehind => {
                held.remove(&zone);
                None
            }

            Stands::WellSupplied => {
                tuned.standing = Standing::Queued;
                None
            }

            Stands::RunningOut { playing } => {
                tuned.standing = Standing::Queued;
                tuned.asked_at = Some(playing);
                Some(Owed {
                    zone,
                    tuning: tuned.tuning,
                    station: tuned.station.clone(),
                })
            }
        }
    }

    fn fresh(
        &self,
        owed: &Owed,
        queue: &QueueRows,
        songs: &[MediaLocation],
    ) -> Option<Vec<MediaLocation>> {
        let held = self.tuned.lock();
        let tuned = held
            .get(&owed.zone)
            .filter(|tuned| tuned.tuning == owed.tuning)?;
        let queued: BTreeSet<&MediaLocation> = queue.iter().map(|item| &item.location).collect();

        if !tuned.given.iter().any(|given| queued.contains(given)) {
            return None;
        }

        let mut fresh: Vec<MediaLocation> = Vec::with_capacity(songs.len());

        for song in songs {
            if !queued.contains(song) && !fresh.contains(song) {
                fresh.push(song.clone());
            }
        }
        (!fresh.is_empty()).then_some(fresh)
    }

    fn gave(&self, owed: &Owed, songs: Vec<MediaLocation>) {
        if let Some(tuned) = self
            .tuned
            .lock()
            .get_mut(&owed.zone)
            .filter(|tuned| tuned.tuning == owed.tuning)
        {
            tuned.given.extend(songs);
        }
    }
}

impl Service {
    fn station_of(&self, mix: Mix) -> Station {
        Station {
            uri: self.uri_of(Named::Mix(mix.id)),
            name: mix.name,
            tagline: mix.subtitle,
        }
    }

    fn kind_of_station(&self, station: &str, songs: &[ServedSong]) -> StationKind {
        let sent_whole = match (songs, self.named(station)) {
            ([only], Ok(Named::Mix(station))) => {
                self.uri_of(Named::Song(station)) == only.uri && !only.downloads
            }

            _ => false,
        };
        match songs.first() {
            Some(only) if sent_whole && only.live => StationKind::Live,
            Some(_) if sent_whole => StationKind::Show,
            _ => StationKind::OfSongs,
        }
    }
}

fn locations(uris: &[String]) -> Result<BTreeSet<MediaLocation>> {
    uris.iter()
        .map(|uri| MediaLocation::from_uri(uri).ok_or(Error::InvalidUri))
        .collect()
}

fn begins_on_the_last(songs: &[String], start_at: u32) -> bool {
    usize::try_from(start_at).is_ok_and(|at| at.saturating_add(1) >= songs.len())
}

#[uniffi::export]
impl MobilePlayer {
    pub fn served_radio(&self, service: String) -> Result<RadioShelves> {
        self.require_online()?;

        let service = self.served.named(&service)?;
        let radio = service
            .plays
            .radio()
            .map_err(|error| service.refused(&error))?;
        let shelf = |mixes: Vec<Mix>| {
            mixes
                .into_iter()
                .map(|mix| service.station_of(mix))
                .collect()
        };
        Ok(RadioShelves {
            live: shelf(radio.live),
            stations: shelf(radio.stations),
            shows: shelf(radio.shows),
        })
    }

    pub fn served_station(&self, uri: String) -> Result<StationPage> {
        self.require_online()?;

        let service = self.served.serving(&uri)?;
        let Named::Mix(id) = service.named(&uri)? else {
            return Err(Error::InvalidUri);
        };

        let held = service
            .plays
            .mix(&id)
            .map_err(|error| service.refused(&error))?;
        let mut songs: Vec<ServedSong> = held
            .songs
            .into_iter()
            .map(|song| service.song_of(song))
            .collect();

        self.served.remember(&mut songs);
        Ok(StationPage {
            station: service.station_of(held.mix),
            kind: service.kind_of_station(&uri, &songs),
            songs,
        })
    }

    pub fn play_station(&self, station: String, songs: Vec<String>, start_at: u32) -> Result<()> {
        let songs = if songs.is_empty() {
            self.served_song_uris(station.clone())?
        } else {
            songs
        };

        self.play_tuned(&station, songs, start_at)
    }

    pub fn starts_a_station(&self, uri: String) -> bool {
        self.served.serving(&uri).is_ok_and(|service| {
            service
                .named(&uri)
                .is_ok_and(|named| service.plays.starts_a_station_from(&named))
        })
    }

    pub fn start_station_from(&self, uri: String) -> Result<Station> {
        self.require_online()?;

        let service = self.served.serving(&uri)?;
        let named = service.named(&uri)?;

        let mix = service
            .plays
            .station_from(&named)
            .map_err(|error| service.refused(&error))?;
        let station = service.station_of(mix);
        let mut songs = self.served_song_uris(station.uri.clone())?;

        if matches!(named, Named::Song(_)) {
            songs.retain(|song| *song != uri);
            songs.insert(0, uri);
        }

        self.play_tuned(&station.uri, songs, 0)?;
        Ok(station)
    }
}

impl MobilePlayer {
    fn play_tuned(&self, station: &str, mut songs: Vec<String>, start_at: u32) -> Result<()> {
        if songs.is_empty() {
            return Err(Error::StationSilent);
        }

        let service = self.served.serving(station)?;
        let goes_on = service.plays.goes_on(&service.named(station)?);
        let station = MediaLocation::from_uri(station).ok_or(Error::InvalidUri)?;
        let feeds = goes_on
            && !locations(&songs)?
                .iter()
                .all(|song| self.served.is_sent_on_air(song));

        if feeds && begins_on_the_last(&songs, start_at) {
            self.ask_ahead(&station, &mut songs);
        }

        let given = locations(&songs)?;
        let zone = self.playing.shown();

        self.load_served(songs, start_at, true)?;

        if feeds {
            self.served.tuned.tune(zone, station, given);
        }
        Ok(())
    }

    fn ask_ahead(&self, station: &MediaLocation, songs: &mut Vec<String>) {
        match self.served_song_uris(station.to_uri()) {
            Ok(more) => {
                for song in more {
                    if !songs.contains(&song) {
                        songs.push(song);
                    }
                }
            }

            Err(error) => {
                tracing::warn!(%error, "a station could not be asked for the songs after its last");
            }
        }
    }

    pub(crate) fn follow_the_station(self: &Arc<Self>, zone: ZoneId) -> Result<()> {
        let player = self.playing.player_of(zone)?;
        let owed =
            self.served
                .tuned
                .owes(zone, &player.queued().rows, player.state().queue_position);

        let Some(owed) = owed.filter(|_| self.require_online().is_ok()) else {
            return Ok(());
        };
        let this = Arc::downgrade(self);

        let asked = thread::Builder::new()
            .name("resonate-station".into())
            .spawn(move || {
                let Some(player) = this.upgrade() else {
                    return;
                };

                if let Err(error) = player.feed(&owed) {
                    tracing::warn!(%error, "a station could not be asked for more songs");
                }
            });

        if let Err(error) = asked {
            tracing::warn!(%error, "a station is not asked for more songs");
        }
        Ok(())
    }

    fn feed(&self, owed: &Owed) -> Result<()> {
        let songs: Vec<MediaLocation> = self
            .served_song_uris(owed.station.to_uri())?
            .iter()
            .filter_map(|uri| MediaLocation::from_uri(uri))
            .collect();
        let mut attempts = 1;

        let added = loop {
            match self.inserted(owed, &songs) {
                Ok(added) => break added,
                Err(error) if attempts == EDITS_TRIED => return Err(error),
                Err(_) => attempts += 1,
            }
        };

        match added {
            Some(songs) => self.served.tuned.gave(owed, songs),
            None => self.served.tuned.leave_if_still(owed),
        }
        Ok(())
    }

    fn inserted(&self, owed: &Owed, songs: &[MediaLocation]) -> Result<Option<Vec<MediaLocation>>> {
        let mut added = None;

        self.edit_queue_in(owed.zone, |queued, _| {
            let Some(fresh) = self.served.tuned.fresh(owed, &queued.rows, songs) else {
                return Ok(None);
            };
            let mut minting = Unclaimed::beside(queued.rows.iter().map(Arc::as_ref));

            let items = fresh
                .iter()
                .map(|location| QueueItem::whole(minting.mint(), location.clone()))
                .collect();

            added = Some(fresh);
            Ok(Some(Command::Insert {
                items,
                at: Placement::At(queued.rows.len()),
                play: false,
            }))
        })?;
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    use resonate_core::ZoneId;
    use resonate_lab::RADIO;
    use resonate_library::ServiceKind;

    use super::*;
    use crate::{
        Transport,
        catalog::KeptRow,
        harness::{Harness, LOOKED_AGAIN_AFTER, SETTLED_WITHIN},
        lantern::Lantern,
        watching,
    };

    const A_MOMENT: Duration = Duration::from_millis(300);

    fn tuned_in() -> (Harness, Arc<Lantern>) {
        let harness = Harness::sounding();
        let lantern = Lantern::served_to(&harness, ServiceKind::AppleMusic);

        harness.player.configure_online(true);
        watching::keep(&harness.player, ZoneId::FIRST);
        (harness, lantern)
    }

    fn station(key: &str) -> String {
        format!("apple-music:mix/{key}")
    }

    fn song(number: usize) -> String {
        format!("apple-music:track/{number}")
    }

    fn uris(harness: &Harness) -> Vec<String> {
        harness
            .player
            .queue()
            .expect("the queue")
            .into_iter()
            .map(|track| track.uri)
            .collect()
    }

    fn until(harness: &Harness, what: &str, settled: impl Fn(&Harness) -> bool) {
        let began = Instant::now();

        while !settled(harness) {
            assert!(began.elapsed() < SETTLED_WITHIN, "never {what}");

            thread::sleep(LOOKED_AGAIN_AFTER);
        }
    }

    #[test]
    fn a_radio_is_read_in_its_three_shelves_and_a_refusal_is_not_an_empty_one() {
        let (harness, lantern) = tuned_in();

        let services = harness.player.served_services();
        let radio = harness
            .player
            .served_radio("apple-music".to_owned())
            .expect("the radio");

        lantern.goes_away();

        let refused = harness.player.served_radio("apple-music".to_owned());

        assert!(services[0].radio);
        assert_eq!(radio.live.len(), RADIO.live.len());
        assert_eq!(radio.stations.len(), RADIO.stations.len());
        assert_eq!(radio.shows.len(), RADIO.shows.len());
        assert_eq!(
            radio.live[0],
            Station {
                uri: station("ra.one"),
                name: "Lantern One".to_owned(),
                tagline: Some("The new music station".to_owned()),
            }
        );
        assert!(matches!(refused, Err(Error::ProviderRefused { .. })));
    }

    #[test]
    fn a_stations_page_says_whether_it_is_of_songs_live_or_a_show() {
        let (harness, _lantern) = tuned_in();
        let page = |key| {
            harness
                .player
                .served_station(station(key))
                .expect("the page")
        };

        let of_songs = page("ra.tide");
        let live = page("ra.one");
        let show = page("ra.ferry");
        let cover = harness
            .player
            .served_cover(live.station.uri.clone(), None, 300);

        assert_eq!(of_songs.kind, StationKind::OfSongs);
        assert_eq!(of_songs.songs.len(), 3);
        assert!(of_songs.songs.iter().all(|song| song.downloads));
        assert_eq!(live.kind, StationKind::Live);
        assert!(live.songs[0].live && !live.songs[0].downloads);
        assert_eq!(show.kind, StationKind::Show);
        assert!(!show.songs[0].live && !show.songs[0].downloads);
        assert!(cover.is_ok_and(|cover| !cover.is_empty()));
    }

    #[test]
    fn a_station_near_its_end_is_asked_for_more_and_its_songs_join_the_queue() {
        let (harness, lantern) = tuned_in();

        harness
            .player
            .play_station(station("ra.tide"), Vec::new(), 0)
            .expect("a station");
        until(&harness, "fed", |harness| uris(harness).len() >= 6);

        assert_eq!(uris(&harness)[..6], (1..=6).map(song).collect::<Vec<_>>());
        assert!(lantern.asked.lock().len() >= 2);
    }

    #[test]
    fn a_station_begun_on_its_last_song_is_asked_for_the_next_before_it_sounds() {
        let (harness, _lantern) = tuned_in();
        let page = harness
            .player
            .served_station(station("ra.tide"))
            .expect("the page");
        let songs: Vec<String> = page.songs.into_iter().map(|song| song.uri).collect();

        harness
            .player
            .play_station(station("ra.tide"), songs, 2)
            .expect("a station");
        until(&harness, "queued", |harness| uris(harness).len() >= 6);
        harness
            .player
            .load(harness.ids("ab"), 0, true)
            .expect("the library");

        harness.queued_as("ab");
    }

    #[test]
    fn a_station_is_no_longer_asked_once_the_queue_is_replaced() {
        let (harness, lantern) = tuned_in();

        harness
            .player
            .play_station(station("ra.tide"), Vec::new(), 0)
            .expect("a station");
        until(&harness, "fed", |harness| uris(harness).len() >= 6);

        let owed = Owed {
            zone: ZoneId::FIRST,
            tuning: 0,
            station: MediaLocation::from_uri(&station("ra.tide")).expect("a station"),
        };

        harness
            .player
            .load(harness.ids("ab"), 0, true)
            .expect("the library");
        harness.queued_as("ab");

        let asked = lantern.asked.lock().len();

        harness.player.feed(&owed).expect("nothing to add");
        thread::sleep(A_MOMENT);

        assert_eq!(harness.queued(), "ab");
        assert!(harness.player.served.tuned.tuned.lock().is_empty());
        assert_eq!(lantern.asked.lock().len(), asked + 1);
    }

    #[test]
    fn a_queue_replaced_by_another_hand_leaves_the_station_behind() {
        let stations = Stations::default();
        let given = MediaLocation::from_uri(&song(1)).expect("a song");
        let other = MediaLocation::from_uri(&song(9)).expect("a song");
        let queue = |location: &MediaLocation| {
            let mut minting = Unclaimed::beside([]);
            [QueueItem::whole(minting.mint(), location.clone())]
                .into_iter()
                .collect::<QueueRows>()
        };

        stations.tune(
            ZoneId::FIRST,
            MediaLocation::from_uri(&station("ra.tide")).expect("a station"),
            BTreeSet::from([given.clone()]),
        );

        let before_it_lands = stations.owes(ZoneId::FIRST, &queue(&other), Some(0));
        let running_out = stations.owes(ZoneId::FIRST, &queue(&given), Some(0));
        let asked_once = stations.owes(ZoneId::FIRST, &queue(&given), Some(0));
        let replaced = stations.owes(ZoneId::FIRST, &queue(&other), Some(0));

        assert!(before_it_lands.is_none());
        assert!(running_out.is_some());
        assert!(asked_once.is_none());
        assert!(replaced.is_none());
        assert!(stations.tuned.lock().is_empty());
    }

    #[test]
    fn a_station_begins_from_a_song_with_that_song_first() {
        let (harness, _lantern) = tuned_in();

        let begun = harness
            .player
            .start_station_from(song(2))
            .expect("a station");

        until(&harness, "queued", |harness| !uris(harness).is_empty());

        assert_eq!(begun.uri, station("ra.tide"));
        assert_eq!(uris(&harness)[..3], [song(2), song(1), song(3)]);
        assert!(harness.player.starts_a_station(song(2)));
        assert!(
            harness
                .player
                .starts_a_station("apple-music:artist/mira".to_owned())
        );
        assert!(!harness.player.starts_a_station(station("ra.tide")));
        assert!(
            !harness
                .player
                .starts_a_station("content://test/a".to_owned())
        );
    }

    #[test]
    fn a_live_song_cannot_be_sought_kept_or_resumed_and_a_pause_leaves_it_to_be_played_again() {
        let (harness, _lantern) = tuned_in();
        let live = "apple-music:track/ra.one".to_owned();
        let location = MediaLocation::from_uri(&live).expect("a location");

        harness
            .player
            .play_station(station("ra.one"), Vec::new(), 0)
            .expect("a live channel");

        let heard =
            harness.settled(|now| now.transport == Transport::Playing && now.output_rate > 0);

        harness.player.seek(1_500).expect("passed over");

        let after = harness.player.snapshot().expect("a snapshot");
        let queued = harness.player.queue().expect("the queue");

        harness.player.save().expect("saved");

        let (kept, reached) = harness
            .player
            .catalog
            .resume_rows_of(ZoneId::FIRST)
            .expect("kept");

        harness.player.pause().expect("paused");

        let paused = harness.settled(|now| now.transport == Transport::Stopped);

        harness.player.play().expect("played again");

        let again = harness.settled(|now| now.transport == Transport::Playing);

        harness.player.jump_to_at(0, 1_500).expect("begun again");

        let begun_again = harness.settled(|now| now.transport == Transport::Playing);

        assert!(heard.live && !heard.seekable);
        assert_eq!(heard.duration_ms, 0);
        assert!(after.failure.is_none() && begun_again.failure.is_none());
        assert!(after.position_ms < 1_500);
        assert!(queued[0].live);
        assert_eq!(reached, 0);
        assert!(matches!(&kept.rows[0].row, KeptRow::Served(served) if served.rate.is_none()));
        assert!(paused.live && paused.current.is_some());
        assert!(again.live);
        assert!(!harness.player.downloads_served_song(live.clone()));
        assert!(matches!(
            harness.player.served.streamed_to_keep(&location, None),
            Err(Error::OnTheAir)
        ));
        assert!(harness.player.served.tuned.tuned.lock().is_empty());
    }

    #[test]
    fn a_song_of_the_library_is_sought_as_before() {
        let (harness, _lantern) = tuned_in();

        harness
            .player
            .load(harness.ids("ab"), 0, true)
            .expect("the library");

        let heard = harness.settled(|now| now.transport == Transport::Playing);

        assert!(!heard.live && heard.seekable);
    }
}
