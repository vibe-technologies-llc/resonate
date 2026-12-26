use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, Context, Pixels, Point, SharedString, Window};
use resonate_core::{AlbumId, ArtistId, ReleaseTrackId, TrackId, WantId};
use resonate_engine::Placement;
use resonate_library::{
    ArtistFound, Codec, Cut, Favoured, Found, Mbid, Performer, Recording, RecordingRelease, Track,
    in_the_order_worth_offering,
};

use super::Chooses;
use crate::{
    ResonateApp, Selection, clipboard,
    held::Rows,
    icons::Icon,
    models::Notice,
    toast,
    views::{
        menu::Menu,
        playlists::Held,
        reorder::{Listed, Shift},
        root::{Deleting, RootView, listed},
    },
    words,
};

const RELEASES_OFFERED: usize = 10;

#[derive(Clone)]
pub(crate) struct AlbumMenu {
    pub(crate) id: AlbumId,
    pub(crate) title: SharedString,
    pub(crate) artist: Option<SharedString>,
    pub(crate) owner: Option<ArtistId>,
    pub(crate) favourite: bool,
    pub(crate) missing: u32,
    pub(crate) has_cover_art: bool,
    pub(crate) on_its_page: bool,
}

#[derive(Clone)]
pub(crate) struct ArtistMenu {
    pub(crate) id: ArtistId,
    pub(crate) name: SharedString,
    pub(crate) favourite: bool,
    pub(crate) on_its_page: bool,
}

pub(crate) fn copy_names(menu: Menu, names: Vec<(&'static str, SharedString)>) -> Menu {
    let entries: Vec<(&'static str, SharedString)> = names
        .into_iter()
        .filter(|(_, text)| !text.trim().is_empty())
        .collect();

    if entries.is_empty() {
        return menu;
    }

    menu.apart()
        .nests(Icon::Export, words::menu::copy(), move |menu| {
            entries.into_iter().fold(menu, |menu, (label, text)| {
                menu.does(Icon::Export, label, move |_, _, cx| {
                    clipboard::copy(text.to_string(), cx);
                })
            })
        })
}

pub(crate) fn album_menu_of(at: Point<Pixels>, album: &AlbumMenu) -> Menu {
    let id = album.id;
    let owner = album.owner;
    let mut copy = vec![(words::menu::copy_album(), album.title.clone())];

    if let Some(artist) = album.artist.clone() {
        copy.push((words::menu::copy_artist(), artist));
    }

    let menu = Menu::at(at)
        .does(Icon::Play, words::menu::play(), move |this, window, cx| {
            this.plays_everything_in(Selection::Album(id), Placement::Queued, true, window, cx);
        })
        .does(
            Icon::Shuffle,
            words::menu::shuffle(),
            move |this, window, cx| {
                this.shuffle_everything_in(Selection::Album(id), window, cx);
            },
        )
        .does(
            Icon::QueueNext,
            words::menu::play_next(),
            move |this, window, cx| {
                this.plays_everything_in(Selection::Album(id), Placement::Next, false, window, cx);
            },
        )
        .does(
            Icon::QueueLast,
            words::menu::add_to_queue(),
            move |this, window, cx| {
                this.plays_everything_in(
                    Selection::Album(id),
                    Placement::Queued,
                    false,
                    window,
                    cx,
                );
            },
        )
        .apart()
        .does(
            Icon::Plus,
            words::menu::add_to_playlist(),
            move |this, window, cx| {
                this.hold_scopes_for_a_playlist(vec![Selection::Album(id)], window, cx);
            },
        )
        .favours(Favoured::Album(id), album.favourite)
        .when_some((album.missing > 0).then_some(id), |menu, album_id| {
            menu.does(
                Icon::Download,
                words::menu::download_missing(),
                move |this, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.want_missing_tracks(album_id, cx));
                },
            )
        })
        .apart()
        .when_some((!album.on_its_page).then_some(id), |menu, album_id| {
            menu.does(
                Icon::Albums,
                words::menu::open_album(),
                move |this, _, cx| {
                    this.opened(Selection::Album(album_id), cx);
                },
            )
        })
        .when_some(owner, |menu, owner| {
            menu.does(
                Icon::Artists,
                words::menu::show_the_artist(),
                move |this, _, cx| {
                    this.opened(Selection::Artist(owner), cx);
                },
            )
        })
        .when_some(album.has_cover_art.then_some(id), |menu, album_id| {
            menu.does(Icon::Albums, words::menu::magnify(), move |this, _, cx| {
                this.magnify(crate::views::root::Magnified::Album(album_id), cx);
            })
        });

    copy_names(menu, copy)
}

pub(crate) fn artist_menu_among(
    at: Point<Pixels>,
    artist: &ArtistMenu,
    chooses: Chooses,
    this: &RootView,
    cx: &App,
) -> Menu {
    let chosen = this.acting_on_chosen(chooses.shift, chooses.row, cx);

    if chosen.count() > 1 {
        let artists = this.artists_chosen(chooses.shift, &chosen, cx);

        return chosen_artists_menu(at, chooses.shift, artists, this, cx);
    }

    artist_menu_of(at, artist)
}

pub(crate) fn artist_menu_of(at: Point<Pixels>, artist: &ArtistMenu) -> Menu {
    let id = artist.id;

    let menu = Menu::at(at)
        .does(Icon::Play, words::menu::play(), move |this, window, cx| {
            this.plays_everything_in(Selection::Artist(id), Placement::Queued, true, window, cx);
        })
        .does(
            Icon::Shuffle,
            words::menu::shuffle(),
            move |this, window, cx| {
                this.shuffle_everything_in(Selection::Artist(id), window, cx);
            },
        )
        .does(
            Icon::QueueNext,
            words::menu::play_next(),
            move |this, window, cx| {
                this.plays_everything_in(Selection::Artist(id), Placement::Next, false, window, cx);
            },
        )
        .does(
            Icon::QueueLast,
            words::menu::add_to_queue(),
            move |this, window, cx| {
                this.plays_everything_in(
                    Selection::Artist(id),
                    Placement::Queued,
                    false,
                    window,
                    cx,
                );
            },
        )
        .apart()
        .does(
            Icon::Plus,
            words::menu::add_to_playlist(),
            move |this, window, cx| {
                this.hold_scopes_for_a_playlist(vec![Selection::Artist(id)], window, cx);
            },
        )
        .favours(Favoured::Artist(id), artist.favourite)
        .when_some((!artist.on_its_page).then_some(id), |menu, artist_id| {
            menu.apart().does(
                Icon::Artists,
                words::menu::open_artist(),
                move |this, _, cx| {
                    this.opened(Selection::Artist(artist_id), cx);
                },
            )
        });

    copy_names(
        menu,
        vec![(words::menu::copy_artist(), artist.name.clone())],
    )
}

#[derive(Clone)]
pub(super) struct MissingOnAnAlbum {
    pub(super) release_track: ReleaseTrackId,
    pub(super) want: Option<WantId>,
    pub(super) recording: Option<Mbid>,
    pub(super) title: SharedString,
    pub(super) artist: SharedString,
}

impl MissingOnAnAlbum {
    pub(super) fn menu(&self, at: Point<Pixels>) -> Menu {
        let release_track = self.release_track;
        let download = move |this: &mut RootView, _: &mut Window, cx: &mut Context<RootView>| {
            this.library
                .update(cx, |library, cx| library.want(release_track, cx));
        };

        let menu = match (self.want, &self.recording) {
            (Some(want), _) => Menu::at(at).does(
                Icon::Wanted,
                words::menu::stop_wanting(),
                move |this, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.unwant(want, cx));
                },
            ),
            (None, Some(_)) => Menu::at(at)
                .does(
                    Icon::Play,
                    words::menu::download_and_play(),
                    move |this, _, cx| {
                        let zone = this.zone_acted_on(cx);

                        this.library.update(cx, |library, cx| {
                            library.want_and_play(release_track, zone, cx);
                        });
                    },
                )
                .apart()
                .does(Icon::Download, words::menu::download(), download),
            (None, None) => Menu::at(at).does(Icon::Download, words::menu::download(), download),
        };

        copy_names(
            menu,
            vec![
                (words::menu::copy_title(), self.title.clone()),
                (words::menu::copy_artist(), self.artist.clone()),
            ],
        )
    }
}

pub(crate) fn found_menu(at: Point<Pixels>, found: &Found, downloading: bool) -> Menu {
    let mut menu = Menu::at(at);

    if !downloading {
        let played = found.clone();
        let downloaded = found.clone();

        menu = menu
            .does(
                Icon::Play,
                words::menu::download_and_play(),
                move |this, _, cx| {
                    let wanted = played.clone();
                    let zone = this.zone_acted_on(cx);

                    this.library
                        .update(cx, |library, cx| library.fetch_and_play(wanted, zone, cx));
                },
            )
            .apart()
            .does(
                Icon::Download,
                words::menu::download(),
                move |this, _, cx| {
                    let wanted = downloaded.clone();

                    this.library
                        .update(cx, |library, cx| library.want_found(wanted, cx));
                },
            )
            .nests(Icon::Disc, words::menu::download_from_a_release(), |menu| {
                releases_offered(menu, found)
            });
    }

    let performer = found.performer.clone();
    let release = found.release.as_ref().map(|release| release.id.clone());

    if performer.is_some() || release.is_some() {
        menu = menu
            .apart()
            .nests(Icon::Next, words::menu::go_to(), move |mut menu| {
                if let Some(performer) = performer {
                    menu = menu.does(
                        Icon::Artists,
                        words::menu::go_to_artist(),
                        move |this, _, cx| match &performer {
                            Performer::Held(artist) => this.opened(Selection::Artist(*artist), cx),

                            Performer::Elsewhere(artist) => {
                                this.open_artist_found(artist.clone(), cx);
                            }
                        },
                    );
                }

                if let Some(release) = release {
                    menu = menu.does(
                        Icon::Albums,
                        words::menu::go_to_album(),
                        move |this, _, cx| {
                            this.open_release_not_held(release.clone(), cx);
                        },
                    );
                }
                menu
            });
    }

    let mut copy = vec![
        (
            words::menu::copy_title(),
            SharedString::from(found.title.clone()),
        ),
        (
            words::menu::copy_artist(),
            SharedString::from(found.artist.clone()),
        ),
    ];

    if let Some(release) = &found.release {
        copy.push((
            words::menu::copy_album(),
            SharedString::from(release.title.clone()),
        ));
    }

    copy_names(menu, copy)
}

pub(crate) fn unheld_album_menu(
    at: Point<Pixels>,
    group: Mbid,
    pressing: Option<Mbid>,
    title: SharedString,
    artist: Option<SharedString>,
    fetching: bool,
    can_ask: bool,
) -> Menu {
    let mut menu = Menu::at(at);

    if can_ask {
        if !fetching {
            let wanted = group.clone();
            let chosen_pressing = pressing;

            menu = menu
                .does(
                    Icon::Download,
                    words::menu::download_album(),
                    move |this, _, cx| {
                        this.library.update(cx, |library, cx| {
                            library.want_album(wanted.clone(), chosen_pressing.clone(), cx);
                        });
                    },
                )
                .apart();
        }

        menu = menu.does(
            Icon::Albums,
            words::menu::open_album(),
            move |this, _, cx| {
                this.open_album_not_held(group.clone(), cx);
            },
        );
    }

    let mut copy = vec![(words::menu::copy_album(), title)];

    if let Some(artist) = artist {
        copy.push((words::menu::copy_artist(), artist));
    }

    copy_names(menu, copy)
}

pub(crate) fn artist_found_menu(at: Point<Pixels>, found: &ArtistFound, can_ask: bool) -> Menu {
    let mut menu = Menu::at(at);

    if can_ask {
        let opening = found.clone();

        menu = menu.does(
            Icon::Artists,
            words::menu::open_artist(),
            move |this, _, cx| {
                this.open_artist_found(opening.clone(), cx);
            },
        );
    }

    copy_names(
        menu,
        vec![(
            words::menu::copy_artist(),
            SharedString::from(found.name.clone()),
        )],
    )
}

pub(super) fn releases_to_want(at: Point<Pixels>, found: &Found) -> Menu {
    releases_offered(Menu::at(at), found)
}

fn releases_offered(mut menu: Menu, found: &Found) -> Menu {
    for release in found
        .in_the_order_worth_offering()
        .into_iter()
        .take(RELEASES_OFFERED)
    {
        let wanted = found.from(release);

        menu = menu.does(Icon::Disc, release_line(release), move |this, _, cx| {
            let wanted = wanted.clone();

            this.library
                .update(cx, |library, cx| library.want_found(wanted, cx));
        });
    }
    menu
}

fn releases_to_place_on(at: Point<Pixels>, track: TrackId, recordings: Vec<Recording>) -> Menu {
    let mut menu = Menu::at(at);

    for (recording, release) in releases_beside_their_recordings(recordings) {
        let placed = release.id.clone();
        let line = release_line(&release);

        menu = menu.does(Icon::Disc, line, move |this, _, cx| {
            let placing = Arc::clone(&recording);
            let placed = placed.clone();

            this.library.update(cx, |library, cx| {
                library.place_on(track, placing, placed, cx)
            });
        });
    }
    menu
}

fn releases_beside_their_recordings(
    recordings: Vec<Recording>,
) -> Vec<(Arc<Recording>, RecordingRelease)> {
    let mut offered: Vec<(Arc<Recording>, RecordingRelease)> = Vec::new();

    for recording in recordings.into_iter().map(Arc::new) {
        for release in in_the_order_worth_offering(&recording.releases) {
            if offered.len() == RELEASES_OFFERED {
                return offered;
            }

            if offered.iter().all(|(_, held)| held.id != release.id) {
                offered.push((Arc::clone(&recording), release.clone()));
            }
        }
    }
    offered
}

impl RootView {
    pub(super) fn offer_releases_to_place_on(
        &mut self,
        track: TrackId,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let pressed = self.press_a_lookup();
        let Some(asking) = self.library.update(cx, |library, cx| {
            library.releases_it_could_sit_on(track, cx)
        }) else {
            return;
        };

        cx.spawn(async move |this, cx| {
            let asked = asking.await;
            let _ = this.update(cx, |this, cx| {
                if this.window_has_moved_on_from(pressed, cx) {
                    return;
                }
                match asked {
                    Ok(recordings)
                        if recordings
                            .iter()
                            .any(|recording| !recording.releases.is_empty()) =>
                    {
                        this.open_a_menu(releases_to_place_on(at, track, recordings), cx);
                    }

                    Ok(_) => this.report(
                        Notice::Trouble(words::browser::nothing_places_it().to_owned()),
                        cx,
                    ),

                    Err(error) => {
                        tracing::warn!(%error, "the releases a track is on could not be read");
                        this.report(
                            toast::could_not(words::browser::find_the_releases_it_is_on(), &error),
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
    }
}

fn release_line(release: &RecordingRelease) -> String {
    let mut line = release.title.clone();

    if let Some(year) = release.date.as_deref().and_then(|date| date.get(..4)) {
        line.push_str(" · ");
        line.push_str(year);
    }

    if let Some(kind) = release.issued.kind.as_deref() {
        line.push_str(" · ");
        line.push_str(kind);
    }
    line
}

fn lyric_sheet_of(track: &Track) -> Option<TrackId> {
    (track.span.is_none() && track.location.is_local() && track.location.as_path().is_some())
        .then_some(track.id)
}

fn recompressible(track: &Track) -> Option<(TrackId, String)> {
    (track.codec == Codec::Flac && track.span.is_none() && track.location.is_local())
        .then(|| (track.id, track.title.clone()))
}

impl Menu {
    pub(crate) fn tends(self, track: &Track, enriches: bool, at: Point<Pixels>) -> Self {
        self.apart()
            .rewrites_the_files(
                lyric_sheet_of(track).into_iter().collect(),
                recompressible(track),
            )
            .when_some(enriches.then_some(track), |menu, track| {
                menu.identifies(track, at)
            })
    }

    fn identifies(self, song: &Track, at: Point<Pixels>) -> Self {
        let track = song.id;
        let matched = SharedString::from(song.title.clone());
        let looked_up = song.title.clone();
        let refreshed = song.title.clone();

        self.nests(Icon::Globe, words::menu::identify(), move |menu| {
            menu.does(
                Icon::Globe,
                words::browser::look_it_up(),
                move |this, _, cx| {
                    let title = looked_up.clone();

                    this.library.update(cx, |library, cx| {
                        library.look_up_the_song(track, title, cx);
                    });
                },
            )
            .does(
                Icon::Undo,
                words::browser::refresh_what_was_fetched(),
                move |this, _, cx| {
                    let title = refreshed.clone();

                    this.library.update(cx, |library, cx| {
                        library.refresh_the_song(track, title, cx);
                    });
                },
            )
            .does(
                Icon::Rename,
                words::matching::match_the_song(),
                move |this, window, cx| {
                    this.ask_to_match(track, matched.clone(), window, cx);
                },
            )
            .does(
                Icon::Disc,
                words::browser::place_on(),
                move |this, _, cx| {
                    this.offer_releases_to_place_on(track, at, cx);
                },
            )
        })
    }
}

pub(super) fn chosen_tracks_menu(
    at: Point<Pixels>,
    tracks: Vec<Track>,
    this: &RootView,
    cx: &App,
) -> Menu {
    let queued = listed(&tracks);
    let cuts: Arc<[Cut]> = tracks.iter().map(Cut::of).collect();
    let ids: Vec<TrackId> = tracks.iter().map(|track| track.id).collect();
    let hidden = tracks.iter().all(|track| track.hidden);
    let hiding = ids.clone();
    let deleting = Deleting::each(&tracks);
    let everywhere = syncs_with_other_devices(cx).then(|| deleting.clone().on_every_device());
    let paths: Vec<PathBuf> = tracks
        .iter()
        .filter_map(|track| track.location.locator().as_path())
        .map(Path::to_path_buf)
        .collect();
    let sharing = ids.clone();
    let sheeted: Vec<TrackId> = tracks.iter().filter_map(lyric_sheet_of).collect();
    let favoured = tracks.iter().all(|track| {
        this.library
            .read(cx)
            .favours(Favoured::Track(track.id), track.favourite.is_some())
    });
    let played = Arc::<[Track]>::from(tracks);

    Menu::at(at)
        .queues(
            move || Arc::clone(&queued),
            move |this, _, cx| this.play(&played, 0, cx),
        )
        .apart()
        .holds(move || Held::of(Arc::clone(&cuts)))
        .does(
            if favoured {
                Icon::Favourited
            } else {
                Icon::Favourite
            },
            if favoured {
                words::menu::unfavour()
            } else {
                words::menu::favour()
            },
            move |this, _, cx| {
                this.library.update(cx, |library, cx| {
                    for id in &ids {
                        library.favour(Favoured::Track(*id), !favoured, cx);
                    }
                });
            },
        )
        .apart()
        .shares_each(sharing)
        .offers_the_files(paths)
        .apart()
        .rewrites_the_files(sheeted, None)
        .apart()
        .nests(Icon::Delete, words::menu::remove(), move |menu| {
            menu.does(
                if hidden { Icon::Undo } else { Icon::Discard },
                if hidden {
                    words::menu::show_each()
                } else {
                    words::menu::hide_each()
                },
                move |this, _, cx| {
                    this.library.update(cx, |library, cx| {
                        library.hide_tracks(hiding.clone(), !hidden, cx);
                    });
                },
            )
            .does(
                Icon::Delete,
                words::menu::delete_from_disk(),
                move |this, _, cx| {
                    this.ask_to_delete(deleting.clone(), cx);
                },
            )
            .when_some(everywhere, |menu, everywhere| {
                menu.does(
                    Icon::Delete,
                    words::menu::delete_from_every_device(),
                    move |this, _, cx| {
                        this.ask_to_delete(everywhere.clone(), cx);
                    },
                )
            })
        })
}

pub(crate) fn syncs_with_other_devices(cx: &App) -> bool {
    let app = cx.global::<ResonateApp>();
    app.syncing.is_some() && app.synchronised.enabled
}

fn artists_are_favoured(this: &RootView, shift: Shift, artists: &[ArtistId], cx: &App) -> bool {
    let library = this.library.read(cx);
    let among = match shift {
        Shift::Listing(Listed::FavouriteArtists) => Rows::from(library.favourite_artists()),
        _ => library.artists(),
    };

    artists.iter().all(|artist| {
        among.iter().any(|held| {
            held.id == *artist
                && library.favours(Favoured::Artist(*artist), held.favourite.is_some())
        })
    })
}

fn albums_are_favoured(this: &RootView, shift: Shift, albums: &[AlbumId], cx: &App) -> bool {
    let library = this.library.read(cx);
    let shelf = library.favourite_albums();

    albums.iter().all(|album| {
        let stored = match shift {
            Shift::Listing(Listed::FavouriteAlbums) => shelf
                .iter()
                .find(|held| held.id == *album)
                .map(|held| held.favourite.is_some()),
            _ => library
                .album_of(*album)
                .map(|held| held.favourite.is_some()),
        };

        stored.is_some_and(|stored| library.favours(Favoured::Album(*album), stored))
    })
}

fn chosen_artists_menu(
    at: Point<Pixels>,
    shift: Shift,
    artists: Vec<ArtistId>,
    this: &RootView,
    cx: &App,
) -> Menu {
    let favoured = artists_are_favoured(this, shift, &artists, cx);
    let scopes: Vec<Selection> = artists.iter().copied().map(Selection::Artist).collect();
    let (play, shuffle, next, last, playlist) = (
        scopes.clone(),
        scopes.clone(),
        scopes.clone(),
        scopes.clone(),
        scopes,
    );

    Menu::at(at)
        .does(Icon::Play, words::menu::play(), move |this, window, cx| {
            this.plays_everything_in_each(play.clone(), Placement::Queued, true, window, cx);
        })
        .does(
            Icon::Shuffle,
            words::menu::shuffle(),
            move |this, window, cx| {
                this.shuffle_everything_in_each(shuffle.clone(), window, cx);
            },
        )
        .does(
            Icon::QueueNext,
            words::menu::play_next(),
            move |this, window, cx| {
                this.plays_everything_in_each(next.clone(), Placement::Next, false, window, cx);
            },
        )
        .does(
            Icon::QueueLast,
            words::menu::add_to_queue(),
            move |this, window, cx| {
                this.plays_everything_in_each(last.clone(), Placement::Queued, false, window, cx);
            },
        )
        .apart()
        .does(
            Icon::Plus,
            words::menu::add_to_playlist(),
            move |this, window, cx| {
                this.hold_scopes_for_a_playlist(playlist.clone(), window, cx);
            },
        )
        .does(
            if favoured {
                Icon::Favourited
            } else {
                Icon::Favourite
            },
            if favoured {
                words::menu::unfavour()
            } else {
                words::menu::favour()
            },
            move |this, _, cx| {
                this.library.update(cx, |library, cx| {
                    for artist in &artists {
                        library.favour(Favoured::Artist(*artist), !favoured, cx);
                    }
                });
            },
        )
}

pub(super) fn chosen_albums_menu(
    at: Point<Pixels>,
    shift: Shift,
    albums: Vec<AlbumId>,
    this: &RootView,
    cx: &App,
) -> Menu {
    let favoured = albums_are_favoured(this, shift, &albums, cx);
    let scopes: Vec<Selection> = albums.iter().copied().map(Selection::Album).collect();
    let (play, shuffle, next, last, playlist) = (
        scopes.clone(),
        scopes.clone(),
        scopes.clone(),
        scopes.clone(),
        scopes,
    );

    Menu::at(at)
        .does(Icon::Play, words::menu::play(), move |this, window, cx| {
            this.plays_everything_in_each(play.clone(), Placement::Queued, true, window, cx);
        })
        .does(
            Icon::Shuffle,
            words::menu::shuffle(),
            move |this, window, cx| {
                this.shuffle_everything_in_each(shuffle.clone(), window, cx);
            },
        )
        .does(
            Icon::QueueNext,
            words::menu::play_next(),
            move |this, window, cx| {
                this.plays_everything_in_each(next.clone(), Placement::Next, false, window, cx);
            },
        )
        .does(
            Icon::QueueLast,
            words::menu::add_to_queue(),
            move |this, window, cx| {
                this.plays_everything_in_each(last.clone(), Placement::Queued, false, window, cx);
            },
        )
        .apart()
        .does(
            Icon::Plus,
            words::menu::add_to_playlist(),
            move |this, window, cx| {
                this.hold_scopes_for_a_playlist(playlist.clone(), window, cx);
            },
        )
        .does(
            if favoured {
                Icon::Favourited
            } else {
                Icon::Favourite
            },
            if favoured {
                words::menu::unfavour()
            } else {
                words::menu::favour()
            },
            move |this, _, cx| {
                this.library.update(cx, |library, cx| {
                    for album in &albums {
                        library.favour(Favoured::Album(*album), !favoured, cx);
                    }
                });
            },
        )
}
