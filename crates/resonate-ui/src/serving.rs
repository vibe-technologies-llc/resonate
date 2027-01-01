use std::{
    collections::VecDeque,
    num::{NonZeroU32, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use ahash::AHashMap;
use gpui::{Context, Task};
use resonate_core::{MediaLocation, SourceId};
use resonate_library::{CoverArt, ExploreOffer, ImageFormat, Library, SongToKeep};
use resonate_providers::{Error as ProviderError, Named};

#[cfg(any(test, feature = "lab"))]
use crate::settling;
use crate::{
    ResonateApp,
    asking::Underway,
    drawing::Drawer,
    models::{AtSide, Drawn, Forget as _, Picture, Scale, drawn_within, picture_bytes},
    recent::Recent,
    served::{
        ServedAlbum, ServedArtist, ServedCover, ServedFound, ServedRadio, ServedSong, Serves,
    },
    words,
};

const COVERS_HELD: NonZeroUsize = NonZeroUsize::new(256).expect("a cache holds an entry");

const COVERS_BUDGET: NonZeroUsize =
    NonZeroUsize::new(16 * 1024 * 1024).expect("a byte budget is non-zero");

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Artists,
    Radio,
    Artist {
        location: MediaLocation,
        name: String,
    },
    Album {
        location: MediaLocation,
        name: String,
    },
    Mix {
        location: MediaLocation,
        name: String,
    },
    Station {
        location: MediaLocation,
        name: String,
        about: Option<String>,
        cover: Option<ServedCover>,
    },
    Found {
        words: String,
    },
}

impl Place {
    pub(crate) fn title(&self) -> String {
        match self {
            Self::Artists => words::serving::artists().to_owned(),
            Self::Radio => words::serving::radio().to_owned(),

            Self::Artist { name, .. }
            | Self::Album { name, .. }
            | Self::Mix { name, .. }
            | Self::Station { name, .. } => name.clone(),

            Self::Found { words: typed } => words::serving::found(typed.as_str()),
        }
    }

    pub(crate) fn eyebrow(&self) -> &'static str {
        match self {
            Self::Artists | Self::Radio => words::serving::services(),
            Self::Artist { .. } => words::serving::artist_on_the_server(),
            Self::Album { .. } => words::serving::album_on_the_server(),
            Self::Mix { .. } => words::serving::mix_on_the_server(),
            Self::Station { .. } => words::serving::station(),
            Self::Found { .. } => words::serving::search_on_the_server(),
        }
    }

    pub(crate) fn location(&self) -> Option<&MediaLocation> {
        match self {
            Self::Artist { location, .. }
            | Self::Album { location, .. }
            | Self::Mix { location, .. }
            | Self::Station { location, .. } => Some(location),
            Self::Artists | Self::Radio | Self::Found { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Heading(&'static str),
    Artist(ServedArtist),
    Album(ServedAlbum),
    Mix(ServedAlbum),
    Station(ServedAlbum),
    Broadcast(ServedAlbum),
    Song(ServedSong),
}

impl Row {
    pub(crate) fn location(&self) -> Option<&MediaLocation> {
        match self {
            Self::Heading(_) => None,
            Self::Artist(artist) => Some(&artist.location),
            Self::Album(album)
            | Self::Mix(album)
            | Self::Station(album)
            | Self::Broadcast(album) => Some(&album.location),
            Self::Song(song) => Some(&song.location),
        }
    }

    pub(crate) fn cover(&self) -> Option<&ServedCover> {
        match self {
            Self::Heading(_) => None,
            Self::Artist(artist) => artist.cover.as_ref(),
            Self::Album(album)
            | Self::Mix(album)
            | Self::Station(album)
            | Self::Broadcast(album) => album.cover.as_ref(),
            Self::Song(song) => song.cover.as_ref(),
        }
    }

    pub(crate) fn song(&self) -> Option<&ServedSong> {
        match self {
            Self::Song(song) => Some(song),
            Self::Heading(_)
            | Self::Artist(_)
            | Self::Album(_)
            | Self::Mix(_)
            | Self::Station(_)
            | Self::Broadcast(_) => None,
        }
    }
}

pub(crate) fn song_to_keep(song: &ServedSong) -> Option<SongToKeep> {
    let source = song.location.source().clone();
    let Some(Named::Song(video)) = Named::read(&song.location, &source) else {
        return None;
    };
    Some(SongToKeep {
        source,
        video: video.to_string(),
        title: song.title.clone(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        length: song.length,
        cover: song.cover.as_ref().map(|cover| cover.0.clone()),
    })
}

pub(crate) fn first_rows(first: ServedFound) -> Vec<Row> {
    if first.albums.is_empty()
        && first.songs.is_empty()
        && first.mixes.is_empty()
        && first.stations.is_empty()
    {
        return first.artists.into_iter().map(Row::Artist).collect();
    }
    rows_of_found(first)
}

pub(crate) fn favourites_in(rows: &[Row]) -> bool {
    rows.iter().any(|row| matches!(row, Row::Heading(_)))
}

pub(crate) fn stations_in(rows: &[Row]) -> bool {
    rows.iter().any(|row| matches!(row, Row::Station(_)))
}

fn rows_of_radio(radio: ServedRadio) -> Vec<Row> {
    let ServedRadio {
        live,
        stations,
        shows,
    } = radio;
    let mut rows = Vec::new();

    if !stations.is_empty() {
        rows.push(Row::Heading(words::serving::stations()));
        rows.extend(stations.into_iter().map(Row::Station));
    }

    if !live.is_empty() {
        rows.push(Row::Heading(words::serving::live()));
        rows.extend(live.into_iter().map(Row::Broadcast));
    }

    if !shows.is_empty() {
        rows.push(Row::Heading(words::serving::shows()));
        rows.extend(shows.into_iter().map(Row::Broadcast));
    }
    rows
}

pub(crate) fn rows_of_found(found: ServedFound) -> Vec<Row> {
    let ServedFound {
        artists,
        albums,
        songs,
        stations,
        mixes,
    } = found;
    let mut rows = Vec::new();

    if !artists.is_empty() {
        rows.push(Row::Heading(words::serving::artists()));
        rows.extend(artists.into_iter().map(Row::Artist));
    }

    if !albums.is_empty() {
        rows.push(Row::Heading(words::serving::albums()));
        rows.extend(albums.into_iter().map(Row::Album));
    }

    if !stations.is_empty() {
        rows.push(Row::Heading(words::serving::stations()));
        rows.extend(stations.into_iter().map(Row::Station));
    }

    if !mixes.is_empty() {
        rows.push(Row::Heading(words::serving::mixes()));
        rows.extend(mixes.into_iter().map(Row::Mix));
    }

    if !songs.is_empty() {
        rows.push(Row::Heading(words::serving::songs()));
        rows.extend(songs.into_iter().map(Row::Song));
    }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Unwelcome,
    Unreached,
    Unreadable,
}

impl Failure {
    pub(crate) fn of(error: &ProviderError) -> Self {
        match error {
            ProviderError::Unwelcome { .. } => Self::Unwelcome,
            error if error.is_the_provider_away() => Self::Unreached,
            _ => Self::Unreadable,
        }
    }

    pub(crate) fn says(self) -> &'static str {
        match self {
            Self::Unwelcome => words::serving::unwelcome(),
            Self::Unreached => words::serving::unreached(),
            Self::Unreadable => words::serving::unreadable(),
        }
    }

    pub(crate) fn said_after(self) -> &'static str {
        match self {
            Self::Unwelcome => words::serving::unwelcome_after(),
            Self::Unreached => words::serving::unreached_after(),
            Self::Unreadable => words::serving::unreadable_after(),
        }
    }

    pub(crate) fn advises(self, on_the_network: bool) -> &'static str {
        match self {
            Self::Unwelcome => words::serving::unwelcome_advice(),
            Self::Unreached if on_the_network => words::serving::unreached_on_the_network_advice(),
            Self::Unreached => words::serving::unreached_advice(),

            Self::Unreadable if on_the_network => {
                words::serving::unreadable_on_the_network_advice()
            }

            Self::Unreadable => words::serving::unreadable_advice(),
        }
    }

    pub(crate) const fn is_searched_again(self, on_the_network: bool) -> bool {
        on_the_network && matches!(self, Self::Unreached | Self::Unreadable)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Reading,
    Read(Arc<[Row]>),
    Failed(Failure),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum CoverKey {
    Named(SourceId, ServedCover),
    Located(MediaLocation),
}

impl CoverKey {
    fn of(location: &MediaLocation, known: Option<&ServedCover>) -> Self {
        known.map_or_else(
            || Self::Located(location.clone()),
            |known| Self::Named(location.source().clone(), known.clone()),
        )
    }
}

fn the_same(held: &[Arc<dyn Serves>], opened: &[Arc<dyn Serves>]) -> bool {
    held.len() == opened.len()
        && held
            .iter()
            .zip(opened)
            .all(|(held, opened)| Arc::ptr_eq(held, opened))
}

#[derive(Clone, Default)]
pub(crate) struct Leaving(Arc<AtomicBool>);

impl Leaving {
    fn raise(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub(crate) fn is_raised(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub(crate) struct ServerModel {
    services: Vec<Arc<dyn Serves>>,
    chosen: usize,
    trail: Vec<Place>,
    page: Page,
    reading: u64,
    _read: Option<Task<()>>,
    covers: Recent<AtSide<CoverKey>, Option<Picture>>,
    fetching: Underway<CoverKey>,
    favoured: AHashMap<MediaLocation, bool>,
    explored: VecDeque<(ExploreOffer, ServedSong)>,
    scale: Scale,
    shown: bool,
    owes_a_first_page: bool,
    opened_from_beyond: bool,
    leaving: Leaving,
}

impl Drop for ServerModel {
    fn drop(&mut self) {
        self.leaving.raise();
    }
}

impl ServerModel {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let mut model = Self {
            services: Vec::new(),
            chosen: 0,
            trail: vec![Place::Artists],
            page: Page::Reading,
            reading: 0,
            _read: None,
            covers: Recent::with_budget(COVERS_HELD, COVERS_BUDGET),
            fetching: Underway::fetching_from_one_server(),
            favoured: AHashMap::new(),
            explored: VecDeque::new(),
            scale: Scale::ONE,
            shown: false,
            owes_a_first_page: false,
            opened_from_beyond: false,
            leaving: Leaving::default(),
        };

        model.refresh(cx);
        model
    }

    pub(crate) fn is_open(&self) -> bool {
        !self.services.is_empty()
    }

    pub(crate) fn shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.shown = shown;

        if shown && self.owes_a_first_page {
            self.read(cx);
        }
    }

    fn waits_to_be_shown(&self, serves: &dyn Serves) -> bool {
        let reaches_out = serves.keeps_songs() || serves.lists_the_network();
        !self.shown && reaches_out && *self.place() == Place::Artists
    }

    pub(crate) fn lists_the_network(&self) -> bool {
        self.serves()
            .is_some_and(|serves| serves.lists_the_network())
    }

    pub(crate) fn leaving(&self) -> Leaving {
        self.leaving.clone()
    }

    pub(crate) fn serves(&self) -> Option<Arc<dyn Serves>> {
        self.services.get(self.chosen).cloned()
    }

    pub(crate) fn titles(&self) -> Vec<String> {
        self.services
            .iter()
            .map(|serves| serves.title().to_owned())
            .collect()
    }

    pub(crate) fn chosen_title(&self) -> Option<String> {
        self.serves().map(|serves| serves.title().to_owned())
    }

    pub(crate) const fn chosen(&self) -> usize {
        self.chosen
    }

    pub(crate) fn choose(&mut self, chosen: usize, cx: &mut Context<Self>) {
        if chosen == self.chosen || chosen >= self.services.len() {
            return;
        }

        self.chosen = chosen;
        self.trail = vec![Place::Artists];
        self.opened_from_beyond = false;
        self.read(cx);
    }

    pub(crate) fn serving(&self, location: &MediaLocation) -> Option<Arc<dyn Serves>> {
        self.services
            .iter()
            .find(|serves| serves.names(location))
            .cloned()
    }

    pub(crate) fn keeps_favourites(&self, location: &MediaLocation) -> bool {
        self.serving(location)
            .is_some_and(|serves| serves.keeps_favourites())
    }

    pub(crate) fn plays_songs(&self, location: &MediaLocation) -> bool {
        self.serving(location)
            .is_none_or(|serves| serves.plays_songs())
    }

    pub(crate) fn keeps_songs(&self, location: &MediaLocation) -> bool {
        self.serving(location)
            .is_some_and(|serves| serves.keeps(location))
    }

    pub(crate) fn starts_a_station_from(&self, location: &MediaLocation) -> bool {
        self.serving(location)
            .is_some_and(|serves| serves.starts_a_station_from(location))
    }

    pub(crate) fn remember_explore(&mut self, offer: &ExploreOffer) {
        self.explored
            .retain(|(held, _)| held.location != offer.location);

        let song = &offer.song;
        let served = ServedSong {
            location: offer.location.clone(),
            title: song.title.clone(),
            artists: song.artists.clone(),
            album: song.album.clone(),
            track: song.track,
            length: song.length,
            format: song.suffix.clone(),
            cover: song
                .cover
                .as_ref()
                .map(|cover| ServedCover(cover.as_str().to_owned())),
            favourite: song.favourite,
            rating: song.rating,
        };

        self.explored.push_front((offer.clone(), served));
        self.explored.truncate(COVERS_HELD.get());
    }

    pub(crate) fn remember_explored(&mut self, offers: &[ExploreOffer]) {
        for offer in offers {
            self.remember_explore(offer);
        }
    }

    pub(crate) fn explored(&self, location: &MediaLocation) -> Option<&ServedSong> {
        self.explored
            .iter()
            .find(|(held, _)| &held.location == location)
            .map(|(_, song)| song)
    }

    pub(crate) fn explored_offer(&self, location: &MediaLocation) -> Option<&ExploreOffer> {
        self.explored
            .iter()
            .find(|(held, _)| &held.location == location)
            .map(|(offer, _)| offer)
    }

    pub(crate) fn is_favoured(&self, song: &ServedSong) -> bool {
        self.favoured
            .get(&song.location)
            .copied()
            .or(song.favourite)
            .unwrap_or(false)
    }

    pub(crate) fn note_favoured(&mut self, location: MediaLocation, favoured: bool) {
        self.favoured.insert(location, favoured);
    }

    pub(crate) fn names(&self, location: &MediaLocation) -> bool {
        self.services.iter().any(|serves| serves.names(location))
    }

    pub(crate) fn place(&self) -> &Place {
        self.trail.last().unwrap_or(&Place::Artists)
    }

    pub(crate) const fn stands_where_it_was_opened_from_beyond(&self) -> bool {
        self.opened_from_beyond && self.trail.len() == 2
    }

    pub(crate) fn open_from_beyond(&mut self, place: Place, cx: &mut Context<Self>) {
        let named = place.location().and_then(|location| {
            self.services
                .iter()
                .position(|serves| serves.names(location))
        });
        let Some(chosen) = named else {
            return;
        };

        self.chosen = chosen;
        self.trail = vec![Place::Artists, place];
        self.opened_from_beyond = true;
        self.read(cx);
    }

    pub(crate) fn way_back_name(&self) -> Option<String> {
        let at = self.trail.len().checked_sub(2)?;
        self.trail.get(at).map(Place::title)
    }

    pub(crate) fn page(&self) -> &Page {
        &self.page
    }

    pub(crate) fn scaled_by(&mut self, scale: Scale) {
        self.scale = scale;
    }

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        let app = cx.global::<ResonateApp>();
        let online = app.online.clone();
        let serving = app.serving.clone();

        let opened = serving.opened(&online);

        if the_same(&self.services, &opened) {
            return;
        }

        let was = self.serves().map(|serves| serves.scheme().clone());
        let tuned_in = self.is_at_the_radio();

        self.chosen = was
            .and_then(|was| opened.iter().position(|serves| *serves.scheme() == was))
            .unwrap_or_default();
        self.leaving.raise();
        self.leaving = Leaving::default();
        self.services = opened;
        self.favoured.clear();
        self.explored.clear();
        self.trail = match self.serves() {
            Some(serves) if tuned_in && serves.has_a_radio() => vec![Place::Radio],
            _ => vec![Place::Artists],
        };
        self.opened_from_beyond = false;
        self.forget_the_covers(cx);
        self.read(cx);
    }

    pub(crate) fn has_a_radio(&self) -> bool {
        self.services.iter().any(|serves| serves.has_a_radio())
    }

    pub(crate) fn is_at_the_radio(&self) -> bool {
        self.trail.first() == Some(&Place::Radio)
    }

    pub(crate) fn tune_in(&mut self, cx: &mut Context<Self>) {
        let Some(tuned) = self.services.iter().position(|serves| serves.has_a_radio()) else {
            return;
        };

        let stands = self.trail == [Place::Radio] && matches!(self.page, Page::Read(_));

        if stands && self.chosen == tuned {
            return;
        }

        self.chosen = tuned;
        self.trail = vec![Place::Radio];
        self.opened_from_beyond = false;
        self.read(cx);
    }

    pub(crate) fn leave_the_radio(&mut self, cx: &mut Context<Self>) {
        if !self.is_at_the_radio() {
            return;
        }

        self.trail = vec![Place::Artists];
        self.read(cx);
    }

    pub(crate) fn open(&mut self, place: Place, cx: &mut Context<Self>) {
        if let Place::Found { .. } = place
            && let Some(Place::Found { .. }) = self.trail.last()
        {
            self.trail.pop();
        }

        self.trail.push(place);
        self.read(cx);
    }

    pub(crate) fn back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.trail.len() < 2 {
            return false;
        }

        self.trail.pop();
        self.opened_from_beyond &= self.trail.len() >= 2;
        self.read(cx);
        true
    }

    pub(crate) fn leave_the_search(&mut self, cx: &mut Context<Self>) {
        if let Some(Place::Found { .. }) = self.trail.last() {
            self.back(cx);
        }
    }

    pub(crate) fn read_again(&mut self, cx: &mut Context<Self>) {
        self.read(cx);
    }

    pub(crate) fn search_again(&mut self, cx: &mut Context<Self>) {
        self.trail = vec![Place::Artists];
        self.read(cx);
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.reading += 1;

        let serial = self.reading;
        let Some(serves) = self.serves() else {
            self.page = Page::Reading;
            self._read = None;
            cx.notify();
            return;
        };

        self.page = Page::Reading;
        self.owes_a_first_page = self.waits_to_be_shown(serves.as_ref());
        cx.notify();

        if self.owes_a_first_page {
            self._read = None;
            return;
        }

        let place = self.place().clone();
        let read = cx
            .background_executor()
            .spawn(async move { rows_at(serves.as_ref(), &place) });

        self._read = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.reading != serial {
                    return;
                }

                this.page = match read {
                    Ok(rows) => Page::Read(rows.into()),

                    Err(error) => {
                        tracing::warn!(%error, "the service could not be browsed");
                        Page::Failed(Failure::of(&error))
                    }
                };
                cx.notify();
            });
        }));
    }

    fn forget_the_covers(&mut self, cx: &mut Context<Self>) {
        let held: Vec<_> = self.covers.entries().map(|(key, _)| key.clone()).collect();

        for key in held {
            if let Some(Some(picture)) = self.covers.peek(&key).cloned() {
                picture.forget(cx);
            }
        }

        self.covers = Recent::with_budget(COVERS_HELD, COVERS_BUDGET);
        self.fetching.forget();
    }

    pub(crate) fn cover_of_offer(
        &mut self,
        offer: &ExploreOffer,
        drawn: Drawn,
        cx: &mut Context<Self>,
    ) -> Option<Picture> {
        let known = offer
            .song
            .cover
            .as_ref()
            .map(|cover| ServedCover(cover.as_str().to_owned()));
        self.draw_cover(&offer.location, known, Some(offer), drawn, cx)
    }

    pub(crate) fn cover(
        &mut self,
        of: &MediaLocation,
        known: Option<&ServedCover>,
        drawn: Drawn,
        cx: &mut Context<Self>,
    ) -> Option<Picture> {
        let explored = self.explored_offer(of).cloned();
        let remembered = known
            .cloned()
            .or_else(|| self.explored(of).and_then(|song| song.cover.clone()));

        let explored = explored.as_ref().filter(|offer| {
            offer
                .song
                .cover
                .as_ref()
                .map(resonate_providers::Id::as_str)
                == remembered.as_ref().map(|cover| cover.0.as_str())
        });
        self.draw_cover(of, remembered, explored, drawn, cx)
    }

    fn draw_cover(
        &mut self,
        of: &MediaLocation,
        remembered: Option<ServedCover>,
        explored: Option<&ExploreOffer>,
        drawn: Drawn,
        cx: &mut Context<Self>,
    ) -> Option<Picture> {
        let serves = self.serving(of).or_else(|| self.serves())?;
        let key = CoverKey::of(of, remembered.as_ref());
        let wanted = AtSide {
            key: key.clone(),
            side: drawn.side(self.scale),
        };

        if let Some(held) = self.covers.get(&wanted) {
            return held.clone();
        }

        #[cfg(any(test, feature = "lab"))]
        if !self.fetching.has_failed(&key) {
            settling::picture_pending();
        }

        if !self.fetching.may_ask(&key) {
            return None;
        }

        let fetch = self.fetching.begin(key);

        let side = wanted.side;
        let location = of.clone();
        let cache = explored.map(|offer| {
            (
                Arc::clone(&cx.global::<ResonateApp>().library),
                offer.clone(),
            )
        });
        let drawer = cx.global::<Drawer>().clone();

        let fetched = cx.background_executor().spawn(async move {
            fetch_cover(
                &drawer,
                serves.as_ref(),
                &location,
                remembered.as_ref(),
                side,
                cache.as_ref(),
            )
            .await
        });

        cx.spawn(async move |this, cx| {
            let (answered, decoded) = match fetched.await {
                Ok(picture) => (true, picture),

                Err(error) => {
                    tracing::debug!(%error, "a cover the server holds could not be fetched");
                    (false, None)
                }
            };

            let _ = this.update(cx, |this, cx| {
                let landed = if answered {
                    this.fetching.answered(&wanted.key, fetch)
                } else {
                    this.fetching.failed(wanted.key.clone(), fetch)
                };

                if !landed {
                    decoded.forget(cx);
                    return;
                }

                if answered {
                    let bytes = picture_bytes(&decoded);

                    this.covers.insert_sized(wanted, decoded, bytes).forget(cx);
                }

                cx.notify();
            });
        })
        .detach();
        None
    }

    pub(crate) fn cover_is_absent(
        &self,
        of: &MediaLocation,
        known: Option<&ServedCover>,
        drawn: Drawn,
    ) -> bool {
        let remembered = known
            .cloned()
            .or_else(|| self.explored(of).and_then(|song| song.cover.clone()));
        let wanted = AtSide {
            key: CoverKey::of(of, remembered.as_ref()),
            side: drawn.side(self.scale),
        };
        matches!(self.covers.peek(&wanted), Some(None))
    }

    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_reading_a_page(&self) -> bool {
        self.page == Page::Reading && self._read.is_some()
    }

    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_fetching_covers(&self) -> bool {
        !self.fetching.is_idle()
    }
}

async fn fetch_cover(
    drawer: &Drawer,
    serves: &dyn Serves,
    location: &MediaLocation,
    known: Option<&ServedCover>,
    side: NonZeroU32,
    cache: Option<&(Arc<Library>, ExploreOffer)>,
) -> resonate_providers::Result<Option<Picture>> {
    if let Some((library, offer)) = cache
        && let Some(bytes) = library.explore_cover(offer, side)
        && let Some((picture, _)) = drawer.draw(move || drawn_from(bytes, side)).await.flatten()
    {
        return Ok(Some(picture));
    }

    let bytes = serves.cover(location, known, side.get())?;
    let Some((picture, bytes)) = drawer.draw(move || drawn_from(bytes, side)).await.flatten()
    else {
        return Ok(None);
    };

    if let Some((library, offer)) = cache {
        library.keep_explore_cover(offer, side, &bytes);
    }
    Ok(Some(picture))
}

fn drawn_from(bytes: Vec<u8>, side: NonZeroU32) -> Option<(Picture, Vec<u8>)> {
    let format = ImageFormat::sniff(&bytes)?;
    let art = CoverArt { format, bytes };
    Some((drawn_within(&art, side)?, art.bytes))
}

fn rows_at(serves: &dyn Serves, place: &Place) -> Result<Vec<Row>, ProviderError> {
    Ok(match place {
        Place::Artists => first_rows(serves.first_page()?),
        Place::Radio => rows_of_radio(serves.radio()?),
        Place::Artist { location, .. } => serves
            .albums_of(location)?
            .into_iter()
            .map(Row::Album)
            .collect(),
        Place::Album { location, .. } => serves
            .albums_within(location)?
            .into_iter()
            .map(Row::Album)
            .chain(serves.songs_of(location)?.into_iter().map(Row::Song))
            .collect(),
        Place::Mix { location, .. } | Place::Station { location, .. } => serves
            .songs_of(location)?
            .into_iter()
            .map(Row::Song)
            .collect(),
        Place::Found { words } => rows_of_found(serves.search(words)?),
    })
}
