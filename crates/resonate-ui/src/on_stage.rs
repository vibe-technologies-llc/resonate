use std::sync::Arc;

use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Entity, SharedString, Task, WindowBounds, WindowHandle,
};
use resonate_core::Appearance;
use resonate_library::{AlbumQuery, ArtistQuery, Direction, PlaylistOrder};
use resonate_words::{Language, LanguageChoice, RegionChoice, RegionTag};

use crate::{
    Error, Pane, ResonateApp, Result, RootView, Selection, WindowKind,
    app::{self, WINDOW_TITLE},
    fonts, on_air, theme,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placing {
    AsOpenedFirst,
    Maximised,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabPage {
    Listing,
    Album,
    Artist,
    Playlist,
    Radio,
    Station,
}

impl LabPage {
    pub const ALL: [Self; 6] = [
        Self::Listing,
        Self::Album,
        Self::Artist,
        Self::Playlist,
        Self::Radio,
        Self::Station,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Listing => "listing",
            Self::Album => "album",
            Self::Artist => "artist",
            Self::Playlist => "playlist",
            Self::Radio => "radio",
            Self::Station => "station",
        }
    }

    pub fn parse(spelled: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.as_str() == spelled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabView {
    Window,
    Listening,
}

impl LabView {
    pub const ALL: [Self; 2] = [Self::Window, Self::Listening];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Listening => "listening",
        }
    }

    pub fn parse(spelled: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.as_str() == spelled)
    }
}

pub fn lab_application() -> gpui::Application {
    app::application()
}

pub fn carry_the_fonts(cx: &mut App) {
    app::carry_the_fonts(cx);
}

pub fn body_face() -> SharedString {
    fonts::body()
}

pub fn open_on_stage(placing: Placing, cx: &mut App) -> Task<Result<WindowHandle<RootView>>> {
    let bounds = Bounds::centered(None, app::as_opened_first(), cx);
    let options = app::main_window(match placing {
        Placing::AsOpenedFirst => WindowBounds::Windowed(bounds),
        Placing::Maximised => WindowBounds::Maximized(bounds),
    });
    let opening = cx.open_window(options, |window, cx| {
        window.set_window_title(WINDOW_TITLE);
        cx.new(|cx| RootView::new(window, cx))
    });

    cx.spawn(async move |_: &mut AsyncApp| {
        opening.await.map_err(|source| {
            tracing::error!(window = ?WindowKind::Main, error = ?source, "gpui failed to open a window");
            Error::WindowOpen {
                kind: WindowKind::Main,
            }
        })
    })
}

pub fn wear(appearance: Appearance, cx: &mut App) {
    theme::wear(appearance);
    cx.refresh_windows();
}

pub fn speak_in(root: &Entity<RootView>, language: Language, cx: &mut App) {
    root.update(cx, |root, cx| {
        root.speak(LanguageChoice::Chosen(language), cx);
    });
}

pub fn settle_in(root: &Entity<RootView>, region: RegionTag, cx: &mut App) {
    root.update(cx, |root, cx| {
        root.settle_the_region(RegionChoice::Chosen(region), cx);
    });
}

pub fn show_in(root: &Entity<RootView>, pane: Pane, cx: &mut App) {
    root.update(cx, |root, cx| root.choose_pane(pane, cx));
}

pub fn view_in(root: &Entity<RootView>, view: LabView, cx: &mut App) {
    root.update(cx, |root, cx| match view {
        LabView::Window => {
            root.close_the_listening_view(cx);
        }

        LabView::Listening => root.open_the_listening_view(cx),
    });
}

pub fn open_in(root: &Entity<RootView>, page: LabPage, cx: &mut App) {
    let library = Arc::clone(&cx.global::<ResonateApp>().library);

    root.update(cx, |root, cx| match page {
        LabPage::Listing => {}

        LabPage::Album => {
            if let Some(album) = first_of(library.albums(&AlbumQuery::default())) {
                root.opened(Selection::Album(album.id), cx);
            }
        }

        LabPage::Artist => {
            if let Some(artist) = first_of(library.artists(&ArtistQuery::default())) {
                root.opened(Selection::Artist(artist.id), cx);
            }
        }

        LabPage::Playlist => {
            if let Some(playlist) =
                first_of(library.playlists(PlaylistOrder::default(), Direction::default(), None))
            {
                root.show_playlist(Some(playlist.id), cx);
                root.set_pane(Pane::Playlists, cx);
            }
        }

        LabPage::Radio => on_air::tune_in(root, library, cx),
        LabPage::Station => on_air::open_a_station(root, library, cx),
    });
}

fn first_of<T>(read: resonate_library::Result<Vec<T>>) -> Option<T> {
    match read {
        Ok(rows) => rows.into_iter().next(),

        Err(error) => {
            tracing::error!(%error, "the scene's catalog could not be read for a page of it");
            None
        }
    }
}
