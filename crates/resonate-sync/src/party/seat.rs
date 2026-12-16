use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use parking_lot::RwLock;

use crate::{
    DeviceId, Error, Result,
    party::{
        ahead::{Ahead, SONGS_FOUND_AHEAD},
        follow::{Doing, Follow, Mine, Seen, Standing},
        said::{PartyNow, PartySong},
        service::{Party, PartyPerson, PartyReach, PartyShown},
        stream::{Copied, PartyServed, PartyStreamed, PartyStreams},
    },
};

const LOOK_EVERY: Duration = Duration::from_millis(200);

const TOLD_AT_LEAST_EVERY: Duration = Duration::from_secs(2);

const HOST_MOVED_PAST: Duration = Duration::from_millis(500);

const NANOS_A_MILLISECOND: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatHeard {
    pub mine: Mine,
    pub row: Option<u64>,
    pub position_nanos: Option<u64>,
    pub at_nanos: u64,
    pub coarse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatTakenUp {
    InStep,
    Queued,
    Untouched,
}

pub trait PartySeat: Send + 'static {
    type Row: Clone + Send + 'static;

    fn heard(&self) -> SeatHeard;

    fn stamp_of(&self, row: &Self::Row) -> u64;

    fn songs_up_next(&self) -> (Option<PartySong>, Vec<PartySong>);

    fn moved(&self) -> Vec<(u64, u64)>;

    fn added_here(&self, known: &[u64]) -> Vec<PartySong>;

    fn take_up(
        &self,
        rows: &[Self::Row],
        position_nanos: u64,
        at_nanos: u64,
        sounding: bool,
    ) -> SeatTakenUp;

    fn keep_ahead(&self, rows: &[Self::Row]) -> bool;

    fn nudge(&self, position_nanos: u64, at_nanos: u64);

    fn seek(&self, to_nanos: u64);

    fn pause(&self);

    fn play(&self);

    fn put_back(&self);

    fn served(&self, _row: u64) -> Option<Arc<dyn PartyServed>> {
        None
    }
}

pub trait PartyFinder: Send + Sync + 'static {
    type Row: Clone + Send + 'static;

    fn found(&self, song: &PartySong) -> Option<Self::Row>;

    fn streamed(&self, _song: &PartySong, _streamed: PartyStreamed) -> Option<Self::Row> {
        None
    }
}

fn held_or_streamed<F: PartyFinder>(
    finder: &F,
    streams: &PartyStreams,
    song: &PartySong,
) -> Option<F::Row> {
    finder.found(song).or_else(|| {
        streams
            .streamed(song.row)
            .and_then(|streamed| finder.streamed(song, streamed))
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyCopy {
    OfTheHost,
    OfAGuest { name: Option<String> },
}

impl PartyCopy {
    fn served_by(copied: Copied, people: &[PartyPerson]) -> Self {
        let host = people
            .iter()
            .find(|person| person.host)
            .map(|person| person.member);
        let of_the_host = match (copied.seat, host) {
            (Some(seat), Some(host)) => seat == host,
            (None, _) | (_, None) => !copied.asked_of_a_guest,
        };

        if of_the_host {
            return Self::OfTheHost;
        }

        Self::OfAGuest {
            name: copied.seat.and_then(|seat| Self::named(seat, people)),
        }
    }

    fn named(member: DeviceId, people: &[PartyPerson]) -> Option<String> {
        people
            .iter()
            .find(|person| person.member == member)
            .map(|person| person.name.clone())
            .filter(|name| !name.trim().is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyFollowed {
    pub standing: Standing,
    pub song: Option<PartySong>,
    pub streamed: Option<PartyCopy>,
}

pub struct Going {
    party: Arc<Party>,
    followed: Arc<RwLock<PartyFollowed>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Going {
    pub fn begin<S, F>(party: Party, seat: S, finder: Arc<F>) -> Result<Self>
    where
        S: PartySeat,
        F: PartyFinder<Row = S::Row>,
    {
        let party = Arc::new(party);
        let followed = Arc::new(RwLock::new(PartyFollowed {
            standing: Standing::WaitingForTheHost,
            song: None,
            streamed: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let running = {
            let party = Arc::clone(&party);
            let followed = Arc::clone(&followed);
            let stop = Arc::clone(&stop);
            move || {
                if party.shown().hosting {
                    hosted(&party, &seat, &stop, Vec::new());
                    return;
                }
                match guested(&party, &seat, &finder, &followed, &stop) {
                    Guested::Left => seat.put_back(),

                    Guested::TookOver { rows, inherited } => {
                        hosted_after(&party, &seat, &stop, rows, inherited);
                    }
                }
            }
        };
        let thread = thread::Builder::new()
            .name("resonate-party-seat".to_owned())
            .spawn(running)
            .map_err(Error::Thread)?;

        Ok(Self {
            party,
            followed,
            stop,
            thread: Some(thread),
        })
    }

    pub fn shown(&self) -> PartyShown {
        self.party.shown()
    }

    pub fn followed(&self) -> PartyFollowed {
        self.followed.read().clone()
    }

    pub const fn party(&self) -> &Arc<Party> {
        &self.party
    }

    pub fn leave(&mut self) {
        self.stop.store(true, Ordering::Release);

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        self.leave();
    }
}

fn landed(stamp: u64, moved: &[(u64, u64)]) -> u64 {
    moved
        .iter()
        .fold(stamp, |at, (from, to)| if at == *from { *to } else { at })
}

pub fn known_where_they_moved(known: &[u64], moved: &[(u64, u64)]) -> Vec<u64> {
    let mut known = known.to_vec();

    for stamp in known.clone() {
        let now = landed(stamp, moved);

        if !known.contains(&now) {
            known.push(now);
        }
    }
    known
}

fn followed_the_moves<S: PartySeat>(seat: &S, rows: &mut [(u64, u64)], heard: &mut SeatHeard) {
    let moved = seat.moved();

    if moved.is_empty() {
        return;
    }

    for (stamp, _) in rows.iter_mut() {
        *stamp = landed(*stamp, &moved);
    }

    heard.row = heard.row.map(|row| landed(row, &moved));
}

fn named_as_first_told(rows: &mut Vec<(u64, u64)>, moved: &[(u64, u64)]) {
    for &(from, to) in moved {
        if let Some(row) = rows.iter_mut().find(|(stamp, _)| *stamp == from) {
            row.0 = to;
        } else if !rows.iter().any(|(stamp, _)| *stamp == to) {
            rows.push((to, from));
        }
    }
}

fn nanos_of(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

type Inherited<R> = mpsc::Receiver<Vec<(u64, R)>>;

enum Guested<R> {
    Left,
    TookOver {
        rows: Vec<(u64, u64)>,
        inherited: Option<Inherited<R>>,
    },
}

fn inherit<F: PartyFinder>(finder: &Arc<F>, songs: Vec<PartySong>) -> Option<Inherited<F::Row>> {
    let (found_in, found) = mpsc::channel();
    let finder = Arc::clone(finder);

    let looking = thread::Builder::new()
        .name("resonate-party-find".to_owned())
        .spawn(move || {
            let held = songs
                .iter()
                .filter_map(|song| finder.found(song).map(|held| (song.row, held)))
                .collect();
            let _ = found_in.send(held);
        });

    if let Err(error) = looking {
        tracing::warn!(%error, "the songs a party had up next could not be looked for");
        return None;
    }

    Some(found)
}

fn hosted_after<S: PartySeat>(
    party: &Party,
    seat: &S,
    stop: &AtomicBool,
    mut rows: Vec<(u64, u64)>,
    inherited: Option<Inherited<S::Row>>,
) {
    if let Some(inherited) = inherited {
        while !stop.load(Ordering::Acquire) {
            match inherited.recv_timeout(LOOK_EVERY) {
                Ok(held) => {
                    let in_order: Vec<S::Row> = held.iter().map(|(_, row)| row.clone()).collect();

                    if seat.keep_ahead(&in_order) {
                        for (host, row) in &held {
                            let stamp = seat.stamp_of(row);

                            if !rows.iter().any(|(kept, _)| *kept == stamp) {
                                rows.push((stamp, *host));
                            }
                        }
                    }

                    break;
                }

                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    hosted(party, seat, stop, rows);
}

fn as_the_party_knows(rows: &[(u64, u64)], mut song: PartySong) -> PartySong {
    if let Some((_, host)) = rows.iter().find(|(stamp, _)| *stamp == song.row) {
        song.row = *host;
    }
    song
}

type ServedRow = (u64, u64, Arc<dyn PartyServed>);

#[derive(Default)]
struct Serving {
    current: Option<(u64, u64)>,
    previous: Option<(u64, u64)>,
    wanted: Vec<(u64, u64)>,
    served: Vec<ServedRow>,
}

impl Serving {
    fn follow<S: PartySeat>(&mut self, party: &Party, seat: &S, mut wanted: Vec<(u64, u64)>) {
        let current = wanted.first().copied();

        if current != self.current {
            self.previous = self.current;
            self.current = current;
        }

        if let Some(previous) = self.previous
            && !wanted.contains(&previous)
        {
            wanted.push(previous);
        }

        if wanted == self.wanted {
            return;
        }

        let served: Vec<ServedRow> = wanted
            .iter()
            .filter_map(|&(row, stamp)| {
                self.served
                    .iter()
                    .find(|(kept, at, _)| *kept == row && *at == stamp)
                    .map(|(_, _, song)| Arc::clone(song))
                    .or_else(|| seat.served(stamp))
                    .map(|song| (row, stamp, song))
            })
            .collect();

        party.serve(
            served
                .iter()
                .map(|(row, _, song)| (*row, Arc::clone(song)))
                .collect(),
            wanted.iter().map(|(row, _)| *row).collect(),
        );
        self.served = served;
        self.wanted = wanted;
    }

    fn window(&self) -> Vec<u64> {
        self.wanted.iter().map(|(row, _)| *row).collect()
    }
}

fn served_rows(
    rows: &[(u64, u64)],
    song: Option<&PartySong>,
    next: &[PartySong],
) -> Vec<(u64, u64)> {
    song.into_iter()
        .chain(next.iter().take(SONGS_FOUND_AHEAD))
        .map(|song| (as_the_party_knows(rows, song.clone()).row, song.row))
        .collect()
}

fn held_here(rows: &[(u64, u64)], now: Option<&PartyNow>) -> Vec<(u64, u64)> {
    now.map_or_else(Vec::new, songs_of)
        .iter()
        .filter_map(|song| {
            rows.iter()
                .find(|(_, host)| *host == song.row)
                .map(|(stamp, _)| (song.row, *stamp))
        })
        .collect()
}

fn hosted<S: PartySeat>(party: &Party, seat: &S, stop: &AtomicBool, mut rows: Vec<(u64, u64)>) {
    let mut told: Option<(PartyNow, u64)> = None;
    let mut serving = Serving::default();
    let streams = party.streams();

    while !stop.load(Ordering::Acquire) {
        thread::sleep(LOOK_EVERY);

        let heard = seat.heard();

        named_as_first_told(&mut rows, &seat.moved());

        let (song, next) = seat.songs_up_next();

        serving.follow(party, seat, served_rows(&rows, song.as_ref(), &next));
        streams.keep_only(&serving.window());

        let Some(anchor) = party.to_server(heard.at_nanos) else {
            continue;
        };

        let now = PartyNow {
            song: song.map(|song| as_the_party_knows(&rows, song)),
            next: next
                .into_iter()
                .map(|song| as_the_party_knows(&rows, song))
                .collect(),
            playing: heard.mine == Mine::Playing,
            position_nanos: heard.position_nanos.unwrap_or(0),
            anchor_nanos: anchor,
            coarse: heard.coarse,
        };

        if worth_telling(told.as_ref(), &now, heard.at_nanos) {
            party.tell(now.clone());
            told = Some((now, heard.at_nanos));
        }
    }
}

fn worth_telling(told: Option<&(PartyNow, u64)>, now: &PartyNow, at_nanos: u64) -> bool {
    let Some((before, told_at)) = told else {
        return true;
    };

    if before.song != now.song
        || before.next != now.next
        || before.playing != now.playing
        || before.coarse != now.coarse
    {
        return true;
    }

    if now.playing && at_nanos.saturating_sub(*told_at) >= nanos_of(TOLD_AT_LEAST_EVERY) {
        return true;
    }

    before
        .position_at(now.anchor_nanos)
        .abs_diff(now.position_nanos)
        > nanos_of(HOST_MOVED_PAST)
}

fn songs_of(now: &PartyNow) -> Vec<PartySong> {
    now.song
        .iter()
        .chain(now.next.iter().take(SONGS_FOUND_AHEAD))
        .cloned()
        .collect()
}

fn guested<S, F>(
    party: &Party,
    seat: &S,
    finder: &Arc<F>,
    followed: &RwLock<PartyFollowed>,
    stop: &AtomicBool,
) -> Guested<S::Row>
where
    S: PartySeat,
    F: PartyFinder<Row = S::Row>,
{
    let mut follow = Follow::default();
    let mut ahead = Ahead::default();
    let mut rows: Vec<(u64, u64)> = Vec::new();
    let mut followed_last: Option<PartyNow> = None;
    let (found_in, found) = mpsc::channel::<Found<S::Row>>();
    let streams = party.streams();
    let mut serving = Serving::default();

    while !stop.load(Ordering::Acquire) {
        thread::sleep(LOOK_EVERY);

        let shown = party.shown();

        if shown.hosting {
            let inherited = followed_last.and_then(|now| inherit(finder, now.next));

            return Guested::TookOver { rows, inherited };
        }

        if matches!(
            shown.reach,
            PartyReach::Ended | PartyReach::NoSuchParty | PartyReach::TurnedAway
        ) {
            return Guested::Left;
        }

        let mut heard = seat.heard();

        followed_the_moves(seat, &mut rows, &mut heard);

        let mut there = party.to_server(heard.at_nanos);
        let now = shown.now.clone();

        if now.is_some() {
            followed_last.clone_from(&now);
        }

        while let Ok(arrived) = found.try_recv() {
            match arrived {
                Found::Song { row, songs } => {
                    if now
                        .as_ref()
                        .and_then(|now| now.song.as_ref())
                        .map(|song| song.row)
                        != Some(row)
                    {
                        follow.found(row, true);
                        continue;
                    }

                    ahead.forget();

                    if taken_up(party, seat, &mut follow, &mut rows, row, songs) {
                        heard = seat.heard();
                        there = party.to_server(heard.at_nanos);
                    }
                }

                Found::Ahead { wanted, songs } => {
                    let next = host_next_of(now.as_ref());

                    if ahead.found(&wanted, &next) && !kept_ahead(seat, &mut rows, songs) {
                        ahead.not_kept();
                    }
                }
            }
        }

        let mine_row = heard
            .row
            .and_then(|stamp| rows.iter().find(|(held, _)| *held == stamp))
            .map(|(_, host)| *host);
        let next: Vec<u64> = now
            .as_ref()
            .map(|now| now.next.iter().map(|song| song.row).collect())
            .unwrap_or_default();

        let seen = Seen {
            now_nanos: heard.at_nanos,
            host_row: now
                .as_ref()
                .and_then(|now| now.song.as_ref())
                .map(|song| song.row),
            host_next: &next,
            host_playing: now.as_ref().is_some_and(|now| now.playing),
            host_position: now
                .as_ref()
                .zip(there)
                .map(|(now, there)| now.position_at(there)),
            coarse: heard.coarse || now.as_ref().is_some_and(|now| now.coarse),
            mine: heard.mine,
            mine_row,
            mine_position: heard.position_nanos,
        };

        if let (Some(mine), Some(host)) = (seen.mine_position, seen.host_position)
            && seen.mine == Mine::Playing
            && seen.mine_row == seen.host_row
        {
            tracing::trace!(
                apart_ms = (i128::from(mine) - i128::from(host)) as f64 / NANOS_A_MILLISECOND,
                "this seat against the host"
            );
        }

        for song in added_here(seat, &rows) {
            party.ask_for(song);
        }

        streams.keep_only(&kept_streaming(now.as_ref(), mine_row));
        serving.follow(party, seat, held_here(&rows, now.as_ref()));

        if let Some(now) = &now
            && seen.mine_row.is_some()
            && seen.mine_row == seen.host_row
            && let Some(wanted) = ahead.step(&next, &standing_ahead(&rows, heard.row))
        {
            let songs: Vec<PartySong> = now.next.iter().take(SONGS_FOUND_AHEAD).cloned().collect();
            let finder = Arc::clone(finder);
            let found_in = found_in.clone();
            let streams = streams.clone();

            let looking = thread::Builder::new()
                .name("resonate-party-find".to_owned())
                .spawn(move || {
                    let songs = songs
                        .iter()
                        .map(|song| (song.row, held_or_streamed(&*finder, &streams, song)))
                        .collect();
                    let _ = found_in.send(Found::Ahead { wanted, songs });
                });

            if let Err(error) = looking {
                tracing::warn!(%error, "a party's queue ahead could not be looked for");
                ahead.not_found();
                ahead.forget();
            }
        }

        match follow.step(&seen) {
            Doing::Nothing => {}

            Doing::Find { row } => {
                if let Some(now) = &now {
                    let songs = songs_of(now);
                    let finder = Arc::clone(finder);
                    let found_in = found_in.clone();
                    let streams = streams.clone();

                    let looking = thread::Builder::new()
                        .name("resonate-party-find".to_owned())
                        .spawn(move || {
                            let songs = songs
                                .iter()
                                .map(|song| (song.row, held_or_streamed(&*finder, &streams, song)))
                                .collect();
                            let _ = found_in.send(Found::Song { row, songs });
                        });

                    if let Err(error) = looking {
                        tracing::warn!(%error, "a party's song could not be looked for");
                        follow.found(row, false);
                    }
                }
            }

            Doing::Pause => seat.pause(),
            Doing::Play => seat.play(),

            Doing::Nudge => {
                if let Some(position) = seen.host_position {
                    seat.nudge(position, heard.at_nanos);
                }
            }

            Doing::Seek { to_nanos } => seat.seek(to_nanos),
        }

        *followed.write() = PartyFollowed {
            standing: follow.standing(),
            song: now.and_then(|now| now.song),
            streamed: mine_row
                .and_then(|row| streams.served_from(row))
                .map(|copied| PartyCopy::served_by(copied, &shown.people)),
        };
    }

    Guested::Left
}

enum Found<R> {
    Song {
        row: u64,
        songs: Vec<(u64, Option<R>)>,
    },
    Ahead {
        wanted: Vec<u64>,
        songs: Vec<(u64, Option<R>)>,
    },
}

fn kept_streaming(now: Option<&PartyNow>, mine_row: Option<u64>) -> Vec<u64> {
    let mut kept: Vec<u64> = now.map_or_else(Vec::new, |now| {
        songs_of(now).iter().map(|song| song.row).collect()
    });

    if let Some(mine) = mine_row
        && !kept.contains(&mine)
    {
        kept.push(mine);
    }
    kept
}

fn host_next_of(now: Option<&PartyNow>) -> Vec<u64> {
    now.map(|now| now.next.iter().map(|song| song.row).collect())
        .unwrap_or_default()
}

fn standing_ahead(rows: &[(u64, u64)], heard: Option<u64>) -> Vec<u64> {
    let Some(at) = rows.iter().position(|(stamp, _)| Some(*stamp) == heard) else {
        return Vec::new();
    };

    rows.iter().skip(at + 1).map(|(_, host)| *host).collect()
}

fn kept_ahead<S: PartySeat>(
    seat: &S,
    rows: &mut Vec<(u64, u64)>,
    songs: Vec<(u64, Option<S::Row>)>,
) -> bool {
    let heard = seat.heard();
    let Some(at) = rows.iter().position(|(stamp, _)| Some(*stamp) == heard.row) else {
        return false;
    };
    let run: Vec<(u64, S::Row)> = songs
        .into_iter()
        .map_while(|(host, held)| held.map(|held| (host, held)))
        .collect();
    let in_order: Vec<S::Row> = run.iter().map(|(_, held)| held.clone()).collect();

    if !seat.keep_ahead(&in_order) {
        return false;
    }

    rows.truncate(at + 1);
    rows.extend(run.iter().map(|(host, held)| (seat.stamp_of(held), *host)));

    true
}

fn added_here<S: PartySeat>(seat: &S, rows: &[(u64, u64)]) -> Vec<PartySong> {
    if rows.is_empty() {
        return Vec::new();
    }

    let known: Vec<u64> = rows.iter().map(|(stamp, _)| *stamp).collect();

    seat.added_here(&known)
}

fn stamped<S: PartySeat>(seat: &S, run: &[(u64, S::Row)]) -> Vec<(u64, u64)> {
    run.iter()
        .map(|(host, held)| (seat.stamp_of(held), *host))
        .collect()
}

struct Cue {
    row: u64,
    position_nanos: u64,
    at_nanos: u64,
    playing: bool,
}

fn taken_up<S: PartySeat>(
    party: &Party,
    seat: &S,
    follow: &mut Follow,
    rows: &mut Vec<(u64, u64)>,
    row: u64,
    songs: Vec<(u64, Option<S::Row>)>,
) -> bool {
    let held_first = songs.first().is_some_and(|(_, held)| held.is_some());

    follow.found(row, held_first);

    if !held_first {
        return false;
    }

    let shown = party.shown();
    let Some(now) = shown.now else {
        return false;
    };
    let at_nanos = seat.heard().at_nanos;
    let Some(there) = party.to_server(at_nanos) else {
        follow.cannot_start_mid_song(row, at_nanos);
        return false;
    };

    let cue = Cue {
        row,
        position_nanos: now.position_at(there),
        at_nanos,
        playing: now.playing,
    };

    taken_up_at(seat, follow, rows, songs, &cue)
}

fn taken_up_at<S: PartySeat>(
    seat: &S,
    follow: &mut Follow,
    rows: &mut Vec<(u64, u64)>,
    songs: Vec<(u64, Option<S::Row>)>,
    cue: &Cue,
) -> bool {
    let run: Vec<(u64, S::Row)> = songs
        .into_iter()
        .map_while(|(host, held)| held.map(|held| (host, held)))
        .collect();
    let in_order: Vec<S::Row> = run.iter().map(|(_, held)| held.clone()).collect();

    match seat.take_up(&in_order, cue.position_nanos, cue.at_nanos, cue.playing) {
        SeatTakenUp::InStep => {
            *rows = stamped(seat, &run);
            follow.loaded(cue.row, cue.playing, cue.at_nanos);
            true
        }

        SeatTakenUp::Queued => {
            *rows = stamped(seat, &run);
            follow.cannot_start_mid_song(cue.row, cue.at_nanos);
            true
        }

        SeatTakenUp::Untouched => {
            follow.cannot_start_mid_song(cue.row, cue.at_nanos);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use parking_lot::Mutex;
    use resonate_core::Recording;

    use super::*;
    use crate::party::follow::SittingOut;

    const SEATS_STAMPS_START_AT: u64 = 1_000;

    struct QueueSeat {
        queue: Mutex<Vec<u64>>,
        answer: Mutex<SeatTakenUp>,
        asked_for: Mutex<Vec<u64>>,
        moves: Mutex<Vec<(u64, u64)>>,
    }

    impl QueueSeat {
        fn holding(queue: Vec<u64>) -> Self {
            Self {
                queue: Mutex::new(queue),
                answer: Mutex::new(SeatTakenUp::InStep),
                asked_for: Mutex::new(Vec::new()),
                moves: Mutex::new(Vec::new()),
            }
        }

        fn answering(&self, answer: SeatTakenUp) {
            *self.answer.lock() = answer;
        }

        fn relocate(&self, from: u64, to: u64) {
            self.moves.lock().push((from, to));

            for stamp in self.queue.lock().iter_mut().filter(|stamp| **stamp == from) {
                *stamp = to;
            }
        }
    }

    fn a_song(row: u64) -> PartySong {
        PartySong {
            row,
            recording: Recording {
                mbid: None,
                title: "Song".to_owned(),
                artist: "Artist".to_owned(),
                album: "Album".to_owned(),
                length: Some(Duration::from_secs(200)),
            },
            isrc: None,
        }
    }

    impl PartySeat for QueueSeat {
        type Row = u64;

        fn heard(&self) -> SeatHeard {
            SeatHeard {
                mine: Mine::Stopped,
                row: self.queue.lock().first().copied(),
                position_nanos: None,
                at_nanos: 0,
                coarse: false,
            }
        }

        fn stamp_of(&self, row: &u64) -> u64 {
            row + SEATS_STAMPS_START_AT
        }

        fn songs_up_next(&self) -> (Option<PartySong>, Vec<PartySong>) {
            (None, Vec::new())
        }

        fn moved(&self) -> Vec<(u64, u64)> {
            std::mem::take(&mut *self.moves.lock())
        }

        fn added_here(&self, known: &[u64]) -> Vec<PartySong> {
            let mut queue = self.queue.lock();
            let known = known_where_they_moved(known, &self.moves.lock());

            let added: Vec<u64> = queue
                .iter()
                .copied()
                .filter(|stamp| !known.contains(stamp))
                .collect();

            queue.retain(|stamp| known.contains(stamp));
            self.asked_for.lock().extend(&added);

            added.into_iter().map(a_song).collect()
        }

        fn take_up(
            &self,
            rows: &[u64],
            _position_nanos: u64,
            _at_nanos: u64,
            _sounding: bool,
        ) -> SeatTakenUp {
            let answer = *self.answer.lock();

            if answer != SeatTakenUp::Untouched {
                *self.queue.lock() = rows.iter().map(|row| self.stamp_of(row)).collect();
            }
            answer
        }

        fn keep_ahead(&self, _rows: &[u64]) -> bool {
            false
        }

        fn nudge(&self, _position_nanos: u64, _at_nanos: u64) {}

        fn seek(&self, _to_nanos: u64) {}

        fn pause(&self) {}

        fn play(&self) {}

        fn put_back(&self) {}
    }

    fn held(rows: &[u64]) -> Vec<(u64, Option<u64>)> {
        rows.iter().map(|row| (*row, Some(*row))).collect()
    }

    fn cue(row: u64) -> Cue {
        Cue {
            row,
            position_nanos: 3_000_000_000,
            at_nanos: 0,
            playing: true,
        }
    }

    fn standing_on(
        seat: &QueueSeat,
        follow: &mut Follow,
        rows: &[(u64, u64)],
        host_row: u64,
    ) -> Standing {
        let mine_row = seat
            .heard()
            .row
            .and_then(|stamp| rows.iter().find(|(held, _)| *held == stamp))
            .map(|(_, host)| *host);
        let seen = Seen {
            now_nanos: 0,
            host_row: Some(host_row),
            host_next: &[],
            host_playing: true,
            host_position: Some(3_000_000_000),
            coarse: false,
            mine: Mine::Stopped,
            mine_row,
            mine_position: None,
        };

        follow.step(&seen);

        follow.standing()
    }

    #[test]
    fn a_song_that_cannot_start_mid_way_leaves_the_hosts_songs_it_queued_where_they_stand() {
        let seat = QueueSeat::holding(vec![7]);
        let mut follow = Follow::default();
        let mut rows = Vec::new();

        assert!(taken_up_at(
            &seat,
            &mut follow,
            &mut rows,
            held(&[1, 2]),
            &cue(1)
        ));
        assert!(added_here(&seat, &rows).is_empty());

        seat.answering(SeatTakenUp::Queued);

        assert!(taken_up_at(
            &seat,
            &mut follow,
            &mut rows,
            held(&[3, 4]),
            &cue(3)
        ));
        assert_eq!(rows, vec![(1_003, 3), (1_004, 4)]);
        assert!(
            added_here(&seat, &rows).is_empty(),
            "the host's songs standing in the queue were taken for the guest's own"
        );
        assert!(seat.asked_for.lock().is_empty());
        assert_eq!(*seat.queue.lock(), vec![1_003, 1_004]);
        assert_eq!(
            standing_on(&seat, &mut follow, &rows, 3),
            Standing::SittingOut(SittingOut::CannotStartMidSong)
        );
    }

    #[test]
    fn a_song_not_taken_up_at_all_leaves_the_rows_the_queue_already_held() {
        let seat = QueueSeat::holding(vec![7]);
        let mut follow = Follow::default();
        let mut rows = Vec::new();

        assert!(taken_up_at(
            &seat,
            &mut follow,
            &mut rows,
            held(&[1, 2]),
            &cue(1)
        ));

        seat.answering(SeatTakenUp::Untouched);

        assert!(!taken_up_at(
            &seat,
            &mut follow,
            &mut rows,
            held(&[3, 4]),
            &cue(3)
        ));
        assert_eq!(rows, vec![(1_001, 1), (1_002, 2)]);
        assert!(added_here(&seat, &rows).is_empty());
        assert_eq!(*seat.queue.lock(), vec![1_001, 1_002]);
        assert_eq!(
            standing_on(&seat, &mut follow, &rows, 3),
            Standing::SittingOut(SittingOut::CannotStartMidSong)
        );
    }

    #[test]
    fn a_song_added_here_while_following_is_still_asked_of_the_host() {
        let seat = QueueSeat::holding(vec![7]);
        let mut follow = Follow::default();
        let mut rows = Vec::new();

        assert!(taken_up_at(
            &seat,
            &mut follow,
            &mut rows,
            held(&[1]),
            &cue(1)
        ));

        seat.queue.lock().push(9);

        let asked: Vec<u64> = added_here(&seat, &rows)
            .into_iter()
            .map(|song| song.row)
            .collect();

        assert_eq!(asked, vec![9]);
        assert_eq!(*seat.queue.lock(), vec![1_001]);
    }

    #[test]
    fn a_row_whose_file_moves_is_known_where_it_went_and_never_asked_of_the_host() {
        let seat = QueueSeat::holding(vec![7]);
        let mut follow = Follow::default();
        let mut rows = Vec::new();

        assert!(taken_up_at(
            &seat,
            &mut follow,
            &mut rows,
            held(&[1, 2]),
            &cue(1)
        ));

        let mut heard = seat.heard();

        seat.relocate(1_001, 5_001);
        seat.relocate(1_002, 5_002);

        assert!(
            added_here(&seat, &rows).is_empty(),
            "a row moved before the seat looked was taken for one added here"
        );

        followed_the_moves(&seat, &mut rows, &mut heard);

        assert_eq!(rows, vec![(5_001, 1), (5_002, 2)]);
        assert_eq!(heard.row, Some(5_001));
        assert!(added_here(&seat, &rows).is_empty());
        assert!(seat.asked_for.lock().is_empty());
        assert_eq!(*seat.queue.lock(), vec![5_001, 5_002]);
        assert_eq!(standing_on(&seat, &mut follow, &rows, 1), Standing::InStep);
    }

    fn copied(seat: Option<u8>, asked_of_a_guest: bool) -> Copied {
        Copied {
            seat: seat.map(|of| DeviceId([of; 16])),
            asked_of_a_guest,
        }
    }

    fn person(of: u8, name: &str, host: bool) -> PartyPerson {
        PartyPerson {
            member: DeviceId([of; 16]),
            name: name.to_owned(),
            host,
            me: false,
        }
    }

    #[test]
    fn a_copy_is_the_hosts_or_a_guests_named_only_where_the_room_names_it() {
        let people = [
            person(1, "Ada", false),
            person(2, "  ", false),
            person(4, "Host", true),
        ];

        assert_eq!(
            PartyCopy::served_by(copied(None, false), &people),
            PartyCopy::OfTheHost
        );
        assert_eq!(
            PartyCopy::served_by(copied(Some(4), false), &people),
            PartyCopy::OfTheHost
        );
        assert_eq!(
            PartyCopy::served_by(copied(Some(1), true), &people),
            PartyCopy::OfAGuest {
                name: Some("Ada".to_owned())
            }
        );

        for nameless in [2, 3] {
            assert_eq!(
                PartyCopy::served_by(copied(Some(nameless), true), &people),
                PartyCopy::OfAGuest { name: None }
            );
        }
    }

    #[test]
    fn a_copy_is_named_by_whose_it_is_once_the_party_has_changed_hands() {
        let handed_on = [person(1, "Ada", true), person(4, "Host", false)];
        let nobody_hosting = [person(1, "Ada", false), person(4, "Host", false)];

        assert_eq!(
            PartyCopy::served_by(copied(Some(4), false), &handed_on),
            PartyCopy::OfAGuest {
                name: Some("Host".to_owned())
            }
        );
        assert_eq!(
            PartyCopy::served_by(copied(Some(1), true), &handed_on),
            PartyCopy::OfTheHost
        );
        assert_eq!(
            PartyCopy::served_by(copied(Some(4), false), &nobody_hosting),
            PartyCopy::OfTheHost
        );
        assert_eq!(
            PartyCopy::served_by(copied(Some(1), true), &nobody_hosting),
            PartyCopy::OfAGuest {
                name: Some("Ada".to_owned())
            }
        );
    }

    #[test]
    fn a_host_names_a_row_whose_file_moves_by_the_stamp_the_party_first_knew() {
        let mut rows = Vec::new();

        named_as_first_told(&mut rows, &[(1, 5_001), (1, 5_001)]);
        named_as_first_told(&mut rows, &[(5_001, 6_001)]);

        assert_eq!(rows, vec![(6_001, 1)]);
        assert_eq!(as_the_party_knows(&rows, a_song(6_001)).row, 1);
        assert_eq!(as_the_party_knows(&rows, a_song(2)).row, 2);
    }

    #[test]
    fn a_guest_that_took_the_party_over_names_a_moved_row_by_the_old_hosts_row() {
        let mut rows = vec![(1_001, 1), (1_002, 2)];

        named_as_first_told(&mut rows, &[(1_001, 5_001), (3, 7_003)]);

        assert_eq!(rows, vec![(5_001, 1), (1_002, 2), (7_003, 3)]);
        assert_eq!(as_the_party_knows(&rows, a_song(5_001)).row, 1);
        assert_eq!(as_the_party_knows(&rows, a_song(1_002)).row, 2);
        assert_eq!(as_the_party_knows(&rows, a_song(7_003)).row, 3);
    }
}
