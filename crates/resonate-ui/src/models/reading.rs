use std::{
    mem,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{Context, Task};
use resonate_core::AlbumId;
use resonate_engine::QueueItem;
use resonate_library::{Measured, Search, Sung, Track};

use super::{
    ALBUMS_HELD, AroundTheRows, Asked, Browsed, COVERS_WARMED, Forget, Grew, Grown, Held,
    LibraryModel, Loaded, PageRead, Reached, Selection, Shelves, ShortOf, Wanted, WantsRead,
    arranged::{Named, queued_rows},
    pictures::{AtSide, Drawn, picture_bytes, renewed},
    watched::{drawn_cover, grew, load, page_read, picture_or_trouble, rows_renewed},
};
use crate::{drawing::Drawer, held::Rows, recent::Recent, toast, words};

impl LibraryModel {
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.forget_what_the_catalog_may_have_changed();
        self.name_what_is_held_again(cx);
        self.read_the_versions_chosen(cx);
        self.read_explored_queued(cx);
        self.read(Wanted::Everything, cx);
    }

    fn forget_albums_the_catalog_moved_under(&mut self) {
        let now = self.library.rows_stamp();

        if !self
            .naming
            .read_albums_at
            .is_some_and(|held| held.still_holds_at(now))
        {
            self.naming.read_albums = Recent::new(ALBUMS_HELD);
        }

        self.naming.read_albums_at = Some(now);
    }

    fn forget_what_the_catalog_may_have_changed(&mut self) {
        self.pictures.covers.forget_where(Option::is_none);
        self.pictures.portraits.forget_where(Option::is_none);
        self.naming.read_albums.forget_where(|_| true);
        self.feeling.forget();
    }

    fn name_what_is_held_again(&mut self, cx: &mut Context<Self>) {
        let held: Vec<(QueueItem, Option<Track>)> = self
            .naming
            .named
            .entries()
            .map(|(id, named)| {
                let item = QueueItem {
                    id: *id,
                    location: named.location.clone(),
                    span: named.span,
                };
                (item, named.track.clone())
            })
            .collect();

        if held.is_empty() {
            return;
        }

        let library = Arc::clone(&self.library);

        self.naming._again = cx.spawn(async move |this, cx| {
            let (held, read) = cx
                .background_executor()
                .spawn(async move {
                    let items: Vec<QueueItem> = held.iter().map(|(item, _)| item.clone()).collect();
                    let read = queued_rows(&library, &items);
                    (held, read)
                })
                .await;

            let landed = this.update(cx, |this, cx| {
                let mut changed = false;

                for ((item, before), track) in held.into_iter().zip(read) {
                    let standing = this
                        .naming
                        .named
                        .peek(&item.id)
                        .is_some_and(|now| now.names(&item) && now.track == before);

                    if standing && track != before {
                        this.naming.named.insert(
                            item.id,
                            Named {
                                location: item.location,
                                span: item.span,
                                track,
                            },
                        );
                        changed = true;
                    }
                }

                if changed {
                    this.revision = this.revision.wrapping_add(1);
                    cx.notify();
                }
            });
            let _ = landed;
        });
    }

    pub fn reload_playlists(&mut self, cx: &mut Context<Self>) {
        self.read(Wanted::ThePlaylists, cx);
    }

    pub(super) fn read(&mut self, wanted: Wanted, cx: &mut Context<Self>) {
        self.read_after(Duration::ZERO, wanted, cx);
    }

    pub(super) fn asked(&self) -> Asked {
        let (album, artist) = match self.selection {
            Selection::Everything => (None, None),
            Selection::Album(album) => (Some(album), None),
            Selection::Artist(artist) => (None, Some(artist)),
        };
        Asked {
            text: (!self.query.is_empty()).then(|| self.query.clone()),
            meant: None,
            as_typed: self.outreach.as_typed,
            album,
            artist,
            narrows_the_scope: self.typed_on_the_scope,
            opened: self.shelf.opened,
            order: self.shelf.order,
            reading: self.shelf.reading,
            sorting: self.sorting,
            reach: self.browse.reach,
            held: match self.browse.page_moved {
                true => Held::default(),
                false => Held {
                    albums: self.browse.albums.len(),
                    artists: self.browse.artists.len(),
                    tracks: Reached::of(&self.browse.tracks),
                    scoped: Reached::of(&self.browse.scoped),
                },
            },
            window: self.window,
            heard: self.hearing.shown,
        }
    }

    pub(super) fn read_after(
        &mut self,
        settling: Duration,
        wanted: Wanted,
        cx: &mut Context<Self>,
    ) {
        let wanted = self
            .in_flight
            .map_or(wanted, |reading| reading.with(wanted));

        self.in_flight = Some(wanted);

        let library = Arc::clone(&self.library);
        let asked = self.asked();
        let asked_for = self.query.clone();
        let read_ahead = self.first_read.take().filter(|first| {
            wanted == Wanted::Everything && settling.is_zero() && first.asked == asked
        });

        if let Some(first) = read_ahead.as_ref()
            && let Ok(read) = first.read.try_recv()
        {
            self.in_flight = None;
            self.landed(read, asked_for, cx);
            return;
        }

        self._load = cx.spawn(async move |this, cx| {
            if !settling.is_zero() {
                cx.background_executor().timer(settling).await;
            }

            let loaded = cx
                .background_executor()
                .spawn(async move {
                    read_ahead
                        .and_then(|first| first.read.recv().ok())
                        .unwrap_or_else(|| load(&library, asked, wanted))
                })
                .await;

            let outcome = this.update(cx, |this, cx| {
                this.in_flight = None;
                this.landed(loaded, asked_for, cx);
            });
            let _ = outcome;
        });
    }

    pub(super) fn landed(
        &mut self,
        loaded: resonate_library::Result<Loaded>,
        asked_for: String,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(loaded) => {
                self.unreadable = false;

                if loaded.browsed.is_some() {
                    self.listed_for = asked_for;
                }

                let shelved = loaded.shelves.is_some();
                let gone = loaded
                    .browsed
                    .as_ref()
                    .and_then(|browsed| browsed.page.gone);

                if self.take(loaded) == Grew::Moved {
                    self.read(Wanted::ThePage, cx);
                }

                for (written, favourite) in mem::take(&mut self.favours.written) {
                    if self.favours.favoured.get(&written) == Some(&favourite) {
                        self.favours.favoured.remove(&written);
                    }
                }

                if gone == Some(self.selection) {
                    self.select(Selection::Everything, cx);
                }

                self.take_down_what_moved();
                self.warm_the_covers(cx);

                if shelved {
                    self.let_what_landed_leave(cx);
                    self.ask_when_due(cx);
                    self.read_the_files_again(cx);
                }
            }

            Err(error) => {
                tracing::error!(%error, "the library could not be read");
                self.unreadable = true;

                if self.listed_for != asked_for {
                    self.forget_the_listing();
                    self.listed_for = asked_for;
                }

                toast::tell(
                    toast::could_not(words::models::read_the_library(), &error),
                    cx,
                );
            }
        }

        cx.notify();
    }

    pub(super) fn take(&mut self, loaded: Loaded) -> Grew {
        self.revision = self.revision.wrapping_add(1);
        self.forget_albums_the_catalog_moved_under();

        if let Some(shelves) = loaded.shelves {
            self.take_the_shelves(shelves);
        }

        if loaded.browsed.is_some() || loaded.grown.is_some() {
            self.search = Search::read(
                loaded
                    .meant
                    .as_ref()
                    .map_or(self.query.as_str(), |meant| meant.searched.as_str()),
            );
            self.outreach.meant = loaded.meant;
        }

        if let Some(browsed) = loaded.browsed {
            self.browse.page_moved = false;
            self.take_the_listing(browsed);
            return Grew::Renewed;
        }

        let Some(grown) = loaded.grown else {
            return Grew::Same;
        };
        let grew = self.take_the_growth(grown);

        match grew {
            Grew::Same => {}
            Grew::Moved => self.browse.page_moved = true,

            Grew::Renewed => {
                self.index_the_favourites();
                self.restate_the_listing();
                self.ask_about_what_is_drawn();
            }
        }
        grew
    }

    fn take_the_wants(&mut self, wants: WantsRead) {
        self.wishes.wanted = wants.wanted;
        self.outreach.next_try = wants.next_try;

        if !mem::replace(&mut self.delivered.restored, true) {
            self.delivered.downloads.restored(wants.unfinished);
        }

        self.delivered.downloads.followed(&wants.standings);

        if let Some(landed) = self
            .delivered
            .downloads
            .landed_to_play(&wants.standings, Instant::now())
        {
            self.arrived = Some(landed);
        }

        self.wishes.standings = wants.standings;
    }

    fn take_the_shelves(&mut self, shelves: Shelves) {
        if let Some(wants) = shelves.wants {
            self.take_the_wants(wants);
        }

        self.landed.short_of = Some(ShortOf {
            tracks: shelves.missing_tracks,
            releases: shelves.unheld_releases,
            missing: shelves.missing,
            dismissed: shelves.dismissed,
        });
        renewed(&mut self.shelf.playlists, shelves.playlists);
        renewed(&mut self.shelf.lists, shelves.lists);
        self.shelf.pictured = shelves.pictured;
        renewed(&mut self.shelf.pinned, shelves.pinned);
        self.shelf.held = shelves.held;
        renewed(&mut self.shelf.entries, shelves.entries);

        if self.shelf.held.is_none() {
            self.shelf.opened = None;
        }
    }

    fn take_the_growth(&mut self, grown: Grown) -> Grew {
        let Grown { from, page } = grown;

        let albums = grew(&mut self.browse.albums, from.albums, page.albums);

        if albums == Grew::Renewed {
            self.index_the_albums();
        }

        let grew = albums
            .and(grew(&mut self.browse.artists, from.artists, page.artists))
            .and(grew(&mut self.browse.tracks, from.tracks.rows, page.tracks))
            .and(grew(&mut self.browse.scoped, from.scoped.rows, page.scoped));

        if from == Held::default() {
            self.browse.page_moved = false;
        }
        grew
    }

    fn forget_the_listing(&mut self) {
        self.browse.albums = Rows::default();
        self.browse.artists = Rows::default();
        self.browse.tracks = Rows::default();
        self.browse.scoped = Rows::default();
        self.browse.albums_counted = 0;
        self.browse.artists_counted = 0;
        self.browse.tracks_measured = Measured::default();
        self.browse.scoped_measured = Measured::default();
        self.index_the_albums();
        self.restate_the_listing();
    }

    pub(super) fn open_the_page(&mut self, cx: &mut Context<Self>) {
        let library = Arc::clone(&self.library);
        let asked = self.asked();
        let opened = self.selection;

        self.opening = Some(cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { page_read(&library, &asked) })
                .await;

            let landed = this.update(cx, |this, cx| {
                this.opening = None;

                if this.selection != opened {
                    return;
                }
                match read {
                    Ok(page) => this.page_landed(page, cx),

                    Err(error) => {
                        tracing::warn!(%error, "a page could not be read on its own");
                        this.read(Wanted::TheSearch, cx);
                    }
                }
            });
            let _ = landed;
        }));
    }

    fn page_landed(&mut self, page: PageRead, cx: &mut Context<Self>) {
        let gone = page.gone;

        self.revision = self.revision.wrapping_add(1);
        self.forget_albums_the_catalog_moved_under();
        self.take_the_page(page, None, None);
        self.index_the_favourites();
        self.restate_the_listing();
        self.ask_about_what_is_drawn();

        if gone == Some(self.selection) {
            self.select(Selection::Everything, cx);
        }

        cx.notify();
    }

    fn take_the_page(&mut self, page: PageRead, sung: Option<Sung>, instead: Option<String>) {
        rows_renewed(&mut self.browse.scoped, page.rows);
        self.browse.scoped_measured = page.measured;
        renewed(&mut self.unheld.songs, page.songs_not_held);
        renewed(&mut self.unheld.albums, page.albums_not_held);
        renewed(&mut self.detail.release_tracks, page.release_tracks);
        self.detail.release = page.release;
        self.detail.album = page.album;
        self.landed.around = Some(AroundTheRows {
            artist: page.artist,
            records: page.artist_albums.into(),
            top_tracks: page.artist_top_tracks.into(),
            similar: page.similar_artists.into(),
            totals: page.artist_totals,
            sung,
            instead,
        });
    }

    pub(crate) fn panes_shown(&mut self, statistics: bool, albums: bool, cx: &mut Context<Self>) {
        self.statistics_shown(statistics, cx);
        self.albums_shown(albums, cx);
    }

    pub(crate) fn statistics_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.hearing.shown = shown;

        if shown && self.hearing.owed {
            self.read(Wanted::Everything, cx);
        }
    }

    pub(crate) fn albums_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.pictures.albums_shown = shown;
        if shown {
            self.warm_the_covers(cx);
        } else {
            #[cfg(any(test, feature = "lab"))]
            {
                self.pictures.warming = false;
            }

            self._warming = Task::ready(());
        }
    }

    fn take_the_listing(&mut self, browsed: Browsed) {
        self.opening = None;

        if rows_renewed(&mut self.browse.albums, browsed.albums) {
            self.index_the_albums();
        }

        rows_renewed(&mut self.browse.artists, browsed.artists);
        rows_renewed(&mut self.browse.tracks, browsed.tracks);
        renewed(&mut self.favours.albums, browsed.favourite_albums);
        renewed(&mut self.favours.artists, browsed.favourite_artists);
        renewed(&mut self.favours.tracks, browsed.favourite_tracks);

        if let Some(standing) = browsed.standing {
            self.landed.counted = Some(standing.counted);
            self.hearing.owed = standing.heard.is_none();

            if let Some(heard) = standing.heard {
                self.landed.heard = Some(heard);
            }

            self.landed.offered = Some(standing.suggestions);
            self.landed.heard_last = Some(standing.heard_last);
            self.landed.fresh = Some(standing.new_releases);
            self.roots = standing.roots;

            if self.hidden.as_ref() != &standing.hidden {
                self.hidden = Arc::new(standing.hidden);
            }
        }

        renewed(&mut self.unheld.kept_songs, browsed.kept_songs);
        renewed(&mut self.unheld.kept_albums, browsed.kept_albums);
        self.unheld.kept_for = browsed.kept_for;
        self.browse.albums_counted = browsed.albums_counted;
        self.browse.artists_counted = browsed.artists_counted;
        self.browse.tracks_measured = browsed.tracks_measured;
        self.take_the_page(browsed.page, browsed.sung, browsed.instead);
        self.index_the_favourites();
        self.restate_the_listing();
        self.ask_about_what_is_drawn();
    }

    fn index_the_albums(&mut self) {
        self.browse.album_at.clear();

        for (at, album) in self.browse.albums.iter().enumerate() {
            self.browse.album_at.insert(album.id, at);
        }
    }

    fn index_the_favourites(&mut self) {
        self.favours.album_ids.clear();
        self.favours.artist_ids.clear();

        for album in self
            .detail
            .album
            .iter()
            .chain(self.browse.albums.iter())
            .chain(self.favours.albums.iter())
            .filter(|album| album.favourite.is_some())
        {
            self.favours.album_ids.insert(album.id);
        }

        for artist in self
            .browse
            .artists
            .iter()
            .chain(self.favours.artists.iter())
            .filter(|artist| artist.favourite.is_some())
        {
            self.favours.artist_ids.insert(artist.id);
        }
    }

    fn warm_the_covers(&mut self, cx: &mut Context<Self>) {
        if self.warmed || !self.pictures.albums_shown {
            return;
        }

        let wanted: Vec<AlbumId> = self
            .browse
            .albums
            .iter()
            .filter(|album| album.has_cover_art)
            .map(|album| album.id)
            .take(COVERS_WARMED)
            .collect();

        if wanted.is_empty() {
            return;
        }

        let library = Arc::clone(&self.library);

        #[cfg(any(test, feature = "lab"))]
        {
            self.pictures.warming = true;
        }

        self._warming = cx.spawn(async move |this, cx| {
            for id in wanted {
                let Ok(sized) = this.update(cx, |this, _| {
                    let sized = AtSide {
                        key: id,
                        side: Drawn::InAGrid.side(this.pictures.scale),
                    };
                    (this.pictures.albums_shown
                        && !this.pictures.covers.holds(&sized)
                        && !this.pictures.decoding.holds(&sized))
                    .then_some(sized)
                }) else {
                    return;
                };
                let Some(sized) = sized else {
                    continue;
                };

                let reading = Arc::clone(&library);
                let side = sized.side;

                let Ok(drawing) = this.update(cx, |_, cx| {
                    cx.global::<Drawer>()
                        .draw(move || drawn_cover(&reading, id, side))
                }) else {
                    return;
                };
                let read = drawing.await;

                let landed = this.update(cx, |this, cx| {
                    let decoded = picture_or_trouble(read, words::models::read_a_cover(), cx);
                    let bytes = picture_bytes(&decoded);

                    this.pictures
                        .covers
                        .insert_sized(sized, decoded, bytes)
                        .forget(cx);

                    if this.pictures.albums_shown {
                        cx.notify();
                    }
                });

                if landed.is_err() {
                    return;
                }
            }

            let _ = this.update(cx, |this, _| {
                #[cfg(any(test, feature = "lab"))]
                {
                    this.pictures.warming = false;
                }

                if this.pictures.albums_shown {
                    this.warmed = true;
                }
            });
        });
    }
}
