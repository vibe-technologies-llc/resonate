use std::{
    env, fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::{self, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use resonate_core::Recording;
use resonate_server::{Allowance, Limits, Server, Store};
use resonate_sync::{
    LocalPlaylistId, Refused, Server as Reached, SyncKey,
    party::PartyKey,
    shared::{
        LocalShared, MemberId, Shared, SharedCatalog, SharedSettings, SharedShown, SharedStanding,
    },
    wire::{
        FromServer, INCARNATION_VERSION, LARGEST_FRAME, LONGEST_TEXT, PROTOCOL_VERSION, Record,
        Refusal, SpaceHead, ToServer,
    },
};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};

use crate::{firefox::Firefox, scripted::Scripted};

const REQUIRED_BY: &str = "RESONATE_SERVER_PAGES_TESTS";
const SETTLES_WITHIN: Duration = Duration::from_secs(30);

fn song(title: &str) -> Recording {
    Recording {
        mbid: None,
        title: title.to_owned(),
        artist: "Ada".to_owned(),
        album: "Album".to_owned(),
        length: Some(Duration::from_secs(200)),
    }
}

#[derive(Default)]
struct Held {
    next: i64,
    lists: Vec<Row>,
    holds_nothing_named: Vec<String>,
    edited_under_the_next_write: Option<Vec<Option<Recording>>>,
    edited_after_the_next_read: Option<Vec<Option<Recording>>>,
}

struct Row {
    at: LocalPlaylistId,
    name: String,
    entries: Vec<Option<Recording>>,
    flagged: bool,
    editable: bool,
}

#[derive(Default)]
struct Shelf {
    held: Mutex<Held>,
    revision: AtomicU64,
}

impl Shelf {
    fn lacking(titles: &[&str]) -> Self {
        let shelf = Self::default();

        shelf.held.lock().holds_nothing_named =
            titles.iter().map(|title| (*title).to_owned()).collect();

        shelf
    }

    fn made(&self, name: &str, titles: &[&str]) -> LocalPlaylistId {
        let mut held = self.held.lock();

        held.next += 1;

        let at = LocalPlaylistId {
            id: held.next,
            created: held.next,
        };

        held.lists.push(Row {
            at,
            name: name.to_owned(),
            entries: titles.iter().map(|title| Some(song(title))).collect(),
            flagged: false,
            editable: true,
        });
        drop(held);
        self.revision.fetch_add(1, Ordering::Relaxed);

        at
    }

    fn edit(&self, at: LocalPlaylistId, titles: &[&str]) {
        let mut held = self.held.lock();

        if let Some(row) = held.lists.iter_mut().find(|row| row.at == at) {
            row.entries = titles.iter().map(|title| Some(song(title))).collect();
        }

        drop(held);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    fn edited_under_the_next_write(&self, titles: &[&str]) {
        self.held.lock().edited_under_the_next_write =
            Some(titles.iter().map(|title| Some(song(title))).collect());
    }

    fn edited_after_the_next_read(&self, titles: &[&str]) {
        self.held.lock().edited_after_the_next_read =
            Some(titles.iter().map(|title| Some(song(title))).collect());
    }

    fn was_edited_under_a_write(&self) -> bool {
        self.held.lock().edited_under_the_next_write.is_none()
    }

    fn renamed(&self, at: LocalPlaylistId, name: &str) {
        let mut held = self.held.lock();

        if let Some(row) = held.lists.iter_mut().find(|row| row.at == at) {
            row.name = name.to_owned();
        }

        drop(held);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    fn removed(&self, at: LocalPlaylistId) {
        self.held.lock().lists.retain(|row| row.at != at);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    fn titles_of(&self, at: LocalPlaylistId) -> Option<Vec<String>> {
        self.held
            .lock()
            .lists
            .iter()
            .find(|row| row.at == at)
            .map(|row| {
                row.entries
                    .iter()
                    .flatten()
                    .map(|recording| recording.title.clone())
                    .collect()
            })
    }

    fn named(&self, at: LocalPlaylistId) -> Option<String> {
        self.held
            .lock()
            .lists
            .iter()
            .find(|row| row.at == at)
            .map(|row| row.name.clone())
    }

    fn is_flagged(&self, at: LocalPlaylistId) -> bool {
        self.held
            .lock()
            .lists
            .iter()
            .any(|row| row.at == at && row.flagged)
    }
}

impl SharedCatalog for Shelf {
    fn shared_read(&self, at: LocalPlaylistId) -> Result<Option<LocalShared>, Refused> {
        let mut held = self.held.lock();

        let edited = held.edited_after_the_next_read.take();

        let Some(row) = held.lists.iter_mut().find(|row| row.at == at) else {
            return Ok(None);
        };
        let read = LocalShared {
            at,
            name: row.name.clone(),
            entries: row.entries.clone(),
        };

        if let Some(edited) = edited {
            row.entries = edited;
            self.revision.fetch_add(1, Ordering::Relaxed);
        }

        Ok(Some(read))
    }

    fn shared_write(
        &self,
        at: Option<LocalPlaylistId>,
        name: &str,
        entries: &[Recording],
        editable: bool,
        read: Option<&LocalShared>,
    ) -> Result<LocalShared, Refused> {
        let mut held = self.held.lock();

        if let Some(read) = read {
            let edited = held.edited_under_the_next_write.take();
            let row = held
                .lists
                .iter_mut()
                .find(|row| row.at == read.at)
                .ok_or(Refused::Overtaken)?;

            if let Some(edited) = edited {
                row.entries = edited;
            }

            if row.name != read.name || row.entries != read.entries {
                return Err(Refused::Overtaken);
            }
        }

        let kept: Vec<Option<Recording>> = entries
            .iter()
            .filter(|recording| !held.holds_nothing_named.contains(&recording.title))
            .cloned()
            .map(Some)
            .collect();
        let at = at.unwrap_or_else(|| {
            held.next += 1;

            let at = LocalPlaylistId {
                id: held.next,
                created: held.next,
            };

            held.lists.push(Row {
                at,
                name: name.to_owned(),
                entries: Vec::new(),
                flagged: true,
                editable,
            });

            at
        });
        let row = held
            .lists
            .iter_mut()
            .find(|row| row.at == at)
            .ok_or(Refused::NotHere)?;

        row.name = name.to_owned();
        row.entries.clone_from(&kept);
        row.flagged = true;
        row.editable = editable;
        drop(held);
        self.revision.fetch_add(1, Ordering::Relaxed);

        Ok(LocalShared {
            at,
            name: name.to_owned(),
            entries: kept,
        })
    }

    fn shared_flag(
        &self,
        at: LocalPlaylistId,
        editable: bool,
    ) -> Result<Option<LocalShared>, Refused> {
        let mut held = self.held.lock();

        let Some(row) = held.lists.iter_mut().find(|row| row.at == at) else {
            return Ok(None);
        };

        row.flagged = true;
        row.editable = editable;

        Ok(Some(LocalShared {
            at,
            name: row.name.clone(),
            entries: row.entries.clone(),
        }))
    }

    fn shared_unflag(&self, at: LocalPlaylistId) -> Result<(), Refused> {
        if let Some(row) = self.held.lock().lists.iter_mut().find(|row| row.at == at) {
            row.flagged = false;
        }

        Ok(())
    }

    fn shared_held_as(&self, _recording: &Recording) -> Result<Option<Recording>, Refused> {
        Ok(None)
    }

    fn shared_revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }
}

struct Hosted {
    address: SocketAddr,
    folder: PathBuf,
    runtime: Option<tokio::runtime::Runtime>,
}

impl Drop for Hosted {
    fn drop(&mut self) {
        drop(self.runtime.take());

        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn hosted(name: &str) -> Hosted {
    hosted_over(name, |_| Store::in_memory().expect("a store"))
}

fn hosted_over(name: &str, store: impl FnOnce(&Path) -> Store) -> Hosted {
    let folder = env::temp_dir().join(format!(
        "resonate-shared-{name}-{}-{}",
        process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos())
    ));

    fs::create_dir_all(&folder).expect("a scratch folder");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let listener = runtime
        .block_on(TcpListener::bind(SocketAddr::from((
            Ipv4Addr::LOCALHOST,
            0,
        ))))
        .expect("listening");
    let address = listener.local_addr().expect("an address");
    let limits = Limits {
        allowance: Allowance {
            attempts_per_minute: u32::MAX,
            ..Allowance::default()
        },
        ..Limits::default()
    };
    let server = Server::new(store(&folder), limits);

    runtime.spawn(server.serve_web(listener, None));

    Hosted {
        address,
        folder,
        runtime: Some(runtime),
    }
}

struct Person {
    shelf: Arc<Shelf>,
    shared: Shared,
}

impl Hosted {
    fn person(&self, name: &str, shelf: Shelf) -> Person {
        self.person_on(name, Arc::new(shelf))
    }

    fn person_on(&self, name: &str, shelf: Arc<Shelf>) -> Person {
        let shared = Shared::start(
            SharedSettings {
                server: Reached::At(format!("ws://{}/", self.address)),
                trusted: None,
                store: self.folder.join(format!("{name}.sqlite")),
                name: name.to_owned(),
            },
            Arc::clone(&shelf) as Arc<dyn SharedCatalog>,
        )
        .expect("started");

        Person { shelf, shared }
    }
}

struct Doorman {
    address: SocketAddr,
    _runtime: tokio::runtime::Runtime,
}

#[derive(Default)]
struct Gate {
    shut: AtomicBool,
    held: AtomicU32,
}

impl Gate {
    fn shut(&self) {
        self.shut.store(true, Ordering::Release);
    }

    fn open(&self) {
        self.shut.store(false, Ordering::Release);
    }

    fn holds_someone(&self) -> bool {
        self.held.load(Ordering::Acquire) > 0
    }

    async fn passed(&self) {
        if !self.shut.load(Ordering::Acquire) {
            return;
        }

        self.held.fetch_add(1, Ordering::AcqRel);

        while self.shut.load(Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

async fn passed_to(server: SocketAddr, mut client: TcpStream) {
    if let Ok(mut upstream) = TcpStream::connect(server).await {
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    }
}

impl Doorman {
    fn closing_then_passing_to(server: SocketAddr, clean_closes: u32) -> Self {
        let closing = AtomicU32::new(clean_closes);

        Self::answering(move |client| {
            let closes_cleanly = closing
                .try_update(Ordering::AcqRel, Ordering::Acquire, |left| {
                    left.checked_sub(1)
                })
                .is_ok();

            if closes_cleanly {
                tokio::spawn(async move {
                    if let Ok(mut socket) = tokio_tungstenite::accept_async(client).await {
                        let _ = socket.close(None).await;
                    }
                });
            } else {
                tokio::spawn(passed_to(server, client));
            }
        })
    }

    fn passing_through(gate: &Arc<Gate>, server: SocketAddr) -> Self {
        let gate = Arc::clone(gate);

        Self::answering(move |client| {
            let gate = Arc::clone(&gate);

            tokio::spawn(async move {
                gate.passed().await;
                passed_to(server, client).await;
            });
        })
    }

    fn answering(answer: impl Fn(TcpStream) + Send + 'static) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let listener = runtime
            .block_on(TcpListener::bind(SocketAddr::from((
                Ipv4Addr::LOCALHOST,
                0,
            ))))
            .expect("listening");
        let address = listener.local_addr().expect("an address");

        runtime.spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                answer(client);
            }
        });

        Self {
            address,
            _runtime: runtime,
        }
    }
}

impl Hosted {
    fn person_through(&self, name: &str, door: &Doorman) -> Person {
        self.person_reaching(name, door.address)
    }

    fn person_reaching(&self, name: &str, address: SocketAddr) -> Person {
        let shelf = Arc::new(Shelf::default());
        let shared = Shared::start(
            SharedSettings {
                server: Reached::At(format!("ws://{address}/")),
                trusted: None,
                store: self.folder.join(format!("{name}.sqlite")),
                name: name.to_owned(),
            },
            Arc::clone(&shelf) as Arc<dyn SharedCatalog>,
        )
        .expect("started");

        Person { shelf, shared }
    }
}

fn standing_after_forcing(person: &Person, until: impl Fn(SharedStanding) -> bool) -> bool {
    let deadline = Instant::now() + SETTLES_WITHIN;
    let mut ever_too_old = false;

    while Instant::now() < deadline {
        person.shared.force();

        let standing = shown_on(person).first().map(|shown| shown.standing);

        ever_too_old |= standing == Some(SharedStanding::ServerTooOld);

        if standing.is_some_and(&until) {
            break;
        }

        thread::sleep(Duration::from_millis(20));
    }

    ever_too_old
}

#[test]
fn one_clean_close_is_a_server_lost_and_not_a_server_too_old() {
    let hosted = hosted("closes");
    let door = Doorman::closing_then_passing_to(hosted.address, 2);

    let ada = hosted.person_through("Ada", &door);
    let list = ada.shelf.made("Mix", &["One"]);

    ada.shared.share(list).expect("shared");

    let ever_too_old = standing_after_forcing(&ada, |standing| standing == SharedStanding::Reached);

    assert!(!ever_too_old);
    assert_eq!(shown_on(&ada)[0].standing, SharedStanding::Reached);
}

#[test]
fn a_server_that_closes_every_connection_reads_as_too_old() {
    let hosted = hosted("closes-always");
    let door = Doorman::closing_then_passing_to(hosted.address, u32::MAX);

    let ada = hosted.person_through("Ada", &door);
    let list = ada.shelf.made("Mix", &["One"]);

    ada.shared.share(list).expect("shared");

    let ever_too_old =
        standing_after_forcing(&ada, |standing| standing == SharedStanding::ServerTooOld);

    assert!(ever_too_old);
}

fn eventually(what: &str, person: &Person, done: impl Fn() -> bool) {
    let deadline = Instant::now() + SETTLES_WITHIN;

    while !done() {
        person.shared.force();

        assert!(Instant::now() < deadline, "{what} never happened");

        thread::sleep(Duration::from_millis(100));
    }
}

fn shown_on(person: &Person) -> Vec<SharedShown> {
    person.shared.shown()
}

fn local_of(person: &Person) -> LocalPlaylistId {
    shown_on(person)
        .first()
        .and_then(|shown| shown.at)
        .expect("a list held here")
}

fn code_in(link: &str) -> String {
    link.rsplit('/')
        .next()
        .and_then(|code| code.split('?').next())
        .expect("a code")
        .to_owned()
}

fn two_sharing(
    hosted: &Hosted,
    titles: &[&str],
) -> (Person, LocalPlaylistId, Person, LocalPlaylistId) {
    two_sharing_where_ben_reaches(hosted, hosted.address, titles)
}

fn two_sharing_where_ben_reaches(
    hosted: &Hosted,
    bens_way: SocketAddr,
    titles: &[&str],
) -> (Person, LocalPlaylistId, Person, LocalPlaylistId) {
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", titles);

    let invites = ada.shared.share(list).expect("shared");

    assert!(
        invites.view.contains("server="),
        "a list on a server of its own names that server in its link"
    );
    assert!(
        !invites
            .view_page
            .as_deref()
            .expect("a page")
            .contains("resonate.tecnio.dev"),
        "a list on a server of its own is not sent to the hosted page"
    );

    let ben = hosted.person_reaching("Ben", bens_way);

    ben.shared
        .join(&code_in(&invites.edit.expect("an edit link")), None)
        .expect("joined");
    eventually("Ben's copy arriving", &ben, || {
        shown_on(&ben).first().and_then(|shown| shown.at).is_some()
    });

    let theirs = local_of(&ben);

    (ada, list, ben, theirs)
}

#[test]
fn someone_given_the_edit_link_holds_the_list_and_both_are_named_on_it() {
    let hosted = hosted("joined");
    let (ada, list, ben, theirs) = two_sharing(&hosted, &["One", "Two"]);

    eventually("the songs arriving", &ben, || {
        ben.shelf.titles_of(theirs) == Some(vec!["One".to_owned(), "Two".to_owned()])
    });

    assert_eq!(ben.shelf.named(theirs).as_deref(), Some("Mix"));
    assert!(ben.shelf.is_flagged(theirs));
    assert!(ada.shelf.is_flagged(list));

    eventually("Ada seeing Ben", &ada, || {
        shown_on(&ada)[0]
            .people
            .iter()
            .any(|person| person.name == "Ben" && !person.me)
    });
}

#[test]
fn a_person_renamed_after_joining_is_renamed_on_the_list_they_joined() {
    let hosted = hosted("named-after-joining");
    let (ada, _list, ben, _theirs) = two_sharing(&hosted, &["One"]);

    eventually("Ada seeing Ben", &ada, || {
        shown_on(&ada)[0]
            .people
            .iter()
            .any(|person| person.name == "Ben" && !person.me)
    });

    ben.shared.named("Benedict".to_owned());

    eventually("Ada seeing Benedict", &ada, || {
        let people = shown_on(&ada)[0].people.clone();
        people
            .iter()
            .any(|person| person.name == "Benedict" && !person.me)
            && !people.iter().any(|person| person.name == "Ben")
    });
}

#[test]
fn a_name_told_again_is_not_written_again_to_a_list_that_already_carries_it() {
    let hosted = hosted("named-twice");
    let (ada, _list, ben, _theirs) = two_sharing(&hosted, &["One"]);

    eventually("Ada seeing Ben", &ada, || {
        shown_on(&ada)[0]
            .people
            .iter()
            .any(|person| person.name == "Ben" && !person.me)
    });
    eventually("Ben's list settling", &ben, || shown_on(&ben)[0].owed == 0);

    ben.shared.named("Ben".to_owned());
    thread::sleep(Duration::from_millis(500));

    assert_eq!(shown_on(&ben)[0].owed, 0);
}

#[test]
fn two_people_editing_at_once_keep_both_edits() {
    let hosted = hosted("merged");
    let (ada, list, ben, theirs) = two_sharing(&hosted, &["One", "Two"]);

    eventually("the songs arriving", &ben, || {
        ben.shelf
            .titles_of(theirs)
            .is_some_and(|titles| titles.len() == 2)
    });

    ada.shelf.edit(list, &["One", "Two", "Ada's"]);
    ben.shelf.edit(theirs, &["Ben's", "One", "Two"]);

    let both = vec![
        "Ben's".to_owned(),
        "One".to_owned(),
        "Two".to_owned(),
        "Ada's".to_owned(),
    ];

    eventually("Ada holding both edits", &ada, || {
        ada.shelf.titles_of(list).as_ref() == Some(&both)
    });
    eventually("Ben holding both edits", &ben, || {
        ben.shelf.titles_of(theirs).as_ref() == Some(&both)
    });
}

#[test]
fn a_rename_reaches_the_other_person_and_a_song_removed_goes_from_both() {
    let hosted = hosted("renamed");
    let (ada, list, ben, theirs) = two_sharing(&hosted, &["One", "Two"]);

    eventually("the songs arriving", &ben, || {
        ben.shelf
            .titles_of(theirs)
            .is_some_and(|titles| titles.len() == 2)
    });

    ada.shelf.renamed(list, "Summer");
    ben.shelf.edit(theirs, &["Two"]);

    eventually("the new name arriving", &ben, || {
        ben.shelf.named(theirs).as_deref() == Some("Summer")
    });
    eventually("the removal arriving", &ada, || {
        ada.shelf.titles_of(list) == Some(vec!["Two".to_owned()])
    });
}

#[test]
fn an_edit_made_while_the_list_is_being_read_is_kept_and_reaches_the_other_person() {
    let hosted = hosted("edited-while-read");
    let gate = Arc::new(Gate::default());

    let door = Doorman::passing_through(&gate, hosted.address);
    let (ada, list, ben, theirs) =
        two_sharing_where_ben_reaches(&hosted, door.address, &["One", "Two"]);

    eventually("the songs arriving", &ben, || {
        ben.shelf
            .titles_of(theirs)
            .is_some_and(|titles| titles.len() == 2)
            && shown_on(&ben)[0].owed == 0
    });

    gate.shut();
    ada.shelf.renamed(list, "Summer");

    eventually("the new name reaching the server", &ada, || {
        let shown = &shown_on(&ada)[0];

        shown.name == "Summer" && shown.owed == 0
    });
    eventually("Ben asking the server", &ben, || gate.holds_someone());

    ben.shelf.edit(theirs, &["Two"]);
    gate.open();

    eventually("the new name arriving", &ben, || {
        ben.shelf.named(theirs).as_deref() == Some("Summer")
    });

    assert_eq!(ben.shelf.titles_of(theirs), Some(vec!["Two".to_owned()]));

    eventually("the removal arriving", &ada, || {
        ada.shelf.titles_of(list) == Some(vec!["Two".to_owned()])
    });
}

#[test]
fn someone_lacking_a_song_keeps_it_on_the_list_for_everyone_else_and_is_told_of_it() {
    let hosted = hosted("unheld");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One", "Rare", "Two"]);

    let invites = ada.shared.share(list).expect("shared");
    let ben = hosted.person("Ben", Shelf::lacking(&["Rare"]));

    ben.shared
        .join(&code_in(&invites.edit.expect("an edit link")), None)
        .expect("joined");

    eventually("Ben's copy arriving", &ben, || {
        shown_on(&ben).first().and_then(|shown| shown.at).is_some()
    });

    let theirs = local_of(&ben);

    eventually("what Ben holds arriving", &ben, || {
        ben.shelf.titles_of(theirs) == Some(vec!["One".to_owned(), "Two".to_owned()])
    });

    assert_eq!(shown_on(&ben)[0].unheld[0].title, "Rare");

    ben.shelf.edit(theirs, &["One", "Ben's", "Two"]);

    eventually("Ben's edit reaching Ada with Rare kept", &ada, || {
        ada.shelf.titles_of(list)
            == Some(vec![
                "One".to_owned(),
                "Ben's".to_owned(),
                "Rare".to_owned(),
                "Two".to_owned(),
            ])
    });
}

#[test]
fn a_view_link_follows_the_list_and_whatever_is_done_to_the_copy_it_comes_back_as_it_was() {
    let hosted = hosted("viewed");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");

    eventually("the list reaching the server", &ada, || {
        shown_on(&ada)[0].owed == 0
    });

    let viewer = hosted.person("Viewer", Shelf::default());

    viewer
        .shared
        .join(&code_in(&invites.view), None)
        .expect("joined");
    eventually("the copy arriving", &viewer, || {
        shown_on(&viewer)
            .first()
            .and_then(|shown| shown.at)
            .is_some()
    });

    let copy = local_of(&viewer);

    eventually("its songs arriving", &viewer, || {
        viewer.shelf.titles_of(copy) == Some(vec!["One".to_owned()])
    });

    assert!(!shown_on(&viewer)[0].may_edit);

    viewer.shelf.edit(copy, &["Vandalised"]);
    eventually("the copy put right", &viewer, || {
        viewer.shelf.titles_of(copy) == Some(vec!["One".to_owned()])
    });

    ada.shelf.edit(list, &["One", "Two"]);
    viewer.shared.watch(Some(shown_on(&viewer)[0].space));
    eventually("the edit reaching the viewer", &viewer, || {
        viewer.shelf.titles_of(copy) == Some(vec!["One".to_owned(), "Two".to_owned()])
    });

    assert_eq!(
        ada.shelf.titles_of(list),
        Some(vec!["One".to_owned(), "Two".to_owned()]),
        "the viewer's copy reached the list"
    );
}

#[test]
fn removing_someone_moves_everyone_else_and_leaves_them_only_the_copy_they_held() {
    let hosted = hosted("removed");
    let (ada, list, ben, theirs) = two_sharing(&hosted, &["One"]);

    eventually("Ben holding the song before he is removed", &ben, || {
        ben.shelf.titles_of(theirs) == Some(vec!["One".to_owned()])
    });

    let cal = hosted.person("Cal", Shelf::default());
    let edit = ada.shared.shown()[0].invites.edit.clone().expect("a link");

    cal.shared.join(&code_in(&edit), None).expect("joined");
    eventually("Cal's copy arriving", &cal, || {
        shown_on(&cal).first().and_then(|shown| shown.at).is_some()
    });

    let cals = local_of(&cal);

    eventually("Ada seeing them both", &ada, || {
        shown_on(&ada)[0].people.len() == 3
    });

    let space = shown_on(&ada)[0].space;
    let removed = shown_on(&ada)[0]
        .people
        .iter()
        .find(|person| person.name == "Ben")
        .map(|person| person.member);

    let fresh = ada.shared.reset(space, removed).expect("reset");

    assert_ne!(fresh.edit.as_deref(), Some(edit.as_str()));

    eventually("Ben finding himself out", &ben, || {
        shown_on(&ben).is_empty()
    });

    assert!(
        !ben.shelf.is_flagged(theirs),
        "Ben's copy stays his own list"
    );
    assert!(ben.shelf.titles_of(theirs).is_some());

    eventually("Cal moving to the new list", &cal, || {
        shown_on(&cal)
            .first()
            .is_some_and(|shown| shown.space != space)
    });

    ada.shelf.edit(list, &["One", "After"]);
    eventually("an edit after the reset reaching Cal", &cal, || {
        cal.shelf.titles_of(cals) == Some(vec!["One".to_owned(), "After".to_owned()])
    });

    assert_eq!(
        ben.shelf.titles_of(theirs),
        Some(vec!["One".to_owned()]),
        "someone removed heard an edit made after"
    );
}

fn joined_by_edit_link(hosted: &Hosted, name: &str, edit: &str) -> Person {
    let person = hosted.person(name, Shelf::default());

    person.shared.join(&code_in(edit), None).expect("joined");
    eventually("the copy arriving", &person, || {
        shown_on(&person)
            .first()
            .and_then(|shown| shown.at)
            .is_some()
    });

    person
}

fn member_of(person: &Person) -> MemberId {
    shown_on(person)[0]
        .people
        .iter()
        .find(|shown| shown.me)
        .map(|shown| shown.member)
        .expect("the person on their own list")
}

fn names_on(person: &Person) -> Vec<String> {
    let mut names: Vec<String> = shown_on(person)[0]
        .people
        .iter()
        .map(|shown| shown.name.clone())
        .collect();

    names.sort();

    names
}

#[test]
fn an_edit_made_while_the_catalog_is_being_looked_at_is_heard_at_the_next_look() {
    let hosted = hosted("edited-under-a-look");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");
    let edit = invites.edit.expect("an edit link");

    let ben = joined_by_edit_link(&hosted, "Ben", &edit);
    let bens = local_of(&ben);

    eventually("Ada's song reaching Ben", &ben, || {
        ben.shelf.titles_of(bens) == Some(vec!["One".to_owned()])
    });
    eventually("Ada seeing Ben", &ada, || {
        shown_on(&ada)[0].people.len() == 2
    });

    ada.shelf.edited_after_the_next_read(&["One", "Two"]);
    ada.shelf.edit(list, &["One"]);

    eventually("the edit made during the look reaching Ben", &ben, || {
        ada.shared.force();
        ben.shelf.titles_of(bens) == Some(vec!["One".to_owned(), "Two".to_owned()])
    });
}

#[test]
fn a_reset_seats_someone_who_joined_since_this_device_last_read_the_list() {
    let hosted = hosted("reset-joined-since");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");
    let edit = invites.edit.expect("an edit link");

    let ben = joined_by_edit_link(&hosted, "Ben", &edit);
    let bens = local_of(&ben);

    eventually("Ada's song reaching Ben", &ben, || {
        ben.shelf.titles_of(bens) == Some(vec!["One".to_owned()])
    });

    ben.shelf.edit(bens, &["One", "Two"]);

    let viewer = hosted.person("Viewer", Shelf::default());

    viewer
        .shared
        .join(&code_in(&invites.view), None)
        .expect("joined");
    eventually("Ben's song reaching the server", &viewer, || {
        let copy = shown_on(&viewer).first().and_then(|shown| shown.at);
        copy.and_then(|copy| viewer.shelf.titles_of(copy))
            == Some(vec!["One".to_owned(), "Two".to_owned()])
    });

    let space = shown_on(&ada)[0].space;

    ada.shared.reset(space, None).expect("reset");

    let fresh = shown_on(&ada)[0].space;

    assert_ne!(fresh, space);
    assert_eq!(names_on(&ada), ["Ada", "Ben"]);
    assert_eq!(
        ada.shelf.titles_of(list),
        Some(vec!["One".to_owned(), "Two".to_owned()]),
        "a song heard while resetting reached the catalog"
    );

    eventually("Ben moving to the new list", &ben, || {
        shown_on(&ben).first().map(|shown| shown.space) == Some(fresh)
    });
}

#[test]
fn a_reset_meeting_an_earlier_reset_follows_it_and_still_removes_whom_it_was_asked_to() {
    let hosted = hosted("reset-overtaken");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");
    let edit = invites.edit.expect("an edit link");
    let space = shown_on(&ada)[0].space;

    let ben = joined_by_edit_link(&hosted, "Ben", &edit);
    let cal = joined_by_edit_link(&hosted, "Cal", &edit);
    let dan = joined_by_edit_link(&hosted, "Dan", &edit);
    let eve = joined_by_edit_link(&hosted, "Eve", &edit);

    eventually("Cal seeing everyone", &cal, || {
        shown_on(&cal)[0].people.len() == 5
    });

    let bens = member_of(&ben);
    let dans = member_of(&dan);

    cal.shared.reset(space, Some(bens)).expect("Cal's reset");

    let cals_space = shown_on(&cal)[0].space;

    ada.shared.reset(space, Some(dans)).expect("Ada's reset");

    let adas_space = shown_on(&ada)[0].space;

    assert_ne!(cals_space, space);
    assert_ne!(adas_space, space);
    assert_ne!(
        adas_space, cals_space,
        "Ada followed Cal's reset and stopped there"
    );
    assert_eq!(names_on(&ada), ["Ada", "Cal", "Eve"]);

    eventually("Dan finding himself out", &dan, || {
        shown_on(&dan).is_empty()
    });
    eventually("Ben finding himself out", &ben, || {
        shown_on(&ben).is_empty()
    });
    eventually("Cal moving on to Ada's list", &cal, || {
        shown_on(&cal).first().map(|shown| shown.space) == Some(adas_space)
    });
    eventually("Eve moving on to Ada's list", &eve, || {
        shown_on(&eve).first().map(|shown| shown.space) == Some(adas_space)
    });
}

#[test]
fn a_list_left_or_deleted_here_leaves_the_others_their_copy() {
    let hosted = hosted("left");
    let (ada, list, ben, theirs) = two_sharing(&hosted, &["One"]);

    eventually("Ada seeing Ben", &ada, || {
        shown_on(&ada)[0].people.len() == 2
    });

    ben.shelf.removed(theirs);

    eventually("Ben gone from Ada's list", &ada, || {
        shown_on(&ada)[0].people.len() == 1
    });
    eventually("Ben's store letting go", &ben, || shown_on(&ben).is_empty());

    assert!(ada.shelf.titles_of(list).is_some());
}

#[test]
fn a_list_shared_with_no_server_reachable_waits_and_arrives_once_one_is() {
    let folder = env::temp_dir().join(format!(
        "resonate-shared-offline-{}-{}",
        process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos())
    ));

    fs::create_dir_all(&folder).expect("a scratch folder");

    let shelf = Arc::new(Shelf::default());
    let list = shelf.made("Mix", &["One"]);
    let shared = Shared::start(
        SharedSettings {
            server: Reached::At("ws://127.0.0.1:9/".to_owned()),
            trusted: None,
            store: folder.join("alone.sqlite"),
            name: String::new(),
        },
        Arc::clone(&shelf) as Arc<dyn SharedCatalog>,
    )
    .expect("started");

    let invites = shared.share(list).expect("sharing needs no connection");

    assert!(invites.edit.is_some());

    let person = Person { shelf, shared };

    eventually("being told the server is away", &person, || {
        shown_on(&person)[0].standing == SharedStanding::Unreached
    });

    assert!(shown_on(&person)[0].owed > 0);

    drop(person);

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn what_is_held_is_shown_the_moment_the_service_starts() {
    let hosted = hosted("started");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One"]);

    ada.shared.share(list).expect("shared");

    let Person { shelf, shared } = ada;

    drop(shared);

    let again = hosted.person_on("Ada", shelf);

    assert_eq!(
        again.shared.shown().len(),
        1,
        "the terminal reads this straight after starting, with no wait to lean on"
    );

    eventually("the restarted service reaching the server", &again, || {
        shown_on(&again)
            .first()
            .is_some_and(|shown| shown.standing == SharedStanding::Reached)
    });

    assert_eq!(shown_on(&again).len(), 1);
}

fn the_page_of(hosted: &Hosted) -> String {
    let mut asking = std::net::TcpStream::connect(hosted.address).expect("the server answers");

    asking
        .write_all(b"GET /s/ HTTP/1.1\r\nHost: resonate.test\r\n\r\n")
        .expect("asked");

    let mut answer = String::new();

    asking.read_to_string(&mut answer).expect("answered");

    answer
}

fn the_reader_on(page: &str) -> &str {
    let opening = "<script id=\"reading\">";
    let from = page.find(opening).expect("the page reads the list") + opening.len();
    let to = from + page[from..].find("</script>").expect("the reader ends");

    &page[from..to]
}

fn read_in_a_browser(hosted: &Hosted, reader: &str, code: &str) -> Option<String> {
    let script = hosted.folder.join("reading.js");

    fs::write(
        &script,
        format!(
            "{reader}\nreadShared(process.argv[2], process.argv[3]).then((read) => {{ \
             console.log(JSON.stringify(read)); process.exit(0); }});\n"
        ),
    )
    .expect("the script written");

    let ran = Command::new("node")
        .arg(&script)
        .arg(code)
        .arg(format!("ws://{}/", hosted.address))
        .output()
        .ok()?;

    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );

    Some(String::from_utf8_lossy(&ran.stdout).trim().to_owned())
}

fn a_row(title: &str) -> String {
    format!("{{\"title\":\"{title}\",\"artist\":\"Ada\",\"album\":\"Album\",\"ms\":200000}}")
}

#[test]
fn a_browser_given_either_link_opens_the_list_as_it_stands_and_a_link_nobody_shared_is_not_held() {
    if Command::new("node").arg("--version").output().is_err() {
        passed_over!("no node to stand in for a browser");
        return;
    }

    let hosted = hosted("browsed");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One", "Two", "Three"]);

    let invites = ada.shared.share(list).expect("shared");

    eventually("the list reaching the server", &ada, || {
        shown_on(&ada)[0].owed == 0
    });
    ada.shelf.edit(list, &["Three", "One"]);
    ada.shelf.renamed(list, "Road Trip");
    eventually("the edit reaching the server", &ada, || {
        ada.shared.force();
        shown_on(&ada)[0].owed == 0 && shown_on(&ada)[0].name == "Road Trip"
    });

    let page = the_page_of(&hosted);
    let reader = the_reader_on(&page);
    let stands = format!(
        "{{\"name\":\"Road Trip\",\"rows\":[{},{}]}}",
        a_row("Three"),
        a_row("One")
    );

    assert!(page.contains("connect-src 'self'"));
    assert_eq!(
        read_in_a_browser(&hosted, reader, &code_in(&invites.view)).as_deref(),
        Some(stands.as_str())
    );
    assert_eq!(
        read_in_a_browser(
            &hosted,
            reader,
            &code_in(&invites.edit.expect("an edit link"))
        )
        .as_deref(),
        Some(stands.as_str())
    );

    let nobodys = resonate_sync::shared::Access::minted()
        .and_then(|access| access.viewing())
        .expect("a key")
        .code();

    assert_eq!(
        read_in_a_browser(&hosted, reader, &nobodys).as_deref(),
        Some("{\"failed\":\"unknown\"}")
    );
    assert_eq!(
        read_in_a_browser(&hosted, reader, "V-NOT-A-CODE").as_deref(),
        Some("{\"failed\":\"unread\"}")
    );
}

#[test]
fn a_browser_given_the_link_of_a_list_shared_anew_is_told_it_moved() {
    if Command::new("node").arg("--version").output().is_err() {
        passed_over!("no node to stand in for a browser");
        return;
    }

    let hosted = hosted("browsed-moved");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");

    eventually("the list reaching the server", &ada, || {
        shown_on(&ada)[0].owed == 0
    });

    let space = shown_on(&ada)[0].space;

    ada.shared.reset(space, None).expect("reset");
    eventually("the list moving", &ada, || {
        shown_on(&ada)
            .first()
            .is_some_and(|shown| shown.space != space)
    });

    let page = the_page_of(&hosted);

    assert_eq!(
        read_in_a_browser(&hosted, the_reader_on(&page), &code_in(&invites.view)).as_deref(),
        Some("{\"failed\":\"moved\"}")
    );
}

const SONGS_PAST_A_FRAMES_SHARE: usize = 6_000;

fn a_title_deflate_hardly_shortens(seed: usize) -> String {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 ";

    let mut state = u64::try_from(seed)
        .expect("a seed")
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        | 1;
    (0..LONGEST_TEXT)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;

            let at = usize::try_from(state % LETTERS.len() as u64).expect("an index");
            char::from(LETTERS[at])
        })
        .collect()
}

fn snapshot_bytes(watching: &Store, space: resonate_sync::SpaceId) -> usize {
    watching
        .snapshot(space)
        .ok()
        .flatten()
        .map_or(0, |snapshot| snapshot.parts.iter().map(Vec::len).sum())
}

#[test]
fn a_list_past_a_frames_share_is_compacted_in_parts_and_someone_joining_reads_it_whole() {
    let kept_as = "server.sqlite";
    let hosted = hosted_over("compacted-in-parts", |folder| {
        Store::open(&folder.join(kept_as)).expect("a store")
    });

    let watching =
        Store::open(&hosted.folder.join(kept_as)).expect("the server's store, read beside it");
    let titles = (0..SONGS_PAST_A_FRAMES_SHARE)
        .map(a_title_deflate_hardly_shortens)
        .collect::<Vec<_>>();
    let held = titles.iter().map(String::as_str).collect::<Vec<_>>();

    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Long", &held);

    let invites = ada.shared.share(list).expect("shared");

    eventually("the list reaching the server", &ada, || {
        shown_on(&ada)[0].owed == 0
    });

    let space = shown_on(&ada)[0].space;
    let ben = hosted.person("Ben", Shelf::default());

    ben.shared
        .join(&code_in(&invites.edit.expect("an edit link")), None)
        .expect("joined");
    eventually(
        "the server holding a snapshot past a frame's share",
        &ben,
        || snapshot_bytes(&watching, space) > LARGEST_FRAME / 2,
    );

    let cat = hosted.person("Cat", Shelf::default());

    cat.shared
        .join(&code_in(&invites.view), None)
        .expect("joined");

    let held_by_cat = || {
        shown_on(&cat)
            .first()
            .and_then(|shown| shown.at)
            .and_then(|at| cat.shelf.titles_of(at))
            .unwrap_or_default()
    };

    eventually("the whole list reaching Cat", &cat, || {
        held_by_cat().len() == SONGS_PAST_A_FRAMES_SHARE
    });

    assert_eq!(held_by_cat(), titles);
    assert_eq!(shown_on(&ben)[0].standing, SharedStanding::Reached);
}

const RECORDS_PAST_A_COMPACTION: u64 = 600;

fn told_records_past_a_compaction() -> Vec<FromServer> {
    vec![
        FromServer::Welcome {
            online: Vec::new(),
            seen_at: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
            head: RECORDS_PAST_A_COMPACTION,
            incarnation: None,
        },
        FromServer::Records {
            entries: (1..=RECORDS_PAST_A_COMPACTION)
                .map(|seq| Record { seq, blob: None })
                .collect(),
        },
    ]
}

fn a_full_space(heard: &ToServer) -> Vec<FromServer> {
    match heard {
        ToServer::Heads { asked, .. } => vec![FromServer::Heads {
            heads: asked
                .iter()
                .map(|asked| SpaceHead {
                    space: asked.space,
                    head: RECORDS_PAST_A_COMPACTION,
                    closed: false,
                })
                .collect(),
        }],
        ToServer::Share { .. } => told_records_past_a_compaction(),
        ToServer::Append { blobs } => vec![FromServer::Appended {
            count: u32::try_from(blobs.len()).expect("a count"),
        }],

        ToServer::Compact { .. } | ToServer::Stage => {
            vec![FromServer::Refused(Refusal::SpaceFull)]
        }

        _ => Vec::new(),
    }
}

#[test]
fn a_compaction_finding_the_space_full_backs_off_and_the_round_still_ends_well() {
    let scripted = Scripted::answering(a_full_space);
    let hosted = hosted("full");

    let ada = hosted.person_reaching("Ada", scripted.address);
    let list = ada.shelf.made("Mix", &["One"]);

    ada.shared.share(list).expect("shared");

    eventually("a compaction asked", &ada, || {
        scripted
            .heard()
            .iter()
            .any(|heard| matches!(heard, ToServer::Compact { .. }))
    });
    eventually("the round ending", &ada, || {
        scripted
            .heard()
            .iter()
            .skip_while(|heard| !matches!(heard, ToServer::Compact { .. }))
            .any(|heard| *heard == ToServer::Bye)
    });
    eventually("the round shown as ended", &ada, || {
        shown_on(&ada)[0].standing == SharedStanding::Reached
    });

    let compactions = scripted
        .heard()
        .iter()
        .filter(|heard| matches!(heard, ToServer::Compact { .. } | ToServer::Stage))
        .count();

    assert_eq!(shown_on(&ada)[0].owed, 0);
    assert_eq!(compactions, 1);
}

const EVERY_SPACE_UNTOUCHED_BEFORE_NOW: i64 = i64::MAX;

fn written_by_ben(made: usize) -> String {
    format!("Ben {made}")
}

#[test]
fn a_member_back_in_a_shared_space_made_anew_and_written_past_their_cursor_reads_it_whole_and_their_own_edits_reach_the_others()
 {
    let kept_as = "server.sqlite";
    let hosted = hosted_over("made-anew", |folder| {
        Store::open(&folder.join(kept_as)).expect("a store")
    });

    let mut watching =
        Store::open(&hosted.folder.join(kept_as)).expect("the server's store, read beside it");
    let (ada, list, ben, theirs) = two_sharing(&hosted, &["One"]);

    eventually("Ada seeing Ben", &ada, || {
        shown_on(&ada)[0]
            .people
            .iter()
            .any(|person| person.name == "Ben" && !person.me)
    });
    eventually("Ben's list settling", &ben, || {
        ben.shelf.titles_of(theirs) == Some(vec!["One".to_owned()]) && shown_on(&ben)[0].owed == 0
    });

    let space = shown_on(&ada)[0].space;
    let ben_shelf = Arc::clone(&ben.shelf);

    drop(ben);

    let head_before_the_edit = watching.head(space).expect("the head").0;

    ada.shelf.edit(list, &["One", "Ada's"]);
    eventually("Ada's edit kept by the server", &ada, || {
        shown_on(&ada)[0].owed == 0
            && watching
                .head(space)
                .is_ok_and(|(head, _)| head > head_before_the_edit)
    });

    let ada_shelf = Arc::clone(&ada.shelf);

    drop(ada);

    let head_before_the_sweep = watching.head(space).expect("the head").0;
    let swept = watching
        .sweep(EVERY_SPACE_UNTOUCHED_BEFORE_NOW)
        .expect("swept");
    let ben = hosted.person_on("Ben", ben_shelf);

    eventually("Ben's list kept by the space made anew", &ben, || {
        shown_on(&ben).first().is_some_and(|shown| shown.owed == 0)
            && watching.head(space).is_ok_and(|(head, _)| head > 0)
    });

    let mut titles = vec!["One".to_owned()];

    while watching.head(space).expect("the head").0 <= head_before_the_sweep {
        let head = watching.head(space).expect("the head").0;

        titles.push(written_by_ben(titles.len()));
        ben.shelf.edit(
            theirs,
            &titles.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        eventually("another of Ben's songs kept", &ben, || {
            watching
                .head(space)
                .is_ok_and(|(written, _)| written > head)
        });
    }

    let ada = hosted.person_on("Ada", ada_shelf);

    eventually("every song of Ben's reaching Ada", &ada, || {
        ada.shelf
            .titles_of(list)
            .is_some_and(|held| titles.iter().all(|title| held.contains(title)))
    });
    eventually("Ada's edit of before reaching Ben", &ben, || {
        ben.shelf
            .titles_of(theirs)
            .is_some_and(|held| held.iter().any(|title| title == "Ada's"))
    });

    assert_eq!(swept, 1);
    assert!(titles.len() > 1);
}

#[test]
fn an_edit_landing_between_the_read_and_the_write_is_kept_and_reaches_the_other_person() {
    let hosted = hosted("edited-under-the-write");
    let (ada, list, ben, theirs) = two_sharing(&hosted, &["One"]);

    eventually("Ben's copy settling", &ben, || {
        shown_on(&ben)[0].owed == 0 && ben.shelf.titles_of(theirs) == Some(vec!["One".to_owned()])
    });

    ben.shelf.edited_under_the_next_write(&["One", "Ben's"]);
    ada.shelf.edit(list, &["One", "Ada's"]);

    let holds_every_song = |person: &Person, at: LocalPlaylistId| {
        person.shelf.titles_of(at).is_some_and(|titles| {
            ["One", "Ada's", "Ben's"]
                .iter()
                .all(|title| titles.iter().any(|held| held == title))
        })
    };

    eventually("Ada's song landing beside Ben's", &ben, || {
        ben.shelf.was_edited_under_a_write() && holds_every_song(&ben, theirs)
    });
    eventually("Ben's song reaching Ada", &ada, || {
        holds_every_song(&ada, list)
    });
}

#[derive(Default)]
struct BreaksOffAtAnAppend {
    kept: Mutex<Vec<Vec<u8>>>,
    breaks_off: AtomicBool,
}

impl BreaksOffAtAnAppend {
    fn answer(&self, heard: &ToServer) -> Vec<FromServer> {
        let head = self.kept.lock().len() as u64;

        match heard {
            ToServer::Heads { asked, .. } => vec![FromServer::Heads {
                heads: asked
                    .iter()
                    .map(|asked| SpaceHead {
                        space: asked.space,
                        head,
                        closed: false,
                    })
                    .collect(),
            }],

            ToServer::Share { after, .. } => vec![
                FromServer::Welcome {
                    online: Vec::new(),
                    seen_at: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
                    head,
                    incarnation: None,
                },
                FromServer::Records {
                    entries: (1..)
                        .zip(self.kept.lock().iter())
                        .filter(|(seq, _)| seq > after)
                        .map(|(seq, blob)| Record {
                            seq,
                            blob: Some(blob.clone()),
                        })
                        .collect(),
                },
            ],

            ToServer::Append { .. } if self.breaks_off.load(Ordering::Acquire) => {
                vec![FromServer::Refused(Refusal::Busy)]
            }

            ToServer::Append { blobs } => {
                self.kept.lock().extend(blobs.iter().cloned());

                vec![FromServer::Appended {
                    count: u32::try_from(blobs.len()).expect("a count"),
                }]
            }

            _ => Vec::new(),
        }
    }
}

#[test]
fn a_song_read_on_a_visit_broken_off_afterwards_is_written_here_all_the_same() {
    let server = Arc::new(BreaksOffAtAnAppend::default());
    let hosted = hosted("broken-off");

    let answering = Arc::clone(&server);
    let scripted = Scripted::answering(move |heard| answering.answer(heard));
    let ada = hosted.person_reaching("Ada", scripted.address);
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");

    eventually("Ada's list kept by the server", &ada, || {
        shown_on(&ada)[0].owed == 0
    });

    server.breaks_off.store(true, Ordering::Release);

    let ben = hosted.person_reaching("Ben", scripted.address);

    ben.shared
        .join(&code_in(&invites.edit.expect("an edit link")), None)
        .expect("joined");
    eventually("Ben turned away", &ben, || {
        shown_on(&ben)[0].standing == SharedStanding::TurnedAway(Refusal::Busy)
    });

    assert_eq!(
        ben.shelf.titles_of(local_of(&ben)),
        Some(vec!["One".to_owned()])
    );
}

fn a_server_before_incarnations(heard: &ToServer) -> Vec<FromServer> {
    match heard {
        ToServer::Heads { asked, .. } => vec![FromServer::Heads {
            heads: asked
                .iter()
                .map(|asked| SpaceHead {
                    space: asked.space,
                    head: 0,
                    closed: false,
                })
                .collect(),
        }],

        ToServer::Share { version, .. } if *version != PROTOCOL_VERSION => {
            vec![FromServer::Refused(Refusal::Version)]
        }

        ToServer::Share { .. } => vec![FromServer::Welcome {
            online: Vec::new(),
            seen_at: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
            head: 0,
            incarnation: None,
        }],
        ToServer::Append { blobs } => vec![FromServer::Appended {
            count: u32::try_from(blobs.len()).expect("a count"),
        }],
        _ => Vec::new(),
    }
}

fn shares_said(scripted: &Scripted) -> Vec<u16> {
    scripted
        .heard()
        .iter()
        .filter_map(|heard| match heard {
            ToServer::Share { version, .. } => Some(*version),
            _ => None,
        })
        .collect()
}

#[test]
fn a_shared_list_on_a_server_before_incarnations_is_said_at_the_first_version_from_then_on() {
    let scripted = Scripted::answering(a_server_before_incarnations);
    let hosted = hosted("before-incarnations");

    let ada = hosted.person_reaching("Ada", scripted.address);
    let list = ada.shelf.made("Mix", &["One"]);

    ada.shared.share(list).expect("shared");
    eventually(
        "the list sent to a server before incarnations",
        &ada,
        || {
            shown_on(&ada)
                .first()
                .is_some_and(|shown| shown.standing == SharedStanding::Reached && shown.owed == 0)
        },
    );

    let first = shares_said(&scripted);

    ada.shelf.edit(list, &["One", "Two"]);
    eventually("the edit sent too", &ada, || {
        shares_said(&scripted).len() > first.len()
            && shown_on(&ada)
                .first()
                .is_some_and(|shown| shown.standing == SharedStanding::Reached && shown.owed == 0)
    });

    let then = shares_said(&scripted);

    assert_eq!(first, [INCARNATION_VERSION, PROTOCOL_VERSION]);
    assert_eq!(
        then,
        [INCARNATION_VERSION, PROTOCOL_VERSION, PROTOCOL_VERSION]
    );
}

fn written_by_ada(made: usize) -> String {
    format!("Ada {made}")
}

#[test]
fn a_viewer_back_at_a_shared_space_made_anew_and_written_past_their_cursor_reads_it_whole() {
    let kept_as = "server.sqlite";
    let hosted = hosted_over("viewed-anew", |folder| {
        Store::open(&folder.join(kept_as)).expect("a store")
    });

    let mut watching =
        Store::open(&hosted.folder.join(kept_as)).expect("the server's store, read beside it");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");

    eventually("the list reaching the server", &ada, || {
        shown_on(&ada)[0].owed == 0
    });

    let viewer = hosted.person("Viewer", Shelf::default());

    viewer
        .shared
        .join(&code_in(&invites.view), None)
        .expect("joined");
    eventually("the viewer's copy arriving", &viewer, || {
        shown_on(&viewer)
            .first()
            .and_then(|shown| shown.at)
            .is_some_and(|copy| viewer.shelf.titles_of(copy) == Some(vec!["One".to_owned()]))
    });

    let space = shown_on(&ada)[0].space;
    let copy = local_of(&viewer);
    let viewer_shelf = Arc::clone(&viewer.shelf);

    drop(viewer);

    let head_before_the_edit = watching.head(space).expect("the head").0;

    ada.shelf.edit(list, &["One", "Ada's"]);
    eventually("Ada's edit kept by the server", &ada, || {
        shown_on(&ada)[0].owed == 0
            && watching
                .head(space)
                .is_ok_and(|(head, _)| head > head_before_the_edit)
    });

    let ada_shelf = Arc::clone(&ada.shelf);

    drop(ada);

    let head_before_the_sweep = watching.head(space).expect("the head").0;
    let swept = watching
        .sweep(EVERY_SPACE_UNTOUCHED_BEFORE_NOW)
        .expect("swept");
    let ada = hosted.person_on("Ada", ada_shelf);

    eventually("Ada's list kept by the space made anew", &ada, || {
        shown_on(&ada).first().is_some_and(|shown| shown.owed == 0)
            && watching.head(space).is_ok_and(|(head, _)| head > 0)
    });

    let mut titles = vec!["One".to_owned(), "Ada's".to_owned()];

    while watching.head(space).expect("the head").0 <= head_before_the_sweep {
        let head = watching.head(space).expect("the head").0;

        titles.push(written_by_ada(titles.len()));
        ada.shelf
            .edit(list, &titles.iter().map(String::as_str).collect::<Vec<_>>());
        eventually("another of Ada's songs kept", &ada, || {
            watching
                .head(space)
                .is_ok_and(|(written, _)| written > head)
        });
    }

    let viewer = hosted.person_on("Viewer", viewer_shelf);

    eventually("the whole remade list reaching the viewer", &viewer, || {
        viewer
            .shelf
            .titles_of(copy)
            .is_some_and(|held| titles.iter().all(|title| held.contains(title)))
    });

    assert_eq!(swept, 1);
    assert!(titles.len() > 2);
    assert_eq!(shown_on(&viewer)[0].owed, 0);
}

fn a_viewed_server_before_incarnations(heard: &ToServer) -> Vec<FromServer> {
    match heard {
        ToServer::Heads { asked, .. } => vec![FromServer::Heads {
            heads: asked
                .iter()
                .map(|asked| SpaceHead {
                    space: asked.space,
                    head: 1,
                    closed: false,
                })
                .collect(),
        }],

        ToServer::View { version, .. } if *version != PROTOCOL_VERSION => {
            vec![FromServer::Refused(Refusal::Version)]
        }

        ToServer::View { .. } => vec![FromServer::Welcome {
            online: Vec::new(),
            seen_at: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
            head: 0,
            incarnation: None,
        }],
        heard => a_server_before_incarnations(heard),
    }
}

fn views_said(scripted: &Scripted) -> Vec<u16> {
    scripted
        .heard()
        .iter()
        .filter_map(|heard| match heard {
            ToServer::View { version, .. } => Some(*version),
            _ => None,
        })
        .collect()
}

#[test]
fn a_view_link_on_a_server_before_incarnations_is_said_at_the_first_version_from_then_on() {
    let scripted = Scripted::answering(a_viewed_server_before_incarnations);
    let hosted = hosted("viewed-before-incarnations");

    let ada = hosted.person_reaching("Ada", scripted.address);
    let list = ada.shelf.made("Mix", &["One"]);

    let invites = ada.shared.share(list).expect("shared");
    let viewer = hosted.person_reaching("Viewer", scripted.address);

    viewer
        .shared
        .join(&code_in(&invites.view), None)
        .expect("joined");
    eventually(
        "the list viewed on a server before incarnations",
        &viewer,
        || {
            shown_on(&viewer)
                .first()
                .is_some_and(|shown| shown.standing == SharedStanding::Reached)
        },
    );

    let first = views_said(&scripted);

    eventually("the list viewed again", &viewer, || {
        views_said(&scripted).len() > first.len()
    });

    let then = views_said(&scripted);

    assert_eq!(first, [INCARNATION_VERSION, PROTOCOL_VERSION]);
    assert!(
        then[first.len()..]
            .iter()
            .all(|version| *version == PROTOCOL_VERSION),
        "{then:?}"
    );
}

const WHAT_THE_LIST_PAGE_SHOWS: &str = "return { \
     hidden: document.getElementById(\"list\").hidden, \
     name: document.getElementById(\"name\").textContent, \
     songs: Array.from(document.querySelectorAll(\"#songs b\"), (title) => title.textContent), \
     code: document.getElementById(\"code\").textContent, \
     open: document.getElementById(\"open\").getAttribute(\"href\") };";

const WHAT_THE_PARTY_PAGE_SHOWS: &str = "return { \
     code: document.getElementById(\"code\").textContent, \
     open: document.getElementById(\"open\").getAttribute(\"href\") };";

#[test]
fn firefox_runs_both_pages_under_their_policy_and_shows_the_list_a_real_link_names() {
    if let Some(absent) = Firefox::unavailable() {
        absent.passed_over();
        return;
    }

    let hosted = hosted("firefox");
    let ada = hosted.person("Ada", Shelf::default());
    let list = ada.shelf.made("Mix", &["One", "Two", "Three"]);

    let invites = ada.shared.share(list).expect("shared");

    eventually("the list reaching the server", &ada, || {
        shown_on(&ada)[0].owed == 0
    });

    let list_page = invites.view_page.expect("a page for the list");
    let list_code = code_in(&invites.view);
    let party = PartyKey::FirstToClaim(SyncKey::minted().expect("a key"));
    let party_page = party
        .web_link(Some(&format!("ws://{}/", hosted.address)))
        .expect("a page for the party");

    let mut firefox = Firefox::headless(&hosted.folder.join("firefox"));

    firefox.open(&list_page);

    let listed = firefox.until("the list shown", WHAT_THE_LIST_PAGE_SHOWS, |shown| {
        shown["hidden"] == false
    });

    firefox.open(&party_page);

    let invited = firefox.page_says(WHAT_THE_PARTY_PAGE_SHOWS);
    let violations = firefox.policy_violations();

    assert!(list_page.starts_with(&format!("http://{}/s/#", hosted.address)));
    assert_eq!(listed["name"], "Mix");
    assert_eq!(listed["songs"], json!(["One", "Two", "Three"]));
    assert_eq!(listed["code"], list_code.as_str());
    assert!(
        listed["open"]
            .as_str()
            .is_some_and(|open| open.starts_with(&format!("resonate://shared/{list_code}?server=")))
    );
    assert_eq!(invited["code"], party.code().as_str());
    assert!(invited["open"].as_str().is_some_and(|open| {
        open.starts_with(&format!("resonate://party/{}?server=", party.code()))
    }));
    assert!(violations.is_empty(), "{violations:#?}");
}
