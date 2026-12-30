use std::sync::Arc;

use gpui::{App, Context, GlobalContext};
use resonate_core::{MediaLocation, SetupName, ZoneId};
use resonate_engine::{Command, NodeName, Room, Sources, read_impulse};

use super::RootView;
use crate::{
    ConfigKey, OutputSetup, ResonateApp, Setting,
    setups::{Target, processing_published},
};

impl RootView {
    pub(crate) fn output_of_the_zone(&self, zone: ZoneId, cx: &App) -> Option<NodeName> {
        let player = self.zones.read(cx).player_of(zone)?;
        let sink = player.read(cx).sink_in_use()?.clone();

        Some(cx.global::<ResonateApp>().setups.owner_of(&sink))
    }

    pub(crate) fn output_shown(&self, cx: &App) -> Option<NodeName> {
        self.output_of_the_zone(self.zone_shown(cx), cx)
    }

    pub(crate) fn wear_the_setup_of(&mut self, zone: ZoneId, cx: &mut Context<Self>) {
        let Some(player) = self.zones.read(cx).player_of(zone) else {
            return;
        };
        let output = self.output_of_the_zone(zone, cx);
        let (started_on, published) = {
            let settings = player.read(cx).output_settings();
            (settings.sink.clone(), processing_published(settings))
        };
        let held = &cx.global::<ResonateApp>().setups;

        let wearing = held.worn_by(zone, started_on.as_ref());

        if wearing.is_of(&held.target(output.as_ref())) {
            return;
        }

        if zone == self.zone_shown(cx) {
            self.keep_the_balance_under(wearing.output.as_ref(), cx);
        }

        let target = cx.global::<ResonateApp>().setups.target(output.as_ref());

        tracing::debug!(
            %zone,
            setup = target.wearing.setup.as_ref().map(SetupName::as_str),
            "a zone wears the setup chosen for its output"
        );

        for command in target.processing.commands_from(published) {
            self.send_to(zone, command, cx);
        }

        if wearing.room != target.wearing.room {
            self.wear_the_room(zone, target.wearing.room.clone(), cx);
        }

        self.send_the_curves_to(zone, cx);
        self.worn(zone, target, cx);
    }

    fn worn(&mut self, zone: ZoneId, target: Target, cx: &mut Context<Self>) {
        let shown = zone == self.zone_shown(cx);
        let room = target.wearing.room.clone();

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.setups.wear(zone, target.wearing);

            if shown {
                global.convolution = room.response;
                global.speaker_angle = room.speakers.angle;
                global.speaker_elevation = room.speakers.elevation;
                global.head_yaw = room.speakers.yaw;
            }
        });
        cx.notify();
    }

    pub(crate) fn show_the_room_worn(&mut self, cx: &mut Context<Self>) {
        let zone = self.zone_shown(cx);
        let Some(player) = self.zones.read(cx).player_of(zone) else {
            return;
        };
        let started_on = player.read(cx).output_settings().sink.clone();

        cx.update_global::<ResonateApp, _>(|global, _| {
            let room = global.setups.worn_by(zone, started_on.as_ref()).room;

            global.convolution = room.response;
            global.speaker_angle = room.speakers.angle;
            global.speaker_elevation = room.speakers.elevation;
            global.head_yaw = room.speakers.yaw;
        });
    }

    fn wear_the_room(&mut self, zone: ZoneId, room: Room, cx: &mut Context<Self>) {
        let Some(response) = room.response else {
            self.send_to(zone, Command::SetConvolution(None), cx);
            return;
        };
        let speakers = room.speakers;

        let read = cx.background_executor().spawn(async move {
            read_impulse(
                &Sources::local(),
                &MediaLocation::local(&response),
                speakers,
            )
        });

        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(impulse) => {
                    this.send_to(zone, Command::SetConvolution(impulse.map(Arc::new)), cx);
                }

                Err(error) => {
                    tracing::warn!(%error, "the room of a setup could not be read, so it plays uncorrected");
                    this.send_to(zone, Command::SetConvolution(None), cx);
                }
            });
        })
        .detach();
    }

    fn send_the_curves_to(&mut self, zone: ZoneId, cx: &mut Context<Self>) {
        let bindings = cx.global::<ResonateApp>().setups.bindings_in_force();

        self.equaliser.update(cx, |model, _| model.worn(bindings));

        let equalisation = self.equaliser.read(cx).equalisation();

        self.send_to(zone, Command::SetEqualisation(Arc::new(equalisation)), cx);
        self.follow_the_binding(cx);
    }

    pub(crate) fn wear_the_setups_chosen(&mut self, cx: &mut Context<Self>) {
        let zones: Vec<ZoneId> = self.zones.read(cx).ids().collect();

        for zone in zones {
            self.wear_the_setup_of(zone, cx);
        }
    }

    pub(crate) fn redirected(
        &mut self,
        zone: ZoneId,
        setting: &Setting,
        cx: &mut Context<Self>,
    ) -> Setting {
        let output = self.output_of_the_zone(zone, cx);

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.setups.stored(output.as_ref(), setting)
        })
    }

    pub(crate) fn redirected_forgetting(
        &mut self,
        key: ConfigKey,
        cx: &mut Context<Self>,
    ) -> Option<Setting> {
        let output = self.output_shown(cx);

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.setups.forgotten(output.as_ref(), key)
        })
    }

    pub(crate) fn keep_the_setups(
        &mut self,
        changed: resonate_core::Result<Setting>,
        cx: &mut Context<Self>,
    ) -> resonate_core::Result<()> {
        let setting = changed?;

        self.write_unredirected(&setting, cx);
        self.wear_the_setups_chosen(cx);
        Ok(())
    }

    pub(crate) fn setup_in_force_shown(&self, cx: &App) -> Option<(NodeName, OutputSetup)> {
        let output = self.output_shown(cx)?;
        let setup = cx.global::<ResonateApp>().setups.in_force_for(&output);

        Some((output, setup))
    }
}
