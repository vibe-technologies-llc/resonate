use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use parking_lot::Mutex;
use resonate_codec::{Sources, probe, probe_cover_art};
use resonate_core::{MediaLocation, Recording, SourceId};
use resonate_library::{LookupOp, LyricsAhead, LyricsAsked, Reference};
use resonate_lyrics::read_lyrics;

use super::{PartyStreaming, Streamed, row_streamed_at};
use crate::{
    Error, MobilePlayer, Result,
    enrichment::FETCHED_LYRICS,
    lyrics::{
        Held, LYRICS_AT_MOST, LyricFrame, LyricNudge, LyricSheet, frame_of, parse_lyrics, sheet_of,
    },
};

const STREAMED_LYRICS_KEY: u64 = 1 << 63;

const INDEX_BITS: u32 = 32;

const INDEX_MASK: u64 = (1 << INDEX_BITS) - 1;

const EPOCH_MASK: u64 = (1 << 31) - 1;

const EMBEDDED_LYRICS: &str = "embedded";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StreamedKey {
    epoch: u64,
    index: u64,
}

impl StreamedKey {
    fn of(epoch: u64, index: u64) -> Self {
        Self {
            epoch: epoch & EPOCH_MASK,
            index: index & INDEX_MASK,
        }
    }

    fn revision(self) -> u64 {
        (self.epoch << INDEX_BITS) | self.index
    }

    fn packed(self) -> u64 {
        STREAMED_LYRICS_KEY | self.revision()
    }
}

pub(crate) fn streamed_key_of(key: u64) -> Option<StreamedKey> {
    let revision = key & !STREAMED_LYRICS_KEY;

    (key & STREAMED_LYRICS_KEY != 0).then_some(StreamedKey {
        epoch: revision >> INDEX_BITS,
        index: revision & INDEX_MASK,
    })
}

struct Probed {
    cover: Option<Vec<u8>>,
    carried: Option<String>,
}

impl Probed {
    fn read(sources: &Sources, location: &MediaLocation) -> Result<Self> {
        let info = probe(sources, location)?;
        let cover = probe_cover_art(sources, location)?.map(|art| art.bytes);

        Ok(Self {
            cover,
            carried: info.tags.lyrics,
        })
    }
}

#[derive(Default)]
struct Sheets {
    carried_read: bool,
    services_asked: bool,
    held: Option<Held>,
}

#[derive(Default)]
pub(super) struct Looked {
    probed: Mutex<Option<Arc<Probed>>>,
    sheets: Mutex<Sheets>,
    reading: Mutex<()>,
}

impl Looked {
    fn probed(&self, sources: &Sources, location: &MediaLocation) -> Result<Arc<Probed>> {
        let mut probed = self.probed.lock();

        if let Some(read) = probed.as_ref() {
            return Ok(Arc::clone(read));
        }

        let read = Arc::new(Probed::read(sources, location)?);

        *probed = Some(Arc::clone(&read));
        Ok(read)
    }

    fn keep_better(&self, lyrics: resonate_lyrics::Lyrics) {
        let mut sheets = self.sheets.lock();

        if sheets
            .held
            .as_ref()
            .is_some_and(|held| held.lyrics.detail() > lyrics.detail())
        {
            return;
        }

        let ahead = sheets
            .held
            .as_ref()
            .map_or(LyricsAhead::ZERO, |held| held.ahead);

        sheets.held = Some(Held {
            lyrics: Arc::new(lyrics),
            ahead,
        });
    }

    fn held(&self) -> Option<Held> {
        self.sheets.lock().held.clone()
    }

    fn carried_read(&self) -> bool {
        self.sheets.lock().carried_read
    }

    fn services_asked(&self) -> bool {
        self.sheets.lock().services_asked
    }
}

impl Streamed {
    fn index_of(&self, row: u64) -> u64 {
        let mut indices = self.indices.lock();

        let next = u64::try_from(indices.len()).unwrap_or(u64::MAX);

        *indices.entry(row).or_insert(next)
    }

    fn row_at(&self, index: u64) -> Option<u64> {
        self.indices
            .lock()
            .iter()
            .find_map(|(row, at)| (*at == index).then_some(*row))
    }

    fn looked(&self, row: u64) -> Option<(Arc<Looked>, Option<Recording>)> {
        let held = self.songs.lock();

        if !held.contains_key(&row) {
            return None;
        }

        let mut looked = self.looked.lock();

        looked.retain(|at, _| held.contains_key(at));

        let here = Arc::clone(looked.entry(row).or_default());

        drop(looked);
        drop(held);
        Some((here, self.named(row)))
    }
}

impl PartyStreaming {
    pub(super) fn revision_of(&self, row: u64) -> u64 {
        let epoch = self.parties.load(Ordering::Acquire);

        self.streaming_now().map_or(0, |here| {
            StreamedKey::of(epoch, here.index_of(row)).revision()
        })
    }

    #[cfg(test)]
    fn lyrics_key_of(&self, row: u64) -> u64 {
        STREAMED_LYRICS_KEY | self.revision_of(row)
    }

    fn row_of(&self, key: StreamedKey) -> Option<u64> {
        let now = StreamedKey::of(self.parties.load(Ordering::Acquire), key.index);

        if now.epoch != key.epoch {
            return None;
        }
        self.streaming_now()?.row_at(key.index)
    }

    fn looked_in(&self, key: StreamedKey) -> Option<(u64, Arc<Looked>, Option<Recording>)> {
        let row = self.row_of(key)?;
        let (looked, recording) = self.looked_at(row)?;

        Some((row, looked, recording))
    }

    fn looked_at(&self, row: u64) -> Option<(Arc<Looked>, Option<Recording>)> {
        self.streaming_now()?.looked(row)
    }

    fn cover_of(&self, sources: &Sources, location: &MediaLocation) -> Result<Option<Vec<u8>>> {
        let Some((looked, _)) = row_streamed_at(location).and_then(|row| self.looked_at(row))
        else {
            return Ok(None);
        };

        Ok(looked.probed(sources, location)?.cover.clone())
    }

    fn location_of_row(&self, row: u64) -> Option<MediaLocation> {
        let streamed = self.streaming_now()?.held(row)?;

        Some(super::location_of(&streamed))
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn streamed_cover(&self, uri: String) -> Result<Option<Vec<u8>>> {
        let location = MediaLocation::from_uri(&uri).ok_or(Error::InvalidUri)?;

        self.together.streaming().cover_of(&self.sources, &location)
    }
}

impl MobilePlayer {
    pub(crate) fn streamed_lyrics(&self, key: StreamedKey, refresh: bool) -> Result<LyricSheet> {
        let packed = key.packed();
        let streaming = self.together.streaming();
        let Some((row, looked, recording)) = streaming.looked_in(key) else {
            return Ok(sheet_of(packed, None));
        };
        let _reading = looked.reading.lock();

        self.read_carried(streaming, &looked, row);

        if refresh || !looked.services_asked() {
            match self.ask_the_services(&looked, recording.as_ref()) {
                Err(error) if looked.held().is_none() => return Err(error),
                Err(error) => tracing::debug!(%error, "carried lyrics cover a refused lookup"),
                Ok(()) => {}
            }
        }

        Ok(sheet_of(packed, looked.held().as_ref()))
    }

    pub(crate) fn streamed_lyrics_nudged(&self, key: StreamedKey, nudge: LyricNudge) -> LyricSheet {
        let packed = key.packed();
        let Some((_, looked, _)) = self.together.streaming().looked_in(key) else {
            return sheet_of(packed, None);
        };
        let mut sheets = looked.sheets.lock();

        if let Some(held) = sheets.held.as_mut() {
            held.ahead = match nudge {
                LyricNudge::Earlier => held.ahead.earlier(),
                LyricNudge::Later => held.ahead.later(),
                LyricNudge::AsWritten => LyricsAhead::ZERO,
            };
        }

        sheet_of(packed, sheets.held.as_ref())
    }

    pub(crate) fn streamed_lyric_frame(
        &self,
        key: StreamedKey,
        position_ms: u64,
    ) -> Option<LyricFrame> {
        let (_, looked, _) = self.together.streaming().looked_in(key)?;
        let held = looked.held()?;

        Some(frame_of(&held, Duration::from_millis(position_ms)))
    }

    fn read_carried(&self, streaming: &PartyStreaming, looked: &Looked, row: u64) {
        if looked.carried_read() {
            return;
        }

        let Some(location) = streaming.location_of_row(row) else {
            return;
        };
        let probed = match looked.probed(&self.sources, &location) {
            Ok(probed) => probed,

            Err(error) => {
                tracing::debug!(%error, %location, "a song streamed at a party could not be probed");
                return;
            }
        };

        looked.sheets.lock().carried_read = true;

        let carried = probed
            .carried
            .as_deref()
            .filter(|text| text.len() <= LYRICS_AT_MOST)
            .and_then(|text| {
                SourceId::new(EMBEDDED_LYRICS)
                    .ok()
                    .and_then(|source| read_lyrics(source, text).ok().flatten())
            });

        if let Some(lyrics) = carried {
            looked.keep_better(lyrics);
        }
    }

    fn ask_the_services(&self, looked: &Looked, recording: Option<&Recording>) -> Result<()> {
        let Some(recording) = recording else {
            return Ok(());
        };

        if !self.services.online.client().is_reaching() {
            return Ok(());
        }

        let answer = self
            .services
            .online
            .lyrics(&LyricsAsked {
                title: recording.title.clone(),
                artist: recording.artist.clone(),
                album: (!recording.album.is_empty()).then(|| recording.album.clone()),
                length: recording.length,
            })
            .map_err(|source| Error::reference(LookupOp::Lyrics, source))?;

        looked.sheets.lock().services_asked = true;

        if let Some(answer) = answer
            && let Some(lyrics) =
                parse_lyrics(&answer.text, answer.lyricsfile.as_deref(), FETCHED_LYRICS)?
        {
            looked.keep_better(lyrics);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::TrackId;
    use resonate_engine::QueueItem;
    use resonate_sync::party::{PartySong, PartyStreamed};

    use super::*;
    use crate::{harness::Harness, lyrics::LyricDetail};

    const RATE: u64 = 44_100;
    const CHANNELS: u64 = 2;
    const BITS: u64 = 16;
    const STREAMINFO: u8 = 0;
    const VORBIS_COMMENT: u8 = 4;
    const PICTURE: u8 = 6;
    const LAST_BLOCK: u8 = 0x80;
    const FRAMES_A_BLOCK: u64 = 4096;
    const BLOCKS: u64 = 2;
    const FIXED_BLOCKING: [u8; 2] = [0xFF, 0xF8];
    const A_4096_BLOCK_AT_44100: u8 = 0xC9;
    const TWO_CHANNELS_OF_16_BITS: u8 = 0x18;
    const VERBATIM: u8 = 0x02;
    const CRC8_POLYNOMIAL: u8 = 0x07;
    const CRC16_POLYNOMIAL: u16 = 0x8005;
    const FRONT_COVER: u32 = 3;
    const SHEET: &str = "[00:01.00]every lamp\n[00:03.00]you lit\n";

    fn crc8(bytes: &[u8]) -> u8 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ byte, |crc, _| {
                (crc << 1) ^ if crc & 0x80 == 0 { 0 } else { CRC8_POLYNOMIAL }
            })
        })
    }

    fn crc16(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ (u16::from(*byte) << 8), |crc, _| {
                (crc << 1)
                    ^ if crc & 0x8000 == 0 {
                        0
                    } else {
                        CRC16_POLYNOMIAL
                    }
            })
        })
    }

    fn a_silent_frame(nth: u64) -> Vec<u8> {
        let mut frame = FIXED_BLOCKING.to_vec();

        frame.extend_from_slice(&[
            A_4096_BLOCK_AT_44100,
            TWO_CHANNELS_OF_16_BITS,
            u8::try_from(nth).expect("a frame number under 128"),
        ]);
        frame.push(crc8(&frame));

        let subframe: Vec<u8> = [VERBATIM]
            .into_iter()
            .chain((0..FRAMES_A_BLOCK).flat_map(|_| 0_i16.to_be_bytes()))
            .collect();

        for _ in 0..CHANNELS {
            frame.extend_from_slice(&subframe);
        }

        frame.extend_from_slice(&crc16(&frame).to_be_bytes());
        frame
    }

    fn a_cover() -> Vec<u8> {
        let mut written = std::io::Cursor::new(Vec::new());

        image::RgbImage::from_pixel(2, 2, image::Rgb([200, 40, 40]))
            .write_to(&mut written, image::ImageFormat::Png)
            .expect("a png");
        written.into_inner()
    }

    fn metadata_block(kind: u8, last: bool, body: &[u8]) -> Vec<u8> {
        let length = u32::try_from(body.len())
            .expect("a small block")
            .to_be_bytes();
        let mut block = vec![if last { kind | LAST_BLOCK } else { kind }];

        block.extend_from_slice(&length[1..]);
        block.extend_from_slice(body);
        block
    }

    fn comments(tags: &[(&str, &str)]) -> Vec<u8> {
        let vendor = b"resonate";
        let mut body = u32::try_from(vendor.len())
            .expect("short")
            .to_le_bytes()
            .to_vec();

        body.extend_from_slice(vendor);
        body.extend_from_slice(&u32::try_from(tags.len()).expect("few").to_le_bytes());

        for (key, value) in tags {
            let comment = format!("{key}={value}");

            body.extend_from_slice(&u32::try_from(comment.len()).expect("short").to_le_bytes());
            body.extend_from_slice(comment.as_bytes());
        }
        body
    }

    fn picture(cover: &[u8]) -> Vec<u8> {
        let mime = b"image/png";
        let mut body = FRONT_COVER.to_be_bytes().to_vec();

        body.extend_from_slice(&u32::try_from(mime.len()).expect("short").to_be_bytes());
        body.extend_from_slice(mime);
        body.extend_from_slice(&0_u32.to_be_bytes());

        for figure in [2_u32, 2, 24, 0] {
            body.extend_from_slice(&figure.to_be_bytes());
        }

        body.extend_from_slice(&u32::try_from(cover.len()).expect("small").to_be_bytes());
        body.extend_from_slice(cover);
        body
    }

    fn a_tagged_flac(cover: &[u8], tags: &[(&str, &str)]) -> Vec<u8> {
        let block = 4096_u16.to_be_bytes();
        let mut streaminfo = Vec::new();

        streaminfo.extend_from_slice(&block);
        streaminfo.extend_from_slice(&block);
        streaminfo.extend_from_slice(&[0; 6]);
        streaminfo.extend_from_slice(
            &((RATE << 44)
                | ((CHANNELS - 1) << 41)
                | ((BITS - 1) << 36)
                | (FRAMES_A_BLOCK * BLOCKS))
                .to_be_bytes(),
        );
        streaminfo.extend_from_slice(&[0; 16]);

        let mut file = b"fLaC".to_vec();

        file.extend(metadata_block(STREAMINFO, false, &streaminfo));
        file.extend(metadata_block(VORBIS_COMMENT, false, &comments(tags)));
        file.extend(metadata_block(PICTURE, true, &picture(cover)));

        for nth in 0..BLOCKS {
            file.extend(a_silent_frame(nth));
        }
        file
    }

    fn a_song(row: u64) -> PartySong {
        PartySong {
            row,
            recording: Recording {
                mbid: None,
                title: "Lamplight".to_owned(),
                artist: "The Host's Band".to_owned(),
                album: "Lamplight".to_owned(),
                length: Some(Duration::from_secs(4)),
            },
            isrc: None,
        }
    }

    fn key_of(harness: &Harness, row: u64) -> u64 {
        harness.player.together.streaming().lyrics_key_of(row)
    }

    fn queued(harness: &Harness, row: u64, bytes: &[u8]) -> MediaLocation {
        harness
            .player
            .together
            .streaming()
            .queued(
                &a_song(row),
                PartyStreamed::held_whole(row, Some("flac".to_owned()), bytes),
            )
            .expect("queued at the party")
    }

    #[test]
    fn a_streamed_rows_lyric_key_is_apart_from_every_catalog_id_and_gives_its_party_and_index_back()
    {
        let key = StreamedKey::of(5, 9).packed();

        assert_eq!(key, (1 << 63) | (5 << 32) | 9);
        assert_eq!(streamed_key_of(key), Some(StreamedKey::of(5, 9)));
        assert_eq!(streamed_key_of(9), None);
        assert_eq!(streamed_key_of(i64::MAX as u64), None);
    }

    #[test]
    fn a_streamed_row_shows_the_cover_and_the_lyrics_its_hosts_file_carries() {
        let harness = Harness::new();
        let _here = harness.player.together.streaming().begun();
        let cover = a_cover();

        let location = queued(
            &harness,
            9,
            &a_tagged_flac(&cover, &[("TITLE", "Lamplight"), ("LYRICS", SHEET)]),
        );

        let shown = harness
            .player
            .streamed_cover(location.to_uri())
            .expect("the cover asked for");
        let sheet = harness
            .player
            .lyrics(key_of(&harness, 9), false)
            .expect("the lyrics asked for");
        let lit = harness.player.lyric_frame(key_of(&harness, 9), 1_500);
        let kept = harness
            .player
            .kept_lyric_frame(key_of(&harness, 9), 3_500)
            .expect("a sheet held");

        assert_eq!(shown, Some(cover));
        assert_eq!(sheet.track_id, key_of(&harness, 9));
        assert_eq!(sheet.origin, EMBEDDED_LYRICS);
        assert_eq!(sheet.detail, LyricDetail::Lines);
        assert_eq!(
            sheet
                .lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            ["every lamp", "you lit"]
        );
        assert_eq!(lit.read_at, Some(0));
        assert_eq!(kept.read_at, Some(1));
    }

    #[test]
    fn a_real_rows_full_width_hash_finds_its_lyrics_a_nudge_and_a_frame() {
        let harness = Harness::new();
        let _here = harness.player.together.streaming().begun();
        let place = MediaLocation::new(SourceId::local(), "a.flac");
        let row =
            resonate_core::QueueStamp::of([(&place, None::<resonate_core::FrameSpan>)]).value();

        assert!(row > u64::from(u32::MAX));

        let location = queued(
            &harness,
            row,
            &a_tagged_flac(&a_cover(), &[("LYRICS", SHEET)]),
        );
        let item = QueueItem::whole(TrackId::new(8).expect("an id"), location);
        let revision = harness
            .player
            .together
            .streaming()
            .track_of(&item)
            .art_revision;
        let key = STREAMED_LYRICS_KEY | revision;

        let sheet = harness.player.lyrics(key, false).expect("the lyrics");
        let nudged = harness
            .player
            .nudge_lyrics(key, LyricNudge::Earlier)
            .expect("a nudge");
        let frame = harness
            .player
            .kept_lyric_frame(key, 1_500)
            .expect("a sheet held");

        assert_eq!(sheet.lines.len(), 2);
        assert_eq!(nudged.timing.ahead_ms, LyricsAhead::STEP_MS);
        assert_eq!(frame.read_at, Some(0));
    }

    #[test]
    fn a_streamed_rows_lyrics_are_nudged_in_memory_and_put_back() {
        let harness = Harness::new();
        let _here = harness.player.together.streaming().begun();

        queued(
            &harness,
            4,
            &a_tagged_flac(&a_cover(), &[("LYRICS", SHEET)]),
        );

        let key = key_of(&harness, 4);

        harness.player.lyrics(key, false).expect("the lyrics");

        let earlier = harness
            .player
            .nudge_lyrics(key, LyricNudge::Earlier)
            .expect("a nudge");
        let back = harness
            .player
            .nudge_lyrics(key, LyricNudge::AsWritten)
            .expect("put back");

        assert_eq!(earlier.timing.ahead_ms, LyricsAhead::STEP_MS);
        assert!(earlier.timing.moved);
        assert_eq!(back.timing.ahead_ms, 0);
    }

    #[test]
    fn a_streamed_row_carrying_nothing_or_unreadable_shows_none_and_is_asked_again() {
        let harness = Harness::new();
        let _here = harness.player.together.streaming().begun();

        queued(
            &harness,
            1,
            &a_tagged_flac(&a_cover(), &[("TITLE", "Lamplight")]),
        );

        let unreadable = queued(&harness, 2, b"fLaC");

        let plain = harness
            .player
            .lyrics(key_of(&harness, 1), false)
            .expect("an empty sheet");
        let unread = harness
            .player
            .lyrics(key_of(&harness, 2), false)
            .expect("an empty sheet");
        let unread_cover = harness.player.streamed_cover(unreadable.to_uri());
        let stranger = harness
            .player
            .streamed_cover("party:30.flac".to_owned())
            .expect("no cover");
        let strange = harness
            .player
            .lyrics(key_of(&harness, 30), false)
            .expect("an empty sheet");

        assert!(plain.lines.is_empty());
        assert!(unread.lines.is_empty());
        assert!(unread_cover.is_err());
        assert_eq!(stranger, None);
        assert!(strange.lines.is_empty());
        assert!(
            harness
                .player
                .together
                .streaming()
                .looked_at(2)
                .is_some_and(|(looked, _)| !looked.carried_read())
        );
    }

    #[test]
    fn a_streamed_rows_picture_is_revised_with_each_party_so_a_row_number_never_shows_another_partys_cover()
     {
        let harness = Harness::new();
        let streaming = harness.player.together.streaming();
        let item = QueueItem::whole(
            TrackId::new(5).expect("an id"),
            MediaLocation::new(crate::party_streamed::streamed_source(), "3.flac"),
        );

        let first = streaming.begun();

        queued(
            &harness,
            3,
            &a_tagged_flac(&a_cover(), &[("TITLE", "Lamplight")]),
        );

        let in_first = streaming.track_of(&item).art_revision;

        drop(first);

        let _second = streaming.begun();

        queued(
            &harness,
            3,
            &a_tagged_flac(&a_cover(), &[("TITLE", "Ember")]),
        );

        let in_second = streaming.track_of(&item).art_revision;

        let stale = harness
            .player
            .lyrics(STREAMED_LYRICS_KEY | in_first, false)
            .expect("an empty sheet");

        assert_ne!(in_first, 0);
        assert!(in_second > in_first);
        assert!(stale.lines.is_empty());
    }

    #[test]
    fn what_a_row_shows_goes_with_the_party_and_with_the_row_let_go() {
        let harness = Harness::new();
        let streaming = harness.player.together.streaming();
        let here = streaming.begun();

        let location = queued(
            &harness,
            6,
            &a_tagged_flac(&a_cover(), &[("LYRICS", SHEET)]),
        );

        harness
            .player
            .lyrics(key_of(&harness, 6), false)
            .expect("the lyrics");
        drop(here);

        let after = harness
            .player
            .lyrics(key_of(&harness, 6), false)
            .expect("an empty sheet");

        assert!(after.lines.is_empty());
        assert_eq!(
            harness
                .player
                .streamed_cover(location.to_uri())
                .expect("no cover"),
            None
        );
    }
}
