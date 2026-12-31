use gpui::{BorrowAppContext as _, Context, ParentElement as _};
use resonate_library::ServiceKind;
use resonate_providers::{Backends, Role, Roles};

use crate::{
    ResonateApp, Setting,
    views::{
        root::RootView,
        settings::{Group, Rows, switch_row},
    },
    words,
};

const fn group_of(service: ServiceKind) -> Group {
    match service {
        ServiceKind::Resonate => Group::ResonateKey,
        ServiceKind::Subsonic => Group::Subsonic,
        ServiceKind::Jellyfin => Group::Jellyfin,
        ServiceKind::Tidal | ServiceKind::HifiApi | ServiceKind::Monochrome => Group::Tidal,
        ServiceKind::AppleMusic => Group::AppleMusic,
        ServiceKind::YoutubeMusic => Group::YoutubeMusic,
    }
}

fn services_of(group: Group) -> impl Iterator<Item = ServiceKind> {
    ServiceKind::ALL
        .into_iter()
        .filter(move |service| group_of(*service) == group)
}

fn chosen(service: ServiceKind, backends: &Backends) -> Roles {
    backends.of(service.scheme(), service.offers())
}

pub(super) fn a_role_is_off(group: Group, backends: &Backends) -> bool {
    services_of(group).any(|service| chosen(service, backends) != service.offers())
}

fn with(chosen: Roles, role: Role, on: bool) -> Roles {
    match role {
        Role::Stream => Roles {
            stream: on,
            ..chosen
        },
        Role::Download => Roles {
            download: on,
            ..chosen
        },
    }
}

fn id_of(scheme: &str, role: Role) -> String {
    format!("backend-{scheme}-{}", Roles::word(role))
}

impl RootView {
    fn choose_the_roles(&mut self, service: ServiceKind, roles: Roles, cx: &mut Context<Self>) {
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

    pub(super) fn put_the_roles_back(&mut self, group: Group, cx: &mut Context<Self>) {
        for service in services_of(group) {
            let standing = chosen(service, &cx.global::<ResonateApp>().online.backends);

            if standing != service.offers() {
                self.choose_the_roles(service, service.offers(), cx);
            }
        }
    }

    pub(super) fn with_the_roles_of(
        &self,
        group: Group,
        mut body: Rows,
        cx: &mut Context<Self>,
    ) -> Rows {
        for service in services_of(group) {
            let standing = chosen(service, &cx.global::<ResonateApp>().online.backends);

            for role in [Role::Stream, Role::Download] {
                if !service.offers().has(role) {
                    continue;
                }

                let on = standing.has(role);
                let id = id_of(service.scheme(), role);
                let (label, under) = match role {
                    Role::Stream => (
                        words::settings_backends::stream_from(service.title()),
                        words::settings_backends::stream_under(),
                    ),
                    Role::Download => (
                        words::settings_backends::download_from(service.title()),
                        words::settings_backends::download_under(),
                    ),
                };

                body = body.child(self.in_the_ring_at(
                    id.clone(),
                    switch_row(label, under, on, id),
                    move |this, _, cx| {
                        this.choose_the_roles(service, with(standing, role, !on), cx);
                    },
                    cx,
                ));
            }

            if !standing.any() {
                body = body.note(words::settings_backends::turned_off(service.title()));
            }
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_service_has_its_switches_in_the_group_of_its_account() {
        for service in ServiceKind::ALL {
            let mut backends = Backends::default();

            assert!(!a_role_is_off(group_of(service), &backends));

            backends.choose(service.scheme(), Roles::NONE);

            assert!(a_role_is_off(group_of(service), &backends));
        }
    }
}
