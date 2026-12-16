use gpui::{App, Context};
use resonate_core::{Volume, ZoneId};
use resonate_engine::Command;

use super::{RootView, VOLUME_SETTLE};
use crate::{Setting, SettingChange};

impl RootView {
    pub(crate) fn volume_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        if self.switcher.spotify_chosen() {
            self.spotify_volume(self.spotify_volume_now() + delta, cx);
            return;
        }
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
        if self.switcher.spotify_chosen() {
            self.spotify_volume(position, cx);
            return;
        }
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
}
