use std::{
    env, fs,
    io::{Read, Seek, SeekFrom},
    net::{Ipv4Addr, SocketAddr},
    ops::Range,
    path::PathBuf,
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use futures_util::StreamExt;
use parking_lot::Mutex;
use resonate_core::{FrameSpan, Frames, Recording};
use resonate_server::{Limits, Server, Store};
use resonate_sync::{
    DeviceId, Incoming, Outgoing, SpaceId, Token, connect,
    party::{
        A_READ_WAITS_AT_MOST, Going, HANDED_OVER_WITHIN, LARGEST_SONG_STREAMED,
        LINES_A_PERSON_SAYS_AT_MOST, Mine, Party, PartyChat, PartyCopy, PartyCut, PartyFetched,
        PartyFinder, PartyHanding, PartyNow, PartyOpened, PartyReach, PartyReaction, PartySeat,
        PartyServed, PartySettings, PartySong, PartyStreamed, PartyWantingASong,
        SERVED_ON_UNTIL_UNASKED_FOR, SeatHeard, SeatTakenUp, Standing, TIME_TOLD_EVERY,
    },
    to_the_web, web_address,
    wire::{FromServer, PROTOCOL_VERSION, Refusal, SpaceAsked, ToServer},
};
use rustls::RootCertStore;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
const AN_ENDED_PARTY_ANSWERS_WITHIN: Duration = Duration::from_secs(1);
const SEALED: [u8; 32] = [7; 32];

const ROOM: SpaceId = SpaceId([1; 16]);
const SPACE: SpaceId = SpaceId([2; 16]);

fn token(of: u8) -> Token {
    Token([of; 32])
}

fn device(of: u8) -> DeviceId {
    DeviceId([of; 16])
}

async fn hosted(limits: Limits) -> SocketAddr {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .expect("listening");
    let address = listener.local_addr().expect("an address");
    let server = Server::new(Store::in_memory().expect("a store"), limits);

    tokio::spawn(server.serve_web(listener, None));

    address
}

struct Link {
    outgoing: Outgoing,
    incoming: Incoming,
}

impl Link {
    async fn to(server: SocketAddr) -> Self {
        let address = web_address(&format!("ws://{server}/")).expect("an address");
        let tls = to_the_web(RootCertStore::empty()).expect("a configuration");

        let (outgoing, incoming) = connect(&address, &tls).await.expect("connected");

        Self { outgoing, incoming }
    }

    async fn say(&mut self, frame: ToServer) {
        self.outgoing
            .send(&frame.encoded())
            .await
            .expect("the frame went");
    }

    async fn heard(&mut self) -> Option<FromServer> {
        let heard = timeout(ANSWERS_WITHIN, self.incoming.read())
            .await
            .expect("the server answered in time");

        match heard {
            Ok(Some(bytes)) => Some(FromServer::decoded(&bytes).expect("a frame")),
            Ok(None) | Err(_) => None,
        }
    }

    async fn heard_past_presence(&mut self) -> Option<FromServer> {
        loop {
            match self.heard().await? {
                FromServer::RoomArrived { .. } | FromServer::RoomLeft { .. } => {}
                frame => return Some(frame),
            }
        }
    }
}

async fn in_the_room(server: SocketAddr, member: u8, host: Option<Token>) -> Link {
    seated_in_the_room(server, member, host, None).await
}

async fn seated_in_the_room(
    server: SocketAddr,
    member: u8,
    host: Option<Token>,
    seat: Option<Token>,
) -> Link {
    let mut link = Link::to(server).await;

    link.say(ToServer::Room {
        version: PROTOCOL_VERSION,
        room: ROOM,
        token: token(5),
        host,
        member: device(member),
        seat,
    })
    .await;

    link
}

async fn share_opened_as(server: SocketAddr, who: u8) -> Link {
    let mut link = Link::to(server).await;

    link.say(ToServer::Share {
        version: PROTOCOL_VERSION,
        space: SPACE,
        token: token(5),
        viewer: token(6).digest(),
        device: device(who),
        after: 0,
    })
    .await;

    assert!(matches!(
        link.heard().await,
        Some(FromServer::Welcome { .. })
    ));

    link
}

async fn share_opened(server: SocketAddr) -> Link {
    let mut link = Link::to(server).await;

    link.say(ToServer::Share {
        version: PROTOCOL_VERSION,
        space: SPACE,
        token: token(5),
        viewer: token(6).digest(),
        device: device(1),
        after: 0,
    })
    .await;

    assert!(matches!(
        link.heard().await,
        Some(FromServer::Welcome { .. })
    ));

    link
}

#[tokio::test]
async fn a_host_is_heard_by_every_guest_a_guest_by_the_host_alone_and_the_clock_answers() {
    let server = hosted(Limits::default()).await;

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(matches!(
        host.heard().await,
        Some(FromServer::RoomWelcome { members, host }) if members.is_empty() && host == device(1)
    ));

    let mut one = in_the_room(server, 2, None).await;

    assert!(matches!(
        one.heard().await,
        Some(FromServer::RoomWelcome { host, .. }) if host == device(1)
    ));

    let mut other = in_the_room(server, 3, None).await;

    assert!(matches!(
        other.heard().await,
        Some(FromServer::RoomWelcome { .. })
    ));

    host.say(ToServer::RoomSay {
        to: None,
        sealed: vec![1, 2, 3],
    })
    .await;

    let told = FromServer::RoomHeard {
        from: device(1),
        sealed: vec![1, 2, 3],
    };

    assert_eq!(one.heard_past_presence().await, Some(told.clone()));
    assert_eq!(other.heard_past_presence().await, Some(told));

    one.say(ToServer::RoomSay {
        to: Some(device(3)),
        sealed: vec![4],
    })
    .await;

    assert_eq!(
        host.heard_past_presence().await,
        Some(FromServer::RoomHeard {
            from: device(2),
            sealed: vec![4]
        })
    );

    other.say(ToServer::RoomPing { nonce: 11 }).await;

    assert!(
        matches!(
            other.heard_past_presence().await,
            Some(FromServer::RoomPong { nonce: 11, .. })
        ),
        "a guest's word to a guest reached it, or the clock did not answer"
    );
}

#[tokio::test]
async fn a_guest_cannot_take_another_guests_place_by_joining_under_its_id() {
    let server = hosted(Limits::default()).await;

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(host.heard().await.is_some());

    let mut victim = seated_in_the_room(server, 2, None, Some(token(20))).await;

    assert!(victim.heard().await.is_some());

    let mut thief = seated_in_the_room(server, 2, None, Some(token(21))).await;
    let mut unseated = in_the_room(server, 2, None).await;

    assert_eq!(
        thief.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );
    assert_eq!(
        unseated.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );

    victim.say(ToServer::RoomPing { nonce: 3 }).await;

    assert!(matches!(
        victim.heard_past_presence().await,
        Some(FromServer::RoomPong { nonce: 3, .. })
    ));

    victim
        .say(ToServer::RoomSay {
            to: None,
            sealed: vec![5],
        })
        .await;

    assert_eq!(
        host.heard_past_presence().await,
        Some(FromServer::RoomHeard {
            from: device(2),
            sealed: vec![5]
        })
    );

    let mut back = seated_in_the_room(server, 2, None, Some(token(20))).await;

    assert!(matches!(
        back.heard().await,
        Some(FromServer::RoomWelcome { .. })
    ));
}

#[tokio::test]
async fn a_guest_without_a_secret_of_its_own_still_joins_as_before() {
    let server = hosted(Limits::default()).await;

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(host.heard().await.is_some());

    let mut old = in_the_room(server, 2, None).await;

    assert!(matches!(
        old.heard().await,
        Some(FromServer::RoomWelcome { .. })
    ));
}

#[tokio::test]
async fn a_guest_without_a_secret_keeps_its_place_while_its_session_lives_and_gets_it_back_after() {
    let server = hosted(Limits::default()).await;

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(host.heard().await.is_some());

    let mut old = in_the_room(server, 2, None).await;

    assert!(matches!(
        old.heard().await,
        Some(FromServer::RoomWelcome { .. })
    ));

    let mut thief = in_the_room(server, 2, None).await;
    let mut thief_with_a_secret = seated_in_the_room(server, 2, None, Some(token(21))).await;

    assert_eq!(
        thief.heard().await,
        Some(FromServer::Refused(Refusal::Busy))
    );
    assert_eq!(
        thief_with_a_secret.heard().await,
        Some(FromServer::Refused(Refusal::Busy))
    );

    old.say(ToServer::RoomPing { nonce: 3 }).await;

    assert!(matches!(
        old.heard_past_presence().await,
        Some(FromServer::RoomPong { nonce: 3, .. })
    ));

    old.say(ToServer::Bye).await;
    drop(old);

    loop {
        match host.heard().await {
            Some(FromServer::RoomLeft { member }) if member == device(2) => break,
            Some(_) => {}
            None => panic!("the host stopped hearing before the guest left"),
        }
    }

    let mut back = in_the_room(server, 2, None).await;

    assert!(matches!(
        back.heard().await,
        Some(FromServer::RoomWelcome { .. })
    ));
}

#[tokio::test]
async fn a_guest_finds_no_room_before_its_host_and_a_wrong_token_is_turned_away() {
    let server = hosted(Limits::default()).await;

    let mut early = in_the_room(server, 2, None).await;

    assert_eq!(
        early.heard().await,
        Some(FromServer::Refused(Refusal::NoSuchRoom))
    );

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(matches!(
        host.heard().await,
        Some(FromServer::RoomWelcome { .. })
    ));

    let mut forged = in_the_room(server, 3, Some(token(8))).await;

    assert_eq!(
        forged.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );
}

#[tokio::test]
async fn a_room_ends_once_its_host_stays_gone_and_lasts_if_the_host_comes_back() {
    let server = hosted(Limits {
        host_back_within: Duration::from_millis(300),
        ..Limits::default()
    })
    .await;

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(host.heard().await.is_some());

    let mut guest = in_the_room(server, 2, None).await;

    assert!(guest.heard().await.is_some());

    host.say(ToServer::Bye).await;
    drop(host);

    let mut back = in_the_room(server, 1, Some(token(9))).await;

    assert!(back.heard().await.is_some());

    tokio::time::sleep(Duration::from_millis(500)).await;

    back.say(ToServer::RoomSay {
        to: None,
        sealed: vec![1],
    })
    .await;

    assert!(matches!(
        guest.heard_past_presence().await,
        Some(FromServer::RoomHeard { .. })
    ));

    back.say(ToServer::Bye).await;
    drop(back);

    assert_eq!(
        guest.heard_past_presence().await,
        Some(FromServer::RoomEnded)
    );
}

#[tokio::test]
async fn a_host_dropping_twice_is_waited_for_from_its_second_drop_not_its_first() {
    let grace = Duration::from_secs(2);
    let server = hosted(Limits {
        host_back_within: grace,
        ..Limits::default()
    })
    .await;
    let dropped = async |mut host: Link| {
        host.say(ToServer::Bye).await;
        while host.heard().await.is_some() {}
    };

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(host.heard().await.is_some());

    let mut guest = in_the_room(server, 2, None).await;

    assert!(guest.heard().await.is_some());

    dropped(host).await;

    let first_drop = Instant::now();
    let mut back = in_the_room(server, 1, Some(token(9))).await;

    assert!(back.heard().await.is_some());

    tokio::time::sleep(grace / 2).await;
    dropped(back).await;
    tokio::time::sleep_until((first_drop + grace + grace / 4).into()).await;

    let mut back_again = in_the_room(server, 1, Some(token(9))).await;

    assert!(back_again.heard().await.is_some());

    back_again
        .say(ToServer::RoomSay {
            to: None,
            sealed: vec![1],
        })
        .await;

    assert!(matches!(
        guest.heard_past_presence().await,
        Some(FromServer::RoomHeard { .. })
    ));
}

#[tokio::test]
async fn the_host_turns_a_guest_out_and_a_host_may_end_the_room_for_everyone() {
    let server = hosted(Limits::default()).await;

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(host.heard().await.is_some());

    let mut turned_out = in_the_room(server, 2, None).await;

    assert!(turned_out.heard().await.is_some());

    let mut stays = in_the_room(server, 3, None).await;

    assert!(stays.heard().await.is_some());

    host.say(ToServer::RoomKick { member: device(2) }).await;

    assert_eq!(
        turned_out.heard_past_presence().await,
        Some(FromServer::RoomEnded)
    );

    host.say(ToServer::Close {
        sealed: vec![0; 28],
    })
    .await;

    assert_eq!(
        stays.heard_past_presence().await,
        Some(FromServer::RoomEnded)
    );
}

#[tokio::test]
async fn a_guest_turned_out_is_answered_with_the_end_each_time_it_knocks_again() {
    let server = hosted(Limits::default()).await;

    let mut host = in_the_room(server, 1, Some(token(9))).await;

    assert!(host.heard().await.is_some());

    let mut turned_out = seated_in_the_room(server, 2, None, Some(token(7))).await;

    assert!(turned_out.heard().await.is_some());

    host.say(ToServer::RoomKick { member: device(2) }).await;

    assert_eq!(
        turned_out.heard_past_presence().await,
        Some(FromServer::RoomEnded)
    );

    for _ in 0..2 {
        let mut back = seated_in_the_room(server, 2, None, Some(token(7))).await;

        assert_eq!(back.heard().await, Some(FromServer::RoomEnded));
        assert_eq!(back.heard().await, None);
    }
}

#[tokio::test]
async fn a_viewer_reads_a_shared_space_and_can_write_nothing_to_it() {
    let server = hosted(Limits::default()).await;

    let mut editor = share_opened(server).await;

    editor
        .say(ToServer::Append {
            blobs: vec![SEALED.to_vec()],
        })
        .await;

    assert!(matches!(
        editor.heard().await,
        Some(FromServer::Records { .. } | FromServer::Appended { .. })
    ));

    let mut viewer = Link::to(server).await;

    viewer
        .say(ToServer::View {
            version: PROTOCOL_VERSION,
            space: SPACE,
            token: token(6),
            device: device(40),
            after: 0,
        })
        .await;

    assert!(matches!(
        viewer.heard().await,
        Some(FromServer::Welcome { head: 1, online, .. }) if online.is_empty()
    ));

    let Some(FromServer::Records { entries }) = viewer.heard().await else {
        panic!("a viewer was handed no records");
    };

    assert_eq!(entries[0].blob.as_deref(), Some(SEALED.as_slice()));
    assert_eq!(viewer.heard().await, None, "a view is one read, then over");

    let mut wrote_with_the_viewers_token = Link::to(server).await;

    wrote_with_the_viewers_token
        .say(ToServer::Hello {
            version: PROTOCOL_VERSION,
            space: SPACE,
            token: token(6),
            device: device(41),
            after: 0,
        })
        .await;

    assert_eq!(
        wrote_with_the_viewers_token.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );

    let mut stranger = Link::to(server).await;

    stranger
        .say(ToServer::View {
            version: PROTOCOL_VERSION,
            space: SPACE,
            token: token(7),
            device: device(42),
            after: 0,
        })
        .await;

    assert_eq!(
        stranger.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );
}

#[tokio::test]
async fn a_space_made_by_a_share_is_never_answered_to_a_hello_so_the_two_budgets_stay_apart() {
    let server = hosted(Limits::default()).await;

    let _editor = share_opened(server).await;
    let mut as_a_personal_space = Link::to(server).await;

    as_a_personal_space
        .say(ToServer::Hello {
            version: PROTOCOL_VERSION,
            space: SPACE,
            token: token(5),
            device: device(43),
            after: 0,
        })
        .await;

    let mut shared_again = share_opened_as(server, 44).await;

    shared_again
        .say(ToServer::Append {
            blobs: vec![SEALED.to_vec()],
        })
        .await;

    assert_eq!(
        as_a_personal_space.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );
    assert!(matches!(
        shared_again.heard().await,
        Some(FromServer::Records { .. } | FromServer::Appended { .. })
    ));
}

#[tokio::test]
async fn a_share_does_only_what_a_shared_list_needs_so_it_cannot_stand_in_for_a_personal_space() {
    let server = hosted(Limits::default()).await;
    let opened_as = |who: u8| ToServer::Share {
        version: PROTOCOL_VERSION,
        space: SPACE,
        token: token(5),
        viewer: token(6).digest(),
        device: device(who),
        after: 0,
    };

    let refused_after = async |who: u8, asked: ToServer| {
        let mut link = Link::to(server).await;

        link.say(opened_as(who)).await;

        assert!(matches!(
            link.heard().await,
            Some(FromServer::Welcome { online, .. }) if online.is_empty()
        ));

        link.say(asked).await;

        loop {
            match link.heard().await {
                Some(FromServer::Records { .. }) => {}
                heard => return heard,
            }
        }
    };

    let mut first = Link::to(server).await;

    first.say(opened_as(1)).await;

    assert!(matches!(
        first.heard().await,
        Some(FromServer::Welcome { .. })
    ));

    let mut second = Link::to(server).await;

    second.say(opened_as(2)).await;

    let second_welcomed = second.heard().await;

    second
        .say(ToServer::Append {
            blobs: vec![SEALED.to_vec()],
        })
        .await;

    let appended = second.heard().await;

    let relaying = refused_after(3, ToServer::Relaying).await;
    let punching = refused_after(
        4,
        ToServer::Punch {
            to: device(1),
            sealed: vec![1; 40],
        },
    )
    .await;
    let relayed = refused_after(
        5,
        ToServer::Relay {
            to: device(1),
            datagram: vec![1; 40],
        },
    )
    .await;

    first.say(ToServer::Bye).await;

    assert!(matches!(
        second_welcomed,
        Some(FromServer::Welcome { online, .. }) if online.is_empty()
    ));
    assert!(matches!(
        appended,
        Some(FromServer::Records { .. } | FromServer::Appended { .. })
    ));
    assert_eq!(relaying, Some(FromServer::Refused(Refusal::Shared)));
    assert_eq!(punching, Some(FromServer::Refused(Refusal::Shared)));
    assert_eq!(relayed, Some(FromServer::Refused(Refusal::Shared)));

    while let Some(heard) = first.heard().await {
        assert!(
            !matches!(heard, FromServer::Arrived { .. } | FromServer::Left { .. }),
            "a shared list's devices are never told of each other: {heard:?}"
        );
    }
}

#[tokio::test]
async fn a_view_link_cannot_claim_a_shared_list_before_its_owner_does() {
    let server = hosted(Limits::default()).await;
    let edit = resonate_sync::shared::Access::minted().expect("a key");
    let owner = edit.keys().expect("derived");
    let viewing = edit
        .viewing()
        .and_then(|view| view.keys())
        .expect("derived");
    let claimed_with = |token: Token, who: u8| ToServer::Share {
        version: PROTOCOL_VERSION,
        space: viewing.space,
        token,
        viewer: viewing.read_token.digest(),
        device: device(who),
        after: 0,
    };

    let mut with_the_read_token = Link::to(server).await;

    with_the_read_token
        .say(claimed_with(viewing.read_token.clone(), 40))
        .await;

    let mut with_a_token_of_its_own = Link::to(server).await;

    with_a_token_of_its_own
        .say(claimed_with(token(77), 41))
        .await;

    let mut the_owner = Link::to(server).await;

    the_owner
        .say(claimed_with(
            owner.write_token.expect("an editor writes"),
            1,
        ))
        .await;

    assert_eq!(
        with_the_read_token.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );
    assert_eq!(
        with_a_token_of_its_own.heard().await,
        Some(FromServer::Refused(Refusal::Token))
    );
    assert!(matches!(
        the_owner.heard().await,
        Some(FromServer::Welcome { .. })
    ));
}

#[tokio::test]
async fn a_closed_space_keeps_the_first_word_and_takes_no_more_and_tells_everyone() {
    let server = hosted(Limits::default()).await;

    let mut editor = share_opened(server).await;

    editor
        .say(ToServer::Close {
            sealed: SEALED.to_vec(),
        })
        .await;

    assert_eq!(
        editor.heard().await,
        Some(FromServer::Closed {
            sealed: SEALED.to_vec()
        })
    );

    editor
        .say(ToServer::Close {
            sealed: vec![9; 32],
        })
        .await;

    assert_eq!(
        editor.heard().await,
        Some(FromServer::Closed {
            sealed: SEALED.to_vec()
        }),
        "a later close replaced the first"
    );

    editor
        .say(ToServer::Append {
            blobs: vec![vec![1; 32]],
        })
        .await;

    assert_eq!(
        editor.heard().await,
        Some(FromServer::Closed {
            sealed: SEALED.to_vec()
        })
    );

    editor
        .say(ToServer::Compact {
            through: 1,
            parts: vec![vec![1; 32]],
        })
        .await;

    assert_eq!(
        editor.heard().await,
        Some(FromServer::Closed {
            sealed: SEALED.to_vec()
        })
    );

    let mut viewer = Link::to(server).await;

    viewer
        .say(ToServer::View {
            version: PROTOCOL_VERSION,
            space: SPACE,
            token: token(6),
            device: device(40),
            after: 0,
        })
        .await;

    assert!(matches!(
        viewer.heard().await,
        Some(FromServer::Welcome { head: 0, .. })
    ));
    assert_eq!(
        viewer.heard().await,
        Some(FromServer::Closed {
            sealed: SEALED.to_vec()
        })
    );
}

#[tokio::test]
async fn a_space_closed_again_tells_only_the_one_asking_not_every_device_once_more() {
    let server = hosted(Limits::default()).await;

    let mut first = share_opened_as(server, 1).await;
    let mut second = share_opened_as(server, 2).await;

    first
        .say(ToServer::Close {
            sealed: SEALED.to_vec(),
        })
        .await;

    let closed = FromServer::Closed {
        sealed: SEALED.to_vec(),
    };

    assert_eq!(first.heard().await, Some(closed.clone()));
    assert_eq!(second.heard().await, Some(closed.clone()));

    second
        .say(ToServer::Close {
            sealed: vec![9; 32],
        })
        .await;

    assert_eq!(second.heard().await, Some(closed));

    let told_again = timeout(Duration::from_millis(500), first.incoming.read()).await;

    assert!(told_again.is_err(), "the other device was told again");
}

#[tokio::test]
async fn heads_are_told_for_a_token_that_fits_and_kept_from_one_that_does_not() {
    let server = hosted(Limits::default()).await;

    let mut editor = share_opened(server).await;

    editor
        .say(ToServer::Append {
            blobs: vec![SEALED.to_vec()],
        })
        .await;

    assert!(editor.heard().await.is_some());

    let mut asking = Link::to(server).await;

    asking
        .say(ToServer::Heads {
            version: PROTOCOL_VERSION,
            asked: vec![
                SpaceAsked {
                    space: SPACE,
                    token: token(6),
                },
                SpaceAsked {
                    space: SpaceId([3; 16]),
                    token: token(6),
                },
            ],
        })
        .await;

    let Some(FromServer::Heads { heads }) = asking.heard().await else {
        panic!("no heads came back");
    };

    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].space, SPACE);
    assert_eq!(heads[0].head, 1);
    assert!(!heads[0].closed);

    let mut stranger = Link::to(server).await;

    stranger
        .say(ToServer::Heads {
            version: PROTOCOL_VERSION,
            asked: vec![SpaceAsked {
                space: SPACE,
                token: token(99),
            }],
        })
        .await;

    assert_eq!(
        stranger.heard().await,
        Some(FromServer::Heads { heads: Vec::new() })
    );
}

#[tokio::test]
async fn a_page_is_answered_beside_the_socket_and_holds_nothing_of_the_invitation() {
    let server = hosted(Limits::default()).await;

    let mut stream = TcpStream::connect(server).await.expect("connected");

    stream
        .write_all(b"GET /p/ HTTP/1.1\r\nHost: resonate.example\r\n\r\n")
        .await
        .expect("asked");

    let mut answer = Vec::new();

    timeout(ANSWERS_WITHIN, stream.read_to_end(&mut answer))
        .await
        .expect("answered in time")
        .expect("read");

    let answer = String::from_utf8(answer).expect("text");

    assert!(answer.starts_with("HTTP/1.1 200 OK"));
    assert!(answer.contains("resonate://party/"));

    let mut still_a_socket = in_the_room(server, 1, Some(token(9))).await;

    assert!(matches!(
        still_a_socket.heard().await,
        Some(FromServer::RoomWelcome { .. })
    ));
}

#[test]
fn a_store_of_before_shared_spaces_is_carried_forward_with_its_records() {
    let folder: PathBuf = env::temp_dir().join(format!(
        "resonate-together-{}-{}",
        process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos())
    ));

    fs::create_dir_all(&folder).expect("a scratch folder");

    let path = folder.join("store.sqlite");
    let digest = token(5).digest();

    {
        let earlier = rusqlite::Connection::open(&path).expect("a store of before");

        earlier
            .execute_batch(
                "CREATE TABLE spaces (
                    id BLOB PRIMARY KEY, token BLOB NOT NULL, created INTEGER NOT NULL,
                    touched INTEGER NOT NULL, bytes INTEGER NOT NULL DEFAULT 0,
                    head INTEGER NOT NULL DEFAULT 0, snapshot_through INTEGER NOT NULL DEFAULT 0
                 ) STRICT;
                 CREATE TABLE records (
                    space BLOB NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
                    seq INTEGER NOT NULL, device BLOB NOT NULL, blob BLOB NOT NULL,
                    digest BLOB, PRIMARY KEY (space, seq)
                 ) STRICT, WITHOUT ROWID;
                 CREATE TABLE snapshots (
                    space BLOB NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
                    part INTEGER NOT NULL, blob BLOB NOT NULL, PRIMARY KEY (space, part)
                 ) STRICT, WITHOUT ROWID;
                 PRAGMA user_version = 2;",
            )
            .expect("laid out");
        earlier
            .execute(
                "INSERT INTO spaces (id, token, created, touched, head) VALUES (?1, ?2, 1, 1, 1)",
                rusqlite::params![SPACE.0.as_slice(), digest.as_slice()],
            )
            .expect("a space");
    }

    let mut store = Store::open(&path).expect("carried forward");

    let heads = store
        .heads(
            &[SpaceAsked {
                space: SPACE,
                token: token(5),
            }],
            2,
        )
        .expect("read");

    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].head, 1);
    assert!(!heads[0].closed);
    assert_eq!(store.closed(SPACE).expect("read"), None);

    fs::remove_dir_all(&folder).ok();
}

fn party_settings(server: SocketAddr, name: &str) -> PartySettings {
    let began = std::time::Instant::now();

    PartySettings {
        server: format!("ws://{server}"),
        trusted: None,
        name: name.to_owned(),
        now_nanos: std::sync::Arc::new(move || {
            u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX)
        }),
        time_server: None,
    }
}

async fn until(what: &str, reached: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);

    while !reached() {
        assert!(tokio::time::Instant::now() < deadline, "{what}");

        tokio::time::sleep(Duration::from_millis(20)).await;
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

#[tokio::test(flavor = "multi_thread")]
async fn a_party_tells_its_guests_the_song_and_their_names_and_ends_with_its_host_turning_one_out()
{
    let server = hosted(Limits::default()).await;
    let host = Party::host(party_settings(server, "Host")).expect("the host starts");

    until("the host to reach the server", || {
        host.shown().reach == PartyReach::Here
    })
    .await;

    let now = PartyNow {
        song: Some(a_song(1)),
        next: vec![a_song(2)],
        playing: true,
        position_nanos: 5,
        anchor_nanos: 7,
        coarse: false,
    };

    host.tell(now.clone());

    let code = host.shown().code;
    let guest = Party::join(party_settings(server, "Guest"), &code).expect("the guest starts");

    until("the guest to hear the song", || {
        guest.shown().now.as_ref() == Some(&now)
    })
    .await;
    until("the host to learn the guest's name", || {
        host.shown().people.iter().any(|one| one.name == "Guest")
    })
    .await;
    until("the guest to learn the host's name", || {
        guest
            .shown()
            .people
            .iter()
            .any(|one| one.host && one.name == "Host")
    })
    .await;
    until("the guest's clock to be set", || {
        guest.to_server(1).is_some()
    })
    .await;

    guest.ask_for(a_song(9));
    until("the host to be asked for the song", || {
        host.shown().asked_for.len() == 1
    })
    .await;

    let member = guest.shown().me;

    host.turn_out(member);
    until("the guest to be told the party is over", || {
        guest.shown().reach == PartyReach::Ended
    })
    .await;
}

fn words_heard(party: &Party) -> Vec<(String, PartyChat)> {
    party
        .shown()
        .chat
        .into_iter()
        .map(|line| (line.name, line.chat))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn what_anyone_says_reaches_everyone_through_the_host_and_a_late_guest_hears_what_came_before()
 {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;
    let code = host.shown().code;

    let ada = Party::join(party_settings(server, "Ada"), &code).expect("Ada joins");
    let bo = Party::join(party_settings(server, "Bo"), &code).expect("Bo joins");

    until("everyone to be named to the host", || {
        let people = host.shown().people;
        people.iter().any(|one| one.name == "Ada") && people.iter().any(|one| one.name == "Bo")
    })
    .await;

    ada.say(PartyChat::Words("Turn it up".to_owned()));
    until("the host to hear Ada", || host.shown().chat.len() == 1).await;
    host.say(PartyChat::Reaction(PartyReaction::Fire));

    let heard = vec![
        ("Ada".to_owned(), PartyChat::Words("Turn it up".to_owned())),
        ("Host".to_owned(), PartyChat::Reaction(PartyReaction::Fire)),
    ];

    for (who, party) in [("the host", &host), ("Ada", &ada), ("Bo", &bo)] {
        until(&format!("{who} to hear both lines"), || {
            words_heard(party) == heard
        })
        .await;
    }

    let late = Party::join(party_settings(server, "Cy"), &code).expect("Cy joins");

    until("the late guest to hear what came before", || {
        words_heard(&late) == heard
    })
    .await;

    let ids: Vec<u64> = host.shown().chat.iter().map(|line| line.id).collect();

    assert_eq!(
        late.shown()
            .chat
            .iter()
            .map(|line| line.id)
            .collect::<Vec<_>>(),
        ids
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_saying_more_than_its_share_is_heard_only_as_far_as_its_share() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;

    let guest =
        Party::join(party_settings(server, "Guest"), &host.shown().code).expect("the guest joins");

    until("the guest to arrive", || {
        guest.shown().reach == PartyReach::Here && host.shown().people.len() == 2
    })
    .await;

    for said in 0..LINES_A_PERSON_SAYS_AT_MOST + 5 {
        guest.say(PartyChat::Words(said.to_string()));
    }

    until("the guest's share to reach the host", || {
        host.shown().chat.len() == LINES_A_PERSON_SAYS_AT_MOST
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;

    assert_eq!(host.shown().chat.len(), LINES_A_PERSON_SAYS_AT_MOST);

    until("the guest to hear its share back", || {
        guest.shown().chat.len() == LINES_A_PERSON_SAYS_AT_MOST
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_asking_for_more_than_its_share_of_songs_crowds_nobody_else_out() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;

    let guest =
        Party::join(party_settings(server, "Guest"), &host.shown().code).expect("the guest joins");
    let other =
        Party::join(party_settings(server, "Other"), &host.shown().code).expect("another joins");

    until("the guests to arrive", || {
        guest.shown().reach == PartyReach::Here
            && other.shown().reach == PartyReach::Here
            && host.shown().people.len() == 3
    })
    .await;

    for row in 0..20 {
        guest.ask_for(a_song(row));
    }

    guest.say(PartyChat::Words("asked".to_owned()));
    until("every ask to have reached the host", || {
        !host.shown().chat.is_empty()
    })
    .await;

    let kept = host.shown().asked_for.len();

    other.ask_for(a_song(21));
    until("another guest's ask to be kept", || {
        host.shown().asked_for.len() == kept + 1
    })
    .await;

    assert_eq!(kept, 16);
}

async fn a_door_held_shut_until(server: SocketAddr, open: Arc<AtomicBool>) -> SocketAddr {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .expect("listening");
    let address = listener.local_addr().expect("an address");

    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let open = Arc::clone(&open);

            tokio::spawn(async move {
                while !open.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }

                if let Ok(mut upstream) = TcpStream::connect(server).await {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                }
            });
        }
    });

    address
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_arriving_before_its_host_has_made_the_room_is_let_in_once_the_host_has() {
    let server = hosted(Limits::default()).await;
    let open = Arc::new(AtomicBool::new(false));

    let door = a_door_held_shut_until(server, Arc::clone(&open)).await;

    let host = Party::host(party_settings(door, "Host")).expect("the host starts");
    let guest =
        Party::join(party_settings(server, "Guest"), &host.shown().code).expect("the guest starts");

    until("the guest to be told the room is not there yet", || {
        guest.shown().reach != PartyReach::Connecting
    })
    .await;

    let before_the_host = guest.shown().reach;

    open.store(true, Ordering::Release);

    assert_eq!(before_the_host, PartyReach::Reconnecting);

    until(
        "the guest to be let in once the host has made the room",
        || guest.shown().reach == PartyReach::Here,
    )
    .await;

    assert_eq!(host.shown().reach, PartyReach::Here);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_is_at_a_party_nobody_began() {
    let server = hosted(Limits::default()).await;
    let key = resonate_sync::party::PartyKey::hosted_by(&resonate_sync::Token([7; 32]))
        .expect("a key is minted");

    let guest = Party::join(party_settings(server, ""), &key.code()).expect("the guest starts");

    until("the guest to be told there is no such party", || {
        guest.shown().reach == PartyReach::NoSuchParty
    })
    .await;
}

struct Doorman {
    address: SocketAddr,
    server: SocketAddr,
    closing: Arc<AtomicU32>,
    serving: Option<JoinHandle<()>>,
}

impl Doorman {
    async fn before(server: SocketAddr, clean_closes: u32) -> Self {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .await
            .expect("listening");
        let address = listener.local_addr().expect("an address");
        let closing = Arc::new(AtomicU32::new(clean_closes));

        let serving = tokio::spawn(Self::serve(listener, server, Arc::clone(&closing)));

        Self {
            address,
            server,
            closing,
            serving: Some(serving),
        }
    }

    async fn serve(listener: TcpListener, server: SocketAddr, closing: Arc<AtomicU32>) {
        let mut links = JoinSet::new();

        while let Ok((client, _)) = listener.accept().await {
            let closes_cleanly = closing
                .try_update(Ordering::AcqRel, Ordering::Acquire, |left| {
                    left.checked_sub(1)
                })
                .is_ok();
            if closes_cleanly {
                links.spawn(async move {
                    if let Ok(mut socket) = tokio_tungstenite::accept_async(client).await {
                        let _ = timeout(ANSWERS_WITHIN, socket.next()).await;
                        let _ = socket.close(None).await;
                        let _ = timeout(ANSWERS_WITHIN, async {
                            while socket.next().await.is_some() {}
                        })
                        .await;
                    }
                });
            } else {
                links.spawn(async move {
                    let mut client = client;

                    if let Ok(mut upstream) = TcpStream::connect(server).await {
                        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                    }
                });
            }
        }
    }

    async fn go_away(&mut self) {
        if let Some(serving) = self.serving.take() {
            serving.abort();

            let _ = serving.await;
        }
    }

    async fn come_back(&mut self) {
        let listener = TcpListener::bind(self.address)
            .await
            .expect("listening again");

        self.serving = Some(tokio::spawn(Self::serve(
            listener,
            self.server,
            Arc::clone(&self.closing),
        )));
    }
}

async fn a_party_in_the_room(server: SocketAddr) -> Party {
    let host = Party::host(party_settings(server, "Host")).expect("the host starts");

    until("the host to reach the server", || {
        host.shown().reach == PartyReach::Here
    })
    .await;

    host
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guests_request_made_while_it_reconnects_reaches_the_host_once_it_is_back() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;
    let mut door = Doorman::before(server, 0).await;

    let guest = Party::join(party_settings(door.address, "Guest"), &host.shown().code)
        .expect("the guest starts");

    until("the guest to reach the party", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;

    door.go_away().await;
    until("the guest to find itself cut off", || {
        guest.shown().reach == PartyReach::Reconnecting
    })
    .await;
    guest.ask_for(a_song(9));
    door.come_back().await;

    until("the request to reach the host", || {
        host.shown().asked_for.len() == 1
    })
    .await;

    assert_eq!(host.shown().asked_for[0].song, a_song(9));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_turned_out_while_it_was_cut_off_reads_the_party_as_over_once_it_is_back() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;
    let mut door = Doorman::before(server, 0).await;

    let guest = Party::join(party_settings(door.address, "Guest"), &host.shown().code)
        .expect("the guest starts");

    until("the host to see the guest", || {
        host.shown().people.len() == 2
    })
    .await;

    door.go_away().await;
    until("the host to see the guest gone", || {
        host.shown().people.len() == 1
    })
    .await;
    host.turn_out(guest.shown().me);
    door.come_back().await;

    until("the guest to read the party as over", || {
        guest.shown().reach == PartyReach::Ended
    })
    .await;

    assert_eq!(host.shown().people.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hosts_turn_out_made_while_it_reconnects_reaches_the_room_once_it_is_back() {
    let server = hosted(Limits::default()).await;
    let mut door = Doorman::before(server, 0).await;

    let host = Party::host(party_settings(door.address, "Host")).expect("the host starts");

    until("the host to reach the server", || {
        host.shown().reach == PartyReach::Here
    })
    .await;

    let guest =
        Party::join(party_settings(server, "Guest"), &host.shown().code).expect("the guest starts");

    until("the host to see the guest", || {
        host.shown().people.len() == 2
    })
    .await;

    door.go_away().await;
    until("the host to find itself cut off", || {
        host.shown().reach == PartyReach::Reconnecting
    })
    .await;
    host.turn_out(guest.shown().me);
    door.come_back().await;

    until("the guest to be turned out", || {
        guest.shown().reach == PartyReach::Ended
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_pressed_twice_while_its_search_runs_is_claimed_once_and_free_again_once_dropped()
{
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;

    let guest =
        Party::join(party_settings(server, "Guest"), &host.shown().code).expect("the guest starts");

    until("the guest to reach the party", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;
    guest.ask_for(a_song(8));
    until("the request to reach the host", || {
        host.shown().asked_for.len() == 1
    })
    .await;

    let request = host.shown().asked_for[0].clone();

    let first = host.claim_a_request(&request);
    let second = host.claim_a_request(&request);

    assert!(first.is_some());
    assert!(second.is_none());

    drop(first);

    let again = host.claim_a_request(&request);

    assert!(again.is_some());

    host.take_a_request(request);

    assert!(host.shown().asked_for.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_dismissed_is_the_one_named_whatever_else_has_come_and_gone() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;

    let guest =
        Party::join(party_settings(server, "Guest"), &host.shown().code).expect("the guest starts");

    until("the guest to reach the party", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;

    guest.ask_for(a_song(8));
    guest.ask_for(a_song(9));
    until("both requests to reach the host", || {
        host.shown().asked_for.len() == 2
    })
    .await;

    let second: PartyWantingASong = host.shown().asked_for[1].clone();
    let first: PartyWantingASong = host.shown().asked_for[0].clone();

    host.take_a_request(first.clone());
    host.take_a_request(first);
    until("the first request to go", || {
        host.shown().asked_for.len() == 1
    })
    .await;

    assert_eq!(host.shown().asked_for, [second]);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_clean_close_before_the_welcome_is_a_connection_lost_and_not_a_server_too_old() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;
    let door = Doorman::before(server, 1).await;

    let guest = Party::join(party_settings(door.address, "Guest"), &host.shown().code)
        .expect("the guest starts");

    until("the guest to reach the party past the close", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_closes_every_connection_before_the_welcome_reads_as_too_old() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;
    let door = Doorman::before(server, u32::MAX).await;

    let guest = Party::join(party_settings(door.address, "Guest"), &host.shown().code)
        .expect("the guest starts");

    until("the guest to read the server as too old", || {
        guest.shown().reach == PartyReach::ServerTooOld
    })
    .await;
}

type TakenUp = (Vec<u64>, u64, bool);

#[derive(Clone, Default)]
struct Told {
    taken_up: Arc<Mutex<Vec<TakenUp>>>,
    kept_ahead: Arc<Mutex<Vec<Vec<u64>>>>,
    paused: Arc<AtomicBool>,
    put_back: Arc<AtomicBool>,
}

type Songs = Arc<Vec<(u64, Arc<dyn PartyServed>)>>;

struct FakeSeat {
    now_nanos: Arc<dyn Fn() -> u64 + Send + Sync>,
    told: Told,
    hosting: bool,
    row: Arc<Mutex<Option<u64>>>,
    next: Arc<Mutex<Vec<u64>>>,
    moves: Arc<Mutex<Vec<(u64, u64)>>>,
    songs: Songs,
    began: u64,
}

impl PartySeat for FakeSeat {
    type Row = u64;

    fn heard(&self) -> SeatHeard {
        let at = (self.now_nanos)();
        let row = *self.row.lock();
        let paused = self.told.paused.load(Ordering::Acquire);

        let mine = match (row, paused) {
            (None, _) => Mine::Stopped,
            (Some(_), true) => Mine::Paused,
            (Some(_), false) => Mine::Playing,
        };

        SeatHeard {
            mine,
            row,
            position_nanos: row.map(|_| at.saturating_sub(self.began)),
            at_nanos: at,
            coarse: false,
        }
    }

    fn stamp_of(&self, row: &u64) -> u64 {
        row + 1_000
    }

    fn songs_up_next(&self) -> (Option<PartySong>, Vec<PartySong>) {
        if self.hosting {
            return (
                self.row.lock().map(a_song),
                self.next.lock().iter().copied().map(a_song).collect(),
            );
        }

        let ahead = self
            .told
            .kept_ahead
            .lock()
            .last()
            .cloned()
            .unwrap_or_default();
        (
            self.row.lock().map(a_song),
            ahead.iter().map(|row| a_song(self.stamp_of(row))).collect(),
        )
    }

    fn moved(&self) -> Vec<(u64, u64)> {
        std::mem::take(&mut *self.moves.lock())
    }

    fn added_here(&self, _known: &[u64]) -> Vec<PartySong> {
        Vec::new()
    }

    fn take_up(&self, rows: &[u64], position: u64, _at: u64, sounding: bool) -> SeatTakenUp {
        self.told
            .taken_up
            .lock()
            .push((rows.to_vec(), position, sounding));
        *self.row.lock() = rows.first().map(|row| row + 1_000);
        SeatTakenUp::InStep
    }

    fn keep_ahead(&self, rows: &[u64]) -> bool {
        self.told.kept_ahead.lock().push(rows.to_vec());
        true
    }

    fn nudge(&self, _position: u64, _at: u64) {}

    fn seek(&self, _to: u64) {}

    fn pause(&self) {
        self.told.paused.store(true, Ordering::Release);
    }

    fn play(&self) {
        self.told.paused.store(false, Ordering::Release);
    }

    fn put_back(&self) {
        self.told.put_back.store(true, Ordering::Release);
    }

    fn served(&self, row: u64) -> Option<Arc<dyn PartyServed>> {
        self.songs
            .iter()
            .find(|(held, _)| *held == row)
            .map(|(_, song)| Arc::clone(song))
    }
}

struct HeldOnly(u64);

impl PartyFinder for HeldOnly {
    type Row = u64;

    fn found(&self, song: &PartySong) -> Option<u64> {
        (song.row <= self.0).then_some(song.row)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_takes_up_what_the_host_plays_as_far_as_it_holds_and_puts_its_queue_back_on_leaving()
 {
    let server = hosted(Limits::default()).await;
    let host_settings = party_settings(server, "Host");
    let host_now = Arc::clone(&host_settings.now_nanos);
    let host = Party::host(host_settings).expect("the host starts");
    let code = host.shown().code;
    let host_told = Told::default();

    let host_seat = FakeSeat {
        began: host_now(),
        now_nanos: host_now,
        told: host_told,
        hosting: true,
        row: Arc::new(Mutex::new(Some(1))),
        next: Arc::new(Mutex::new(vec![2])),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let _hosted = Going::begin(host, host_seat, Arc::new(HeldOnly(2))).expect("the host's seat");

    let guest_settings = party_settings(server, "Guest");
    let guest_now = Arc::clone(&guest_settings.now_nanos);
    let told = Told::default();

    let guest_seat = FakeSeat {
        began: guest_now(),
        now_nanos: guest_now,
        told: told.clone(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::new(Mutex::new(vec![2])),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let guest = Party::join(guest_settings, &code).expect("the guest joins");

    let mut going =
        Going::begin(guest, guest_seat, Arc::new(HeldOnly(1))).expect("the guest's seat");

    until("the guest to take the song up", || {
        !told.taken_up.lock().is_empty()
    })
    .await;

    {
        let taken = told.taken_up.lock();

        assert_eq!(taken[0].0, vec![1], "a next song it lacks stops the run");
        assert!(taken[0].2);
    }

    until("the guest to stand in step", || {
        going.followed().standing == Standing::InStep
    })
    .await;

    going.leave();

    assert!(told.put_back.load(Ordering::Acquire));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_holding_nothing_sits_out_and_is_not_moved() {
    let server = hosted(Limits::default()).await;
    let host_settings = party_settings(server, "Host");
    let host_now = Arc::clone(&host_settings.now_nanos);
    let host = Party::host(host_settings).expect("the host starts");
    let code = host.shown().code;
    let host_seat = FakeSeat {
        began: host_now(),
        now_nanos: host_now,
        told: Told::default(),
        hosting: true,
        row: Arc::new(Mutex::new(Some(1))),
        next: Arc::new(Mutex::new(vec![2])),
        moves: Arc::default(),
        songs: Songs::default(),
    };

    let _hosted = Going::begin(host, host_seat, Arc::new(HeldOnly(2))).expect("the host's seat");

    let guest_settings = party_settings(server, "Guest");
    let guest_now = Arc::clone(&guest_settings.now_nanos);
    let told = Told::default();

    let guest_seat = FakeSeat {
        began: guest_now(),
        now_nanos: guest_now,
        told: told.clone(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::new(Mutex::new(vec![2])),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let guest = Party::join(guest_settings, &code).expect("the guest joins");

    let going = Going::begin(guest, guest_seat, Arc::new(HeldOnly(0))).expect("the guest's seat");

    until("the guest to sit the song out", || {
        matches!(going.followed().standing, Standing::SittingOut(_))
    })
    .await;

    assert!(told.taken_up.lock().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guests_queue_is_kept_current_as_the_host_edits_past_the_songs_found_ahead() {
    let server = hosted(Limits::default()).await;
    let host_settings = party_settings(server, "Host");
    let host_now = Arc::clone(&host_settings.now_nanos);
    let host = Party::host(host_settings).expect("the host starts");
    let code = host.shown().code;
    let host_next = Arc::new(Mutex::new(vec![2, 3]));

    let host_seat = FakeSeat {
        began: host_now(),
        now_nanos: host_now,
        told: Told::default(),
        hosting: true,
        row: Arc::new(Mutex::new(Some(1))),
        next: Arc::clone(&host_next),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let _hosted = Going::begin(host, host_seat, Arc::new(HeldOnly(9))).expect("the host's seat");

    let guest_settings = party_settings(server, "Guest");
    let guest_now = Arc::clone(&guest_settings.now_nanos);
    let told = Told::default();

    let guest_seat = FakeSeat {
        began: guest_now(),
        now_nanos: guest_now,
        told: told.clone(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::new(Mutex::new(Vec::new())),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let guest = Party::join(guest_settings, &code).expect("the guest joins");

    let _going = Going::begin(guest, guest_seat, Arc::new(HeldOnly(9))).expect("the guest's seat");

    until("the guest to take the queue up", || {
        !told.taken_up.lock().is_empty()
    })
    .await;

    assert_eq!(told.taken_up.lock()[0].0, vec![1, 2, 3]);

    *host_next.lock() = vec![2, 3, 4, 5];
    until("the guest to be given the song the host added", || {
        !told.kept_ahead.lock().is_empty()
    })
    .await;

    assert_eq!(told.kept_ahead.lock()[0], vec![2, 3, 4]);

    *host_next.lock() = vec![2, 4, 5];
    until(
        "the guest to be given the queue without the song the host took out",
        || told.kept_ahead.lock().len() == 2,
    )
    .await;

    assert_eq!(told.kept_ahead.lock()[1], vec![2, 4, 5]);

    let taken = told.taken_up.lock().clone();

    assert_eq!(
        taken.len(),
        1,
        "the song playing was never taken up again: {taken:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_whose_song_moves_goes_on_naming_it_as_the_party_knows_it_and_no_guest_takes_it_up_again()
 {
    let server = hosted(Limits::default()).await;
    let host_row = Arc::new(Mutex::new(Some(1)));
    let host_moves = Arc::new(Mutex::new(Vec::new()));
    let host_settings = party_settings(server, "Host");
    let host_now = Arc::clone(&host_settings.now_nanos);
    let host = Party::host(host_settings).expect("the host starts");
    let code = host.shown().code;

    let host_seat = FakeSeat {
        began: host_now(),
        now_nanos: Arc::clone(&host_now),
        told: Told::default(),
        hosting: true,
        row: Arc::clone(&host_row),
        next: Arc::new(Mutex::new(vec![2])),
        moves: Arc::clone(&host_moves),
        songs: Songs::default(),
    };
    let hosted = Going::begin(host, host_seat, Arc::new(HeldOnly(9_999))).expect("the host's seat");

    let guest_settings = party_settings(server, "Guest");
    let guest_now = Arc::clone(&guest_settings.now_nanos);
    let told = Told::default();

    let guest_seat = FakeSeat {
        began: guest_now(),
        now_nanos: guest_now,
        told: told.clone(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::new(Mutex::new(Vec::new())),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let guest = Party::join(guest_settings, &code).expect("the guest joins");

    let going =
        Going::begin(guest, guest_seat, Arc::new(HeldOnly(9_999))).expect("the guest's seat");

    until("the guest to stand in step", || {
        going.followed().standing == Standing::InStep
    })
    .await;

    host_moves.lock().push((1, 5_001));
    *host_row.lock() = Some(5_001);
    until("the host to take the move", || host_moves.lock().is_empty()).await;

    let moved_by = hosted
        .party()
        .to_server(host_now())
        .expect("the host reads the party's clock");

    until("the guest to hear the host after the move", || {
        going
            .shown()
            .now
            .is_some_and(|now| now.anchor_nanos > moved_by)
    })
    .await;

    let heard = going.shown().now.expect("the guest heard the host");

    tokio::time::sleep(Duration::from_secs(1)).await;

    assert_eq!(heard.song.map(|song| song.row), Some(1));
    assert_eq!(going.followed().standing, Standing::InStep);

    let taken = told.taken_up.lock().clone();

    assert_eq!(
        taken.len(),
        1,
        "the song whose file moved was taken up again: {taken:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_clock_of_two_seats_on_the_live_path_agrees_within_what_is_recorded() {
    let Ok(server) = env::var("RESONATE_PARTY_SERVER") else {
        return;
    };
    let began = Instant::now();
    let now: Arc<dyn Fn() -> u64 + Send + Sync> =
        Arc::new(move || u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX));

    let settings = |name: &str| PartySettings {
        server: server.clone(),
        trusted: None,
        name: name.to_owned(),
        now_nanos: Arc::clone(&now),
        time_server: None,
    };
    let host = Party::host(settings("Host")).expect("the host starts");

    let guest = Party::join(settings("Guest"), &host.shown().code).expect("the guest joins");
    let measured_for = Duration::from_secs(
        env::var("RESONATE_PARTY_SECONDS")
            .ok()
            .and_then(|seconds| seconds.parse().ok())
            .unwrap_or(30),
    );

    until("both clocks to be set", || {
        host.to_server(0).is_some() && guest.to_server(0).is_some()
    })
    .await;

    let mut most_apart = 0_u64;
    let mut sum = 0_u128;
    let mut samples = 0_u128;
    let end = Instant::now() + measured_for;

    while Instant::now() < end {
        let here = now();
        let apart = host
            .to_server(here)
            .expect("the host has a clock")
            .abs_diff(guest.to_server(here).expect("the guest has a clock"));

        most_apart = most_apart.max(apart);
        sum += u128::from(apart);
        samples += 1;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let trip = guest.shown().round_trip.expect("a round trip was measured");

    println!(
        "round trip {trip:?}, clocks apart on average {:?}, at most {:?}",
        Duration::from_nanos(u64::try_from(sum / samples.max(1)).unwrap_or(u64::MAX)),
        Duration::from_nanos(most_apart)
    );

    assert!(
        most_apart < 100_000_000,
        "two seats disagreed by {most_apart} ns"
    );
}

fn hosted_on(
    server: SocketAddr,
    name: &str,
    seat: impl FnOnce(Arc<dyn Fn() -> u64 + Send + Sync>) -> FakeSeat,
) -> (Party, FakeSeat) {
    let settings = party_settings(server, name);
    let now = Arc::clone(&settings.now_nanos);

    (Party::host(settings).expect("the host starts"), seat(now))
}

fn the_host_among(party: &Party) -> Option<String> {
    party
        .shown()
        .people
        .into_iter()
        .find(|person| person.host)
        .map(|person| person.name)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_hands_the_party_to_a_guest_who_hosts_it_on_for_everyone_once_the_first_has_gone()
{
    let server = hosted(Limits {
        host_back_within: Duration::from_millis(300),
        ..Limits::default()
    })
    .await;
    let mut host = a_party_in_the_room(server).await;

    let code = host.shown().code;
    let ada = Party::join(party_settings(server, "Ada"), &code).expect("Ada joins");
    let bo = Party::join(party_settings(server, "Bo"), &code).expect("Bo joins");

    until("everyone to be named to the host", || {
        let people = host.shown().people;
        people.iter().any(|one| one.name == "Ada") && people.iter().any(|one| one.name == "Bo")
    })
    .await;

    let ada_is = ada.shown().me;

    host.hand_over(ada_is);
    until("Ada to host", || {
        let shown = ada.shown();
        shown.hosting && shown.reach == PartyReach::Here
    })
    .await;
    until("the first host to know it handed the party over", || {
        host.shown().reach == PartyReach::HandedOver
    })
    .await;
    until("Bo to follow Ada", || {
        the_host_among(&bo).as_deref() == Some("Ada")
    })
    .await;
    host.leave();
    tokio::time::sleep(Duration::from_secs(1)).await;
    ada.tell(PartyNow {
        song: Some(a_song(4)),
        next: Vec::new(),
        playing: true,
        position_nanos: 0,
        anchor_nanos: 0,
        coarse: false,
    });
    ada.say(PartyChat::Words("Mine now".to_owned()));

    until("Bo to hear what Ada plays", || {
        bo.shown().now.and_then(|now| now.song).map(|song| song.row) == Some(4)
    })
    .await;
    until("Bo to hear what Ada says", || {
        words_heard(&bo).contains(&("Ada".to_owned(), PartyChat::Words("Mine now".to_owned())))
    })
    .await;

    assert_eq!(
        bo.shown().reach,
        PartyReach::Here,
        "the room outlived its first host"
    );
    assert_eq!(ada.shown().handing, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_party_handed_to_someone_who_never_takes_it_stays_the_hosts() {
    let server = hosted(Limits::default()).await;
    let host = a_party_in_the_room(server).await;
    let key =
        resonate_sync::party::PartyKey::from_code(&host.shown().code).expect("the code reads");
    let keys = key.keys().expect("the keys");
    let mut deaf = Link::to(server).await;

    deaf.say(ToServer::Room {
        version: PROTOCOL_VERSION,
        room: keys.room,
        token: keys.token.clone(),
        host: None,
        member: device(9),
        seat: Some(token(9)),
    })
    .await;
    until("the deaf guest to arrive", || {
        host.shown().people.len() == 2
    })
    .await;

    host.hand_over(device(9));
    until("the host to be handing over", || {
        host.shown().handing == Some(PartyHanding::To(device(9)))
    })
    .await;
    tokio::time::sleep(HANDED_OVER_WITHIN).await;

    until("the host to give up on the handing", || {
        host.shown().handing == Some(PartyHanding::NotTaken(device(9)))
    })
    .await;

    assert!(host.shown().hosting);
    assert_eq!(host.shown().reach, PartyReach::Here);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_taking_the_party_over_plays_on_under_the_rows_everyone_already_follows() {
    let server = hosted(Limits {
        host_back_within: Duration::from_millis(300),
        ..Limits::default()
    })
    .await;
    let (host, host_seat) = hosted_on(server, "Host", |now| FakeSeat {
        began: now(),
        now_nanos: now,
        told: Told::default(),
        hosting: true,
        row: Arc::new(Mutex::new(Some(1))),
        next: Arc::new(Mutex::new(vec![2, 3])),
        moves: Arc::default(),
        songs: Songs::default(),
    });
    let code = host.shown().code;

    let mut hosted = Going::begin(host, host_seat, Arc::new(HeldOnly(3))).expect("the host's seat");

    let ada_settings = party_settings(server, "Ada");
    let ada_now = Arc::clone(&ada_settings.now_nanos);
    let told = Told::default();

    let ada_seat = FakeSeat {
        began: ada_now(),
        now_nanos: ada_now,
        told: told.clone(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::new(Mutex::new(Vec::new())),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let ada = Party::join(ada_settings, &code).expect("Ada joins");

    let mut going = Going::begin(ada, ada_seat, Arc::new(HeldOnly(3))).expect("Ada's seat");
    let bo = Party::join(party_settings(server, "Bo"), &code).expect("Bo joins");

    until("Ada to stand in step", || {
        going.followed().standing == Standing::InStep
    })
    .await;
    until("Bo to arrive", || bo.shown().reach == PartyReach::Here).await;

    hosted.party().hand_over(going.shown().me);
    until("Ada to host", || going.shown().hosting).await;
    until("the first host to know", || {
        hosted.shown().reach == PartyReach::HandedOver
    })
    .await;
    hosted.leave();
    until("Bo to follow Ada", || {
        the_host_among(&bo).as_deref() == Some("Ada")
    })
    .await;
    until("Ada to have kept on what the host had next", || {
        told.kept_ahead.lock().last() == Some(&vec![2, 3])
    })
    .await;

    until("Ada to name the song by the row the party knows", || {
        going.shown().now.is_some_and(|now| {
            now.song.as_ref().map(|song| song.row) == Some(1)
                && now.next.iter().map(|song| song.row).collect::<Vec<_>>() == [2, 3]
        })
    })
    .await;
    going.leave();

    assert!(
        !told.put_back.load(Ordering::Acquire),
        "a host keeps the queue it plays"
    );
}

struct HalfHeldSongStreamed {
    server: SocketAddr,
    hosted: Going,
    going: Going,
    row: Arc<Mutex<Option<u64>>>,
    streamed: PartyStreamed,
    song: Arc<SongBytes>,
}

impl HalfHeldSongStreamed {
    fn code(&self) -> String {
        self.hosted.shown().code
    }

    fn first_host(&self) -> DeviceId {
        self.hosted.shown().me
    }

    fn first_host_in_the_room(&self) -> bool {
        let first_host = self.first_host();

        self.going
            .shown()
            .people
            .iter()
            .any(|person| person.member == first_host)
    }

    async fn handed_to_the_guest(&self) {
        self.handed_to(&self.going).await;
    }

    async fn handed_to(&self, taker: &Going) {
        assert!(
            !self.streamed.whole(),
            "the song arrived whole before the handing"
        );

        self.hosted.party().hand_over(taker.shown().me);
        until("the taker to host", || taker.shown().hosting).await;
        until("the first host to know it handed the party over", || {
            self.hosted.shown().reach == PartyReach::HandedOver
        })
        .await;
    }

    async fn left_by_the_first_host_once_nothing_more_is_asked_of_it(&self) {
        tokio::time::sleep(SERVED_ON_UNTIL_UNASKED_FOR).await;
        until(
            "the first host to leave the room once nothing more is asked of it",
            || !self.first_host_in_the_room(),
        )
        .await;
    }
}

fn a_guest_streaming(
    server: SocketAddr,
    code: &str,
    prepared: impl FnOnce(&Party),
) -> (Going, Arc<StreamedOnly>, Arc<Mutex<Option<u64>>>) {
    let settings = party_settings(server, "Guest");
    let now_nanos = Arc::clone(&settings.now_nanos);
    let guest = Party::join(settings, code).expect("the guest joins");

    prepared(&guest);

    let row = Arc::new(Mutex::new(None));
    let seat = FakeSeat {
        began: now_nanos(),
        now_nanos,
        told: Told::default(),
        hosting: false,
        row: Arc::clone(&row),
        next: Arc::default(),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let finder = Arc::new(StreamedOnly::default());

    let going = Going::begin(guest, seat, Arc::clone(&finder)).expect("the guest's seat");

    (going, finder, row)
}

struct HalfHeldSongHosted {
    server: SocketAddr,
    hosted: Going,
    song: Arc<SongBytes>,
}

async fn a_song_hosted_with_its_second_half_held_back() -> HalfHeldSongHosted {
    let server = hosted(Limits {
        host_back_within: Duration::from_millis(300),
        ..Limits::default()
    })
    .await;
    let song = SongBytes::its_second_half_held_back(17, 8 * 1024 * 1024);
    let songs: Songs = Arc::new(vec![(1, Arc::clone(&song) as Arc<dyn PartyServed>)]);

    let (hosted, _row) = a_host_playing(server, songs);

    HalfHeldSongHosted {
        server,
        hosted,
        song,
    }
}

async fn a_guest_streaming_a_half_held_song(through_the_relay_alone: bool) -> HalfHeldSongStreamed {
    let hosted = a_song_hosted_with_its_second_half_held_back().await;

    streamed_by_a_guest(hosted, through_the_relay_alone).await
}

async fn streamed_by_a_guest(
    hosted: HalfHeldSongHosted,
    through_the_relay_alone: bool,
) -> HalfHeldSongStreamed {
    let HalfHeldSongHosted {
        server,
        hosted,
        song,
    } = hosted;

    let (going, finder, row) = a_guest_streaming(server, &hosted.shown().code, |guest| {
        if through_the_relay_alone {
            guest.stream_through_the_relay_alone();
        }
    });

    until("the guest to stand in step on the streamed song", || {
        let followed = going.followed();
        followed.standing == Standing::InStep && followed.streamed == Some(PartyCopy::OfTheHost)
    })
    .await;

    HalfHeldSongStreamed {
        server,
        hosted,
        going,
        row,
        streamed: finder.of(1).expect("the song streamed"),
        song,
    }
}

async fn a_guest_streaming_a_half_held_song_takes_the_party_over(
    through_the_relay_alone: bool,
) -> HalfHeldSongStreamed {
    let streaming = a_guest_streaming_a_half_held_song(through_the_relay_alone).await;

    streaming.handed_to_the_guest().await;
    streaming
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_taking_the_party_over_keeps_fetching_the_song_half_arrived_from_the_first_host() {
    let taken = a_guest_streaming_a_half_held_song_takes_the_party_over(false).await;

    taken.song.let_the_rest_through();
    until("the song to arrive whole from the first host", || {
        taken.streamed.whole()
    })
    .await;

    assert!(!taken.streamed.let_go());
    assert_eq!(heard(taken.streamed.clone()).await, taken.song.bytes);

    taken
        .left_by_the_first_host_once_nothing_more_is_asked_of_it()
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_half_arrived_through_the_relay_keeps_arriving_from_the_first_host_silent_in_the_room()
 {
    let taken = a_guest_streaming_a_half_held_song_takes_the_party_over(true).await;

    assert!(
        taken.first_host_in_the_room(),
        "the first host left the room while it still served the song"
    );

    taken.song.let_the_rest_through();
    until("the song to arrive whole through the relay", || {
        taken.streamed.whole()
    })
    .await;

    assert!(!taken.streamed.let_go());
    assert_eq!(heard(taken.streamed.clone()).await, taken.song.bytes);

    taken
        .left_by_the_first_host_once_nothing_more_is_asked_of_it()
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_host_leaves_the_room_once_the_new_hosts_window_lets_go_of_the_song_it_served() {
    let taken = a_guest_streaming_a_half_held_song_takes_the_party_over(true).await;

    *taken.row.lock() = Some(5_005);
    tokio::time::sleep(Duration::from_secs(1)).await;
    *taken.row.lock() = Some(5_006);

    until("the song the new host moved on from to be let go", || {
        taken.streamed.let_go()
    })
    .await;

    assert!(!taken.streamed.whole());
    assert!(taken.first_host_in_the_room());

    taken
        .left_by_the_first_host_once_nothing_more_is_asked_of_it()
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_host_silent_in_the_room_is_taken_as_the_host_by_nobody() {
    let streaming = a_guest_streaming_a_half_held_song(false).await;
    let code = streaming.code();

    let bo = Party::join(party_settings(streaming.server, "Bo"), &code).expect("Bo joins");

    until("Bo to follow the first host", || {
        the_host_among(&bo).as_deref() == Some("Host")
    })
    .await;
    streaming.handed_to_the_guest().await;
    until("Bo to follow the new host", || {
        the_host_among(&bo).as_deref() == Some("Guest")
    })
    .await;

    let keys = resonate_sync::party::PartyKey::from_code(&code)
        .expect("the code reads")
        .keys()
        .expect("the keys");
    let mut deaf = Link::to(streaming.server).await;

    deaf.say(ToServer::Room {
        version: PROTOCOL_VERSION,
        room: keys.room,
        token: keys.token.clone(),
        host: None,
        member: device(9),
        seat: Some(token(9)),
    })
    .await;
    until("the deaf guest to arrive", || {
        streaming
            .going
            .shown()
            .people
            .iter()
            .any(|person| person.member == device(9))
    })
    .await;

    streaming.going.party().hand_over(device(9));
    until("the new host to be handing over", || {
        streaming.going.shown().handing == Some(PartyHanding::To(device(9)))
    })
    .await;
    streaming
        .hosted
        .party()
        .say(PartyChat::Words("Still here".to_owned()));
    tokio::time::sleep(Duration::from_secs(3)).await;

    let shown = streaming.going.shown();

    assert!(
        streaming.first_host_in_the_room(),
        "the first host left before it was ever heard"
    );
    assert!(shown.hosting);
    assert_eq!(
        shown.reach,
        PartyReach::Here,
        "the new host took the first host for whoever it handed to"
    );
    assert_eq!(shown.handing, Some(PartyHanding::To(device(9))));
    assert_eq!(the_host_among(&bo).as_deref(), Some("Guest"));
    assert!(
        !words_heard(&bo)
            .iter()
            .any(|(_, words)| *words == PartyChat::Words("Still here".to_owned())),
        "the first host was heard after handing the party on"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_host_leaves_the_room_as_it_hears_the_new_host_once_no_member_asks_it_for_anything()
 {
    let streaming = a_guest_streaming_a_half_held_song(false).await;

    streaming.song.let_the_rest_through();
    until("the song to arrive whole from the first host", || {
        streaming.streamed.whole()
    })
    .await;
    tokio::time::sleep(SERVED_ON_UNTIL_UNASKED_FOR).await;

    let bo =
        Party::join(party_settings(streaming.server, "Bo"), &streaming.code()).expect("Bo joins");

    until("Bo to arrive", || {
        the_host_among(&bo).as_deref() == Some("Host")
    })
    .await;
    streaming.hosted.party().hand_over(bo.shown().me);
    until("Bo to host", || bo.shown().hosting).await;
    until("the first host to know it handed the party over", || {
        streaming.hosted.shown().reach == PartyReach::HandedOver
    })
    .await;
    until(
        "the first host nobody asks anything of to leave the room",
        || {
            !bo.shown()
                .people
                .iter()
                .any(|person| person.member == streaming.first_host())
        },
    )
    .await;

    assert!(!streaming.streamed.let_go());
    assert_eq!(
        heard(streaming.streamed.clone()).await,
        streaming.song.bytes
    );
}

async fn another_guest_takes_the_party_over_from_a_host_streaming_to_a_guest(
    through_the_relay_alone: bool,
) {
    let hosted = a_song_hosted_with_its_second_half_held_back().await;
    let its_own = SongBytes::of(23, 400_000);

    let taker = a_guest_named_holding(
        hosted.server,
        &hosted.hosted.shown().code,
        "Taker",
        songs_of(&[(1_001, &its_own)]),
        as_it_is,
    );

    until(
        "the taker to take the host's songs up from its own copy",
        || taker.followed().standing == Standing::InStep,
    )
    .await;

    let streaming = streamed_by_a_guest(hosted, through_the_relay_alone).await;

    streaming.handed_to(&taker).await;
    until("the guest to follow the new host", || {
        the_host_among(streaming.going.party()).as_deref() == Some("Taker")
    })
    .await;

    assert!(
        streaming.first_host_in_the_room(),
        "the first host left the room while it still served another guest"
    );

    streaming.song.let_the_rest_through();
    until("the song to arrive whole from the first host", || {
        streaming.streamed.whole()
    })
    .await;

    assert!(!streaming.streamed.let_go());
    assert_eq!(
        heard(streaming.streamed.clone()).await,
        streaming.song.bytes
    );
    assert_eq!(its_own.reads.load(Ordering::Relaxed), 0);

    streaming
        .left_by_the_first_host_once_nothing_more_is_asked_of_it()
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_other_than_the_taker_keeps_fetching_the_song_half_arrived_from_the_first_host() {
    another_guest_takes_the_party_over_from_a_host_streaming_to_a_guest(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_other_than_the_taker_keeps_the_song_half_arrived_through_the_relay_from_the_first_host()
 {
    another_guest_takes_the_party_over_from_a_host_streaming_to_a_guest(true).await;
}

async fn a_taker_holding_nothing_beside_a_guest_streaming_a_half_held_song(
    through_the_relay_alone: bool,
) -> (HalfHeldSongStreamed, Going) {
    let hosted = a_song_hosted_with_its_second_half_held_back().await;

    let taker = a_guest_named_holding(
        hosted.server,
        &hosted.hosted.shown().code,
        "Taker",
        Songs::default(),
        as_it_is,
    );

    until("the taker to follow the first host", || {
        the_host_among(taker.party()).as_deref() == Some("Host")
    })
    .await;

    let streaming = streamed_by_a_guest(hosted, through_the_relay_alone).await;

    streaming.handed_to(&taker).await;
    until("the guest to follow the new host", || {
        the_host_among(streaming.going.party()).as_deref() == Some("Taker")
    })
    .await;

    (streaming, taker)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_fetching_from_the_first_host_after_a_takeover_is_told_the_copy_is_the_first_hosts_by_name()
 {
    let (streaming, _taker) =
        a_taker_holding_nothing_beside_a_guest_streaming_a_half_held_song(false).await;

    until(
        "the guest to be told the copy is the first host's, by name",
        || {
            streaming.going.followed().streamed
                == Some(PartyCopy::OfAGuest {
                    name: Some("Host".to_owned()),
                })
        },
    )
    .await;

    assert!(
        !streaming.streamed.whole(),
        "the song arrived whole before the guest was told whose copy it hears"
    );
}

async fn the_party_changes_hands_twice_while_a_guest_fetches_from_the_first_host(
    through_the_relay_alone: bool,
) {
    let (streaming, taker) =
        a_taker_holding_nothing_beside_a_guest_streaming_a_half_held_song(through_the_relay_alone)
            .await;

    tokio::time::sleep(Duration::from_millis(500)).await;
    taker.party().hand_over(streaming.going.shown().me);
    until("the guest to host", || streaming.going.shown().hosting).await;
    until("the first taker to know it handed the party over", || {
        taker.shown().reach == PartyReach::HandedOver
    })
    .await;

    assert!(
        !streaming.streamed.whole(),
        "the song arrived whole before the second handing"
    );

    streaming.song.let_the_rest_through();
    until(
        "the song to arrive whole from the first host across both handings",
        || streaming.streamed.whole(),
    )
    .await;

    assert!(!streaming.streamed.let_go());
    assert!(streaming.first_host_in_the_room());
    assert_eq!(
        heard(streaming.streamed.clone()).await,
        streaming.song.bytes
    );

    streaming
        .left_by_the_first_host_once_nothing_more_is_asked_of_it()
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_from_the_first_host_keeps_arriving_across_two_quick_handings() {
    the_party_changes_hands_twice_while_a_guest_fetches_from_the_first_host(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_from_the_first_host_keeps_arriving_through_the_relay_across_two_quick_handings() {
    the_party_changes_hands_twice_while_a_guest_fetches_from_the_first_host(true).await;
}

struct AnotherGuestsHalfHeldSong {
    hosted: Going,
    serving: Going,
    going: Going,
    streamed: PartyStreamed,
    song: Arc<SongBytes>,
}

async fn a_guest_streaming_another_guests_half_held_song(
    through_the_relay_alone: bool,
) -> AnotherGuestsHalfHeldSong {
    let server = hosted(Limits {
        host_back_within: Duration::from_millis(300),
        ..Limits::default()
    })
    .await;
    let song = SongBytes::its_second_half_held_back(19, 8 * 1024 * 1024);
    let (hosted, _row) = a_host_playing(server, Songs::default());
    let code = hosted.shown().code;

    let serving = a_guest_holding(server, &code, songs_of(&[(1_001, &song)]), as_it_is);

    until("the serving guest to take the host's songs up", || {
        serving.followed().standing == Standing::InStep
    })
    .await;

    let (going, finder, _row) = a_guest_streaming(server, &code, |guest| {
        if through_the_relay_alone {
            guest.stream_through_the_relay_alone();
        }
    });

    until(
        "the guest to stand in step on the serving guest's copy",
        || {
            let followed = going.followed();
            followed.standing == Standing::InStep
                && followed.streamed
                    == Some(PartyCopy::OfAGuest {
                        name: Some("Serving".to_owned()),
                    })
        },
    )
    .await;

    let streamed = finder.of(1).expect("the song streamed");

    assert!(
        !streamed.whole(),
        "the song arrived whole before the handing"
    );

    AnotherGuestsHalfHeldSong {
        hosted,
        serving,
        going,
        streamed,
        song,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_half_arrived_from_another_guest_keeps_arriving_after_taking_the_party_over() {
    let streaming = a_guest_streaming_another_guests_half_held_song(false).await;

    streaming
        .hosted
        .party()
        .hand_over(streaming.going.shown().me);
    until("the guest to host", || streaming.going.shown().hosting).await;
    streaming.song.let_the_rest_through();
    until("the song to arrive whole from the serving guest", || {
        streaming.streamed.whole()
    })
    .await;

    assert!(!streaming.streamed.let_go());
    assert_eq!(heard(streaming.streamed).await, streaming.song.bytes);
}

async fn the_guest_serving_another_takes_the_party_over(through_the_relay_alone: bool) {
    let streaming = a_guest_streaming_another_guests_half_held_song(through_the_relay_alone).await;

    streaming
        .hosted
        .party()
        .hand_over(streaming.serving.shown().me);
    until("the serving guest to host", || {
        streaming.serving.shown().hosting
    })
    .await;
    until("the guest it serves to follow it as the host", || {
        the_host_among(streaming.going.party()).as_deref() == Some("Serving")
    })
    .await;
    until("the guest to be told the copy is now the host's", || {
        streaming.going.followed().streamed == Some(PartyCopy::OfTheHost)
    })
    .await;
    streaming.song.let_the_rest_through();
    until("the song to arrive whole from the new host", || {
        streaming.streamed.whole()
    })
    .await;

    assert!(!streaming.streamed.let_go());
    assert_eq!(heard(streaming.streamed).await, streaming.song.bytes);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_served_by_the_guest_taking_the_party_over_keeps_the_song_half_arrived() {
    the_guest_serving_another_takes_the_party_over(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_served_through_the_relay_by_the_guest_taking_the_party_over_keeps_the_song_half_arrived()
 {
    the_guest_serving_another_takes_the_party_over(true).await;
}

const SECONDS_FROM_1900_TO_1970: u64 = 2_208_988_800;

const THE_GUESTS_TIME_SERVER_RUNS_AHEAD_BY: Duration = Duration::from_millis(50);

fn as_ntp(at: Duration) -> [u8; 8] {
    let seconds = u32::try_from(at.as_secs() + SECONDS_FROM_1900_TO_1970).unwrap_or(u32::MAX);
    let fraction =
        u32::try_from((u64::from(at.subsec_nanos()) << 32) / 1_000_000_000).unwrap_or(u32::MAX);
    let mut stamp = [0; 8];

    stamp[..4].copy_from_slice(&seconds.to_be_bytes());
    stamp[4..].copy_from_slice(&fraction.to_be_bytes());
    stamp
}

async fn a_time_server_running_ahead_by(ahead: Duration) -> SocketAddr {
    let socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .expect("a time server");
    let address = socket.local_addr().expect("an address");

    tokio::spawn(async move {
        let mut asked = [0; 48];

        while let Ok((read, from)) = socket.recv_from(&mut asked).await {
            if read < 48 {
                continue;
            }

            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                + ahead;
            let mut answer = [0; 48];

            answer[0] = 0b0010_0100;
            answer[1] = 1;
            answer[24..32].copy_from_slice(&asked[40..48]);
            answer[32..40].copy_from_slice(&as_ntp(now));
            answer[40..48].copy_from_slice(&as_ntp(now));

            let _ = socket.send_to(&answer, from).await;
        }
    });

    address
}

fn timed_by(server: SocketAddr, name: &str, time: SocketAddr) -> PartySettings {
    PartySettings {
        time_server: Some(time.to_string()),
        ..party_settings(server, name)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_seats_asking_one_time_server_are_shown_apart_by_nothing_worth_hearing() {
    let server = hosted(Limits::default()).await;
    let time = a_time_server_running_ahead_by(Duration::ZERO).await;

    let host = Party::host(timed_by(server, "Ada", time)).expect("hosted");
    let guest = Party::join(timed_by(server, "Bo", time), &host.shown().code).expect("joined");

    until("the guest weighing the host's time", || {
        guest.shown().apart.is_some()
    })
    .await;

    let apart = guest.shown().apart.expect("weighed");

    assert!(
        apart.nanos.unsigned_abs() <= apart.doubt,
        "apart by {} ns, past the {} ns the round trips leave in doubt",
        apart.nanos,
        apart.doubt
    );
    assert_eq!(host.shown().apart, None, "a host is apart from nobody");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_whose_time_server_runs_late_is_shown_the_gap_and_not_moved_past_what_its_path_allows()
 {
    let server = hosted(Limits::default()).await;
    let hosts_time = a_time_server_running_ahead_by(Duration::ZERO).await;
    let guests_time = a_time_server_running_ahead_by(THE_GUESTS_TIME_SERVER_RUNS_AHEAD_BY).await;

    let host = Party::host(timed_by(server, "Ada", hosts_time)).expect("hosted");
    let guest =
        Party::join(timed_by(server, "Bo", guests_time), &host.shown().code).expect("joined");

    let gap = i64::try_from(THE_GUESTS_TIME_SERVER_RUNS_AHEAD_BY.as_nanos()).expect("a gap");
    let tight_enough = gap.unsigned_abs() / 2;

    until(
        "the guest weighing the host's time over round trips shorter than the gap",
        || {
            guest
                .shown()
                .apart
                .is_some_and(|apart| apart.doubt < tight_enough)
        },
    )
    .await;

    let apart = guest.shown().apart.expect("weighed");
    let here = 1_000_000_000;

    assert!(
        (apart.nanos + gap).unsigned_abs() <= apart.doubt,
        "apart by {} ns, past the {} ns the round trips leave in doubt",
        apart.nanos,
        apart.doubt
    );
    assert!(!apart.corrected);
    assert_eq!(
        guest.to_server(here).map(|there| guest.from_server(there)),
        Some(Some(here))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_party_with_no_time_server_weighs_nothing() {
    let server = hosted(Limits::default()).await;
    let host = Party::host(party_settings(server, "Ada")).expect("hosted");

    let guest = Party::join(party_settings(server, "Bo"), &host.shown().code).expect("joined");

    until("the guest arriving", || {
        guest.shown().reach == PartyReach::Here && guest.shown().round_trip.is_some()
    })
    .await;
    tokio::time::sleep(TIME_TOLD_EVERY / 4).await;

    assert_eq!(guest.shown().apart, None);
}

struct SongBytes {
    bytes: Vec<u8>,
    held_back: Mutex<Range<usize>>,
    reads: AtomicU32,
}

const NOTHING_HELD_BACK: Range<usize> = 0..0;

const A_BLOCK_STREAMED: usize = 256 * 1024;

impl SongBytes {
    fn of(seed: u32, size: u32) -> Arc<Self> {
        Self::held_back(seed, size, NOTHING_HELD_BACK)
    }

    fn held_back(seed: u32, size: u32, held_back: Range<usize>) -> Arc<Self> {
        Arc::new(Self {
            bytes: (0..size).map(|at| (at.wrapping_mul(seed)) as u8).collect(),
            held_back: Mutex::new(held_back),
            reads: AtomicU32::new(0),
        })
    }

    fn its_second_half_held_back(seed: u32, size: u32) -> Arc<Self> {
        let half = usize::try_from(size / 2).expect("a size");

        Self::held_back(seed, size, half..usize::try_from(size).expect("a size"))
    }

    fn let_the_rest_through(&self) {
        *self.held_back.lock() = NOTHING_HELD_BACK;
    }
}

impl PartyServed for SongBytes {
    fn size(&self) -> std::io::Result<u64> {
        Ok(u64::try_from(self.bytes.len()).expect("a size"))
    }

    fn extension(&self) -> Option<String> {
        Some("flac".to_owned())
    }

    fn read_at(&self, offset: u64, into: &mut [u8]) -> std::io::Result<usize> {
        let from = usize::try_from(offset)
            .expect("an offset")
            .min(self.bytes.len());
        let held_back = self.held_back.lock().clone();

        let through_to = if from < held_back.start {
            held_back.start
        } else {
            self.bytes.len()
        };

        self.reads.fetch_add(1, Ordering::Relaxed);

        if held_back.contains(&from) {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }

        let taken = into.len().min(through_to - from);

        into[..taken].copy_from_slice(&self.bytes[from..from + taken]);
        Ok(taken)
    }

    fn held_at(&self, offset: u64) -> bool {
        usize::try_from(offset).is_ok_and(|at| !self.held_back.lock().contains(&at))
    }
}

#[derive(Default)]
struct StreamedOnly {
    streamed: Mutex<Vec<PartyStreamed>>,
}

impl StreamedOnly {
    fn of(&self, row: u64) -> Option<PartyStreamed> {
        self.streamed
            .lock()
            .iter()
            .find(|streamed| streamed.row() == row)
            .cloned()
    }
}

impl PartyFinder for StreamedOnly {
    type Row = u64;

    fn found(&self, _song: &PartySong) -> Option<u64> {
        None
    }

    fn streamed(&self, song: &PartySong, streamed: PartyStreamed) -> Option<u64> {
        let mut held = self.streamed.lock();

        if !held.iter().any(|kept| kept.row() == streamed.row()) {
            held.push(streamed);
        }
        Some(song.row)
    }
}

fn read_whole(streamed: &PartyStreamed) -> Vec<u8> {
    let mut read = Vec::new();

    streamed
        .reader()
        .read_to_end(&mut read)
        .expect("the song read to its end");
    read
}

fn a_host_playing(server: SocketAddr, songs: Songs) -> (Going, Arc<Mutex<Option<u64>>>) {
    a_host_playing_as(server, songs, |_| {})
}

fn a_host_playing_as(
    server: SocketAddr,
    songs: Songs,
    prepared: impl FnOnce(&Party),
) -> (Going, Arc<Mutex<Option<u64>>>) {
    let settings = party_settings(server, "Host");
    let now_nanos = Arc::clone(&settings.now_nanos);
    let host = Party::host(settings).expect("the host starts");

    prepared(&host);

    let row = Arc::new(Mutex::new(Some(1)));

    let seat = FakeSeat {
        began: now_nanos(),
        now_nanos,
        told: Told::default(),
        hosting: true,
        row: Arc::clone(&row),
        next: Arc::new(Mutex::new(vec![2])),
        moves: Arc::default(),
        songs,
    };

    (
        Going::begin(host, seat, Arc::new(HeldOnly(2))).expect("the host's seat"),
        row,
    )
}

async fn a_guest_holding_no_copy_hears_the_song_streamed(through_the_relay_alone: bool) {
    let server = hosted(Limits::default()).await;
    let first = SongBytes::of(7, 3_000_000);
    let second = SongBytes::of(11, 1_500_000);

    let songs: Songs = Arc::new(vec![
        (1, Arc::clone(&first) as Arc<dyn PartyServed>),
        (2, Arc::clone(&second) as Arc<dyn PartyServed>),
    ]);
    let (hosted_party, _row) = a_host_playing(server, songs);
    let code = hosted_party.shown().code;

    let guest_settings = party_settings(server, "Guest");
    let guest_now = Arc::clone(&guest_settings.now_nanos);
    let told = Told::default();
    let guest = Party::join(guest_settings, &code).expect("the guest joins");

    if through_the_relay_alone {
        guest.stream_through_the_relay_alone();
    }

    let guest_seat = FakeSeat {
        began: guest_now(),
        now_nanos: guest_now,
        told: told.clone(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::new(Mutex::new(Vec::new())),
        moves: Arc::default(),
        songs: Songs::default(),
    };
    let finder = Arc::new(StreamedOnly::default());

    let going = Going::begin(guest, guest_seat, Arc::clone(&finder)).expect("the guest's seat");

    until("the guest to take the song up from the host's copy", || {
        !told.taken_up.lock().is_empty()
    })
    .await;
    until("the guest to stand in step on the streamed song", || {
        let followed = going.followed();
        followed.standing == Standing::InStep && followed.streamed == Some(PartyCopy::OfTheHost)
    })
    .await;

    assert_eq!(
        told.taken_up.lock()[0].0,
        vec![1, 2],
        "the next song was not streamed beside the first"
    );

    let next = finder.of(2).expect("the next song streamed");

    until(
        "the next song to be fetched ahead, before it is reached",
        || next.whole(),
    )
    .await;

    let playing = finder.of(1).expect("the song streamed");
    let heard = tokio::task::spawn_blocking(move || read_whole(&playing))
        .await
        .expect("read");

    assert_eq!(heard, first.bytes);
    assert_eq!(next.size(), 1_500_000);
    assert_eq!(next.extension(), Some("flac"));
    assert_eq!(
        tokio::task::spawn_blocking(move || read_whole(&next))
            .await
            .expect("read"),
        second.bytes
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_holding_no_copy_hears_the_song_streamed_from_the_host_and_the_next_fetched_ahead()
{
    a_guest_holding_no_copy_hears_the_song_streamed(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_the_host_cannot_reach_directly_hears_the_song_through_the_servers_relay() {
    a_guest_holding_no_copy_hears_the_song_streamed(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_seek_far_ahead_is_answered_before_the_song_has_all_arrived_and_a_song_not_queued_is_refused()
 {
    let server = hosted(Limits::default()).await;
    let size = 6 * 1024 * 1024;
    let all_but_either_end = 4 * A_BLOCK_STREAMED..size - 4 * A_BLOCK_STREAMED;

    let song = SongBytes::held_back(13, u32::try_from(size).expect("a size"), all_but_either_end);
    let songs: Songs = Arc::new(vec![(1, Arc::clone(&song) as Arc<dyn PartyServed>)]);

    let (hosted_party, _row) = a_host_playing(server, songs);
    let guest =
        Party::join(party_settings(server, "Guest"), &hosted_party.shown().code).expect("joins");

    until("the guest to reach the room", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;

    let streams = guest.streams();
    let asked = streams.clone();

    let (streamed, not_queued) = tokio::task::spawn_blocking(move || {
        let deadline = Instant::now() + ANSWERS_WITHIN;
        let mut streamed = asked.streamed(1);

        while streamed.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            streamed = asked.streamed(1);
        }
        (streamed, asked.streamed(99))
    })
    .await
    .expect("asked");
    let streamed = streamed.expect("the host's song is streamed");
    let tail_at = song.bytes.len() - 4096;
    let reading = streamed.clone();

    let (tail, whole_when_read) = tokio::task::spawn_blocking(move || {
        let mut reader = reading.reader();
        let mut tail = vec![0; 4096];

        reader
            .seek(SeekFrom::Start(u64::try_from(tail_at).expect("an offset")))
            .expect("sought");
        reader.read_exact(&mut tail).expect("the tail read");
        (tail, reading.whole())
    })
    .await
    .expect("read");

    assert!(not_queued.is_none(), "a song not in the queue was streamed");
    assert!(!streams.holds(99));
    assert_eq!(tail, song.bytes[tail_at..]);
    assert!(
        !whole_when_read,
        "the seek waited for the whole song rather than its own bytes"
    );

    song.let_the_rest_through();
    until("the rest of the song to arrive behind the seek", || {
        streamed.whole()
    })
    .await;

    let whole = tokio::task::spawn_blocking(move || read_whole(&streamed))
        .await
        .expect("read");

    assert_eq!(whole, song.bytes);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_turned_out_of_the_room_is_streamed_nothing_more() {
    let server = hosted(Limits::default()).await;
    let songs: Songs = Arc::new(vec![
        (1, SongBytes::of(3, 400_000) as Arc<dyn PartyServed>),
        (2, SongBytes::of(5, 400_000) as Arc<dyn PartyServed>),
    ]);

    let (hosted_party, _row) = a_host_playing(server, songs);

    until("the host to reach the server", || {
        hosted_party.shown().reach == PartyReach::Here
    })
    .await;

    let guest =
        Party::join(party_settings(server, "Guest"), &hosted_party.shown().code).expect("joins");

    until("the guest to reach the room", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;

    let streams = guest.streams();
    let asked = streams.clone();
    let before = tokio::task::spawn_blocking(move || {
        let deadline = Instant::now() + ANSWERS_WITHIN;
        let mut streamed = asked.streamed(1);

        while streamed.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            streamed = asked.streamed(1);
        }
        streamed
    })
    .await
    .expect("asked");

    assert!(before.is_some(), "the guest in the room was not streamed");

    hosted_party.party().turn_out(guest.shown().me);
    until("the guest to be turned out", || {
        guest.shown().reach == PartyReach::Ended
    })
    .await;

    let asked = streams.clone();
    let asked_at = Instant::now();
    let after = tokio::task::spawn_blocking(move || asked.streamed(2))
        .await
        .expect("asked");
    let answered_in = asked_at.elapsed();

    assert!(after.is_none(), "a guest turned out was still streamed");
    assert!(
        answered_in < AN_ENDED_PARTY_ANSWERS_WITHIN,
        "a guest whose party was over waited {answered_in:?} for a host that will not answer"
    );
}

struct CutOf {
    file: Arc<SongBytes>,
    cut: PartyCut,
}

impl PartyServed for CutOf {
    fn size(&self) -> std::io::Result<u64> {
        self.file.size()
    }

    fn extension(&self) -> Option<String> {
        self.file.extension()
    }

    fn read_at(&self, offset: u64, into: &mut [u8]) -> std::io::Result<usize> {
        self.file.read_at(offset, into)
    }

    fn cut(&self) -> Option<PartyCut> {
        Some(self.cut)
    }
}

async fn streamed_within(guest: &Party, row: u64, patience: Duration) -> Option<PartyStreamed> {
    let asked = guest.streams();

    tokio::task::spawn_blocking(move || {
        let deadline = Instant::now() + patience;
        let mut streamed = asked.streamed(row);

        while streamed.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            streamed = asked.streamed(row);
        }
        streamed
    })
    .await
    .expect("asked")
}

async fn a_guest_of(server: SocketAddr, songs: Songs) -> (Going, Party) {
    let (hosted_party, _row) = a_host_playing(server, songs);
    let guest =
        Party::join(party_settings(server, "Guest"), &hosted_party.shown().code).expect("joins");

    until("the guest to reach the room", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;

    (hosted_party, guest)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_is_streamed_as_its_whole_file_with_the_span_to_play_and_two_cuts_of_one_file_share_it()
 {
    let server = hosted(Limits::default()).await;
    let image = SongBytes::of(19, 900_000);
    let first = PartyCut {
        file: 77,
        span: FrameSpan::between(Frames(0), Frames(44_100)),
    };
    let second = PartyCut {
        file: 77,
        span: FrameSpan::starting(Frames(44_100)),
    };

    let songs: Songs = Arc::new(vec![
        (
            1,
            Arc::new(CutOf {
                file: Arc::clone(&image),
                cut: first,
            }) as Arc<dyn PartyServed>,
        ),
        (
            2,
            Arc::new(CutOf {
                file: Arc::clone(&image),
                cut: second,
            }) as Arc<dyn PartyServed>,
        ),
    ]);

    let (_host, guest) = a_guest_of(server, songs).await;

    let one = streamed_within(&guest, 1, ANSWERS_WITHIN)
        .await
        .expect("the first cut streamed");
    let two = streamed_within(&guest, 2, ANSWERS_WITHIN)
        .await
        .expect("the second cut streamed");

    until("the image to arrive", || one.whole()).await;

    let heard = tokio::task::spawn_blocking(move || (read_whole(&one), one.span()))
        .await
        .expect("read");

    assert_eq!(heard.0, image.bytes);
    assert_eq!(heard.1, Some(first.span));
    assert_eq!(two.span(), Some(second.span));
    assert!(
        two.whole(),
        "the second cut of one file fetched its bytes again"
    );
    assert_eq!((two.row(), two.size()), (2, 900_000));
}

struct AnImage {
    size: u64,
    cut: PartyCut,
}

impl AnImage {
    fn byte_at(at: u64) -> u8 {
        (at.wrapping_mul(31) >> 3) as u8
    }

    fn bytes(from: u64, length: usize) -> Vec<u8> {
        (from..from + u64::try_from(length).expect("a length"))
            .map(Self::byte_at)
            .collect()
    }
}

impl PartyServed for AnImage {
    fn size(&self) -> std::io::Result<u64> {
        Ok(self.size)
    }

    fn extension(&self) -> Option<String> {
        Some("flac".to_owned())
    }

    fn read_at(&self, offset: u64, into: &mut [u8]) -> std::io::Result<usize> {
        let taken = into
            .len()
            .min(usize::try_from(self.size.saturating_sub(offset)).expect("a length"));

        into[..taken].copy_from_slice(&Self::bytes(offset, taken));
        Ok(taken)
    }

    fn cut(&self) -> Option<PartyCut> {
        Some(self.cut)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_of_an_image_past_the_largest_song_streamed_is_held_in_part_around_where_it_is_read()
{
    let server = hosted(Limits::default()).await;
    let size = LARGEST_SONG_STREAMED + 48 * 1024 * 1024;
    let cut = PartyCut {
        file: 81,
        span: FrameSpan::between(Frames(44_100 * 2_400), Frames(44_100 * 2_700)),
    };

    let songs: Songs = Arc::new(vec![(
        1,
        Arc::new(AnImage { size, cut }) as Arc<dyn PartyServed>,
    )]);

    let (_host, guest) = a_guest_of(server, songs).await;
    let streamed = streamed_within(&guest, 1, ANSWERS_WITHIN)
        .await
        .expect("the cut of a large image is streamed");
    let reading = streamed.clone();
    let tail_at = size - 300_000;

    let (head, tail) = tokio::task::spawn_blocking(move || {
        let mut reader = reading.reader();
        let mut head = vec![0; 70_000];
        let mut tail = vec![0; 70_000];

        reader.read_exact(&mut head).expect("the head read");
        reader.seek(SeekFrom::Start(tail_at)).expect("sought");
        reader.read_exact(&mut tail).expect("the tail read");
        (head, tail)
    })
    .await
    .expect("read");

    assert_eq!(streamed.size(), size);
    assert_eq!(streamed.span(), Some(cut.span));
    assert!(streamed.held_in_part());
    assert!(!streamed.whole());
    assert!(!streamed.arrived_whole_within(Duration::ZERO));
    assert!(head == AnImage::bytes(0, head.len()), "the head read wrong");
    assert!(
        tail == AnImage::bytes(tail_at, tail.len()),
        "the tail read wrong"
    );
}

fn a_service_song(bytes: Vec<u8>, size_told: bool, seekable: bool) -> Arc<dyn PartyServed> {
    let size = size_told.then(|| u64::try_from(bytes.len()).expect("a size"));

    Arc::new(PartyFetched::of(None, None, move || {
        Ok(PartyOpened {
            reader: Box::new(std::io::Cursor::new(bytes)),
            size,
            seekable,
            extension: Some("flac".to_owned()),
        })
    }))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_the_host_plays_in_place_from_a_service_is_fetched_once_and_heard_by_the_guest() {
    let server = hosted(Limits::default()).await;
    let ranged = SongBytes::of(23, 2_500_000);
    let onward = SongBytes::of(29, 600_000);

    let songs: Songs = Arc::new(vec![
        (1, a_service_song(ranged.bytes.clone(), true, true)),
        (2, a_service_song(onward.bytes.clone(), false, false)),
    ]);

    let (_host, guest) = a_guest_of(server, songs).await;

    let seekable = streamed_within(&guest, 1, ANSWERS_WITHIN)
        .await
        .expect("the song with a length streamed");
    let told_once_whole = streamed_within(&guest, 2, ANSWERS_WITHIN)
        .await
        .expect("the song whose length came once it was whole streamed");

    let heard =
        tokio::task::spawn_blocking(move || (read_whole(&seekable), read_whole(&told_once_whole)))
            .await
            .expect("read");

    assert_eq!(heard.0, ranged.bytes);
    assert_eq!(heard.1, onward.bytes);
}

struct BreaksOff {
    left: usize,
    once_heard: mpsc::Receiver<()>,
}

impl Read for BreaksOff {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            let _ = self.once_heard.recv_timeout(2 * ANSWERS_WITHIN);

            return Err(std::io::Error::from(std::io::ErrorKind::ConnectionReset));
        }

        let taken = buf.len().min(self.left);

        buf[..taken].fill(3);
        self.left -= taken;
        Ok(taken)
    }
}

impl Seek for BreaksOff {
    fn seek(&mut self, _to: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_service_song_the_host_cannot_read_is_refused_and_one_broken_off_fails_its_read_in_time()
{
    let server = hosted(Limits::default()).await;
    let size = 3 * 1024 * 1024;
    let (heard, once_heard) = mpsc::channel();

    let songs: Songs = Arc::new(vec![
        (
            1,
            Arc::new(PartyFetched::of(None, None, || {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            })) as Arc<dyn PartyServed>,
        ),
        (
            2,
            Arc::new(PartyFetched::of(None, None, move || {
                Ok(PartyOpened {
                    reader: Box::new(BreaksOff {
                        left: size / 3,
                        once_heard,
                    }),
                    size: Some(u64::try_from(size).expect("a size")),
                    seekable: false,
                    extension: None,
                })
            })) as Arc<dyn PartyServed>,
        ),
    ]);

    let (_host, guest) = a_guest_of(server, songs).await;

    let began = Instant::now();
    let refused = streamed_within(&guest, 1, Duration::ZERO).await;
    let asked_for = began.elapsed();

    let broken = streamed_within(&guest, 2, ANSWERS_WITHIN)
        .await
        .expect("the song began to stream");

    heard
        .send(())
        .expect("the service still delivering the song");

    let read = tokio::task::spawn_blocking(move || {
        let began = Instant::now();
        let mut reader = broken.reader();
        let mut tail = vec![0; 1024];

        let read = reader
            .seek(SeekFrom::Start(
                u64::try_from(size - 1024).expect("an offset"),
            ))
            .and_then(|_| reader.read_exact(&mut tail));
        (read, began.elapsed(), broken.let_go())
    })
    .await
    .expect("read");

    assert!(refused.is_none(), "a song the service refused was streamed");
    assert!(asked_for < ANSWERS_WITHIN);
    assert!(
        read.0.is_err(),
        "bytes the service never delivered were read"
    );
    assert!(read.1 <= A_READ_WAITS_AT_MOST + Duration::from_secs(1));
    assert!(read.2, "the song broken off was not let go");
}

const STUN_COOKIE: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
const STUN_HEADER_BYTES: usize = 20;

fn a_binding_answer(asked: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
    let std::net::IpAddr::V4(ip) = from.ip().to_canonical() else {
        return None;
    };
    let transaction = asked.get(8..STUN_HEADER_BYTES)?;
    let mut answer = vec![0x01, 0x01, 0, 12];

    answer.extend(STUN_COOKIE);
    answer.extend(transaction);
    answer.extend([0, 0x20, 0, 8, 0, 1]);
    answer.extend((from.port() ^ 0x2112).to_be_bytes());
    answer.extend(
        ip.octets()
            .iter()
            .zip(STUN_COOKIE)
            .map(|(octet, mask)| octet ^ mask),
    );
    Some(answer)
}

async fn a_stun_server() -> SocketAddr {
    let socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .expect("a STUN socket");
    let address = socket.local_addr().expect("an address");

    tokio::spawn(async move {
        let mut asked = [0; 64];

        while let Ok((length, from)) = socket.recv_from(&mut asked).await {
            if let Some(answer) = a_binding_answer(&asked[..length], from) {
                let _ = socket.send_to(&answer, from).await;
            }
        }
    });
    address
}

struct Translated {
    relaying: bool,
    host_learns: bool,
    guest_learns: bool,
    patience: Duration,
}

async fn heard_behind_address_translation(translated: Translated) -> (Vec<u8>, Option<Vec<u8>>) {
    let limits = if translated.relaying {
        Limits::default()
    } else {
        Limits {
            relay_bytes_per_second: 0,
            ..Limits::default()
        }
    };
    let server = hosted(limits).await;
    let stun = a_stun_server().await.to_string();
    let song = SongBytes::of(17, 700_000);
    let songs: Songs = Arc::new(vec![(1, Arc::clone(&song) as Arc<dyn PartyServed>)]);
    let behind = |party: &Party, learns: bool| {
        party.offer_the_public_address_alone();
        party.learn_the_public_address_from(learns.then(|| stun.clone()));
    };

    let (hosted_party, _row) = a_host_playing_as(server, songs, |host| {
        behind(host, translated.host_learns);
    });
    let guest =
        Party::join(party_settings(server, "Guest"), &hosted_party.shown().code).expect("joins");

    behind(&guest, translated.guest_learns);
    until("the guest to reach the room", || {
        guest.shown().reach == PartyReach::Here
    })
    .await;

    let asked = guest.streams();
    let streamed = tokio::task::spawn_blocking(move || {
        let deadline = Instant::now() + translated.patience;
        let mut streamed = asked.streamed(1);

        while streamed.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            streamed = asked.streamed(1);
        }
        streamed
    })
    .await
    .expect("asked");
    let heard = match streamed {
        Some(streamed) => Some(
            tokio::task::spawn_blocking(move || read_whole(&streamed))
                .await
                .expect("read"),
        ),
        None => None,
    };

    (song.bytes.clone(), heard)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_and_a_host_each_behind_address_translation_meet_directly_once_both_have_punched() {
    let (song, heard) = heard_behind_address_translation(Translated {
        relaying: false,
        host_learns: true,
        guest_learns: true,
        patience: ANSWERS_WITHIN,
    })
    .await;

    assert_eq!(
        heard.as_deref(),
        Some(&song[..]),
        "the guest did not reach the host's public address with no relay to fall back on"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_public_address_learnt_a_guest_behind_address_translation_reaches_no_host_directly()
{
    let (_song, heard) = heard_behind_address_translation(Translated {
        relaying: false,
        host_learns: false,
        guest_learns: false,
        patience: Duration::from_secs(3),
    })
    .await;

    assert!(heard.is_none(), "a seat offering no address was reached");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_whose_punch_the_host_never_answers_hears_the_song_through_the_relay_as_before() {
    let (song, heard) = heard_behind_address_translation(Translated {
        relaying: true,
        host_learns: false,
        guest_learns: true,
        patience: ANSWERS_WITHIN,
    })
    .await;

    assert_eq!(heard.as_deref(), Some(&song[..]));
}

const SERVED_BY_THE_HOST: u64 = 2;

fn a_guest_holding(
    server: SocketAddr,
    code: &str,
    songs: Songs,
    prepared: impl FnOnce(&Party),
) -> Going {
    a_guest_named_holding(server, code, "Serving", songs, prepared)
}

fn a_guest_named_holding(
    server: SocketAddr,
    code: &str,
    name: &str,
    songs: Songs,
    prepared: impl FnOnce(&Party),
) -> Going {
    let settings = party_settings(server, name);
    let now_nanos = Arc::clone(&settings.now_nanos);
    let party = Party::join(settings, code).expect("the serving guest joins");

    prepared(&party);

    let seat = FakeSeat {
        began: now_nanos(),
        now_nanos,
        told: Told::default(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::default(),
        moves: Arc::default(),
        songs,
    };

    Going::begin(party, seat, Arc::new(HeldOnly(2))).expect("the serving guest's seat")
}

struct Seated {
    _host: Going,
    serving: Going,
    needing: Party,
}

struct Prepared<H, S, N> {
    host: H,
    serving: S,
    needing: N,
}

fn as_it_is(_party: &Party) {}

type Unprepared = fn(&Party);

const AS_THEY_ARE: Prepared<Unprepared, Unprepared, Unprepared> = Prepared {
    host: as_it_is,
    serving: as_it_is,
    needing: as_it_is,
};

async fn three_seats<H, S, N>(
    limits: Limits,
    hosts: Songs,
    serving: Songs,
    prepared: Prepared<H, S, N>,
) -> Seated
where
    H: FnOnce(&Party),
    S: FnOnce(&Party),
    N: FnOnce(&Party),
{
    let server = hosted(limits).await;
    let (host, _row) = a_host_playing_as(server, hosts, prepared.host);
    let code = host.shown().code;

    let serving = a_guest_holding(server, &code, serving, prepared.serving);

    until("the serving guest to take the host's songs up", || {
        serving.followed().standing == Standing::InStep
    })
    .await;

    let needing = Party::join(party_settings(server, "Needing"), &code).expect("joins");

    (prepared.needing)(&needing);
    until("the needing guest to reach the room", || {
        needing.shown().reach == PartyReach::Here
    })
    .await;

    Seated {
        _host: host,
        serving,
        needing,
    }
}

fn songs_of(songs: &[(u64, &Arc<SongBytes>)]) -> Songs {
    Arc::new(
        songs
            .iter()
            .map(|(row, song)| (*row, Arc::clone(song) as Arc<dyn PartyServed>))
            .collect(),
    )
}

async fn heard(streamed: PartyStreamed) -> Vec<u8> {
    tokio::task::spawn_blocking(move || read_whole(&streamed))
        .await
        .expect("read")
}

async fn a_song_only_another_guest_holds_is_heard(through_the_relay_alone: bool) {
    let only_the_guests = SongBytes::of(7, 2_000_000);
    let the_hosts = SongBytes::of(11, 900_000);
    let the_guests_too = SongBytes::of(13, 900_000);
    let prepared = Prepared {
        host: as_it_is,
        serving: as_it_is,
        needing: |party: &Party| {
            if through_the_relay_alone {
                party.stream_through_the_relay_alone();
            }
        },
    };

    let seated = three_seats(
        Limits::default(),
        songs_of(&[(SERVED_BY_THE_HOST, &the_hosts)]),
        songs_of(&[(1_001, &only_the_guests), (1_002, &the_guests_too)]),
        prepared,
    )
    .await;
    let first = streamed_within(&seated.needing, 1, ANSWERS_WITHIN)
        .await
        .expect("the song only another guest holds is streamed");
    let second = streamed_within(&seated.needing, SERVED_BY_THE_HOST, ANSWERS_WITHIN)
        .await
        .expect("the song the host holds is streamed");

    assert_eq!(heard(first).await, only_the_guests.bytes);
    assert_eq!(
        heard(second).await,
        the_hosts.bytes,
        "a song the host holds was taken from a guest"
    );
    assert_eq!(the_guests_too.reads.load(Ordering::Relaxed), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_only_another_guest_holds_is_heard_from_that_guest_and_one_the_host_holds_from_the_host()
 {
    a_song_only_another_guest_holds_is_heard(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_only_another_guest_holds_is_heard_through_the_servers_relay_alone() {
    a_song_only_another_guest_holds_is_heard(true).await;
}

struct WillNotRead {
    asked: AtomicU32,
}

impl PartyServed for WillNotRead {
    fn size(&self) -> std::io::Result<u64> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        Err(std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    fn extension(&self) -> Option<String> {
        Some("flac".to_owned())
    }

    fn read_at(&self, _offset: u64, _into: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::NotFound))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_the_hosts_own_copy_of_will_not_read_is_heard_from_a_guest_who_holds_it() {
    let the_guests = SongBytes::of(7, 900_000);
    let the_hosts = SongBytes::of(11, 900_000);
    let unread = Arc::new(WillNotRead {
        asked: AtomicU32::new(0),
    });

    let hosts: Songs = Arc::new(vec![
        (1, Arc::clone(&unread) as Arc<dyn PartyServed>),
        (
            SERVED_BY_THE_HOST,
            Arc::clone(&the_hosts) as Arc<dyn PartyServed>,
        ),
    ]);
    let seated = three_seats(
        Limits::default(),
        hosts,
        songs_of(&[(1_001, &the_guests)]),
        AS_THEY_ARE,
    )
    .await;
    let first = streamed_within(&seated.needing, 1, ANSWERS_WITHIN)
        .await
        .expect("the song the host could not read is streamed from the guest");
    let second = streamed_within(&seated.needing, SERVED_BY_THE_HOST, ANSWERS_WITHIN)
        .await
        .expect("the song the host reads is streamed");

    assert!(unread.asked.load(Ordering::Relaxed) > 0);
    assert_eq!(heard(first).await, the_guests.bytes);
    assert_eq!(heard(second).await, the_hosts.bytes);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_hearing_another_guests_copy_is_told_whose_it_is() {
    let server = hosted(Limits::default()).await;
    let only_the_guests = SongBytes::of(7, 600_000);
    let (hosted_party, _row) = a_host_playing_as(server, Songs::default(), as_it_is);
    let code = hosted_party.shown().code;

    let serving = a_guest_holding(
        server,
        &code,
        songs_of(&[(1_001, &only_the_guests)]),
        as_it_is,
    );

    until("the serving guest to take the host's songs up", || {
        serving.followed().standing == Standing::InStep
    })
    .await;

    let settings = party_settings(server, "Needing");
    let now_nanos = Arc::clone(&settings.now_nanos);
    let needing = Party::join(settings, &code).expect("joins");
    let seat = FakeSeat {
        began: now_nanos(),
        now_nanos,
        told: Told::default(),
        hosting: false,
        row: Arc::new(Mutex::new(None)),
        next: Arc::default(),
        moves: Arc::default(),
        songs: Songs::default(),
    };

    let going = Going::begin(needing, seat, Arc::new(StreamedOnly::default()))
        .expect("the needing guest's seat");

    until(
        "the guest to stand in step on the other guest's copy",
        || going.followed().standing == Standing::InStep && going.followed().streamed.is_some(),
    )
    .await;

    until(
        "the guest to be told the copy is the serving guest's",
        || {
            going.followed().streamed
                == Some(PartyCopy::OfAGuest {
                    name: Some("Serving".to_owned()),
                })
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_serving_a_song_that_leaves_mid_song_fails_the_reads_still_waiting_and_it_is_sat_out()
 {
    let song = SongBytes::its_second_half_held_back(13, 6 * 1024 * 1024);
    let seated = three_seats(
        Limits::default(),
        Songs::default(),
        songs_of(&[(1_001, &song)]),
        AS_THEY_ARE,
    )
    .await;
    let streamed = streamed_within(&seated.needing, 1, ANSWERS_WITHIN)
        .await
        .expect("the guest's song is streamed");
    let Seated {
        _host,
        mut serving,
        needing,
    } = seated;

    serving.leave();
    drop(serving);
    until("the song to be let go once its guest has gone", || {
        streamed.let_go()
    })
    .await;

    let reading = streamed.clone();
    let read = tokio::task::spawn_blocking(move || {
        let began = Instant::now();
        let mut reader = reading.reader();
        let mut tail = vec![0; 1024];

        let read = reader
            .seek(SeekFrom::Start(
                u64::try_from(6 * 1024 * 1024 - 1024).expect("an offset"),
            ))
            .and_then(|_| reader.read_exact(&mut tail));
        (read, began.elapsed())
    })
    .await
    .expect("read");
    let again = streamed_within(&needing, 1, Duration::ZERO).await;

    assert!(read.0.is_err(), "bytes the guest never sent were read");
    assert!(
        read.1 < Duration::from_secs(1),
        "a read waited on a guest gone"
    );
    assert!(!needing.streams().holds(1));
    assert!(
        again.is_none(),
        "a song whose only holder left was streamed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_is_pointed_to_no_other_guest_for_a_row_outside_the_partys_window() {
    let held = SongBytes::of(7, 400_000);
    let seated = three_seats(
        Limits::default(),
        Songs::default(),
        songs_of(&[(1_001, &held)]),
        AS_THEY_ARE,
    )
    .await;

    let began = Instant::now();
    let outside = streamed_within(&seated.needing, 99, Duration::ZERO).await;
    let answered_within = began.elapsed();
    let inside = streamed_within(&seated.needing, 1, ANSWERS_WITHIN).await;

    assert!(
        outside.is_none(),
        "a row outside the party's window was streamed"
    );
    assert!(
        answered_within < Duration::from_secs(4),
        "the host did not answer that nobody serves it"
    );
    assert_eq!(
        heard(inside.expect("the row in the window")).await,
        held.bytes
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_from_before_guests_served_points_nobody_to_another_guest_so_the_song_is_sat_out() {
    let held = SongBytes::of(7, 400_000);
    let next = SongBytes::of(9, 400_000);
    let prepared = Prepared {
        host: |party: &Party| party.as_a_build_before_guests_served(),
        serving: as_it_is,
        needing: as_it_is,
    };

    let seated = three_seats(
        Limits::default(),
        Songs::default(),
        songs_of(&[(1_001, &held), (1_002, &next)]),
        prepared,
    )
    .await;

    let first = streamed_within(&seated.needing, 1, Duration::ZERO).await;
    let began = Instant::now();
    let second = streamed_within(&seated.needing, 2, Duration::ZERO).await;
    let waited_again = began.elapsed();

    assert!(first.is_none(), "an older host pointed a guest to another");
    assert!(second.is_none());
    assert!(
        waited_again < Duration::from_secs(2),
        "a host that never answered was waited on again"
    );
    assert_eq!(held.reads.load(Ordering::Relaxed), 0);
    assert_eq!(next.reads.load(Ordering::Relaxed), 0);
    assert_eq!(seated.serving.followed().standing, Standing::InStep);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_from_before_guests_served_tells_nothing_it_holds_so_another_sits_the_song_out() {
    let held = SongBytes::of(7, 400_000);
    let prepared = Prepared {
        host: as_it_is,
        serving: |party: &Party| party.as_a_build_before_guests_served(),
        needing: as_it_is,
    };

    let seated = three_seats(
        Limits::default(),
        Songs::default(),
        songs_of(&[(1_001, &held)]),
        prepared,
    )
    .await;

    let began = Instant::now();
    let streamed = streamed_within(&seated.needing, 1, Duration::ZERO).await;

    assert!(streamed.is_none(), "an older guest served another");
    assert!(began.elapsed() < Duration::from_secs(4));
    assert_eq!(held.reads.load(Ordering::Relaxed), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_guests_each_behind_address_translation_meet_directly_once_the_host_passes_their_punches_on()
 {
    let stun = a_stun_server().await.to_string();
    let held = SongBytes::of(23, 700_000);
    let behind = |party: &Party| {
        party.offer_the_public_address_alone();
        party.learn_the_public_address_from(Some(stun.clone()));
    };
    let prepared = Prepared {
        host: as_it_is,
        serving: behind,
        needing: behind,
    };

    let seated = three_seats(
        Limits {
            relay_bytes_per_second: 0,
            ..Limits::default()
        },
        Songs::default(),
        songs_of(&[(1_001, &held)]),
        prepared,
    )
    .await;

    let streamed = streamed_within(&seated.needing, 1, ANSWERS_WITHIN)
        .await
        .expect("the guests met with no relay to fall back on");

    assert_eq!(heard(streamed).await, held.bytes);
}
