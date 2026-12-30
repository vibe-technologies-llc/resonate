use gpui::{App, BorrowAppContext, Context};
use resonate_core::{Balance, Volume, ZoneId};
use resonate_engine::{Command, NodeName};

use super::{RootView, VOLUME_SETTLE};
use crate::{ResonateApp, Setting, SettingChange};

impl RootView {
    pub(crate) fn volume_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        let current = self
            .muted_at(cx)
            .map_or_else(|| self.volume_now(cx), |muted_from| muted_from.get());

        self.set_volume(current + delta, cx);
    }

    pub(super) fn volume_now(&self, cx: &App) -> f32 {
        self.rails
            .read(cx)
            .volume_aimed()
            .unwrap_or_else(|| self.player.read(cx).state().volume.get())
    }

    pub(crate) fn muted_at(&self, cx: &App) -> Option<Volume> {
        self.rails
            .read(cx)
            .muted_from()
            .filter(|_| self.player.read(cx).state().volume == Volume::MUTE)
    }

    pub(crate) fn is_muted(&self, cx: &App) -> bool {
        self.muted_at(cx).is_some() || self.device_is_muted(cx)
    }

    pub(super) fn device_is_muted(&self, cx: &App) -> bool {
        self.player
            .read(cx)
            .state()
            .output
            .is_some_and(|output| output.device_muted)
    }

    pub(super) fn device_takes_the_volume(&self, cx: &App) -> bool {
        self.player
            .read(cx)
            .state()
            .output
            .is_some_and(|output| output.device_turned)
    }

    pub(crate) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if let Some(muted_from) = self.muted_at(cx) {
            self.set_volume(muted_from.get(), cx);
            return;
        }

        if self.device_takes_the_volume(cx) {
            let muted = self.device_is_muted(cx);

            self.send(Command::SetDeviceMute(!muted), cx);
            cx.notify();
            return;
        }

        let Ok(heard_at) = Volume::new(self.volume_now(cx).clamp(0.0, 1.0)) else {
            return;
        };

        if heard_at == Volume::MUTE {
            return;
        }

        self.rails.update(cx, |rails, _| rails.muted(heard_at));
        self.send(Command::SetVolume(Volume::MUTE), cx);
        cx.notify();
    }

    pub(crate) fn set_volume(&mut self, position: f32, cx: &mut Context<Self>) {
        let Ok(volume) = Volume::new(position.clamp(0.0, 1.0)) else {
            return;
        };

        self.rails.update(cx, |rails, _| rails.unmuted());
        self.send(Command::SetVolume(volume), cx);

        let zone = self.zone_shown(cx);
        let settled = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VOLUME_SETTLE).await;

            let stored = this.update(cx, |this, cx| this.keep_the_volume(cx));
            let _ = stored;
        });

        self.rails
            .update(cx, |rails, _| rails.aimed_at(zone, volume, settled));
    }

    pub(crate) fn keep_the_volume(&mut self, cx: &mut Context<Self>) {
        self.rails.update(cx, |rails, _| rails.settled());

        if let Some(volume) = self.volume_to_keep(cx) {
            self.store_for(ZoneId::FIRST, &Setting::Volume(volume), cx);
        }
    }

    pub(super) fn volume_to_keep(&self, cx: &mut App) -> Option<Volume> {
        let (zone, volume) = self.rails.update(cx, |rails, _| rails.volume_to_keep())?;
        zone.is_first().then_some(volume)
    }

    pub(crate) fn keep_the_volume_as_the_window_leaves(&mut self, cx: &mut App) {
        if let Some(volume) = self.volume_to_keep(cx) {
            self.settings_written
                .change(SettingChange::Store(Setting::Volume(volume)));
        }
    }

    pub(crate) fn balance_now(&self, cx: &App) -> Balance {
        self.rails
            .read(cx)
            .balance_aimed()
            .unwrap_or_else(|| self.player.read(cx).output_settings().balance)
    }

    pub(crate) fn set_balance(&mut self, balance: Balance, cx: &mut Context<Self>) {
        self.send(Command::SetBalance(balance), cx);

        let settled = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VOLUME_SETTLE).await;

            let stored = this.update(cx, |this, cx| this.keep_the_balance(cx));
            let _ = stored;
        });

        self.rails
            .update(cx, |rails, _| rails.balance_aimed_at(balance, settled));
    }

    pub(crate) fn keep_the_balance(&mut self, cx: &mut Context<Self>) {
        self.rails.update(cx, |rails, _| rails.balance_settled());

        if let Some(balance) = self.balance_to_keep(cx) {
            self.store(&Setting::Balance(balance), cx);
        }
    }

    pub(super) fn keep_the_balance_under(
        &mut self,
        output: Option<&NodeName>,
        cx: &mut Context<Self>,
    ) {
        let Some(balance) = self.balance_to_keep(cx) else {
            return;
        };

        let written = cx.update_global::<ResonateApp, _>(|global, _| {
            global.setups.stored(output, &Setting::Balance(balance))
        });

        self.forget_the_aimed_balance(cx);
        self.write_unredirected(&written, cx);
    }

    pub(crate) fn forget_the_aimed_balance(&mut self, cx: &mut App) {
        self.rails
            .update(cx, |rails, _| rails.forget_the_aimed_balance());
    }

    fn balance_to_keep(&self, cx: &mut App) -> Option<Balance> {
        self.rails.update(cx, |rails, _| rails.balance_to_keep())
    }

    pub(crate) fn keep_the_balance_as_the_window_leaves(&mut self, cx: &mut App) {
        if let Some(balance) = self.balance_to_keep(cx) {
            self.settings_written
                .change(SettingChange::Store(Setting::Balance(balance)));
        }
    }
}
