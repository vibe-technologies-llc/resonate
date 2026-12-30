use std::sync::Arc;

use gpui::{App, Context, SharedString, Task, Window};
use resonate_core::{MediaLocation, Span, TrackId};
use resonate_engine::{Command, Placement};
use resonate_library::{Cut, SavedQuery, Track};

use super::{RootView, listed, read_each, somewhere_in};
use crate::{
    Notice, ResonateApp, Selection,
    served::Serves,
    toast::{self},
    views::{
        playlists::Held,
        queue::took_out,
        reorder::{Chosen, Listed, Reach, Shift, Step},
    },
    words,
};

const SERVICES_APART: &str = ", ";

#[derive(Default)]
struct ServedOfAnArtist {
    songs: Vec<MediaLocation>,
    answered: Vec<String>,
    refused: Vec<String>,
}

fn served_of(services: &[Arc<dyn Serves>], artist: &str) -> ServedOfAnArtist {
    let mut served = ServedOfAnArtist::default();

    for serves in services {
        let service = serves.title().to_owned();

        match serves.search(artist) {
            Ok(found) => {
                served.songs = found
                    .songs
                    .into_iter()
                    .filter(|song| {
                        song.artists
                            .as_ref()
                            .is_some_and(|names| names.credits(artist))
                    })
                    .map(|song| song.location)
                    .collect();
                served.answered.push(service);
            }

            Err(error) => {
                tracing::warn!(%error, %service, "a service could not be asked for an artist's songs");
                served.refused.push(service);
            }
        }

        if !served.songs.is_empty() {
            break;
        }
    }
    served
}

fn nothing_served(served: &ServedOfAnArtist, artist: &str) -> Notice {
    match served.refused.is_empty() {
        true => Notice::Noted(
            words::browser::NoSongsServed {
                artist,
                services: served.answered.join(SERVICES_APART),
            }
            .said(),
        ),
        false => Notice::Trouble(words::better::could_not_ask(
            served.refused.join(SERVICES_APART),
        )),
    }
}

impl RootView {
    pub(super) fn move_reached_rows(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.something_stands_over_the_pane(cx) {
            return;
        }

        let Some((shift, held)) = self.movable(cx) else {
            return;
        };

        let Some(reach) = self.reach_in(shift, held, cx) else {
            return;
        };
        let chosen = reach.acted_on();
        let Some(to) = chosen
            .bounds()
            .and_then(|bounds| step.landing(bounds, held))
        else {
            return;
        };

        let landed = chosen.gathered_by(to, held);

        self.shift_chosen(shift, &chosen, to, cx);

        match (chosen.single(), landed) {
            (Some(rows), _) if rows == reach.rows() => {
                self.set_reach(Some(reach.stepped(step)), cx);
            }

            (Some(_), Some(landed)) => {
                self.set_reach(
                    Some(Reach::spanning(shift, landed.first(), landed.last())),
                    cx,
                );
            }

            _ => {}
        }

        self.typed_ahead
            .update(cx, |typed, _| typed.forget_the_jump());
        self.show_row(shift, to, cx);
        cx.notify();
    }

    pub(super) fn play_reached_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.press_the_menu(window, cx) || self.something_stands_over_the_pane(cx) {
            return;
        }

        let Some((shift, held)) = self.reachable(cx) else {
            return;
        };

        let Some(reach) = self.reach_in(shift, held, cx) else {
            return;
        };
        let chosen = self.choosable(shift, reach.selected(), cx);

        let row = if shift.chooses_apart() {
            chosen.first().unwrap_or(reach.row)
        } else {
            reach.rows().first()
        };

        if shift.plays_the_chosen_rows() && chosen.count() > 1 {
            self.play_the_chosen(shift, &chosen, window, cx);
            return;
        }

        self.play_reached_row(shift, row, window, cx);
    }

    pub(super) fn play_reached_row(
        &mut self,
        shift: Shift,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match shift {
            Shift::Queue => self.send_by_position(Command::JumpTo(row), cx),

            Shift::Playlist(playlist) => {
                let library = self.library.read(cx);
                let narrowed = library.narrowing().is_some();
                let entries = library.entries().to_vec();

                self.play_playlist(playlist, &entries, row, !narrowed, cx);
            }

            Shift::Listing(Listed::Tracks) => {
                if let Some(found) = self.library.read(cx).found_at(row) {
                    let zone = self.zone_acted_on(cx);

                    self.library
                        .update(cx, |library, cx| library.fetch_and_play(found, zone, cx));
                    return;
                }

                let Some((played, start)) = self.library.read(cx).played_from(row) else {
                    return;
                };

                self.play_the_listing_from(&played, start, window, cx);
            }

            Shift::Listing(Listed::Albums) => {
                let Some(album) = self.library.read(cx).albums().get(row).map(|held| held.id)
                else {
                    return;
                };

                self.opened(Selection::Album(album), cx);
            }

            Shift::Listing(Listed::Artists) => {
                let Some(artist) = self.library.read(cx).artists().get(row).map(|held| held.id)
                else {
                    return;
                };

                self.opened(Selection::Artist(artist), cx);
            }

            Shift::Listing(Listed::Playlists) => {
                let Some(playlist) = self
                    .library
                    .read(cx)
                    .playlists()
                    .get(row)
                    .map(|held| held.id)
                else {
                    return;
                };

                self.show_playlist(Some(playlist), cx);
            }

            Shift::Listing(Listed::Favourites) => {
                let tracks = self.library.read(cx).favourite_tracks();

                self.play(&tracks, row, cx);
            }

            Shift::Listing(Listed::FavouriteArtists) => {
                let Some(artist) = self
                    .library
                    .read(cx)
                    .favourite_artists()
                    .get(row)
                    .map(|held| held.id)
                else {
                    return;
                };

                self.opened(Selection::Artist(artist), cx);
            }

            Shift::Listing(Listed::FavouriteAlbums) => {
                let Some(album) = self
                    .library
                    .read(cx)
                    .favourite_albums()
                    .get(row)
                    .map(|held| held.id)
                else {
                    return;
                };

                self.opened(Selection::Album(album), cx);
            }

            Shift::Listing(Listed::Missing) => self.open_what_is_missing_at(row, cx),
            Shift::Listing(Listed::Top) => self.press_at_the_top(row, window, cx),

            Shift::Listing(Listed::Suggested) => {
                let Some(tracks) = self
                    .suggestions
                    .read(cx)
                    .opened()
                    .map(|opened| Arc::clone(&opened.tracks))
                else {
                    return;
                };

                self.play(&tracks, row, cx);
            }

            Shift::Listing(Listed::Offered) => {
                let Some(query) = self.offered_in_shelf_order(cx).into_iter().nth(row) else {
                    return;
                };

                self.open_offered(query, cx);
            }

            Shift::Listing(Listed::Heard) => self.open_what_was_heard_at(row, cx),
        }
    }

    pub(super) fn play_the_chosen(
        &mut self,
        shift: Shift,
        chosen: &Chosen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match shift {
            Shift::Listing(Listed::Albums | Listed::FavouriteAlbums) => {
                let albums = self.albums_chosen(shift, chosen, cx);

                self.plays_everything_in_each(
                    albums.into_iter().map(Selection::Album).collect(),
                    Placement::Queued,
                    true,
                    window,
                    cx,
                );
            }

            Shift::Listing(Listed::Artists | Listed::FavouriteArtists) => {
                let artists = self.artists_chosen(shift, chosen, cx);

                self.plays_everything_in_each(
                    artists.into_iter().map(Selection::Artist).collect(),
                    Placement::Queued,
                    true,
                    window,
                    cx,
                );
            }

            Shift::Listing(Listed::Playlists) => {
                let playlists = self.library.read(cx).playlists_at(chosen.rows());

                self.queue_the_playlists(playlists, Placement::Queued, true, cx);
            }

            _ => {
                let tracks = self.tracks_chosen(shift, chosen, cx);

                self.play(&tracks, 0, cx);
            }
        }
    }

    pub(crate) fn drop_queue_runs(&mut self, runs: Vec<Span>, cx: &mut Context<Self>) {
        let queued = self.player.read(cx).queue();
        let kept = self
            .queue
            .update(cx, |queue, _| queue.keeping_all(&queued, &runs));

        self.set_reach(
            Reach::after_dropping_runs(Shift::Queue, &runs, queued.len()),
            cx,
        );
        self.typed_ahead
            .update(cx, |typed, _| typed.forget_the_jump());

        self.send_by_position(Command::RemoveAll(runs), cx);

        if let Some(kept) = kept {
            toast::tell(took_out(kept), cx);
        }

        cx.notify();
    }

    pub(crate) fn drop_chosen(&mut self, shift: Shift, chosen: &Chosen, cx: &mut Context<Self>) {
        if let Some(rows) = chosen.single() {
            self.drop_rows(shift, rows, cx);
            return;
        }

        match shift {
            Shift::Queue => self.drop_queue_runs(chosen.runs().to_vec(), cx),

            Shift::Playlist(playlist) => {
                let held = self.library.read(cx).entries().len();
                let runs = chosen.runs().to_vec();

                self.set_reach(Reach::after_dropping_runs(shift, &runs, held), cx);
                self.typed_ahead
                    .update(cx, |typed, _| typed.forget_the_jump());
                self.library.update(cx, |library, cx| {
                    let drawn = library.playlist_as_drawn();

                    library.remove_runs_from_playlist(playlist, runs, drawn, cx);
                });
                cx.notify();
            }

            Shift::Listing(_) => {}
        }
    }

    pub(crate) fn drop_rows(&mut self, shift: Shift, rows: Span, cx: &mut Context<Self>) {
        let held = match shift {
            Shift::Queue => {
                self.drop_queue_runs(vec![rows], cx);
                return;
            }

            Shift::Playlist(playlist) => {
                let held = self.library.read(cx).entries().len();

                self.library.update(cx, |library, cx| {
                    let drawn = library.playlist_as_drawn();

                    library.remove_from_playlist(playlist, rows, drawn, cx);
                });
                held
            }

            Shift::Listing(_) => return,
        };

        self.set_reach(Reach::after_dropping(shift, rows, held), cx);
        self.typed_ahead
            .update(cx, |typed, _| typed.forget_the_jump());
        cx.notify();
    }

    pub(super) fn gathers(&self, reading: Task<()>, cx: &mut App) {
        self.gathering
            .update(cx, |gathering, _| gathering.reads(reading));
    }

    pub(crate) fn with_everything_listed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Arc<[Track]>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (library, asked) = self.library.read(cx).listing_whole();
        let drawn = self.library.read(cx).as_drawn();
        let zone = self.zone_acted_on(cx);

        let reading = cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { library.tracks(&asked) })
                .await;

            let outcome = this.update_in(cx, |this, window, cx| match read {
                Ok(listing) => this.act_on_the_zone(zone, cx, |this, cx| {
                    then(this, drawn.ordered(listing.into()), window, cx);
                }),

                Err(error) => {
                    tracing::error!(%error, "the whole listing could not be read");
                    toast::tell(
                        toast::could_not(words::root::read_that_listing(), &error),
                        cx,
                    );
                }
            });
            let _ = outcome;
        });

        self.gathers(reading, cx);
    }

    pub(crate) fn play_from_the_services(
        &mut self,
        artist: SharedString,
        shuffled: bool,
        cx: &mut Context<Self>,
    ) {
        let app = cx.global::<ResonateApp>();
        let mut services = app.serving.opened(&app.online);

        services.retain(|serves| serves.plays_songs());

        if services.is_empty() {
            self.report(
                Notice::Noted(words::browser::no_service_to_play_from(&*artist)),
                cx,
            );
            return;
        }

        self.report(
            Notice::Noted(words::browser::looking_for_songs_by(&*artist)),
            cx,
        );

        let zone = self.zone_acted_on(cx);
        let sought = artist.clone();
        let asking = cx
            .background_executor()
            .spawn(async move { served_of(&services, &sought) });

        let reading = cx.spawn(async move |this, cx| {
            let served = asking.await;
            let outcome = this.update(cx, |this, cx| {
                if served.songs.is_empty() {
                    this.report(nothing_served(&served, &artist), cx);
                    return;
                }

                this.act_on_the_zone(zone, cx, |this, cx| {
                    let start_at = match shuffled {
                        true => somewhere_in(served.songs.len()),
                        false => 0,
                    };

                    this.play_served(served.songs, start_at, cx);

                    if shuffled {
                        this.send(Command::SetShuffle(true), cx);
                    }
                });
            });
            let _ = outcome;
        });

        self.gathers(reading, cx);
    }

    pub(super) fn with_the_whole_library(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Arc<[Track]>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (library, asked) = self.library.read(cx).whole_library();
        let zone = self.zone_acted_on(cx);

        let reading = cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { library.tracks(&asked) })
                .await;

            let outcome = this.update_in(cx, |this, window, cx| match read {
                Ok(tracks) => {
                    this.act_on_the_zone(zone, cx, |this, cx| {
                        then(this, tracks.into(), window, cx)
                    });
                }

                Err(error) => {
                    tracing::error!(%error, "the whole library could not be read");
                    toast::tell(
                        toast::could_not(words::root::read_the_library(), &error),
                        cx,
                    );
                }
            });
            let _ = outcome;
        });

        self.gathers(reading, cx);
    }

    pub(crate) fn play_the_listing_from(
        &mut self,
        held: &[Track],
        start: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pressed = held.get(start).map(|track| track.id);
        let shuffled = self.player.read(cx).state().shuffle;

        if shuffled && self.library.read(cx).is_searching_the_whole_library() {
            self.with_the_whole_library(window, cx, move |this, library, window, cx| {
                let found = pressed
                    .and_then(|pressed| library.iter().position(|track| track.id == pressed));
                match found {
                    Some(start) => this.play(&library, start, cx),
                    None => this.play_from_the_listing_read_whole(pressed, start, window, cx),
                }
            });
            return;
        }

        if self.library.read(cx).is_the_whole_listing(held) {
            self.play(held, start, cx);
            return;
        }

        self.play_from_the_listing_read_whole(pressed, start, window, cx);
    }

    pub(super) fn play_from_the_listing_read_whole(
        &mut self,
        pressed: Option<TrackId>,
        start: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.with_everything_listed(window, cx, move |this, listing, _, cx| {
            let found = match pressed {
                Some(pressed) => listing.iter().position(|track| track.id == pressed),
                None => (start < listing.len()).then_some(start),
            };
            let Some(start) = found else {
                tracing::warn!(
                    ?pressed,
                    start,
                    "the row pressed is not in the listing read whole"
                );
                return;
            };

            this.play(&listing, start, cx);
        });
    }

    pub(crate) fn with_the_rows_of(
        &mut self,
        query: &SavedQuery,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Arc<[Track]>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (library, asked) = self.library.read(cx).rows_of(query);
        let zone = self.zone_acted_on(cx);

        let reading = cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { library.tracks(&asked) })
                .await;

            let outcome = this.update_in(cx, |this, window, cx| match read {
                Ok(rows) => {
                    this.act_on_the_zone(zone, cx, |this, cx| then(this, rows.into(), window, cx))
                }

                Err(error) => {
                    tracing::error!(%error, "a suggestion's rows could not be read");
                    toast::tell(
                        toast::could_not(words::root::read_that_suggestion(), &error),
                        cx,
                    );
                }
            });
            let _ = outcome;
        });

        self.gathers(reading, cx);
    }

    pub(crate) fn plays_everything_in(
        &mut self,
        scoped: Selection,
        at: Placement,
        now: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.plays_everything_in_each(vec![scoped], at, now, window, cx);
    }

    pub(crate) fn plays_everything_in_each(
        &mut self,
        scopes: Vec<Selection>,
        at: Placement,
        now: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.read(cx).catalog();
        let zone = self.zone_acted_on(cx);

        let reading = cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { read_each(&library, scopes) })
                .await;

            let outcome = this.update(cx, |this, cx| match read {
                Ok(listing) => this.act_on_the_zone(zone, cx, |this, cx| match now {
                    true => this.play(&listing, 0, cx),
                    false => this.queue(&listed(&listing), at, cx),
                }),

                Err(error) => {
                    tracing::error!(%error, "a scoped listing could not be read");
                    toast::tell(
                        toast::could_not(words::root::read_those_tracks(), &error),
                        cx,
                    );
                }
            });
            let _ = outcome;
        });

        self.gathers(reading, cx);
    }

    pub(crate) fn shuffle_everything_in(
        &mut self,
        scoped: Selection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shuffle_everything_in_each(vec![scoped], window, cx);
    }

    pub(crate) fn shuffle_everything_in_each(
        &mut self,
        scopes: Vec<Selection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.read(cx).catalog();
        let zone = self.zone_acted_on(cx);

        let reading = cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { read_each(&library, scopes) })
                .await;

            let outcome = this.update(cx, |this, cx| match read {
                Ok(listing) => {
                    this.act_on_the_zone(zone, cx, |this, cx| this.play_shuffled(&listing, cx))
                }

                Err(error) => {
                    tracing::error!(%error, "a scoped listing could not be read");
                    toast::tell(
                        toast::could_not(words::root::read_those_tracks(), &error),
                        cx,
                    );
                }
            });
            let _ = outcome;
        });

        self.gathers(reading, cx);
    }

    pub(crate) fn hold_scopes_for_a_playlist(
        &mut self,
        scopes: Vec<Selection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.read(cx).catalog();

        let reading = cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { read_each(&library, scopes) })
                .await;

            let outcome = this.update_in(cx, |this, window, cx| match read {
                Ok(listing) => {
                    let cuts: Arc<[Cut]> = listing.iter().map(Cut::of).collect();

                    this.hold_for_a_playlist(Held::of(cuts), window, cx);
                }

                Err(error) => {
                    tracing::error!(%error, "a scoped listing could not be read");
                    toast::tell(
                        toast::could_not(words::root::read_those_tracks(), &error),
                        cx,
                    );
                }
            });
            let _ = outcome;
        });

        self.gathers(reading, cx);
    }
}
