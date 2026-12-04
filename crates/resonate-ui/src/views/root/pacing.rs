use gpui::{App, Context};
use resonate_core::{Speed, SpeedPitch};
use resonate_engine::{Command, SpeedState};

use super::RootView;
use crate::Setting;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pace {
    Faster,
    Slower,
    Normal,
}

impl Pace {
    pub(crate) fn from(self, speed: Speed) -> Speed {
        match self {
            Self::Faster => speed.faster(),
            Self::Slower => speed.slower(),
            Self::Normal => Speed::NORMAL,
        }
    }
}

impl RootView {
    pub(crate) fn speed_now(&self, cx: &App) -> SpeedState {
        self.player_acted_on().read(cx).state().speed
    }

    pub(crate) fn pace(&mut self, pace: Pace, cx: &mut Context<Self>) {
        let chosen = self.speed_now(cx).chosen;

        self.set_speed(pace.from(chosen.speed), cx);
    }

    pub(crate) fn set_speed(&mut self, speed: Speed, cx: &mut Context<Self>) {
        let zone = self.zone_acted_on();

        self.send(Command::SetSpeed(speed), cx);
        self.store_for(zone, &Setting::Speed(speed), cx);
    }

    pub(crate) fn set_speed_pitch(&mut self, pitch: SpeedPitch, cx: &mut Context<Self>) {
        let zone = self.zone_acted_on();

        self.send(Command::SetSpeedPitch(pitch), cx);
        self.store_for(zone, &Setting::SpeedPitch(pitch), cx);
    }
}
