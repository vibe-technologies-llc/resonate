use std::{collections::BTreeMap, sync::Arc};

use resonate_core::{MediaLocation, SourceId, SuggestionAlgorithm};

use crate::{
    Album, AlbumSongs, Artist, ArtistAlbums, Found, Id, Mix, MixSongs, Named, PlaysInPlace,
    ProviderOp, Result, Song, Streamed, not_offered,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Stream,
    Download,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Roles {
    pub stream: bool,
    pub download: bool,
}

impl Roles {
    pub const NONE: Self = Self {
        stream: false,
        download: false,
    };

    pub const BOTH: Self = Self {
        stream: true,
        download: true,
    };

    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self {
            stream: self.stream && other.stream,
            download: self.download && other.download,
        }
    }

    #[must_use]
    pub const fn any(self) -> bool {
        self.stream || self.download
    }

    #[must_use]
    pub const fn has(self, role: Role) -> bool {
        match role {
            Role::Stream => self.stream,
            Role::Download => self.download,
        }
    }

    #[must_use]
    pub const fn word(role: Role) -> &'static str {
        match role {
            Role::Stream => "stream",
            Role::Download => "download",
        }
    }

    #[must_use]
    pub fn read(words: &[&str]) -> Option<Self> {
        words.iter().try_fold(Self::NONE, |roles, word| {
            match word.trim().to_ascii_lowercase().as_str() {
                "stream" => Some(Self {
                    stream: true,
                    ..roles
                }),
                "download" => Some(Self {
                    download: true,
                    ..roles
                }),
                _ => None,
            }
        })
    }

    #[must_use]
    pub fn words(self) -> Vec<&'static str> {
        [Role::Stream, Role::Download]
            .into_iter()
            .filter(|role| self.has(*role))
            .map(Self::word)
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Backends(BTreeMap<String, Roles>);

impl Backends {
    pub fn choose(&mut self, scheme: &str, roles: Roles) {
        self.0.insert(scheme.to_owned(), roles);
    }

    #[must_use]
    pub fn chosen(&self, scheme: &str) -> Roles {
        self.0.get(scheme).copied().unwrap_or(Roles::BOTH)
    }

    #[must_use]
    pub fn of(&self, scheme: &str, offered: Roles) -> Roles {
        let chosen = self.chosen(scheme);

        for role in [Role::Stream, Role::Download] {
            if chosen.has(role) && !offered.has(role) && self.0.contains_key(scheme) {
                tracing::debug!(
                    scheme,
                    role = Roles::word(role),
                    "ignoring a role this service does not offer"
                );
            }
        }
        offered.and(chosen)
    }
}

pub struct Roled {
    service: Arc<dyn PlaysInPlace>,
    roles: Roles,
}

impl Roled {
    #[must_use]
    pub fn new(service: Arc<dyn PlaysInPlace>, roles: Roles) -> Self {
        Self { service, roles }
    }
}

impl PlaysInPlace for Roled {
    fn scheme(&self) -> &SourceId {
        self.service.scheme()
    }

    fn title(&self) -> &'static str {
        self.service.title()
    }

    fn artists(&self) -> Result<Vec<Artist>> {
        self.service.artists()
    }

    fn artist(&self, id: &Id) -> Result<ArtistAlbums> {
        self.service.artist(id)
    }

    fn album(&self, id: &Id) -> Result<AlbumSongs> {
        self.service.album(id)
    }

    fn search(&self, words: &str) -> Result<Found> {
        self.service.search(words)
    }

    fn albums_within(&self, album: &Id) -> Result<Vec<Album>> {
        self.service.albums_within(album)
    }

    fn mix(&self, id: &Id) -> Result<MixSongs> {
        self.service.mix(id)
    }

    fn goes_on(&self, named: &Named) -> bool {
        self.service.goes_on(named)
    }

    fn has_a_radio(&self) -> bool {
        self.service.has_a_radio() && self.roles.stream
    }

    fn radio(&self) -> Result<crate::Radio> {
        self.service.radio()
    }

    fn starts_a_station_from(&self, named: &Named) -> bool {
        self.service.starts_a_station_from(named) && self.roles.stream
    }

    fn station_from(&self, named: &Named) -> Result<Mix> {
        self.service.station_from(named)
    }

    fn picks_as(&self) -> Option<SuggestionAlgorithm> {
        self.service.picks_as()
    }

    fn recommended(&self, artist: &str) -> Result<Vec<Song>> {
        self.service.recommended(artist)
    }

    fn streamed(&self, song: &Id) -> Result<Streamed> {
        if !self.roles.stream {
            return Err(not_offered(self.service.scheme(), ProviderOp::Stream));
        }
        self.service.streamed(song)
    }

    fn cover(&self, cover: &Id, side: u32) -> Result<Vec<u8>> {
        self.service.cover(cover, side)
    }

    fn cover_of(&self, named: &Named) -> Result<Id> {
        self.service.cover_of(named)
    }

    fn favourites(&self) -> Result<Found> {
        self.service.favourites()
    }

    fn keeps_favourites(&self) -> bool {
        self.service.keeps_favourites()
    }

    fn plays_songs(&self) -> bool {
        self.service.plays_songs() && self.roles.stream
    }

    fn delivers_songs(&self) -> bool {
        self.service.delivers_songs() && self.roles.download
    }

    fn keeps_songs(&self) -> bool {
        self.service.keeps_songs() && self.roles.download
    }

    fn keeps(&self, named: &Named) -> bool {
        self.service.keeps(named) && self.roles.download
    }

    fn lists_the_network(&self) -> bool {
        self.service.lists_the_network()
    }

    fn favour(&self, song: &Id, favoured: bool) -> Result<()> {
        self.service.favour(song, favoured)
    }

    fn first_page(&self) -> Result<Found> {
        self.service.first_page()
    }

    fn songs_of(&self, named: &Named) -> Result<Vec<Song>> {
        self.service.songs_of(named)
    }

    fn songs_until(
        &self,
        named: &Named,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<Song>> {
        self.service.songs_until(named, cancelled)
    }

    fn named_by(&self, location: &MediaLocation) -> Option<Named> {
        self.service.named_by(location)
    }

    fn location_of(&self, named: &Named) -> MediaLocation {
        self.service.location_of(named)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_are_read_from_their_words_and_an_unknown_word_is_refused() {
        assert_eq!(Roles::read(&["stream", "download"]), Some(Roles::BOTH));
        assert_eq!(
            Roles::read(&["Stream"]),
            Some(Roles {
                stream: true,
                download: false
            })
        );
        assert_eq!(Roles::read(&[]), Some(Roles::NONE));
        assert_eq!(Roles::read(&["stream", "listen"]), None);
        assert_eq!(Roles::BOTH.words(), ["stream", "download"]);
    }

    #[test]
    fn a_service_missing_from_the_backends_table_keeps_every_role_it_offers() {
        let offered = Roles {
            stream: false,
            download: true,
        };

        assert_eq!(Backends::default().of("ytmusic", offered), offered);
    }

    #[test]
    fn a_role_the_service_does_not_offer_is_ignored() {
        let offered = Roles {
            stream: true,
            download: false,
        };
        let mut backends = Backends::default();

        backends.choose("jellyfin", Roles::BOTH);

        assert_eq!(backends.of("jellyfin", offered), offered);
    }

    #[test]
    fn a_role_turned_off_is_off_whatever_the_service_offers() {
        let mut backends = Backends::default();

        backends.choose(
            "tidal",
            Roles {
                stream: true,
                download: false,
            },
        );

        assert_eq!(
            backends.of("tidal", Roles::BOTH),
            Roles {
                stream: true,
                download: false
            }
        );
    }
}
