use gpui::{BorrowAppContext as _, Context, ParentElement as _};
use resonate_providers::{Backends, Role, Roles};

use crate::{
    ConfigKey, ResonateApp, ServiceRoles, Setting,
    views::{
        kit,
        root::RootView,
        settings::{Rows, switch_row},
    },
    words,
};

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
    fn reachable_services(cx: &Context<Self>) -> Vec<ServiceRoles> {
        let app = cx.global::<ResonateApp>();

        app.reaches_services
            .as_ref()
            .map(|reaches| reaches(&app.online))
            .unwrap_or_default()
    }

    fn turn_a_backend(
        &mut self,
        service: &ServiceRoles,
        role: Role,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let held = cx
            .global::<ResonateApp>()
            .online
            .backends
            .chosen(&service.scheme)
            .and(service.offered);
        let roles = with(held, role, on);
        let scheme = service.scheme.clone();

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.backends.choose(&scheme, roles);
        });
        self.store(&Setting::Roles { scheme, roles }, cx);
        self.the_sources_moved(cx);
        cx.notify();
    }

    pub(crate) fn put_the_backends_back(&mut self, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.backends = Backends::default();
        });
        self.forget(ConfigKey::Backends, cx);
        self.the_sources_moved(cx);
    }

    pub(super) fn backends_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let services = Self::reachable_services(cx);
        let mut body = kit::rows();

        if services.is_empty() {
            return body.note(words::settings_backends::none_reachable());
        }

        for service in services {
            let chosen = cx
                .global::<ResonateApp>()
                .online
                .backends
                .chosen(&service.scheme)
                .and(service.offered);

            for role in [Role::Stream, Role::Download] {
                if !service.offered.has(role) {
                    continue;
                }

                let on = chosen.has(role);
                let id = id_of(&service.scheme, role);
                let (label, under) = match role {
                    Role::Stream => (
                        words::settings_backends::stream_from(service.title),
                        words::settings_backends::stream_under(),
                    ),
                    Role::Download => (
                        words::settings_backends::download_from(service.title),
                        words::settings_backends::download_under(),
                    ),
                };
                let moved = service.clone();

                body = body.child(self.in_the_ring_at(
                    id.clone(),
                    switch_row(label, under, on, id),
                    move |this, _, cx| this.turn_a_backend(&moved, role, !on, cx),
                    cx,
                ));
            }

            if !chosen.any() {
                body = body.note(words::settings_backends::turned_off(service.title));
            }
        }
        body
    }
}
