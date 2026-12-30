use gpui::{App, Context, Entity, ScrollStrategy, prelude::*};
use resonate_core::{ArtistsDrawn, ZoneId};
use resonate_engine::{Command, Counting};
use resonate_library::Track;

use super::{Pane, PlayingRow, RootView, somewhere_in, unsaved};
use crate::{
    ConfigKey, Notice, PlayerModel, ResonateApp, Setting, SettingChange,
    toast::{self},
};

impl RootView {
    pub(crate) fn count_a_play(
        &mut self,
        id: ZoneId,
        player: &Entity<PlayerModel>,
        cx: &mut Context<Self>,
    ) {
        let (state, queue) = {
            let model = player.read(cx);
            (model.state().clone(), model.queue())
        };

        let Some(counting) = self
            .zones
            .update(cx, |zones, _| zones.heard(id, &state, &queue))
        else {
            return;
        };

        self.library.update(cx, |library, cx| match counting {
            Counting::Counts(played) => library.track_heard(played, cx),
            Counting::Hears(played) => library.track_hearing(played.heard, cx),
            Counting::Settles(played) => library.track_settled(played.heard, cx),
            Counting::Passes(heard) => library.track_passed(heard, cx),
        });
    }

    pub(crate) fn keep_the_queue(
        &mut self,
        id: ZoneId,
        player: &Entity<PlayerModel>,
        cx: &mut Context<Self>,
    ) {
        if !self.library.read(cx).resumes() {
            return;
        }

        let (state, queued) = {
            let model = player.read(cx);
            (model.state().clone(), model.queued())
        };

        let Some(keep) = self
            .zones
            .update(cx, |zones, _| zones.queue_to_keep(id, &state, &queued))
        else {
            return;
        };

        self.library
            .update(cx, |library, cx| library.keep_the_queue(id, keep, cx));
    }

    pub(crate) fn follow_the_playing_row(
        &mut self,
        player: &Entity<PlayerModel>,
        cx: &mut Context<Self>,
    ) {
        let playing = PlayingRow::of(player.read(cx).state());
        let shown = self.pane == Pane::Queue;

        if self
            .queue
            .update(cx, |queue, _| queue.follows(playing, shown))
            .is_none()
        {
            return;
        }

        self.lift_the_playing_row(cx);
    }

    pub(super) fn lift_the_playing_row(&self, cx: &App) {
        if let Some(top) = self.queue_parts(cx).opens_at() {
            self.queue
                .read(cx)
                .rows()
                .scroll_to_item_strict(top, ScrollStrategy::Top);
        }
    }

    pub(super) fn noticed(cx: &App) -> bool {
        toast::is_showing(cx)
    }

    pub(crate) fn zone_acted_on(&self, cx: &App) -> ZoneId {
        self.zones.read(cx).acted_on()
    }

    pub(crate) fn player_acted_on(&self, cx: &App) -> Entity<PlayerModel> {
        self.zones
            .read(cx)
            .player_acted_on()
            .unwrap_or_else(|| self.player.clone())
    }

    pub(crate) fn act_on_the_zone(
        &mut self,
        zone: ZoneId,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        let Some(around) = self.zones.update(cx, |zones, _| zones.aim_at(zone)) else {
            tracing::debug!(%zone, "the zone acted on was taken away before its rows were read");
            return;
        };

        act(self, cx);
        self.zones.update(cx, |zones, _| zones.aim_back(around));
    }

    pub(crate) fn acting_on_another_zone(&self, cx: &App) -> bool {
        self.zones.read(cx).acting_on_another_zone()
    }

    pub(crate) fn send(&self, command: Command, cx: &mut Context<Self>) {
        if self.sent_to_spotify(&command, cx) {
            return;
        }

        self.send_to(self.zone_acted_on(cx), command, cx);
    }

    pub(crate) fn send_to(&self, zone: ZoneId, command: Command, cx: &mut Context<Self>) {
        if matches!(command, Command::SetShuffle(true)) && self.refuses_to_shuffle(zone, cx) {
            return;
        }

        let command = match command {
            Command::Load {
                items,
                start_at,
                autoplay,
            } => Command::Load {
                items: self.with_the_versions_chosen(items, cx),
                start_at,
                autoplay,
            },
            Command::Insert { items, at, play } => Command::Insert {
                items: self.with_the_versions_chosen(items, cx),
                at,
                play,
            },
            other => other,
        };
        let kind = command.kind();

        self.settles_what_is_waiting(zone, &command, cx);

        if let Err(error) = Self::zones(cx).send(zone, command) {
            tracing::warn!(%error, command = ?kind, "the engine refused a command");

            let said = self.refused(&error, cx);

            toast::tell(Notice::Trouble(said), cx);
        }
    }

    fn settles_what_is_waiting(&self, zone: ZoneId, command: &Command, cx: &mut Context<Self>) {
        let (replaces, starts) = match command {
            Command::Load { autoplay, .. } => (true, *autoplay),
            Command::Insert { play, .. } => (false, *play),
            _ => return,
        };
        let queued_at =
            (zone == self.zone_acted_on(cx)).then(|| self.player_acted_on(cx).read(cx).queued_at());

        self.gathering.update(cx, |gathering, _| {
            if replaces {
                gathering.played_at_once(zone);
            }

            if let Some(queued_at) = queued_at
                && starts
            {
                gathering.starts_over(zone, queued_at);
            }
        });
    }

    pub(crate) fn send_by_position(&self, command: Command, cx: &mut Context<Self>) {
        self.player_acted_on(cx).read(cx).send_by_position(command);
    }

    pub(crate) fn send_by_position_at(
        &self,
        revision: u64,
        command: Command,
        cx: &mut Context<Self>,
    ) {
        self.player_acted_on(cx)
            .read(cx)
            .send_by_position_at(revision, command);
    }

    pub(crate) fn report(&self, notice: Notice, cx: &mut Context<Self>) {
        toast::tell(notice, cx);
    }

    pub(crate) fn plays_in_order(&self, cx: &mut Context<Self>) {
        self.send(Command::SetShuffle(false), cx);
    }

    pub(crate) fn play_shuffled(&mut self, tracks: &[Track], cx: &mut Context<Self>) {
        self.play(tracks, somewhere_in(tracks.len()), cx);
        self.send(Command::SetShuffle(true), cx);
    }

    pub(crate) fn draw_the_artists_as(&mut self, drawn: ArtistsDrawn, cx: &mut Context<Self>) {
        if self.shows.artists == drawn {
            return;
        }

        self.shows.artists = drawn;
        cx.update_global::<ResonateApp, _>(|global, _| global.artists_drawn = drawn);
        self.store(&Setting::ArtistsDrawn(drawn), cx);
        cx.notify();
    }

    pub(crate) fn store(&mut self, setting: &Setting, cx: &mut Context<Self>) {
        self.store_for(self.zone_shown(cx), setting, cx);
    }

    pub(super) fn store_for(&mut self, zone: ZoneId, setting: &Setting, cx: &mut Context<Self>) {
        if crate::settings::is_the_zones_own(setting.key()) && !zone.is_first() {
            return;
        }

        let written = self.redirected(zone, setting, cx);

        self.write_unredirected(&written, cx);
    }

    pub(crate) fn write_unredirected(&mut self, setting: &Setting, cx: &mut Context<Self>) {
        self.settings_written
            .change(SettingChange::Store(setting.clone()));
        self.write_the_settings(cx);
    }

    pub(crate) fn forget(&mut self, key: ConfigKey, cx: &mut Context<Self>) {
        if crate::settings::is_the_zones_own(key) && !self.zone_shown(cx).is_first() {
            return;
        }
        match self.redirected_forgetting(key, cx) {
            Some(written) => self.write_unredirected(&written, cx),

            None => {
                self.settings_written.change(SettingChange::Forget(key));
                self.write_the_settings(cx);
            }
        }
    }

    pub(super) fn write_the_settings(&mut self, cx: &mut Context<Self>) {
        let Some(landed) = self.settings_written.next_batch() else {
            return;
        };

        cx.spawn(async move |this, cx| {
            let written = landed.await;
            let landed = this.update(cx, |this, cx| {
                this.settings_written.landed();

                if let Some(notice) = unsaved(written) {
                    toast::tell(notice, cx);
                }

                this.write_the_settings(cx);
            });
            let _ = landed;
        })
        .detach();
    }
}
