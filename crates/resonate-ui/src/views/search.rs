use std::{ops::Range, rc::Rc};

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FontWeight, Role, SharedString, Stateful,
    Window, div, prelude::*, px, rems, rgb, transparent_black,
};
use resonate_core::{AlbumId, ArtistId, ArtistsDrawn};
use resonate_engine::Placement;
use resonate_library::{
    Album, AlbumFound, Artist, ArtistFound, Column, ExploreOffer, Favoured, FilledFromTheLink,
    FollowedLink, FollowedPlaylist, FollowedProfile, Found, Linked, OfferedAlbum, OfferedArtist,
    PlaylistLink, ProfileLink, SearchSource, Track, Upkeep, folded_letters,
};

use crate::{
    Beyond, Drawn, LibraryModel, Notice, Portrayed, Selection, format,
    icons::{self, Icon},
    motion, theme, toast,
    views::{
        browser::{
            AlbumMenu, ArtistMenu, Chooses, Plays, Rowed, album_menu_of, artist_found_menu,
            artist_menu_of, found_menu, portrait_frame, reached_ring, unheld_album_menu,
        },
        hint::Names,
        kit::{self, Casts as _, EndsInAnEllipsis, Found as _, Reading as _, Tone},
        listing::{self, Pictured},
        menu,
        playlists::Naming,
        pointed::{self, LitUnderThePointer},
        reorder::{self, Listed, Shift, Step},
        root::{Pane, RootView, framed_cover},
        scrollbar::Scrollbars,
        sorting::Ordered,
        spoken::Spoken as _,
    },
    words,
};

pub(crate) const SONGS_AT_THE_TOP: usize = 5;

pub(crate) const FOUND_AT_THE_TOP: usize = 6;

const STRIP_AT_MOST: usize = 24;

const ARTIST_AT_THE_TOP: f32 = 96.0;

const TOP_RESULT_CARD_WIDTH: f32 = 340.0;

const TOP_RESULT_ART: f32 = 88.0;

const ARTISTS_OFFERED_STRIP: &str = "search-artists-offered-strip";

const ALBUMS_OFFERED_STRIP: &str = "search-albums-offered-strip";

const TOP_RESULT_GROUP: &str = "top-result-card";

fn profile_told(name: &str, service: &str, kept: usize, wanted: usize) -> String {
    let told = words::search::KeepingInStep {
        count: kept,
        name,
        service,
    }
    .said();
    match wanted {
        0 => told,
        wanted => words::search::DownloadingSongs {
            count: wanted,
            told,
        }
        .said(),
    }
}

fn playlist_told(
    name: &str,
    filled: Option<FilledFromTheLink>,
    wanted: usize,
    unnamed: usize,
) -> String {
    let mut told = match filled {
        Some(FilledFromTheLink {
            started: true,
            added,
            ..
        }) => words::search::MadeOf { count: added, name }.said(),
        Some(FilledFromTheLink { added: 0, .. }) => words::search::already_holds_every_song(name),

        Some(FilledFromTheLink { added, .. }) => {
            words::search::AddedTo { count: added, name }.said()
        }

        None => words::search::nothing_held_yet(name),
    };

    if wanted > 0 {
        told = words::search::DownloadingMore {
            count: wanted,
            told,
        }
        .said();
    }

    if unnamed > 0 {
        told = words::search::Unnamed {
            count: unnamed,
            told,
        }
        .said();
    }
    told
}

#[derive(Clone)]
enum BestMatch {
    Artist(Artist),
    Album(Album),
    Song(Track),
    ArtistFound(ArtistFound),
    AlbumFound(AlbumFound),
    SongFound(Found),
    ArtistOffered(OfferedArtist),
    AlbumOffered(OfferedAlbum),
    SongOffered(ExploreOffer),
}

fn match_score(name: &str, query: &str) -> u8 {
    let folded_name = folded_letters(name);
    let folded_query = folded_letters(query);

    if folded_query.is_empty() || folded_name.is_empty() {
        return 0;
    }

    if folded_name == folded_query {
        return 3;
    }

    if folded_name.starts_with(&folded_query) {
        return 2;
    }

    if folded_name.contains(&folded_query) {
        return 1;
    }
    0
}

fn best_match(library: &LibraryModel) -> Option<BestMatch> {
    let query = library.query();
    let artists = library.artists();
    let albums = library.albums();
    let tracks = library.listing();
    let artists_found = library.artists_found();
    let albums_found = library.albums_found();
    let found = library.found();
    let offered = library.offered();

    let mut best: Option<(u8, u8, BestMatch)> = None;

    let mut weigh = |rank: u8, tie: u8, candidate: BestMatch| {
        if best
            .as_ref()
            .is_none_or(|(best_rank, best_tie, _)| (rank, tie) > (*best_rank, *best_tie))
        {
            best = Some((rank, tie, candidate));
        }
    };

    if let Some(artist) = artists.get(0) {
        weigh(
            match_score(&artist.name, query) + 4,
            6,
            BestMatch::Artist(artist.clone()),
        );
    }

    if let Some(album) = albums.get(0) {
        weigh(
            match_score(&album.title, query) + 4,
            5,
            BestMatch::Album(album.clone()),
        );
    }

    if let Some(track) = tracks.get(0) {
        weigh(
            match_score(&track.title, query) + 4,
            4,
            BestMatch::Song(track.clone()),
        );
    }

    if let Some(artist) = artists_found.first() {
        weigh(
            match_score(&artist.name, query) + 1,
            3,
            BestMatch::ArtistFound(artist.clone()),
        );
    }

    if let Some(album) = albums_found.first() {
        weigh(
            match_score(&album.title, query) + 1,
            2,
            BestMatch::AlbumFound(album.clone()),
        );
    }

    if let Some(song) = found.first() {
        weigh(
            match_score(&song.title, query) + 1,
            1,
            BestMatch::SongFound(song.clone()),
        );
    }

    if let Some(artist) = offered.artists.first() {
        weigh(
            match_score(&artist.artist.name, query) + 1,
            3,
            BestMatch::ArtistOffered(artist.clone()),
        );
    }

    if let Some(album) = offered.albums.first() {
        weigh(
            match_score(&album.album.name, query) + 1,
            2,
            BestMatch::AlbumOffered(album.clone()),
        );
    }

    if let Some(offer) = offered.songs.first() {
        weigh(
            match_score(&offer.song.title, query) + 1,
            1,
            BestMatch::SongOffered(offer.clone()),
        );
    }

    best.map(|(_, _, chosen)| chosen)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TopEntry {
    Song(usize),
    Found(usize),
    Offered(usize),
    Artist(usize),
    ArtistFound(usize),
    ArtistOffered(usize),
    Album(usize),
    AlbumFound(usize),
    AlbumOffered(usize),
}

type Entered = fn(usize) -> TopEntry;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TopRun {
    songs: usize,
    found: usize,
    offered: usize,
    artists: usize,
    artists_found: usize,
    artists_offered: usize,
    albums: usize,
    albums_found: usize,
    albums_offered: usize,
}

impl TopRun {
    pub(crate) fn of(library: &LibraryModel) -> Self {
        let offered = library.offered();

        Self {
            songs: library.listing().len().min(SONGS_AT_THE_TOP),
            found: library.found().len().min(FOUND_AT_THE_TOP),
            offered: offered.songs.len().min(FOUND_AT_THE_TOP),
            artists: library.artists().len().min(STRIP_AT_MOST),
            artists_found: library.artists_found().len(),
            artists_offered: offered.artists.len(),
            albums: library.albums().len().min(STRIP_AT_MOST),
            albums_found: library.albums_found().len(),
            albums_offered: offered.albums.len(),
        }
    }

    const fn runs(self) -> [(usize, Entered); 9] {
        [
            (self.songs, TopEntry::Song),
            (self.found, TopEntry::Found),
            (self.offered, TopEntry::Offered),
            (self.artists, TopEntry::Artist),
            (self.artists_found, TopEntry::ArtistFound),
            (self.artists_offered, TopEntry::ArtistOffered),
            (self.albums, TopEntry::Album),
            (self.albums_found, TopEntry::AlbumFound),
            (self.albums_offered, TopEntry::AlbumOffered),
        ]
    }

    pub(crate) const fn songs(self) -> usize {
        self.songs
    }

    pub(crate) fn len(self) -> usize {
        self.runs().iter().map(|(rows, _)| rows).sum()
    }

    pub(crate) fn at(self, row: usize) -> Option<TopEntry> {
        let mut before = 0;

        for (rows, entry) in self.runs() {
            if row < before + rows {
                return Some(entry(row - before));
            }

            before += rows;
        }
        None
    }

    pub(crate) const fn row_of(self, wanted: TopEntry) -> usize {
        let to_artists = self.songs + self.found + self.offered;
        let to_albums = to_artists + self.artists + self.artists_found + self.artists_offered;

        match wanted {
            TopEntry::Song(at) => at,
            TopEntry::Found(at) => self.songs + at,
            TopEntry::Offered(at) => self.songs + self.found + at,
            TopEntry::Artist(at) => to_artists + at,
            TopEntry::ArtistFound(at) => to_artists + self.artists + at,
            TopEntry::ArtistOffered(at) => to_artists + self.artists + self.artists_found + at,
            TopEntry::Album(at) => to_albums + at,
            TopEntry::AlbumFound(at) => to_albums + self.albums + at,
            TopEntry::AlbumOffered(at) => to_albums + self.albums + self.albums_found + at,
        }
    }

    fn line_of(self, row: usize) -> Line {
        let mut before = 0;

        for ((rows, _), strip) in self.runs().into_iter().zip(STRIP_RUNS) {
            if row < before + rows {
                return match strip {
                    true => Line::Strip(before..before + rows),
                    false => Line::Row(row),
                };
            }

            before += rows;
        }
        Line::Row(row)
    }

    pub(crate) fn line_beyond(self, row: usize, step: Step) -> Option<usize> {
        let line = self.line_of(row);
        match step {
            Step::Below => {
                let end = line.end();
                (end < self.len()).then_some(end)
            }

            Step::Above => line
                .start()
                .checked_sub(1)
                .map(|before| self.line_of(before).start()),
        }
    }

    pub(crate) fn along_the_strip(self, row: usize, step: Step) -> Option<Option<usize>> {
        let Line::Strip(cells) = self.line_of(row) else {
            return None;
        };
        Some(match step {
            Step::Below => (row + 1 < cells.end).then_some(row + 1),
            Step::Above => (row > cells.start).then(|| row - 1),
        })
    }
}

const STRIP_RUNS: [bool; 9] = [false, false, false, true, true, true, true, true, true];

enum Line {
    Row(usize),
    Strip(Range<usize>),
}

impl Line {
    fn start(&self) -> usize {
        match self {
            Self::Row(row) => *row,
            Self::Strip(cells) => cells.start,
        }
    }

    fn end(&self) -> usize {
        match self {
            Self::Row(row) => row + 1,
            Self::Strip(cells) => cells.end,
        }
    }
}

struct Told {
    looking: &'static str,
    nothing: &'static str,
}

impl Told {
    fn of(link: &FollowedLink) -> Self {
        match link {
            FollowedLink::Song(_) => Self {
                looking: words::search::looking_the_song_up(),
                nothing: words::search::no_song_at_the_link(),
            },
            FollowedLink::Album(_) => Self {
                looking: words::search::looking_the_album_up(),
                nothing: words::search::no_album_at_the_link(),
            },
            FollowedLink::Artist(_) => Self {
                looking: words::search::looking_the_artist_up(),
                nothing: words::search::no_artist_at_the_link(),
            },
            FollowedLink::Playlist(_) => Self {
                looking: words::search::looking_the_playlist_up(),
                nothing: words::search::no_playlist_at_the_link(),
            },
            FollowedLink::Profile(_) => Self {
                looking: words::search::looking_the_profile_up(),
                nothing: words::search::no_profile_at_the_link(),
            },
        }
    }
}

enum Following {
    Linked(resonate_library::Result<Linked>),
    Playlist(
        PlaylistLink,
        resonate_library::Result<Option<FollowedPlaylist>>,
    ),
    Profile(
        ProfileLink,
        resonate_library::Result<Option<FollowedProfile>>,
    ),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SearchShows {
    #[default]
    Top,
    Songs,
    Albums,
    Artists,
}

impl SearchShows {
    const ALL: [Self; 4] = [Self::Top, Self::Songs, Self::Albums, Self::Artists];

    pub(crate) const fn in_place_of(pane: Pane) -> Option<Self> {
        match pane {
            Pane::Tracks => Some(Self::Songs),
            Pane::Albums => Some(Self::Albums),
            Pane::Artists => Some(Self::Artists),
            _ => None,
        }
    }

    pub(crate) const fn pane(self) -> Option<Pane> {
        match self {
            Self::Songs => Some(Pane::Tracks),
            Self::Albums => Some(Pane::Albums),
            Self::Artists => Some(Pane::Artists),
            Self::Top => None,
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Top => "search-top",
            Self::Songs => "search-songs",
            Self::Albums => "search-albums",
            Self::Artists => "search-artists",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Top => words::search::top_results(),
            Self::Songs => words::search::songs(),
            Self::Albums => words::search::albums(),
            Self::Artists => words::search::artists(),
        }
    }

    fn saying(self) -> &'static str {
        match self {
            Self::Top => words::search::top_results_hint(),
            Self::Songs => words::search::songs_hint(),
            Self::Albums => words::search::albums_hint(),
            Self::Artists => words::search::artists_hint(),
        }
    }

    const fn ordered_by(self) -> Option<(&'static str, Ordered)> {
        match self {
            Self::Songs => Some(("order-tracks", Ordered::Tracks)),
            Self::Albums => Some(("order-albums", Ordered::Albums)),
            Self::Artists => Some(("order-artists", Ordered::Artists)),
            Self::Top => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Songs,
    Found,
    Offered,
    Albums,
    AlbumsFound,
    AlbumsOffered,
    Artists,
    ArtistsFound,
    ArtistsOffered,
}

impl Section {
    const fn shows(self) -> SearchShows {
        match self {
            Self::Songs | Self::Found | Self::Offered => SearchShows::Songs,
            Self::Albums | Self::AlbumsFound | Self::AlbumsOffered => SearchShows::Albums,
            Self::Artists | Self::ArtistsFound | Self::ArtistsOffered => SearchShows::Artists,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Songs => words::search::songs(),
            Self::Found | Self::Offered => words::search::not_in_your_library(),
            Self::Albums => words::search::albums(),
            Self::AlbumsFound | Self::AlbumsOffered => words::search::albums_not_held(),
            Self::Artists => words::search::artists(),
            Self::ArtistsFound | Self::ArtistsOffered => words::search::artists_not_held(),
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Songs => "search-songs",
            Self::Found => "search-found",
            Self::Offered => "search-offered",
            Self::Albums => "search-albums",
            Self::AlbumsFound => "search-albums-found",
            Self::AlbumsOffered => "search-albums-offered",
            Self::Artists => "search-artists",
            Self::ArtistsFound => "search-artists-found",
            Self::ArtistsOffered => "search-artists-offered",
        }
    }

    const fn shown(self) -> usize {
        match self {
            Self::Songs => SONGS_AT_THE_TOP,
            Self::Found | Self::Offered => FOUND_AT_THE_TOP,
            Self::Albums | Self::Artists => STRIP_AT_MOST,

            Self::AlbumsFound | Self::AlbumsOffered | Self::ArtistsFound | Self::ArtistsOffered => {
                0
            }
        }
    }

    fn see_all(self) -> &'static str {
        match self {
            Self::Songs => words::search::see_every_song(),
            Self::Found | Self::Offered => words::search::see_every_song_beyond(),
            Self::Albums => words::search::see_every_album(),
            Self::AlbumsFound | Self::AlbumsOffered => words::search::see_every_album_beyond(),
            Self::Artists => words::search::see_every_artist(),
            Self::ArtistsFound | Self::ArtistsOffered => words::search::see_every_artist_beyond(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Matched {
    songs: usize,
    albums: usize,
    artists: usize,
    albums_found: usize,
    artists_found: usize,
    elsewhere: Option<Beyond>,
    from: SearchSource,
    unreached: Option<String>,
}

impl Matched {
    fn read(root: &RootView, cx: &App) -> Self {
        let library = root.library.read(cx);
        let offered = library.offered();
        let elsewhere = library.elsewhere();
        let missed = !library.unreached().is_empty();

        let away = missed || matches!(elsewhere, Some(Beyond::Unreached(_)));

        Self {
            songs: library.tracks_counted() as usize,
            albums: library.albums_counted() as usize,
            artists: library.artists_counted() as usize,
            albums_found: library.albums_found().len() + offered.albums.len(),
            artists_found: library.artists_found().len() + offered.artists.len(),
            elsewhere,
            from: library.searched_by(),
            unreached: away.then(|| library.sources_unreached()),
        }
    }

    const fn held(&self) -> usize {
        self.songs + self.albums + self.artists
    }

    fn in_the_library(&self) -> String {
        if self.held() == 0 {
            return words::search::nothing_in_your_library().to_owned();
        }

        words::search::in_your_library(counts([
            (self.songs, words::search::songs_counted),
            (self.albums, words::search::albums_counted),
            (self.artists, words::search::artists_counted),
        ]))
    }

    const fn songs_found(&self) -> usize {
        match self.elsewhere {
            Some(Beyond::Elsewhere(found) | Beyond::Refining(found) | Beyond::Unreached(found)) => {
                found
            }

            Some(Beyond::Asking) | None => 0,
        }
    }

    fn is_asking(&self) -> bool {
        matches!(self.elsewhere, Some(Beyond::Asking | Beyond::Refining(_)))
    }

    fn can_be_asked_again(&self) -> bool {
        self.unreached.is_some() && !self.is_asking()
    }

    fn beyond(&self) -> Option<String> {
        let source = self.from.title();

        let found = counts([
            (self.songs_found(), words::search::songs_counted),
            (self.albums_found, words::search::albums_counted),
            (self.artists_found, words::search::artists_counted),
        ]);

        Some(match (self.elsewhere, self.unreached.as_deref()) {
            (None, _) if found.is_empty() => return None,

            (Some(Beyond::Refining(_)), _) => {
                words::search::NotInItAskingForTheRest { found, source }.said()
            }

            (Some(Beyond::Asking), _) if found.is_empty() => words::search::asking_for_more(source),

            (Some(Beyond::Asking), _) => {
                words::search::NotInItAskingForMore { found, source }.said()
            }

            (Some(Beyond::Unreached(_)), missed) => {
                let source = missed.unwrap_or(source);

                match found.is_empty() {
                    true => words::search::unreached(source),
                    false => words::search::NotInItUnreached { found, source }.said(),
                }
            }

            (Some(Beyond::Elsewhere(_)) | None, Some(missed)) => words::search::NotInItInstead {
                found,
                missed,
                source,
            }
            .said(),

            (Some(Beyond::Elsewhere(_)) | None, None) => match self.from {
                SearchSource::MusicBrainz => words::search::not_in_it(found),
                SearchSource::Service(_) => words::search::NotInItFrom { found, source }.said(),
            },
        })
    }

    fn said_over_the_songs(&self, pressing: String) -> String {
        match (self.elsewhere, self.unreached.as_deref()) {
            (Some(Beyond::Refining(_) | Beyond::Asking), _) => {
                words::search::asking(self.from.title())
            }

            (Some(Beyond::Unreached(_)), missed) => {
                words::search::unreached(missed.unwrap_or(self.from.title()))
            }

            (Some(Beyond::Elsewhere(_)) | None, _) => pressing,
        }
    }

    fn counted(&self, shows: SearchShows) -> Option<SharedString> {
        let (held, found) = match shows {
            SearchShows::Top => return None,
            SearchShows::Songs => (self.songs, self.songs_found()),
            SearchShows::Albums => (self.albums, self.albums_found),
            SearchShows::Artists => (self.artists, self.artists_found),
        };

        let count = held + found;

        let reading = format::count(count);

        Some(SharedString::from(if self.is_asking() {
            format!("{reading}…")
        } else {
            reading
        }))
    }
}

fn by_from(artist: Option<&str>, source: &str) -> String {
    match artist {
        Some(artist) => format!("{artist} · {source}"),
        None => source.to_owned(),
    }
}

type SaysTheCount = fn(usize) -> String;

fn counts<const KINDS: usize>(kinds: [(usize, SaysTheCount); KINDS]) -> String {
    kinds
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, said)| said(count))
        .collect::<Vec<_>>()
        .join(" · ")
}

impl RootView {
    pub(crate) fn matches_said(&self, cx: &App) -> Option<SharedString> {
        self.search_in_front(cx)?;

        let matched = Matched::read(self, cx);

        Some(SharedString::from(matched.in_the_library()))
    }

    pub(crate) fn search_in_front(&self, cx: &App) -> Option<SearchShows> {
        let library = self.library.read(cx);
        let browsing = matches!(self.pane, Pane::Albums | Pane::Artists | Pane::Tracks);
        let searching = library.narrowing().is_some();
        let unscoped = library.selection() == Selection::Everything;

        (browsing && searching && unscoped && self.adding_songs_to.is_none())
            .then_some(self.shows.search)
    }

    pub(crate) fn follow_link(
        &mut self,
        pasted: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = FollowedLink::read(pasted) else {
            return;
        };
        let Some((library, reference)) = self.library.read(cx).follows_links() else {
            toast::tell(
                Notice::Noted(words::search::online_to_follow_a_link().to_owned()),
                cx,
            );
            return;
        };
        let told = Told::of(&link);

        toast::tell(Notice::Noted(told.looking.to_owned()), cx);

        cx.spawn_in(window, async move |this, cx| {
            let followed = cx
                .background_executor()
                .spawn(async move {
                    let reference = reference.as_ref();
                    match &link {
                        FollowedLink::Song(song) => {
                            Following::Linked(library.follow_link(reference, song))
                        }

                        FollowedLink::Album(album) => {
                            Following::Linked(library.follow_album_link(reference, album))
                        }

                        FollowedLink::Artist(artist) => {
                            Following::Linked(library.follow_artist_link(reference, artist))
                        }

                        FollowedLink::Playlist(playlist) => Following::Playlist(
                            playlist.clone(),
                            library.follow_playlist_link(reference, playlist),
                        ),
                        FollowedLink::Profile(profile) => Following::Profile(
                            profile.clone(),
                            library.follow_profile(reference, profile, Upkeep::InStep),
                        ),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| match followed {
                Following::Linked(linked) => this.followed(linked, &told, cx),

                Following::Playlist(link, playlist) => {
                    this.followed_a_playlist(link, playlist, &told, cx);
                }

                Following::Profile(link, profile) => {
                    this.followed_a_profile(&link, profile, &told, cx);
                }
            });
        })
        .detach();
    }

    fn followed(
        &mut self,
        followed: resonate_library::Result<Linked>,
        told: &Told,
        cx: &mut Context<Self>,
    ) {
        match followed {
            Ok(
                Linked::Held { title, .. }
                | Linked::HeldAlbum {
                    title, missing: 0, ..
                },
            ) => toast::tell(
                Notice::Done(words::search::already_in_your_library(title.as_str())),
                cx,
            ),

            Ok(Linked::Found(found)) => {
                toast::dismiss(cx);
                self.library
                    .update(cx, |library, cx| library.want_found(*found, cx));
            }

            Ok(Linked::HeldAlbum { album, .. }) => {
                toast::dismiss(cx);
                self.library
                    .update(cx, |library, cx| library.want_missing_tracks(album, cx));
            }

            Ok(Linked::Album { group, release, .. }) => {
                toast::dismiss(cx);
                self.library
                    .update(cx, |library, cx| library.want_album(group, release, cx));
            }

            Ok(Linked::HeldArtist { artist, .. }) => {
                toast::dismiss(cx);
                self.opened(Selection::Artist(artist), cx);
            }

            Ok(Linked::Artist(found)) => {
                toast::dismiss(cx);
                self.open_artist_found(found, cx);
            }

            Ok(Linked::Unnamed) => {
                toast::tell(Notice::Trouble(told.nothing.to_owned()), cx);
            }

            Err(error) => toast::tell(
                toast::could_not(words::search::following_the_link(), &error),
                cx,
            ),
        }
    }

    fn followed_a_playlist(
        &mut self,
        link: PlaylistLink,
        followed: resonate_library::Result<Option<FollowedPlaylist>>,
        told: &Told,
        cx: &mut Context<Self>,
    ) {
        let followed = match followed {
            Ok(Some(followed)) => followed,

            Ok(None) => {
                toast::tell(Notice::Trouble(told.nothing.to_owned()), cx);
                return;
            }

            Err(error) => {
                toast::tell(
                    toast::could_not(words::search::following_the_link(), &error),
                    cx,
                );
                return;
            }
        };
        let FollowedPlaylist {
            name,
            held,
            found,
            unnamed,
        } = followed;
        let wanted = found.len();

        for found in found {
            self.library
                .update(cx, |library, cx| library.want_found(found, cx));
        }

        if held.is_empty() {
            toast::tell(
                Notice::Noted(playlist_told(&name, None, wanted, unnamed)),
                cx,
            );
            return;
        }

        let library = self.library.read(cx).catalog();

        cx.spawn(async move |this, cx| {
            let filling = name.clone();
            let filled = cx
                .background_executor()
                .spawn(
                    async move { library.fill_from_the_link(&link, &filling, &held, Upkeep::Once) },
                )
                .await;
            let _ = this.update(cx, |this, cx| match filled {
                Ok(filled) => {
                    this.library
                        .update(cx, |library, cx| library.reload_playlists(cx));
                    this.set_pane(Pane::Playlists, cx);
                    this.show_playlist(Some(filled.playlist), cx);
                    toast::tell(
                        Notice::Done(playlist_told(&name, Some(filled), wanted, unnamed)),
                        cx,
                    );
                }

                Err(error) => toast::tell(
                    toast::could_not(words::search::filling_the_playlist(), &error),
                    cx,
                ),
            });
        })
        .detach();
    }

    fn followed_a_profile(
        &mut self,
        link: &ProfileLink,
        followed: resonate_library::Result<Option<FollowedProfile>>,
        told: &Told,
        cx: &mut Context<Self>,
    ) {
        let followed = match followed {
            Ok(Some(followed)) if !followed.playlists.is_empty() => followed,

            Ok(_) => {
                toast::tell(Notice::Trouble(told.nothing.to_owned()), cx);
                return;
            }

            Err(error) => {
                toast::tell(
                    toast::could_not(words::search::following_the_link(), &error),
                    cx,
                );
                return;
            }
        };
        let kept = followed.playlists.len();
        let mut wanted = 0;

        for read in followed.playlists {
            for found in read.found {
                wanted += 1;
                self.library
                    .update(cx, |library, cx| library.want_found(found, cx));
            }
        }

        self.library
            .update(cx, |library, cx| library.reload_playlists(cx));
        self.set_pane(Pane::Playlists, cx);
        toast::tell(
            Notice::Done(profile_told(&followed.name, link.service(), kept, wanted)),
            cx,
        );
    }

    pub(crate) fn followed_the_account(
        &mut self,
        followed: resonate_library::Result<Option<FollowedProfile>>,
        upkeep: Upkeep,
        cx: &mut Context<Self>,
    ) {
        match upkeep {
            Upkeep::InStep => self.followed_a_profile(
                &ProfileLink::SpotifyAccount,
                followed,
                &Told::of(&FollowedLink::Profile(ProfileLink::SpotifyAccount)),
                cx,
            ),
            Upkeep::Once => match followed {
                Ok(Some(moved)) => {
                    let kept = moved.playlists.len();

                    self.library
                        .update(cx, |library, cx| library.reload_playlists(cx));
                    self.set_pane(Pane::Playlists, cx);
                    toast::tell(
                        Notice::Done(
                            words::search::MovedToResonate {
                                count: kept,
                                name: moved.name.as_str(),
                            }
                            .said(),
                        ),
                        cx,
                    );
                }

                Ok(None) => toast::tell(
                    Notice::Trouble(words::search::no_profile_at_the_link().to_owned()),
                    cx,
                ),
                Err(error) => toast::tell(
                    toast::could_not(words::search::following_the_link(), &error),
                    cx,
                ),
            },
        }
    }

    pub(crate) fn search_pane(&mut self, shows: SearchShows, cx: &mut Context<Self>) -> AnyElement {
        match shows {
            SearchShows::Top => self.top_results(cx),
            SearchShows::Songs => self.tracks(cx),
            SearchShows::Albums => self.albums(cx),
            SearchShows::Artists => self.artists(cx),
        }
    }

    pub(crate) fn search_heading(&self, cx: &mut Context<Self>) -> Option<Div> {
        let shows = self.search_in_front(cx)?;
        let matched = Matched::read(self, cx);
        let library = self.library.read(cx);
        let query = library.query().to_owned();
        let reads = library.search().reads();
        let naming = self
            .sheets
            .read(cx)
            .naming()
            .filter(|naming| naming.is_a_search());

        let meant = library.meant().map(|meant| {
            words::search::ReadAs {
                artist: meant.artist.as_str(),
                title: meant.title.as_str(),
            }
            .said()
        });
        let summary = match matched.beyond() {
            Some(beyond) => format!("{} · {beyond}", matched.in_the_library()),
            None => matched.in_the_library(),
        };
        let as_typed = meant.is_some().then(|| {
            self.in_the_pane_ring(
                kit::button(
                    "search-as-typed",
                    None,
                    words::search::search_as_typed(),
                    words::search::as_typed_hint(),
                    Tone::Ghost,
                ),
                |this, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.search_as_typed(cx));
                },
                cx,
            )
        });
        let sung = self.sung_offer(Tone::Ghost, cx);
        let again = matched.can_be_asked_again().then(|| self.ask_again(cx));
        let saves = naming.is_none().then(|| {
            self.in_the_pane_ring(
                kit::button(
                    "save-search",
                    Some(Icon::Search),
                    words::search::save_this_search(),
                    words::playlists::save_search_hint(),
                    Tone::Ghost,
                ),
                |this, window, cx| {
                    this.name_a_playlist(Naming::Query(None), window, cx);
                },
                cx,
            )
        });
        let drawn_artists =
            (shows == SearchShows::Artists).then(|| self.artists_drawn_as(self.shows.artists, cx));
        let orders = shows
            .ordered_by()
            .map(|(named, ordered)| self.orders_a_listing(named, ordered, cx));
        let plays = (matched.songs > 0).then(|| (self.shuffle_all(cx), self.play_all(cx)));
        let named = naming.map(|naming| self.naming_row(naming, cx));
        let tabs = self.search_tabs(shows, &matched, cx);

        let actions = kit::actions()
            .children(as_typed)
            .children(again)
            .children(sung)
            .children(saves)
            .when_some(plays, |bar, (shuffle, play)| bar.child(shuffle).child(play))
            .children(drawn_artists)
            .children(orders);

        Some(
            kit::heading()
                .pb_0()
                .child(
                    kit::heading_row()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(theme::heading_name()))
                                .gap_1()
                                .child(kit::eyebrow(words::search::search()))
                                .child(kit::title(SharedString::from(words::search::query(
                                    query.as_str(),
                                ))))
                                .when_some(meant, |column, meant| {
                                    column.child(
                                        div()
                                            .text_size(px(theme::text_sm()))
                                            .text_color(rgb(theme::accent()))
                                            .child(meant),
                                    )
                                })
                                .child(kit::subtitle(summary)),
                        )
                        .child(actions),
                )
                .when(!reads.is_empty(), |heading| {
                    heading.child(listing::reads(&reads))
                })
                .children(named)
                .child(tabs),
        )
    }

    fn search_tabs(
        &self,
        shows: SearchShows,
        matched: &Matched,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut tabs = div()
            .id("search-tabs")
            .spoken_as(Role::TabList)
            .flex_in_reading_order()
            .flex_wrap()
            .items_end()
            .gap_5();

        for tab in SearchShows::ALL {
            tabs = tabs.child(self.search_tab(tab, tab == shows, matched.counted(tab), cx));
        }

        tabs
    }

    fn search_tab(
        &self,
        tab: SearchShows,
        chosen: bool,
        counted: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = gpui::ElementId::from(tab.id());

        let header = div()
            .id(id.clone())
            .found_as(&id)
            .named_as(Role::Tab, tab.label(), tab.saying())
            .chosen(chosen)
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_1p5()
            .pt_1()
            .pb_2()
            .border_b_2()
            .text_size(px(theme::text_sm()))
            .whitespace_nowrap()
            .cursor_pointer()
            .names(tab.saying())
            .when_else(
                chosen,
                |tab| {
                    tab.border_color(rgb(theme::accent()))
                        .text_color(rgb(theme::text()))
                        .font_weight(FontWeight::SEMIBOLD)
                },
                |tab| {
                    tab.border_color(transparent_black())
                        .text_color(rgb(theme::muted()))
                        .font_weight(FontWeight::MEDIUM)
                        .lit_under_the_pointer(id, |tab| tab.text_color(rgb(theme::text())))
                },
            )
            .child(tab.label())
            .when_some(counted, |label, counted| {
                label.child(
                    div()
                        .px_1p5()
                        .rounded_full()
                        .bg(rgb(if chosen {
                            theme::hover()
                        } else {
                            theme::raised()
                        }))
                        .text_size(px(theme::text_xs()))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme::muted()))
                        .child(counted),
                )
            });

        self.in_the_pane_ring(
            header,
            move |this, _, cx| this.show_in_the_search(tab, cx),
            cx,
        )
    }

    fn top_result_card(&self, best: BestMatch, cx: &mut Context<Self>) -> Div {
        let card_id = ElementId::from("top-result-card");
        let pointed = pointed::is_pointed_at(&card_id);
        let can_ask = self.library.read(cx).can_enrich();
        let from_the_source = self.library.read(cx).searched_by().title();

        let (art, title_el, kind_label, unheld, subtitle, card_action) = match best.clone() {
            BestMatch::Artist(artist) => {
                let id = artist.id;
                let portrait = artist
                    .has_portrait
                    .then(|| {
                        self.library.update(cx, |library, cx| {
                            library.portrait(id, Portrayed::InAGrid, cx)
                        })
                    })
                    .flatten();
                let art = match portrait {
                    Some(art) => portrait_frame(art, TOP_RESULT_ART).into_any_element(),

                    None => {
                        kit::avatar_at(&artist.name, true, TOP_RESULT_ART, TOP_RESULT_ART * 0.36)
                            .into_any_element()
                    }
                };
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&artist.name, Column::Artist);
                let title_el = listing::matched(SharedString::from(artist.name.clone()), lit);
                let sub = format!(
                    "{} · {}",
                    words::browser::albums_counted(artist.album_count),
                    words::browser::tracks_counted(artist.track_count)
                );
                let fav = self
                    .library
                    .read(cx)
                    .favours(Favoured::Artist(id), artist.favourite.is_some());

                let menu_artist = ArtistMenu {
                    id,
                    name: SharedString::from(artist.name),
                    favourite: fav,
                    on_its_page: false,
                };
                (
                    art,
                    title_el,
                    words::search::artist_kind(),
                    false,
                    sub,
                    TopCardAction::Artist { id, menu_artist },
                )
            }

            BestMatch::Album(album) => {
                let id = album.id;
                let art = self
                    .cover_sized(Pictured::Album(id), Drawn::InAGrid, TOP_RESULT_ART, cx)
                    .into_any_element();
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&album.title, Column::Album);
                let title_el = listing::matched(SharedString::from(album.title.clone()), lit);
                let sub = match (album.artist.as_deref(), album.year) {
                    (Some(artist), Some(year)) => format!("{artist} · {year}"),
                    (Some(artist), None) => artist.to_owned(),

                    (None, Some(year)) => {
                        format!(
                            "{} · {}",
                            format::opening_year(year),
                            words::browser::tracks_counted(album.track_count)
                        )
                    }

                    (None, None) => words::browser::tracks_counted(album.track_count),
                };
                let fav = self
                    .library
                    .read(cx)
                    .favours(Favoured::Album(id), album.favourite.is_some());

                let menu_album = AlbumMenu {
                    id,
                    title: SharedString::from(album.title),
                    artist: album.artist.clone().map(SharedString::from),
                    owner: album.artist.as_ref().and(album.artist_id),
                    favourite: fav,
                    missing: album.missing,
                    has_cover_art: album.has_cover_art,
                    on_its_page: false,
                };
                (
                    art,
                    title_el,
                    words::search::album_kind(),
                    false,
                    sub,
                    TopCardAction::Album { id, menu_album },
                )
            }

            BestMatch::Song(track) => {
                let art = self
                    .cover_sized(
                        Pictured::Track {
                            album: track.album_id,
                            file: &track.location,
                        },
                        Drawn::InAGrid,
                        TOP_RESULT_ART,
                        cx,
                    )
                    .into_any_element();
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&track.title, Column::Title);
                let title_el = listing::matched(SharedString::from(track.title.clone()), lit);
                let sub = track.artist.clone().unwrap_or_default();
                (
                    art,
                    title_el,
                    words::search::song_kind(),
                    false,
                    sub,
                    TopCardAction::Song(track),
                )
            }

            BestMatch::ArtistFound(artist) => {
                let art =
                    kit::avatar_at(&artist.name, false, TOP_RESULT_ART, TOP_RESULT_ART * 0.36)
                        .into_any_element();
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&artist.name, Column::Artist);
                let title_el = listing::matched(SharedString::from(artist.name.clone()), lit);
                (
                    art,
                    title_el,
                    words::search::artist_kind(),
                    true,
                    words::search::not_in_library_badge().to_owned(),
                    TopCardAction::ArtistFound(artist),
                )
            }

            BestMatch::AlbumFound(album) => {
                let cover = self
                    .library
                    .update(cx, |library, cx| {
                        library.released_cover_with_group(
                            &album.group,
                            Some(&album.group),
                            Drawn::InAGrid,
                            cx,
                        )
                    })
                    .map(|art| {
                        crate::views::root::framed_cover(Some(art), TOP_RESULT_ART)
                            .opacity(0.65)
                            .into_any_element()
                    })
                    .unwrap_or_else(|| {
                        div()
                            .flex_in_reading_order()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(TOP_RESULT_ART))
                            .rounded(px(8.0))
                            .border_1()
                            .border_dashed()
                            .border_color(rgb(theme::border()))
                            .child(icons::icon(
                                Icon::Missing,
                                TOP_RESULT_ART * 0.4,
                                theme::faint(),
                            ))
                            .into_any_element()
                    });
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&album.title, Column::Album);
                let title_el = listing::matched(SharedString::from(album.title.clone()), lit);
                let sub = album.artist.clone();
                (
                    cover,
                    title_el,
                    words::search::album_kind(),
                    true,
                    sub,
                    TopCardAction::AlbumFound(album),
                )
            }

            BestMatch::SongFound(song) => {
                let cover = song
                    .release
                    .as_ref()
                    .and_then(|release| {
                        self.library.update(cx, |library, cx| {
                            library.released_cover(&release.id, Drawn::InAGrid, cx)
                        })
                    })
                    .map(|art| {
                        crate::views::root::framed_cover(Some(art), TOP_RESULT_ART)
                            .opacity(0.65)
                            .into_any_element()
                    })
                    .unwrap_or_else(|| {
                        div()
                            .flex_in_reading_order()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(TOP_RESULT_ART))
                            .rounded(px(8.0))
                            .border_1()
                            .border_dashed()
                            .border_color(rgb(theme::border()))
                            .child(icons::icon(
                                Icon::Missing,
                                TOP_RESULT_ART * 0.4,
                                theme::faint(),
                            ))
                            .into_any_element()
                    });
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&song.title, Column::Title);
                let title_el = listing::matched(SharedString::from(song.title.clone()), lit);
                let sub = song.artist.clone();
                (
                    cover,
                    title_el,
                    words::search::song_kind(),
                    true,
                    sub,
                    TopCardAction::SongFound(song),
                )
            }

            BestMatch::ArtistOffered(offered) => {
                let art = self
                    .offered_artist_art(&offered, TOP_RESULT_ART, Drawn::InAGrid, cx)
                    .into_any_element();
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&offered.artist.name, Column::Artist);
                let title_el =
                    listing::matched(SharedString::from(offered.artist.name.clone()), lit);

                (
                    art,
                    title_el,
                    words::search::artist_kind(),
                    true,
                    from_the_source.to_owned(),
                    TopCardAction::ArtistOffered(offered),
                )
            }

            BestMatch::AlbumOffered(offered) => {
                let art = framed_cover(
                    self.offered_album_art(&offered, Drawn::InAGrid, cx),
                    TOP_RESULT_ART,
                )
                .into_any_element();
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&offered.album.name, Column::Album);
                let title_el =
                    listing::matched(SharedString::from(offered.album.name.clone()), lit);
                let sub = by_from(offered.album.artist.as_deref(), from_the_source);

                (
                    art,
                    title_el,
                    words::search::album_kind(),
                    true,
                    sub,
                    TopCardAction::AlbumOffered(offered),
                )
            }

            BestMatch::SongOffered(offer) => {
                let art = self.server.update(cx, |server, cx| {
                    server.cover_of_offer(&offer, Drawn::InAGrid, cx)
                });
                let lit = self
                    .library
                    .read(cx)
                    .search()
                    .lit(&offer.song.title, Column::Title);
                let title_el = listing::matched(SharedString::from(offer.song.title.clone()), lit);
                let sub = by_from(offer.song.artist_line().as_deref(), from_the_source);

                (
                    framed_cover(art, TOP_RESULT_ART).into_any_element(),
                    title_el,
                    words::search::song_kind(),
                    true,
                    sub,
                    TopCardAction::SongOffered(offer),
                )
            }
        };

        let quick_play =
            match &card_action {
                TopCardAction::Artist { id, .. } => {
                    let id = *id;
                    Some(
                        kit::play_on_the_art("top-result-play", words::search::play_hint())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.plays_everything_in(
                                    Selection::Artist(id),
                                    Placement::Queued,
                                    true,
                                    cx,
                                );
                            })),
                    )
                }

                TopCardAction::Album { id, .. } => {
                    let id = *id;
                    Some(
                        kit::play_on_the_art("top-result-play", words::search::play_hint())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.plays_everything_in(
                                    Selection::Album(id),
                                    Placement::Queued,
                                    true,
                                    cx,
                                );
                            })),
                    )
                }

                TopCardAction::Song(track) => {
                    let played = vec![track.clone()];
                    Some(
                        kit::play_on_the_art("top-result-play", words::search::play_hint())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.play(&played, 0, cx);
                            })),
                    )
                }

                TopCardAction::SongFound(song) => {
                    let wanted = song.clone();
                    Some(
                        kit::play_on_the_art("top-result-play", words::browser::fetch_found_hint())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();

                                let zone = this.zone_acted_on(cx);

                                this.library.update(cx, |library, cx| {
                                    library.fetch_and_play(wanted.clone(), zone, cx);
                                });
                            })),
                    )
                }

                TopCardAction::SongOffered(offer) => {
                    let hint = match self.plays_offer(offer, cx) {
                        true => words::search::play_hint().to_owned(),
                        false => words::search::download_offered_hint(offer.service.as_str()),
                    };

                    Some(
                        kit::play_on_the_art("top-result-play", hint).on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.press_offered_song(0, cx);
                            },
                        )),
                    )
                }

                TopCardAction::AlbumOffered(offered) => {
                    let location = offered.location.clone();

                    Some(
                        kit::play_on_the_art("top-result-play", words::search::play_hint())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.play_what_the_server_holds(location.clone(), cx);
                            })),
                    )
                }

                TopCardAction::ArtistFound(_)
                | TopCardAction::AlbumFound(_)
                | TopCardAction::ArtistOffered(_) => None,
            };

        let clicked = card_action.clone();
        let card = div()
            .id(card_id.clone())
            .debug_selector(|| "top-result-card".to_owned())
            .said_as(Role::Button, words::search::top_result())
            .follows_the_pointer(card_id)
            .group(TOP_RESULT_GROUP)
            .relative()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(theme::raised()))
            .border_1()
            .border_color(rgb(theme::border()))
            .cursor_pointer()
            .hover(|card| card.bg(rgb(theme::hover())).casting(kit::Cast::Slight))
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .justify_between()
                    .child(art)
                    .when_some(quick_play, |row, button| {
                        row.child(
                            button
                                .opacity(0.0)
                                .group_hover(TOP_RESULT_GROUP, |mark| mark.opacity(1.0)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .text_size(px(theme::text_lg()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if pointed {
                                theme::accent()
                            } else {
                                theme::text()
                            }))
                            .truncate()
                            .ends_in_an_ellipsis()
                            .child(title_el),
                    )
                    .child(
                        div()
                            .flex_in_reading_order()
                            .items_center()
                            .gap_2()
                            .min_w(px(0.0))
                            .child(kit::badge(kind_label, theme::accent()))
                            .when(unheld, |row| {
                                row.child(kit::tag(words::search::not_in_library_badge()))
                            })
                            .when(!subtitle.is_empty() && !unheld, |row| {
                                row.child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(theme::text_xs()))
                                        .text_color(rgb(theme::muted()))
                                        .truncate()
                                        .ends_in_an_ellipsis()
                                        .child(SharedString::from(subtitle.clone())),
                                )
                            })
                            .when(
                                !subtitle.is_empty()
                                    && unheld
                                    && subtitle != words::search::not_in_library_badge(),
                                |row| {
                                    row.child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .text_size(px(theme::text_xs()))
                                            .text_color(rgb(theme::faint()))
                                            .truncate()
                                            .ends_in_an_ellipsis()
                                            .child(SharedString::from(subtitle)),
                                    )
                                },
                            ),
                    ),
            )
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| match &clicked {
                    TopCardAction::Artist { id, .. } => this.opened(Selection::Artist(*id), cx),
                    TopCardAction::Album { id, .. } => this.opened(Selection::Album(*id), cx),

                    TopCardAction::Song(_) => {
                        if let Some((played, start)) = this.library.read(cx).played_from(0) {
                            this.play_the_listing_from(&played, start, cx);
                        }
                    }

                    TopCardAction::ArtistFound(artist) => {
                        this.open_artist_found(artist.clone(), cx)
                    }

                    TopCardAction::AlbumFound(album) => {
                        this.open_album_not_held(album.group.clone(), cx);
                    }

                    TopCardAction::SongOffered(_) => this.press_offered_song(0, cx),
                    TopCardAction::AlbumOffered(_) => this.press_offered_album(0, cx),
                    TopCardAction::ArtistOffered(_) => this.press_offered_artist(0, cx),

                    TopCardAction::SongFound(song) => {
                        let zone = this.zone_acted_on(cx);

                        this.library.update(cx, |library, cx| {
                            library.fetch_and_play(song.clone(), zone, cx);
                        });
                    }
                }),
            );

        let card = match card_action {
            TopCardAction::Artist { menu_artist, .. } => {
                menu::opens_a_menu(card, move |_, at, _| artist_menu_of(at, &menu_artist), cx)
            }

            TopCardAction::Album { menu_album, .. } => {
                menu::opens_a_menu(card, move |_, at, _| album_menu_of(at, &menu_album), cx)
            }

            TopCardAction::ArtistFound(artist) => menu::opens_a_menu(
                card,
                move |_, at, _| artist_found_menu(at, &artist, can_ask),
                cx,
            ),

            TopCardAction::AlbumFound(album) => {
                let fetching = self.library.read(cx).fetching_album(&album.group).is_some();
                menu::opens_a_menu(
                    card,
                    move |_, at, _| {
                        unheld_album_menu(
                            at,
                            album.group.clone(),
                            None,
                            SharedString::from(album.title.clone()),
                            Some(SharedString::from(album.artist.clone())),
                            fetching,
                            can_ask,
                        )
                    },
                    cx,
                )
            }

            TopCardAction::SongFound(song) => {
                let downloading = self
                    .library
                    .read(cx)
                    .fetching_found(&song)
                    .is_some_and(|fetching| !fetching.can_be_asked_again());
                menu::opens_a_menu(card, move |_, at, _| found_menu(at, &song, downloading), cx)
            }

            TopCardAction::SongOffered(offer) => menu::opens_a_menu(
                card,
                move |this, at, cx| this.offered_song_menu(at, 0, &offer, cx),
                cx,
            ),

            TopCardAction::AlbumOffered(offered) => menu::opens_a_menu(
                card,
                move |this, at, cx| this.offered_album_menu(at, &offered, cx),
                cx,
            ),

            TopCardAction::ArtistOffered(offered) => menu::opens_a_menu(
                card,
                move |this, at, cx| this.offered_artist_menu(at, &offered, cx),
                cx,
            ),

            TopCardAction::Song(_) => {
                let tracks = self.library.read(cx).tracks();
                menu::opens_a_menu(
                    card,
                    move |this, at, cx| {
                        this.track_row_menu(
                            at,
                            &tracks,
                            0,
                            Plays::AsTheListingIsDrawn { in_an_album: false },
                            None,
                            cx,
                        )
                    },
                    cx,
                )
            }
        };

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(TOP_RESULT_CARD_WIDTH))
            .child(
                div()
                    .pt_5()
                    .pb_2()
                    .text_size(px(theme::text_base()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::text()))
                    .child(kit::paragraph(words::search::top_result())),
            )
            .child(card)
    }

    fn top_results(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let heading = self.search_heading(cx);
        let matched = Matched::read(self, cx);
        let library = self.library.read(cx);
        let tracks = library.listing();
        let albums = library.albums();
        let artists = library.artists();
        let found = library.found();
        let artists_found = library.artists_found();
        let albums_found = library.albums_found();
        let offered = library.offered().clone();
        let run = TopRun::of(library);
        let best = best_match(library);
        let playing = self.playing_now(cx).track;
        let pane = kit::pane().children(heading);

        if tracks.is_empty()
            && albums.is_empty()
            && artists.is_empty()
            && found.is_empty()
            && artists_found.is_empty()
            && albums_found.is_empty()
            && offered.is_empty()
        {
            let nothing = match matched.elsewhere {
                Some(Beyond::Asking | Beyond::Refining(_)) => self.asking_beyond(cx),
                Some(Beyond::Unreached(_)) => self.unreached(cx),
                Some(Beyond::Elsewhere(_)) | None => self.nothing_matched(
                    Icon::Search,
                    words::search::nothing_matches(),
                    Some(words::search::nothing_held_matches()),
                    cx,
                ),
            };

            return pane.child(nothing).into_any_element();
        }

        let mut sections = div()
            .id("top-results")
            .debug_selector(|| "top-results".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .pb_6()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scrolls(cx).search);

        let songs_section = (!tracks.is_empty()).then(|| {
            let mut rows = div().flex().flex_col();

            for (index, track) in tracks.iter().enumerate().take(SONGS_AT_THE_TOP) {
                let row = run.row_of(TopEntry::Song(index));
                let shift = Shift::Listing(Listed::Top);

                let reached = self.reaches(shift, row, cx);
                let listed = self.track_row(
                    &tracks,
                    index,
                    track,
                    Rowed {
                        playing: playing == Some(track.id),
                        plays: Plays::AsTheListingIsDrawn { in_an_album: false },
                        reach: self.at_the_reach(shift, row, cx),
                        chooses: Some(Chooses::among(Listed::Top, row)),
                    },
                    cx,
                );

                rows = rows.child(
                    self.marked_where_reached(shift, row, listed, cx)
                        .when(reached, |row| row.child(self.brought_into_view(None, cx))),
                );
            }
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(self.section_heading(Section::Songs, matched.songs, None, cx))
                .child(rows)
        });

        match (best, songs_section) {
            (Some(best), Some(songs)) => {
                let card = self.top_result_card(best, cx);

                sections = sections.child(
                    div()
                        .flex_in_reading_order()
                        .flex_wrap()
                        .items_start()
                        .gap_4()
                        .child(div().start_padding(rems(1.5)).child(card))
                        .child(songs),
                );
            }

            (Some(best), None) => {
                sections = sections.child(div().px_6().child(self.top_result_card(best, cx)));
            }

            (None, Some(songs)) => {
                sections = sections.child(songs);
            }

            (None, None) => {}
        }

        if matched.is_asking() && found.is_empty() && offered.songs.is_empty() {
            sections = sections.child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_2()
                    .px_6()
                    .pt_5()
                    .pb_2()
                    .child(motion::spinning(
                        icons::icon(Icon::Spinner, 14.0, theme::accent()),
                        "search-asking-spinner",
                    ))
                    .child(
                        div()
                            .text_size(px(theme::text_xs()))
                            .text_color(rgb(theme::faint()))
                            .child(kit::paragraph(SharedString::from(words::search::asking(
                                matched.from.title(),
                            )))),
                    ),
            );
        }

        if !found.is_empty() {
            let said = matched.said_over_the_songs(words::search::press_to_download().to_owned());
            let mut rows = div().flex().flex_col();

            for (index, song) in found.iter().enumerate().take(FOUND_AT_THE_TOP) {
                let row = run.row_of(TopEntry::Found(index));
                let shift = Shift::Listing(Listed::Top);

                let reached = self.reaches(shift, row, cx);
                let reach = self.at_the_reach(shift, row, cx);

                rows = rows.child(
                    reorder::marked(self.found_row(index, song, reach, cx), reached)
                        .when(reached, |row| row.child(self.brought_into_view(None, cx))),
                );
            }

            sections = sections
                .child(self.section_heading(Section::Found, found.len(), Some(said), cx))
                .child(rows);
        }

        if let Some(first) = offered.songs.first() {
            let source = matched.from.title();
            let said = matched.said_over_the_songs(match self.plays_offer(first, cx) {
                true => words::search::press_to_play_from(source),
                false => words::search::press_to_download_from(source),
            });
            let mut rows = div().flex().flex_col();

            for (index, offer) in offered.songs.iter().enumerate().take(FOUND_AT_THE_TOP) {
                let row = run.row_of(TopEntry::Offered(index));
                let shift = Shift::Listing(Listed::Top);

                let reached = self.reaches(shift, row, cx);
                let reach = self.at_the_reach(shift, row, cx);

                rows = rows.child(
                    reorder::marked(self.offered_row(index, offer, reach, cx), reached)
                        .when(reached, |row| row.child(self.brought_into_view(None, cx))),
                );
            }

            sections = sections
                .child(self.section_heading(Section::Offered, offered.songs.len(), Some(said), cx))
                .child(rows);
        }

        if !artists.is_empty() {
            let cells = artists
                .iter()
                .take(STRIP_AT_MOST)
                .enumerate()
                .map(|(at, artist)| {
                    let row = run.row_of(TopEntry::Artist(at));
                    let reach = self.at_the_reach(Shift::Listing(Listed::Top), row, cx);
                    let cell = self.artist_cell_at(artist, ARTIST_AT_THE_TOP, None, reach, cx);
                    self.at_the_top(cell, row, Some("search-artist-strip"), cx)
                })
                .collect();

            sections = sections
                .child(self.section_heading(Section::Artists, matched.artists, None, cx))
                .child(self.strip("search-artist-strip", cells, cx));
        }

        if !artists_found.is_empty() {
            sections = sections.child(self.artists_found_strip(&artists_found, run, cx));
        }

        if !offered.artists.is_empty() {
            let cells = offered
                .artists
                .iter()
                .enumerate()
                .map(|(at, artist)| {
                    let row = run.row_of(TopEntry::ArtistOffered(at));
                    let reach = self.at_the_reach(Shift::Listing(Listed::Top), row, cx);
                    let cell = self.offered_artist_cell(at, artist, ARTIST_AT_THE_TOP, reach, cx);
                    self.at_the_top(cell, row, Some(ARTISTS_OFFERED_STRIP), cx)
                })
                .collect();

            sections = sections
                .child(self.section_heading(
                    Section::ArtistsOffered,
                    offered.artists.len(),
                    None,
                    cx,
                ))
                .child(self.strip(ARTISTS_OFFERED_STRIP, cells, cx));
        }

        if !albums.is_empty() {
            let cells = albums
                .iter()
                .take(STRIP_AT_MOST)
                .enumerate()
                .map(|(at, album)| {
                    let row = run.row_of(TopEntry::Album(at));
                    let reach = self.at_the_reach(Shift::Listing(Listed::Top), row, cx);
                    let cell = self.album_cell_at(album, theme::shelf_cover(), None, reach, cx);
                    self.at_the_top(cell, row, Some("search-album-strip"), cx)
                })
                .collect();

            sections = sections
                .child(self.section_heading(Section::Albums, matched.albums, None, cx))
                .child(self.strip("search-album-strip", cells, cx));
        }

        if !albums_found.is_empty() {
            sections = sections.child(self.albums_found_strip(&albums_found, run, cx));
        }

        if !offered.albums.is_empty() {
            let cells = offered
                .albums
                .iter()
                .enumerate()
                .map(|(at, album)| {
                    let row = run.row_of(TopEntry::AlbumOffered(at));
                    let reach = self.at_the_reach(Shift::Listing(Listed::Top), row, cx);
                    let cell = self.offered_album_cell(at, album, theme::shelf_cover(), reach, cx);
                    self.at_the_top(cell, row, Some(ALBUMS_OFFERED_STRIP), cx)
                })
                .collect();

            sections = sections
                .child(self.section_heading(Section::AlbumsOffered, offered.albums.len(), None, cx))
                .child(self.strip(ALBUMS_OFFERED_STRIP, cells, cx));
        }

        pane.child(Scrollbars::of(cx).around(
            "top-results-scrollbar",
            self.scrolls(cx).search.clone(),
            sections,
        ))
        .into_any_element()
    }

    fn section_heading(
        &self,
        section: Section,
        held: usize,
        said: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let more = (held > section.shown()).then(|| {
            self.in_the_pane_ring(
                kit::button(
                    gpui::ElementId::from(SharedString::from(format!("see-all-{}", section.id()))),
                    None,
                    words::search::see_all(held),
                    section.see_all(),
                    Tone::Ghost,
                ),
                move |this, _, cx| this.show_in_the_search(section.shows(), cx),
                cx,
            )
        });

        div()
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_3()
            .px_6()
            .pt_5()
            .pb_2()
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme::text_base()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::text()))
                    .child(section.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(theme::text_xs()))
                    .text_color(rgb(theme::faint()))
                    .children(said),
            )
            .children(more)
    }

    fn artists_found_strip(
        &self,
        found: &[ArtistFound],
        run: TopRun,
        cx: &mut Context<Self>,
    ) -> Div {
        const STRIP: &str = "search-artists-found-strip";

        let cells = found
            .iter()
            .enumerate()
            .map(|(at, artist)| {
                let row = run.row_of(TopEntry::ArtistFound(at));
                let reach = self.at_the_reach(Shift::Listing(Listed::Top), row, cx);
                let cell = self.artist_found_cell(artist, ARTIST_AT_THE_TOP, reach, cx);

                self.at_the_top(cell, row, Some(STRIP), cx)
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(self.section_heading(Section::ArtistsFound, found.len(), None, cx))
            .child(self.strip(STRIP, cells, cx))
    }

    fn albums_found_strip(&self, found: &[AlbumFound], run: TopRun, cx: &mut Context<Self>) -> Div {
        const STRIP: &str = "search-albums-found-strip";

        let cells = found
            .iter()
            .enumerate()
            .map(|(at, album)| {
                let row = run.row_of(TopEntry::AlbumFound(at));
                let reach = self.at_the_reach(Shift::Listing(Listed::Top), row, cx);
                let cell = self.album_found_cell(album, theme::shelf_cover(), reach, cx);

                self.at_the_top(cell, row, Some(STRIP), cx)
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(self.section_heading(Section::AlbumsFound, found.len(), None, cx))
            .child(self.strip(STRIP, cells, cx))
    }

    pub(crate) fn albums_beyond_grid(&self, cells: Vec<AnyElement>, cx: &mut Context<Self>) -> Div {
        let scroll = self.browsing.read(cx).shelf("search-albums-found-grid");

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_6()
                    .pt_4()
                    .pb_2()
                    .child(
                        div()
                            .text_size(px(theme::text_base()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::text()))
                            .child(kit::paragraph(words::search::albums_not_held())),
                    )
                    .child(kit::figure(format::count(cells.len()))),
            )
            .child(
                Scrollbars::of(cx).around(
                    "search-albums-found-scrollbar",
                    scroll.clone(),
                    div()
                        .id("search-albums-found-grid")
                        .debug_selector(|| "search-albums-found-grid".to_owned())
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .child(
                            div()
                                .flex_in_reading_order()
                                .flex_wrap()
                                .items_start()
                                .gap(px(theme::grid_gap()))
                                .px_6()
                                .pt_1()
                                .pb_6()
                                .children(cells),
                        ),
                ),
            )
    }

    pub(crate) fn artists_beyond_section(
        &self,
        cells: Vec<AnyElement>,
        drawn: ArtistsDrawn,
        cx: &mut Context<Self>,
    ) -> Div {
        let scroll = self.browsing.read(cx).shelf("search-artists-found-section");
        let counted = cells.len();
        let body = match drawn {
            ArtistsDrawn::Grid => div()
                .flex_in_reading_order()
                .flex_wrap()
                .items_start()
                .gap(px(theme::grid_gap()))
                .px_6()
                .pt_1()
                .pb_6()
                .children(cells),
            ArtistsDrawn::List => div().flex().flex_col().pb_6().children(cells),
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_6()
                    .pt_4()
                    .pb_2()
                    .child(
                        div()
                            .text_size(px(theme::text_base()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::text()))
                            .child(kit::paragraph(words::search::artists_not_held())),
                    )
                    .child(kit::figure(format::count(counted))),
            )
            .child(
                Scrollbars::of(cx).around(
                    "search-artists-found-scrollbar",
                    scroll.clone(),
                    div()
                        .id("search-artists-found-section")
                        .debug_selector(|| "search-artists-found-section".to_owned())
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .child(body),
                ),
            )
    }

    fn at_the_top(
        &self,
        cell: Stateful<Div>,
        row: usize,
        strip: Option<&'static str>,
        cx: &App,
    ) -> AnyElement {
        let reached = self.reaches(Shift::Listing(Listed::Top), row, cx);
        div()
            .relative()
            .flex_none()
            .child(cell)
            .when(reached, |held| {
                held.child(reached_ring())
                    .child(self.brought_into_view(strip, cx))
            })
            .into_any_element()
    }

    fn brought_into_view(&self, strip: Option<&'static str>, cx: &App) -> impl IntoElement {
        let across = strip.map(|strip| self.browsing.read(cx).shelf(strip));
        kit::brought_into_view_within(
            Some(self.scrolls(cx).search.clone()),
            across,
            Rc::clone(&self.rooms.reached_unseen),
        )
    }

    fn strip(&self, id: &'static str, cells: Vec<AnyElement>, cx: &mut Context<Self>) -> Div {
        let scroll = self.browsing.read(cx).shelf(id);

        Scrollbars::of(cx).strip(id, scroll, cells)
    }

    fn ask_again(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.in_the_pane_ring(
            kit::button(
                "ask-elsewhere-again",
                Some(Icon::Search),
                words::search::try_again(),
                words::search::ask_again_hint(self.library.read(cx).sources_unreached()),
                Tone::Ghost,
            ),
            |this, _, cx| {
                this.library
                    .update(cx, |library, cx| library.ask_elsewhere_again(cx));
            },
            cx,
        )
    }

    pub(crate) fn nothing_beyond(&self, cx: &App) -> Option<AnyElement> {
        self.search_in_front(cx)?;
        match self.library.read(cx).elsewhere()? {
            Beyond::Asking | Beyond::Refining(_) => Some(self.asking_beyond(cx)),
            Beyond::Unreached(_) => Some(self.unreached(cx)),
            Beyond::Elsewhere(_) => None,
        }
    }

    fn asking_beyond(&self, cx: &App) -> AnyElement {
        let source = self.library.read(cx).searched_by().title();

        kit::empty(
            Icon::Search,
            words::search::asking(source),
            Some(words::search::looking_beyond(source)),
        )
    }

    fn unreached(&self, cx: &App) -> AnyElement {
        let sources = self.library.read(cx).sources_unreached();

        kit::trouble(
            Icon::Search,
            words::search::unreached(sources),
            Some(words::search::unreached_more()),
        )
    }
}

#[derive(Clone)]
enum TopCardAction {
    Artist {
        id: ArtistId,
        menu_artist: ArtistMenu,
    },
    Album {
        id: AlbumId,
        menu_album: AlbumMenu,
    },
    Song(Track),
    ArtistFound(ArtistFound),
    AlbumFound(AlbumFound),
    SongFound(Found),
    ArtistOffered(OfferedArtist),
    AlbumOffered(OfferedAlbum),
    SongOffered(ExploreOffer),
}

#[cfg(test)]
mod tests {
    use super::{TopEntry, TopRun};
    use crate::views::reorder::Step;

    fn run() -> TopRun {
        TopRun {
            songs: 2,
            found: 1,
            offered: 0,
            artists: 3,
            artists_found: 0,
            artists_offered: 0,
            albums: 4,
            albums_found: 2,
            albums_offered: 0,
        }
    }

    #[test]
    fn songs_come_before_the_artists_and_albums() {
        let run = run();

        assert_eq!(run.row_of(TopEntry::Song(0)), 0);
        assert_eq!(run.row_of(TopEntry::Found(0)), 2);
        assert_eq!(run.row_of(TopEntry::Artist(0)), 3);
        assert_eq!(run.row_of(TopEntry::Album(0)), 6);
        assert_eq!(run.row_of(TopEntry::AlbumFound(1)), 11);
        assert_eq!(run.at(4), Some(TopEntry::Artist(1)));
        assert_eq!(run.len(), 12);
    }

    #[test]
    fn what_a_service_offers_stands_after_what_was_found_of_its_kind() {
        let run = TopRun {
            offered: 2,
            artists_offered: 1,
            albums_offered: 3,
            ..run()
        };

        assert_eq!(run.at(3), Some(TopEntry::Offered(0)));
        assert_eq!(run.at(8), Some(TopEntry::ArtistOffered(0)));
        assert_eq!(run.at(15), Some(TopEntry::AlbumOffered(0)));

        for row in 0..run.len() {
            let entry = run.at(row).expect("a row within the run");

            assert_eq!(run.row_of(entry), row, "{entry:?}");
        }

        assert_eq!(run.along_the_strip(4, Step::Below), None);
        assert_eq!(run.along_the_strip(15, Step::Below), Some(Some(16)));
    }

    #[test]
    fn down_leaves_a_strip_for_the_line_below_and_up_for_the_line_above() {
        let run = run();

        assert_eq!(run.line_beyond(0, Step::Below), Some(1));
        assert_eq!(run.line_beyond(2, Step::Below), Some(3));
        assert_eq!(run.line_beyond(3, Step::Below), Some(6));
        assert_eq!(run.line_beyond(5, Step::Below), Some(6));
        assert_eq!(run.line_beyond(6, Step::Below), Some(10));
        assert_eq!(run.line_beyond(11, Step::Below), None);
        assert_eq!(run.line_beyond(10, Step::Above), Some(6));
        assert_eq!(run.line_beyond(7, Step::Above), Some(3));
        assert_eq!(run.line_beyond(4, Step::Above), Some(2));
        assert_eq!(run.line_beyond(0, Step::Above), None);
    }

    #[test]
    fn the_cells_of_a_strip_are_stepped_along_and_a_song_is_not_one() {
        let run = run();

        assert_eq!(run.along_the_strip(3, Step::Below), Some(Some(4)));
        assert_eq!(run.along_the_strip(5, Step::Below), Some(None));
        assert_eq!(run.along_the_strip(3, Step::Above), Some(None));
        assert_eq!(run.along_the_strip(5, Step::Above), Some(Some(4)));
        assert_eq!(run.along_the_strip(1, Step::Below), None);
    }
}
