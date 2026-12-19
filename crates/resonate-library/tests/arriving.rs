use std::{
    cell::RefCell,
    io::{self, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use resonate_codec::{DecodeStatus, Decoder, Sources};
use resonate_core::{
    AudioBuffer, Frames, Gate as MeteredGate, MediaLocation, Meter, Metering, Resumable,
    Resumption, SourceId, ZoneId,
};
use resonate_library::{ARRIVING, Arrived, Found, Library, PollOptions, Result};
use resonate_providers::{
    Delivery, Error as ProvidedError, Extension, Identity, Obtained, Opening, Provider, ProviderOp,
    Providers, Result as ProvidedResult,
};

use crate::support::{
    ANOTHER_RECORDING, Canned, Fake, Tree, Wav, a_music_folder, low_tide_release, mbid,
    opened_with_a_vault, options, orbits_tree, scan, slow_water_found, waited_for,
};

const LASTS: Duration = Duration::from_secs(10);
const FRAMES: usize = 44_100 * 10;
const A_READ: usize = 16 << 10;
const GIVEN_FREELY: usize = 256 << 10;
const LOOKED_AGAIN_AFTER: Duration = Duration::from_millis(2);
const NO_TIME: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    Arrives,
    Fails,
}

struct HeldBack {
    source: SourceId,
    bytes: Vec<u8>,
    then: Then,
    released: Arc<AtomicBool>,
    opened: Arc<AtomicUsize>,
    ended: Arc<AtomicBool>,
}

impl HeldBack {
    fn offering(then: Then) -> Arc<Self> {
        Arc::new(Self {
            source: SourceId::new("shop").expect("a nameable source"),
            bytes: Wav::new().frames(FRAMES).build(),
            then,
            released: Arc::default(),
            opened: Arc::default(),
            ended: Arc::default(),
        })
    }

    fn registered(self: &Arc<Self>) -> Arc<Providers> {
        Arc::new(Providers::none().and(Arc::clone(self) as Arc<dyn Provider>))
    }

    fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
    }

    fn opened(&self) -> usize {
        self.opened.load(Ordering::SeqCst)
    }

    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

struct Dripping {
    provider: SourceId,
    bytes: Vec<u8>,
    at: usize,
    then: Then,
    released: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
}

impl Read for Dripping {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.at >= GIVEN_FREELY {
            while !self.released.load(Ordering::SeqCst) {
                thread::sleep(LOOKED_AGAIN_AFTER);
            }

            if self.then == Then::Fails {
                self.ended.store(true, Ordering::SeqCst);
                return Err(io::Error::other(ProvidedError::ToolFailed {
                    provider: self.provider.clone(),
                    op: ProviderOp::Download,
                    code: Some(1),
                }));
            }
        }

        let taking = into.len().min(A_READ).min(self.bytes.len() - self.at);

        into[..taking].copy_from_slice(&self.bytes[self.at..self.at + taking]);
        self.at += taking;

        if taking == 0 {
            self.ended.store(true, Ordering::SeqCst);
        }
        Ok(taking)
    }
}

impl Provider for HeldBack {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn find(&self, _: &Identity) -> ProvidedResult<Obtained> {
        let opened = Arc::clone(&self.opened);
        let dripping = Dripping {
            provider: self.source.clone(),
            bytes: self.bytes.clone(),
            at: 0,
            then: self.then,
            released: Arc::clone(&self.released),
            ended: Arc::clone(&self.ended),
        };

        Ok(Obtained::Found(Delivery::Stream {
            key: "track/lantern".into(),
            extension: Extension::new("wav")?,
            opening: Opening::new(move || {
                opened.fetch_add(1, Ordering::SeqCst);
                Opening::ready(dripping).open()
            }),
        }))
    }
}

fn lantern_fake() -> Fake {
    let mut release = low_tide_release();

    for row in &mut release.media[0].tracks {
        row.length = Some(LASTS);
    }
    Fake::new(Canned {
        found_songs: vec![slow_water_found()],
        releases: vec![release],
        ..Canned::default()
    })
}

fn lantern_found(library: &Library, fake: &Fake) -> Result<Found> {
    let orbits = orbits_tree();

    scan(library, &options(&orbits))?;
    Ok(library
        .found_elsewhere(fake, "lantern")?
        .into_iter()
        .next()
        .expect("the song is found elsewhere"))
}

fn heard_arriving(library: &Library, found: &Found) -> MediaLocation {
    let told = RefCell::new(Vec::new());

    assert!(
        waited_for(|| {
            told.borrow_mut().extend(library.take_what_arrived());
            !told.borrow().is_empty()
        }),
        "the song was never heard arriving"
    );

    match told.into_inner().as_slice() {
        [Arrived::Began { recording, at }] if *recording == found.recording => at.clone(),
        other => panic!("{other:?} was told in place of the song beginning to arrive"),
    }
}

fn rest_of(decoder: &mut Decoder, block: &mut AudioBuffer) -> resonate_codec::Result<Vec<u8>> {
    let mut heard = Vec::new();

    loop {
        match decoder.next_block(block)? {
            DecodeStatus::Decoded | DecodeStatus::Reformatted(_) => {
                heard.extend_from_slice(block.as_bytes());
            }

            DecodeStatus::EndOfStream => return Ok(heard),
        }
    }
}

fn whole_of(sources: &Sources, location: &MediaLocation) -> Vec<u8> {
    let (mut decoder, info) = Decoder::open(sources, location).expect("the kept song opens");
    let mut block = AudioBuffer::empty(info.spec);

    rest_of(&mut decoder, &mut block).expect("the kept song decodes")
}

fn kept_song(library: &Library) -> Result<MediaLocation> {
    let held = library.wants()?[0].held.expect("the want is held");

    Ok(library.track(held)?.expect("the held track").location)
}

#[test]
fn a_found_song_pressed_to_play_is_heard_while_it_downloads_and_lands_as_before() -> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);
    let providers = shop.registered();

    library.hear_as_it_arrives(&found.recording);

    assert!(library.foresee(&providers, &found));

    let arriving = heard_arriving(&library, &found);
    let sources = library.sources();

    let (mut decoder, info) = Decoder::open(&sources, &arriving).expect("what arrived opens");
    let mut block = AudioBuffer::empty(info.spec);

    let first = decoder.next_block(&mut block).expect("a block decodes");
    let mut heard = block.as_bytes().to_vec();

    assert_eq!(arriving.source().as_str(), ARRIVING);
    assert_eq!(first, DecodeStatus::Decoded);
    assert!(!shop.has_ended(), "the download had finished first");
    assert!(!info.is_seekable);
    assert_eq!(info.tags.title.as_deref(), Some("Lantern"));
    assert_eq!(info.tags.artist.as_deref(), Some("Example Band"));
    assert!(library.take_what_arrived().is_empty());

    library.want_found(&fake, &found)?;

    let polling = library.poll(Arc::clone(&providers), PollOptions::default())?;

    shop.release();

    let summary = polling.join()?;

    heard.extend(rest_of(&mut decoder, &mut block).expect("the rest decodes"));

    let kept = kept_song(&library)?;

    assert_eq!(summary.stats.kept, 1);
    assert_eq!(shop.opened(), 1, "the delivery was fetched twice");
    assert!(
        heard == whole_of(&sources, &kept),
        "the song skipped or repeated across its landing"
    );
    assert_eq!(
        library.take_what_arrived(),
        vec![Arrived::Kept {
            from: arriving,
            at: kept,
        }]
    );
    Ok(())
}

#[test]
fn a_song_heard_as_it_arrives_lands_in_the_music_folder_where_there_is_no_vault() -> Result<()> {
    let (_tree, library) = a_music_folder()?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);
    let providers = shop.registered();

    library.hear_as_it_arrives(&found.recording);
    library.foresee(&providers, &found);

    let arriving = heard_arriving(&library, &found);
    let sources = library.sources();

    let (_, info) = Decoder::open(&sources, &arriving).expect("what arrived opens");

    library.want_found(&fake, &found)?;
    shop.release();

    let summary = library
        .poll(Arc::clone(&providers), PollOptions::default())?
        .join()?;
    let kept = kept_song(&library)?;

    assert_eq!(info.tags.title.as_deref(), Some("Lantern"));
    assert_eq!(summary.stats.kept, 1);
    assert_eq!(shop.opened(), 1);
    assert_eq!(
        library.take_what_arrived(),
        vec![Arrived::Kept {
            from: arriving,
            at: kept,
        }]
    );
    Ok(())
}

#[test]
fn a_song_found_by_the_poll_alone_is_heard_as_it_arrives_too() -> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);

    library.hear_as_it_arrives(&found.recording);
    library.want_found(&fake, &found)?;

    let polling = library.poll(shop.registered(), PollOptions::default())?;
    let arriving = heard_arriving(&library, &found);

    assert!(!shop.has_ended(), "the download had finished first");

    shop.release();

    let summary = polling.join()?;

    assert_eq!(summary.stats.kept, 1);
    assert_eq!(shop.opened(), 1);
    assert_eq!(
        library.take_what_arrived(),
        vec![Arrived::Kept {
            from: arriving,
            at: kept_song(&library)?,
        }]
    );
    Ok(())
}

#[test]
fn a_download_that_fails_part_way_stops_the_song_it_was_heard_from() -> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Fails);
    let providers = shop.registered();

    library.hear_as_it_arrives(&found.recording);
    library.foresee(&providers, &found);

    let arriving = heard_arriving(&library, &found);
    let sources = library.sources();

    let (mut decoder, info) = Decoder::open(&sources, &arriving).expect("what arrived opens");
    let mut block = AudioBuffer::empty(info.spec);

    let first = decoder.next_block(&mut block).expect("a block decodes");

    library.want_found(&fake, &found)?;

    let polling = library.poll(Arc::clone(&providers), PollOptions::default())?;

    shop.release();

    let summary = polling.join()?;
    let rest = rest_of(&mut decoder, &mut block);
    let want = library.wants()?.remove(0);

    assert_eq!(first, DecodeStatus::Decoded);
    assert!(
        rest.is_err(),
        "a song cut off as it arrived ended as though it were whole"
    );
    assert_eq!(summary.stats.kept, 0);
    assert!(want.held.is_none());
    assert_eq!(
        library.take_what_arrived(),
        vec![Arrived::Stopped {
            from: arriving,
            title: "Lantern".to_owned(),
            let_go: false,
        }]
    );
    Ok(())
}

#[test]
fn a_song_nobody_pressed_to_play_is_downloaded_as_before_and_never_heard_arriving() -> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);
    let providers = shop.registered();

    assert!(library.foresee(&providers, &found));

    thread::sleep(NO_TIME);

    assert!(library.take_what_arrived().is_empty());
    assert_eq!(shop.opened(), 0, "a song nobody asked to hear was fetched");

    library.want_found(&fake, &found)?;
    shop.release();

    let summary = library
        .poll(Arc::clone(&providers), PollOptions::default())?
        .join()?;

    assert_eq!(summary.stats.kept, 1);
    assert_eq!(shop.opened(), 1);
    assert!(library.take_what_arrived().is_empty());
    Ok(())
}

#[test]
fn a_song_let_go_of_stops_arriving_and_is_not_offered_to_the_next_poll() -> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);
    let providers = shop.registered();

    library.hear_as_it_arrives(&found.recording);
    library.foresee(&providers, &found);

    let arriving = heard_arriving(&library, &found);
    let sources = library.sources();

    let (mut decoder, info) = Decoder::open(&sources, &arriving).expect("what arrived opens");
    let mut block = AudioBuffer::empty(info.spec);

    library.let_go_of_what_arrives(&found.recording);
    shop.release();

    assert!(rest_of(&mut decoder, &mut block).is_err());
    assert_eq!(
        library.take_what_arrived(),
        vec![Arrived::Stopped {
            from: arriving,
            title: "Lantern".to_owned(),
            let_go: true,
        }]
    );

    library.want_found(&fake, &found)?;

    let summary = library
        .poll(Arc::clone(&providers), PollOptions::default())?
        .join()?;

    assert_eq!(summary.stats.kept, 1);
    assert_eq!(
        shop.opened(),
        2,
        "the poll took the offer that was let go of"
    );
    assert!(library.take_what_arrived().is_empty());
    Ok(())
}

#[test]
fn a_press_on_another_song_is_the_one_heard_and_the_first_downloads_unheard() -> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);
    let providers = shop.registered();
    let another = mbid(ANOTHER_RECORDING);

    library.hear_as_it_arrives(&found.recording);
    library.hear_as_it_arrives(&another);

    assert!(library.foresee(&providers, &found));

    thread::sleep(NO_TIME);

    assert!(library.take_what_arrived().is_empty());
    assert_eq!(shop.opened(), 0);
    Ok(())
}

#[test]
fn nothing_is_heard_arriving_while_downloads_wait_on_a_metered_connection() -> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);
    let providers = shop.registered();
    let metering = Metering::new();

    metering.report(Meter::Metered);
    library.stall_downloads_by(MeteredGate::new(metering, true));
    library.hear_as_it_arrives(&found.recording);

    assert!(library.foresee(&providers, &found));

    thread::sleep(NO_TIME);

    assert!(library.take_what_arrived().is_empty());
    assert_eq!(shop.opened(), 0, "a metered connection was downloaded over");
    Ok(())
}

#[test]
fn a_poll_cancelled_under_a_song_being_heard_leaves_it_playing_and_offers_it_to_the_next()
-> Result<()> {
    let held = Tree::new();
    let (library, _vault) = opened_with_a_vault(&held)?;
    let fake = lantern_fake();

    let found = lantern_found(&library, &fake)?;
    let shop = HeldBack::offering(Then::Arrives);
    let providers = shop.registered();

    library.hear_as_it_arrives(&found.recording);
    library.foresee(&providers, &found);

    let arriving = heard_arriving(&library, &found);
    let sources = library.sources();

    let (mut decoder, info) = Decoder::open(&sources, &arriving).expect("what arrived opens");
    let mut block = AudioBuffer::empty(info.spec);

    library.want_found(&fake, &found)?;

    let polling = library.poll(Arc::clone(&providers), PollOptions::default())?;
    let progress = Arc::clone(polling.progress());

    assert!(waited_for(|| progress.snapshot().offered == 1));

    progress.cancel();

    let cancelled = polling.join()?;

    assert!(cancelled.cancelled);
    assert_eq!(cancelled.stats.kept, 0);
    assert!(library.take_what_arrived().is_empty());

    shop.release();

    let heard = rest_of(&mut decoder, &mut block).expect("the song plays on to its end");
    let summary = library
        .poll(Arc::clone(&providers), PollOptions::default())?
        .join()?;
    let kept = kept_song(&library)?;

    assert_eq!(summary.stats.kept, 1);
    assert_eq!(shop.opened(), 1, "the delivery was fetched again");
    assert!(heard == whole_of(&sources, &kept));
    assert_eq!(
        library.take_what_arrived(),
        vec![Arrived::Kept {
            from: arriving,
            at: kept,
        }]
    );
    Ok(())
}

#[test]
fn a_song_still_arriving_when_the_queue_was_kept_is_not_resumed_and_the_rest_is() -> Result<()> {
    let library = Library::open_in_memory()?;
    let arriving = MediaLocation::new(SourceId::new(ARRIVING).expect("a source"), "1");
    let held = MediaLocation::local("/music/held.flac");
    let row = |location: &MediaLocation| Resumable {
        location: location.clone(),
        span: None,
        held: None,
    };

    library.keep_resumption(
        ZoneId::FIRST,
        &Resumption {
            rows: vec![row(&arriving), row(&held)],
            order: vec![0, 1],
            row: 0,
            at: Frames(4_410),
            shuffle: false,
            repeat: None,
            next: None,
        },
    )?;

    let resumed = library.resumption()?.expect("the row that can be opened");
    let rows: Vec<MediaLocation> = resumed
        .rows
        .iter()
        .map(|row| row.location.clone())
        .collect();

    assert_eq!(rows, [held]);
    assert_eq!(resumed.landing(), 0);
    Ok(())
}
