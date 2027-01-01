use gpui::{BorrowAppContext as _, Context, Div, SharedString, Stateful, div, prelude::*, rgb};
use resonate_library::{ServiceKind, ServiceOrder};
use resonate_providers::{Backends, Roles};

use crate::{
    ResonateApp, Setting,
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
enum UsedFor {
    StreamAndDownload,
    StreamOnly,
    DownloadOnly,
    Nothing,
}

impl UsedFor {
    const ALL: [Self; 4] = [
        Self::StreamAndDownload,
        Self::StreamOnly,
        Self::DownloadOnly,
        Self::Nothing,
    ];

    const fn of(roles: Roles) -> Self {
        match (roles.stream, roles.download) {
            (true, true) => Self::StreamAndDownload,
            (true, false) => Self::StreamOnly,
            (false, true) => Self::DownloadOnly,
            (false, false) => Self::Nothing,
        }
    }

    const fn roles(self) -> Roles {
        Roles {
            stream: matches!(self, Self::StreamAndDownload | Self::StreamOnly),
            download: matches!(self, Self::StreamAndDownload | Self::DownloadOnly),
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::StreamAndDownload => "stream-and-download",
            Self::StreamOnly => "stream-only",
            Self::DownloadOnly => "download-only",
            Self::Nothing => "off",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::StreamAndDownload => words::settings_providers::stream_and_download(),
            Self::StreamOnly => words::settings_providers::stream_only(),
            Self::DownloadOnly => words::settings_providers::download_only(),
            Self::Nothing => words::settings_providers::turned_off(),
        }
    }

    fn meaning(self) -> &'static str {
        match self {
            Self::StreamAndDownload => words::settings_providers::stream_and_download_means(),
            Self::StreamOnly => words::settings_providers::stream_only_means(),
            Self::DownloadOnly => words::settings_providers::download_only_means(),
            Self::Nothing => words::settings_providers::turned_off_means(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CarriedProvider(ServiceKind);

#[derive(Clone, Copy, Debug)]
struct Standing {
    service: ServiceKind,
    place: usize,
    used_for: UsedFor,
    set_up: bool,
    opened: bool,
}

fn chosen(service: ServiceKind, backends: &Backends) -> Roles {
    backends.of(service.scheme(), service.offers())
}

pub(super) fn a_provider_was_changed(backends: &Backends, order: &ServiceOrder) -> bool {
    *order != ServiceOrder::default()
        || ServiceKind::ALL
            .into_iter()
            .any(|service| chosen(service, backends) != service.offers())
}

fn row_id(service: ServiceKind) -> String {
    format!("provider-{}", service.scheme())
}

impl RootView {
    fn use_a_provider_for(
        &mut self,
        service: ServiceKind,
        used_for: UsedFor,
        cx: &mut Context<Self>,
    ) {
        let roles = used_for.roles();

        if chosen(service, &cx.global::<ResonateApp>().online.backends) == roles {
            return;
        }

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.backends.choose(service.scheme(), roles);
        });
        self.store(
            &Setting::Roles {
                scheme: service.scheme().to_owned(),
                roles,
            },
            cx,
        );
        self.the_sources_moved(cx);
        cx.notify();
    }

    fn rank_a_provider(&mut self, service: ServiceKind, onto: usize, cx: &mut Context<Self>) {
        let standing = &cx.global::<ResonateApp>().online.provider_order;
        let order = standing.moved(service, onto);

        if order == *standing {
            return;
        }

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.provider_order = order.clone();
        });
        self.store(&Setting::ProviderOrder(order), cx);
        self.the_sources_moved(cx);
        cx.notify();
    }

    fn step_a_provider(&mut self, service: ServiceKind, step: Step, cx: &mut Context<Self>) {
        let order = &cx.global::<ResonateApp>().online.provider_order;
        let Some(place) = order.kinds().iter().position(|held| *held == service) else {
            return;
        };

        let onto = match step {
            Step::Above => place.saturating_sub(1),
            Step::Below => place + 1,
        };

        self.rank_a_provider(service, onto, cx);
    }

    fn open_a_provider(&mut self, service: ServiceKind, cx: &mut Context<Self>) {
        self.settings_pane.update(cx, |pane, _| {
            let opened = &mut pane.shown.provider_opened;

            *opened = (*opened != Some(service)).then_some(service);
        });
        cx.notify();
    }

    pub(super) fn put_the_providers_back(&mut self, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.backends = Backends::default();
            global.online.provider_order = ServiceOrder::default();
        });
        self.the_sources_moved(cx);
    }

    pub(super) fn providers_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let opened = self.settings_pane.read(cx).shown.provider_opened;
        let online = &cx.global::<ResonateApp>().online;
        let set_up: Vec<ServiceKind> = online
            .services()
            .iter()
            .map(|reachable| reachable.kind())
            .collect();

        let providers: Vec<Standing> = online
            .provider_order
            .kinds()
            .iter()
            .enumerate()
            .map(|(place, service)| Standing {
                service: *service,
                place,
                used_for: UsedFor::of(chosen(*service, &online.backends)),
                set_up: set_up.contains(service),
                opened: opened == Some(*service),
            })
            .collect();

        providers
            .into_iter()
            .fold(kit::rows(), |listed, standing| {
                listed.child(self.provider(standing, cx))
            })
            .note(words::settings_providers::order_note())
    }

    fn provider(&self, standing: Standing, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.provider_row(standing, cx))
            .when(standing.opened, |provider| {
                provider.child(self.provider_settings(standing, cx))
            })
    }

    fn provider_row(&self, standing: Standing, cx: &mut Context<Self>) -> Stateful<Div> {
        let Standing {
            service,
            place,
            used_for,
            set_up,
            opened,
        } = standing;
        let id = row_id(service);
        let element = gpui::ElementId::from(SharedString::from(id.clone()));

        let shade = if set_up && used_for != UsedFor::Nothing {
            theme::text()
        } else {
            theme::muted()
        };

        let row = div()
            .id(element.clone())
            .found_as(&element)
            .named_as(
                gpui::Role::Button,
                service.title(),
                &words::settings_providers::press_to_choose(used_for.label()),
            )
            .thrown(opened)
            .group("provider-row")
            .flex_in_reading_order()
            .items_center()
            .gap_3()
            .bleeds()
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme::hover())))
            .gives_under_a_press()
            .child(icons::icon(Icon::Grip, theme::row_control_icon(), theme::faint()).flex_none())
            .child(kit::figure((place + 1).to_string()).flex_none())
            .child(kit::named(service.title(), used_for.label()).text_color(rgb(shade)))
            .when(!set_up, |row| {
                row.child(kit::tag(words::settings_providers::not_set_up()))
            })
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
                "provider-row",
            ));

        self.in_the_ring_at(
            id,
            row,
            move |this, _, cx| this.open_a_provider(service, cx),
            cx,
        )
        .on_drag(CarriedProvider(service), |carried, under, _, cx| {
            let title = SharedString::new_static(carried.0.title());

            cx.new(|_| Ghost::of_one(title, under))
        })
        .drag_over::<CarriedProvider>(|style, _, _, _| style.bg(rgb(theme::hover())))
        .on_drop(cx.listener(move |this, carried: &CarriedProvider, _, cx| {
            this.rank_a_provider(carried.0, place, cx);
        }))
    }

    fn provider_settings(&self, standing: Standing, cx: &mut Context<Self>) -> Div {
        let Standing {
            service,
            place,
            used_for,
            set_up,
            ..
        } = standing;

        let choices = UsedFor::ALL
            .into_iter()
            .fold(kit::segmented(), |choices, offered| {
                let id = format!("{}-{}", row_id(service), offered.id());

                choices.child(self.option_named(
                    kit::segment(
                        SharedString::from(id.clone()),
                        offered.label(),
                        offered == used_for,
                    ),
                    id,
                    move |this, _, cx| this.use_a_provider_for(service, offered, cx),
                    cx,
                ))
            });
        let moves = kit::action_row()
            .child(self.provider_step(service, Step::Above, place > 0, cx))
            .child(self.provider_step(
                service,
                Step::Below,
                place + 1 < ServiceKind::ALL.len(),
                cx,
            ));

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex_in_reading_order().child(choices))
            .child(note(used_for.meaning()))
            .when(!set_up, |settings| {
                settings.child(note(words::settings_providers::sign_in_below(
                    service.title(),
                )))
            })
            .child(moves)
    }

    fn provider_step(
        &self,
        service: ServiceKind,
        step: Step,
        has_room: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (ending, icon, label, saying) = match step {
            Step::Above => (
                "up",
                Icon::ArrowUp,
                words::settings_providers::move_up(),
                words::settings_providers::move_up_hint(),
            ),
            Step::Below => (
                "down",
                Icon::ArrowDown,
                words::settings_providers::move_down(),
                words::settings_providers::move_down_hint(),
            ),
        };
        let id = format!("{}-{ending}", row_id(service));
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
            move |this, _, cx| this.step_a_provider(service, step, cx),
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_use_reads_back_from_the_roles_it_stands_for() {
        for used_for in UsedFor::ALL {
            assert_eq!(UsedFor::of(used_for.roles()), used_for);
        }
    }

    #[test]
    fn a_role_turned_off_or_a_provider_moved_is_read_as_a_change() {
        let built = (Backends::default(), ServiceOrder::default());

        let mut narrowed = built.0.clone();
        let moved = built.1.moved(ServiceKind::Tidal, 0);

        assert!(!a_provider_was_changed(&built.0, &built.1));

        for service in ServiceKind::ALL {
            narrowed.choose(service.scheme(), Roles::BOTH);
        }

        assert!(!a_provider_was_changed(&narrowed, &built.1));

        narrowed.choose("tidal", UsedFor::StreamOnly.roles());

        assert!(a_provider_was_changed(&narrowed, &built.1));
        assert!(a_provider_was_changed(&built.0, &moved));
    }
}
