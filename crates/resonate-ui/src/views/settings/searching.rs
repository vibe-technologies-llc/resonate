use gpui::{BorrowAppContext as _, Context, Div, SharedString, Stateful, div, prelude::*, px, rgb};
use resonate_library::{SearchOrder, SearchSource, ServiceKind};
use resonate_providers::Roles;

use crate::{
    Online, ResonateApp, Setting,
    icons::{self, Icon},
    theme,
    views::{
        kit::{self, Bleeds as _, Found as _, GivesUnderAPress as _, Press, Reading as _, Tone},
        reorder::{Ghost, Step},
        root::RootView,
        settings::{Rows, note},
        spoken::Spoken as _,
    },
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    First,
    AsAFallback,
    Never,
}

impl Asked {
    const ALL: [Self; 3] = [Self::First, Self::AsAFallback, Self::Never];

    const fn at(place: Option<usize>) -> Self {
        match place {
            Some(0) => Self::First,
            Some(_) => Self::AsAFallback,
            None => Self::Never,
        }
    }

    fn ranks(self, source: SearchSource, order: &SearchOrder) -> SearchOrder {
        if Self::at(order.place_of(source)) == self {
            return order.clone();
        }

        match self {
            Self::First => order.moved(source, 0),
            Self::AsAFallback => order.moved(source, order.sources().len()),
            Self::Never => order.without(source),
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::AsAFallback => "fallback",
            Self::Never => "off",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::First => words::settings_searching::asked_first(),
            Self::AsAFallback => words::settings_searching::fallback(),
            Self::Never => words::settings_searching::not_asked(),
        }
    }

    fn meaning(self) -> &'static str {
        match self {
            Self::First => words::settings_searching::asked_first_means(),
            Self::AsAFallback => words::settings_searching::fallback_means(),
            Self::Never => words::settings_searching::not_asked_means(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answers {
    Ready,
    WithoutAnAccount(ServiceKind),
    TurnedOff(ServiceKind),
}

impl Answers {
    fn of(source: SearchSource, online: &Online, set_up: &[ServiceKind]) -> Self {
        let SearchSource::Service(service) = source else {
            return Self::Ready;
        };
        let roles = online.backends.of(service.scheme(), service.offers());

        if !set_up.contains(&service) {
            Self::WithoutAnAccount(service)
        } else if roles == Roles::NONE {
            Self::TurnedOff(service)
        } else {
            Self::Ready
        }
    }

    fn tag(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::WithoutAnAccount(_) => Some(words::settings_searching::not_set_up()),
            Self::TurnedOff(_) => Some(words::settings_searching::turned_off()),
        }
    }

    fn remedy(self) -> Option<String> {
        match self {
            Self::Ready => None,

            Self::WithoutAnAccount(service) => {
                Some(words::settings_searching::sign_in_below(service.title()))
            }

            Self::TurnedOff(service) => {
                Some(words::settings_searching::turn_on_above(service.title()))
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CarriedSource(SearchSource);

#[derive(Clone, Copy, Debug)]
struct Standing {
    source: SearchSource,
    place: Option<usize>,
    ranked: usize,
    answers: Answers,
    opened: bool,
}

impl Standing {
    fn offers(self, asked: Asked) -> bool {
        let others = self.ranked - usize::from(self.place.is_some());

        asked != Asked::AsAFallback || others > 0
    }
}

fn landed(source: SearchSource, onto: Option<usize>, order: &SearchOrder) -> SearchOrder {
    match onto {
        Some(place) => order.moved(source, place),
        None => order.without(source),
    }
}

fn row_id(source: SearchSource) -> String {
    format!("search-source-{}", source.key())
}

impl RootView {
    pub(crate) fn search_in_this_order(&mut self, order: SearchOrder, cx: &mut Context<Self>) {
        if order == cx.global::<ResonateApp>().online.search_order {
            return;
        }

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.search_order = order.clone();
        });
        self.store(&Setting::SearchOrder(order), cx);
        self.library
            .update(cx, |library, cx| library.search_sources_moved(cx));
        cx.notify();
    }

    fn rank_a_source(
        &mut self,
        cx: &mut Context<Self>,
        ranked: impl FnOnce(&SearchOrder) -> SearchOrder,
    ) {
        let order = ranked(&cx.global::<ResonateApp>().online.search_order);

        self.search_in_this_order(order, cx);
    }

    fn open_a_source(&mut self, source: SearchSource, cx: &mut Context<Self>) {
        self.settings_pane.update(cx, |pane, _| {
            let opened = &mut pane.shown.search_source_opened;

            *opened = (*opened != Some(source)).then_some(source);
        });
        cx.notify();
    }

    pub(super) fn put_the_search_back(&mut self, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.search_order = SearchOrder::default();
        });
        self.library
            .update(cx, |library, cx| library.search_sources_moved(cx));
    }

    pub(super) fn searching_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let opened = self.settings_pane.read(cx).shown.search_source_opened;
        let online = &cx.global::<ResonateApp>().online;
        let order = &online.search_order;
        let set_up: Vec<ServiceKind> = online
            .services()
            .iter()
            .map(|reachable| reachable.kind())
            .collect();

        let sources: Vec<Standing> = order
            .sources()
            .iter()
            .copied()
            .chain(order.left_out())
            .map(|source| Standing {
                source,
                place: order.place_of(source),
                ranked: order.sources().len(),
                answers: Answers::of(source, online, &set_up),
                opened: opened == Some(source),
            })
            .collect();

        sources
            .into_iter()
            .fold(kit::rows(), |listed, standing| {
                listed.child(self.search_source(standing, cx))
            })
            .note(words::settings_searching::order_note())
    }

    fn search_source(&self, standing: Standing, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.search_source_row(standing, cx))
            .when(standing.opened, |source| {
                source.child(self.search_source_settings(standing, cx))
            })
    }

    fn search_source_row(&self, standing: Standing, cx: &mut Context<Self>) -> Stateful<Div> {
        let Standing {
            source,
            place,
            answers,
            opened,
            ..
        } = standing;
        let asked = Asked::at(place);
        let id = row_id(source);
        let element = gpui::ElementId::from(SharedString::from(id.clone()));

        let shade = if answers == Answers::Ready && asked != Asked::Never {
            theme::text()
        } else {
            theme::muted()
        };
        let number = place.map_or_else(SharedString::default, |place| {
            SharedString::from((place + 1).to_string())
        });

        let row = div()
            .id(element.clone())
            .found_as(&element)
            .named_as(
                gpui::Role::Button,
                source.title(),
                &words::settings_searching::press_to_choose(asked.label()),
            )
            .thrown(opened)
            .group("search-source-row")
            .flex_in_reading_order()
            .items_center()
            .gap_3()
            .bleeds()
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme::hover())))
            .gives_under_a_press()
            .child(icons::icon(Icon::Grip, theme::row_control_icon(), theme::faint()).flex_none())
            .child(kit::figure(number).flex_none().min_w(px(theme::text_xs())))
            .child(kit::named(source.title(), asked.label()).text_color(rgb(shade)))
            .when_some(answers.tag(), |row, tag| row.child(kit::tag(tag)))
            .child(icons::lit_on_hover(
                icons::icon(
                    Icon::Settings,
                    theme::row_control_icon(),
                    if opened {
                        theme::accent()
                    } else {
                        theme::muted()
                    },
                ),
                "search-source-row",
            ));

        self.in_the_ring_at(
            id,
            row,
            move |this, _, cx| this.open_a_source(source, cx),
            cx,
        )
        .on_drag(CarriedSource(source), |carried, under, _, cx| {
            let title = SharedString::new_static(carried.0.title());

            cx.new(|_| Ghost::of_one(title, under))
        })
        .drag_over::<CarriedSource>(|style, _, _, _| style.bg(rgb(theme::hover())))
        .on_drop(cx.listener(move |this, carried: &CarriedSource, _, cx| {
            this.rank_a_source(cx, |order| landed(carried.0, place, order));
        }))
    }

    fn search_source_settings(&self, standing: Standing, cx: &mut Context<Self>) -> Div {
        let Standing {
            source,
            place,
            ranked,
            answers,
            ..
        } = standing;
        let asked = Asked::at(place);

        let choices = Asked::ALL
            .into_iter()
            .filter(|offered| standing.offers(*offered))
            .fold(kit::segmented(), |choices, offered| {
                let id = format!("{}-{}", row_id(source), offered.id());

                choices.child(self.option_named(
                    kit::segment(
                        SharedString::from(id.clone()),
                        offered.label(),
                        offered == asked,
                    ),
                    id,
                    move |this, _, cx| {
                        this.rank_a_source(cx, |order| offered.ranks(source, order));
                    },
                    cx,
                ))
            });
        let moves = place.map(|place| {
            kit::action_row()
                .child(self.search_source_step(source, Step::Above, place > 0, cx))
                .child(self.search_source_step(source, Step::Below, place + 1 < ranked, cx))
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex_in_reading_order().child(choices.max_w_full()))
            .child(note(asked.meaning()))
            .when_some(answers.remedy(), |settings, remedy| {
                settings.child(note(remedy))
            })
            .children(moves)
    }

    fn search_source_step(
        &self,
        source: SearchSource,
        step: Step,
        has_room: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (ending, icon, label, saying) = match step {
            Step::Above => (
                "up",
                Icon::ArrowUp,
                words::settings_searching::move_up(),
                words::settings_searching::move_up_hint(),
            ),
            Step::Below => (
                "down",
                Icon::ArrowDown,
                words::settings_searching::move_down(),
                words::settings_searching::move_down_hint(),
            ),
        };
        let id = format!("{}-{ending}", row_id(source));
        let press = if has_room {
            Press::Takes
        } else {
            Press::Greyed
        };

        let button = kit::button_when(
            press,
            SharedString::from(id.clone()),
            Some(icon),
            label,
            saying,
            Tone::Outlined,
        );

        if !has_room {
            return button;
        }
        self.in_the_ring_at(
            id,
            button,
            move |this, _, cx| {
                this.rank_a_source(cx, |order| stepped(source, step, order));
            },
            cx,
        )
    }
}

fn stepped(source: SearchSource, step: Step, order: &SearchOrder) -> SearchOrder {
    let Some(place) = order.place_of(source) else {
        return order.clone();
    };

    order.moved(
        source,
        match step {
            Step::Above => place.saturating_sub(1),
            Step::Below => place + 1,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIDAL: SearchSource = SearchSource::Service(ServiceKind::Tidal);
    const APPLE: SearchSource = SearchSource::Service(ServiceKind::AppleMusic);

    #[test]
    fn a_source_is_led_with_kept_as_a_fallback_or_left_out_by_its_choice() {
        let built = SearchOrder::default();

        let first = Asked::First.ranks(TIDAL, &built);
        let behind = Asked::AsAFallback.ranks(TIDAL, &built);

        assert_eq!(first.sources(), [TIDAL, SearchSource::MusicBrainz]);
        assert_eq!(behind.sources(), [SearchSource::MusicBrainz, TIDAL]);
        assert_eq!(Asked::Never.ranks(TIDAL, &first), built);

        let three = Asked::AsAFallback.ranks(APPLE, &first);

        assert_eq!(
            Asked::AsAFallback.ranks(SearchSource::MusicBrainz, &three),
            three
        );
    }

    #[test]
    fn a_source_dropped_below_those_asked_is_left_out() {
        let order = SearchOrder::of([TIDAL, SearchSource::MusicBrainz]);

        assert_eq!(landed(TIDAL, None, &order), SearchOrder::default());
        assert_eq!(landed(APPLE, None, &order), order);
        assert_eq!(
            landed(APPLE, Some(0), &order).sources(),
            [APPLE, TIDAL, SearchSource::MusicBrainz]
        );
    }
}
