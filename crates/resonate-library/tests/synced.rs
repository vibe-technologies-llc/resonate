use std::{
    collections::BTreeSet,
    env, fs,
    io::{Cursor, Read},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use resonate_analysis::Watch;
use resonate_core::{
    Answer, Answered, AnswersMark, Chromaprint, Link, Mbid, MediaLocation, Recording,
};
use resonate_library::{
    Agreement, Album, AlbumQuery, CoverArt, Credit, Cut, DeliveryFolder, Direction, HeardAs,
    HeardElsewhere, HeldTags, HistoryFrom, ImageFormat, ImportOptions, Layout, Library,
    ListeningService, LyricText, Medium, OrganiseOptions, PlaylistLink, Release, ReleaseTrack,
    Removal, Result, SavedQuery, ScanOptions, ScanStats, SongFiled, SortOrder, Sources,
    SyncedQueryBody, TrackQuery, Trashes, Upkeep, Vault, WAITS, Window,
};

const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const BITS: u16 = 16;
const SECONDS: u32 = 3;
const LIVE_SECONDS: u32 = 9;
const UNIQUE_FILE_ID: &[u8; 4] = b"UFID";
const MUSICBRAINZ_OWNER: &str = "http://musicbrainz.org";
const SLOW_WATER: &str = "83d91898-7763-47d7-b03b-b92132375c47";
const ANOTHER_SLOW_WATER: &str = "0bd1c7a3-9f2e-4c6b-8a1d-5e7f3b2c4d6a";

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        Self {
            root: crate::support::fresh_folder_in(&env::temp_dir(), "resonate-synced"),
        }
    }

    fn song(&self, relative: &str, title: &str, artist: &str, album: &str) -> PathBuf {
        let path = self.root.join(relative);

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("a writable folder");
        }

        fs::write(&path, tagged_wav(title, artist, album)).expect("a written song");
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn tagged_wav(title: &str, artist: &str, album: &str) -> Vec<u8> {
    tagged_wav_opening_on(title, artist, album, 0)
}

fn tagged_wav_opening_on(title: &str, artist: &str, album: &str, first: u8) -> Vec<u8> {
    let block_align = CHANNELS * BITS / 8;
    let mut data = vec![0_u8; (RATE * SECONDS) as usize * usize::from(block_align)];

    data[0] = first;

    let mut format = Vec::new();

    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&CHANNELS.to_le_bytes());
    format.extend_from_slice(&RATE.to_le_bytes());
    format.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&BITS.to_le_bytes());

    let mut info = b"INFO".to_vec();

    for (id, value) in [(b"INAM", title), (b"IART", artist), (b"IPRD", album)] {
        let mut text = value.as_bytes().to_vec();

        text.push(0);
        chunk(&mut info, id, &text);
    }

    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"LIST", &info);
    chunk(&mut body, b"data", &data);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

fn syncsafe(value: usize) -> [u8; 4] {
    [
        ((value >> 21) & 0x7f) as u8,
        ((value >> 14) & 0x7f) as u8,
        ((value >> 7) & 0x7f) as u8,
        (value & 0x7f) as u8,
    ]
}

fn id3_frame(id: &[u8; 4], text: &str) -> Vec<u8> {
    let mut payload = if id == UNIQUE_FILE_ID {
        let mut owner = MUSICBRAINZ_OWNER.as_bytes().to_vec();

        owner.push(0);
        owner
    } else {
        vec![3_u8]
    };

    payload.extend_from_slice(text.as_bytes());

    let mut frame = id.to_vec();

    frame.extend_from_slice(&syncsafe(payload.len()));
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&payload);
    frame
}

fn id3_tag(frames: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let body: Vec<u8> = frames
        .iter()
        .flat_map(|(id, text)| id3_frame(id, text))
        .collect();

    let mut tag = b"ID3".to_vec();

    tag.extend_from_slice(&[4, 0, 0]);
    tag.extend_from_slice(&syncsafe(body.len()));
    tag.extend_from_slice(&body);
    tag
}

fn declared_wav(frames: &[(&[u8; 4], &str)], distinct: u8) -> Vec<u8> {
    declared_wav_lasting(frames, distinct, SECONDS)
}

fn declared_wav_lasting(frames: &[(&[u8; 4], &str)], distinct: u8, seconds: u32) -> Vec<u8> {
    let block_align = CHANNELS * BITS / 8;
    let mut data = vec![0_u8; (RATE * seconds) as usize * usize::from(block_align)];

    *data.last_mut().expect("a sample") = distinct;

    let mut format = Vec::new();

    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&CHANNELS.to_le_bytes());
    format.extend_from_slice(&RATE.to_le_bytes());
    format.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&BITS.to_le_bytes());

    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"id3 ", &id3_tag(frames));
    chunk(&mut body, b"data", &data);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

fn float_wav(distinct: u8) -> Vec<u8> {
    let float_bits = 32_u16;
    let block_align = CHANNELS * float_bits / 8;
    let mut data = vec![0_u8; (RATE * SECONDS) as usize * usize::from(block_align)];

    *data.last_mut().expect("a sample") = distinct;

    let mut format = Vec::new();

    format.extend_from_slice(&3_u16.to_le_bytes());
    format.extend_from_slice(&CHANNELS.to_le_bytes());
    format.extend_from_slice(&RATE.to_le_bytes());
    format.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&float_bits.to_le_bytes());

    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"data", &data);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    into.extend_from_slice(id);
    into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    into.extend_from_slice(payload);

    if payload.len() % 2 == 1 {
        into.push(0);
    }
}

fn scan(library: &Library, root: &Path) -> Result<ScanStats> {
    Ok(library
        .scan(ScanOptions {
            roots: vec![root.to_path_buf()],
            incremental: true,
            follow_symlinks: false,
            extract_cover_art: false,
            workers: NonZeroUsize::MIN,
        })?
        .join()?
        .stats)
}

fn song(title: &str, artist: &str, album: &str) -> Recording {
    Recording {
        mbid: None,
        title: title.into(),
        artist: artist.into(),
        album: album.into(),
        length: Some(Duration::from_secs(u64::from(SECONDS))),
    }
}

fn titles(entries: &[Option<Recording>]) -> Vec<Option<&str>> {
    entries
        .iter()
        .map(|entry| entry.as_ref().map(|recording| recording.title.as_str()))
        .collect()
}

#[test]
fn a_playlist_reads_as_recordings_and_one_written_from_elsewhere_resolves_what_is_held()
-> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song(
        "Band/Tideline/lantern.wav",
        "Lantern",
        "Example Band",
        "Tideline",
    );
    let paper_boats = tree.song(
        "Band/Tideline/paper boats.wav",
        "Paper Boats",
        "Example Band",
        "Tideline",
    );
    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;

    scan(&here, &tree.root)?;
    scan(&there, &tree.root)?;

    here.start_playlist(
        "Mix",
        &[
            Cut::whole(MediaLocation::local(&slow_water)),
            Cut::whole(MediaLocation::local(&paper_boats)),
            Cut::whole(MediaLocation::local("/nowhere/unscanned.wav")),
        ],
    )?;

    let read = here.synced_playlists()?;

    assert_eq!(read.len(), 1);
    assert_eq!(
        titles(&read[0].entries),
        [Some("Lantern"), Some("Paper Boats"), None]
    );

    let read_length = read[0].entries[0].as_ref().and_then(|entry| entry.length);

    assert_eq!(read_length, Some(Duration::from_secs(u64::from(SECONDS))));

    let written = there.write_synced_playlist(
        None,
        "Mix",
        &[
            song("paper boats", "EXAMPLE BAND", "Tideline"),
            song("Not Here", "Nobody", "Nothing"),
            song("Lantern", "Example Band", "Tideline"),
        ],
    )?;

    assert_eq!(written.name, "Mix");
    assert_eq!(
        titles(&written.entries),
        [Some("Paper Boats"), Some("Lantern")]
    );
    assert_eq!(there.synced_playlists()?, [written]);
    Ok(())
}

#[test]
fn a_saved_query_is_read_with_its_text_and_written_on_another_catalog_to_be_asked_there()
-> Result<()> {
    let tree = Tree::new();

    tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    tree.song("paper boats.wav", "Paper Boats", "Example Band", "Tideline");

    let here = Library::open_in_memory()?;

    scan(&here, &tree.root)?;
    here.create_playlist("Plain")?;
    here.save_query(
        "Band",
        &SavedQuery {
            text: Some("artist:example".into()),
            sort: SortOrder::Title,
            reading: Direction::Descending,
            limit: Some(1),
        },
    )?;

    let read = here.synced_queries()?;
    let there = Library::open_in_memory()?;

    scan(&there, &tree.root)?;

    let written = there
        .write_synced_query(None, &read[0].body)?
        .expect("a query this build reads");
    let entries = there.playlist_entries(written.id, None)?;

    assert_eq!(read.len(), 1);
    assert_eq!(read[0].body.name, "Band");
    assert_eq!(read[0].body.text.as_deref(), Some("artist:example"));
    assert_eq!(read[0].body.rows, Some(1));
    assert_eq!(written.body, read[0].body);
    assert_eq!(there.synced_queries()?.len(), 1);
    assert!(there.synced_playlists()?.is_empty());
    assert_eq!(entries.len(), 1);
    Ok(())
}

#[test]
fn a_query_written_over_itself_is_revised_and_a_reading_this_build_lacks_writes_nothing()
-> Result<()> {
    let library = Library::open_in_memory()?;

    library.create_playlist("Band")?;

    let body = SyncedQueryBody {
        name: "Band".into(),
        text: Some("artist:example".into()),
        sort: 0,
        reading: 0,
        rows: None,
    };

    let first = library.write_synced_query(None, &body)?.expect("written");
    let revised = library
        .write_synced_query(
            Some((first.id, first.created)),
            &SyncedQueryBody {
                text: Some("artist:another".into()),
                ..body.clone()
            },
        )?
        .expect("revised");
    let unknown = library.write_synced_query(
        None,
        &SyncedQueryBody {
            reading: 200,
            ..body.clone()
        },
    )?;

    assert_eq!(first.body.name, "Band (2)");
    assert_eq!(revised.id, first.id);
    assert_eq!(revised.body.text.as_deref(), Some("artist:another"));
    assert_eq!(library.synced_queries()?.len(), 1);
    assert!(unknown.is_none());
    assert!(library.remove_synced_playlist(first.id, first.created)?);
    assert!(library.synced_queries()?.is_empty());
    Ok(())
}

#[test]
fn an_order_a_later_build_added_is_written_read_as_relevance_and_passed_on_as_it_came() -> Result<()>
{
    const LATER: u8 = 200;

    let library = Library::open_in_memory()?;

    let body = SyncedQueryBody {
        name: "Later".into(),
        text: Some("artist:example".into()),
        sort: LATER,
        reading: 0,
        rows: None,
    };

    let written = library
        .write_synced_query(None, &body)?
        .expect("an order this build lacks still writes the query");
    let saved = library
        .playlist(written.id)?
        .and_then(|playlist| playlist.query)
        .expect("held as a saved query");

    assert_eq!(saved.sort, SortOrder::coded(LATER));
    assert_eq!(saved.sort.code(), LATER);
    assert_eq!(saved.sort.reads(), SortOrder::Relevance.reads());
    assert_eq!(library.synced_queries()?, vec![written.clone()]);
    assert_eq!(written.body, body);
    Ok(())
}

#[test]
fn writing_over_a_playlist_ends_its_undo_steps_and_never_takes_another_name() -> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let mix = library.create_playlist("Mix")?;

    library.add_to_playlist(mix, &[Cut::whole(MediaLocation::local(&slow_water))])?;

    let other = library.create_playlist("Summer")?;

    assert!(library.undoable().is_some());

    let created = library
        .synced_playlists()?
        .into_iter()
        .find(|playlist| playlist.id == mix)
        .expect("held")
        .created;
    let written = library.write_synced_playlist(
        Some((mix, created)),
        "Summer",
        &[song("Lantern", "Example Band", "Tideline")],
    )?;

    assert_eq!(written.id, mix);
    assert_eq!(written.name, "Summer (2)");
    assert!(
        library
            .undoable()
            .is_none_or(|undoable| undoable.playlist == other)
    );
    assert!(
        library
            .undo()?
            .is_none_or(|undone| undone.playlist == other)
    );
    assert_eq!(library.synced_playlists()?.len(), 1);
    assert!(library.remove_synced_playlist(mix, created)?);
    assert!(!library.remove_synced_playlist(mix, created)?);
    Ok(())
}

#[test]
fn a_playlist_from_elsewhere_under_a_name_taken_here_lands_under_a_free_one() -> Result<()> {
    let tree = Tree::new();

    tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");

    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;
    library.create_playlist("Mix")?;

    let written = library.write_synced_playlist(
        None,
        "Mix",
        &[song("Lantern", "Example Band", "Tideline")],
    )?;

    assert_eq!(written.name, "Mix (2)");
    assert_eq!(titles(&written.entries), [Some("Lantern")]);
    Ok(())
}

#[test]
fn a_hidden_favourite_is_still_a_favourite_to_the_devices_it_syncs_with() -> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    assert!(library.favour_recording(&song("Lantern", "Example Band", "Tideline"), true)?);

    let held = library.track_at(&slow_water, None)?.expect("held");

    library.hide_track(held.id, true)?;

    let favoured = library.favoured_recordings()?;

    assert_eq!(favoured.len(), 1);
    assert_eq!(favoured[0].title, "Lantern");
    Ok(())
}

#[test]
fn an_unfavourite_clears_the_favourite_on_every_copy_of_the_recording_and_a_look_keeps_it()
-> Result<()> {
    let tree = Tree::new();
    let first = tree.song("one/lantern.wav", "Lantern", "Example Band", "Tideline");
    let second = tree.song("two/lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let carrying = library.track_at(&second, None)?.expect("the second copy");

    library.favour(resonate_library::Favoured::Track(carrying.id), true)?;

    assert!(
        library
            .track_at(&first, None)?
            .expect("the first copy")
            .favourite
            .is_none()
    );
    assert_eq!(library.favoured_recordings()?.len(), 1);

    assert!(library.favour_recording(&song("Lantern", "Example Band", "Tideline"), false)?);

    assert!(library.favoured_recordings()?.is_empty());
    assert!(
        library
            .track_at(&second, None)?
            .expect("the second copy")
            .favourite
            .is_none()
    );
    assert!(library.favour_recording(&song("Lantern", "Example Band", "Tideline"), false)?);
    assert!(library.favoured_recordings()?.is_empty());
    Ok(())
}

#[test]
fn favourites_and_listens_travel_as_recordings_and_one_from_elsewhere_is_never_sent_back()
-> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    assert!(library.favour_recording(&song("Lantern", "Example Band", "Tideline"), true)?);
    assert!(!library.favour_recording(&song("Gone", "Nobody", "Nothing"), true)?);

    let favoured = library.favoured_recordings()?;

    assert_eq!(favoured.len(), 1);
    assert_eq!(favoured[0].title, "Lantern");

    let counted = library
        .track_played(
            &MediaLocation::local(&slow_water),
            None,
            Duration::from_secs(2),
        )?
        .expect("a counted play");

    library.listened(counted.listen, Duration::from_secs(2))?;
    library.settle_listens_after(Duration::ZERO);

    let listens = library.listens_to_sync(0, 10)?;

    assert_eq!(listens.len(), 1);
    assert_eq!(listens[0].recording.title, "Lantern");

    let before = library.synced_revision();

    assert!(library.credit_listen_elsewhere(
        &song("Lantern", "Example Band", "Tideline"),
        &[1; 16],
        7,
        1_000,
        Duration::from_secs(60)
    )?);
    assert!(library.synced_revision() > before);
    assert_eq!(library.listens_to_sync(listens[0].id, 10)?, []);
    assert_eq!(library.track_at(&slow_water, None)?.expect("held").plays, 2);

    let again = library.synced_revision();

    assert!(library.credit_listen_elsewhere(
        &song("Lantern", "Example Band", "Tideline"),
        &[1; 16],
        7,
        1_000,
        Duration::from_secs(60)
    )?);
    assert_eq!(library.synced_revision(), again);
    assert_eq!(library.track_at(&slow_water, None)?.expect("held").plays, 2);

    assert!(library.credit_listen_elsewhere(
        &song("Lantern", "Example Band", "Tideline"),
        &[2; 16],
        7,
        1_000,
        Duration::from_secs(60)
    )?);
    assert_eq!(library.track_at(&slow_water, None)?.expect("held").plays, 3);
    Ok(())
}

fn heard_elsewhere(recording: Recording, seconds: u64) -> HeardElsewhere {
    HeardElsewhere {
        at: UNIX_EPOCH + Duration::from_secs(seconds),
        recording,
    }
}

#[test]
fn listens_brought_in_from_a_service_land_once_on_the_songs_held_and_one_already_heard_here_is_not_counted_again()
-> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let counted = library
        .track_played(
            &MediaLocation::local(&slow_water),
            None,
            Duration::from_secs(2),
        )?
        .expect("a counted play");

    library.listened(counted.listen, Duration::from_secs(2))?;

    let heard_here = library.history_from(HistoryFrom::START, 10)?.heard[0].began;
    let here = heard_here
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    let mut named_by_the_service = song("LANTERN", "example band", "");

    named_by_the_service.length = None;

    let heard = [
        heard_elsewhere(song("Lantern", "Example Band", "Tideline"), 1_000_000),
        heard_elsewhere(named_by_the_service, 2_000_000),
        heard_elsewhere(song("Gone", "Nobody", "Nothing"), 3_000_000),
        heard_elsewhere(song("Lantern", "Example Band", "Tideline"), here),
    ];

    let first = library.bring_in(ListeningService::ListenBrainz, &heard)?;
    let again = library.bring_in(ListeningService::ListenBrainz, &heard)?;

    assert_eq!(
        (first.credited, first.held_already, first.unmatched),
        (2, 1, 1)
    );
    assert_eq!(
        (again.credited, again.held_already, again.unmatched),
        (0, 3, 1)
    );
    assert_eq!(library.track_at(&slow_water, None)?.expect("held").plays, 3);

    library.settle_listens_after(Duration::ZERO);

    assert_eq!(library.listens_to_sync(0, 10)?.len(), 1);
    Ok(())
}

#[test]
fn two_songs_a_service_reports_in_the_same_second_are_both_credited_and_a_repeat_import_adds_none()
-> Result<()> {
    let tree = Tree::new();
    let lantern = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let marlow = tree.song("marlow.wav", "Marlow", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let heard = [
        heard_elsewhere(song("Lantern", "Example Band", "Tideline"), 1_000_000),
        heard_elsewhere(song("Marlow", "Example Band", "Tideline"), 1_000_000),
    ];

    let first = library.bring_in(ListeningService::ListenBrainz, &heard)?;
    let again = library.bring_in(ListeningService::ListenBrainz, &heard)?;
    let reversed = library.bring_in(
        ListeningService::ListenBrainz,
        &[heard[1].clone(), heard[0].clone()],
    )?;

    assert_eq!(
        (first.credited, first.held_already, first.unmatched),
        (2, 0, 0)
    );
    assert_eq!(
        (again.credited, again.held_already, again.unmatched),
        (0, 2, 0)
    );
    assert_eq!(reversed.credited, 0);
    assert_eq!(library.track_at(&lantern, None)?.expect("held").plays, 1);
    assert_eq!(library.track_at(&marlow, None)?.expect("held").plays, 1);
    assert_eq!(
        library
            .history_from(HistoryFrom::START, 10)?
            .heard
            .iter()
            .filter(|heard| heard.elsewhere)
            .count(),
        2
    );
    Ok(())
}

#[test]
fn a_listen_brought_in_again_after_its_song_moved_to_another_copy_is_not_counted_again()
-> Result<()> {
    let tree = Tree::new();
    let lantern = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let mut named_by_the_service = song("Lantern", "Example Band", "");

    named_by_the_service.mbid = Mbid::new(SLOW_WATER).ok();

    let heard = [heard_elsewhere(named_by_the_service.clone(), 1_000_000)];
    let first = library.bring_in(ListeningService::ListenBrainz, &heard)?;
    let identified = tree.root.join("identified.wav");

    fs::write(
        &identified,
        declared_wav(
            &[
                (b"TIT2", "Lantern"),
                (b"TPE1", "Example Band"),
                (b"TALB", "Tideline"),
                (UNIQUE_FILE_ID, SLOW_WATER),
            ],
            1,
        ),
    )
    .expect("a written song");
    scan(&library, &tree.root)?;

    let resolved = library
        .resolve_recording(&named_by_the_service)?
        .map(|cut| cut.location);
    let again = library.bring_in(ListeningService::ListenBrainz, &heard)?;

    assert_eq!(first.credited, 1);
    assert_eq!(resolved, Some(MediaLocation::local(&identified)));
    assert_eq!((again.credited, again.held_already), (0, 1));
    assert_eq!(library.track_at(&lantern, None)?.expect("held").plays, 1);
    assert_eq!(library.track_at(&identified, None)?.expect("held").plays, 0);
    Ok(())
}

#[test]
fn a_listen_brought_in_again_after_the_copy_it_was_credited_to_was_removed_is_not_counted_again()
-> Result<()> {
    let tree = Tree::new();
    let lantern = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let heard = [heard_elsewhere(
        song("Lantern", "Example Band", "Tideline"),
        1_000_000,
    )];
    let first = library.bring_in(ListeningService::ListenBrainz, &heard)?;

    fs::remove_file(&lantern).expect("the copy goes");
    scan(&library, &tree.root)?;

    let better = tree.root.join("better.wav");

    fs::write(
        &better,
        tagged_wav_opening_on("Lantern", "Example Band", "Tideline", 1),
    )
    .expect("a written song");
    scan(&library, &tree.root)?;

    let again = library.bring_in(ListeningService::ListenBrainz, &heard)?;

    assert_eq!(first.credited, 1);
    assert_eq!((again.credited, again.held_already), (0, 1));
    assert_eq!(library.track_at(&better, None)?.expect("held").plays, 0);
    Ok(())
}

#[test]
fn the_history_is_read_out_whole_the_songs_held_named_and_the_ones_not_held_by_where_they_were()
-> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    for _ in 0..3 {
        library.track_played(
            &MediaLocation::local(&slow_water),
            None,
            Duration::from_secs(1),
        )?;
    }

    let gone = tree.root.join("never-scanned.flac");

    library.track_played(&MediaLocation::local(&gone), None, Duration::from_secs(1))?;

    assert!(
        library
            .bring_in(
                ListeningService::LastFm,
                &[heard_elsewhere(
                    song("Lantern", "Example Band", "Tideline"),
                    1_000
                )],
            )?
            .credited
            == 1
    );

    let mut read = Vec::new();
    let mut from = Some(HistoryFrom::START);

    while let Some(at) = from {
        let page = library.history_from(at, 2)?;

        read.extend(page.heard);
        from = page.next;
    }

    assert_eq!(read.len(), 5);
    assert_eq!(read.iter().filter(|heard| heard.elsewhere).count(), 1);
    assert!(read[..4].iter().all(|heard| {
        heard
            .billed
            .as_ref()
            .is_some_and(|billed| billed.title == "Lantern")
    }));
    assert!(read[4].billed.is_none());
    assert_eq!(read[4].location, MediaLocation::local(&gone).to_uri());
    assert!(read.iter().all(|heard| heard.began <= SystemTime::now()));
    Ok(())
}

#[test]
fn a_song_from_another_device_is_filed_in_the_music_folder_and_catalogued() -> Result<()> {
    let tree = Tree::new();

    tree.song("held/lantern.wav", "Lantern", "Example Band", "Tideline");

    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let held = library.held_songs()?;

    assert_eq!(held.len(), 1);
    assert_eq!(
        held[0].size,
        fs::metadata(&held[0].path).expect("held").len()
    );

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let bytes = tagged_wav_opening_on("Harbour Lights", "Example Band", "Tideline", 1);

    let SongFiled::Filed(filed) = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?
    else {
        panic!("filed");
    };

    assert!(filed.starts_with(&tree.root));
    assert!(
        filed.ends_with("Tideline/Harbour Lights.wav"),
        "{}",
        filed.display()
    );

    let resolved = library.resolve_recording(&arriving)?.expect("catalogued");

    assert_eq!(resolved.location, MediaLocation::local(&filed));
    Ok(())
}

#[test]
fn a_song_from_another_device_is_filed_by_the_whole_layout_its_sender_declares() -> Result<()> {
    let tree = Tree::new();

    tree.song("held/lantern.wav", "Lantern", "Example Band", "Tideline");

    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;
    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let declared = HeldTags {
        album_artist: Some("Example Band".to_owned()),
        date: Some("2019-04-12".to_owned()),
        track_number: Some(3),
        track_total: Some(9),
        disc_number: Some(2),
        disc_total: Some(2),
        compilation: false,
    };
    let bytes = tagged_wav_opening_on("Harbour Lights", "Example Band", "Tideline", 1);

    let SongFiled::Filed(filed) =
        library.file_song_from_elsewhere(&arriving, &declared, "wav", &mut Cursor::new(bytes))?
    else {
        panic!("filed");
    };

    assert!(
        filed.ends_with("Example Band/Tideline/2-03 Harbour Lights.wav"),
        "{}",
        filed.display()
    );
    Ok(())
}

fn filed_from_elsewhere(library: &Library, arriving: &[Recording]) -> Result<Vec<PathBuf>> {
    let mut filed = Vec::new();

    for (opening, recording) in (1_u8..).zip(arriving) {
        let SongFiled::Filed(path) = library.file_song_from_elsewhere(
            recording,
            &HeldTags::default(),
            "wav",
            &mut Cursor::new(tagged_wav_opening_on("", "", "", opening)),
        )?
        else {
            panic!("filed");
        };

        filed.push(path);
    }
    Ok(filed)
}

#[test]
fn songs_from_another_device_landing_together_are_each_catalogued_by_their_identity_without_walking_the_root()
-> Result<()> {
    let tree = Tree::new();

    tree.song("held/lantern.wav", "Lantern", "Example Band", "Tideline");

    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;
    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let stray = tree.song("by hand/marlow.wav", "Marlow", "Example Band", "Tideline");
    let arriving = [
        song("Harbour Lights", "Example Band", "Tideline"),
        song("Small Mercies", "Example Band", "Tideline"),
        song("Paper Boats", "Example Band", "Tideline"),
    ];
    let filed = filed_from_elsewhere(&library, &arriving)?;

    for (recording, path) in arriving.iter().zip(&filed) {
        let held = library.track_at(path, None)?.expect("catalogued");
        let resolved = library.resolve_recording(recording)?.expect("resolved");

        assert_eq!(held.title, recording.title);
        assert_eq!(held.artist.as_deref(), Some(recording.artist.as_str()));
        assert_eq!(resolved.location, MediaLocation::local(path));
    }

    assert_eq!(
        library.track_at(&stray, None)?,
        None,
        "a song landing walked the whole root"
    );

    scan(&library, &tree.root)?;

    assert!(library.track_at(&stray, None)?.is_some());
    Ok(())
}

#[test]
fn a_song_from_another_device_landing_below_a_cue_sheet_is_read_by_a_walk_that_weighs_the_sheet()
-> Result<()> {
    let tree = Tree::new();

    tree.song("held/lantern.wav", "Lantern", "Example Band", "Tideline");

    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;
    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));
    fs::write(
        tree.root.join("tideline.cue"),
        "FILE \"elsewhere.wav\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n",
    )
    .expect("a sheet");

    let stray = tree.song("by hand/marlow.wav", "Marlow", "Example Band", "Tideline");
    let arriving = [song("Harbour Lights", "Example Band", "Tideline")];
    let filed = filed_from_elsewhere(&library, &arriving)?;

    assert!(library.track_at(&filed[0], None)?.is_some());
    assert!(
        library.track_at(&stray, None)?.is_some(),
        "a song landing below a sheet was read alone"
    );
    Ok(())
}

#[test]
fn a_song_from_another_device_whose_extension_climbs_out_of_the_folder_is_refused() -> Result<()> {
    let tree = Tree::new();
    let folder = tree.root.join("music");

    fs::create_dir_all(&folder).expect("a folder");

    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: folder,
        layout: Layout::default(),
    }));

    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let bytes = tagged_wav("Harbour Lights", "Example Band", "Tideline");

    let filed = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav/../../escaped.wav",
        &mut Cursor::new(bytes),
    )?;

    assert_eq!(filed, SongFiled::Refused);
    assert!(!tree.root.join("escaped.wav").exists());
    assert_eq!(fs::read_dir(&tree.root).expect("a folder").count(), 1);
    Ok(())
}

#[test]
fn a_song_from_another_device_that_does_not_decode_is_refused_and_not_left_behind() -> Result<()> {
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let arriving = song("Marlow", "Example Band", "Tideline");

    let filed = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(b"RIFF this is no wave at all".to_vec()),
    )?;

    assert_eq!(filed, SongFiled::Refused);
    assert!(!tree.root.join("Tideline/Marlow.wav").exists());
    Ok(())
}

#[test]
fn a_song_from_another_device_with_no_music_folder_lands_in_the_open_vault() -> Result<()> {
    let tree = Tree::new();
    let vault = Arc::new(Vault::make(tree.root.join("vault")).expect("a writable vault"));
    let library = Library::open_in_memory_with_vault(Arc::clone(&vault))?;
    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let bytes = tagged_wav("Harbour Lights", "Example Band", "Tideline");

    let SongFiled::Vaulted(kept) = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?
    else {
        panic!("vaulted");
    };

    assert!(kept.starts_with(vault.root()));

    let resolved = library.resolve_recording(&arriving)?.expect("catalogued");

    assert_eq!(resolved.location, MediaLocation::local(&kept));

    let rows = library.tracks(&TrackQuery::default())?;

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Harbour Lights");
    assert_eq!(rows[0].artist.as_deref(), Some("Example Band"));
    assert!(rows[0].album_id.is_some());

    let offered = library.held_songs()?;

    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].path, kept);
    assert_eq!(offered[0].extension, "flac");
    Ok(())
}

#[test]
fn a_song_from_another_device_comes_back_nowhere_with_neither_folder_nor_vault() -> Result<()> {
    let library = Library::open_in_memory()?;
    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let bytes = tagged_wav("Harbour Lights", "Example Band", "Tideline");

    let filed = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?;

    assert_eq!(filed, SongFiled::Nowhere);
    Ok(())
}

#[test]
fn two_songs_of_one_album_from_another_device_land_in_the_vault_under_one_album() -> Result<()> {
    let tree = Tree::new();
    let vault = Arc::new(Vault::make(tree.root.join("vault")).expect("a writable vault"));
    let library = Library::open_in_memory_with_vault(vault)?;

    for title in ["Harbour Lights", "Marlow"] {
        let arriving = song(title, "Example Band", "Tideline");
        let mut bytes = tagged_wav(title, "Example Band", "Tideline");

        if title == "Marlow" {
            *bytes.last_mut().expect("a sample") = 1;
        }

        library.file_song_from_elsewhere(
            &arriving,
            &HeldTags::default(),
            "wav",
            &mut Cursor::new(bytes),
        )?;
    }

    let rows = library.tracks(&TrackQuery::default())?;

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].album_id, rows[1].album_id);
    Ok(())
}

#[test]
fn a_song_whose_audio_the_vault_already_holds_under_another_recording_is_held_under_both()
-> Result<()> {
    let tree = Tree::new();
    let vault = Arc::new(Vault::make(tree.root.join("vault")).expect("a writable vault"));
    let library = Library::open_in_memory_with_vault(vault)?;
    let first = song("Harbour Lights", "Example Band", "Tideline");
    let again = song("Harbour Lights (Edit)", "Example Band", "Tideline");
    let bytes = tagged_wav("Harbour Lights", "Example Band", "Tideline");

    let SongFiled::Vaulted(kept) = library.file_song_from_elsewhere(
        &first,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes.clone()),
    )?
    else {
        panic!("vaulted");
    };

    let filed = library.file_song_from_elsewhere(
        &again,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?;

    assert_eq!(filed, SongFiled::Vaulted(kept.clone()));
    assert_eq!(library.tracks(&TrackQuery::default())?.len(), 1);
    assert_eq!(
        library.resolve_recording(&again)?.map(|cut| cut.location),
        Some(MediaLocation::local(&kept))
    );
    assert!(library.holds_recording(&again)?);
    Ok(())
}

#[test]
fn a_song_whose_audio_a_vault_import_keeps_is_held_though_its_file_is_gone_and_never_vaulted_beside_it()
-> Result<()> {
    let tree = Tree::new();
    let original = tree.song("held/lantern.wav", "Lantern", "Example Band", "Tideline");
    let vault = Arc::new(Vault::make(tree.root.join("vault")).expect("a writable vault"));
    let library = Library::open_in_memory_with_vault(vault)?;

    scan(&library, &tree.root.join("held"))?;

    let imported = library
        .import(
            Arc::new(Sources::local()),
            ImportOptions {
                apply: true,
                ..ImportOptions::default()
            },
        )?
        .join()?;

    assert_eq!(imported.stats.vaulted, 1);

    let held = song("Lantern", "Example Band", "Tideline");
    let renamed = song("Lantern (Live)", "Example Band", "Tideline");

    fs::remove_file(&original).expect("the original goes");

    let still_held = library.holds_recording(&held)?;
    let filed = library.file_song_from_elsewhere(
        &renamed,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(tagged_wav("Lantern (Live)", "Example Band", "Tideline")),
    )?;

    assert!(still_held, "a vaulted song plays from its object");
    assert!(matches!(filed, SongFiled::Vaulted(_)), "{filed:?}");
    assert_eq!(library.tracks(&TrackQuery::default())?.len(), 1);
    assert_eq!(
        library.resolve_recording(&renamed)?.map(|cut| cut.location),
        Some(MediaLocation::local(&original))
    );
    Ok(())
}

#[test]
fn a_hidden_song_is_still_held_so_another_device_never_sends_it_again() -> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let held = library.track_at(&slow_water, None)?.expect("held");

    library.hide_track(held.id, true)?;

    assert!(library.holds_recording(&song("Lantern", "Example Band", "Tideline"))?);
    assert!(!library.holds_recording(&song("Marlow", "Example Band", "Tideline"))?);
    Ok(())
}

#[test]
fn a_song_its_sender_renamed_after_sending_it_is_known_by_its_audio_and_never_filed_again()
-> Result<()> {
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let sent = song("Harbour Lights", "Example Band", "Tideline");
    let renamed = song("Harbour-Lights", "Band", "Tideline");
    let SongFiled::Filed(filed) = library.file_song_from_elsewhere(
        &sent,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(tagged_wav("Harbour Lights", "Example Band", "Tideline")),
    )?
    else {
        panic!("filed");
    };

    let again = library.file_song_from_elsewhere(
        &renamed,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(tagged_wav("Harbour-Lights", "Band", "Tideline")),
    )?;

    assert_eq!(again, SongFiled::Filed(filed.clone()));
    assert_eq!(
        library.resolve_recording(&renamed)?.map(|cut| cut.location),
        Some(MediaLocation::local(&filed))
    );
    assert_eq!(library.tracks(&TrackQuery::default())?.len(), 1);

    let mut files = Vec::new();
    let mut folders = vec![tree.root.clone()];

    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.push(path);
            }
        }
    }

    assert_eq!(files, [filed]);
    Ok(())
}

#[test]
fn a_received_song_whose_file_is_forgotten_names_no_other_file_landing_where_it_was() -> Result<()>
{
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let asked = song(
        "Harbour Lights (2011 Remaster)",
        "Example Band",
        "Tideline (Remastered)",
    );
    let SongFiled::Filed(filed) = library.file_song_from_elsewhere(
        &asked,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(tagged_wav("Harbour Lights", "Example Band", "Tideline")),
    )?
    else {
        panic!("filed");
    };

    fs::remove_file(&filed).expect("the song goes");
    scan(&library, &tree.root)?;
    fs::write(
        &filed,
        tagged_wav_opening_on("Small Mercies", "Example Band", "Tideline", 1),
    )
    .expect("another song where it was");
    scan(&library, &tree.root)?;

    assert_eq!(library.resolve_recording(&asked)?, None);
    assert!(!library.holds_recording(&asked)?);
    Ok(())
}

#[test]
fn a_song_from_another_device_goes_to_the_vault_when_both_a_vault_and_a_music_folder_are_set()
-> Result<()> {
    let tree = Tree::new();
    let vault = Arc::new(Vault::make(tree.root.join("vault")).expect("a writable vault"));
    let library = Library::open_in_memory_with_vault(Arc::clone(&vault))?;
    let folder = tree.root.join("music");

    fs::create_dir_all(&folder).expect("a folder");
    library.deliver_into(Some(DeliveryFolder {
        path: folder.clone(),
        layout: Layout::default(),
    }));

    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let bytes = tagged_wav("Harbour Lights", "Example Band", "Tideline");

    let filed = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?;

    let SongFiled::Vaulted(kept) = filed else {
        panic!("vaulted");
    };

    assert!(kept.starts_with(vault.root()));
    assert_eq!(fs::read_dir(&folder).expect("a folder").count(), 0);
    Ok(())
}

#[test]
fn a_song_from_another_device_with_a_folder_and_no_vault_is_still_filed_in_the_folder() -> Result<()>
{
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let bytes = tagged_wav("Harbour Lights", "Example Band", "Tideline");

    let filed = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?;

    assert!(matches!(filed, SongFiled::Filed(_)));
    Ok(())
}

#[test]
fn a_vaulted_song_is_passed_on_to_a_third_device_as_the_bytes_it_decodes_to() -> Result<()> {
    let tree = Tree::new();
    let first = Library::open_in_memory_with_vault(Arc::new(
        Vault::make(tree.root.join("first")).expect("a writable vault"),
    ))?;
    let second = Library::open_in_memory_with_vault(Arc::new(
        Vault::make(tree.root.join("second")).expect("a writable vault"),
    ))?;
    let arriving = song("Harbour Lights", "Example Band", "Tideline");

    first.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(float_wav(1)),
    )?;

    let offered = first.held_songs()?;

    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].extension, "wav");

    let mut sent = first.open_song(&offered[0].path)?.expect("opens");

    assert_eq!(sent.size, offered[0].size);
    assert_eq!(sent.extension, "wav");

    let mut bytes = Vec::new();

    sent.read_to_end(&mut bytes).expect("read");

    assert_eq!(bytes.len() as u64, offered[0].size);
    assert_eq!(bytes, float_wav(1));

    let filed = second.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?;

    assert!(matches!(filed, SongFiled::Vaulted(_)));
    assert_eq!(second.held_songs()?.len(), 1);
    Ok(())
}

#[test]
fn a_plain_file_is_opened_to_send_as_it_stands() -> Result<()> {
    let tree = Tree::new();
    let path = tree.song("held/lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    let mut opened = library.open_song(&path)?.expect("opens");
    let mut bytes = Vec::new();

    opened.read_to_end(&mut bytes).expect("read");

    assert_eq!(opened.extension, "wav");
    assert_eq!(opened.size, bytes.len() as u64);
    assert_eq!(bytes, fs::read(&path).expect("the file"));
    assert!(library.open_song(&tree.root.join("gone.wav"))?.is_none());
    Ok(())
}

#[test]
fn songs_from_another_device_group_by_the_album_artist_and_year_their_files_declare() -> Result<()>
{
    let tree = Tree::new();
    let vault = Arc::new(Vault::make(tree.root.join("vault")).expect("a writable vault"));
    let library = Library::open_in_memory_with_vault(vault)?;
    let another = song("Harbour Lights", "Another Band", "Tideline");
    let third = song("Marlow", "Third Band", "Tideline");
    let first = declared_wav(
        &[
            (b"TIT2", "Harbour Lights"),
            (b"TPE1", "Another Band"),
            (b"TPE2", "Example Band"),
            (b"TALB", "Tideline"),
            (b"TDRC", "1971"),
            (b"TRCK", "3/6"),
        ],
        0,
    );
    let second = declared_wav(
        &[
            (b"TIT2", "Marlow"),
            (b"TPE1", "Third Band"),
            (b"TPE2", "Example Band"),
            (b"TALB", "Tideline"),
            (b"TDRC", "1971"),
        ],
        1,
    );

    library.file_song_from_elsewhere(
        &another,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(first),
    )?;
    library.file_song_from_elsewhere(
        &third,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(second),
    )?;

    let rows = library.tracks(&TrackQuery::default())?;
    let albums = library.albums(&AlbumQuery::default())?;

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].album_id, rows[1].album_id);
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].title, "Tideline");
    assert_eq!(albums[0].artist.as_deref(), Some("Example Band"));
    assert_eq!(albums[0].year, Some(1971));
    assert_eq!(albums[0].artist_count, 2);
    Ok(())
}

#[test]
fn songs_passed_on_by_a_vaulted_device_keep_the_album_artist_year_and_totals_the_vault_dropped()
-> Result<()> {
    let tree = Tree::new();
    let first = Library::open_in_memory_with_vault(Arc::new(
        Vault::make(tree.root.join("first")).expect("a writable vault"),
    ))?;
    let without = Library::open_in_memory_with_vault(Arc::new(
        Vault::make(tree.root.join("without")).expect("a writable vault"),
    ))?;
    let with = Library::open_in_memory_with_vault(Arc::new(
        Vault::make(tree.root.join("with")).expect("a writable vault"),
    ))?;
    let another = song("Harbour Lights", "Another Band", "Tideline");
    let third = song("Marlow", "Third Band", "Tideline");
    let declared_by = |title, artist, sample| {
        declared_wav(
            &[
                (b"TIT2", title),
                (b"TPE1", artist),
                (b"TPE2", "Example Band"),
                (b"TALB", "Tideline"),
                (b"TDRC", "1971"),
                (b"TRCK", "3/6"),
                (b"TPOS", "1/2"),
            ],
            sample,
        )
    };

    first.file_song_from_elsewhere(
        &another,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(declared_by("Harbour Lights", "Another Band", 0)),
    )?;
    first.file_song_from_elsewhere(
        &third,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(declared_by("Marlow", "Third Band", 1)),
    )?;

    for held in first.held_songs()? {
        let tags = first.song_tags(&held.path)?;
        let mut bytes = Vec::new();

        first
            .open_song(&held.path)?
            .expect("opens")
            .read_to_end(&mut bytes)
            .expect("read");

        assert_eq!(tags.album_artist.as_deref(), Some("Example Band"));
        assert_eq!(tags.date.as_deref(), Some("1971"));
        assert_eq!(tags.track_total, Some(6));
        assert_eq!(tags.disc_total, Some(2));

        without.file_song_from_elsewhere(
            &held.recording,
            &HeldTags::default(),
            "wav",
            &mut Cursor::new(bytes.clone()),
        )?;
        with.file_song_from_elsewhere(&held.recording, &tags, "wav", &mut Cursor::new(bytes))?;
    }

    let ungrouped = without.albums(&AlbumQuery::default())?;
    let grouped = with.albums(&AlbumQuery::default())?;

    assert_eq!(ungrouped.len(), 2);
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].artist.as_deref(), Some("Example Band"));
    assert_eq!(grouped[0].year, Some(1971));
    assert_eq!(grouped[0].artist_count, 2);
    Ok(())
}

#[test]
fn a_song_filed_in_a_music_folder_reports_no_tags_to_pass_on() -> Result<()> {
    let tree = Tree::new();
    let library = Library::open_in_memory()?;
    let path = tree.song("a.wav", "Harbour Lights", "Example Band", "Tideline");

    assert_eq!(library.song_tags(&path)?, HeldTags::default());
    Ok(())
}

#[test]
fn a_song_from_another_device_is_held_by_what_was_asked_and_never_filed_twice() -> Result<()> {
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let asked = song(
        "Harbour Lights (2011 Remaster)",
        "Example Band",
        "Tideline (Remastered)",
    );
    let bytes = tagged_wav("Harbour Lights", "Example Band", "Tideline");

    let SongFiled::Filed(filed) = library.file_song_from_elsewhere(
        &asked,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes.clone()),
    )?
    else {
        panic!("filed");
    };
    let held = library.resolve_recording(&asked)?;
    let again = library.file_song_from_elsewhere(
        &asked,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(bytes),
    )?;

    assert_eq!(
        held.map(|cut| cut.location),
        Some(MediaLocation::local(&filed)),
        "a song is held by the recording it was asked for, whatever its file says"
    );
    assert_eq!(again, SongFiled::Filed(filed.clone()));

    let mut names: Vec<_> = fs::read_dir(filed.parent().expect("a folder"))
        .expect("a folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();

    names.sort();

    assert_eq!(names, [filed.file_name().expect("a name").to_owned()]);
    Ok(())
}

#[test]
fn a_song_from_another_device_named_otherwise_is_written_into_its_playlist_and_favoured_as_its_file_names_it()
-> Result<()> {
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let asked = song(
        "Harbour Lights (2011 Remaster)",
        "Example Band",
        "Tideline (Remastered)",
    );
    let SongFiled::Filed(_) = library.file_song_from_elsewhere(
        &asked,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(tagged_wav("Harbour Lights", "Example Band", "Tideline")),
    )?
    else {
        panic!("filed");
    };

    let held_as = library.held_as(&asked)?;
    let written = library.write_synced_playlist(None, "Mix", std::slice::from_ref(&asked))?;
    let favoured = library.favour_recording(&asked, true)?;

    assert_eq!(
        held_as
            .as_ref()
            .map(|own| (own.title.as_str(), own.album.as_str())),
        Some(("Harbour Lights", "Tideline"))
    );
    assert_eq!(written.entries, std::slice::from_ref(&held_as));
    assert!(favoured);
    assert_eq!(
        library.favoured_recordings()?,
        held_as.into_iter().collect::<Vec<_>>()
    );
    assert_eq!(
        library.held_as(&song("Lantern", "Example Band", "Tideline"))?,
        None
    );
    Ok(())
}

#[test]
fn a_copy_numbered_beside_its_song_is_folded_into_it_and_one_that_differs_is_left() -> Result<()> {
    let tree = Tree::new();
    let original = tree.song("Lantern.wav", "Lantern", "Example Band", "Tideline");
    let copy = tree.root.join("Lantern (1).wav");

    fs::copy(&original, &copy).expect("a copy");

    let other = tree.song("Paper Boats.wav", "Paper Boats", "Example Band", "Tideline");
    let differing = tree.song(
        "Paper Boats (1).wav",
        "Paper Boats",
        "Example Band",
        "Tideline (Live)",
    );
    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TakenByTheDesktop)));
    scan(&library, &tree.root)?;

    let copied = library
        .track_at(&copy, None)?
        .expect("the copy was scanned");

    library.favour(resonate_library::Favoured::Track(copied.id), true)?;

    let playlist = library.create_playlist("Mix")?;

    library.add_to_playlist(
        playlist,
        &[Cut {
            location: MediaLocation::local(&copy),
            span: None,
        }],
    )?;

    let found = library.identical_copies()?;
    let deleted = library.fold_copies(&found.identical)?;

    assert_eq!(found.identical.len(), 1);
    assert_eq!(found.identical[0].kept, original);
    assert_eq!(found.identical[0].copy, copy);
    assert_eq!(found.differing, std::slice::from_ref(&differing));
    assert_eq!(deleted.files, 1);
    assert!(!copy.exists());
    assert!(original.exists() && other.exists() && differing.exists());

    let kept = library.track_at(&original, None)?.expect("the song stays");

    assert!(
        kept.favourite.is_some(),
        "the copy's favourite is the song's"
    );

    let entries = library.playlist_entries(playlist, None)?;

    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.cut.location.clone())
            .collect::<Vec<_>>(),
        [MediaLocation::local(&original)]
    );
    assert!(library.identical_copies()?.identical.is_empty());
    Ok(())
}

#[test]
fn files_holding_the_same_bytes_under_different_names_are_folded_into_the_one_not_numbered()
-> Result<()> {
    let tree = Tree::new();
    let original = tree.song("Lantern.wav", "Lantern", "Example Band", "Tideline");
    let renamed = tree.root.join("Lantern2.wav");
    let elsewhere = tree.root.join("Mirror/lantern.wav");
    let numbered = tree.root.join("Lantern (1).wav");

    fs::create_dir_all(elsewhere.parent().expect("a folder")).expect("a writable folder");
    fs::copy(&original, &renamed).expect("a copy");
    fs::copy(&original, &elsewhere).expect("a copy");
    fs::copy(&original, &numbered).expect("a copy");

    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TakenByTheDesktop)));
    scan(&library, &tree.root)?;

    let found = library.identical_copies()?;
    let deleted = library.fold_copies(&found.identical)?;

    assert_eq!(found.identical.len(), 3);
    assert!(found.identical.iter().all(|copy| copy.kept == original));
    assert!(found.differing.is_empty());
    assert_eq!(deleted.files, 3);
    assert!(original.exists());
    assert!(!renamed.exists() && !elsewhere.exists() && !numbered.exists());
    assert!(library.identical_copies()?.identical.is_empty());
    Ok(())
}

#[test]
fn files_of_one_size_holding_other_bytes_are_not_identical() -> Result<()> {
    let tree = Tree::new();
    let one = tree.root.join("One.wav");
    let other = tree.root.join("Other.wav");
    let numbered = tree.root.join("One (1).wav");

    fs::write(
        &one,
        tagged_wav_opening_on("Lantern", "Example Band", "Tideline", 1),
    )
    .expect("a song");
    fs::write(
        &other,
        tagged_wav_opening_on("Lantern", "Example Band", "Tideline", 2),
    )
    .expect("a song");
    fs::write(
        &numbered,
        tagged_wav_opening_on("Lantern", "Example Band", "Tideline", 3),
    )
    .expect("a song");

    assert_eq!(
        fs::metadata(&one).expect("a song").len(),
        fs::metadata(&other).expect("a song").len(),
        "the files must share a size"
    );

    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let found = library.identical_copies()?;

    assert!(found.identical.is_empty());
    assert_eq!(found.differing, std::slice::from_ref(&numbered));
    assert!(one.exists() && other.exists() && numbered.exists());
    Ok(())
}

struct RefusedByTheDesktop;

impl Trashes for RefusedByTheDesktop {
    fn trash(&self, _: &Path) -> Removal {
        Removal::Kept
    }
}

#[test]
fn a_copy_the_trash_refused_is_folded_again_without_adding_its_plays_twice() -> Result<()> {
    let tree = Tree::new();
    let original = tree.song("Lantern.wav", "Lantern", "Example Band", "Tideline");
    let copy = tree.root.join("Lantern (1).wav");

    fs::copy(&original, &copy).expect("a copy");

    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(RefusedByTheDesktop)));
    scan(&library, &tree.root)?;
    library.track_played(
        &MediaLocation::local(&original),
        None,
        Duration::from_secs(2),
    )?;
    library.track_played(&MediaLocation::local(&copy), None, Duration::from_secs(2))?;
    library.track_played(&MediaLocation::local(&copy), None, Duration::from_secs(2))?;

    let first = library.identical_copies()?;
    let first_deleted = library.fold_copies(&first.identical)?;
    let second = library.identical_copies()?;

    library.fold_copies(&second.identical)?;

    assert_eq!(first.identical.len(), 1);
    assert_eq!(first_deleted.kept, 1);
    assert_eq!(second.identical.len(), 1);

    let kept = library.track_at(&original, None)?.expect("the song stays");

    assert_eq!(kept.plays, 3);

    let left = library.track_at(&copy, None)?.expect("the copy stays");

    assert_eq!(left.plays, 0);
    Ok(())
}

struct TakenByTheDesktop;

impl Trashes for TakenByTheDesktop {
    fn trash(&self, file: &Path) -> Removal {
        fs::remove_file(file).expect("the desktop takes the file");
        Removal::Removed
    }
}

#[test]
fn a_song_deleted_from_the_app_is_remembered_and_one_folded_into_its_twin_is_not() -> Result<()> {
    let tree = Tree::new();
    let original = tree.song("Lantern.wav", "Lantern", "Example Band", "Tideline");
    let copy = tree.root.join("Lantern (1).wav");

    fs::copy(&original, &copy).expect("a copy");

    let gone = tree.song("Paper Boats.wav", "Paper Boats", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TakenByTheDesktop)));
    scan(&library, &tree.root)?;

    let slow_water = song("Lantern", "Example Band", "Tideline");
    let paper_boats = song("Paper Boats", "Example Band", "Tideline");

    let found = library.identical_copies()?;

    library.fold_copies(&found.identical)?;

    assert!(!library.deleted_recording(&slow_water)?);

    let doomed = library.track_at(&gone, None)?.expect("scanned");

    library.delete_tracks(&[doomed.id])?;

    assert!(library.deleted_recording(&paper_boats)?);
    assert!(!library.deleted_recording(&slow_water)?);

    library.forgive_deleted_recording(&paper_boats)?;

    assert!(!library.deleted_recording(&paper_boats)?);

    let doomed = library.track_at(&original, None)?.expect("scanned");

    library.delete_tracks(&[doomed.id])?;
    library.forgive_deleted_recordings()?;

    assert!(!library.deleted_recording(&slow_water)?);
    Ok(())
}

fn heard_for_two_seconds(library: &Library, path: &Path) -> Result<()> {
    let counted = library
        .track_played(&MediaLocation::local(path), None, Duration::from_secs(2))?
        .expect("a counted play");
    library.listened(counted.listen, Duration::from_secs(2))
}

#[test]
fn only_a_song_the_listener_deletes_is_marked_deleted_and_every_forgetting_keeps_the_listens()
-> Result<()> {
    let tree = Tree::new();
    let pruned = tree.song("Pruned.wav", "Pruned", "Ada", "Winter");
    let deleted = tree.song("Deleted.wav", "Deleted", "Ada", "Winter");
    let organised = tree.song("Organised.wav", "Organised", "Ada", "Winter");
    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TakenByTheDesktop)));
    scan(&library, &tree.root)?;

    for path in [&pruned, &deleted, &organised] {
        heard_for_two_seconds(&library, path)?;
    }

    let before = library.statistics(Window::Everything)?;

    fs::remove_file(&pruned).expect("the file goes");
    scan(&library, &tree.root)?;

    assert!(library.track_at(&pruned, None)?.is_none());
    assert!(!library.deleted_recording(&song("Pruned", "Ada", "Winter"))?);
    assert_eq!(library.statistics(Window::Everything)?.plays, before.plays);

    let doomed = library.track_at(&deleted, None)?.expect("scanned");

    library.delete_tracks(&[doomed.id])?;

    assert!(library.deleted_recording(&song("Deleted", "Ada", "Winter"))?);
    assert_eq!(library.statistics(Window::Everything)?.plays, before.plays);

    library
        .organise(OrganiseOptions {
            apply: true,
            ..OrganiseOptions::default()
        })?
        .join()?;

    assert!(library.track_at(&organised, None)?.is_none());
    assert!(!library.deleted_recording(&song("Organised", "Ada", "Winter"))?);
    assert!(!library.deleted_recording(&song("Pruned", "Ada", "Winter"))?);
    assert_eq!(library.tracks(&TrackQuery::default())?.len(), 1);

    let after = library.statistics(Window::Everything)?;

    assert_eq!(after.plays, before.plays);
    assert_eq!(after.listened, before.listened);
    Ok(())
}

struct MarkedBeforeTheFileGoes {
    library: Arc<OnceLock<Arc<Library>>>,
    recording: Recording,
    marked_as_it_went: Arc<AtomicBool>,
}

impl Trashes for MarkedBeforeTheFileGoes {
    fn trash(&self, file: &Path) -> Removal {
        let library = self.library.get().expect("the library is set");
        let marked = library
            .deleted_recording(&self.recording)
            .expect("the mark is read");

        self.marked_as_it_went.store(marked, Ordering::Release);
        fs::remove_file(file).expect("the desktop takes the file");
        Removal::Removed
    }
}

#[test]
fn a_song_is_marked_deleted_before_its_file_goes_so_a_follow_meanwhile_does_not_fetch_it_back()
-> Result<()> {
    let tree = Tree::new();
    let gone = tree.song("Paper Boats.wav", "Paper Boats", "Example Band", "Tideline");
    let library = Arc::new(Library::open_in_memory()?);
    let marked_as_it_went = Arc::new(AtomicBool::new(false));
    let seat = Arc::new(OnceLock::new());

    library.trash_through(Some(Arc::new(MarkedBeforeTheFileGoes {
        library: Arc::clone(&seat),
        recording: song("Paper Boats", "Example Band", "Tideline"),
        marked_as_it_went: Arc::clone(&marked_as_it_went),
    })));
    seat.set(Arc::clone(&library)).ok();
    scan(&library, &tree.root)?;

    let doomed = library.track_at(&gone, None)?.expect("scanned");

    library.delete_tracks(&[doomed.id])?;

    assert!(marked_as_it_went.load(Ordering::Acquire));
    Ok(())
}

struct TrashesOnlyWhatIsNamedAfter {
    refused: &'static str,
}

impl Trashes for TrashesOnlyWhatIsNamedAfter {
    fn trash(&self, file: &Path) -> Removal {
        if file
            .file_name()
            .is_some_and(|name| name.to_string_lossy().contains(self.refused))
        {
            return Removal::Kept;
        }

        fs::remove_file(file).expect("the desktop takes the file");
        Removal::Removed
    }
}

#[test]
fn a_song_the_trash_refused_is_not_marked_deleted_and_one_trashed_beside_it_is() -> Result<()> {
    let tree = Tree::new();
    let refused = tree.song("Lantern.wav", "Lantern", "Example Band", "Tideline");
    let taken = tree.song("Paper Boats.wav", "Paper Boats", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TrashesOnlyWhatIsNamedAfter {
        refused: "Lantern",
    })));
    scan(&library, &tree.root)?;

    let tracks = [&refused, &taken].map(|path| {
        library
            .track_at(path, None)
            .expect("a read")
            .expect("scanned")
            .id
    });
    let deleted = library.delete_tracks(&tracks)?;

    assert_eq!((deleted.files, deleted.kept), (1, 1));
    assert!(library.track_at(&refused, None)?.is_some());
    assert!(!library.deleted_recording(&song("Lantern", "Example Band", "Tideline"))?);
    assert!(library.deleted_recording(&song("Paper Boats", "Example Band", "Tideline"))?);
    Ok(())
}

fn now_in_nanos() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("after the epoch")
            .as_nanos(),
    )
    .expect("a stamp")
}

#[test]
fn a_song_deleted_everywhere_waits_to_be_told_and_one_the_trash_refused_or_deleted_here_does_not()
-> Result<()> {
    let tree = Tree::new();
    let refused = tree.song("Lantern.wav", "Lantern", "Example Band", "Tideline");
    let taken = tree.song("Paper Boats.wav", "Paper Boats", "Example Band", "Tideline");
    let here = tree.song("Marlow.wav", "Marlow", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TrashesOnlyWhatIsNamedAfter {
        refused: "Lantern",
    })));
    scan(&library, &tree.root)?;

    let tracks = [&refused, &taken].map(|path| {
        library
            .track_at(path, None)
            .expect("a read")
            .expect("scanned")
            .id
    });
    let only_here = library.track_at(&here, None)?.expect("scanned").id;

    library.delete_tracks(&[only_here])?;

    let before_the_deletion = now_in_nanos();
    let deleted = library.delete_tracks_everywhere(&tracks)?;
    let after_the_deletion = now_in_nanos();
    let waiting = library.deleted_everywhere_to_tell()?;

    assert_eq!((deleted.files, deleted.kept), (1, 1));
    assert_eq!(
        waiting
            .iter()
            .map(|told| told.recording.title.as_str())
            .collect::<Vec<_>>(),
        ["Paper Boats"]
    );
    assert!(
        waiting
            .iter()
            .all(|told| (before_the_deletion..=after_the_deletion).contains(&told.at))
    );
    assert!(library.deleted_recording(&song("Paper Boats", "Example Band", "Tideline"))?);
    assert!(!library.deleted_recording(&song("Lantern", "Example Band", "Tideline"))?);

    library.deletions_told(&waiting.iter().map(|told| told.id).collect::<Vec<_>>())?;

    assert!(library.deleted_everywhere_to_tell()?.is_empty());
    Ok(())
}

#[test]
fn a_deletion_another_device_told_takes_only_the_copies_older_than_it() -> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("Lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TakenByTheDesktop)));

    let before_the_scan = now_in_nanos();

    scan(&library, &tree.root)?;

    let after_the_scan = now_in_nanos();
    let told = song("Lantern", "Example Band", "Tideline");

    let too_old = library.take_deletion(&told, before_the_scan)?;

    assert_eq!(too_old.files, 0);
    assert!(library.track_at(&slow_water, None)?.is_some());
    assert!(library.added_by_hand_since(&told, before_the_scan)?);
    assert!(!library.added_by_hand_since(&told, after_the_scan)?);

    let taken = library.take_deletion(&told, after_the_scan)?;

    assert_eq!(taken.files, 1);
    assert!(!slow_water.exists());
    assert!(library.track_at(&slow_water, None)?.is_none());
    assert!(library.deleted_recording(&told)?);
    assert!(library.deleted_everywhere_to_tell()?.is_empty());
    Ok(())
}

struct SlowWater<'a> {
    album: &'a str,
    recording: Option<&'a str>,
    seconds: u32,
}

impl Tree {
    fn slow_water(&self, relative: &str, slow_water: &SlowWater<'_>, distinct: u8) -> PathBuf {
        let path = self.root.join(relative);
        let mut frames = vec![
            (b"TIT2", "Lantern"),
            (b"TPE1", "Example Band"),
            (b"TALB", slow_water.album),
        ];

        if let Some(recording) = slow_water.recording {
            frames.push((UNIQUE_FILE_ID, recording));
        }

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("a writable folder");
        }

        fs::write(
            &path,
            declared_wav_lasting(&frames, distinct, slow_water.seconds),
        )
        .expect("a written song");
        path
    }
}

const LOW_TIDE: SlowWater<'static> = SlowWater {
    album: "Tideline",
    recording: None,
    seconds: SECONDS,
};

const QUARRY: SlowWater<'static> = SlowWater {
    album: "Live at the Quarry",
    ..LOW_TIDE
};

const LIVE: SlowWater<'static> = SlowWater {
    seconds: LIVE_SECONDS,
    ..LOW_TIDE
};

fn deleted_by_another_device(tree: &Tree) -> Result<Library> {
    let library = Library::open_in_memory()?;

    library.trash_through(Some(Arc::new(TakenByTheDesktop)));
    scan(&library, &tree.root)?;
    Ok(library)
}

#[test]
fn a_deletion_another_device_told_takes_its_recording_and_leaves_another_album_take_or_recording_id()
-> Result<()> {
    let tree = Tree::new();
    let named = tree.slow_water(
        "Tideline/Lantern.wav",
        &SlowWater {
            recording: Some(SLOW_WATER),
            ..LOW_TIDE
        },
        1,
    );
    let kept = [
        tree.slow_water("Quarry/Lantern.wav", &QUARRY, 2),
        tree.slow_water("Tideline/Lantern (live).wav", &LIVE, 3),
        tree.slow_water(
            "Tideline/Lantern (another).wav",
            &SlowWater {
                recording: Some(ANOTHER_SLOW_WATER),
                ..LOW_TIDE
            },
            4,
        ),
    ];
    let library = deleted_by_another_device(&tree)?;

    let told = Recording {
        mbid: Some(Mbid::new(SLOW_WATER).expect("an mbid")),
        ..song("Lantern", "Example Band", "Tideline")
    };
    let taken = library.take_deletion(&told, now_in_nanos())?;

    assert_eq!(taken.files, 1);
    assert!(!named.exists());

    for kept in &kept {
        assert!(kept.exists(), "{} kept", kept.display());
        assert!(library.track_at(kept, None)?.is_some());
    }
    Ok(())
}

#[test]
fn a_deletion_named_without_a_recording_id_takes_only_the_copy_of_its_album_and_length()
-> Result<()> {
    let tree = Tree::new();
    let named = tree.slow_water("Tideline/Lantern.wav", &LOW_TIDE, 1);
    let kept = [
        tree.slow_water("Quarry/Lantern.wav", &QUARRY, 2),
        tree.slow_water("Tideline/Lantern (live).wav", &LIVE, 3),
    ];
    let library = deleted_by_another_device(&tree)?;

    let taken =
        library.take_deletion(&song("Lantern", "Example Band", "Tideline"), now_in_nanos())?;

    assert_eq!(taken.files, 1);
    assert!(!named.exists());

    for kept in &kept {
        assert!(kept.exists(), "{} kept", kept.display());
        assert!(library.track_at(kept, None)?.is_some());
    }
    Ok(())
}

#[test]
fn a_deletion_naming_no_album_length_or_recording_id_takes_nothing() -> Result<()> {
    let tree = Tree::new();
    let kept = [
        tree.slow_water("Tideline/Lantern.wav", &LOW_TIDE, 1),
        tree.slow_water("Quarry/Lantern.wav", &QUARRY, 2),
    ];
    let library = deleted_by_another_device(&tree)?;

    let told = Recording {
        album: String::new(),
        length: None,
        ..song("Lantern", "Example Band", "")
    };
    let taken = library.take_deletion(&told, now_in_nanos())?;

    assert_eq!(taken.files, 0);

    for kept in &kept {
        assert!(kept.exists(), "{} kept", kept.display());
        assert!(library.track_at(kept, None)?.is_some());
    }

    assert!(library.holds_recording(&told)?);
    Ok(())
}

#[test]
fn a_song_landed_from_another_device_is_never_added_by_hand() -> Result<()> {
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    library.deliver_into(Some(DeliveryFolder {
        path: tree.root.clone(),
        layout: Layout::default(),
    }));

    let before = now_in_nanos();
    let arriving = song("Harbour Lights", "Example Band", "Tideline");
    let SongFiled::Filed(_) = library.file_song_from_elsewhere(
        &arriving,
        &HeldTags::default(),
        "wav",
        &mut Cursor::new(tagged_wav("Harbour Lights", "Example Band", "Tideline")),
    )?
    else {
        panic!("filed");
    };

    assert!(library.holds_recording(&arriving)?);
    assert!(!library.added_by_hand_since(&arriving, before)?);
    Ok(())
}

fn answers_of(answered: &[Answered]) -> Vec<(&str, &Answer)> {
    let mut answers = answered
        .iter()
        .map(|answered| (answered.recording.title.as_str(), &answered.answer))
        .collect::<Vec<_>>();

    answers.sort_by_key(|(_, answer)| matches!(answer, Answer::Study(_)));
    answers
}

#[test]
fn answers_kept_in_one_instant_are_listed_past_a_page_by_their_row_and_kind() -> Result<()> {
    let tree = Tree::new();
    let catalog = tree.root.join("catalog.sqlite");
    let library = Library::open(&catalog)?;
    let songs = [
        tree.song(
            "Band/Tideline/lantern.wav",
            "Lantern",
            "Example Band",
            "Tideline",
        ),
        tree.song(
            "Band/Tideline/paper boats.wav",
            "Paper Boats",
            "Example Band",
            "Tideline",
        ),
        tree.song(
            "Band/Tideline/marlow.wav",
            "Marlow",
            "Example Band",
            "Tideline",
        ),
    ];

    scan(&library, &tree.root)?;

    let studied = MediaLocation::local(&songs[0]);
    let track = library.track_held(&studied, None)?.expect("a held track");
    let study = resonate_analysis::study(&library.sources(), &studied, None, &Watch::default())
        .expect("a study");

    library.note_study(track, &study)?;

    for song in &songs {
        let words = LyricText {
            text: "Sunlight the fireflies".into(),
            synced: false,
            lyricsfile: None,
        };

        library.keep_lyrics(&MediaLocation::local(song), None, Some(&words))?;
    }

    let connection = rusqlite::Connection::open(&catalog).expect("the catalog beside it");

    connection
        .execute_batch(
            "UPDATE lyrics_kept SET taken = 1700000000000000000;
             UPDATE track_studies SET studied = 1700000000000000000;",
        )
        .expect("every answer kept in one instant");

    let every = library.answers_to_share(AnswersMark::default(), 10)?;
    let mut paged = Vec::new();
    let mut mark = AnswersMark::default();

    loop {
        let page = library.answers_to_share(mark, 2)?;
        let Some(last) = page.last() else {
            break;
        };

        mark = AnswersMark::past(last);
        paged.extend(page);
    }

    let ids = paged
        .iter()
        .map(|answered| answered.id)
        .collect::<BTreeSet<_>>();

    assert_eq!(every.len(), 6);
    assert!(every.iter().all(|answered| answered.at == every[0].at));
    assert_eq!(paged, every);
    assert_eq!(ids.len(), every.len());
    Ok(())
}

#[test]
fn a_study_and_kept_words_land_on_a_catalog_holding_the_same_file_and_read_back_as_they_went()
-> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song(
        "Band/Tideline/lantern.wav",
        "Lantern",
        "Example Band",
        "Tideline",
    );
    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;

    scan(&here, &tree.root)?;
    scan(&there, &tree.root)?;

    let location = MediaLocation::local(&slow_water);
    let track = here.track_held(&location, None)?.expect("a held track");
    let study = resonate_analysis::study(&here.sources(), &location, None, &Watch::default())
        .expect("a study");

    here.note_study(track, &study)?;

    let words = LyricText {
        text: "[00:01.00] Sunlight the fireflies".into(),
        synced: true,
        lyricsfile: None,
    };

    here.keep_lyrics(&location, None, Some(&words))?;

    let shared = here.answers_to_share(AnswersMark::default(), 10)?;
    let taken = shared
        .iter()
        .map(|answered| there.take_shared_answer(&answered.recording, &answered.answer))
        .collect::<Result<Vec<_>>>()?;
    let read_back = there.answers_to_share(AnswersMark::default(), 10)?;

    assert_eq!(shared.len(), 4);
    assert_eq!(taken, [true; 4]);
    assert_eq!(answers_of(&read_back), answers_of(&shared));
    assert!(there.study_of(&location, None)?.is_some());
    assert_eq!(
        there
            .loudest_kept(
                &resonate_analysis::BandGains::of(
                    &resonate_analysis::Applied::from(Arc::new(resonate_core::eq::Profile::flat())),
                    resonate_core::SampleRate::HZ_44100
                )
                .expect("gains under a flat curve")
            )?
            .measured,
        1
    );
    assert_eq!(
        there
            .kept_lyrics(&location, None)?
            .and_then(|kept| kept.sung)
            .map(|sung| sung.text),
        Some(words.text)
    );
    Ok(())
}

#[test]
fn a_lyricsfile_one_catalog_keeps_lands_on_another_holding_the_song_with_plainer_words_and_never_over_richer()
-> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song(
        "Band/Tideline/lantern.wav",
        "Lantern",
        "Example Band",
        "Tideline",
    );
    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;
    let richer = Library::open_in_memory()?;

    for library in [&here, &there, &richer] {
        scan(library, &tree.root)?;
    }

    let location = MediaLocation::local(&slow_water);
    let lines = LyricText {
        text: "[00:01.00] Sunlight the fireflies".into(),
        synced: true,
        lyricsfile: None,
    };
    let document = LyricText {
        lyricsfile: Some("version: '1.0'".into()),
        ..lines.clone()
    };
    let own = LyricText {
        lyricsfile: Some("version: '1.1'".into()),
        ..lines.clone()
    };

    here.keep_lyrics(&location, None, Some(&document))?;
    there.keep_lyrics(&location, None, Some(&lines))?;
    richer.keep_lyrics(&location, None, Some(&own))?;

    let wanted = there.lyricsfiles_wanted(0, 10)?;
    let shared = here
        .lyricsfile_to_share(&wanted[0])?
        .expect("a lyricsfile to share");
    let nothing_to_share = there.lyricsfile_to_share(&wanted[0])?;
    let other_song = Recording {
        title: "Paper Boats".into(),
        ..wanted[0].clone()
    };

    let strangers = there.take_shared_lyricsfile(&other_song, &shared)?;
    let over_richer = richer.take_shared_lyricsfile(&wanted[0], &shared)?;
    let taken = there.take_shared_lyricsfile(&wanted[0], &shared)?;
    let again = there.take_shared_lyricsfile(&wanted[0], &shared)?;

    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].title, "Lantern");
    assert!(here.lyricsfiles_wanted(0, 10)?.is_empty());
    assert!(richer.lyricsfiles_wanted(0, 10)?.is_empty());
    assert!(there.lyricsfiles_wanted(1, 10)?.is_empty());
    assert_eq!(shared.document, "version: '1.0'");
    assert_eq!(nothing_to_share, None);
    assert!(!strangers);
    assert!(!over_richer);
    assert!(taken);
    assert!(!again);
    assert_eq!(
        there
            .kept_lyrics(&location, None)?
            .and_then(|kept| kept.sung),
        Some(document)
    );
    assert_eq!(
        richer
            .kept_lyrics(&location, None)?
            .and_then(|kept| kept.sung),
        Some(own)
    );
    assert!(there.lyricsfiles_wanted(0, 10)?.is_empty());
    Ok(())
}

#[test]
fn a_study_of_another_encode_or_words_for_another_take_are_never_written() -> Result<()> {
    let here_tree = Tree::new();
    let there_tree = Tree::new();
    let slow_water = here_tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let other_encode = there_tree.root.join("lantern.wav");

    fs::write(
        &other_encode,
        tagged_wav_opening_on("Lantern", "Example Band", "Tideline", 9),
    )
    .expect("a written song");

    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;

    scan(&here, &here_tree.root)?;
    scan(&there, &there_tree.root)?;

    let location = MediaLocation::local(&slow_water);
    let track = here.track_held(&location, None)?.expect("a held track");
    let study = resonate_analysis::study(&here.sources(), &location, None, &Watch::default())
        .expect("a study");

    here.note_study(track, &study)?;

    let shared = here.answers_to_share(AnswersMark::default(), 10)?;
    let another_take = Recording {
        length: Some(Duration::from_secs(u64::from(SECONDS) + 30)),
        ..song("Lantern", "Example Band", "Tideline")
    };
    let words = Answer::Lyrics(resonate_core::SharedLyrics {
        text: "Sunlight the fireflies".into(),
        synced: false,
    });

    assert_eq!(shared.len(), 3);

    for answered in &shared {
        assert!(!there.take_shared_answer(&answered.recording, &answered.answer)?);
    }

    assert!(!there.take_shared_answer(&another_take, &words)?);
    assert!(
        there
            .study_of(&MediaLocation::local(&other_encode), None)?
            .is_none()
    );
    assert!(
        there
            .answers_to_share(AnswersMark::default(), 10)?
            .is_empty()
    );
    Ok(())
}

fn studied_with_a_print(library: &Library, location: &MediaLocation) -> Result<Chromaprint> {
    let track = library.track_held(location, None)?.expect("a held track");
    let mut study = resonate_analysis::study(&library.sources(), location, None, &Watch::default())
        .expect("a study");
    let print = Chromaprint::new("AQADtEmSJEmSJEmS", Duration::from_secs(181)).expect("a print");

    study.print = Some(print.clone());
    library.note_study(track, &study)?;
    Ok(print)
}

#[test]
fn a_print_and_its_recognition_land_on_a_copy_that_is_the_same_file_and_are_weighed_against_its_own_name()
-> Result<()> {
    let tree = Tree::new();
    let renamed_tree = Tree::new();
    let other_tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let renamed = renamed_tree.song(
        "time.wav",
        "Quiet Harbour",
        "Another Band",
        "The Lighthouse",
    );
    let another_encode = other_tree.root.join("lantern.wav");

    fs::write(
        &another_encode,
        tagged_wav_opening_on("Lantern", "Example Band", "Tideline", 9),
    )
    .expect("a written song");

    let here = Library::open_in_memory()?;
    let agreeing = Library::open_in_memory()?;
    let disagreeing = Library::open_in_memory()?;
    let unstudied = Library::open_in_memory()?;
    let elsewhere = Library::open_in_memory()?;

    scan(&here, &tree.root)?;
    scan(&agreeing, &tree.root)?;
    scan(&disagreeing, &renamed_tree.root)?;
    scan(&unstudied, &tree.root)?;
    scan(&elsewhere, &other_tree.root)?;

    let location = MediaLocation::local(&slow_water);
    let print = studied_with_a_print(&here, &location)?;
    let track = here.track_held(&location, None)?.expect("a held track");
    let heard = HeardAs {
        recording: Mbid::new("b84ee12a-09ef-421b-82de-0441a926375b").expect("mbid"),
        score: 96,
        title: "Lantern".into(),
        artist: Some("Example Band".into()),
    };

    here.note_recognition(track, Some(&heard), Agreement::Agrees)?;

    let elsewhere_at = MediaLocation::local(&another_encode);
    let elsewhere_track = elsewhere
        .track_held(&elsewhere_at, None)?
        .expect("a held track");
    let elsewhere_study =
        resonate_analysis::study(&elsewhere.sources(), &elsewhere_at, None, &Watch::default())
            .expect("a study");

    elsewhere.note_study(elsewhere_track, &elsewhere_study)?;

    for answered in here.answers_to_share(AnswersMark::default(), 10)? {
        for library in [&agreeing, &disagreeing] {
            library.take_shared_answer(&answered.recording, &answered.answer)?;
        }
    }

    let wanted = agreeing.prints_wanted(0, 10)?;
    let shared = here.print_to_share(wanted[0])?.expect("a print to share");
    let nothing_to_share = agreeing.print_to_share(wanted[0])?;

    let not_studied = unstudied.take_shared_print(wanted[0], &shared)?;
    let another_file = elsewhere.take_shared_print(wanted[0], &shared)?;
    let taken = agreeing.take_shared_print(wanted[0], &shared)?;
    let named_otherwise = disagreeing.take_shared_print(wanted[0], &shared)?;
    let again = agreeing.take_shared_print(wanted[0], &shared)?;

    let (_, agreeing_study) = agreeing.study_of(&location, None)?.expect("a study");
    let (_, disagreeing_study) = disagreeing
        .study_of(&MediaLocation::local(&renamed), None)?
        .expect("a study");

    assert_eq!(wanted.len(), 1);
    assert!(here.prints_wanted(0, 10)?.is_empty());
    assert_eq!(shared.print, print);
    assert_eq!(nothing_to_share, None);
    assert!(!not_studied);
    assert!(!another_file);
    assert!(taken);
    assert!(named_otherwise);
    assert!(!again);
    assert_eq!(agreeing_study.print, Some(print.clone()));
    assert_eq!(agreeing_study.heard_as, Some(heard.clone()));
    assert_eq!(agreeing_study.agreement, Some(Agreement::Agrees));
    assert!(agreeing_study.recognised.is_some());
    assert_eq!(disagreeing_study.print, Some(print));
    assert_eq!(disagreeing_study.heard_as, Some(heard));
    assert_eq!(disagreeing_study.agreement, Some(Agreement::Disagrees));
    assert!(agreeing.prints_wanted(0, 10)?.is_empty());
    assert!(elsewhere.print_to_share(wanted[0])?.is_none());
    Ok(())
}

#[test]
fn a_recognition_that_heard_nothing_travels_as_nothing_and_a_print_alone_leaves_the_recognition_owed()
-> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;

    scan(&here, &tree.root)?;
    scan(&there, &tree.root)?;

    let location = MediaLocation::local(&slow_water);

    studied_with_a_print(&here, &location)?;

    let track = here.track_held(&location, None)?.expect("a held track");
    let study = resonate_analysis::study(&there.sources(), &location, None, &Watch::default())
        .expect("a study");

    there.note_study(
        there.track_held(&location, None)?.expect("a held track"),
        &study,
    )?;

    let file = there.prints_wanted(0, 10)?[0];

    let printed_only = here.print_to_share(file)?.expect("a print to share");

    here.note_recognition(track, None, Agreement::Unheard)?;

    let heard_nothing = here.print_to_share(file)?.expect("a print to share");

    there.take_shared_print(file, &printed_only)?;

    let (_, owed) = there.study_of(&location, None)?.expect("a study");

    assert_eq!(printed_only.recognition, None);
    assert_eq!(
        heard_nothing.recognition,
        Some(resonate_core::SharedRecognition::Unheard)
    );
    assert!(owed.print.is_some());
    assert_eq!(owed.recognised, None);
    assert_eq!(there.prints_wanted(0, 10)?, [file]);

    there.take_shared_print(file, &heard_nothing)?;

    let (_, settled) = there.study_of(&location, None)?.expect("a study");

    assert_eq!(settled.heard_as, None);
    assert_eq!(settled.agreement, Some(Agreement::Unheard));
    assert!(settled.recognised.is_some());
    assert!(there.prints_wanted(0, 10)?.is_empty());
    Ok(())
}

fn low_tide(titles: &[&str]) -> Release {
    Release {
        id: Mbid::new("b84ee12a-09ef-421b-82de-0441a926375b").expect("an mbid"),
        group: Some(Mbid::new("a5bdf1b3-0cd8-3a1e-9e3a-0a4b1a4c4f0e").expect("an mbid")),
        title: "Tideline".into(),
        credit: vec![Credit {
            name: "Example Band".into(),
            joined_by: String::new(),
            mbid: Some(Mbid::new("83d91898-7763-47d7-b03b-b92132375c47").expect("an mbid")),
        }],
        date: Some("1971-10-30".into()),
        country: Some("GB".into()),
        label: Some("Harvest".into()),
        catalog_number: Some("SHVL 795".into()),
        barcode: None,
        kind: Some("Album".into()),
        disambiguation: None,
        has_front_cover: false,
        links: vec![Link::new(
            "discogs",
            "https://www.discogs.com/release/1".into(),
        )],
        media: vec![Medium {
            position: 1,
            format: Some("Vinyl".into()),
            title: None,
            tracks: titles
                .iter()
                .zip(1..)
                .map(|(title, position)| ReleaseTrack {
                    position,
                    number: position.to_string(),
                    title: (*title).into(),
                    artist: None,
                    recording: None,
                    track: None,
                    length: Some(Duration::from_secs(u64::from(SECONDS))),
                    isrcs: vec![format!("GBN9Y110000{position}")],
                    links: Vec::new(),
                })
                .collect(),
        }],
    }
}

fn album_of(library: &Library) -> Result<Album> {
    Ok(library
        .albums(&AlbumQuery::default())?
        .into_iter()
        .next()
        .expect("an album"))
}

#[test]
fn a_release_landed_on_one_catalog_lands_on_another_holding_the_album_and_is_not_asked_again()
-> Result<()> {
    let tree = Tree::new();

    tree.song(
        "Tideline/one.wav",
        "Small Mercies",
        "Example Band",
        "Tideline",
    );
    tree.song(
        "Tideline/lantern.wav",
        "Lantern",
        "Example Band",
        "Tideline",
    );

    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;

    scan(&here, &tree.root)?;
    scan(&there, &tree.root)?;

    let release = low_tide(&["Small Mercies", "Lantern"]);
    let album = album_of(&here)?.id;

    here.land_release(album, &release)?;
    here.rematch(album)?;

    let shared = here.answers_to_share(AnswersMark::default(), 10)?;
    let taken = shared
        .iter()
        .map(|answered| there.take_shared_answer(&answered.recording, &answered.answer))
        .collect::<Result<Vec<_>>>()?;
    let read_back = there.answers_to_share(AnswersMark::default(), 10)?;
    let landed = album_of(&there)?;
    let band = there
        .artist_named("Example Band")?
        .and_then(|artist| there.artist_detail(artist).transpose())
        .transpose()?
        .expect("an artist");

    assert_eq!(shared.len(), 1);
    assert!(matches!(&shared[0].answer, Answer::Release(_)));
    assert_eq!(taken, [true]);
    assert_eq!(landed.mbid, Some(release.id.clone()));
    assert_eq!(answers_of(&read_back), answers_of(&shared));
    assert_eq!(band.mbid, release.credit[0].mbid);
    assert!(there.albums_to_ask(WAITS, false)?.is_empty());
    assert!(there.tracks_to_ask(WAITS, false)?.is_empty());
    Ok(())
}

#[test]
fn a_release_the_album_held_there_does_not_strictly_match_is_never_written() -> Result<()> {
    let here_tree = Tree::new();
    let there_tree = Tree::new();
    let shorter_tree = Tree::new();

    for tree in [&here_tree, &there_tree] {
        tree.song(
            "Tideline/one.wav",
            "Small Mercies",
            "Example Band",
            "Tideline",
        );
        tree.song(
            "Tideline/lantern.wav",
            "Lantern",
            "Example Band",
            "Tideline",
        );
    }

    there_tree.song(
        "Tideline/paper boats.wav",
        "Paper Boats",
        "Example Band",
        "Tideline",
    );
    shorter_tree.song(
        "Tideline/lantern.wav",
        "Lantern",
        "Example Band",
        "Tideline",
    );

    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;
    let shorter = Library::open_in_memory()?;

    scan(&here, &here_tree.root)?;
    scan(&there, &there_tree.root)?;
    scan(&shorter, &shorter_tree.root)?;

    let album = album_of(&here)?.id;

    here.land_release(album, &low_tide(&["Small Mercies", "Lantern"]))?;
    here.rematch(album)?;

    let shared = here.answers_to_share(AnswersMark::default(), 10)?;
    let another_band = Recording {
        artist: "Example Brand".into(),
        ..shared[0].recording.clone()
    };

    assert_eq!(shared.len(), 1);
    assert!(there.take_shared_answer(&shared[0].recording, &shared[0].answer)?);
    assert!(!shorter.take_shared_answer(&shared[0].recording, &shared[0].answer)?);
    assert!(!there.take_shared_answer(&another_band, &shared[0].answer)?);
    assert_eq!(album_of(&there)?.mbid, None);
    assert_eq!(album_of(&shorter)?.mbid, None);
    assert!(
        there
            .answers_to_share(AnswersMark::default(), 10)?
            .is_empty()
    );
    Ok(())
}

#[test]
fn a_release_shared_by_a_track_held_under_another_name_lands_through_any_other_track_it_holds()
-> Result<()> {
    let here_tree = Tree::new();
    let there_tree = Tree::new();

    here_tree.song(
        "Tideline/one.wav",
        "Small Mercies",
        "Example Band",
        "Tideline",
    );
    there_tree.song(
        "Tideline/one.wav",
        "Un de ces jours",
        "Example Band",
        "Tideline",
    );

    for tree in [&here_tree, &there_tree] {
        tree.song(
            "Tideline/lantern.wav",
            "Lantern",
            "Example Band",
            "Tideline",
        );
    }

    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;

    scan(&here, &here_tree.root)?;
    scan(&there, &there_tree.root)?;

    let release = low_tide(&["Small Mercies", "Lantern"]);
    let album = album_of(&here)?.id;

    here.land_release(album, &release)?;
    here.rematch(album)?;

    let shared = here.answers_to_share(AnswersMark::default(), 10)?;
    let taken = there.take_shared_answer(&shared[0].recording, &shared[0].answer)?;

    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].recording.title, "Small Mercies");
    assert!(taken);
    assert_eq!(album_of(&there)?.mbid, Some(release.id));
    Ok(())
}

#[test]
fn a_cover_one_catalog_holds_for_a_release_lands_on_another_holding_it_without_one() -> Result<()> {
    let tree = Tree::new();

    tree.song(
        "Tideline/lantern.wav",
        "Lantern",
        "Example Band",
        "Tideline",
    );

    let here = Library::open_in_memory()?;
    let there = Library::open_in_memory()?;

    scan(&here, &tree.root)?;
    scan(&there, &tree.root)?;

    let release = low_tide(&["Lantern"]);
    let picture = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7; 64]].concat();

    for library in [&here, &there] {
        let album = album_of(library)?.id;

        library.land_release(album, &release)?;
    }

    let covered = album_of(&here)?.id;

    here.land_archive_cover(
        covered,
        &CoverArt {
            format: ImageFormat::Png,
            bytes: picture.clone(),
        },
    )?;

    let wanted = there.covers_wanted(10)?;
    let offered = here.cover_to_share(&release.id)?.expect("a cover to share");
    let not_a_picture = there.take_shared_cover(&release.id, b"not a picture")?;
    let taken = there.take_shared_cover(&release.id, &offered.bytes)?;
    let landed = there
        .cover_art(album_of(&there)?.id)?
        .expect("a cover landed");

    assert_eq!(wanted, std::slice::from_ref(&release.id));
    assert!(here.covers_wanted(10)?.is_empty());
    assert!(!not_a_picture);
    assert!(taken);
    assert_eq!(landed.bytes, picture);
    assert!(there.covers_wanted(10)?.is_empty());
    assert!(!there.take_shared_cover(&release.id, &offered.bytes)?);
    Ok(())
}

mod shared_lists {
    use std::time::Duration;

    use resonate_core::Recording;
    use resonate_library::{Error, Library, SharedAsRead};

    fn nothing_held() -> Vec<Recording> {
        vec![Recording {
            mbid: None,
            title: "Not held here".to_owned(),
            artist: "Ada".to_owned(),
            album: String::new(),
            length: Some(Duration::from_secs(1)),
        }]
    }

    #[test]
    fn a_shared_list_changed_or_deleted_since_it_was_read_is_not_written_over() {
        let library = Library::open_in_memory().expect("a catalog");

        let read = library
            .write_shared_playlist(None, "Mix", &nothing_held(), true, None)
            .expect("written");
        let at = Some((read.id, read.created));
        let as_read = Some(SharedAsRead {
            name: &read.name,
            entries: &read.entries,
        });

        let unmoved = library.write_shared_playlist(at, "Mix", &nothing_held(), true, as_read);

        assert!(unmoved.is_ok());

        library
            .rename_playlist(read.id, "Renamed here")
            .expect("renamed");

        let over_a_rename =
            library.write_shared_playlist(at, "From a friend", &nothing_held(), true, as_read);
        let renamed = library
            .shared_playlist(read.id, read.created)
            .expect("read")
            .expect("still held");

        assert!(matches!(
            over_a_rename,
            Err(Error::PlaylistMovedSinceDrawn { playlist }) if playlist == read.id
        ));
        assert_eq!(renamed.name, "Renamed here");

        library.remove_playlist(read.id).expect("deleted");

        let over_a_deletion =
            library.write_shared_playlist(at, "From a friend", &nothing_held(), true, as_read);

        assert!(matches!(
            over_a_deletion,
            Err(Error::PlaylistMovedSinceDrawn { playlist }) if playlist == read.id
        ));
        assert!(library.playlists_shared().expect("read").is_empty());
    }

    #[test]
    fn a_shared_list_leaves_the_personal_view_and_a_followed_one_refuses_an_edit() {
        let library = Library::open_in_memory().expect("a catalog");
        let own = library.create_playlist("Own").expect("made");

        let shared = library
            .write_shared_playlist(None, "Followed", &nothing_held(), false, None)
            .expect("written");
        let edited = library
            .write_shared_playlist(None, "Edited", &nothing_held(), true, None)
            .expect("written");
        let names: Vec<String> = library
            .synced_playlists()
            .expect("read")
            .into_iter()
            .map(|playlist| playlist.name)
            .collect();

        assert_eq!(names, ["Own"], "a shared list reached the personal ledger");
        assert_eq!(library.playlists_shared().expect("read").len(), 2);
        assert!(library.rename_playlist(own, "Still mine").is_ok());
        assert!(library.rename_playlist(edited.id, "Fine").is_ok());
        assert!(matches!(
            library.rename_playlist(shared.id, "Not mine"),
            Err(Error::PlaylistReadOnly(_))
        ));
        assert!(
            library.remove_playlist(shared.id).is_ok(),
            "a followed list can always be let go of"
        );
    }

    #[test]
    fn a_list_flagged_and_unflagged_comes_back_to_the_personal_view_with_its_row_kept() {
        let library = Library::open_in_memory().expect("a catalog");
        let id = library.create_playlist("Mix").expect("made");

        let created = library.playlist_stamp(id).expect("read");

        let flagged = library
            .flag_playlist_shared(id, created, true)
            .expect("flagged")
            .expect("the row stands");

        assert_eq!(flagged.name, "Mix");
        assert!(library.synced_playlists().expect("read").is_empty());

        library
            .unflag_playlist_shared(id, created)
            .expect("unflagged");

        assert_eq!(library.synced_playlists().expect("read").len(), 1);

        assert!(
            library
                .flag_playlist_shared(id, created + 1, true)
                .expect("asked")
                .is_none(),
            "a row whose id was reused is another list"
        );
    }
}

#[test]
fn a_listen_still_being_heard_is_offered_only_once_it_has_settled() -> Result<()> {
    let tree = Tree::new();
    let slow_water = tree.song("lantern.wav", "Lantern", "Example Band", "Tideline");
    let library = Library::open_in_memory()?;

    scan(&library, &tree.root)?;

    let counted = library
        .track_played(
            &MediaLocation::local(&slow_water),
            None,
            Duration::from_secs(2),
        )?
        .expect("a counted play");

    library.listened(counted.listen, Duration::from_secs(30))?;

    assert_eq!(library.listens_to_sync(0, 10)?, []);

    library.listened(counted.listen, Duration::from_secs(1))?;
    library.settle_listens_after(Duration::ZERO);

    let listens = library.listens_to_sync(0, 10)?;

    assert_eq!(listens.len(), 1);
    assert_eq!(listens[0].heard, Duration::from_secs(1));
    Ok(())
}

#[test]
fn a_playlist_a_sync_makes_inherits_no_link_from_a_deleted_one_whose_id_it_takes() -> Result<()> {
    let library = Library::open_in_memory()?;
    let linked = library
        .fill_from_the_link(&PlaylistLink::Deezer(7), "Night drive", &[], Upkeep::InStep)?
        .playlist;

    assert!(library.playlist_source(linked)?.is_some());

    library.remove_playlist(linked)?;

    let made = library.write_synced_playlist(None, "Morning", &[])?;

    assert_eq!(
        made.id, linked,
        "the deleted playlist's id was not taken again"
    );
    assert_eq!(library.playlist_source(made.id)?, None);
    Ok(())
}
