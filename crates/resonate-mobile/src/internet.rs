use std::sync::Arc;

use resonate_core::{Link, Mbid};
use resonate_library::{
    AlbumLink, AlbumNames, ArtistLink, CoverArt, LinkNames, LinkedPlaylist, LinkedProfile,
    LyricText, LyricsAsked, PlaylistLink, ProfileLink, Reference, SongLink, StreamAsked,
};
use resonate_musicbrainz::Layered;
use resonate_online::{Client, Online};

use crate::{MobilePlayer, sync::Layers};

type Looked<T> = resonate_library::Result<T>;

pub(crate) struct Internet(Arc<Online>);

impl Internet {
    pub(crate) fn over(online: Online) -> Self {
        Self(Arc::new(online))
    }

    pub(crate) fn client(&self) -> &Arc<Client> {
        self.0.client()
    }

    pub(crate) fn thumbnail(
        &self,
        release: Option<&Mbid>,
        group: Option<&Mbid>,
    ) -> Looked<Option<CoverArt>> {
        self.0.thumbnail(release, group)
    }

    pub(crate) fn cover(&self, release: &Mbid, group: Option<&Mbid>) -> Looked<Option<CoverArt>> {
        self.0.cover(release, group)
    }

    pub(crate) fn group_cover(&self, group: &Mbid) -> Looked<Option<CoverArt>> {
        self.0.group_cover(group)
    }

    pub(crate) fn portrait(&self, links: &[Link]) -> Looked<Option<CoverArt>> {
        self.0.portrait(links)
    }

    pub(crate) fn streamed_at(&self, asked: &StreamAsked) -> Looked<Option<Link>> {
        Reference::streamed_at(&*self.0, asked)
    }

    pub(crate) fn lyrics(&self, asked: &LyricsAsked) -> Looked<Option<LyricText>> {
        self.0.lyrics(asked)
    }

    pub(crate) fn song_linked(&self, link: &SongLink) -> Looked<Option<LinkNames>> {
        self.0.song_linked(link)
    }

    pub(crate) fn album_linked(&self, link: &AlbumLink) -> Looked<Option<AlbumNames>> {
        self.0.album_linked(link)
    }

    pub(crate) fn artist_linked(&self, link: &ArtistLink) -> Looked<Option<String>> {
        self.0.artist_linked(link)
    }

    pub(crate) fn playlist_linked(&self, link: &PlaylistLink) -> Looked<Option<LinkedPlaylist>> {
        self.0.playlist_linked(link)
    }

    pub(crate) fn profile_linked(&self, link: &ProfileLink) -> Looked<Option<LinkedProfile>> {
        self.0.profile_linked(link)
    }

    pub(crate) fn beneath(&self, layers: Layers) -> Layered {
        layered(layers, Arc::clone(&self.0) as Arc<dyn Reference>)
    }
}

pub(crate) fn layered(layers: Layers, network: Arc<dyn Reference>) -> Layered {
    Layered::new()
        .keeping(layers.kept)
        .mirrored(Some(layers.mirrored))
        .consulting(Some(layers.peers))
        .falling_back_on(Some(network))
}

impl MobilePlayer {
    pub(crate) fn lookups(&self) -> Layered {
        self.services.online.beneath(self.syncing.layered_lookups())
    }
}

#[cfg(test)]
mod tests {
    use resonate_library::{
        AlbumMatch, ArtistMatch, ArtistProfile, ArtistRelease, Credit, Discography, LifeSpan,
        Medium, Recording, Release, ReleaseTrack, songs_asked,
    };
    use resonate_musicbrainz::{Answer, Asked};

    use super::*;
    use crate::{Error, features::ConnectionMeter, harness::Harness};

    const RELEASE: &str = "f5093c06-23e3-404f-aeaa-40f72885ee3a";
    const GROUP: &str = "1dc4c347-a1db-32aa-b14f-bc9cc507b843";
    const ARTIST: &str = "a74b1b7f-71a5-4011-9441-d0b5e4122711";
    const RECORDING: &str = "b1a9c0e9-d987-4042-ae91-78d6a3267d69";

    fn id(text: &str) -> Mbid {
        Mbid::new(text).expect("an mbid")
    }

    fn credit() -> Vec<Credit> {
        vec![Credit {
            name: "Portishead".into(),
            joined_by: String::new(),
            mbid: Some(id(ARTIST)),
        }]
    }

    fn release() -> Release {
        Release {
            id: id(RELEASE),
            group: Some(id(GROUP)),
            title: "Dummy".into(),
            credit: credit(),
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
                tracks: vec![ReleaseTrack {
                    position: 1,
                    number: "1".into(),
                    title: "Mysterons".into(),
                    artist: None,
                    recording: Some(id(RECORDING)),
                    track: None,
                    length: None,
                    isrcs: Vec::new(),
                    links: Vec::new(),
                }],
            }],
        }
    }

    fn a_phone_on_a_meter_that_kept(answers: &[(Asked, Answer)]) -> Harness {
        let harness = Harness::new();
        let kept = harness
            .player
            .syncing
            .layered_lookups()
            .kept
            .expect("the kept answers");

        for (asked, answer) in answers {
            kept.keep(asked, answer).expect("the answer kept");
        }

        harness.player.configure_online(true);
        harness.player.configure_enrich_on_metered(false);
        harness.player.report_connection(ConnectionMeter::Metered);
        harness
    }

    #[test]
    fn every_page_of_the_online_catalogue_is_answered_here_before_the_network() {
        let recording = Recording {
            id: id(RECORDING),
            title: "Mysterons".into(),
            credit: credit(),
            length: None,
            isrcs: Vec::new(),
            releases: Vec::new(),
        };
        let harness = a_phone_on_a_meter_that_kept(&[
            (
                Asked::FindSongs(songs_asked("mysterons").expect("words")),
                Answer::RecordingMatches(vec![recording.clone().into()]),
            ),
            (
                Asked::Recording(id(RECORDING)),
                Answer::Recording(Some(recording)),
            ),
            (
                Asked::FindAlbums("dummy".into()),
                Answer::Albums(vec![AlbumMatch {
                    group: id(GROUP),
                    title: "Dummy".into(),
                    credit: credit(),
                    kind: None,
                    secondary: Vec::new(),
                    first_released: None,
                    score: 100,
                }]),
            ),
            (
                Asked::FindArtist("portishead".into()),
                Answer::Artists(vec![ArtistMatch {
                    mbid: id(ARTIST),
                    name: "Portishead".into(),
                    kind: None,
                    disambiguation: None,
                    aliases: Vec::new(),
                    score: 100,
                }]),
            ),
            (
                Asked::GroupsOf {
                    artist: id(ARTIST),
                    from: 0,
                },
                Answer::Discography(Discography {
                    releases: vec![ArtistRelease {
                        mbid: id(GROUP),
                        title: "Dummy".into(),
                        kind: None,
                        secondary: Vec::new(),
                        first_released: None,
                    }],
                    read_to: 1,
                    unread: 0,
                }),
            ),
            (
                Asked::ReleasesOfGroup(id(GROUP)),
                Answer::Pressings(vec![release()]),
            ),
            (
                Asked::Release(id(RELEASE)),
                Answer::Release(Some(release())),
            ),
            (
                Asked::Artist(id(ARTIST)),
                Answer::Artist(Some(ArtistProfile {
                    mbid: id(ARTIST),
                    name: "Portishead".into(),
                    sort_name: None,
                    kind: None,
                    gender: None,
                    country: None,
                    area: None,
                    began_in: None,
                    span: LifeSpan::default(),
                    disambiguation: None,
                    aliases: Vec::new(),
                    genres: Vec::new(),
                    links: Vec::new(),
                })),
            ),
        ]);
        let player = &harness.player;

        let songs = player.search_online("mysterons".into()).expect("songs");
        let linked = player
            .search_online(format!("https://musicbrainz.org/recording/{RECORDING}"))
            .expect("the song linked");
        let albums = player.search_albums_online("dummy".into()).expect("albums");
        let artists = player
            .search_artists_online("portishead".into())
            .expect("artists");
        let discography = player.artist_albums(ARTIST.into(), 0).expect("a page");
        let releases = player.online_releases(GROUP.into()).expect("releases");
        let tracks = player.release_songs(RELEASE.into()).expect("tracks");
        let artist = player.online_artist(ARTIST.into()).expect("an artist");

        assert_eq!(songs.len(), 1);
        assert_eq!(linked.len(), 1);
        assert_eq!(albums.len(), 1);
        assert_eq!(artists.len(), 1);
        assert_eq!(discography.albums.len(), 1);
        assert_eq!(releases.len(), 1);
        assert_eq!(tracks.len(), 1);
        assert_eq!(
            artist.map(|artist| artist.name).as_deref(),
            Some("Portishead")
        );
    }

    #[test]
    fn what_nothing_nearer_holds_is_still_asked_of_the_network() {
        let harness = a_phone_on_a_meter_that_kept(&[]);

        assert!(matches!(
            harness.player.search_albums_online("dummy".into()),
            Err(Error::Reference { source, .. })
                if matches!(*source, resonate_library::Error::Metered { .. })
        ));
    }

    #[test]
    fn a_device_that_did_not_answer_is_passed_over_by_the_next_lookup_too() {
        let harness = Harness::new();
        let first = harness.player.syncing.layered_lookups().peers;
        let next = harness.player.syncing.layered_lookups().peers;

        assert!(Arc::ptr_eq(&first, &next));
    }
}
