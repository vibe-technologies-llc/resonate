use std::{
    env, fs,
    io::{Cursor, Read, Seek, SeekFrom},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use resonate_core::{
    Chromaprint, Mbid, RemoteTrust, SharedHeard, SharedLyricsfile, SharedPrint, SharedRecognition,
    WholeFile, ZoneId,
};
use resonate_sync::{
    Broadcast, Change, Consultable, ConsultedAnswer, Consulting, Controlled, Controlling, DeviceId,
    ExportDeclined, ExportFetched, ExportHeld, ExportPart, ExportReceiving, ExportWanted,
    FetchOutcome, Follow, KeptAnswer, MIRROR_EXPIRES_AFTER, Me, Nearby, OfferedExport, Permille,
    Platform, RemoteCommand, RemotePlayback, RemoteRow, RemoteZone, Server, Settings, Standing,
    Sync, SyncKey, TransferState, Uncontrolled, Watched,
    faults::{self, Told},
};

use crate::shelf::{Shelf, song};

const SETTLES_WITHIN: Duration = Duration::from_secs(40);
const NO_SERVER_HERE: &str = "127.0.0.1:9";
const REQUIRED_BY: &str = "RESONATE_SYNC_NEARBY_TESTS";
const MDNS_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MULTICAST_PROBE: &[u8] = b"resonate multicast probe";
const MULTICAST_PROBE_TRIES: usize = 3;
const MULTICAST_PROBE_WAITS: Duration = Duration::from_millis(700);

fn scratch(name: &str) -> PathBuf {
    let folder = env::temp_dir().join(format!(
        "resonate-nearby-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos())
    ));

    fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

fn device(
    folder: &Path,
    key: &SyncKey,
    name: &str,
    shelf: Arc<Shelf>,
    told: Option<&Sync>,
) -> Sync {
    device_following(folder, key, name, shelf, told, Follow::default())
}

fn device_following(
    folder: &Path,
    key: &SyncKey,
    name: &str,
    shelf: Arc<Shelf>,
    told: Option<&Sync>,
    follow: Follow,
) -> Sync {
    device_through(
        folder,
        key,
        name,
        shelf,
        told,
        follow,
        Server::At(NO_SERVER_HERE.into()),
    )
}

fn device_through(
    folder: &Path,
    key: &SyncKey,
    name: &str,
    shelf: Arc<Shelf>,
    told: Option<&Sync>,
    follow: Follow,
    server: Server,
) -> Sync {
    let told = told
        .and_then(Sync::nearby_port)
        .map(|port| SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .into_iter()
        .collect();
    started_through(
        folder,
        key,
        name,
        shelf,
        Nearby {
            broadcast: Some(Broadcast { port: 0, told }),
            bonjour: false,
        },
        follow,
        server,
    )
}

fn device_told(
    folder: &Path,
    key: &SyncKey,
    name: &str,
    shelf: Arc<Shelf>,
    told: &[&Sync],
    follow: Follow,
) -> Sync {
    let told = told
        .iter()
        .filter_map(|sync| sync.nearby_port())
        .map(|port| SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .collect();
    started_through(
        folder,
        key,
        name,
        shelf,
        Nearby {
            broadcast: Some(Broadcast { port: 0, told }),
            bonjour: false,
        },
        follow,
        Server::At(NO_SERVER_HERE.into()),
    )
}

fn following_favourites() -> Follow {
    Follow {
        favourites: true,
        ..Follow::default()
    }
}

fn rows_from(sync: &Sync, from: DeviceId) -> Vec<(String, TransferState)> {
    sync.shown()
        .transfers
        .into_iter()
        .filter(|transfer| transfer.from == from)
        .map(|transfer| (transfer.recording.title, transfer.state))
        .collect()
}

fn device_over_ipv6(
    folder: &Path,
    key: &SyncKey,
    name: &str,
    shelf: Arc<Shelf>,
    told: Option<&Sync>,
) -> Sync {
    let told = told
        .and_then(Sync::nearby_port)
        .map(|port| SocketAddr::from((Ipv6Addr::LOCALHOST, port)))
        .into_iter()
        .collect();
    started(
        folder,
        key,
        name,
        shelf,
        Nearby {
            broadcast: Some(Broadcast { port: 0, told }),
            bonjour: false,
        },
    )
}

fn ipv6_loopback_here() -> bool {
    UdpSocket::bind((Ipv6Addr::LOCALHOST, 0)).is_ok()
}

fn started(folder: &Path, key: &SyncKey, name: &str, shelf: Arc<Shelf>, nearby: Nearby) -> Sync {
    started_following(folder, key, name, shelf, nearby, Follow::default())
}

fn started_following(
    folder: &Path,
    key: &SyncKey,
    name: &str,
    shelf: Arc<Shelf>,
    nearby: Nearby,
    follow: Follow,
) -> Sync {
    started_through(
        folder,
        key,
        name,
        shelf,
        nearby,
        follow,
        Server::At(NO_SERVER_HERE.into()),
    )
}

fn started_through(
    folder: &Path,
    key: &SyncKey,
    name: &str,
    shelf: Arc<Shelf>,
    nearby: Nearby,
    follow: Follow,
    server: Server,
) -> Sync {
    let settings = Settings {
        server,
        trusted: None,
        stun: None,
        key: key.clone(),
        me: Me {
            name: name.into(),
            platform: Platform::Linux,
        },
        follow,
        ledger: folder.join(format!("{name}.sqlite")),
        staging: folder.join(format!("{name}-staging")),
        transfers_allowed: true,
        relay_only: false,
        nearby: Some(nearby),
    };
    Sync::start(settings, shelf).expect("started")
}

fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + SETTLES_WITHIN;

    while !done() {
        assert!(Instant::now() < deadline, "{what} never happened");

        thread::sleep(Duration::from_millis(100));
    }
}

fn passed_over(why: &str) {
    assert!(
        env::var(REQUIRED_BY).as_deref() != Ok("required"),
        "{why}, and {REQUIRED_BY} asks for it"
    );

    eprintln!("skipped: {why}");
}

fn without_a_network() -> bool {
    let without = !on_a_network();

    if without {
        passed_over("no non-loopback IPv4 interface");
    }

    without
}

fn without_ipv6_loopback() -> bool {
    let without = !ipv6_loopback_here();

    if without {
        passed_over("no IPv6 loopback address");
    }

    without
}

fn lan_addresses_v4() -> Vec<Ipv4Addr> {
    if_addrs::get_if_addrs()
        .map(|interfaces| {
            interfaces
                .iter()
                .filter(|interface| !interface.is_loopback())
                .filter_map(|interface| match interface.ip() {
                    IpAddr::V4(address) => Some(address),
                    IpAddr::V6(_) => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn multicast_is_delivered() -> bool {
    let Ok(receiver) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return false;
    };
    let Ok(sender) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return false;
    };

    let joined = lan_addresses_v4()
        .iter()
        .filter(|address| receiver.join_multicast_v4(&MDNS_GROUP, address).is_ok())
        .count();
    let Ok(port) = receiver.local_addr().map(|address| address.port()) else {
        return false;
    };

    if joined == 0
        || sender.set_multicast_loop_v4(true).is_err()
        || receiver
            .set_read_timeout(Some(MULTICAST_PROBE_WAITS))
            .is_err()
    {
        return false;
    }

    let mut buffer = [0u8; 64];

    (0..MULTICAST_PROBE_TRIES).any(|_| {
        sender.send_to(MULTICAST_PROBE, (MDNS_GROUP, port)).is_ok()
            && receiver
                .recv_from(&mut buffer)
                .is_ok_and(|(length, _)| &buffer[..length] == MULTICAST_PROBE)
    })
}

fn without_multicast() -> bool {
    let without = !multicast_is_delivered();

    if without {
        passed_over("no multicast datagram reached a socket joined on a LAN interface");
    }

    without
}

fn on_a_network() -> bool {
    if_addrs::get_if_addrs().is_ok_and(|interfaces| {
        interfaces
            .iter()
            .any(|interface| !interface.is_loopback() && interface.ip().is_ipv4())
    })
}

fn nearby_of(sync: &Sync, name: &str) -> bool {
    sync.shown()
        .devices
        .iter()
        .any(|seen| seen.name == name && seen.nearby)
}

fn holds_title(shelf: &Shelf, title: &str) -> bool {
    shelf
        .inside
        .lock()
        .songs
        .iter()
        .any(|(recording, _)| recording.title == title)
}

#[test]
fn two_devices_of_one_key_on_one_network_sync_without_a_server() {
    let folder = scratch("pair");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf.make_playlist("Summer", &["A", "B"]);
    phone_shelf.make_playlist("Commute", &["A"]);
    desk_shelf.favour_here("B", true);

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
    );

    eventually("the desk's playlist reaching the phone", || {
        phone_shelf.playlist_named("Summer").is_some()
    });
    eventually("the phone's playlist reaching the desk", || {
        desk_shelf.playlist_named("Commute").is_some()
    });
    eventually("the desk seeing the phone nearby", || {
        desk.shown()
            .devices
            .iter()
            .any(|seen| seen.name == "Phone" && seen.nearby && seen.online)
    });

    assert_ne!(phone.shown().standing, Standing::Connected);

    phone.fetch(vec![song("B")], desk.device());
    eventually("the song arriving over the network", || {
        holds_title(&phone_shelf, "B")
    });
    eventually("the playlist taking the song in", || {
        phone_shelf.playlist_named("Summer").expect("held").1 == ["A", "B"]
    });
    eventually("the favourite taking the song in", || {
        phone_shelf.favourite_titles() == ["B"]
    });

    let (on_phone, _) = phone_shelf.playlist_named("Summer").expect("held");

    phone_shelf.rename_playlist(on_phone, "Summer days");
    eventually("the rename reaching the desk", || {
        desk_shelf.playlist_named("Summer days").is_some()
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_cover_one_device_holds_reaches_another_lacking_it_and_one_neither_holds_stays_missing() {
    let folder = scratch("covers");
    let key = SyncKey::minted().expect("a key");
    let held = Mbid::new("b84ee12a-09ef-421b-82de-0441a926375b").expect("mbid");
    let lacking = Mbid::new("a5bdf1b3-0cd8-3a1e-9e3a-0a4b1a4c4f0e").expect("mbid");
    let picture = vec![0xff, 0xd8, 0xff, 0xe0, 7, 7, 7];
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf
        .inside
        .lock()
        .covers
        .insert(held.as_str().to_owned(), picture.clone());
    phone_shelf.inside.lock().uncovered = vec![held.clone(), lacking.clone()];

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
    );

    eventually("the cover reaching the phone", || {
        phone_shelf.inside.lock().covers.get(held.as_str()) == Some(&picture)
    });

    assert!(
        !phone_shelf
            .inside
            .lock()
            .covers
            .contains_key(lacking.as_str())
    );
    assert!(
        !desk_shelf
            .inside
            .lock()
            .covers
            .contains_key(lacking.as_str())
    );

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

const ANSWERED_AT: u64 = 1_790_000_002;

#[derive(Default)]
struct Consulted {
    answers: Mutex<Vec<(Vec<u8>, Vec<u8>)>>,
    kept: Mutex<Vec<KeptAnswer>>,
    marks: Mutex<Vec<(DeviceId, u64)>>,
    copy: Mutex<Option<(String, Vec<u8>)>>,
    sought: Arc<Mutex<Vec<u64>>>,
}

impl Consultable for Consulted {
    fn consult(&self, asked: &[u8]) -> Option<ConsultedAnswer> {
        self.answers
            .lock()
            .iter()
            .find(|(question, _)| question == asked)
            .map(|(_, answer)| ConsultedAnswer {
                answer: answer.clone(),
                at: ANSWERED_AT,
            })
    }

    fn kept_after(&self, after: u64, most: usize, _: DeviceId) -> Vec<KeptAnswer> {
        self.kept
            .lock()
            .iter()
            .filter(|kept| kept.seq > after)
            .take(most)
            .cloned()
            .collect()
    }

    fn kept_mark(&self, device: DeviceId) -> u64 {
        self.marks
            .lock()
            .iter()
            .find(|(held, _)| *held == device)
            .map_or(0, |(_, mark)| *mark)
    }

    fn take_kept(&self, device: DeviceId, answers: Vec<KeptAnswer>, mark: u64) {
        let mut kept = self.kept.lock();

        for answer in answers {
            if !kept.iter().any(|held| held.key == answer.key) {
                let seq = kept.len() as u64 + 1;

                kept.push(KeptAnswer { seq, ..answer });
            }
        }

        let mut marks = self.marks.lock();

        marks.retain(|(held, _)| *held != device);
        marks.push((device, mark));
    }

    fn export(&self, part: ExportPart) -> Option<OfferedExport> {
        let (dump, bytes) = self.copy.lock().clone()?;
        (part == ExportPart::Copy).then(|| OfferedExport {
            dump,
            sequence: 0,
            size: bytes.len() as u64,
            reader: Box::new(Noting {
                inner: Cursor::new(bytes),
                sought: Arc::clone(&self.sought),
            }),
        })
    }
}

struct Noting {
    inner: Cursor<Vec<u8>>,
    sought: Arc<Mutex<Vec<u64>>>,
}

impl Read for Noting {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buffer)
    }
}

impl Seek for Noting {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        if let SeekFrom::Start(offset) = to {
            self.sought.lock().push(offset);
        }
        self.inner.seek(to)
    }
}

const PARTIAL_BYTES: usize = 100 * 1024;

fn copy_of_the_export(length: usize) -> Vec<u8> {
    (0..length)
        .map(|at| u8::try_from((at * 31 + at / 7) % 251).unwrap_or(0))
        .collect()
}

#[test]
fn a_copy_of_musicbrainz_one_device_holds_reaches_another_whole_resumed_or_not_at_all() {
    let folder = scratch("exported");
    let key = SyncKey::minted().expect("a key");
    let bytes = copy_of_the_export(300 * 1024);
    let dump = "20261111-002335".to_owned();
    let desk_answers = Arc::new(Consulted::default());

    *desk_answers.copy.lock() = Some((dump.clone(), bytes.clone()));

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );

    desk.consult_with(Arc::clone(&desk_answers) as Arc<dyn Consultable>);

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::new(Shelf::holding(&["A"])),
        Some(&desk),
    );

    phone.consult_with(Arc::new(Consulted::default()) as Arc<dyn Consultable>);

    let staged = folder.join("phone-musicbrainz.sqlite.part");
    let noted = folder.join("phone-musicbrainz.sqlite.from");

    let wanted = |held: Option<ExportHeld>| ExportWanted {
        part: ExportPart::Copy,
        held,
        staged: staged.clone(),
        noted: noted.clone(),
    };
    let receiving = Arc::new(ExportReceiving::default());
    let held = ExportHeld {
        dump: dump.clone(),
        sequence: 0,
    };

    eventually("the phone meeting the desk", || {
        phone
            .shown()
            .devices
            .iter()
            .any(|device| device.online && !device.this)
    });

    let whole = phone
        .ask_for_export(desk.device(), wanted(None), Arc::clone(&receiving))
        .answer();
    let fetched = fs::read(&staged).expect("the copy received");
    let so_far = receiving.so_far();

    assert_eq!(whole, ExportFetched::Whole(held.clone()));
    assert_eq!(fetched, bytes);
    assert_eq!(so_far, (bytes.len() as u64, bytes.len() as u64));
    assert!(!noted.exists());
    assert_eq!(*desk_answers.sought.lock(), [0]);

    fs::write(&staged, &bytes[..PARTIAL_BYTES]).expect("a partial");
    fs::write(
        &noted,
        format!("{} {} 0 {dump}", desk.device(), bytes.len()),
    )
    .expect("its note");

    let resumed = phone
        .ask_for_export(desk.device(), wanted(None), Arc::clone(&receiving))
        .answer();
    let after_resuming = fs::read(&staged).expect("the copy resumed");

    assert_eq!(resumed, ExportFetched::Whole(held.clone()));
    assert_eq!(after_resuming, bytes);
    assert_eq!(*desk_answers.sought.lock(), [0, PARTIAL_BYTES as u64]);

    fs::write(&staged, b"of another export").expect("a stale partial");
    fs::write(
        &noted,
        format!("{} {} 0 20260901-000000", desk.device(), bytes.len()),
    )
    .expect("its note");

    let started_over = phone
        .ask_for_export(desk.device(), wanted(None), Arc::clone(&receiving))
        .answer();
    let after_starting_over = fs::read(&staged).expect("the copy fetched again");

    assert_eq!(started_over, ExportFetched::Whole(held.clone()));
    assert_eq!(after_starting_over, bytes);

    let already = phone
        .ask_for_export(desk.device(), wanted(Some(held)), Arc::clone(&receiving))
        .answer();
    let unheld = desk
        .ask_for_export(phone.device(), wanted(None), receiving)
        .answer();

    assert_eq!(already, ExportFetched::AlreadyHeld);
    assert_eq!(unheld, ExportFetched::NotHeld);

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_export_the_asker_declines_moves_no_byte_and_one_called_off_leaves_no_part() {
    let folder = scratch("declined");
    let key = SyncKey::minted().expect("a key");
    let bytes = copy_of_the_export(300 * 1024);
    let dump = "20261111-002335".to_owned();
    let desk_answers = Arc::new(Consulted::default());

    *desk_answers.copy.lock() = Some((dump.clone(), bytes.clone()));

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );

    desk.consult_with(Arc::clone(&desk_answers) as Arc<dyn Consultable>);

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::new(Shelf::holding(&["A"])),
        Some(&desk),
    );

    phone.consult_with(Arc::new(Consulted::default()) as Arc<dyn Consultable>);

    let staged = folder.join("phone-musicbrainz.sqlite.part");
    let noted = folder.join("phone-musicbrainz.sqlite.from");

    let wanted = || ExportWanted {
        part: ExportPart::Copy,
        held: None,
        staged: staged.clone(),
        noted: noted.clone(),
    };
    let judged = Arc::new(Mutex::new(Vec::new()));
    let judging = Arc::clone(&judged);
    let no_room = Arc::new(ExportReceiving::judged_by(move |offered, remaining| {
        judging.lock().push((offered.clone(), remaining));
        Err(ExportDeclined::NoRoom { remaining })
    }));
    let not_newer = Arc::new(ExportReceiving::judged_by(|_, _| {
        Err(ExportDeclined::NotNewer)
    }));
    let called_off = Arc::new(ExportReceiving::default());

    eventually("the phone meeting the desk", || {
        phone
            .shown()
            .devices
            .iter()
            .any(|device| device.online && !device.this)
    });

    fs::write(&staged, &bytes[..PARTIAL_BYTES]).expect("a partial");
    fs::write(
        &noted,
        format!("{} {} 0 {dump}", desk.device(), bytes.len()),
    )
    .expect("its note");

    let without_room = phone
        .ask_for_export(desk.device(), wanted(), no_room)
        .answer();
    let partial_kept = fs::read(&staged).expect("the partial kept");
    let note_kept = noted.exists();

    let older = phone
        .ask_for_export(desk.device(), wanted(), not_newer)
        .answer();

    called_off.call_off();

    let off = phone
        .ask_for_export(desk.device(), wanted(), called_off)
        .answer();

    assert_eq!(
        without_room,
        ExportFetched::Declined(ExportDeclined::NoRoom {
            remaining: (bytes.len() - PARTIAL_BYTES) as u64
        })
    );
    assert_eq!(
        *judged.lock(),
        [(
            ExportHeld {
                dump: dump.clone(),
                sequence: 0
            },
            (bytes.len() - PARTIAL_BYTES) as u64
        )]
    );
    assert_eq!(partial_kept, &bytes[..PARTIAL_BYTES]);
    assert!(note_kept);
    assert_eq!(older, ExportFetched::Declined(ExportDeclined::NotNewer));
    assert_eq!(off, ExportFetched::CalledOff);
    assert!(!staged.exists());
    assert!(!noted.exists());

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_lookup_is_answered_by_a_device_that_can_and_the_answers_a_device_kept_reach_another() {
    let folder = scratch("consulted");
    let key = SyncKey::minted().expect("a key");
    let desk_answers = Arc::new(Consulted::default());

    desk_answers
        .answers
        .lock()
        .push((b"who sang lantern".to_vec(), b"tideline".to_vec()));
    desk_answers.kept.lock().extend([
        KeptAnswer {
            seq: 1,
            at: 1_790_000_000,
            key: b"first".to_vec(),
            packed: b"one".to_vec(),
        },
        KeptAnswer {
            seq: 2,
            at: 1_790_000_001,
            key: b"second".to_vec(),
            packed: b"two".to_vec(),
        },
    ]);

    let phone_answers = Arc::new(Consulted::default());

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );

    desk.consult_with(Arc::clone(&desk_answers) as Arc<dyn Consultable>);

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::new(Shelf::holding(&["A"])),
        Some(&desk),
    );

    phone.consult_with(Arc::clone(&phone_answers) as Arc<dyn Consultable>);

    eventually("the desk's kept answers reaching the phone", || {
        phone_answers.kept.lock().len() == 2
    });

    let answered = phone
        .ask_to_consult(desk.device(), b"who sang lantern".to_vec())
        .answer(SETTLES_WITHIN);
    let unknown = phone
        .ask_to_consult(desk.device(), b"who sang slow water".to_vec())
        .answer(SETTLES_WITHIN);
    let unasked = desk
        .ask_to_consult(phone.device(), b"who sang lantern".to_vec())
        .answer(SETTLES_WITHIN);

    assert_eq!(
        answered,
        Consulting::Answered {
            answer: b"tideline".to_vec(),
            at: Some(ANSWERED_AT),
        }
    );
    assert_eq!(unknown, Consulting::Unconsulted);
    assert_eq!(unasked, Consulting::Unconsulted);
    assert_eq!(phone_answers.kept_mark(desk.device()), 2);
    assert_eq!(phone_answers.kept.lock()[1].packed, b"two".to_vec());

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_lyricsfile_one_device_holds_reaches_another_lacking_it_and_one_neither_holds_stays_missing() {
    let folder = scratch("lyricsfiles");
    let key = SyncKey::minted().expect("a key");
    let held = song("Slow Water");
    let lacking = song("Time");
    let lyricsfile = SharedLyricsfile {
        text: "[00:01.00]Sunlight the fireflies".into(),
        synced: true,
        document: "version: '1.0'".into(),
    };
    let desk_shelf = Arc::new(Shelf::holding(&["Slow Water", "Time"]));
    let phone_shelf = Arc::new(Shelf::holding(&["Slow Water", "Time"]));

    desk_shelf
        .inside
        .lock()
        .lyricsfiles
        .push((held.clone(), lyricsfile.clone()));
    phone_shelf.inside.lock().lacking_lyricsfiles = vec![held.clone(), lacking.clone()];

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
    );

    eventually("the lyricsfile reaching the phone", || {
        phone_shelf
            .inside
            .lock()
            .lyricsfiles
            .iter()
            .any(|(recording, told)| recording.title == held.title && *told == lyricsfile)
    });

    assert!(
        !phone_shelf
            .inside
            .lock()
            .lyricsfiles
            .iter()
            .any(|(recording, _)| recording.title == lacking.title)
    );
    assert_eq!(desk_shelf.inside.lock().lyricsfiles.len(), 1);

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_print_and_its_recognition_one_device_holds_reach_another_lacking_them_and_one_neither_holds_stays_missing()
 {
    let folder = scratch("prints");
    let key = SyncKey::minted().expect("a key");
    let held = WholeFile {
        packets: 0xfeed,
        frames: 8_000_000,
        rate: 44_100,
    };
    let lacking = WholeFile {
        packets: 0xbeef,
        frames: 9_000_000,
        rate: 48_000,
    };
    let print = SharedPrint {
        print: Chromaprint::new("AQADtEmSJEmSJEmS", Duration::from_secs(181)).expect("a print"),
        recognition: Some(SharedRecognition::Heard(SharedHeard {
            recording: Mbid::new("b84ee12a-09ef-421b-82de-0441a926375b").expect("mbid"),
            score: 96,
            title: "Slow Water".into(),
            artist: Some("Example Band".into()),
        })),
    };
    let desk_shelf = Arc::new(Shelf::holding(&["Slow Water"]));
    let phone_shelf = Arc::new(Shelf::holding(&["Slow Water"]));

    desk_shelf.inside.lock().prints.push((held, print.clone()));
    phone_shelf.inside.lock().lacking_prints = vec![held, lacking];

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
    );

    eventually("the print reaching the phone", || {
        phone_shelf
            .inside
            .lock()
            .prints
            .iter()
            .any(|(file, told)| *file == held && *told == print)
    });

    assert!(
        !phone_shelf
            .inside
            .lock()
            .prints
            .iter()
            .any(|(file, _)| *file == lacking)
    );
    assert_eq!(desk_shelf.inside.lock().prints.len(), 1);

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_run_stopped_while_held_elsewhere_is_over_when_the_stop_returns() {
    const WAITED_AT_MOST: Duration = Duration::from_secs(30);
    const OVER_AT_ONCE: Duration = Duration::from_secs(2);

    let folder = scratch("stopped");
    let key = SyncKey::minted().expect("a key");

    let desk = Arc::new(device_through(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&[])),
        None,
        Follow::default(),
        Server::Nowhere,
    ));
    let elsewhere = Arc::clone(&desk);
    let stranger = DeviceId::minted().expect("a device");

    desk.stop();

    let asked_at = Instant::now();
    let answered = elsewhere
        .ask_to_consult(stranger, Vec::new())
        .answer(WAITED_AT_MOST);
    let waited = asked_at.elapsed();

    drop(elsewhere);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);

    assert!(matches!(answered, Consulting::Unanswered));
    assert!(
        waited < OVER_AT_ONCE,
        "a stopped run waited {waited:?} to answer"
    );
}

#[test]
fn two_devices_told_to_use_no_server_stand_nearby_and_owe_nothing_once_they_have_told_each_other() {
    let folder = scratch("serverless");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf.make_playlist("Summer", &["A", "B"]);
    phone_shelf.make_playlist("Commute", &["A"]);

    let desk = device_through(
        &folder,
        &key,
        "Desk",
        Arc::clone(&desk_shelf),
        None,
        Follow::default(),
        Server::Nowhere,
    );
    let phone = device_through(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        Follow::default(),
        Server::Nowhere,
    );

    assert_eq!(desk.shown().standing, Standing::Nearby);
    assert_eq!(phone.shown().standing, Standing::Nearby);

    eventually("the desk's playlist reaching the phone", || {
        phone_shelf.playlist_named("Summer").is_some()
    });
    eventually("the phone's playlist reaching the desk", || {
        desk_shelf.playlist_named("Commute").is_some()
    });
    eventually("both owing nothing once told", || {
        desk.shown().owed == 0 && phone.shown().owed == 0 && desk.shown().settled
    });

    assert_eq!(desk.shown().standing, Standing::Nearby);

    let (on_phone, _) = phone_shelf.playlist_named("Summer").expect("held");

    phone_shelf.rename_playlist(on_phone, "Summer days");
    eventually("the rename reaching the desk", || {
        desk_shelf.playlist_named("Summer days").is_some()
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

fn names_playlist(told: &Told, name: &str) -> bool {
    told.changes.iter().any(|change| {
        matches!(change, Change::Playlist(note) if note.body.as_ref().is_some_and(|body| body.name == name))
    })
}

#[test]
fn a_change_whose_tell_failed_reaches_a_device_still_connected_without_meeting_it_again() {
    let folder = scratch("retold");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf.make_playlist("Summer", &["A"]);
    phone_shelf.make_playlist("Commute", &["A"]);

    let desk = device_through(
        &folder,
        &key,
        "Desk",
        Arc::clone(&desk_shelf),
        None,
        Follow::default(),
        Server::Nowhere,
    );
    let phone = device_through(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        Follow::default(),
        Server::Nowhere,
    );

    eventually("the desk's playlist reaching the phone", || {
        phone_shelf.playlist_named("Summer").is_some()
    });
    eventually("the phone's playlist reaching the desk", || {
        desk_shelf.playlist_named("Commute").is_some()
    });

    let tells = faults::watch_tells_to(phone.device());

    tells.fail_next(1);
    desk_shelf.make_playlist("Later", &["A"]);
    eventually("the tell of the new playlist failing", || {
        !tells.failed().is_empty()
    });
    eventually("the new playlist reaching the phone all the same", || {
        phone_shelf.playlist_named("Later").is_some()
    });

    let failed = tells.failed();
    let told = tells.told();

    assert_eq!(failed.len(), 1);
    assert!(names_playlist(&failed[0], "Later"));
    assert!(
        told.iter()
            .all(|told| told.connection == failed[0].connection)
    );
    assert!(
        told.iter()
            .any(|told| told.whole && names_playlist(told, "Later"))
    );

    drop(tells);
    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_change_the_other_device_took_is_not_told_it_again_while_still_owed() {
    let folder = scratch("taken-once");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf.make_playlist("Summer", &["A"]);
    phone_shelf.make_playlist("Commute", &["A"]);

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
    );

    eventually("the desk's playlist reaching the phone", || {
        phone_shelf.playlist_named("Summer").is_some()
    });
    eventually("the phone's playlist reaching the desk", || {
        desk_shelf.playlist_named("Commute").is_some()
    });

    let tells = faults::watch_tells_to(phone.device());

    desk_shelf.make_playlist("Later", &["A"]);
    eventually("the new playlist reaching the phone", || {
        phone_shelf.playlist_named("Later").is_some()
    });
    desk_shelf.make_playlist("Later still", &["A"]);
    eventually("the next playlist reaching the phone", || {
        phone_shelf.playlist_named("Later still").is_some()
    });

    let told = tells.told();

    assert!(desk.shown().owed > 0);
    assert!(tells.failed().is_empty());
    assert_eq!(
        told.iter()
            .filter(|told| names_playlist(told, "Later"))
            .count(),
        1
    );
    assert!(told.iter().all(|told| !told.whole));

    drop(tells);
    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_device_of_another_key_on_the_network_meets_nobody() {
    let folder = scratch("strangers");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let stranger_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf.make_playlist("Private", &["A"]);

    let desk = device(
        &folder,
        &SyncKey::minted().expect("a key"),
        "Desk",
        Arc::clone(&desk_shelf),
        None,
    );
    let stranger = device(
        &folder,
        &SyncKey::minted().expect("a key"),
        "Stranger",
        Arc::clone(&stranger_shelf),
        Some(&desk),
    );

    thread::sleep(Duration::from_secs(2));

    assert!(stranger_shelf.playlist_named("Private").is_none());
    assert!(desk.shown().devices.iter().all(|seen| !seen.nearby));
    assert!(stranger.shown().devices.iter().all(|seen| !seen.nearby));

    drop(stranger);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_device_told_another_by_its_platform_meets_it_by_the_record_alone() {
    if without_a_network() {
        return;
    }

    let folder = scratch("platform");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.make_playlist("Evening", &["A"]);

    let desk = started(
        &folder,
        &key,
        "Desk",
        Arc::clone(&desk_shelf),
        Nearby::told_by_the_platform(),
    );
    let phone = started(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Nearby::told_by_the_platform(),
    );
    let desk_record = desk.nearby_record().expect("a record of the desk");
    let phone_record = phone.nearby_record().expect("a record of the phone");

    phone.nearby_heard(&desk_record);
    desk.nearby_heard(&phone_record);

    eventually("the playlist reaching the phone", || {
        phone_shelf.playlist_named("Evening").is_some()
    });
    eventually("the phone seeing the desk nearby", || {
        nearby_of(&phone, "Desk")
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_device_meets_another_that_only_it_has_heard_of_whichever_dials_first() {
    if without_a_network() {
        return;
    }

    let folder = scratch("one-way");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.make_playlist("Morning", &["A"]);

    let desk = started(
        &folder,
        &key,
        "Desk",
        Arc::clone(&desk_shelf),
        Nearby::told_by_the_platform(),
    );
    let phone = started(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Nearby::told_by_the_platform(),
    );
    let desk_record = desk.nearby_record().expect("a record of the desk");

    phone.nearby_heard(&desk_record);

    eventually(
        "the playlist reaching the phone told of the desk alone",
        || phone_shelf.playlist_named("Morning").is_some(),
    );
    eventually("the desk seeing the phone it was never told of", || {
        nearby_of(&desk, "Phone")
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_favourite_learned_after_meeting_is_fetched_without_a_restart() {
    let folder = scratch("favourite-after");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.favour_here("A", true);

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        Follow {
            favourites: true,
            ..Follow::default()
        },
    );

    eventually("the favoured song reaching the phone", || {
        holds_title(&phone_shelf, "A")
    });
    desk_shelf.favour_here("B", true);
    eventually("a song favoured later reaching the phone", || {
        holds_title(&phone_shelf, "B")
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_record_of_another_code_is_passed_over() {
    let folder = scratch("stranger-record");
    let desk = started(
        &folder,
        &SyncKey::minted().expect("a key"),
        "Desk",
        Arc::new(Shelf::holding(&[])),
        Nearby::told_by_the_platform(),
    );
    let stranger = started(
        &folder,
        &SyncKey::minted().expect("a key"),
        "Stranger",
        Arc::new(Shelf::holding(&[])),
        Nearby::told_by_the_platform(),
    );
    let Some(stranger_record) = stranger.nearby_record() else {
        drop(stranger);
        drop(desk);
        passed_over("no address a record of this device could name");

        let _ = fs::remove_dir_all(&folder);

        return;
    };

    desk.nearby_heard(&stranger_record);
    desk.nearby_heard("not a record");
    thread::sleep(Duration::from_secs(1));

    assert!(desk.shown().devices.iter().all(|seen| !seen.nearby));

    drop(stranger);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn two_devices_advertising_over_bonjour_find_each_other() {
    if without_a_network() || without_multicast() {
        return;
    }

    let folder = scratch("bonjour");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.make_playlist("Night", &["A"]);

    let bonjour = Nearby {
        broadcast: None,
        bonjour: true,
    };

    let desk = started(
        &folder,
        &key,
        "Desk",
        Arc::clone(&desk_shelf),
        bonjour.clone(),
    );
    let phone = started(&folder, &key, "Phone", Arc::clone(&phone_shelf), bonjour);

    eventually("the playlist reaching the phone over Bonjour", || {
        phone_shelf.playlist_named("Night").is_some()
    });
    eventually("the desk seeing the phone nearby", || {
        nearby_of(&desk, "Phone")
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn two_devices_told_of_each_other_over_ipv6_alone_meet_and_sync() {
    if without_ipv6_loopback() {
        return;
    }

    let folder = scratch("ipv6");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf.make_playlist("Summer", &["A", "B"]);

    let desk = device_over_ipv6(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_over_ipv6(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
    );

    eventually("the desk's playlist reaching the phone over IPv6", || {
        phone_shelf.playlist_named("Summer").is_some()
    });
    eventually("the desk seeing the phone nearby", || {
        nearby_of(&desk, "Phone")
    });

    phone.fetch(vec![song("B")], desk.device());
    eventually("the song arriving over IPv6", || {
        holds_title(&phone_shelf, "B")
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_device_is_followed_by_one_run_at_a_time_however_many_records_arrive_meanwhile() {
    let folder = scratch("one-follow");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.favour_here("A", true);
    desk_shelf.opening.shut();

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the phone asking the desk for the favoured song", || {
        desk_shelf.inside.lock().opened > 0
    });

    for name in ["One", "Two", "Three"] {
        desk_shelf.make_playlist(name, &["A"]);
        eventually("the playlist reaching the phone", || {
            phone_shelf.playlist_named(name).is_some()
        });
    }

    thread::sleep(Duration::from_millis(1500));

    let listed_meanwhile = desk_shelf.inside.lock().listed;

    desk_shelf.opening.open();

    assert_eq!(listed_meanwhile, 1);

    eventually("the favoured song reaching the phone", || {
        holds_title(&phone_shelf, "A")
    });

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_song_another_device_landed_meanwhile_leaves_no_row_for_the_device_that_sent_nothing() {
    let folder = scratch("landed-meanwhile");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let laptop_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.favour_here("A", true);
    desk_shelf.favour_here("B", true);
    desk_shelf.opening.shut();
    laptop_shelf.listing.shut();

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the phone asking the desk for the favoured song", || {
        desk_shelf.inside.lock().opened > 0
    });

    let laptop = device_told(
        &folder,
        &key,
        "Laptop",
        Arc::clone(&laptop_shelf),
        &[&desk, &phone],
        Follow::default(),
    );

    eventually("the phone asking what the laptop holds", || {
        laptop_shelf.inside.lock().listed > 0
    });
    desk_shelf.opening.open();
    eventually("the song reaching the phone from the desk", || {
        holds_title(&phone_shelf, "A")
    });
    laptop_shelf.listing.open();
    eventually("the other song reaching the phone from the laptop", || {
        holds_title(&phone_shelf, "B")
    });

    assert_eq!(
        rows_from(&phone, laptop.device()),
        [("B".to_owned(), TransferState::Landed)]
    );
    assert_eq!(
        rows_from(&phone, desk.device()),
        [("A".to_owned(), TransferState::Landed)]
    );

    drop(laptop);
    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_song_passed_over_while_another_device_fetched_it_is_fetched_once_that_one_fails() {
    let folder = scratch("passed-over");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let laptop_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.opening.shut();

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let laptop = device(
        &folder,
        &key,
        "Laptop",
        Arc::clone(&laptop_shelf),
        Some(&desk),
    );

    let phone = device_told(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        &[&desk, &laptop],
        Follow::default(),
    );

    eventually("the phone meeting both", || {
        nearby_of(&phone, "Desk") && nearby_of(&phone, "Laptop")
    });
    phone.fetch(vec![song("A")], desk.device());
    eventually("the desk asked for the song", || {
        desk_shelf.inside.lock().opened > 0
    });
    phone.fetch(vec![song("A"), song("B")], laptop.device());
    eventually("the laptop's other song reaching the phone", || {
        holds_title(&phone_shelf, "B")
    });
    desk_shelf.inside.lock().refuses_opening = true;
    desk_shelf.opening.open();

    eventually(
        "the song passed over reaching the phone from the laptop",
        || holds_title(&phone_shelf, "A"),
    );

    assert!(rows_from(&phone, laptop.device()).contains(&("A".to_owned(), TransferState::Landed)));

    drop(phone);
    drop(laptop);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_asked_fetch_answers_each_song_as_it_arrived_or_was_held_already() {
    let folder = scratch("asked-outcomes");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A", "C"]));
    let phone_shelf = Arc::new(Shelf::holding(&["C"]));

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_told(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        &[&desk],
        Follow::default(),
    );

    eventually("the phone meeting the desk", || nearby_of(&phone, "Desk"));

    let outcomes = phone
        .ask_to_fetch(vec![song("A"), song("C")], desk.device())
        .outcomes();

    assert_eq!(
        outcomes,
        [
            (song("A"), FetchOutcome::Arrived),
            (song("C"), FetchOutcome::AlreadyHeld)
        ]
    );
    assert!(holds_title(&phone_shelf, "A"));

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_asked_song_another_fetch_holds_is_answered_as_claimed_and_the_rest_as_they_arrive() {
    let folder = scratch("asked-claimed");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let laptop_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.opening.shut();

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let laptop = device(
        &folder,
        &key,
        "Laptop",
        Arc::clone(&laptop_shelf),
        Some(&desk),
    );

    let phone = device_told(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        &[&desk, &laptop],
        Follow::default(),
    );

    eventually("the phone meeting both", || {
        nearby_of(&phone, "Desk") && nearby_of(&phone, "Laptop")
    });
    phone.fetch(vec![song("A")], desk.device());
    eventually("the desk asked for the song", || {
        desk_shelf.inside.lock().opened > 0
    });

    let outcomes = phone
        .ask_to_fetch(vec![song("A"), song("B")], laptop.device())
        .outcomes();

    assert_eq!(
        outcomes,
        [
            (song("A"), FetchOutcome::Claimed),
            (song("B"), FetchOutcome::Arrived)
        ]
    );

    desk_shelf.opening.open();

    drop(phone);
    drop(laptop);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_asked_fetch_from_a_device_that_went_away_is_answered_as_unreachable() {
    let folder = scratch("asked-unreachable");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_told(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        &[&desk],
        Follow::default(),
    );

    eventually("the phone meeting the desk", || nearby_of(&phone, "Desk"));

    let gone = desk.device();

    drop(desk);

    let started = Instant::now();
    let outcomes = phone.ask_to_fetch(vec![song("A")], gone).outcomes();

    assert_eq!(outcomes, [(song("A"), FetchOutcome::Unreachable)]);
    assert!(started.elapsed() < SETTLES_WITHIN);
    assert!(!holds_title(&phone_shelf, "A"));

    drop(phone);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_song_deleted_from_the_app_is_not_followed_and_sync_now_clears_the_mark() {
    let folder = scratch("deleted-here");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.favour_here("A", true);
    phone_shelf.inside.lock().deleted_here = vec!["A".into()];

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the phone meeting the desk", || {
        phone
            .shown()
            .devices
            .iter()
            .any(|seen| seen.name == "Desk" && seen.nearby && seen.online)
    });
    thread::sleep(Duration::from_secs(1));

    assert!(!holds_title(&phone_shelf, "A"));
    assert!(phone.shown().transfers.is_empty());

    phone.force();

    eventually("the song fetched once the mark is cleared", || {
        holds_title(&phone_shelf, "A")
    });

    assert!(phone_shelf.inside.lock().deleted_here.is_empty());

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_song_deleted_from_the_app_after_a_follow_listed_it_is_not_fetched_back() {
    let folder = scratch("deleted-meanwhile");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.favour_here("A", true);
    phone_shelf.inside.lock().deleted_after_the_first_look = vec!["A".into()];

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the phone meeting the desk", || {
        phone
            .shown()
            .devices
            .iter()
            .any(|seen| seen.name == "Desk" && seen.nearby && seen.online)
    });
    eventually("the song to be looked at", || {
        phone_shelf
            .inside
            .lock()
            .deleted_after_the_first_look
            .is_empty()
    });
    thread::sleep(Duration::from_secs(1));

    assert!(!holds_title(&phone_shelf, "A"));
    assert!(phone.shown().transfers.is_empty());

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_asked_song_passed_over_while_a_follow_weighed_its_deletion_is_fetched_once_the_follow_skips_it()
 {
    let folder = scratch("asked-during-deletion-check");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.favour_here("A", true);
    phone_shelf.inside.lock().deleted_after_the_first_look = vec!["A".into()];
    phone_shelf.weighing.shut();

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the follow weighing the song's deletion", || {
        phone_shelf.inside.lock().weighed > 0
    });
    phone.fetch(vec![song("A")], desk.device());
    thread::sleep(Duration::from_secs(1));

    assert!(!holds_title(&phone_shelf, "A"));

    phone_shelf.weighing.open();

    eventually(
        "the asked song landing once the follow let go of it",
        || holds_title(&phone_shelf, "A"),
    );

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_song_deleted_from_every_device_is_not_followed_back_from_one_that_kept_it_even_after_sync_now()
{
    let folder = scratch("deleted-everywhere");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A", "B"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));

    desk_shelf.favour_here("A", true);
    desk_shelf.favour_here("B", true);
    desk_shelf.inside.lock().refuses_deletions = true;
    phone_shelf.delete_everywhere("A");

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the other favourite followed", || {
        holds_title(&phone_shelf, "B")
    });
    eventually("the deletion told", || {
        phone_shelf.inside.lock().to_tell.is_empty()
    });
    phone.force();
    thread::sleep(Duration::from_secs(2));

    assert!(!holds_title(&phone_shelf, "A"));
    assert!(holds_title(&desk_shelf, "A"));

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_song_refused_at_landing_is_not_fetched_again_after_a_restart() {
    let folder = scratch("refused-kept");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&[]));

    desk_shelf.favour_here("A", true);
    phone_shelf.inside.lock().refuses_landing = true;

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);
    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the landing refused", || {
        rows_from(&phone, desk.device()) == [("A".to_owned(), TransferState::Failed)]
    });
    drop(phone);

    let (opened, listed) = {
        let inside = desk_shelf.inside.lock();
        (inside.opened, inside.listed)
    };

    let phone = device_following(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
        following_favourites(),
    );

    eventually("the phone following the desk again", || {
        desk_shelf.inside.lock().listed > listed
    });
    thread::sleep(Duration::from_secs(1));

    assert_eq!(desk_shelf.inside.lock().opened, opened);
    assert!(phone.shown().transfers.is_empty());

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

const MIRRORED_REVISION: u64 = 5;

struct Stage {
    zone: Mutex<RemoteZone>,
    told: Mutex<Vec<RemoteCommand>>,
    queue_now: Mutex<u64>,
    seen: Mutex<Vec<Option<u64>>>,
}

impl Stage {
    fn paused() -> Self {
        Self {
            zone: Mutex::new(RemoteZone {
                zone: ZoneId::FIRST,
                name: "Living room".into(),
                playback: RemotePlayback::Paused,
                playing: Some(0),
                position: Duration::from_secs(30),
                length: Some(Duration::from_secs(300)),
                volume: Permille::WHOLE,
                queue_length: 2,
                first_row: 0,
                rows: vec![
                    RemoteRow {
                        title: "Slow Water".into(),
                        artist: "Example Band".into(),
                        length: Some(Duration::from_secs(300)),
                    },
                    RemoteRow {
                        title: "Time".into(),
                        artist: "Example Band".into(),
                        length: None,
                    },
                ],
                queue_revision: Some(MIRRORED_REVISION),
            }),
            told: Mutex::new(Vec::new()),
            queue_now: Mutex::new(MIRRORED_REVISION),
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl Controlled for Stage {
    fn zones(&self) -> Vec<RemoteZone> {
        vec![self.zone.lock().clone()]
    }

    fn control(&self, zone: ZoneId, command: RemoteCommand) -> Result<(), Uncontrolled> {
        if zone != ZoneId::FIRST {
            return Err(Uncontrolled::NoSuchZone);
        }

        self.seen.lock().push(None);
        self.applied(command)
    }

    fn control_if_the_queue_is_still(
        &self,
        zone: ZoneId,
        revision: u64,
        command: RemoteCommand,
    ) -> Result<(), Uncontrolled> {
        if zone != ZoneId::FIRST {
            return Err(Uncontrolled::NoSuchZone);
        }

        self.seen.lock().push(Some(revision));

        if revision != *self.queue_now.lock() {
            return Err(Uncontrolled::QueueMoved);
        }
        self.applied(command)
    }
}

impl Stage {
    fn applied(&self, command: RemoteCommand) -> Result<(), Uncontrolled> {
        self.told.lock().push(command);

        let mut held = self.zone.lock();

        match command {
            RemoteCommand::Play => held.playback = RemotePlayback::Playing,
            RemoteCommand::Volume(volume) => held.volume = volume,

            RemoteCommand::Remove(row) if row >= held.rows.len() => {
                return Err(Uncontrolled::NoSuchRow);
            }

            _ => {}
        }
        Ok(())
    }
}

#[test]
fn an_edit_by_row_names_the_queue_it_was_aimed_at_and_is_refused_once_that_queue_moved() {
    let folder = scratch("revised");
    let key = SyncKey::minted().expect("a key");
    let stage = Arc::new(Stage::paused());

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );

    desk.control_with(
        Arc::clone(&stage) as Arc<dyn Controlled>,
        RemoteTrust::Everything,
    );

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::new(Shelf::holding(&["A"])),
        Some(&desk),
    );

    eventually("the phone meeting the desk", || nearby_of(&phone, "Desk"));
    phone.watch(desk.device());
    eventually("the desk's queue revision mirrored on the phone", || {
        phone.watched(desk.device()).mirror().is_some_and(|mirror| {
            mirror.zones.first().and_then(|zone| zone.queue_revision) == Some(MIRRORED_REVISION)
        })
    });

    let played = phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Play);
    let jumped = phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Jump(1));

    *stage.queue_now.lock() += 1;

    let removed_after_an_edit_there =
        phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Remove(1));

    assert_eq!(played, Controlling::Done);
    assert_eq!(jumped, Controlling::Done);
    assert_eq!(removed_after_an_edit_there, Controlling::NoSuchRow);
    assert_eq!(
        *stage.seen.lock(),
        [None, Some(MIRRORED_REVISION), Some(MIRRORED_REVISION)]
    );
    assert_eq!(
        *stage.told.lock(),
        [RemoteCommand::Play, RemoteCommand::Jump(1)]
    );

    let edited_since = MIRRORED_REVISION + 1;

    stage.zone.lock().queue_revision = Some(edited_since);
    eventually("the edited queue's revision mirrored on the phone", || {
        phone.watched(desk.device()).mirror().is_some_and(|mirror| {
            mirror.zones.first().and_then(|zone| zone.queue_revision) == Some(edited_since)
        })
    });

    let removed_as_drawn_before_the_mirror_landed = phone
        .ask_to_control(
            desk.device(),
            ZoneId::FIRST,
            RemoteCommand::Remove(1),
            Some(MIRRORED_REVISION),
        )
        .answer();

    assert_eq!(
        removed_as_drawn_before_the_mirror_landed,
        Controlling::NoSuchRow
    );
    assert_eq!(stage.seen.lock().last(), Some(&Some(MIRRORED_REVISION)));
    assert_eq!(
        *stage.told.lock(),
        [RemoteCommand::Play, RemoteCommand::Jump(1)]
    );

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_device_drives_the_zones_another_plays_and_sees_them_change_as_far_as_it_is_trusted() {
    let folder = scratch("remote");
    let key = SyncKey::minted().expect("a key");
    let desk_shelf = Arc::new(Shelf::holding(&["A"]));
    let phone_shelf = Arc::new(Shelf::holding(&["A"]));
    let stage = Arc::new(Stage::paused());

    let desk = device(&folder, &key, "Desk", Arc::clone(&desk_shelf), None);

    desk.control_with(
        Arc::clone(&stage) as Arc<dyn Controlled>,
        RemoteTrust::Everything,
    );

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::clone(&phone_shelf),
        Some(&desk),
    );

    eventually("the phone meeting the desk", || nearby_of(&phone, "Desk"));

    phone.watch(desk.device());
    eventually("the desk's zone mirrored on the phone", || {
        phone.watched(desk.device()).mirror().is_some_and(|mirror| {
            mirror.zones.len() == 1 && mirror.zones[0].playback == RemotePlayback::Paused
        })
    });

    let played = phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Play);
    let quieter = phone.control(
        desk.device(),
        ZoneId::FIRST,
        RemoteCommand::Volume(Permille::new(400)),
    );
    let elsewhere = phone.control(
        desk.device(),
        ZoneId::new(9).expect("a zone"),
        RemoteCommand::Pause,
    );
    let past_the_end = phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Remove(5));

    assert_eq!(played, Controlling::Done);
    assert_eq!(quieter, Controlling::Done);
    assert_eq!(elsewhere, Controlling::NoSuchZone);
    assert_eq!(past_the_end, Controlling::NoSuchRow);

    eventually("the change mirrored back to the phone", || {
        phone.watched(desk.device()).mirror().is_some_and(|mirror| {
            mirror.zones[0].playback == RemotePlayback::Playing
                && mirror.zones[0].volume == Permille::new(400)
        })
    });

    desk.trust(RemoteTrust::Transport);

    let removed = phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Remove(1));
    let skipped = phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Next);

    assert_eq!(removed, Controlling::Untrusted);
    assert_eq!(skipped, Controlling::Done);

    desk.trust(RemoteTrust::Nothing);

    let paused = phone.control(desk.device(), ZoneId::FIRST, RemoteCommand::Pause);

    assert_eq!(paused, Controlling::Untrusted);

    eventually("the watch refused once nothing is trusted", || {
        phone.watched(desk.device()) == Watched::Refused(Controlling::Untrusted)
    });

    let asked_of_the_phone = desk.control(phone.device(), ZoneId::FIRST, RemoteCommand::Play);

    assert_eq!(asked_of_the_phone, Controlling::Uncontrollable);
    assert_eq!(
        *stage.told.lock(),
        [
            RemoteCommand::Play,
            RemoteCommand::Volume(Permille::new(400)),
            RemoteCommand::Remove(5),
            RemoteCommand::Next,
        ]
    );

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_mirror_expires_once_its_device_goes_quiet_and_a_fresh_one_is_live_again() {
    let folder = scratch("quiet");
    let key = SyncKey::minted().expect("a key");
    let stage = Arc::new(Stage::paused());

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );
    let desk_id = desk.device();

    desk.control_with(
        Arc::clone(&stage) as Arc<dyn Controlled>,
        RemoteTrust::Everything,
    );

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::new(Shelf::holding(&["A"])),
        Some(&desk),
    );
    let live = || {
        phone.watch(desk_id);
        matches!(phone.watched(desk_id), Watched::Mirrored(_))
    };
    let expired = || {
        phone.watch(desk_id);
        matches!(phone.watched(desk_id), Watched::Expired { .. })
    };

    eventually("the phone meeting the desk", || nearby_of(&phone, "Desk"));
    eventually("the desk's zone mirrored on the phone", live);

    drop(desk);

    let gone_at = Instant::now();

    eventually("the mirror expired once the desk went quiet", expired);

    let expired_within = gone_at.elapsed();
    let kept = phone.watched(desk_id);

    assert!(expired_within <= MIRROR_EXPIRES_AFTER + Duration::from_secs(1));
    assert_eq!(
        kept.mirror().map(|mirror| mirror.zones.len()),
        Some(1),
        "the last mirror is kept to be shown as expired"
    );

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        Some(&phone),
    );

    desk.control_with(
        Arc::clone(&stage) as Arc<dyn Controlled>,
        RemoteTrust::Everything,
    );
    eventually("a fresh mirror from the desk back again", live);

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_paused_device_is_told_again_so_its_mirror_never_expires_while_the_link_stands() {
    let folder = scratch("paused-told-again");
    let key = SyncKey::minted().expect("a key");
    let stage = Arc::new(Stage::paused());

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );
    let desk_id = desk.device();

    desk.control_with(
        Arc::clone(&stage) as Arc<dyn Controlled>,
        RemoteTrust::Everything,
    );

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::new(Shelf::holding(&["A"])),
        Some(&desk),
    );
    let heard = || {
        phone.watch(desk_id);
        match phone.watched(desk_id) {
            Watched::Mirrored(mirror) => Some(mirror.heard_at),
            _ => None,
        }
    };

    eventually("the phone meeting the desk", || nearby_of(&phone, "Desk"));
    eventually("the desk's zone mirrored on the phone", || {
        heard().is_some()
    });

    let first_heard = heard().expect("a mirror heard");
    let until = Instant::now() + MIRROR_EXPIRES_AFTER + Duration::from_secs(3);

    while Instant::now() < until {
        assert!(
            heard().is_some(),
            "a paused desk's mirror expired while the link stood"
        );

        thread::sleep(Duration::from_millis(100));
    }

    let last_heard = heard().expect("a mirror heard");

    assert!(last_heard > first_heard);
    assert!(last_heard.elapsed() < MIRROR_EXPIRES_AFTER);

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_device_back_after_its_asker_stopped_waiting_is_never_told_that_command() {
    let folder = scratch("lapsed");
    let key = SyncKey::minted().expect("a key");
    let stage = Arc::new(Stage::paused());

    let desk_away = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );
    let desk_id = desk_away.device();

    drop(desk_away);

    let phone = device(
        &folder,
        &key,
        "Phone",
        Arc::new(Shelf::holding(&["A"])),
        None,
    );

    let given_up = phone.ask_to_control(desk_id, ZoneId::FIRST, RemoteCommand::Play, None);
    let still_awaited = phone.ask_to_control(
        desk_id,
        ZoneId::FIRST,
        RemoteCommand::Volume(Permille::new(400)),
        None,
    );

    drop(given_up);

    let desk = device(
        &folder,
        &key,
        "Desk",
        Arc::new(Shelf::holding(&["A"])),
        Some(&phone),
    );

    desk.control_with(
        Arc::clone(&stage) as Arc<dyn Controlled>,
        RemoteTrust::Everything,
    );

    let quieter = still_awaited.answer();
    let paused = phone.control(desk_id, ZoneId::FIRST, RemoteCommand::Pause);

    assert_eq!(desk.device(), desk_id);
    assert_eq!(quieter, Controlling::Done);
    assert_eq!(paused, Controlling::Done);
    assert_eq!(
        *stage.told.lock(),
        [
            RemoteCommand::Volume(Permille::new(400)),
            RemoteCommand::Pause
        ]
    );

    drop(phone);
    drop(desk);

    let _ = fs::remove_dir_all(&folder);
}
