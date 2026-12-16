use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use crate::{
    Notice, ResonateApp,
    icons::Icon,
    keys, motion, theme,
    views::{
        kit,
        root::{Pane, RootView},
        sheets,
        spoken::Spoken as _,
    },
    words,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TakesOver {
    zone: Option<String>,
}

impl TakesOver {
    pub(crate) const fn of(zone: Option<String>) -> Self {
        Self { zone }
    }

    pub(crate) fn asking(&self) -> &'static str {
        words::party_offer::asking()
    }

    pub(crate) fn saying(&self) -> String {
        let named = match &self.zone {
            Some(zone) => words::party_offer::the_zone(zone),
            None => words::party_offer::this_computer().to_owned(),
        };

        words::party_offer::saying(named)
    }
}

impl RootView {
    pub(crate) fn offer_a_party(&mut self, link: String, cx: &mut Context<Self>) {
        self.close_the_menu(cx);
        self.social
            .update(cx, |social, _| social.party_offered = Some(link));
        cx.notify();
    }

    pub(crate) fn not_joining_the_party(&mut self, cx: &mut Context<Self>) {
        self.social
            .update(cx, |social, _| social.party_offered = None);
        cx.notify();
    }

    fn join_the_offered_party(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self
            .social
            .update(cx, |social, _| social.party_offered.take())
        else {
            return;
        };

        cx.notify();

        let Some(together) = cx.global::<ResonateApp>().together.clone() else {
            self.report(
                Notice::Trouble(words::party_offer::could_not_join().to_owned()),
                cx,
            );
            return;
        };
        let zone = self.zone_shown(cx);

        let running = cx.background_spawn(async move { together.join_party(&link, zone) });

        cx.spawn(async move |this, cx| {
            let worked = running.await;
            let told = this.update(cx, |this, cx| {
                if worked {
                    this.set_pane(Pane::Party, cx);
                } else {
                    this.report(
                        Notice::Trouble(words::party_offer::could_not_join().to_owned()),
                        cx,
                    );
                }

                cx.notify();
            });
            let _ = told;
        })
        .detach();
    }

    pub(crate) fn party_offer_sheet(&self, cx: &mut Context<Self>) -> Div {
        let takes = TakesOver::of(
            self.zones
                .read(cx)
                .switcher()
                .label()
                .map(|zone| zone.to_string()),
        );
        let asking = takes.asking();
        let saying = takes.saying();

        let card = kit::sheet()
            .id("party-offer-sheet")
            .dialog(asking)
            .track_focus(&self.sheet_panels.holding(sheets::PARTY_OFFER_PANEL, cx))
            .w(px(theme::confirm_width()))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.not_joining_the_party(cx)))
            .child(kit::sheet_heading(
                "party-offer-asking",
                Icon::Party,
                theme::accent(),
                asking,
            ))
            .child(
                div()
                    .id("party-offer-saying")
                    .read_plainly_as({
                        let saying = saying.clone();
                        move || SharedString::from(saying)
                    })
                    .text_size(px(theme::text_sm()))
                    .text_color(rgb(theme::muted()))
                    .child(kit::paragraph(SharedString::from(saying))),
            )
            .child(
                kit::sheet_actions()
                    .child(self.in_the_pane_ring(
                        kit::button(
                            sheets::NOT_JOINING,
                            None,
                            words::party_offer::cancel(),
                            keys::keyed(words::party_offer::not_joining(), &[key!(leave)]),
                            kit::Tone::Outlined,
                        ),
                        |this, _, cx| this.not_joining_the_party(cx),
                        cx,
                    ))
                    .child(self.in_the_pane_ring(
                        kit::button(
                            "join-the-party",
                            Some(Icon::Party),
                            words::party_offer::join(),
                            words::party_offer::join_hint(),
                            kit::Tone::Primary,
                        ),
                        |this, _, cx| this.join_the_offered_party(cx),
                        cx,
                    )),
            );

        kit::over_a_scrim(motion::lifted_in(card, "party-offer-arrives"))
    }
}

#[cfg(test)]
pub(crate) mod joined {
    use std::sync::Arc;

    use parking_lot::Mutex;
    use resonate_core::{PlaylistId, ZoneId};

    use crate::together::{PartyReaction, PartyRequestId, PartySeen, SharedSeen, Together};

    #[derive(Default)]
    pub(crate) struct Joining {
        pub(crate) joined: Mutex<Vec<(String, ZoneId)>>,
        pub(crate) accepted: Mutex<Vec<String>>,
        pub(crate) refuses: bool,
        pub(crate) at: Mutex<Option<PartySeen>>,
        pub(crate) said: Mutex<Vec<String>>,
        pub(crate) reacted: Mutex<Vec<PartyReaction>>,
        pub(crate) handed: Mutex<Vec<[u8; 16]>>,
        pub(crate) played_next: Mutex<Vec<PartyRequestId>>,
        pub(crate) dismissed: Mutex<Vec<PartyRequestId>>,
        pub(crate) sharing: Mutex<Option<SharedSeen>>,
        pub(crate) seen_asked: Mutex<usize>,
        pub(crate) left: Mutex<usize>,
    }

    impl Joining {
        pub(crate) fn refusing() -> Arc<Self> {
            Arc::new(Self {
                refuses: true,
                ..Self::default()
            })
        }
    }

    impl Together for Joining {
        fn seen(&self, _: PlaylistId) -> Option<SharedSeen> {
            *self.seen_asked.lock() += 1;
            self.sharing.lock().clone()
        }

        fn shared_playlists(&self) -> Vec<(PlaylistId, bool)> {
            Vec::new()
        }

        fn share(&self, _: PlaylistId) -> bool {
            false
        }

        fn watch(&self, _: Option<PlaylistId>) {}

        fn leave(&self, _: PlaylistId) -> bool {
            false
        }

        fn reset(&self, _: PlaylistId, _: Option<[u8; 16]>) -> bool {
            false
        }

        fn accept(&self, invitation: &str) -> bool {
            self.accepted.lock().push(invitation.to_owned());
            !self.refuses
        }

        fn join_party(&self, invitation: &str, zone: ZoneId) -> bool {
            self.joined.lock().push((invitation.to_owned(), zone));
            !self.refuses
        }

        fn named(&self, _: &str) {}

        fn party(&self) -> Option<PartySeen> {
            self.at.lock().clone()
        }

        fn begin_party(&self, _: ZoneId) -> bool {
            false
        }

        fn leave_party(&self) {
            *self.left.lock() += 1;
            self.at.lock().take();
        }

        fn turn_out(&self, _: [u8; 16]) {}

        fn play_request_next(&self, request: PartyRequestId) -> bool {
            self.played_next.lock().push(request);
            true
        }

        fn dismiss_request(&self, request: PartyRequestId) {
            self.dismissed.lock().push(request);
        }

        fn following(&self, _: ZoneId) -> bool {
            false
        }

        fn say_in_party(&self, words: &str) {
            self.said.lock().push(words.to_owned());
        }

        fn react_in_party(&self, reaction: PartyReaction) {
            self.reacted.lock().push(reaction);
        }

        fn hand_over(&self, person: [u8; 16]) {
            self.handed.lock().push(person);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_names_what_it_takes_over_as_the_phones_do_and_the_zone_where_there_are_several() {
        let alone = TakesOver::of(None);
        let among = TakesOver::of(Some("Kitchen".to_owned()));

        assert_eq!(alone.asking(), "Join this listening party?");
        assert_eq!(
            alone.saying(),
            "A link asks this computer to stop what it plays and follow someone's party instead. Join only if you were invited."
        );
        assert!(
            among
                .saying()
                .starts_with("A link asks the zone Kitchen to stop")
        );
    }
}
