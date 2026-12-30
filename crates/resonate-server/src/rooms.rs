use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use parking_lot::Mutex;
use resonate_sync::{DeviceId, SpaceId, wire::Refusal};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::{
    guard::Source,
    hub::{RELAY_BACKLOG_BYTES_AT_MOST, relayed_weight},
};

pub const ROOM_BACKLOG_BYTES_AT_MOST: usize = 1024 * 1024;
pub const SEATS_BOUND_AT_MOST: usize = 1024;
pub const SEATS_BOUND_FROM_ONE_ADDRESS_AT_MOST: usize = 128;
const TURNED_OUT_AT_MOST: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomNotice {
    Heard { from: DeviceId, sealed: Vec<u8> },
    Relayed { from: DeviceId, datagram: Vec<u8> },
    Arrived(DeviceId),
    Left(DeviceId),
    Replaced,
    Ended,
}

struct Member {
    notices: UnboundedSender<RoomNotice>,
    session: u64,
    backlog: Arc<AtomicUsize>,
    relayed: Arc<AtomicUsize>,
    relaying: bool,
    opened_toward: BTreeSet<DeviceId>,
}

#[derive(Clone, Copy)]
struct BoundSeat {
    token: [u8; 32],
    from: Source,
}

struct Room {
    token: [u8; 32],
    host_token: [u8; 32],
    host: DeviceId,
    host_session: Option<u64>,
    host_away: Option<Absence>,
    members: BTreeMap<DeviceId, Member>,
    seats: BTreeMap<DeviceId, BoundSeat>,
    turned_out: BTreeSet<DeviceId>,
}

impl Room {
    fn may_bind_no_more_from(&self, from: Source) -> bool {
        self.seats.len() >= SEATS_BOUND_AT_MOST
            || self.seats.values().filter(|seat| seat.from == from).count()
                >= SEATS_BOUND_FROM_ONE_ADDRESS_AT_MOST
    }
}

#[derive(Default)]
struct Held {
    rooms: BTreeMap<SpaceId, Room>,
    sessions: u64,
}

#[derive(Default)]
pub struct Rooms {
    held: Mutex<Held>,
}

pub struct JoinedRoom {
    pub notices: UnboundedReceiver<RoomNotice>,
    pub session: u64,
    pub members: Vec<DeviceId>,
    pub host: DeviceId,
    pub backlog: Arc<AtomicUsize>,
    pub relayed: Arc<AtomicUsize>,
}

pub struct Asked<'a> {
    pub room: SpaceId,
    pub token: &'a [u8; 32],
    pub host_token: Option<&'a [u8; 32]>,
    pub member: DeviceId,
    pub seat: Option<&'a [u8; 32]>,
    pub from: Source,
}

#[derive(Debug)]
pub enum NotLetIn {
    Refused(Refusal),
    TurnedOut,
}

impl From<Refusal> for NotLetIn {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

pub struct RoomLimits {
    pub rooms: usize,
    pub members: usize,
}

impl Rooms {
    pub fn join(
        &self,
        asked: &Asked<'_>,
        limits: &RoomLimits,
        may_host: impl FnOnce() -> bool,
    ) -> Result<JoinedRoom, NotLetIn> {
        let mut held = self.held.lock();

        held.sessions += 1;

        let session = held.sessions;
        let rooms_held = held.rooms.len();

        let room = match held.rooms.entry(asked.room) {
            std::collections::btree_map::Entry::Occupied(found) => found.into_mut(),

            std::collections::btree_map::Entry::Vacant(free) => {
                let Some(host_token) = asked.host_token else {
                    return Err(Refusal::NoSuchRoom.into());
                };

                if !asked.room.may_be_made_by(host_token) {
                    return Err(Refusal::Token.into());
                }

                if rooms_held >= limits.rooms {
                    return Err(Refusal::Busy.into());
                }

                if !may_host() {
                    return Err(Refusal::TooFast.into());
                }
                free.insert(Room {
                    token: *asked.token,
                    host_token: *host_token,
                    host: asked.member,
                    host_session: None,
                    host_away: None,
                    members: BTreeMap::new(),
                    seats: BTreeMap::new(),
                    turned_out: BTreeSet::new(),
                })
            }
        };

        if room.token != *asked.token {
            return Err(Refusal::Token.into());
        }

        let hosting = match asked.host_token {
            Some(host_token) if room.host_token == *host_token => true,
            Some(_) => return Err(Refusal::Token.into()),
            None if asked.member == room.host => return Err(Refusal::Token.into()),
            None => false,
        };

        if !hosting {
            match (room.seats.get(&asked.member), asked.seat) {
                (Some(bound), Some(given)) if bound.token == *given => {}
                (Some(_), _) => return Err(Refusal::Token.into()),

                (None, _) if room.members.contains_key(&asked.member) => {
                    return Err(Refusal::Busy.into());
                }

                (None, Some(_)) if room.may_bind_no_more_from(asked.from) => {
                    return Err(Refusal::Busy.into());
                }

                (None, _) => {}
            }

            if room.turned_out.contains(&asked.member) {
                return Err(NotLetIn::TurnedOut);
            }
        }

        if !room.members.contains_key(&asked.member) && room.members.len() >= limits.members {
            return Err(Refusal::Busy.into());
        }

        if let (false, Some(seat)) = (hosting, asked.seat) {
            room.seats.entry(asked.member).or_insert(BoundSeat {
                token: *seat,
                from: asked.from,
            });
        }

        let (notices, received) = unbounded_channel();
        let backlog = Arc::new(AtomicUsize::new(0));
        let relayed = Arc::new(AtomicUsize::new(0));

        if let Some(replaced) = room.members.insert(
            asked.member,
            Member {
                notices,
                session,
                backlog: Arc::clone(&backlog),
                relayed: Arc::clone(&relayed),
                relaying: false,
                opened_toward: BTreeSet::new(),
            },
        ) {
            let _ = replaced.notices.send(RoomNotice::Replaced);
        }

        if hosting {
            room.host = asked.member;
            room.host_session = Some(session);
            room.host_away = None;
        }

        let members: Vec<DeviceId> = room
            .members
            .keys()
            .copied()
            .filter(|member| *member != asked.member)
            .collect();

        for other in &members {
            if let Some(other) = room.members.get(other) {
                let _ = other.notices.send(RoomNotice::Arrived(asked.member));
            }
        }

        Ok(JoinedRoom {
            notices: received,
            session,
            members,
            host: room.host,
            backlog,
            relayed,
        })
    }

    pub fn leave(&self, room: SpaceId, member: DeviceId, session: u64) -> Leaving {
        let mut held = self.held.lock();

        let Some(found) = held.rooms.get_mut(&room) else {
            return Leaving::Plainly;
        };

        if found
            .members
            .get(&member)
            .is_none_or(|present| present.session != session)
        {
            return Leaving::Plainly;
        }

        found.members.remove(&member);

        for other in found.members.values_mut() {
            other.opened_toward.remove(&member);

            let _ = other.notices.send(RoomNotice::Left(member));
        }

        let host_left = found.host_session == Some(session);

        if host_left {
            found.host_session = None;
            found.host_away = Some(Absence(session));
        }

        if found.members.is_empty() && found.host_session.is_none() {
            held.rooms.remove(&room);
            return Leaving::Plainly;
        }

        if host_left {
            Leaving::TheHostLeft(Absence(session))
        } else {
            Leaving::Plainly
        }
    }

    pub fn end_unless_the_host_came_back(&self, room: SpaceId, absence: Absence) -> bool {
        let mut held = self.held.lock();

        let Some(found) = held.rooms.get(&room) else {
            return false;
        };

        if found.host_away != Some(absence) {
            return false;
        }

        for member in found.members.values() {
            let _ = member.notices.send(RoomNotice::Ended);
        }

        held.rooms.remove(&room);

        true
    }

    pub fn end(&self, room: SpaceId, session: u64) {
        let mut held = self.held.lock();

        let Some(found) = held.rooms.get(&room) else {
            return;
        };

        if found.host_session != Some(session) {
            return;
        }

        for member in found.members.values() {
            let _ = member.notices.send(RoomNotice::Ended);
        }

        held.rooms.remove(&room);
    }

    pub fn say(
        &self,
        room: SpaceId,
        from: DeviceId,
        session: u64,
        to: Option<DeviceId>,
        sealed: &[u8],
    ) {
        let held = self.held.lock();
        let Some(found) = held.rooms.get(&room) else {
            return;
        };

        if found.host_session == Some(session) {
            match to {
                Some(to) => {
                    if let Some(member) = found.members.get(&to) {
                        told(member, from, sealed);
                    }
                }

                None => {
                    for (id, member) in &found.members {
                        if *id != from {
                            told(member, from, sealed);
                        }
                    }
                }
            }
        } else if let Some(host) = found.members.get(&found.host) {
            told(host, from, sealed);
        }
    }

    pub fn relaying(&self, room: SpaceId, member: DeviceId, session: u64) -> bool {
        let mut held = self.held.lock();

        let Some(present) = held
            .rooms
            .get_mut(&room)
            .and_then(|found| found.members.get_mut(&member))
            .filter(|present| present.session == session)
        else {
            return false;
        };

        present.relaying = true;
        true
    }

    pub fn relay(
        &self,
        room: SpaceId,
        from: DeviceId,
        session: u64,
        to: DeviceId,
        datagram: Vec<u8>,
    ) -> bool {
        let mut held = self.held.lock();

        let Some(found) = held.rooms.get_mut(&room) else {
            return false;
        };

        let from_the_host = found.host_session == Some(session);
        let between_guests = !from_the_host && to != found.host;
        let to_present = found.members.contains_key(&to);
        let Some(sender) = found
            .members
            .get_mut(&from)
            .filter(|present| present.session == session)
        else {
            return false;
        };

        if to == from {
            return false;
        }

        if between_guests && to_present {
            sender.opened_toward.insert(to);
        }

        let Some(target) = found.members.get(&to).filter(|target| target.relaying) else {
            return false;
        };

        if between_guests && !target.opened_toward.contains(&from) {
            return false;
        }

        let weight = relayed_weight(datagram.len());

        if target.relayed.load(Ordering::Relaxed) + weight > RELAY_BACKLOG_BYTES_AT_MOST {
            return false;
        }

        target.relayed.fetch_add(weight, Ordering::Relaxed);

        let sent = target
            .notices
            .send(RoomNotice::Relayed { from, datagram })
            .is_ok();

        if !sent {
            target.relayed.fetch_sub(weight, Ordering::Relaxed);
        }
        sent
    }

    pub fn kick(&self, room: SpaceId, session: u64, member: DeviceId) -> bool {
        let mut held = self.held.lock();

        let Some(found) = held.rooms.get_mut(&room) else {
            return false;
        };

        if found.host_session != Some(session) || member == found.host {
            return false;
        }

        let known = found.members.contains_key(&member) || found.seats.contains_key(&member);

        if known && found.turned_out.len() < TURNED_OUT_AT_MOST {
            found.turned_out.insert(member);
        }

        found
            .members
            .get(&member)
            .is_some_and(|kicked| kicked.notices.send(RoomNotice::Ended).is_ok())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Absence(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    Plainly,
    TheHostLeft(Absence),
}

fn told(member: &Member, from: DeviceId, sealed: &[u8]) {
    let held = member.backlog.load(Ordering::Relaxed);

    if held + sealed.len() > ROOM_BACKLOG_BYTES_AT_MOST {
        return;
    }

    member.backlog.fetch_add(sealed.len(), Ordering::Relaxed);

    let sent = member
        .notices
        .send(RoomNotice::Heard {
            from,
            sealed: sealed.to_vec(),
        })
        .is_ok();

    if !sent {
        member.backlog.fetch_sub(sealed.len(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::*;

    const ROOM: SpaceId = SpaceId([1; 16]);
    const HOST: DeviceId = DeviceId([2; 16]);
    const GUEST: DeviceId = DeviceId([3; 16]);
    const OTHER: DeviceId = DeviceId([4; 16]);
    const TOKEN: [u8; 32] = [5; 32];
    const HOST_TOKEN: [u8; 32] = [6; 32];
    const LIMITS: RoomLimits = RoomLimits {
        rooms: 2,
        members: 3,
    };

    fn from(last: u8) -> Source {
        Source::of(IpAddr::from([203, 0, 113, last]))
    }

    fn host(rooms: &Rooms) -> JoinedRoom {
        rooms
            .join(
                &Asked {
                    room: ROOM,
                    token: &TOKEN,
                    host_token: Some(&HOST_TOKEN),
                    member: HOST,
                    seat: None,
                    from: from(1),
                },
                &LIMITS,
                || true,
            )
            .expect("a room is made")
    }

    fn guest(rooms: &Rooms, member: DeviceId) -> Result<JoinedRoom, NotLetIn> {
        seated(rooms, member, None)
    }

    fn seated(
        rooms: &Rooms,
        member: DeviceId,
        seat: Option<&[u8; 32]>,
    ) -> Result<JoinedRoom, NotLetIn> {
        rooms.join(
            &Asked {
                room: ROOM,
                token: &TOKEN,
                host_token: None,
                member,
                seat,
                from: from(1),
            },
            &LIMITS,
            || true,
        )
    }

    #[test]
    fn a_guest_finds_no_room_until_its_host_made_it_and_a_wrong_token_is_turned_away() {
        let rooms = Rooms::default();

        assert!(matches!(
            guest(&rooms, GUEST),
            Err(NotLetIn::Refused(Refusal::NoSuchRoom))
        ));

        let _host = host(&rooms);
        let wrong = rooms.join(
            &Asked {
                room: ROOM,
                token: &[9; 32],
                host_token: None,
                member: GUEST,
                seat: None,
                from: from(1),
            },
            &LIMITS,
            || true,
        );
        let joined = guest(&rooms, GUEST).expect("the token fits");

        assert!(matches!(wrong, Err(NotLetIn::Refused(Refusal::Token))));
        assert_eq!(joined.members, [HOST]);
        assert_eq!(joined.host, HOST);
    }

    #[test]
    fn no_guest_can_claim_the_host_without_its_token() {
        let rooms = Rooms::default();
        let _host = host(&rooms);

        let forged = rooms.join(
            &Asked {
                room: ROOM,
                token: &TOKEN,
                host_token: Some(&TOKEN),
                member: GUEST,
                seat: None,
                from: from(1),
            },
            &LIMITS,
            || true,
        );

        assert!(matches!(forged, Err(NotLetIn::Refused(Refusal::Token))));
    }

    #[test]
    fn no_guest_can_take_the_hosts_seat_by_joining_under_its_id() {
        let rooms = Rooms::default();
        let mut hosting = host(&rooms);
        let _guest = guest(&rooms, GUEST).expect("a guest joins");
        let _arrived = hosting.notices.try_recv();

        let seated = guest(&rooms, HOST);

        assert!(matches!(seated, Err(NotLetIn::Refused(Refusal::Token))));
        assert!(hosting.notices.try_recv().is_err());
        assert!(matches!(
            rooms.leave(ROOM, HOST, hosting.session),
            Leaving::TheHostLeft(_)
        ));
        assert!(matches!(
            guest(&rooms, HOST),
            Err(NotLetIn::Refused(Refusal::Token))
        ));
    }

    #[test]
    fn no_guest_can_take_another_guests_place_by_joining_under_its_id() {
        let rooms = Rooms::default();
        let _hosting = host(&rooms);
        let mut victim = seated(&rooms, GUEST, Some(&[10; 32])).expect("a guest joins");

        let wrong = seated(&rooms, GUEST, Some(&[11; 32]));
        let none = guest(&rooms, GUEST);

        assert!(matches!(wrong, Err(NotLetIn::Refused(Refusal::Token))));
        assert!(matches!(none, Err(NotLetIn::Refused(Refusal::Token))));
        assert!(victim.notices.try_recv().is_err(), "the guest was replaced");
    }

    #[test]
    fn a_guests_place_stays_its_own_after_it_leaves_and_it_takes_it_back_with_its_secret() {
        let rooms = Rooms::default();
        let _hosting = host(&rooms);
        let first = seated(&rooms, GUEST, Some(&[10; 32])).expect("a guest joins");

        rooms.leave(ROOM, GUEST, first.session);

        let stranger = seated(&rooms, GUEST, Some(&[11; 32]));
        let back = seated(&rooms, GUEST, Some(&[10; 32]));

        assert!(matches!(stranger, Err(NotLetIn::Refused(Refusal::Token))));
        assert!(back.is_ok());
    }

    #[test]
    fn a_guest_connecting_again_with_its_secret_replaces_its_stale_session() {
        let rooms = Rooms::default();
        let _hosting = host(&rooms);
        let mut stale = seated(&rooms, GUEST, Some(&[10; 32])).expect("a guest joins");

        let _again = seated(&rooms, GUEST, Some(&[10; 32])).expect("back");

        assert_eq!(stale.notices.try_recv(), Ok(RoomNotice::Replaced));
    }

    #[test]
    fn a_guest_from_a_build_without_secrets_still_joins_and_comes_back() {
        let rooms = Rooms::default();
        let _hosting = host(&rooms);

        let first = guest(&rooms, GUEST).expect("a guest joins");

        rooms.leave(ROOM, GUEST, first.session);

        assert!(guest(&rooms, GUEST).is_ok());
    }

    #[test]
    fn a_guest_without_a_secret_cannot_be_replaced_while_its_session_is_live() {
        let rooms = Rooms::default();
        let _hosting = host(&rooms);
        let mut first = guest(&rooms, GUEST).expect("a guest joins");

        let second = guest(&rooms, GUEST);
        let with_a_secret = seated(&rooms, GUEST, Some(&[10; 32]));

        assert!(matches!(second, Err(NotLetIn::Refused(Refusal::Busy))));
        assert!(matches!(
            with_a_secret,
            Err(NotLetIn::Refused(Refusal::Busy))
        ));
        assert!(first.notices.try_recv().is_err(), "the guest was replaced");

        rooms.leave(ROOM, GUEST, first.session);

        assert!(guest(&rooms, GUEST).is_ok(), "an old build comes back");
    }

    #[test]
    fn a_refused_second_join_leaves_a_live_guest_without_a_secret_in_its_place() {
        let rooms = Rooms::default();
        let mut hosting = host(&rooms);
        let first = guest(&rooms, GUEST).expect("a guest joins");
        let _arrived = hosting.notices.try_recv();

        let _refused = guest(&rooms, GUEST);

        assert_eq!(rooms.leave(ROOM, GUEST, first.session), Leaving::Plainly);
        assert_eq!(hosting.notices.try_recv(), Ok(RoomNotice::Left(GUEST)));
    }

    fn a_seat_bound_from(rooms: &Rooms, index: usize, address: Source) -> Result<(), NotLetIn> {
        let mut member = [0; 16];

        member[..8].copy_from_slice(&u64::try_from(index + 1).expect("small").to_be_bytes());
        member[15] = 9;

        let joined = rooms.join(
            &Asked {
                room: ROOM,
                token: &TOKEN,
                host_token: None,
                member: DeviceId(member),
                seat: Some(&[12; 32]),
                from: address,
            },
            &LIMITS,
            || true,
        )?;

        rooms.leave(ROOM, DeviceId(member), joined.session);
        Ok(())
    }

    #[test]
    fn a_room_binds_only_so_many_places() {
        let rooms = Rooms::default();
        let _hosting = host(&rooms);

        for index in 0..SEATS_BOUND_AT_MOST {
            let address =
                u8::try_from(index / SEATS_BOUND_FROM_ONE_ADDRESS_AT_MOST).expect("a small number");

            a_seat_bound_from(&rooms, index, from(address)).expect("a place is bound");
        }

        assert!(matches!(
            a_seat_bound_from(&rooms, SEATS_BOUND_AT_MOST, from(200)),
            Err(NotLetIn::Refused(Refusal::Busy))
        ));
    }

    #[test]
    fn one_address_binds_only_its_share_of_a_rooms_places_and_keeps_those_it_holds() {
        let rooms = Rooms::default();
        let _hosting = host(&rooms);

        for index in 0..SEATS_BOUND_FROM_ONE_ADDRESS_AT_MOST {
            a_seat_bound_from(&rooms, index, from(1)).expect("a place is bound");
        }

        let past_its_share =
            a_seat_bound_from(&rooms, SEATS_BOUND_FROM_ONE_ADDRESS_AT_MOST, from(1));
        let coming_back = a_seat_bound_from(&rooms, 0, from(1));
        let another_address =
            a_seat_bound_from(&rooms, SEATS_BOUND_FROM_ONE_ADDRESS_AT_MOST, from(2));
        let host_back = rooms.join(
            &Asked {
                room: ROOM,
                token: &TOKEN,
                host_token: Some(&HOST_TOKEN),
                member: HOST,
                seat: Some(&[13; 32]),
                from: from(1),
            },
            &LIMITS,
            || true,
        );

        assert!(matches!(
            past_its_share,
            Err(NotLetIn::Refused(Refusal::Busy))
        ));
        assert!(coming_back.is_ok());
        assert!(another_address.is_ok());
        assert!(host_back.is_ok());
    }

    #[test]
    fn a_hosts_word_reaches_everyone_and_a_guests_only_the_host() {
        let rooms = Rooms::default();
        let mut hosting = host(&rooms);
        let mut one = guest(&rooms, GUEST).expect("joined");
        let mut other = guest(&rooms, OTHER).expect("joined");

        while hosting.notices.try_recv().is_ok() {}
        while one.notices.try_recv().is_ok() {}

        rooms.say(ROOM, HOST, hosting.session, None, &[1]);
        rooms.say(ROOM, GUEST, one.session, Some(OTHER), &[2]);

        assert_eq!(
            one.notices.try_recv(),
            Ok(RoomNotice::Heard {
                from: HOST,
                sealed: vec![1]
            })
        );
        assert_eq!(
            other.notices.try_recv(),
            Ok(RoomNotice::Heard {
                from: HOST,
                sealed: vec![1]
            })
        );
        assert!(other.notices.try_recv().is_err(), "a guest reached a guest");
        assert_eq!(
            hosting.notices.try_recv(),
            Ok(RoomNotice::Heard {
                from: GUEST,
                sealed: vec![2]
            })
        );
    }

    #[test]
    fn a_host_gone_may_come_back_and_a_room_left_without_one_ends() {
        let rooms = Rooms::default();
        let hosting = host(&rooms);
        let mut one = guest(&rooms, GUEST).expect("joined");

        let Leaving::TheHostLeft(first) = rooms.leave(ROOM, HOST, hosting.session) else {
            panic!("the host's leaving was not told");
        };

        let back = host(&rooms);

        assert!(!rooms.end_unless_the_host_came_back(ROOM, first));

        let Leaving::TheHostLeft(second) = rooms.leave(ROOM, HOST, back.session) else {
            panic!("the host's leaving was not told");
        };

        assert!(rooms.end_unless_the_host_came_back(ROOM, second));

        let mut ended = false;

        while let Ok(notice) = one.notices.try_recv() {
            ended |= notice == RoomNotice::Ended;
        }

        assert!(ended);
        assert!(matches!(
            guest(&rooms, GUEST),
            Err(NotLetIn::Refused(Refusal::NoSuchRoom))
        ));
    }

    #[test]
    fn a_host_gone_twice_is_waited_for_from_its_latest_leaving_not_its_first() {
        let rooms = Rooms::default();
        let hosting = host(&rooms);
        let mut one = guest(&rooms, GUEST).expect("joined");

        let Leaving::TheHostLeft(first) = rooms.leave(ROOM, HOST, hosting.session) else {
            panic!("the host's leaving was not told");
        };
        let back = host(&rooms);
        let Leaving::TheHostLeft(second) = rooms.leave(ROOM, HOST, back.session) else {
            panic!("the host's leaving was not told");
        };

        assert!(!rooms.end_unless_the_host_came_back(ROOM, first));
        assert!(
            !std::iter::from_fn(|| one.notices.try_recv().ok()).any(|n| n == RoomNotice::Ended)
        );
        assert!(rooms.end_unless_the_host_came_back(ROOM, second));
    }

    #[test]
    fn a_room_committed_to_its_host_is_made_by_that_host_alone_even_once_it_has_ended() {
        let rooms = Rooms::default();
        let committed = SpaceId::committed_to(&HOST_TOKEN);
        let knocking = |member, host_token| Asked {
            room: committed,
            token: &TOKEN,
            host_token,
            member,
            seat: None,
            from: from(1),
        };

        let stranger_first = rooms.join(&knocking(GUEST, Some(&TOKEN)), &LIMITS, || true);
        let hosting = rooms
            .join(&knocking(HOST, Some(&HOST_TOKEN)), &LIMITS, || true)
            .expect("the host makes the room");
        let _waiting = rooms
            .join(&knocking(OTHER, None), &LIMITS, || true)
            .expect("a guest joins");
        let Leaving::TheHostLeft(absence) = rooms.leave(committed, HOST, hosting.session) else {
            panic!("the host's leaving was not told");
        };

        assert!(rooms.end_unless_the_host_came_back(committed, absence));

        let stranger_after = rooms.join(&knocking(GUEST, Some(&TOKEN)), &LIMITS, || true);
        let host_back = rooms.join(&knocking(HOST, Some(&HOST_TOKEN)), &LIMITS, || true);

        assert!(matches!(
            stranger_first,
            Err(NotLetIn::Refused(Refusal::Token))
        ));
        assert!(matches!(
            stranger_after,
            Err(NotLetIn::Refused(Refusal::Token))
        ));
        assert!(host_back.is_ok());
    }

    #[test]
    fn a_full_room_and_a_full_server_turn_away_all_but_one_coming_back() {
        let rooms = Rooms::default();
        let _host = host(&rooms);
        let _one = seated(&rooms, GUEST, Some(&[10; 32])).expect("joined");
        let _other = guest(&rooms, OTHER).expect("joined");

        assert!(matches!(
            guest(&rooms, DeviceId([9; 16])),
            Err(NotLetIn::Refused(Refusal::Busy))
        ));
        assert!(
            seated(&rooms, GUEST, Some(&[10; 32])).is_ok(),
            "coming back takes no seat"
        );

        let full = RoomLimits {
            rooms: 1,
            members: 3,
        };
        let another = rooms.join(
            &Asked {
                room: SpaceId([8; 16]),
                token: &TOKEN,
                host_token: Some(&HOST_TOKEN),
                member: HOST,
                seat: None,
                from: from(1),
            },
            &full,
            || true,
        );

        assert!(matches!(another, Err(NotLetIn::Refused(Refusal::Busy))));
    }

    #[test]
    fn only_the_host_can_turn_a_guest_out_and_the_host_cannot_be() {
        let rooms = Rooms::default();
        let hosting = host(&rooms);
        let one = guest(&rooms, GUEST).expect("joined");
        let mut other = guest(&rooms, OTHER).expect("joined");

        assert!(!rooms.kick(ROOM, one.session, OTHER));
        assert!(!rooms.kick(ROOM, hosting.session, HOST));
        assert!(rooms.kick(ROOM, hosting.session, OTHER));

        let mut ended = false;

        while let Ok(notice) = other.notices.try_recv() {
            ended |= notice == RoomNotice::Ended;
        }

        assert!(ended);
    }

    #[test]
    fn a_guest_turned_out_is_told_so_each_time_it_comes_back() {
        let rooms = Rooms::default();
        let hosting = host(&rooms);
        let seat = [10; 32];

        let turned_out = seated(&rooms, GUEST, Some(&seat)).expect("joined");
        let stayed = guest(&rooms, OTHER).expect("joined");

        assert!(rooms.kick(ROOM, hosting.session, GUEST));

        let still_there = seated(&rooms, GUEST, Some(&seat));

        rooms.leave(ROOM, GUEST, turned_out.session);

        let back = seated(&rooms, GUEST, Some(&seat));
        let posing = seated(&rooms, GUEST, Some(&[11; 32]));

        assert!(matches!(still_there, Err(NotLetIn::TurnedOut)));
        assert!(matches!(back, Err(NotLetIn::TurnedOut)));
        assert!(matches!(posing, Err(NotLetIn::Refused(Refusal::Token))));

        rooms.leave(ROOM, OTHER, stayed.session);

        assert!(guest(&rooms, OTHER).is_ok(), "a guest left in comes back");
    }

    #[test]
    fn a_guest_turned_out_while_it_was_away_is_told_so_as_it_comes_back() {
        let rooms = Rooms::default();
        let hosting = host(&rooms);
        let seat = [10; 32];

        let away = seated(&rooms, GUEST, Some(&seat)).expect("joined");
        let seatless = guest(&rooms, OTHER).expect("joined");

        rooms.leave(ROOM, GUEST, away.session);
        rooms.leave(ROOM, OTHER, seatless.session);

        assert!(!rooms.kick(ROOM, hosting.session, GUEST));
        assert!(!rooms.kick(ROOM, hosting.session, OTHER));
        assert!(matches!(
            seated(&rooms, GUEST, Some(&seat)),
            Err(NotLetIn::TurnedOut)
        ));
        assert!(
            guest(&rooms, OTHER).is_ok(),
            "an id the room no longer holds is not barred"
        );
    }

    #[test]
    fn a_datagram_crosses_the_room_only_between_the_host_and_a_guest_that_reads_them() {
        let rooms = Rooms::default();
        let mut hosting = host(&rooms);
        let mut one = guest(&rooms, GUEST).expect("joined");
        let mut other = guest(&rooms, OTHER).expect("joined");

        while hosting.notices.try_recv().is_ok() {}
        while one.notices.try_recv().is_ok() {}

        let before_reading = rooms.relay(ROOM, HOST, hosting.session, GUEST, vec![1]);

        assert!(rooms.relaying(ROOM, GUEST, one.session));
        assert!(rooms.relaying(ROOM, OTHER, other.session));
        assert!(rooms.relaying(ROOM, HOST, hosting.session));
        assert!(!rooms.relaying(ROOM, GUEST, one.session + 100));

        let to_a_guest = rooms.relay(ROOM, HOST, hosting.session, GUEST, vec![2]);
        let guest_to_guest = rooms.relay(ROOM, GUEST, one.session, OTHER, vec![3]);
        let guest_to_host = rooms.relay(ROOM, GUEST, one.session, HOST, vec![4]);
        let forged = rooms.relay(ROOM, HOST, one.session, OTHER, vec![5]);

        assert!(!before_reading);
        assert!(to_a_guest);
        assert!(!guest_to_guest);
        assert!(guest_to_host);
        assert!(!forged);
        assert_eq!(
            one.notices.try_recv(),
            Ok(RoomNotice::Relayed {
                from: HOST,
                datagram: vec![2]
            })
        );
        assert!(other.notices.try_recv().is_err(), "a guest reached a guest");
        assert_eq!(
            hosting.notices.try_recv(),
            Ok(RoomNotice::Relayed {
                from: GUEST,
                datagram: vec![4]
            })
        );
    }

    #[test]
    fn a_datagram_crosses_between_two_guests_only_once_the_one_reached_has_sent_toward_the_other() {
        let rooms = Rooms::default();
        let mut hosting = host(&rooms);
        let mut one = guest(&rooms, GUEST).expect("joined");
        let mut other = guest(&rooms, OTHER).expect("joined");

        while hosting.notices.try_recv().is_ok() {}
        while one.notices.try_recv().is_ok() {}

        rooms.relaying(ROOM, GUEST, one.session);
        rooms.relaying(ROOM, OTHER, other.session);

        let unasked = rooms.relay(ROOM, GUEST, one.session, OTHER, vec![1]);
        let opened = rooms.relay(ROOM, OTHER, other.session, GUEST, Vec::new());
        let answered = rooms.relay(ROOM, GUEST, one.session, OTHER, vec![2]);
        let back = rooms.relay(ROOM, OTHER, other.session, GUEST, vec![3]);

        assert!(!unasked);
        assert!(opened, "the guest that had sent first is reached");
        assert!(answered);
        assert!(back);
        assert_eq!(
            other.notices.try_recv(),
            Ok(RoomNotice::Relayed {
                from: GUEST,
                datagram: vec![2]
            })
        );
        assert_eq!(
            one.notices.try_recv(),
            Ok(RoomNotice::Relayed {
                from: OTHER,
                datagram: Vec::new()
            })
        );

        rooms.leave(ROOM, OTHER, other.session);

        let again = guest(&rooms, OTHER).expect("back");

        rooms.relaying(ROOM, OTHER, again.session);

        assert!(
            !rooms.relay(ROOM, OTHER, again.session, GUEST, vec![4]),
            "what was opened toward a guest outlived its leaving"
        );
    }

    #[test]
    fn a_guest_who_reads_no_datagram_holds_a_bounded_backlog_of_them() {
        let rooms = Rooms::default();
        let hosting = host(&rooms);
        let one = guest(&rooms, GUEST).expect("joined");

        rooms.relaying(ROOM, GUEST, one.session);

        let fitting = RELAY_BACKLOG_BYTES_AT_MOST / relayed_weight(0);
        let taken = (0..fitting)
            .filter(|_| rooms.relay(ROOM, HOST, hosting.session, GUEST, Vec::new()))
            .count();

        assert_eq!(taken, fitting);
        assert!(!rooms.relay(ROOM, HOST, hosting.session, GUEST, Vec::new()));
        assert_eq!(
            one.relayed.load(Ordering::Relaxed),
            RELAY_BACKLOG_BYTES_AT_MOST
        );
    }

    #[test]
    fn a_guest_who_reads_nothing_costs_a_bounded_backlog() {
        let rooms = Rooms::default();
        let hosting = host(&rooms);
        let one = guest(&rooms, GUEST).expect("joined");

        rooms.say(
            ROOM,
            HOST,
            hosting.session,
            None,
            &vec![0; ROOM_BACKLOG_BYTES_AT_MOST],
        );
        rooms.say(ROOM, HOST, hosting.session, None, &[0]);

        assert_eq!(
            one.backlog.load(Ordering::Relaxed),
            ROOM_BACKLOG_BYTES_AT_MOST
        );
    }
}
