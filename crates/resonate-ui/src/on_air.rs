use std::{collections::HashMap, sync::Arc};

use gpui::{Context, GlobalContext as _};
use resonate_core::{MediaLocation, SourceId};
use resonate_lab::{Broadcast, RADIO};
use resonate_library::{AlbumQuery, Library, TrackQuery};
use resonate_providers::{ArtistNames, ProviderOp, Result, not_offered};

use crate::{
    ResonateApp, RootView, ServedAlbum, ServedArtist, ServedCover, ServedFound, ServedRadio,
    ServedSong, Serves, Serving, serving::Place,
};

const SCHEME: &str = "lantern";
const SONGS_A_STATION_GIVES: usize = 10;

struct LabRadio {
    scheme: SourceId,
    library: Arc<Library>,
}

impl LabRadio {
    fn listed(&self, broadcasts: &[Broadcast]) -> Vec<ServedAlbum> {
        broadcasts
            .iter()
            .map(|broadcast| ServedAlbum {
                location: MediaLocation::new(self.scheme.clone(), broadcast.key),
                name: broadcast.name.to_owned(),
                artist: Some(broadcast.about.to_owned()),
                year: None,
                songs: None,
                cover: Some(ServedCover(broadcast.key.to_owned())),
            })
            .collect()
    }
}

impl Serves for LabRadio {
    fn scheme(&self) -> &SourceId {
        &self.scheme
    }

    fn title(&self) -> &str {
        RADIO.service
    }

    fn names(&self, location: &MediaLocation) -> bool {
        *location.source() == self.scheme
    }

    fn artists(&self) -> Result<Vec<ServedArtist>> {
        Ok(Vec::new())
    }

    fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
        Ok(Vec::new())
    }

    fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
        let albums: HashMap<_, _> = self
            .library
            .albums(&AlbumQuery::default())
            .unwrap_or_default()
            .into_iter()
            .map(|album| (album.id, album.title))
            .collect();
        let tracks = self
            .library
            .tracks(&TrackQuery {
                limit: Some(SONGS_A_STATION_GIVES),
                ..TrackQuery::default()
            })
            .unwrap_or_default();

        Ok(tracks
            .into_iter()
            .zip(RADIO.stations.iter().cycle())
            .map(|(track, pictured)| ServedSong {
                rating: resonate_core::titles::Rating::default(),
                location: track.location,
                title: track.title,
                artists: track.artist.as_deref().and_then(ArtistNames::one),
                album: track.album_id.and_then(|id| albums.get(&id).cloned()),
                track: track.track_number,
                length: track
                    .duration
                    .map(|frames| frames.to_duration(track.spec.rate)),
                format: None,
                cover: Some(ServedCover(pictured.key.to_owned())),
                favourite: None,
            })
            .collect())
    }

    fn search(&self, _: &str) -> Result<ServedFound> {
        Ok(ServedFound::default())
    }

    fn expand(
        &self,
        named: &MediaLocation,
        _: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<MediaLocation>> {
        Ok(self
            .songs_of(named)?
            .into_iter()
            .map(|song| song.location)
            .collect())
    }

    fn goes_on(&self, _: &MediaLocation) -> bool {
        true
    }

    fn has_a_radio(&self) -> bool {
        true
    }

    fn radio(&self) -> Result<ServedRadio> {
        Ok(ServedRadio {
            live: self.listed(RADIO.live),
            stations: self.listed(RADIO.stations),
            shows: self.listed(RADIO.shows),
        })
    }

    fn cover(&self, _: &MediaLocation, known: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
        known
            .and_then(|cover| RADIO.find(&cover.0))
            .and_then(|broadcast| broadcast.cover.png().ok())
            .ok_or_else(|| not_offered(&self.scheme, ProviderOp::Cover))
    }
}

pub(crate) fn tune_in(root: &mut RootView, library: Arc<Library>, cx: &mut Context<RootView>) {
    let scheme = match SourceId::new(SCHEME) {
        Ok(scheme) => scheme,

        Err(error) => {
            tracing::error!(%error, "the lab's radio has no name a source may carry");
            return;
        }
    };
    let radio: Arc<dyn Serves> = Arc::new(LabRadio { scheme, library });

    cx.update_global::<ResonateApp, _>(|app, _| {
        app.serving = Serving::new(move |_| vec![Arc::clone(&radio)]);
    });
    root.server.update(cx, |server, cx| server.refresh(cx));
    root.tune_in(cx);
}

pub(crate) fn open_a_station(
    root: &mut RootView,
    library: Arc<Library>,
    cx: &mut Context<RootView>,
) {
    tune_in(root, library, cx);

    let Some(station) = RADIO.stations.first() else {
        return;
    };

    root.server.update(cx, |server, cx| {
        let Some(scheme) = server.serves().map(|serves| serves.scheme().clone()) else {
            return;
        };

        server.open(
            Place::Station {
                location: MediaLocation::new(scheme, station.key),
                name: station.name.to_owned(),
                about: Some(station.about.to_owned()),
                cover: Some(ServedCover(station.key.to_owned())),
            },
            cx,
        );
    });
}
