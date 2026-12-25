use std::{
    env, fs,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use resonate_analysis::JUDGED_UNDER;
use resonate_core::{MediaLocation, SourceId, TrackHints};
use resonate_library::{
    Agreement, AlbumLink, AlbumMatch, AlbumNames, ArtistLink, ArtistMatch, ArtistPressings,
    ArtistProfile, Barcode, BarcodeMatch, CoverArt, Credit, Discography, EnrichOptions,
    EnrichSummary, Error, Fingerprinters, Fingerprints, GroupAsked, GroupMatch, ImportOptions,
    Isrc, Library, Link, LinkNames, LinkedPlaylist, LinkedProfile, LookupOp, LyricText,
    LyricsAsked, Mbid, Medium, Pace, PlaylistLink, Printed, ProfileLink, Recording, RecordingAsked,
    RecordingMatch, Reference, Release, ReleaseAsked, ReleaseGroup, ReleaseMatch, ReleaseTrack,
    Result, ScanOptions, SongLink, SongsAsked, SortOrder, Sounded, Sources, StreamAsked,
    StudyFilter, Track, TrackQuery, Vault, Verdict, WAITS,
};
use rustfft::{FftPlanner, num_complex::Complex};

use crate::support::beside;

const RATE: u32 = 44_100;
const SECONDS: u32 = 8;
const PERIOD: usize = 65_536;
const UTF8: u8 = 3;
const TITLE: &[u8; 4] = b"TIT2";
const ARTIST: &[u8; 4] = b"TPE1";
const ALBUM: &[u8; 4] = b"TALB";
const NUMBER: &[u8; 4] = b"TRCK";
const ISRC: &[u8; 4] = b"TSRC";
const RECORDING_ID: &[u8; 4] = b"UFID";
const MUSICBRAINZ_OWNER: &str = "http://musicbrainz.org";
const REPLAY_GAIN_REFERENCE_LUFS: f32 = -18.0;
const HEARD: &str = "d1e2f3a4-b5c6-4d7e-8f9a-0b1c2d3e4f5a";
const RIGHT: &str = "e2f3a4b5-c6d7-4e8f-9a0b-1c2d3e4f5a6b";
const TAGGED: &str = "f3a4b5c6-d7e8-4f9a-8b1c-2d3e4f5a6b7c";
const THURSDAY: &str = "a4b5c6d7-e8f9-4a0b-9c2d-3e4f5a6b7c8d";
const WEEK: &str = "b5c6d7e8-f9a0-4b1c-8d3e-4f5a6b7c8d9e";

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        Self {
            root: crate::support::fresh_folder_in(&env::temp_dir(), "resonate-studies"),
        }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, bytes).expect("a writable temporary file");
        path
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn synchsafe(value: u32) -> [u8; 4] {
    [
        ((value >> 21) & 0x7f) as u8,
        ((value >> 14) & 0x7f) as u8,
        ((value >> 7) & 0x7f) as u8,
        (value & 0x7f) as u8,
    ]
}

fn frame(into: &mut Vec<u8>, id: &[u8; 4], value: &str) {
    let mut body = if id == RECORDING_ID {
        let mut owned = MUSICBRAINZ_OWNER.as_bytes().to_vec();

        owned.push(0);
        owned
    } else {
        vec![UTF8]
    };

    body.extend_from_slice(value.as_bytes());
    into.extend_from_slice(id);
    into.extend_from_slice(&synchsafe(body.len() as u32));
    into.extend_from_slice(&[0, 0]);
    into.extend_from_slice(&body);
}

fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    into.extend_from_slice(id);
    into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    into.extend_from_slice(payload);
}

fn noise_up_to(ceiling_hz: f32, seed: u32) -> Vec<f32> {
    let bin_hz = RATE as f32 / PERIOD as f32;
    let mut state = seed;
    let mut spectrum = vec![Complex::<f32>::default(); PERIOD];

    for bin in 1..PERIOD / 2 {
        let hz = bin as f32 * bin_hz;

        if hz > ceiling_hz {
            break;
        }

        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

        let phase = (state >> 8) as f32 / (1 << 24) as f32 * std::f32::consts::TAU;

        spectrum[bin] = Complex::from_polar(1.0 / hz.sqrt(), phase);
        spectrum[PERIOD - bin] = spectrum[bin].conj();
    }

    FftPlanner::new()
        .plan_fft_inverse(PERIOD)
        .process(&mut spectrum);

    let peak = spectrum
        .iter()
        .map(|sample| sample.re.abs())
        .fold(0.0, f32::max);
    spectrum
        .iter()
        .map(|sample| sample.re / peak * 0.5)
        .collect()
}

#[derive(Clone, Copy)]
enum Sampled {
    Sixteen,
    Float,
}

impl Sampled {
    const fn format_tag(self) -> u16 {
        match self {
            Self::Sixteen => 1,
            Self::Float => 3,
        }
    }

    const fn bytes(self) -> u16 {
        match self {
            Self::Sixteen => 2,
            Self::Float => 4,
        }
    }

    fn write(self, into: &mut Vec<u8>, sample: f32) {
        let sixteen = (sample * 32_767.0) as i16;
        match self {
            Self::Sixteen => into.extend_from_slice(&sixteen.to_le_bytes()),
            Self::Float => into.extend_from_slice(&(f32::from(sixteen) / 32_768.0).to_le_bytes()),
        }
    }
}

fn song(ceiling_hz: f32, seed: u32, tags: &[(&[u8; 4], &str)]) -> Vec<u8> {
    song_in(Sampled::Sixteen, ceiling_hz, seed, tags)
}

fn song_in(sampled: Sampled, ceiling_hz: f32, seed: u32, tags: &[(&[u8; 4], &str)]) -> Vec<u8> {
    wave(sampled, &noise_up_to(ceiling_hz, seed), tags)
}

fn silence(tags: &[(&[u8; 4], &str)]) -> Vec<u8> {
    wave(Sampled::Sixteen, &[0.0; PERIOD], tags)
}

fn wave(sampled: Sampled, period: &[f32], tags: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let mut data = Vec::new();

    for frame in 0..(RATE * SECONDS) as usize {
        sampled.write(&mut data, period[frame % PERIOD]);
        sampled.write(&mut data, period[(frame + PERIOD / 3) % PERIOD]);
    }

    let block = 2 * sampled.bytes();
    let mut format = Vec::new();

    format.extend_from_slice(&sampled.format_tag().to_le_bytes());
    format.extend_from_slice(&2_u16.to_le_bytes());
    format.extend_from_slice(&RATE.to_le_bytes());
    format.extend_from_slice(&(RATE * u32::from(block)).to_le_bytes());
    format.extend_from_slice(&block.to_le_bytes());
    format.extend_from_slice(&(8 * sampled.bytes()).to_le_bytes());

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"data", &data);

    let mut id3 = Vec::new();

    for (id, value) in tags {
        frame(&mut id3, id, value);
    }

    let mut file = Vec::new();

    if !id3.is_empty() {
        file.extend_from_slice(b"ID3\x04\x00\x00");
        file.extend_from_slice(&synchsafe(id3.len() as u32));
        file.extend_from_slice(&id3);
    }

    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

struct Silent {
    source: SourceId,
    known: Option<Recording>,
}

impl Silent {
    fn new() -> Self {
        Self {
            source: SourceId::new("musicbrainz").expect("a nameable source"),
            known: None,
        }
    }
}

impl Reference for Silent {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn release(&self, _id: &Mbid) -> Result<Option<Release>> {
        Ok(None)
    }

    fn find_release(&self, _asked: &ReleaseAsked) -> Result<Vec<ReleaseMatch>> {
        Ok(Vec::new())
    }

    fn recording(&self, id: &Mbid) -> Result<Option<Recording>> {
        Ok(self.known.clone().filter(|known| &known.id == id))
    }

    fn recordings_of_isrc(&self, _isrc: &Isrc) -> Result<Vec<Recording>> {
        Ok(Vec::new())
    }

    fn find_recording(&self, _asked: &RecordingAsked) -> Result<Vec<RecordingMatch>> {
        Ok(Vec::new())
    }

    fn find_songs(&self, _asked: &SongsAsked) -> Result<Vec<RecordingMatch>> {
        Ok(Vec::new())
    }

    fn release_group(&self, _id: &Mbid) -> Result<Option<ReleaseGroup>> {
        Ok(None)
    }

    fn find_release_group(&self, _asked: &GroupAsked) -> Result<Vec<GroupMatch>> {
        Ok(Vec::new())
    }

    fn find_albums(&self, _words: &str) -> Result<Vec<AlbumMatch>> {
        Ok(Vec::new())
    }

    fn group_cover(&self, _group: &Mbid) -> Result<Option<CoverArt>> {
        Ok(None)
    }

    fn artist(&self, _id: &Mbid) -> Result<Option<ArtistProfile>> {
        Ok(None)
    }

    fn find_artist(&self, _name: &str) -> Result<Vec<ArtistMatch>> {
        Ok(Vec::new())
    }

    fn release_groups_of(&self, _artist: &Mbid, _from: u32) -> Result<Discography> {
        Ok(Discography::default())
    }

    fn releases_of_group(&self, _group: &Mbid) -> Result<Vec<resonate_library::Release>> {
        Ok(Vec::new())
    }

    fn releases_of_artist(&self, _artist: &Mbid, _from: u32) -> Result<ArtistPressings> {
        Ok(ArtistPressings::default())
    }

    fn cover(&self, _release: &Mbid, _group: Option<&Mbid>) -> Result<Option<CoverArt>> {
        Ok(None)
    }

    fn portrait(&self, _links: &[Link]) -> Result<Option<CoverArt>> {
        Ok(None)
    }

    fn streamed_at(&self, _asked: &StreamAsked) -> Result<Option<Link>> {
        Ok(None)
    }

    fn lyrics(&self, _asked: &LyricsAsked) -> Result<Option<LyricText>> {
        Ok(None)
    }

    fn song_linked(&self, _link: &SongLink) -> Result<Option<LinkNames>> {
        Ok(None)
    }

    fn album_linked(&self, _link: &AlbumLink) -> Result<Option<AlbumNames>> {
        Ok(None)
    }

    fn artist_linked(&self, _link: &ArtistLink) -> Result<Option<String>> {
        Ok(None)
    }

    fn playlist_linked(&self, _link: &PlaylistLink) -> Result<Option<LinkedPlaylist>> {
        Ok(None)
    }

    fn profile_linked(&self, _link: &ProfileLink) -> Result<Option<LinkedProfile>> {
        Ok(None)
    }

    fn artist_at(&self, _page: &str) -> Result<Option<Mbid>> {
        Ok(None)
    }

    fn releases_by_barcode(&self, _barcode: &Barcode) -> Result<Vec<BarcodeMatch>> {
        Ok(Vec::new())
    }
}

struct ByEar {
    source: SourceId,
    heard: Vec<(&'static str, RecordingMatch)>,
    asked: AtomicU64,
}

impl ByEar {
    fn new(heard: Vec<(&'static str, RecordingMatch)>) -> Self {
        Self {
            source: SourceId::new("by-ear").expect("a nameable source"),
            heard,
            asked: AtomicU64::new(0),
        }
    }
}

impl Fingerprints for ByEar {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn recognise(&self, sounded: &Sounded) -> Result<Printed> {
        self.asked.fetch_add(1, Ordering::Relaxed);

        assert!(!sounded.print.encoded().is_empty());

        let name = sounded
            .location
            .as_path()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let found: Vec<RecordingMatch> = self
            .heard
            .iter()
            .filter(|(file, _)| *file == name)
            .map(|(_, found)| found.clone())
            .collect();
        Ok(if found.is_empty() {
            Printed::Nothing
        } else {
            Printed::Recognised(found)
        })
    }
}

fn heard_as(recording: &str, title: &str, artist: &str, score: u8) -> RecordingMatch {
    RecordingMatch {
        recording: Mbid::new(recording).expect("an mbid"),
        score,
        title: title.to_owned(),
        credit: vec![Credit {
            name: artist.to_owned(),
            joined_by: String::new(),
            mbid: None,
        }],
        length: Some(Duration::from_secs(u64::from(SECONDS))),
        isrcs: Vec::new(),
        releases: Vec::new(),
    }
}

fn scanned(tree: &Tree) -> Result<Library> {
    let library = Library::open_in_memory()?;
    let summary = library
        .scan(ScanOptions {
            roots: vec![tree.path().to_path_buf()],
            incremental: true,
            follow_symlinks: false,
            extract_cover_art: false,
            workers: NonZeroUsize::MIN,
        })?
        .join()?;

    assert!(!summary.cancelled);
    Ok(library)
}

fn rescanned(library: &Library, tree: &Tree) -> Result<()> {
    library
        .scan(ScanOptions {
            roots: vec![tree.path().to_path_buf()],
            incremental: true,
            follow_symlinks: false,
            extract_cover_art: false,
            workers: NonZeroUsize::MIN,
        })?
        .join()?;
    Ok(())
}

fn enriched(
    library: &Library,
    reference: Silent,
    fingerprinters: Fingerprinters,
) -> Result<EnrichSummary> {
    let summary = library
        .enrich(
            Arc::new(reference),
            Arc::new(fingerprinters),
            EnrichOptions {
                pace: Pace::Hurried,
                ..EnrichOptions::default()
            },
        )?
        .join()?;

    assert!(!summary.cancelled);
    Ok(summary)
}

fn matched(library: &Library, text: &str) -> Result<Vec<String>> {
    Ok(library
        .tracks(&TrackQuery {
            text: Some(text.to_owned()),
            sort: SortOrder::Title,
            reading: SortOrder::Title.reads(),
            ..TrackQuery::default()
        })?
        .into_iter()
        .map(|track| track.title)
        .collect())
}

#[test]
fn a_studied_track_is_hinted_the_gain_its_loudness_and_its_albums_ask_for() -> Result<()> {
    let tree = Tree::new();
    let first = tree.write(
        "1.wav",
        &song(
            21_700.0,
            1,
            &[(TITLE, "One"), (ARTIST, "Ada"), (ALBUM, "Orbits")],
        ),
    );

    tree.write(
        "2.wav",
        &song(
            21_700.0,
            2,
            &[(TITLE, "Two"), (ARTIST, "Ada"), (ALBUM, "Orbits")],
        ),
    );

    let library = scanned(&tree)?;

    enriched(&library, Silent::new(), Fingerprinters::none())?;

    let (_, studied) = library
        .study_of(&MediaLocation::local(&first), None)?
        .expect("a study");
    let loudness = studied.loudness.expect("a measured loudness");
    let hints = library.hinting().hints(&MediaLocation::local(&first), None);
    let track = hints.measured.track.expect("a measured track gain").get();

    assert!(
        (track - (REPLAY_GAIN_REFERENCE_LUFS - loudness)).abs() < 1e-3,
        "a track measured at {loudness} LUFS was hinted {track} dB"
    );

    let album = hints.measured.album.expect("a measured album gain").get();

    assert!(
        (album - track).abs() < 1.0,
        "two tracks of one loudness were hinted an album gain of {album} dB against {track} dB"
    );

    tree.write(
        "3.wav",
        &song(
            21_700.0,
            3,
            &[(TITLE, "Three"), (ARTIST, "Ada"), (ALBUM, "Orbits")],
        ),
    );
    rescanned(&library, &tree)?;

    assert_eq!(
        library
            .hinting()
            .hints(&MediaLocation::local(&first), None)
            .measured
            .album,
        None,
        "an album one of whose tracks is unstudied was hinted a gain for all of it"
    );
    Ok(())
}

#[test]
fn a_silent_track_studied_leaves_its_album_the_gain_the_others_ask_for() -> Result<()> {
    let tree = Tree::new();
    let first = tree.write(
        "1.wav",
        &song(
            21_700.0,
            1,
            &[(TITLE, "One"), (ARTIST, "Ada"), (ALBUM, "Orbits")],
        ),
    );
    let spacer = tree.write(
        "2.wav",
        &silence(&[(TITLE, "Spacer"), (ARTIST, "Ada"), (ALBUM, "Orbits")]),
    );
    let library = scanned(&tree)?;

    enriched(&library, Silent::new(), Fingerprinters::none())?;

    let (_, silent) = library
        .study_of(&MediaLocation::local(&spacer), None)?
        .expect("the spacer is studied");
    let hints = library.hinting().hints(&MediaLocation::local(&first), None);
    let track = hints.measured.track.expect("a measured track gain").get();
    let album = hints
        .measured
        .album
        .expect("an album whose silent track was studied is hinted a gain")
        .get();

    assert_eq!(silent.loudness, None);
    assert!(
        (album - track).abs() < 1e-3,
        "an album of one sounding track and one gated out was hinted {album} dB against {track} dB"
    );
    Ok(())
}

#[test]
fn every_track_is_studied_as_the_pass_runs_and_a_padded_file_is_found_fake() -> Result<()> {
    let tree = Tree::new();

    tree.write(
        "genuine.wav",
        &song(21_700.0, 1, &[(TITLE, "Genuine"), (ARTIST, "Ada")]),
    );

    let fake = tree.write(
        "padded.wav",
        &song_in(
            Sampled::Float,
            16_000.0,
            2,
            &[(TITLE, "Padded"), (ARTIST, "Ada")],
        ),
    );
    let library = scanned(&tree)?;

    let summary = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(summary.stats.studied, 2);
    assert_eq!(summary.stats.fakes, 1);
    assert_eq!(summary.stats.recognised, 0);

    let fakes = library.studies(StudyFilter {
        fakes: true,
        ..StudyFilter::default()
    })?;

    assert_eq!(fakes.len(), 1);
    assert_eq!(fakes[0].title, "Padded");

    let cutoff = fakes[0].studied.cutoff.expect("a wall");

    assert!((15_700..=16_300).contains(&cutoff.hz), "{}", cutoff.hz);
    assert!(fakes[0].studied.print.is_some());

    let (_, studied) = library
        .study_of(&MediaLocation::local(&fake), None)?
        .expect("a study");

    assert_eq!(studied.verdict, Verdict::Fake);
    assert_eq!(studied.recognised, None);
    assert_eq!(library.studies(StudyFilter::default())?.len(), 2);

    assert_admitted_as_queried(&library)?;

    let hints = library.hinting().hints(&MediaLocation::local(&fake), None);
    let true_peak = hints.true_peak.expect("a measured true peak").get();

    assert!(
        true_peak >= studied.peak && true_peak > 0.0,
        "the true peak {true_peak} reads under the sample peak {}",
        studied.peak
    );

    let lowpass = hints.lowpass.expect("the wall as a hint").centihertz() / 100;

    assert!((15_700..=16_300).contains(&lowpass), "{lowpass}");
    assert_eq!(
        library
            .hinting()
            .hints(&MediaLocation::local(tree.path().join("absent.wav")), None),
        TrackHints::default()
    );

    assert_eq!(matched(&library, "is:fake")?, vec!["Padded"]);
    assert_eq!(matched(&library, "-is:fake")?, vec!["Genuine"]);

    let again = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(
        again.stats.studied, 0,
        "a study already held is not taken again"
    );
    Ok(())
}

struct Refusing {
    source: SourceId,
    asked: AtomicU64,
}

impl Fingerprints for Refusing {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn recognise(&self, _sounded: &Sounded) -> Result<Printed> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        Err(Error::Refused {
            op: LookupOp::Recognise,
            status: 503,
        })
    }
}

fn short_song_at(rate: u32, seconds: u32, seed: u32, tags: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9e37_79b9).wrapping_add(1);
    let mut data = Vec::with_capacity((rate * seconds) as usize * 4);

    for _ in 0..(rate * seconds) as usize {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

        let sample = ((state >> 16) as i16) / 2;

        data.extend_from_slice(&sample.to_le_bytes());
        data.extend_from_slice(&sample.to_le_bytes());
    }

    let block = 4_u16;
    let mut format = Vec::new();

    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&2_u16.to_le_bytes());
    format.extend_from_slice(&rate.to_le_bytes());
    format.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    format.extend_from_slice(&block.to_le_bytes());
    format.extend_from_slice(&16_u16.to_le_bytes());

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"data", &data);

    let mut id3 = Vec::new();

    for (id, value) in tags {
        frame(&mut id3, id, value);
    }

    let mut file = Vec::new();

    if !id3.is_empty() {
        file.extend_from_slice(b"ID3\x04\x00\x00");
        file.extend_from_slice(&synchsafe(id3.len() as u32));
        file.extend_from_slice(&id3);
    }

    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

#[test]
fn a_service_refusing_every_print_is_given_up_on_before_the_whole_pool_is_asked() -> Result<()> {
    const TRACKS: u32 = 24;
    const PRINT_RATE: u32 = 11_025;
    const PRINT_SECONDS: u32 = 4;

    let tree = Tree::new();

    for seed in 0..TRACKS {
        tree.write(
            &format!("track {seed}.wav"),
            &short_song_at(
                PRINT_RATE,
                PRINT_SECONDS,
                seed + 1,
                &[(TITLE, &format!("Track {seed}")), (ARTIST, "Ada")],
            ),
        );
    }

    let library = scanned(&tree)?;
    let refusing = Arc::new(Refusing {
        source: SourceId::new("refusing").expect("a nameable source"),
        asked: AtomicU64::new(0),
    });

    let summary = enriched(
        &library,
        Silent::new(),
        Fingerprinters::none().and(Arc::clone(&refusing) as Arc<dyn Fingerprints>),
    )?;

    assert_eq!(summary.stats.studied, u64::from(TRACKS));
    assert_eq!(summary.stats.recognised, 0);

    let asked = refusing.asked.load(Ordering::Relaxed);

    assert!(
        asked < u64::from(TRACKS),
        "{asked} of {TRACKS} tracks were asked of a service that refused every one"
    );
    Ok(())
}

#[test]
fn a_track_whose_audio_is_another_song_is_misnamed_and_one_that_agrees_is_not() -> Result<()> {
    let tree = Tree::new();

    tree.write(
        "right.wav",
        &song(21_700.0, 3, &[(TITLE, "Tuesday"), (ARTIST, "Ada")]),
    );

    let renamed = tree.write(
        "renamed.wav",
        &song(21_700.0, 4, &[(TITLE, "Tuesday Again"), (ARTIST, "Ada")]),
    );
    let library = scanned(&tree)?;
    let ear = Arc::new(ByEar::new(vec![
        ("right.wav", heard_as(RIGHT, "Tuesday", "Ada", 97)),
        ("renamed.wav", heard_as(HEARD, "Wednesday", "Grace", 96)),
    ]));

    let summary = enriched(
        &library,
        Silent::new(),
        Fingerprinters::none().and(Arc::clone(&ear) as Arc<dyn Fingerprints>),
    )?;

    assert_eq!(summary.stats.studied, 2);
    assert_eq!(summary.stats.recognised, 2);
    assert_eq!(summary.stats.misnamed, 1);
    assert_eq!(
        ear.asked.load(Ordering::Relaxed),
        2,
        "each track is asked about once"
    );

    let (_, studied) = library
        .study_of(&MediaLocation::local(&renamed), None)?
        .expect("a study");

    assert_eq!(studied.agreement, Some(Agreement::Disagrees));

    let heard = studied.heard_as.expect("what it was heard as");

    assert_eq!(heard.title, "Wednesday");
    assert_eq!(heard.artist.as_deref(), Some("Grace"));
    assert_eq!(heard.score, 96);

    assert_eq!(matched(&library, "is:misnamed")?, vec!["Tuesday Again"]);

    let misnamed = library.studies(StudyFilter {
        misnamed: true,
        ..StudyFilter::default()
    })?;

    assert_eq!(misnamed.len(), 1);

    assert_admitted_as_queried(&library)?;

    let again = enriched(
        &library,
        Silent::new(),
        Fingerprinters::none().and(Arc::clone(&ear) as Arc<dyn Fingerprints>),
    )?;

    assert_eq!(again.stats.recognised, 0);
    assert_eq!(
        ear.asked.load(Ordering::Relaxed),
        2,
        "a recognition held is not asked again"
    );
    Ok(())
}

#[test]
fn a_track_heard_as_another_song_takes_that_name_when_asked_and_keeps_it_through_a_rescan()
-> Result<()> {
    let tree = Tree::new();
    let renamed = tree.write(
        "renamed.wav",
        &song(21_700.0, 4, &[(TITLE, "Tuesday Again"), (ARTIST, "Ada")]),
    );
    let library = scanned(&tree)?;
    let ear = Arc::new(ByEar::new(vec![(
        "renamed.wav",
        heard_as(HEARD, "Wednesday", "Grace", 96),
    )]));

    enriched(
        &library,
        Silent::new(),
        Fingerprinters::none().and(Arc::clone(&ear) as Arc<dyn Fingerprints>),
    )?;

    let track = library
        .track_at(&renamed, None)?
        .expect("the scanned track")
        .id;

    let taken = library
        .take_what_was_heard(track)?
        .expect("what the audio was heard as");

    assert_eq!(taken.title, "Wednesday");
    assert_eq!(taken.artist.as_deref(), Some("Grace"));
    assert_eq!(taken.recording.as_str(), HEARD);

    let named = library.track(track)?.expect("the renamed track");

    assert_eq!(named.title, "Wednesday");
    assert_eq!(named.artist.as_deref(), Some("Grace"));

    let recorded = |library: &Library| {
        library
            .shareable(track)
            .ok()
            .flatten()
            .and_then(|shared| shared.recording)
            .map(|recording| recording.as_str().to_owned())
    };

    assert_eq!(recorded(&library).as_deref(), Some(HEARD));

    let (_, studied) = library
        .study_of(&MediaLocation::local(&renamed), None)?
        .expect("a study");

    assert_eq!(studied.agreement, Some(Agreement::Agrees));
    assert!(matched(&library, "is:misnamed")?.is_empty());
    assert_eq!(matched(&library, "wednesday grace")?, vec!["Wednesday"]);

    library
        .scan(ScanOptions {
            roots: vec![tree.path().to_path_buf()],
            incremental: false,
            follow_symlinks: false,
            extract_cover_art: false,
            workers: NonZeroUsize::MIN,
        })?
        .join()?;

    let rescanned = library.track(track)?.expect("the rescanned track");

    assert_eq!(rescanned.title, "Wednesday");
    assert_eq!(recorded(&library).as_deref(), Some(HEARD));
    Ok(())
}

fn a_week(tree: &Tree) -> PathBuf {
    tree.write(
        "thursday.wav",
        &song(
            21_700.0,
            7,
            &[
                (TITLE, "Thursday"),
                (ARTIST, "Ada"),
                (ALBUM, "Week"),
                (NUMBER, "2"),
            ],
        ),
    );
    tree.write(
        "renamed.wav",
        &song(
            21_700.0,
            4,
            &[
                (TITLE, "Tuesday Again"),
                (ARTIST, "Ada"),
                (ALBUM, "Week"),
                (NUMBER, "1"),
                (ISRC, "GBAAA0000001"),
                (RECORDING_ID, TAGGED),
            ],
        ),
    )
}

fn week_row(position: u32, title: &str, recording: &str) -> ReleaseTrack {
    ReleaseTrack {
        position,
        number: position.to_string(),
        title: title.to_owned(),
        artist: Some("Ada".to_owned()),
        recording: Some(Mbid::new(recording).expect("an mbid")),
        track: None,
        length: Some(Duration::from_secs(u64::from(SECONDS))),
        isrcs: Vec::new(),
        links: Vec::new(),
    }
}

fn week(rows: Vec<ReleaseTrack>) -> Release {
    Release {
        id: Mbid::new(WEEK).expect("an mbid"),
        group: None,
        title: "Week".to_owned(),
        credit: vec![Credit {
            name: "Ada".to_owned(),
            joined_by: String::new(),
            mbid: None,
        }],
        date: None,
        country: None,
        label: None,
        catalog_number: None,
        barcode: None,
        kind: None,
        disambiguation: None,
        has_front_cover: false,
        links: Vec::new(),
        media: vec![Medium {
            position: 1,
            format: None,
            title: None,
            tracks: rows,
        }],
    }
}

fn heard_in_a_week(tree: &Tree, rows: Vec<ReleaseTrack>) -> Result<(Library, Track)> {
    let renamed = a_week(tree);
    let library = scanned(tree)?;
    let ear = Arc::new(ByEar::new(vec![(
        "renamed.wav",
        heard_as(HEARD, "Wednesday", "Grace", 96),
    )]));

    enriched(
        &library,
        Silent::new(),
        Fingerprinters::none().and(ear as Arc<dyn Fingerprints>),
    )?;

    let track = library
        .track_at(&renamed, None)?
        .expect("the scanned track");
    let album = track.album_id.expect("the track's album");

    library.land_release(album, &week(rows))?;
    library.rematch(album)?;
    Ok((library, track))
}

fn paired_to(library: &Library, track: &Track) -> Result<Vec<String>> {
    Ok(library
        .release_tracks(track.album_id.expect("the track's album"))?
        .into_iter()
        .filter(|row| row.track == Some(track.id))
        .map(|row| row.title)
        .collect())
}

#[test]
fn a_name_taken_from_the_audio_moves_the_track_to_the_row_of_the_album_that_song_is() -> Result<()>
{
    let tree = Tree::new();
    let (library, track) = heard_in_a_week(
        &tree,
        vec![
            week_row(1, "Tuesday Again", TAGGED),
            week_row(2, "Thursday", THURSDAY),
            week_row(3, "Wednesday", HEARD),
        ],
    )?;

    assert_eq!(paired_to(&library, &track)?, vec!["Tuesday Again"]);

    library
        .take_what_was_heard(track.id)?
        .expect("a name to take");

    assert_eq!(paired_to(&library, &track)?, vec!["Wednesday"]);

    let seated = library.track(track.id)?.expect("the track");

    assert_eq!(seated.track_number, Some(3));
    assert_eq!(seated.disc_number, Some(1));
    Ok(())
}

#[test]
fn a_name_taken_from_the_audio_lets_go_of_what_the_file_said_it_was_through_a_rescan() -> Result<()>
{
    let tree = Tree::new();
    let (library, track) = heard_in_a_week(
        &tree,
        vec![
            week_row(1, "Tuesday Again", TAGGED),
            week_row(2, "Thursday", THURSDAY),
        ],
    )?;

    assert_eq!(paired_to(&library, &track)?, vec!["Tuesday Again"]);
    assert!(
        !library.tracks_to_ask(WAITS, false)?.contains(&track.id),
        "a paired track is not asked about"
    );

    library
        .take_what_was_heard(track.id)?
        .expect("a name to take");

    let unseated = |library: &Library| -> Result<()> {
        assert!(paired_to(library, &track)?.is_empty());

        let held = library.track(track.id)?.expect("the track");

        assert_eq!(held.title, "Wednesday");
        assert_eq!(held.track_number, None);

        let shared = library.shareable(track.id)?.expect("a share");

        assert_eq!(
            shared.recording.as_ref().map(Mbid::as_str),
            Some(HEARD),
            "the recording the file carries is not put back"
        );
        assert!(
            library.tracks_to_ask(WAITS, false)?.contains(&track.id),
            "the track is asked about under the recording it was heard as"
        );
        Ok(())
    };

    unseated(&library)?;

    library.rematch(track.album_id.expect("the track's album"))?;
    unseated(&library)?;

    library
        .scan(ScanOptions {
            roots: vec![tree.path().to_path_buf()],
            incremental: false,
            follow_symlinks: false,
            extract_cover_art: false,
            workers: NonZeroUsize::MIN,
        })?
        .join()?;
    library.rematch(track.album_id.expect("the track's album"))?;
    unseated(&library)?;
    Ok(())
}

#[test]
fn a_track_heard_as_nothing_has_nothing_to_take() -> Result<()> {
    let tree = Tree::new();
    let quiet = tree.write(
        "quiet.wav",
        &song(21_700.0, 6, &[(TITLE, "Tuesday"), (ARTIST, "Ada")]),
    );
    let library = scanned(&tree)?;

    let track = library.track_at(&quiet, None)?.expect("the scanned track");

    assert_eq!(library.take_what_was_heard(track.id)?, None);
    assert_eq!(
        library.track(track.id)?.expect("the track").title,
        "Tuesday"
    );
    Ok(())
}

#[test]
fn a_track_that_names_nothing_is_named_by_what_its_audio_was_heard_as() -> Result<()> {
    let tree = Tree::new();
    let unnamed = tree.write("untitled.wav", &song(21_700.0, 5, &[]));
    let library = scanned(&tree)?;
    let ear = Arc::new(ByEar::new(vec![(
        "untitled.wav",
        heard_as(HEARD, "Found by Ear", "Grace", 99),
    )]));
    let reference = Silent {
        known: Some(heard_as(HEARD, "Found by Ear", "Grace", 100).into_recording()),
        ..Silent::new()
    };

    enriched(
        &library,
        reference,
        Fingerprinters::none().and(Arc::clone(&ear) as Arc<dyn Fingerprints>),
    )?;

    let (id, studied) = library
        .study_of(&MediaLocation::local(&unnamed), None)?
        .expect("a study");

    assert_eq!(studied.agreement, Some(Agreement::Unnamed));

    let track = library.track(id)?.expect("the track");

    assert_eq!(track.title, "Found by Ear");
    assert_eq!(ear.asked.load(Ordering::Relaxed), 1);
    Ok(())
}

#[test]
fn a_file_that_changed_forgets_its_study_and_is_studied_again() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write(
        "changing.wav",
        &song(21_700.0, 6, &[(TITLE, "Changing"), (ARTIST, "Ada")]),
    );
    let library = scanned(&tree)?;

    enriched(&library, Silent::new(), Fingerprinters::none())?;

    let location = MediaLocation::local(&path);

    assert_eq!(
        library
            .study_of(&location, None)?
            .map(|(_, held)| held.verdict),
        Some(Verdict::Genuine)
    );

    rescanned(&library, &tree)?;

    assert!(
        library.study_of(&location, None)?.is_some(),
        "an unchanged file keeps its study"
    );

    tree.write(
        "changing.wav",
        &song(
            16_000.0,
            7,
            &[(TITLE, "Changing"), (ARTIST, "Ada"), (b"TALB", "Now")],
        ),
    );
    rescanned(&library, &tree)?;

    assert!(library.study_of(&location, None)?.is_none());

    let summary = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(summary.stats.studied, 1);
    assert_eq!(
        library
            .study_of(&location, None)?
            .map(|(_, held)| held.verdict),
        Some(Verdict::Suspect)
    );
    Ok(())
}

#[test]
fn a_lone_wall_kept_as_fake_under_the_last_heuristic_is_studied_again_and_reads_as_suspect()
-> Result<()> {
    let tree = Tree::new();
    let held = Tree::new();
    let database = held.path().join("library.db");
    let path = tree.write(
        "walled.wav",
        &song(16_000.0, 9, &[(TITLE, "Walled"), (ARTIST, "Ada")]),
    );
    let library = Library::open(&database)?;

    rescanned(&library, &tree)?;
    enriched(&library, Silent::new(), Fingerprinters::none())?;
    beside(&database)
        .execute(
            "UPDATE track_studies SET verdict = ?1, studied_under = ?2",
            rusqlite::params![Verdict::Fake.as_str(), i64::from(JUDGED_UNDER - 1)],
        )
        .expect("the study reads as the last heuristic kept it");

    assert_eq!(matched(&library, "is:fake")?, vec!["Walled"]);

    let summary = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(summary.stats.studied, 1);
    assert_eq!(summary.stats.fakes, 0);
    assert_eq!(
        library
            .study_of(&MediaLocation::local(&path), None)?
            .map(|(_, studied)| studied.verdict),
        Some(Verdict::Suspect)
    );
    assert_eq!(matched(&library, "is:suspect")?, vec!["Walled"]);
    assert!(matched(&library, "is:fake")?.is_empty());
    Ok(())
}

#[test]
fn a_track_that_will_not_decode_is_not_decoded_again_until_it_changes_or_is_asked_again()
-> Result<()> {
    let tree = Tree::new();
    let sound = song(21_700.0, 6, &[(TITLE, "Broken"), (ARTIST, "Ada")]);

    let path = tree.write("broken.wav", &sound);
    let library = scanned(&tree)?;
    let stamped = fs::metadata(&path)
        .and_then(|held| held.modified())
        .expect("the file's mtime");

    let laid_down = |bytes: &[u8]| {
        fs::write(&path, bytes).expect("a writable temporary file");
        fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(stamped))
            .expect("the mtime is put back");
    };
    let location = MediaLocation::local(&path);

    laid_down(&vec![0; sound.len()]);

    let failed = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(failed.stats.studied, 0);
    assert!(library.study_of(&location, None)?.is_none());

    laid_down(&sound);

    let again = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(
        again.stats.studied, 0,
        "a track that would not decode was decoded again"
    );

    let refreshed = library
        .enrich(
            Arc::new(Silent::new()),
            Arc::new(Fingerprinters::none()),
            EnrichOptions {
                refresh: true,
                pace: Pace::Hurried,
                ..EnrichOptions::default()
            },
        )?
        .join()?;

    assert_eq!(
        refreshed.stats.studied, 1,
        "asking again did not study it again"
    );
    assert!(library.study_of(&location, None)?.is_some());
    Ok(())
}

#[cfg(unix)]
struct OutOfReach(PathBuf);

#[cfg(unix)]
impl OutOfReach {
    fn of(path: &Path) -> Option<Self> {
        use std::os::unix::fs::PermissionsExt as _;

        fs::set_permissions(path, fs::Permissions::from_mode(0o000))
            .expect("the file's mode changes");

        let held = Self(path.to_path_buf());
        fs::File::open(path).is_err().then_some(held)
    }
}

#[cfg(unix)]
impl Drop for OutOfReach {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt as _;

        fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644))
            .expect("the file's mode changes");
    }
}

#[cfg(windows)]
struct OutOfReach {
    _exclusive: fs::File,
}

#[cfg(windows)]
impl OutOfReach {
    fn of(path: &Path) -> Option<Self> {
        use std::os::windows::fs::OpenOptionsExt as _;

        let exclusive = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .expect("the file opens for nobody else");
        Some(Self {
            _exclusive: exclusive,
        })
    }
}

#[test]
fn a_track_whose_file_was_out_of_reach_is_studied_once_it_is_back() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write(
        "away.wav",
        &song(21_700.0, 6, &[(TITLE, "Away"), (ARTIST, "Ada")]),
    );
    let library = scanned(&tree)?;

    let Some(out_of_reach) = OutOfReach::of(&path) else {
        return Ok(());
    };
    let away = enriched(&library, Silent::new(), Fingerprinters::none());

    drop(out_of_reach);

    let away = away?;

    assert_eq!(away.stats.studied, 0);

    let back = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(
        back.stats.studied, 1,
        "a file out of reach for one pass was taken as one that will not decode"
    );
    Ok(())
}

#[test]
fn a_vaulted_row_whose_file_has_gone_is_studied_out_of_its_object() -> Result<()> {
    let tree = Tree::new();
    let held = Tree::new();
    let path = tree.write(
        "floating.wav",
        &song_in(
            Sampled::Float,
            16_000.0,
            8,
            &[(TITLE, "Floating"), (ARTIST, "Ada")],
        ),
    );
    let vault = Arc::new(Vault::make(held.path()).expect("a writable vault"));
    let library = Library::open_in_memory_with_vault(vault)?;

    rescanned(&library, &tree)?;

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

    let packed = fs::read_dir(held.path().join("audio"))
        .expect("an audio folder")
        .flat_map(|fan| fs::read_dir(fan.expect("a fan-out").path()).expect("a fan-out folder"))
        .filter_map(|object| object.ok())
        .any(|object| object.file_name().to_string_lossy().ends_with(".wav.zst"));

    assert!(packed, "a float source is kept as a packed WAVE");

    fs::remove_file(&path).expect("the original goes");

    let summary = enriched(&library, Silent::new(), Fingerprinters::none())?;

    assert_eq!(summary.stats.studied, 1);
    assert_eq!(
        library
            .study_of(&MediaLocation::local(&path), None)?
            .map(|(_, held)| held.verdict),
        Some(Verdict::Fake)
    );
    Ok(())
}

#[test]
fn a_lookup_with_studies_off_decodes_nothing() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write(
        "unstudied.wav",
        &song(21_700.0, 9, &[(TITLE, "Unstudied"), (ARTIST, "Ada")]),
    );
    let library = scanned(&tree)?;

    let summary = library
        .enrich(
            Arc::new(Silent::new()),
            Arc::new(Fingerprinters::none()),
            EnrichOptions {
                studies: false,
                ..EnrichOptions::default()
            },
        )?
        .join()?;

    assert_eq!(summary.stats.studied, 0);
    assert!(
        library
            .study_of(&MediaLocation::local(&path), None)?
            .is_none()
    );
    Ok(())
}

fn assert_admitted_as_queried(library: &Library) -> Result<()> {
    let every = library.studies(StudyFilter::default())?;

    for bits in 0..8 {
        let filter = StudyFilter {
            fakes: bits & 1 != 0,
            suspects: bits & 2 != 0,
            misnamed: bits & 4 != 0,
        };
        let queried: Vec<_> = library
            .studies(filter)?
            .into_iter()
            .map(|track| track.id)
            .collect();
        let admitted: Vec<_> = every
            .iter()
            .filter(|track| filter.admits(&track.studied))
            .map(|track| track.id)
            .collect();

        assert_eq!(admitted, queried, "{filter:?}");
    }
    Ok(())
}
