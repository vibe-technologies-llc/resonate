use std::{
    io::{self, ErrorKind, Read, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use ahash::AHashMap;
use resonate_codec::{FormatHint, Media, MediaProvider, MediaStream};
use resonate_core::{MediaLocation, SourceId};
use resonate_words::Language;

use crate::{Body, FILE_EXTENSION, Placed, Result, Scene, Sound, id3::Tag};

const CHANNELS: u16 = 2;
const PCM: u16 = 1;
const FORMAT_CHUNK_BYTES: u32 = 16;
const CHUNK_HEADER_BYTES: u64 = 8;
const PERIOD_FRAMES: usize = 200;
const LEVEL: f64 = 0.03;

#[derive(Clone)]
struct Kept {
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    number: u32,
    of: usize,
    year: u16,
    genre: String,
    lyrics: Option<String>,
    cover: Arc<[u8]>,
    sound: Sound,
    frames: u64,
    body: Body,
}

pub struct Files {
    source: SourceId,
    songs: AHashMap<MediaLocation, Kept>,
    sung_in: [u8; 3],
    vanished: AtomicBool,
}

const fn language_code(language: Language) -> [u8; 3] {
    match language {
        Language::English => *b"eng",
        Language::French => *b"fra",
        Language::Hebrew => *b"heb",
    }
}

fn rendered_covers(albums: &[crate::Album]) -> Result<Vec<Arc<[u8]>>> {
    const PARALLEL_FROM: usize = 8;

    if albums.len() < PARALLEL_FROM {
        return albums
            .iter()
            .map(|album| album.cover.png().map(Arc::<[u8]>::from))
            .collect();
    }

    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(albums.len());
    let chunk = albums.len().div_ceil(workers);

    thread::scope(|scope| {
        let handles: Vec<_> = albums
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|album| album.cover.png().map(Arc::<[u8]>::from))
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect();
        let mut covers = Vec::with_capacity(albums.len());

        for handle in handles {
            covers.extend(handle.join().expect("a cover worker")?);
        }
        Ok(covers)
    })
}

impl Scene {
    pub fn files(
        &self,
        source: SourceId,
        locate: impl Fn(&Placed<'_>) -> MediaLocation,
    ) -> Result<Files> {
        let covers = rendered_covers(&self.albums)?;
        let songs = self
            .songs()
            .map(|placed| {
                let Placed { id, album, song } = placed;

                let kept = Kept {
                    title: song.title.clone(),
                    artist: song.artist.clone(),
                    album: album.title.clone(),
                    album_artist: album.artist.clone(),
                    number: song.number,
                    of: album.songs.len(),
                    year: album.year,
                    genre: album.genre.clone(),
                    lyrics: song.lyrics.clone(),
                    cover: Arc::clone(&covers[id.album]),
                    sound: album.sound,
                    frames: song.length.as_secs() * u64::from(album.sound.rate.hz()),
                    body: song.body,
                };

                (locate(&placed), kept)
            })
            .collect();

        Ok(Files {
            source,
            songs,
            sung_in: language_code(self.language),
            vanished: AtomicBool::new(false),
        })
    }
}

impl Files {
    pub fn vanish(&self) {
        self.vanished.store(true, Ordering::Release);
    }

    pub fn holds(&self, location: &MediaLocation) -> bool {
        self.songs.contains_key(location)
    }

    fn header(&self, kept: &Kept) -> Vec<u8> {
        let bytes_per_sample = kept.sound.bytes_per_sample();
        let block_align = CHANNELS * bytes_per_sample;
        let rate = kept.sound.rate.hz();
        let mut tag = Tag::default();

        tag.text(b"TIT2", &kept.title);
        tag.text(b"TPE1", &kept.artist);
        tag.text(b"TALB", &kept.album);
        tag.text(b"TPE2", &kept.album_artist);
        tag.text(b"TRCK", &format!("{}/{}", kept.number, kept.of));
        tag.text(b"TDRC", &kept.year.to_string());
        tag.text(b"TCON", &kept.genre);

        if let Some(lyrics) = &kept.lyrics {
            tag.lyrics(&self.sung_in, lyrics);
        }

        tag.picture(&kept.cover);

        let mut id3 = tag.written();

        if id3.len() % 2 == 1 {
            id3.push(0);
        }

        let data = kept.frames * u64::from(block_align);
        let riff = 4
            + CHUNK_HEADER_BYTES
            + u64::from(FORMAT_CHUNK_BYTES)
            + CHUNK_HEADER_BYTES
            + id3.len() as u64
            + CHUNK_HEADER_BYTES
            + data;
        let mut header = Vec::with_capacity(id3.len() + 64);

        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&(riff as u32).to_le_bytes());
        header.extend_from_slice(b"WAVE");
        header.extend_from_slice(b"fmt ");
        header.extend_from_slice(&FORMAT_CHUNK_BYTES.to_le_bytes());
        header.extend_from_slice(&PCM.to_le_bytes());
        header.extend_from_slice(&CHANNELS.to_le_bytes());
        header.extend_from_slice(&rate.to_le_bytes());
        header.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
        header.extend_from_slice(&block_align.to_le_bytes());
        header.extend_from_slice(&(bytes_per_sample * 8).to_le_bytes());
        header.extend_from_slice(b"id3 ");
        header.extend_from_slice(&(id3.len() as u32).to_le_bytes());
        header.extend_from_slice(&id3);
        header.extend_from_slice(b"data");
        header.extend_from_slice(&(data as u32).to_le_bytes());
        header
    }
}

fn period(sound: Sound) -> Arc<[u8]> {
    let bytes_per_sample = usize::from(sound.bytes_per_sample());
    let full_scale = f64::from((1_u32 << (bytes_per_sample * 8 - 1)) - 1);
    let mut block = Vec::with_capacity(PERIOD_FRAMES * usize::from(CHANNELS) * bytes_per_sample);

    for frame in 0..PERIOD_FRAMES {
        let along = frame as f64 / PERIOD_FRAMES as f64;
        let triangle = 1.0 - 4.0 * (along - 0.5).abs();
        let level = (triangle * LEVEL * full_scale).round() as i32;
        let bytes = level.to_le_bytes();

        for _ in 0..CHANNELS {
            block.extend_from_slice(&bytes[..bytes_per_sample]);
        }
    }
    Arc::from(block)
}

struct Synthesised {
    header: Vec<u8>,
    period: Arc<[u8]>,
    len: u64,
    at: u64,
}

impl Read for Synthesised {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let header = self.header.len() as u64;
        let left = self.len.saturating_sub(self.at);
        let wanted = into.len().min(usize::try_from(left).unwrap_or(usize::MAX));

        if wanted == 0 {
            return Ok(0);
        }

        if self.at < header {
            let from = self.at as usize;
            let taken = wanted.min(self.header.len() - from);

            into[..taken].copy_from_slice(&self.header[from..from + taken]);
            self.at += taken as u64;
            return Ok(taken);
        }

        let mut written = 0;

        while written < wanted {
            let within = ((self.at - header) % self.period.len() as u64) as usize;
            let taken = (wanted - written).min(self.period.len() - within);

            into[written..written + taken].copy_from_slice(&self.period[within..within + taken]);
            written += taken;
            self.at += taken as u64;
        }
        Ok(written)
    }
}

impl Seek for Synthesised {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let landed = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };

        let Some(landed) = landed else {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        };

        self.at = landed;
        Ok(landed)
    }
}

impl MediaStream for Synthesised {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

impl MediaProvider for Files {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn kept_on_this_device(&self) -> bool {
        true
    }

    fn open(&self, location: &MediaLocation) -> resonate_codec::Result<Media> {
        let gone = || resonate_codec::Error::Io {
            location: location.clone(),
            source: io::Error::from(ErrorKind::NotFound),
        };
        let kept = self.songs.get(location).ok_or_else(gone)?;

        if kept.body == Body::Vanishes && self.vanished.load(Ordering::Acquire) {
            return Err(gone());
        }

        let header = self.header(kept);
        let block_align = u64::from(CHANNELS) * u64::from(kept.sound.bytes_per_sample());

        let len = header.len() as u64 + kept.frames * block_align;

        Ok(Media {
            stream: Box::new(Synthesised {
                header,
                period: period(kept.sound),
                len,
                at: 0,
            }),
            hint: Some(FormatHint::Extension(Box::from(FILE_EXTENSION))),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use resonate_codec::{Sources, probe, probe_cover_art};
    use resonate_core::{Frames, SampleRate};

    use super::*;
    use crate::SceneName;

    fn under(root: &Path, scene: &Scene) -> (Arc<Files>, Sources) {
        let files = Arc::new(
            scene
                .files(SourceId::local(), |placed| {
                    MediaLocation::local(root.join(placed.file()))
                })
                .expect("a scene's files"),
        );
        let sources = Sources::local().and(Arc::clone(&files) as Arc<dyn MediaProvider>);

        (files, sources)
    }

    #[test]
    fn a_song_is_read_by_the_codec_with_the_tags_and_cover_the_scene_gives_it() {
        let scene = SceneName::PlayingWithLyrics.scene();
        let root = Path::new("/lab");

        let (_, sources) = under(root, &scene);
        let placed = scene.playing().expect("a song playing");
        let location = MediaLocation::local(root.join(placed.file()));

        let info = probe(&sources, &location).expect("the song reads");
        let cover = probe_cover_art(&sources, &location).expect("the song reads");

        assert_eq!(info.tags.title.as_deref(), Some(placed.song.title.as_str()));
        assert_eq!(
            info.tags.artist.as_deref(),
            Some(placed.song.artist.as_str())
        );
        assert_eq!(
            info.tags.album.as_deref(),
            Some(placed.album.title.as_str())
        );
        assert_eq!(
            info.tags.album_artist.as_deref(),
            Some(placed.album.artist.as_str())
        );
        assert_eq!(info.tags.track_number, Some(placed.song.number));
        assert_eq!(info.tags.lyrics, placed.song.lyrics);
        assert_eq!(info.spec.rate, SampleRate::HZ_96000);
        assert_eq!(info.bits_per_coded_sample, Some(24));
        assert_eq!(
            info.duration,
            Some(Frames(placed.song.length.as_secs() * 96_000))
        );
        assert_eq!(
            cover.map(|art| art.bytes),
            Some(placed.album.cover.png().expect("a cover"))
        );
    }

    #[test]
    fn a_song_that_vanishes_reads_until_the_files_are_told_to_lose_it() {
        let scene = SceneName::Errors.scene();
        let root = Path::new("/lab");

        let (files, sources) = under(root, &scene);
        let gone = scene
            .songs()
            .find(|placed| placed.song.body == Body::Vanishes)
            .expect("a song that vanishes");
        let stays = scene
            .songs()
            .find(|placed| placed.song.body == Body::Sound)
            .expect("a song that stays");
        let gone = MediaLocation::local(root.join(gone.file()));
        let stays = MediaLocation::local(root.join(stays.file()));

        assert!(probe(&sources, &gone).is_ok());

        files.vanish();

        assert!(matches!(
            probe(&sources, &gone),
            Err(resonate_codec::Error::Io { source, .. }) if source.kind() == ErrorKind::NotFound
        ));
        assert!(probe(&sources, &stays).is_ok());
    }

    #[test]
    fn a_read_anywhere_in_the_samples_answers_the_period_it_falls_in() {
        let mut stream = Synthesised {
            header: vec![1, 2, 3],
            period: Arc::from(vec![10_u8, 11, 12, 13]),
            len: 13,
            at: 0,
        };
        let mut read = Vec::new();

        stream.read_to_end(&mut read).expect("a whole read");

        assert_eq!(read, [1, 2, 3, 10, 11, 12, 13, 10, 11, 12, 13, 10, 11]);

        let mut two = [0; 2];

        stream.seek(SeekFrom::Start(9)).expect("a seek");
        stream.read_exact(&mut two).expect("two bytes");

        assert_eq!(two, [12, 13]);
    }
}
