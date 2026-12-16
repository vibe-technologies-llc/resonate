use resonate_core::MediaLocation;
use resonate_engine::{Command, TagSet};

use crate::{fitted::field, words};

pub(crate) const PREVIOUS: &str = "previous";
pub(crate) const PLAY_PAUSE: &str = "play-pause";
pub(crate) const NEXT: &str = "next";
pub(crate) fn actions() -> [&'static str; 6] {
    [
        PREVIOUS,
        words::notify::previous(),
        PLAY_PAUSE,
        words::notify::play_pause(),
        NEXT,
        words::notify::next(),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) summary: String,
    pub(crate) body: String,
    pub(crate) art: Option<String>,
}

impl Shown {
    pub(crate) const fn told(summary: String, body: String, art: Option<String>) -> Self {
        Self { summary, body, art }
    }
}

pub(crate) fn shown(tags: &TagSet, location: &MediaLocation, art: Option<String>) -> Option<Shown> {
    let summary = shown_text(tags.title.as_deref())
        .or_else(|| location.stem().and_then(|stem| shown_text(Some(&stem))))?;

    Some(Shown {
        summary,
        body: underneath(tags),
        art,
    })
}

fn shown_text(text: Option<&str>) -> Option<String> {
    text.map(field).filter(|text| !text.is_empty())
}

fn underneath(tags: &TagSet) -> String {
    match (
        shown_text(tags.artist.as_deref()),
        shown_text(tags.album.as_deref()),
    ) {
        (Some(artist), Some(album)) => format!("{artist}\n{album}"),
        (Some(alone), None) | (None, Some(alone)) => alone,
        (None, None) => String::new(),
    }
}

pub(crate) fn pressed(key: &str) -> Option<Command> {
    match key {
        PREVIOUS => Some(Command::Previous),
        PLAY_PAUSE => Some(Command::TogglePlayPause),
        NEXT => Some(Command::Next),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tagged(title: Option<&str>, artist: Option<&str>, album: Option<&str>) -> TagSet {
        TagSet {
            title: title.map(str::to_owned),
            artist: artist.map(str::to_owned),
            album: album.map(str::to_owned),
            ..TagSet::default()
        }
    }

    fn slow_water() -> MediaLocation {
        MediaLocation::local("/music/Example Band/Slow Water.flac")
    }

    #[test]
    fn a_track_is_told_as_its_title_over_the_artist_and_the_album() {
        let tags = tagged(Some("Slow Water"), Some("Example Band"), Some("Low Tide"));
        let shown = shown(
            &tags,
            &slow_water(),
            Some("file:///tmp/cover.png".to_owned()),
        )
        .expect("a titled track is worth telling");

        assert_eq!(shown.summary, "Slow Water");
        assert_eq!(shown.body, "Example Band\nLow Tide");
        assert_eq!(shown.art.as_deref(), Some("file:///tmp/cover.png"));
    }

    #[test]
    fn a_track_carrying_no_title_is_told_as_the_file_it_came_out_of() {
        let shown = shown(&TagSet::default(), &slow_water(), None).expect("a file names itself");

        assert_eq!(shown.summary, "Slow Water");
        assert_eq!(shown.body, "");
    }

    #[test]
    fn text_made_only_of_controls_is_told_as_if_it_were_absent() {
        let hollow = shown(
            &tagged(Some("\0"), Some("\u{1}\0"), Some("Low Tide")),
            &slow_water(),
            None,
        )
        .expect("a file names itself");
        let nameless = shown(
            &tagged(Some("\0"), Some("\0"), Some("\0")),
            &slow_water(),
            None,
        )
        .expect("a file names itself");

        assert_eq!(hollow.summary, "Slow Water");
        assert_eq!(hollow.body, "Low Tide");
        assert_eq!(nameless.summary, "Slow Water");
        assert_eq!(nameless.body, "");
    }

    #[test]
    fn one_line_is_told_where_one_of_the_artist_and_the_album_is_all_there_is() {
        let artist = shown(
            &tagged(Some("Slow Water"), Some("Example Band"), None),
            &slow_water(),
            None,
        )
        .expect("a titled track");
        let album = shown(
            &tagged(Some("Slow Water"), None, Some("Low Tide")),
            &slow_water(),
            None,
        )
        .expect("a titled track");

        assert_eq!(artist.body, "Example Band");
        assert_eq!(album.body, "Low Tide");
    }

    #[test]
    fn each_button_a_notification_offers_is_a_transport_command() {
        let keys: Vec<&str> = actions().into_iter().step_by(2).collect();

        assert_eq!(keys, vec![PREVIOUS, PLAY_PAUSE, NEXT]);
        assert_eq!(pressed(PREVIOUS), Some(Command::Previous));
        assert_eq!(pressed(PLAY_PAUSE), Some(Command::TogglePlayPause));
        assert_eq!(pressed(NEXT), Some(Command::Next));
        assert_eq!(pressed("default"), None);
    }

    #[test]
    fn a_label_is_carried_beside_every_key_the_desktop_may_press() {
        assert_eq!(actions().len() % 2, 0);

        for label in actions().into_iter().skip(1).step_by(2) {
            assert!(!label.is_empty());
        }
    }
}
