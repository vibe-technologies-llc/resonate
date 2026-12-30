use std::time::Duration;

use gpui::{
    AppContext as _, BorrowAppContext as _, Context, Entity, ParentElement as _, SharedString,
    Window,
};
use resonate_core::{ConfigKey, Switch};

use crate::{
    Notice, ResonateApp, Setting, SoloistShown, SpotifyQuality,
    icons::Icon,
    settings::{Online, SoloistKeyGiven},
    views::{
        field::Field,
        kit,
        root::RootView,
        settings::{Choice, Entered, Rows, SettingsFields, action, switch_row},
    },
    words,
};

const BUILD_LOOKED_FOR_EVERY: Duration = Duration::from_millis(400);
const BUILD_LOOKED_FOR_AT_MOST: u8 = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SoloistField {
    Key,
    Path,
    Device,
}

impl SoloistField {
    pub(crate) const ALL: [Self; 3] = [Self::Key, Self::Path, Self::Device];

    fn placeholder(self) -> &'static str {
        match self {
            Self::Key => words::settings_spotify::soloist_key_placeholder(),
            Self::Path => words::settings_spotify::soloist_path_placeholder(),
            Self::Device => words::settings_spotify::device_name_placeholder(),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Key => words::settings_spotify::soloist_key(),
            Self::Path => words::settings_spotify::soloist_path(),
            Self::Device => words::settings_spotify::device_name(),
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Key => "spotify-soloist-key",
            Self::Path => "spotify-soloist-path",
            Self::Device => "spotify-device",
        }
    }

    const fn nth(self) -> usize {
        match self {
            Self::Key => 0,
            Self::Path => 1,
            Self::Device => 2,
        }
    }

    fn held(self, online: &Online) -> String {
        match self {
            Self::Key => online.spotify_soloist_key.clone(),
            Self::Path => online.spotify_soloist_path.clone(),
            Self::Device => online.spotify_device.clone(),
        }
    }

    fn hold(self, online: &mut Online, given: String) {
        match self {
            Self::Key => online.spotify_soloist_key = given,
            Self::Path => online.spotify_soloist_path = given,
            Self::Device => online.spotify_device = given,
        }
    }

    fn setting(self, given: String) -> Setting {
        match self {
            Self::Key => Setting::SpotifySoloistKey(SoloistKeyGiven(given)),
            Self::Path => Setting::SpotifySoloistPath(given),
            Self::Device => Setting::SpotifyDevice(given),
        }
    }

    fn said(self, cleared: bool) -> &'static str {
        match (self, cleared) {
            (Self::Key, false) => words::settings_spotify::soloist_key_kept(),
            (Self::Key, true) => words::settings_spotify::soloist_key_cleared(),
            (Self::Path, false) => words::settings_spotify::soloist_path_kept(),
            (Self::Path, true) => words::settings_spotify::soloist_path_cleared(),
            (Self::Device, false) => words::settings_spotify::device_name_kept(),
            (Self::Device, true) => words::settings_spotify::device_name_cleared(),
        }
    }

    pub(crate) fn fields(
        online: &Online,
        window: &mut Window,
        cx: &mut Context<SettingsFields>,
    ) -> [Entity<Field>; 3] {
        Self::ALL.map(|named| {
            let field = cx.new(|cx| {
                let field = Field::new(move || named.placeholder(), window, cx);
                let mut field = match named {
                    Self::Key => field.masked(),
                    Self::Path | Self::Device => field,
                };

                field.hold(named.held(online), cx);
                field
            });

            SettingsFields::says_when_entered(&field, Entered::Soloist(named), cx);
            field
        })
    }
}

impl Choice for SpotifyQuality {
    const ALL: &'static [Self] = &SpotifyQuality::ALL;

    fn label(self) -> &'static str {
        match self {
            Self::Spotifys => words::settings_spotify::quality_spotifys_own(),
            Self::Normal => words::settings_spotify::quality_normal(),
            Self::High => words::settings_spotify::quality_high(),
            Self::VeryHigh => words::settings_spotify::quality_very_high(),
            Self::Lossless => words::settings_spotify::quality_lossless(),
        }
    }

    fn meaning(self) -> SharedString {
        SharedString::new_static(match self {
            Self::Spotifys => words::settings_spotify::quality_spotifys_own_meaning(),
            Self::Normal => words::settings_spotify::quality_normal_meaning(),
            Self::High => words::settings_spotify::quality_high_meaning(),
            Self::VeryHigh => words::settings_spotify::quality_very_high_meaning(),
            Self::Lossless => words::settings_spotify::quality_lossless_meaning(),
        })
    }
}

fn standing(shown: &SoloistShown) -> String {
    match shown {
        SoloistShown::Unoffered => words::settings_spotify::soloist_unoffered().to_owned(),
        SoloistShown::Missing => words::settings_spotify::soloist_missing().to_owned(),
        SoloistShown::Fetching => words::settings_spotify::soloist_fetching().to_owned(),
        SoloistShown::Stopped => words::settings_spotify::soloist_stopped().to_owned(),

        SoloistShown::Pairing { device } => {
            words::settings_spotify::soloist_pairing(device.as_str())
        }

        SoloistShown::Ready {
            build: Some(build),
            expires: Some(expires),
        } => words::settings_spotify::SoloistReady {
            build: build.as_str(),
            date: expires.day_month_and_year(),
        }
        .said(),
        SoloistShown::Ready { .. } => words::settings_spotify::soloist_running().to_owned(),
        SoloistShown::Expired {
            expired: Some(date),
        } => words::settings_spotify::soloist_lapsed_on(date.day_month_and_year()),

        SoloistShown::Expired { expired: None } => {
            words::settings_spotify::soloist_expired().to_owned()
        }

        SoloistShown::Failed => words::settings_spotify::soloist_failed().to_owned(),
    }
}

impl RootView {
    fn soloist_field(&self, named: SoloistField, cx: &gpui::App) -> Entity<Field> {
        self.settings_fields.read(cx).spotify_soloist[named.nth()].clone()
    }

    fn soloist_is_on(cx: &gpui::App) -> bool {
        cx.global::<ResonateApp>().online.spotify_soloist
    }

    fn soloist_moved(&mut self, cx: &mut Context<Self>) {
        self.the_sources_moved(cx);
    }

    fn soloist_fetched(&mut self, cx: &mut Context<Self>) {
        if Self::soloist_is_on(cx)
            && let Some(connecting) = cx.global::<ResonateApp>().connecting.clone()
        {
            connecting.start();
        }

        self.the_sources_moved(cx);
    }

    pub(crate) fn soloist_given(
        &mut self,
        named: SoloistField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let given = self
            .soloist_field(named, cx)
            .read(cx)
            .text()
            .trim()
            .to_owned();

        self.soloist_field(named, cx)
            .clone()
            .update(cx, |field, cx| field.hold(given.clone(), cx));
        cx.update_global::<ResonateApp, _>(|global, _| {
            named.hold(&mut global.online, given.clone());
        });

        let said = named.said(given.is_empty());

        self.store(&named.setting(given), cx);
        self.report(Notice::Done(said.to_owned()), cx);
        self.soloist_moved(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn give_what_is_typed_of_soloist(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        for named in SoloistField::ALL {
            let field = self.soloist_field(named, cx).read(cx);
            let typed_apart = field.is_focused(window)
                && field.text().trim() != named.held(&cx.global::<ResonateApp>().online);

            if typed_apart {
                self.soloist_given(named, window, cx);
                return true;
            }
        }
        false
    }

    pub(super) fn put_back_soloist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for named in SoloistField::ALL {
            let stored = named.held(&cx.global::<ResonateApp>().online);
            let field = self.soloist_field(named, cx).clone();

            if field.read(cx).is_focused(window) {
                field.update(cx, |field, cx| field.hold(stored, cx));
            }
        }
    }

    pub(super) fn turn_spotify_soloist(&mut self, on: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.spotify_soloist = on);
        self.store(&Setting::Switched(Switch::SpotifySoloist, on), cx);
        self.the_sources_moved(cx);
        cx.notify();
    }

    pub(super) fn even_out_spotify(&mut self, on: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.spotify_normalise = on);
        self.store(&Setting::Switched(Switch::SpotifyNormalise, on), cx);
        self.soloist_moved(cx);
        cx.notify();
    }

    fn choose_spotify_quality(&mut self, quality: SpotifyQuality, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.spotify_quality = quality);
        self.store(&Setting::SpotifyQuality(quality), cx);
        self.soloist_moved(cx);
        cx.notify();
    }

    pub(crate) fn forget_soloist(&mut self, cx: &mut Context<Self>) {
        for named in SoloistField::ALL {
            self.soloist_field(named, cx)
                .clone()
                .update(cx, |field, cx| field.hold(String::new(), cx));
            cx.update_global::<ResonateApp, _>(|global, _| {
                named.hold(&mut global.online, String::new());
            });
        }

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.spotify_soloist = false;
            global.online.spotify_quality = SpotifyQuality::default();
            global.online.spotify_normalise = true;
        });

        for key in [
            ConfigKey::SpotifySoloist,
            ConfigKey::SpotifySoloistKey,
            ConfigKey::SpotifySoloistPath,
            ConfigKey::SpotifyQuality,
            ConfigKey::SpotifyNormalise,
            ConfigKey::SpotifyDevice,
        ] {
            self.forget(key, cx);
        }

        self.the_sources_moved(cx);
    }

    fn fetch_soloist(&mut self, cx: &mut Context<Self>) {
        let Some(connecting) = cx.global::<ResonateApp>().connecting.clone() else {
            return;
        };

        if self.settings_pane.read(cx).accounts.spotify.fetching {
            return;
        }

        self.settings_pane
            .update(cx, |pane, _| pane.accounts.spotify.fetching = true);
        cx.notify();

        let task = cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move { connecting.fetch() })
                .await;
            let told = this.update(cx, |this, cx| {
                this.settings_pane
                    .update(cx, |pane, _| pane.accounts.spotify.fetching = false);
                this.report(
                    if fetched {
                        Notice::Done(words::settings_spotify::soloist_fetched().to_owned())
                    } else {
                        Notice::Trouble(words::settings_spotify::soloist_not_fetched().to_owned())
                    },
                    cx,
                );

                if fetched {
                    this.soloist_fetched(cx);
                }

                cx.notify();
            });
            let _ = told;
        });

        self.settings_pane
            .update(cx, |pane, _| pane.accounts.spotify.fetch_task = task);
    }

    fn look_again_for_the_build(&mut self, unread: bool, cx: &mut Context<Self>) {
        if !unread {
            self.settings_pane
                .update(cx, |pane, _| pane.accounts.spotify.rereads = 0);
            return;
        }

        let state = &self.settings_pane.read(cx).accounts.spotify;

        if state.rereads >= BUILD_LOOKED_FOR_AT_MOST {
            return;
        }

        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BUILD_LOOKED_FOR_EVERY).await;

            let told = this.update(cx, |_, cx| cx.notify());
            let _ = told;
        });

        self.settings_pane.update(cx, |pane, _| {
            pane.accounts.spotify.rereads += 1;
            pane.accounts.spotify.reread = task;
        });
    }

    pub(super) fn spotify_playing(&mut self, rows: Rows, cx: &mut Context<Self>) -> Rows {
        let app = cx.global::<ResonateApp>();
        let shown = app
            .connecting
            .as_ref()
            .map_or(SoloistShown::Unoffered, |connecting| {
                connecting.shown().soloist
            });

        if shown == SoloistShown::Unoffered {
            return rows.note(words::settings_spotify::soloist_unoffered());
        }

        let build_unread = matches!(
            shown,
            SoloistShown::Ready { build: None, .. } | SoloistShown::Ready { expires: None, .. }
        );

        self.look_again_for_the_build(build_unread, cx);

        let app = cx.global::<ResonateApp>();
        let online = &app.online;
        let on = online.spotify_soloist;
        let normalise = online.spotify_normalise;
        let quality = online.spotify_quality;
        let reachable = online.enabled;
        let fetching = self.settings_pane.read(cx).accounts.spotify.fetching
            || shown == SoloistShown::Fetching;
        let fetched = !matches!(shown, SoloistShown::Missing);
        let standing = standing(&shown);

        let mut body = rows.child(self.in_the_ring(
            "spotify-soloist",
            switch_row(
                words::settings_spotify::play_through_soloist(),
                words::settings_spotify::play_through_soloist_off(),
                on,
                "spotify-soloist",
            ),
            move |this, _, cx| this.turn_spotify_soloist(!on, cx),
            cx,
        ));

        for named in SoloistField::ALL {
            body = body.child(kit::field(
                named.label(),
                self.text_field(
                    named.id(),
                    &self.soloist_field(named, cx),
                    |this, window, cx| this.leave_the_account(window, cx),
                    cx,
                ),
            ));
        }

        body.child(kit::action_row().child(action(
            "spotify-soloist-fetch",
            match (fetching, fetched) {
                (true, _) => words::settings_spotify::fetching_soloist(),
                (false, true) => words::settings_spotify::fetch_again(),
                (false, false) => words::settings_spotify::fetch_soloist(),
            },
            Icon::Download,
            fetching || !reachable,
            |this, _, cx| this.fetch_soloist(cx),
            self,
            cx,
        )))
        .child(
            self.choices("spotify-quality", quality, cx, |this, quality, cx| {
                this.choose_spotify_quality(quality, cx);
            }),
        )
        .child(self.in_the_ring(
            "spotify-normalise",
            switch_row(
                words::settings_spotify::even_out_loudness(),
                words::settings_spotify::even_out_loudness_off(),
                normalise,
                "spotify-normalise",
            ),
            move |this, _, cx| this.even_out_spotify(!normalise, cx),
            cx,
        ))
        .note(standing)
        .note(words::settings_spotify::soloist_key_note())
        .note(words::settings_spotify::quality_note())
        .note(words::settings_spotify::soloist_note())
    }
}
