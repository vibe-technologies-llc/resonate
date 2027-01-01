use std::{borrow::Cow, sync::Arc, time::Duration};

use ahash::AHashSet;
use gpui::{Context, Task};
use resonate_library::{
    AlbumFound, AlbumNotHeld, ArtistFound, Found, Library, Offers, SearchAnswer, SearchOrder,
    SearchSource, SearchStanding, SearchStep, SearchWalk, Searchers, SongsAsked,
    albums_still_answering, artists_still_answering, folded_letters, songs_asked, still_answering,
};
use resonate_providers::{Providers, Role};

use super::{
    ANSWERS_HELD, Answered, Beyond, LibraryModel, ListedRow, Selection, Wanted,
    arranged::{
        Reaching, album_rows, albums_kept_before_the_rest, beyond_the_listing, elsewhere_standing,
        kept_before_the_rest, songs_of_the_artist_shown,
    },
};
use crate::{ResonateApp, downloads::Download, recent::Recent, settings::Asking, views::Pane};

struct Weighed {
    found: Arc<[Found]>,
    artists: Arc<[ArtistFound]>,
    albums: Arc<[AlbumFound]>,
    offers: Offers,
}

impl Weighed {
    fn against(library: &Library, answer: SearchAnswer, browsed: bool, text: &str) -> Self {
        let SearchAnswer {
            songs,
            albums,
            artists,
            offers,
        } = answer;
        let offers = match browsed {
            true => offers,
            false => offers.songs_alone(),
        };

        Self {
            artists: weighed(library.unheld_artists_among(&artists, &songs, text)).into(),
            albums: weighed(library.unheld_albums_among(&albums, text)).into(),
            found: weighed(library.unheld_among(songs.to_vec(), songs_asked(text).as_ref())).into(),
            offers: weighed(library.offers_not_held(offers)),
        }
    }
}

fn weighed<T: Default>(read: resonate_library::Result<T>) -> T {
    read.inspect_err(|error| {
        tracing::warn!(%error, "what was found elsewhere could not be weighed against the catalog");
    })
    .unwrap_or_default()
}

impl LibraryModel {
    pub(super) fn restate_the_listing(&mut self) {
        self.restate_what_was_found();

        let listing = self.listing();

        self.browse.rows = match self.selection {
            Selection::Album(_) => album_rows(
                &listing.whole(),
                &self.detail.release_tracks,
                self.arranging(),
            )
            .into(),
            Selection::Artist(_) => beyond_the_listing(Reaching {
                held: listing.len(),
                whole: listing.len() as u64 >= u64::from(self.browse.scoped_measured.rows),
                found: self.unheld.shown.len(),
                offered: 0,
            })
            .into(),
            Selection::Everything => beyond_the_listing(Reaching {
                held: listing.len(),
                whole: listing.len() as u64 >= u64::from(self.browse.tracks_measured.rows),
                found: self.searched_found(),
                offered: self.offered().songs.len(),
            })
            .into(),
        };
    }

    fn searched_found(&self) -> usize {
        match self.query.is_empty() {
            true => 0,
            false => self.unheld.shown.len(),
        }
    }

    pub fn elsewhere(&self) -> Option<Beyond> {
        if self.selection != Selection::Everything || self.query.is_empty() {
            return None;
        }

        elsewhere_standing(
            self.unheld.shown.len() + self.unheld.offered.songs.len(),
            self.is_asking_elsewhere(),
            self.is_unreached(),
        )
    }

    fn restate_what_was_found(&mut self) {
        self.unheld.offered = self.offers_here();
        self.unheld.albums_shown =
            albums_kept_before_the_rest(&self.kept_albums_here(), &self.albums_found_here()).into();
        self.unheld.shown = match self.selection {
            Selection::Everything => {
                kept_before_the_rest(&self.kept_here(), self.found_elsewhere_here())
                    .into_iter()
                    .filter(|found| !self.is_listed_as_held(found))
                    .collect()
            }

            Selection::Artist(_) => {
                songs_of_the_artist_shown(&self.unheld.songs, self.page_narrowed_by())
            }

            Selection::Album(_) => Arc::default(),
        };
    }

    fn offers_here(&self) -> Offers {
        if self.selection != Selection::Everything || self.query.is_empty() {
            return Offers::default();
        }

        let offers = match self.unheld.found_for.as_deref() {
            Some(asked) if asked == self.query => &self.unheld.offers,
            Some(_) | None if self.is_asking_elsewhere() => &self.unheld.offers_narrowed,
            Some(_) | None => return Offers::default(),
        };
        let held: AHashSet<(String, String)> = match offers.songs.is_empty() {
            true => AHashSet::new(),

            false => self
                .browse
                .tracks
                .iter()
                .filter_map(|track| {
                    let artist = track.artist.as_deref()?;
                    Some((folded_letters(&track.title), folded_letters(artist)))
                })
                .collect(),
        };

        let songs = offers.songs.iter().filter(|offer| {
            let title = folded_letters(&offer.song.title);
            let artists = offer.song.artists.as_ref();

            !artists.is_some_and(|artists| {
                [artists.joined(), artists.lead().to_owned()]
                    .iter()
                    .any(|artist| held.contains(&(title.clone(), folded_letters(artist))))
            })
        });

        Offers {
            songs: songs.cloned().collect(),
            albums: Arc::clone(&offers.albums),
            artists: Arc::clone(&offers.artists),
        }
    }

    pub fn offered(&self) -> &Offers {
        &self.unheld.offered
    }

    fn is_listed_as_held(&self, found: &Found) -> bool {
        let Some(held) = self
            .delivered
            .downloads
            .of(&found.recording)
            .and_then(Download::want)
            .and_then(|want| self.wishes.standings.get(&want))
            .and_then(|standing| standing.held())
        else {
            return false;
        };
        self.browse.tracks.iter().any(|track| track.id == held)
    }

    fn is_kept_shown(&self) -> bool {
        self.can_enrich() && !self.query.is_empty() && self.musicbrainz_answers()
    }

    fn kept_here(&self) -> Cow<'_, [Found]> {
        match self.unheld.kept_for.as_deref() {
            Some(_) if !self.is_kept_shown() => Cow::Borrowed(&[]),
            Some(asked) if asked == self.query => Cow::Borrowed(&self.unheld.kept_songs),
            Some(_) => Cow::Owned(still_answering(&self.unheld.kept_songs, &self.query)),
            None => Cow::Borrowed(&[]),
        }
    }

    fn kept_albums_here(&self) -> Cow<'_, [AlbumFound]> {
        match self.unheld.kept_for.as_deref() {
            Some(_) if !self.is_kept_shown() => Cow::Borrowed(&[]),
            Some(asked) if asked == self.query => Cow::Borrowed(&self.unheld.kept_albums),
            Some(_) => Cow::Owned(albums_still_answering(
                &self.unheld.kept_albums,
                &self.query,
            )),
            None => Cow::Borrowed(&[]),
        }
    }

    fn albums_found_here(&self) -> Cow<'_, [AlbumFound]> {
        match self.unheld.found_for.as_deref() {
            _ if self.query.is_empty() => Cow::Borrowed(&[]),
            Some(asked) if asked == self.query => Cow::Borrowed(&self.unheld.albums_found),
            Some(_) | None if self.is_asking_elsewhere() => Cow::Owned(albums_still_answering(
                &self.unheld.albums_found,
                &self.query,
            )),
            Some(_) | None => Cow::Borrowed(&[]),
        }
    }

    fn found_elsewhere_here(&self) -> &[Found] {
        match self.unheld.found_for.as_deref() {
            Some(asked) if !self.query.is_empty() && asked == self.query => &self.unheld.found,
            Some(_) | None if self.is_asking_elsewhere() => &self.unheld.narrowed,
            Some(_) | None => &[],
        }
    }

    pub fn albums_not_held(&self) -> Arc<[AlbumNotHeld]> {
        Arc::clone(&self.unheld.albums)
    }

    pub fn is_asking_elsewhere(&self) -> bool {
        !self.query.is_empty() && self.outreach.asking.as_deref() == Some(self.query.as_str())
    }

    fn is_unreached(&self) -> bool {
        !self.query.is_empty()
            && !self.is_asking_elsewhere()
            && self.outreach.unreached_for.as_deref() == Some(self.query.as_str())
    }

    pub fn found(&self) -> Arc<[Found]> {
        Arc::clone(&self.unheld.shown)
    }

    pub fn artists_found(&self) -> Arc<[ArtistFound]> {
        if self.selection != Selection::Everything || self.query.is_empty() {
            return Arc::default();
        }
        match self.unheld.found_for.as_deref() {
            Some(asked) if asked == self.query => Arc::clone(&self.unheld.artists_found),

            Some(_) | None if self.is_asking_elsewhere() => {
                artists_still_answering(&self.unheld.artists_found, &self.query).into()
            }

            Some(_) | None => Arc::default(),
        }
    }

    pub fn albums_found(&self) -> Arc<[AlbumFound]> {
        match self.selection == Selection::Everything && !self.query.is_empty() {
            true => Arc::clone(&self.unheld.albums_shown),
            false => Arc::default(),
        }
    }

    pub fn found_at(&self, row: usize) -> Option<Found> {
        match self.browse.rows.get(row)? {
            ListedRow::Found(at) => self.unheld.shown.get(*at).cloned(),
            ListedRow::Disc(_)
            | ListedRow::Held(_)
            | ListedRow::Missing(_)
            | ListedRow::NotHeld(_)
            | ListedRow::Offered(_) => None,
        }
    }

    pub fn offered_at(&self, row: usize) -> Option<usize> {
        match self.browse.rows.get(row)? {
            ListedRow::Offered(at) => Some(*at),
            ListedRow::Disc(_)
            | ListedRow::Held(_)
            | ListedRow::Missing(_)
            | ListedRow::NotHeld(_)
            | ListedRow::Found(_) => None,
        }
    }

    pub fn searched_by(&self) -> SearchSource {
        self.outreach
            .by
            .or_else(|| self.outreach.sources.first().copied())
            .unwrap_or(SearchSource::MusicBrainz)
    }

    pub fn unreached(&self) -> &[SearchSource] {
        match self.unheld.found_for.as_deref() == Some(self.query.as_str()) {
            true => &self.outreach.unreached,
            false => &[],
        }
    }

    pub fn sources_unreached(&self) -> String {
        match self.unreached() {
            [] => self.searched_by().title().to_owned(),

            unreached => unreached
                .iter()
                .map(|source| source.title())
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    fn musicbrainz_answers(&self) -> bool {
        self.outreach.by.or(self.outreach.sources.first().copied())
            == Some(SearchSource::MusicBrainz)
    }

    fn searchers(&mut self, cx: &Context<Self>) -> Searchers {
        let searchers = match cx.try_global::<ResonateApp>() {
            _ if !self.choices.online => Searchers::default(),

            Some(app) => {
                let order = &app.online.search_order;
                let asks_a_service = order
                    .sources()
                    .iter()
                    .any(|source| *source != SearchSource::MusicBrainz);

                let providers = asks_a_service
                    .then(|| app.sourcing.providers(&app.online, Asking::EveryProvider));
                let catalogs = providers.as_ref().map_or(&[][..], Providers::song_catalogs);

                Searchers::ranked(order, self.reference.as_ref(), catalogs)
            }

            None => Searchers::ranked(&SearchOrder::default(), self.reference.as_ref(), &[]),
        };
        let sources: Vec<SearchSource> = searchers.sources().collect();

        if self.outreach.sources != sources {
            self.outreach.sources = sources;
            self.outreach.by = None;
            self.outreach.answers = Recent::new(ANSWERS_HELD);
        }
        searchers
    }

    pub fn search_sources_moved(&mut self, cx: &mut Context<Self>) {
        self.outreach.answers = Recent::new(ANSWERS_HELD);
        self.outreach.unreached_for = None;
        self.outreach.by = None;
        self.unheld.found_for = None;
        self.unheld._reaching = Task::ready(());
        self.outreach.reaching_out = None;
        self.ask_elsewhere_after(Duration::ZERO, cx);
        self.restate_the_listing();
        cx.notify();
    }

    pub(super) fn ask_elsewhere_after(&mut self, settling: Duration, cx: &mut Context<Self>) {
        let text = self.query.clone();
        let reachable = !text.is_empty() && !self.searchers(cx).is_empty();

        let words = match songs_asked(&text) {
            Some(words) if reachable && self.selection == Selection::Everything => words,

            Some(_) | None => {
                self.stop_asking_elsewhere();
                return;
            }
        };

        if self.unheld.found_for.as_deref() == Some(text.as_str()) && !self.unheld.found_in_part {
            self.stop_asking_elsewhere();
            return;
        }

        self.unheld.narrowed = still_answering(&self.unheld.found, &text).into();
        self.unheld.offers_narrowed = self.unheld.offers.still_answering(&text);
        self.outreach.asking = Some(text);

        if let Some(answered) = self.outreach.answers.get(&words).cloned() {
            self.unheld._finding = Task::ready(());
            self.outreach.unreached.clear();
            self.show_answer(answered, SearchStanding::Whole, cx);
            return;
        }

        self.unheld._finding = cx.spawn(async move |this, cx| {
            if !settling.is_zero() {
                cx.background_executor().timer(settling).await;
            }

            let _ = this.update(cx, |this, cx| this.reach_out(cx));
        });
    }

    fn stop_asking_elsewhere(&mut self) {
        self.outreach.asking = None;
        self.outreach.owed = None;
        self.unheld.narrowed = Arc::default();
        self.unheld.offers_narrowed = Offers::default();
        self.unheld._finding = Task::ready(());
        self.unheld._showing = Task::ready(());
    }

    fn reach_out(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self
            .outreach
            .asking
            .clone()
            .filter(|text| *text == self.query)
        else {
            return;
        };
        let Some(words) = songs_asked(&text) else {
            return;
        };
        let searchers = self.searchers(cx);

        if let Some(answered) = self.outreach.answers.get(&words).cloned() {
            self.outreach.unreached.clear();
            self.show_answer(answered, SearchStanding::Whole, cx);
            return;
        }

        let Some(walk) = searchers.begin(words.clone()) else {
            self.stop_asking_elsewhere();
            return;
        };

        if self.outreach.reaching_out.is_some() {
            self.outreach.owed = Some(text);
            return;
        }

        self.outreach.reaching_out = Some(words.clone());
        self.outreach.unreached.clear();

        if self.outreach.by != walk.asking() {
            self.outreach.by = walk.asking();
            self.restate_the_listing();
            cx.notify();
        }

        self.unheld._reaching = cx.spawn(async move |this, cx| {
            let mut walking = Some(walk);

            while let Some(walk) = walking.take() {
                let step = cx
                    .background_executor()
                    .spawn(async move { walk.step() })
                    .await;
                let Some(step) = step else {
                    return;
                };

                walking = this
                    .update(cx, |this, cx| this.search_stepped(&words, step, cx))
                    .ok()
                    .flatten();
            }
        });
    }

    fn is_still_asked(&self, words: &SongsAsked) -> bool {
        self.outreach
            .asking
            .as_deref()
            .filter(|text| *text == self.query)
            .and_then(songs_asked)
            .is_some_and(|asked| asked == *words)
    }

    fn search_stepped(
        &mut self,
        words: &SongsAsked,
        step: SearchStep,
        cx: &mut Context<Self>,
    ) -> Option<SearchWalk> {
        let SearchStep {
            by,
            answer,
            standing,
            unreached,
            failed,
            onward,
        } = step;
        let current = self.is_still_asked(words);

        let answered = Answered { by, answer };

        match failed {
            Some(error) if current => {
                tracing::warn!(%error, source = by.key(), "a search could not be asked elsewhere");
            }

            Some(error) => {
                tracing::debug!(
                    %error,
                    source = by.key(),
                    "a search typed past could not be asked elsewhere"
                );
            }

            None => {}
        }

        if standing == SearchStanding::Whole && unreached.is_empty() {
            self.outreach
                .answers
                .insert(words.clone(), answered.clone());
        }

        if !current {
            self.reach_out_for_what_is_owed(cx);
            return None;
        }

        self.outreach.unreached = unreached;

        if onward.is_none() {
            self.outreach.reaching_out = None;
            self.outreach.owed = None;
        }

        self.show_answer(answered, standing, cx);

        if let Some(asking) = onward.as_ref().and_then(SearchWalk::asking) {
            self.outreach.by = Some(asking);
        }

        onward
    }

    fn reach_out_for_what_is_owed(&mut self, cx: &mut Context<Self>) {
        self.outreach.reaching_out = None;

        let owed = self.outreach.owed.take();

        if owed.is_some_and(|owed| self.outreach.asking.as_ref() == Some(&owed)) {
            self.reach_out(cx);
        }
    }

    fn show_answer(
        &mut self,
        answered: Answered,
        standing: SearchStanding,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.outreach.asking.clone() else {
            return;
        };
        let library = Arc::clone(&self.library);
        let Answered { by, answer } = answered;
        let browsed = self.is_browsed(by, cx);

        self.outreach.by = Some(by);
        self.unheld._showing = cx.spawn(async move |this, cx| {
            let asked = text.clone();
            let weighed = cx
                .background_executor()
                .spawn(async move { Weighed::against(&library, answer, browsed, &asked) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.outreach.asking.as_deref() != Some(text.as_str()) {
                    return;
                }

                if standing != SearchStanding::InPart {
                    this.outreach.asking = None;
                }

                this.unheld.found_in_part = standing != SearchStanding::Whole;
                this.unheld.narrowed = Arc::default();
                this.unheld.offers_narrowed = Offers::default();
                this.outreach.unreached_for =
                    (standing == SearchStanding::Refused).then(|| text.clone());
                this.unheld.found = weighed.found;
                this.unheld.artists_found = weighed.artists;
                this.unheld.albums_found = weighed.albums;
                this.unheld.offers = weighed.offers;
                this.unheld.found_for = Some(text);
                this.restate_the_listing();
                cx.notify();
            });
        });
    }

    fn is_browsed(&self, source: SearchSource, cx: &Context<Self>) -> bool {
        match source {
            SearchSource::MusicBrainz => false,

            SearchSource::Service(service) => {
                let app = cx.global::<ResonateApp>();
                let roles = app.online.backends.of(service.scheme(), service.offers());

                Pane::Server.is_there(app.tabs, true) && roles.has(Role::Stream)
            }
        }
    }

    pub fn is_reading_the_search(&self) -> bool {
        self.in_flight.is_some_and(Wanted::reads_the_listing)
    }

    pub(crate) fn is_reading_the_rows(&self) -> bool {
        self.opening.is_some() || self.is_reading_the_search()
    }

    pub fn read_the_search_now(&mut self, cx: &mut Context<Self>) {
        if self.is_reading_the_search() {
            self.read(Wanted::TheSearch, cx);
        }
    }

    pub fn ask_elsewhere_now(&mut self, cx: &mut Context<Self>) {
        if self.is_asking_elsewhere() {
            self.unheld._finding = Task::ready(());
            self.reach_out(cx);
        }
    }

    pub fn ask_elsewhere_again(&mut self, cx: &mut Context<Self>) {
        self.outreach.unreached_for = None;
        self.unheld.found_for = None;
        self.ask_elsewhere_after(Duration::ZERO, cx);
        self.restate_the_listing();
        cx.notify();
    }
}
