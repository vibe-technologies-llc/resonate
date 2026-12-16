use std::fs::File;

use lofty::{
    aac::AacFile,
    ape::{ApeFile, ApeItem, ApeTag},
    config::{ParseOptions, WriteOptions},
    dsf::DsfFile,
    error::{FileEncodingError, FileParseError},
    file::{AudioFile, FileType},
    flac::FlacFile,
    id3::v2::{Id3v2Tag, Id3v2Version},
    iff::{aiff::AiffFile, dff::DffFile, wav::WavFile},
    io::FileLike,
    mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File},
    mpeg::MpegFile,
    ogg::{OpusFile, VorbisFile, tag::VorbisComments},
    tag::{ItemValue, Tag, TagExt as _, TagType},
    wavpack::WavPackFile,
};

const COMMENTED_PLAYS: &str = "FMPS_PLAYCOUNT";
const FRAMED_PLAYS: &str = "FMPS_PlayCount";
const ITUNES_MEAN: &str = "com.apple.iTunes";
const ATOM_PLAYS: &str = "FMPS_Playcount";
const APE_RATING: &str = "FMPS_RATING";
const APE_FAVOURITE: &str = "1.0";

pub(crate) const fn counts(kind: TagType) -> bool {
    matches!(
        kind,
        TagType::VorbisComments | TagType::Ape | TagType::Mp4Ilst | TagType::Id3v2
    )
}

pub(crate) enum Counted {
    Commented(VorbisComments),
    Ape(ApeTag),
    Atoms(Ilst),
    Framed(Id3v2Tag),
}

impl Counted {
    pub(crate) fn of(tag: Tag) -> Option<Self> {
        match tag.tag_type() {
            TagType::VorbisComments => Some(Self::Commented(tag.into())),
            TagType::Ape => Some(Self::Ape(tag.into())),
            TagType::Mp4Ilst => Some(Self::Atoms(tag.into())),
            TagType::Id3v2 => Some(Self::Framed(tag.into())),
            _ => None,
        }
    }

    pub(crate) fn tag(&self) -> Tag {
        match self {
            Self::Commented(comments) => comments.clone().into(),
            Self::Ape(tag) => tag.clone().into(),
            Self::Atoms(atoms) => atoms.clone().into(),
            Self::Framed(frames) => frames.clone().into(),
        }
    }

    pub(crate) fn read_in(file: &mut File, kind: FileType) -> Result<Option<Self>, FileParseError> {
        let options = ParseOptions::new()
            .read_properties(false)
            .read_cover_art(false);
        Ok(match kind {
            FileType::Flac => FlacFile::read_from(file, options)?
                .vorbis_comments()
                .cloned()
                .map(Self::Commented),
            FileType::Vorbis => Some(Self::Commented(
                VorbisFile::read_from(file, options)?
                    .vorbis_comments()
                    .clone(),
            )),
            FileType::Opus => Some(Self::Commented(
                OpusFile::read_from(file, options)?
                    .vorbis_comments()
                    .clone(),
            )),
            FileType::Ape => ApeFile::read_from(file, options)?
                .ape()
                .cloned()
                .map(Self::Ape),
            FileType::WavPack => WavPackFile::read_from(file, options)?
                .ape()
                .cloned()
                .map(Self::Ape),
            FileType::Mp4 => Mp4File::read_from(file, options)?
                .ilst()
                .cloned()
                .map(Self::Atoms),
            FileType::Mpeg => MpegFile::read_from(file, options)?
                .id3v2()
                .cloned()
                .map(Self::Framed),
            FileType::Aac => AacFile::read_from(file, options)?
                .id3v2()
                .cloned()
                .map(Self::Framed),
            FileType::Aiff => AiffFile::read_from(file, options)?
                .id3v2()
                .cloned()
                .map(Self::Framed),
            FileType::Wav => WavFile::read_from(file, options)?
                .id3v2()
                .cloned()
                .map(Self::Framed),
            FileType::Dsf => DsfFile::read_from(file, options)?
                .id3v2()
                .cloned()
                .map(Self::Framed),
            FileType::Dff => DffFile::read_from(file, options)?
                .id3v2()
                .cloned()
                .map(Self::Framed),
            _ => None,
        })
    }

    pub(crate) fn holds_id3v2_3(file: &mut File, kind: FileType) -> bool {
        let framed = matches!(
            kind,
            FileType::Mpeg
                | FileType::Aac
                | FileType::Aiff
                | FileType::Wav
                | FileType::Dsf
                | FileType::Dff
        );
        framed
            && matches!(
                Self::read_in(file, kind),
                Ok(Some(Self::Framed(frames))) if frames.original_version() == Id3v2Version::V3
            )
    }

    pub(crate) fn plays(&self) -> Option<u64> {
        let text = match self {
            Self::Commented(comments) => comments.get(COMMENTED_PLAYS),
            Self::Ape(tag) => tag.get(COMMENTED_PLAYS).and_then(ape_text),
            Self::Atoms(atoms) => atoms.get(&plays_atom()).and_then(atom_text),
            Self::Framed(frames) => frames.get_user_text(FRAMED_PLAYS),
        }?;
        whole_plays(text)
    }

    pub(crate) fn count(&mut self, plays: u64) {
        match self {
            Self::Commented(comments) => {
                comments.remove(COMMENTED_PLAYS).for_each(drop);

                if plays > 0 {
                    comments.insert(COMMENTED_PLAYS.to_owned(), plays.to_string());
                }
            }

            Self::Ape(tag) => {
                tag.remove(COMMENTED_PLAYS);

                if plays > 0
                    && let Ok(item) = ApeItem::new(
                        COMMENTED_PLAYS.to_owned(),
                        ItemValue::Text(plays.to_string()),
                    )
                {
                    tag.insert(item);
                }
            }

            Self::Atoms(atoms) => {
                atoms.remove(&plays_atom()).for_each(drop);

                if plays > 0 {
                    atoms.insert(Atom::new(plays_atom(), AtomData::UTF8(plays.to_string())));
                }
            }

            Self::Framed(frames) => {
                frames.remove_user_text(FRAMED_PLAYS);

                if plays > 0 {
                    frames.insert_user_text(FRAMED_PLAYS.to_owned(), plays.to_string());
                }
            }
        }
    }

    pub(crate) fn favoured_in_ape(&self) -> Option<bool> {
        match self {
            Self::Ape(tag) => Some(
                tag.get(APE_RATING)
                    .and_then(ape_text)
                    .and_then(|text| text.trim().parse::<f64>().ok())
                    .is_some_and(|rating| rating >= 1.0),
            ),
            _ => None,
        }
    }

    pub(crate) fn favour_in_ape(&mut self, favourite: bool) {
        if self.favoured_in_ape() == Some(favourite) {
            return;
        }

        if let Self::Ape(tag) = self {
            tag.remove(APE_RATING);

            if favourite
                && let Ok(item) = ApeItem::new(
                    APE_RATING.to_owned(),
                    ItemValue::Text(APE_FAVOURITE.to_owned()),
                )
            {
                tag.insert(item);
            }
        }
    }

    pub(crate) fn save<F: FileLike>(
        &self,
        file: &mut F,
        options: WriteOptions,
    ) -> Result<(), FileEncodingError> {
        match self {
            Self::Commented(comments) => comments.save_to(file, options),
            Self::Ape(tag) => tag.save_to(file, options),
            Self::Atoms(atoms) => atoms.save_to(file, options),
            Self::Framed(frames) => frames.save_to(file, options),
        }
    }
}

fn plays_atom() -> AtomIdent<'static> {
    AtomIdent::Freeform {
        mean: ITUNES_MEAN.into(),
        name: ATOM_PLAYS.into(),
    }
}

fn ape_text(item: &ApeItem) -> Option<&str> {
    match item.value() {
        ItemValue::Text(text) => Some(text),
        _ => None,
    }
}

fn atom_text<'a>(atom: &'a Atom<'_>) -> Option<&'a str> {
    atom.data().find_map(|data| match data {
        AtomData::UTF8(text) | AtomData::UTF16(text) => Some(text.as_str()),
        _ => None,
    })
}

fn whole_plays(text: &str) -> Option<u64> {
    let text = text.trim();
    text.parse::<u64>().ok().or_else(|| {
        text.parse::<f64>()
            .ok()
            .filter(|plays| plays.is_finite() && *plays >= 0.0)
            .map(|plays| plays as u64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRACTIONAL: &str = "0.6";

    fn rated_ape(rating: &str) -> Counted {
        let mut tag = ApeTag::new();

        tag.insert(
            ApeItem::new(APE_RATING.to_owned(), ItemValue::Text(rating.to_owned()))
                .expect("a rating item"),
        );
        Counted::Ape(tag)
    }

    fn rating_of(counted: &Counted) -> Option<&str> {
        match counted {
            Counted::Ape(tag) => tag.get(APE_RATING).and_then(ape_text),
            _ => None,
        }
    }

    #[test]
    fn a_count_alone_keeps_a_fractional_ape_rating_another_player_gave() {
        let mut counted = rated_ape(FRACTIONAL);

        counted.count(4);
        counted.favour_in_ape(false);

        assert_eq!(rating_of(&counted), Some(FRACTIONAL));
        assert_eq!(counted.plays(), Some(4));
        assert_eq!(counted.favoured_in_ape(), Some(false));
    }

    #[test]
    fn a_fractional_ape_rating_is_still_favoured_and_unfavoured() {
        let mut counted = rated_ape(FRACTIONAL);

        counted.favour_in_ape(true);

        assert_eq!(rating_of(&counted), Some(APE_FAVOURITE));
        assert_eq!(counted.favoured_in_ape(), Some(true));

        counted.favour_in_ape(false);

        assert_eq!(rating_of(&counted), None);
        assert_eq!(counted.favoured_in_ape(), Some(false));
    }

    #[test]
    fn a_favourite_spelt_another_way_is_left_as_it_was_spelt() {
        let mut counted = rated_ape("1");

        counted.favour_in_ape(true);

        assert_eq!(rating_of(&counted), Some("1"));
    }

    #[test]
    fn a_count_is_read_as_a_whole_number_however_a_player_spelt_it() {
        assert_eq!(whole_plays("7"), Some(7));
        assert_eq!(whole_plays(" 7.0 "), Some(7));
        assert_eq!(whole_plays("12.9"), Some(12));
        assert_eq!(whole_plays("-1"), None);
        assert_eq!(whole_plays("NaN"), None);
        assert_eq!(whole_plays("many"), None);
    }
}
