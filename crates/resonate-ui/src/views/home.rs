use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful, div, prelude::*, px, rgb,
};
use resonate_core::{AlbumId, ArtistId};
use resonate_engine::{Command, Placement};
use resonate_library::Album;

use crate::{
    Pane, ResonateApp, Selection,
    icons::{self, Icon},
    keymap::{self, KeyAction},
    models::Drawn,
    theme,
    together::PartySeen,
    views::{
        hint::Names as _,
        kit::{self, EndsInAnEllipsis as _, KeepsItsWidth as _, Reading as _, Tone},
        listing::Pictured,
        root::{Magnified, RootView, framed_cover},
        scrollbar::Scrollbars,
        spoken::Spoken as _,
        transport::{Playing, sounds},
    },
    words,
};

pub(crate) const SHELVES_PADDING: f32 = 24.0;

fn about_the_party(seen: Option<&PartySeen>) -> String {
    let Some(seen) = seen else {
        return words::party::about().to_owned();
    };
    let people = words::party::people_here(seen.people.len());

    match &seen.song {
        Some((title, artist)) => format!("{title} · {artist} · {people}"),
        None => people,
    }
}

pub(crate) fn home_shelf(named: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(kit::shelf_name(named))
}

pub(crate) fn home_row() -> Div {
    div()
        .flex_in_reading_order()
        .flex_wrap()
        .content_start()
        .gap(px(theme::grid_gap()))
}

enum Lead {
    Queued { playing: Rc<Playing>, sounds: bool },
    HeardLast(Album),
}

impl Lead {
    fn album(&self) -> Option<AlbumId> {
        match self {
            Self::Queued { playing, .. } => playing.cover.album,
            Self::HeardLast(album) => Some(album.id),
        }
    }

    fn pictured(&self) -> Option<Pictured<'_>> {
        match self {
            Self::Queued { playing, .. } => playing.cover.pictured(),
            Self::HeardLast(album) => Some(Pictured::Album(album.id)),
        }
    }

    fn eyebrow(&self) -> &'static str {
        match self {
            Self::Queued { sounds: true, .. } => words::home::playing_now(),
            Self::Queued { sounds: false, .. } => words::home::where_you_left_off(),
            Self::HeardLast(_) => words::home::heard_last(),
        }
    }

    fn title(&self) -> SharedString {
        match self {
            Self::Queued { playing, .. } => playing.title.clone(),
            Self::HeardLast(album) => SharedString::from(album.title.clone()),
        }
    }

    fn artist(&self) -> (Option<SharedString>, Option<ArtistId>) {
        match self {
            Self::Queued { playing, .. } => (
                Some(playing.artist.clone()).filter(|artist| !artist.is_empty()),
                playing.artist_id,
            ),
            Self::HeardLast(album) => (
                album.artist.clone().map(SharedString::from),
                album.artist_id,
            ),
        }
    }
}

impl RootView {
    pub(crate) fn home_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(opened) = self.opened_offer(cx) {
            return opened;
        }

        if self.library.read(cx).tracks_counted() == 0 {
            return kit::pane()
                .child(self.library_without_songs(cx))
                .into_any_element();
        }

        let pane = self.suggestions.read(cx);
        let scroll = pane.shelves();
        let heard = pane.heard_last();
        let lead = self.lead_of_home(&heard, cx);
        let led_by = lead.as_ref().and_then(Lead::album);

        let heard: Vec<&Album> = heard
            .iter()
            .filter(|album| Some(album.id) != led_by)
            .collect();
        let suggests = cx.global::<ResonateApp>().tabs.suggestions;

        let shelves = div()
            .id("home")
            .debug_selector(|| "home".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap_8()
            .p(px(SHELVES_PADDING))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&scroll)
            .children(lead.map(|lead| self.home_lead(lead, cx)))
            .when(!heard.is_empty(), |shelves| {
                shelves.child(self.jump_back_in(&heard, cx))
            })
            .children(self.new_releases_shelf(cx))
            .when(suggests, |shelves| {
                shelves.children(self.suggestion_shelves(cx))
            })
            .child(home_shelf(words::home::listen_together()).child(self.party_card(cx)));

        kit::pane()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .child(kit::measures_the_grid(self.rooms.grid_width.clone()))
                    .child(Scrollbars::of(cx).around("home-scrollbar", scroll, shelves)),
            )
            .into_any_element()
    }

    fn lead_of_home(&self, heard: &[Album], cx: &mut Context<Self>) -> Option<Lead> {
        let model = self.player.read(cx);
        let state = model.state().clone();
        let digest = model.digest();

        if self.shows_nothing(&state, cx) {
            return heard.first().cloned().map(Lead::HeardLast);
        }

        Some(Lead::Queued {
            playing: self.playing(&state, digest.as_deref(), cx),
            sounds: sounds(state.playback),
        })
    }

    fn home_lead(&self, lead: Lead, cx: &mut Context<Self>) -> Div {
        let pictured = lead.pictured();
        let (art, magnified) = pictured
            .and_then(|pictured| self.drawn_cover(pictured, Drawn::OnThePage, cx))
            .unzip();

        if art.is_none()
            && lead
                .pictured()
                .is_some_and(|pictured| !self.is_pictureless(pictured, Drawn::OnThePage, cx))
        {
            self.awaits_its_sleeve(cx);
        }

        self.wears_the_ground_of(art.clone(), cx);

        let cover = framed_cover(art, kit::hero_side())
            .id("home-lead-cover")
            .debug_selector(|| "home-lead-cover".to_owned());
        let (cover, actions) = match &lead {
            Lead::Queued { sounds, .. } => (
                self.the_queued_songs_cover(cover, magnified, cx),
                kit::hero_actions(self.hero_words_within()).child(self.resume_button(*sounds, cx)),
            ),

            Lead::HeardLast(album) => {
                let id = album.id;

                (
                    self.the_heard_albums_cover(cover, id, cx),
                    kit::hero_actions(self.hero_words_within())
                        .child(self.play_songs_button(
                            move |this, _, cx| {
                                this.plays_in_order(cx);
                                this.plays_everything_in(
                                    Selection::Album(id),
                                    Placement::Queued,
                                    true,
                                    cx,
                                );
                            },
                            cx,
                        ))
                        .child(self.shuffle_songs_button(
                            move |this, _, cx| {
                                this.shuffle_everything_in(Selection::Album(id), cx);
                            },
                            cx,
                        )),
                )
            }
        };
        let (artist, artist_id) = lead.artist();

        let about = kit::hero_words()
            .child(kit::eyebrow(lead.eyebrow()).text_color(rgb(theme::muted())))
            .child(kit::hero_title(lead.title(), self.hero_words_within()))
            .when_some(artist, |column, artist| {
                column.child(
                    div()
                        .flex_in_reading_order()
                        .min_w(px(0.0))
                        .text_size(px(theme::text_base()))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme::text()))
                        .child(
                            self.opens(
                                "home-lead-artist",
                                artist,
                                words::browser::open_artist_hint(),
                                artist_id.map(Selection::Artist),
                                cx,
                            )
                            .keeps_its_width(),
                        ),
                )
            })
            .child(actions);

        kit::hero(self.rooms.hero_row.clone())
            .flex_none()
            .debug_selector(|| "home-lead".to_owned())
            .child(kit::hero_art(cover))
            .child(about)
    }

    fn the_queued_songs_cover(
        &self,
        cover: Stateful<Div>,
        magnified: Option<Magnified>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(magnified) = magnified else {
            return cover;
        };

        self.in_the_pane_ring(
            cover
                .said_as(Role::Button, words::transport::cover_hint())
                .cursor_pointer()
                .hover(|cover| cover.opacity(kit::LIT))
                .names(words::transport::cover_hint()),
            move |this, _, cx| this.magnify(magnified.clone(), cx),
            cx,
        )
    }

    fn the_heard_albums_cover(
        &self,
        cover: Stateful<Div>,
        id: AlbumId,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.in_the_pane_ring(
            cover
                .said_as(Role::Button, words::browser::open_album_hint())
                .cursor_pointer()
                .hover(|cover| cover.opacity(kit::LIT))
                .names(words::browser::open_album_hint()),
            move |this, _, cx| this.opened(Selection::Album(id), cx),
            cx,
        )
    }

    fn resume_button(&self, sounds: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let keys = keymap::hinted(KeyAction::PlayPause);
        let (icon, label, saying) = if sounds {
            (
                if self.is_on_the_air(cx) {
                    Icon::Stop
                } else {
                    Icon::Pause
                },
                words::home::pause(),
                words::transport::pause_hint(keys),
            )
        } else {
            (
                Icon::Play,
                words::home::resume(),
                words::transport::play_hint(keys),
            )
        };

        self.in_the_pane_ring(
            kit::leading_button("home-resume", icon, label, saying),
            |this, _, cx| this.send(Command::TogglePlayPause, cx),
            cx,
        )
    }

    fn jump_back_in(&self, heard: &[&Album], cx: &mut Context<Self>) -> Div {
        let side = self.grid_side();
        let cells: Vec<AnyElement> = heard
            .iter()
            .take(self.grid_columns())
            .map(|album| {
                self.album_cell_at(album, side, None, None, cx)
                    .into_any_element()
            })
            .collect();

        home_shelf(words::home::jump_back_in()).child(home_row().children(cells))
    }

    fn party_card(&self, cx: &mut Context<Self>) -> Div {
        let together = cx.global::<ResonateApp>().together.clone();
        let seen = together.as_ref().and_then(|together| together.party());

        if seen.is_some() {
            self.party.update(cx, |party, cx| party.keep_redrawing(cx));
        }

        let name = words::party::listening_party();
        let about = about_the_party(seen.as_ref());
        let shade = if seen.is_some() {
            theme::accent()
        } else {
            theme::muted()
        };
        let begins = together.is_some() && seen.is_none();
        let button = if begins {
            kit::button(
                "home-party",
                None,
                words::party::begin(),
                words::party::begin_hint(),
                Tone::Outlined,
            )
        } else {
            kit::button(
                "home-party",
                None,
                words::home::open_the_party(),
                words::party::about(),
                Tone::Outlined,
            )
        };

        kit::section().flex_none().child(
            div()
                .flex_in_reading_order()
                .items_center()
                .gap_4()
                .px_4()
                .py_3()
                .child(icons::icon(Icon::Party, theme::pane_icon(), shade))
                .child(
                    div()
                        .id("home-party-about")
                        .debug_selector(|| "home-party-about".to_owned())
                        .named_as(Role::Link, name, words::party::about())
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap_0p5()
                        .min_w(px(0.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.choose_pane(Pane::Party, cx)))
                        .child(
                            div()
                                .text_size(px(theme::text_sm()))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::text()))
                                .truncate()
                                .ends_in_an_ellipsis()
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(px(theme::text_xs()))
                                .text_color(rgb(theme::muted()))
                                .truncate()
                                .ends_in_an_ellipsis()
                                .child(SharedString::from(about)),
                        ),
                )
                .child(self.in_the_pane_ring(
                    button,
                    move |this, _, cx| {
                        if begins {
                            this.begin_a_party(cx);
                        }

                        this.choose_pane(Pane::Party, cx);
                    },
                    cx,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use resonate_lab::SceneName;

    use super::*;
    use crate::driven::Driven;

    fn home_of(cx: &mut TestAppContext, name: SceneName) -> Driven {
        let (mut driven, _) = Driven::staged(cx, name);

        driven.click("tab-home");
        driven.settle();

        driven
    }

    #[gpui::test]
    fn the_party_card_opens_the_party_which_stands_under_home_until_the_way_back(
        cx: &mut TestAppContext,
    ) {
        let mut driven = home_of(cx, SceneName::PartyGuest);

        driven.click("home-party");
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Party);
        assert_eq!(driven.read(RootView::in_front), Pane::Home);

        driven.click("party-back");
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Home);
        assert!(driven.cx.debug_bounds("home-party").is_some());
    }

    #[gpui::test]
    fn home_leads_with_what_was_left_then_the_albums_heard_last_and_ends_with_the_party(
        cx: &mut TestAppContext,
    ) {
        let mut driven = home_of(cx, SceneName::HugeLibrary);

        driven.until(|root, cx| {
            let pane = root.suggestions.read(cx);

            !pane.heard_last().is_empty() && !pane.offered().is_empty()
        });

        let heard = driven.read(|root, cx| root.suggestions.read(cx).heard_last()[0].id);
        let lead = driven.bounds_of("home-lead");
        let album = driven.bounds_of(Box::leak(format!("album-{}", heard.get()).into_boxed_str()));
        let suggestion = driven.bounds_of("suggestion-open-0");
        let party = driven.bounds_of("home-party");

        assert!(lead.bottom() < album.top());
        assert!(album.bottom() < suggestion.top());
        assert!(suggestion.bottom() < party.top());
    }

    #[gpui::test]
    fn the_cover_of_what_was_left_off_is_magnified_and_opens_no_listening_view(
        cx: &mut TestAppContext,
    ) {
        let mut driven = home_of(cx, SceneName::HugeLibrary);

        driven.until(|root, cx| {
            let state = root.player.read(cx).state().clone();

            !root.shows_nothing(&state, cx)
        });
        driven.until_drawn("home-lead-cover");
        driven.settle();
        driven.click("home-lead-cover");
        driven.settle();

        assert!(driven.read(|root, cx| root.magnified(cx).is_some()));
        assert!(!driven.read(|root, cx| root.listening_view.read(cx).is_open()));
    }

    #[gpui::test]
    fn the_suggestions_switched_off_leave_home_its_party_and_the_albums_heard_last(
        cx: &mut TestAppContext,
    ) {
        let mut driven = home_of(cx, SceneName::HugeLibrary);

        driven.until(|root, cx| !root.suggestions.read(cx).offered().is_empty());
        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|app, _| app.tabs.suggestions = false);
        });
        driven.root.update(&mut driven.cx, |_, cx| cx.notify());
        driven.settle();

        assert!(driven.cx.debug_bounds("suggestion-open-0").is_none());
        assert!(driven.cx.debug_bounds("home-party").is_some());
        assert_eq!(driven.read(|root, _| root.pane), Pane::Home);
    }

    #[gpui::test]
    fn pressing_home_closes_the_suggestion_opened_on_it(cx: &mut TestAppContext) {
        let mut driven = home_of(cx, SceneName::HugeLibrary);

        driven.until(|root, cx| !root.suggestions.read(cx).offered().is_empty());
        driven.root.update(&mut driven.cx, |root, cx| {
            let first = root.suggestions.read(cx).offered()[0].query.clone();

            root.open_offered(first, cx);
        });
        driven.settle();

        assert!(driven.cx.debug_bounds("home-party").is_none());

        driven.click("tab-home");
        driven.settle();

        assert!(driven.cx.debug_bounds("home-party").is_some());
    }

    #[gpui::test]
    fn an_empty_library_is_offered_a_folder_on_home_and_nothing_else(cx: &mut TestAppContext) {
        let mut driven = home_of(cx, SceneName::Empty);

        assert!(
            driven
                .cx
                .debug_bounds("choose-the-primary-folder")
                .is_some()
        );
        assert!(driven.cx.debug_bounds("home-party").is_none());
    }
}
