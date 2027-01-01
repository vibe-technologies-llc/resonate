use crate::{
    Result,
    fmp4::{self, FourCc},
    model::{SongResource, StationResource},
};

const TEXT: u32 = 1;
const NUMBERS: u32 = 0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tagged<'a> {
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    genre: &'a str,
    released: &'a str,
    isrc: &'a str,
    track: u16,
    disc: u16,
}

impl<'a> Tagged<'a> {
    pub(crate) fn of_a_song(song: &'a SongResource) -> Self {
        let attributes = &song.attributes;
        let number = |number: Option<u32>| {
            number
                .and_then(|number| u16::try_from(number).ok())
                .unwrap_or(0)
        };
        Self {
            title: &attributes.name,
            artist: &attributes.artist_name,
            album: &attributes.album_name,
            genre: attributes.genre_names.first().map_or("", String::as_str),
            released: attributes.release_date.as_deref().unwrap_or(""),
            isrc: attributes.isrc.as_deref().unwrap_or(""),
            track: number(attributes.track_number),
            disc: number(attributes.disc_number),
        }
    }

    pub(crate) fn of_a_station(station: &'a StationResource) -> Self {
        Self {
            title: &station.attributes.name,
            artist: "Apple Music",
            ..Self::default()
        }
    }
}

fn boxed(name: FourCc, body: &[u8]) -> Vec<u8> {
    let size = (8 + body.len()) as u32;
    [size.to_be_bytes().as_slice(), &name, body].concat()
}

fn item(name: FourCc, kind: u32, value: &[u8]) -> Vec<u8> {
    let data = [kind.to_be_bytes().as_slice(), &[0; 4], value].concat();
    boxed(name, &boxed(*b"data", &data))
}

fn text_item(name: FourCc, text: &str) -> Vec<u8> {
    if text.is_empty() {
        return Vec::new();
    }
    item(name, TEXT, text.as_bytes())
}

fn number_item(name: FourCc, number: u16, padded_to: usize) -> Vec<u8> {
    if number == 0 {
        return Vec::new();
    }

    let mut value = vec![0; padded_to];

    value[2..4].copy_from_slice(&number.to_be_bytes());
    item(name, NUMBERS, &value)
}

fn isrc_item(isrc: &str) -> Vec<u8> {
    if isrc.is_empty() {
        return Vec::new();
    }

    let named = |name: FourCc, text: &str| boxed(name, &[&[0; 4], text.as_bytes()].concat());
    let data = [TEXT.to_be_bytes().as_slice(), &[0; 4], isrc.as_bytes()].concat();
    boxed(
        *b"----",
        &[
            named(*b"mean", "com.apple.iTunes"),
            named(*b"name", "ISRC"),
            boxed(*b"data", &data),
        ]
        .concat(),
    )
}

fn user_data(tagged: &Tagged<'_>) -> Vec<u8> {
    let items = [
        text_item(*b"\xa9nam", tagged.title),
        text_item(*b"\xa9ART", tagged.artist),
        text_item(*b"\xa9alb", tagged.album),
        text_item(*b"\xa9gen", tagged.genre),
        text_item(*b"\xa9day", tagged.released),
        number_item(*b"trkn", tagged.track, 8),
        number_item(*b"disk", tagged.disc, 6),
        isrc_item(tagged.isrc),
    ]
    .concat();
    let handler = [&[0; 8], b"mdirappl".as_slice(), &[0; 9]].concat();

    let meta = [
        [0; 4].as_slice(),
        &boxed(*b"hdlr", &handler),
        &boxed(*b"ilst", &items),
    ]
    .concat();
    boxed(*b"udta", &boxed(*b"meta", &meta))
}

pub(crate) fn with_tags(init: &[u8], tagged: &Tagged<'_>) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(init.len() + 512);

    for whole in fmp4::boxes(init, 0, init.len())? {
        if whole.fourcc != *b"moov" {
            out.extend_from_slice(&init[whole.start..whole.end()]);
            continue;
        }

        let mut body = Vec::with_capacity(whole.body_len + 512);

        for child in fmp4::boxes(init, whole.start + whole.header_len, whole.end())? {
            if child.fourcc != *b"udta" {
                body.extend_from_slice(&init[child.start..child.end()]);
            }
        }

        body.extend(user_data(tagged));
        out.extend(boxed(*b"moov", &body));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(bytes: &[u8], text: &[u8]) -> bool {
        bytes.windows(text.len()).any(|window| window == text)
    }

    #[test]
    fn a_songs_names_are_written_in_the_movie_box_and_an_older_set_is_dropped() {
        let old = boxed(*b"udta", b"old names");
        let movie = boxed(*b"moov", &[boxed(*b"mvhd", &[0; 4]), old].concat());
        let init = [boxed(*b"ftyp", b"isom"), movie].concat();
        let tagged = Tagged {
            title: "Giant Steps",
            artist: "John Coltrane",
            track: 1,
            ..Tagged::default()
        };

        let written = with_tags(&init, &tagged).expect("tagged");
        let whole = fmp4::boxes(&written, 0, written.len()).expect("boxes");

        let inner = fmp4::boxes(&written, whole[1].start + 8, whole[1].end()).expect("boxes");

        assert_eq!(whole.len(), 2);
        assert_eq!(
            inner.iter().map(|held| held.fourcc).collect::<Vec<_>>(),
            [*b"mvhd", *b"udta"]
        );
        assert!(holds(&written, b"Giant Steps"));
        assert!(holds(&written, b"John Coltrane"));
        assert!(!holds(&written, b"old names"));
    }

    #[test]
    fn a_stream_with_no_movie_box_is_left_as_it_was() {
        assert_eq!(
            with_tags(&[], &Tagged::default()).expect("nothing to tag"),
            Vec::<u8>::new()
        );
    }
}
