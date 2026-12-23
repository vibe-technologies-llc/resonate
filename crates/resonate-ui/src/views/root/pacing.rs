use gpui::{App, Context};
use resonate_core::{PlaybackSpeed, Speed, SpeedPitch};
use resonate_engine::{Command, SpeedState};

use super::RootView;
use crate::{Setting, views::transport::playback_options};

pub(crate) const CUSTOM_SPEED_STEP: u16 = 5;

pub(crate) fn speed_along(share: f32) -> Speed {
    let slowest = f32::from(Speed::SLOWEST.hundredths());
    let span = f32::from(Speed::FASTEST.hundredths()) - slowest;
    let step = f32::from(CUSTOM_SPEED_STEP);

    let stepped = (share.clamp(0.0, 1.0) * span / step).round() * step;

    Speed::clamped((slowest + stepped) as u16)
}

pub(crate) fn share_of(speed: Speed) -> f32 {
    let slowest = f32::from(Speed::SLOWEST.hundredths());
    let span = f32::from(Speed::FASTEST.hundredths()) - slowest;

    (f32::from(speed.hundredths()) - slowest) / span
}

pub(crate) fn speed_stepped(speed: Speed, faster: bool) -> Speed {
    let hundredths = speed.hundredths();

    Speed::clamped(if faster {
        hundredths.saturating_add(CUSTOM_SPEED_STEP)
    } else {
        hundredths.saturating_sub(CUSTOM_SPEED_STEP)
    })
}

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
        self.player_acted_on(cx).read(cx).state().speed
    }

    pub(crate) fn pace(&mut self, pace: Pace, cx: &mut Context<Self>) {
        let chosen = self.speed_now(cx).chosen;

        self.set_speed(pace.from(chosen.speed), cx);
    }

    pub(crate) fn set_speed(&mut self, speed: Speed, cx: &mut Context<Self>) {
        let zone = self.zone_acted_on(cx);

        self.send(Command::SetSpeed(speed), cx);
        self.store_for(zone, &Setting::Speed(speed), cx);
    }

    pub(crate) fn set_a_custom_speed(&mut self, speed: Speed, cx: &mut Context<Self>) {
        let now = self.speed_now(cx);
        let sleeping = self.player_acted_on(cx).read(cx).state().sleeping;
        let paced = SpeedState {
            chosen: PlaybackSpeed {
                speed,
                ..now.chosen
            },
            ..now
        };

        self.set_speed(speed, cx);
        self.menu.update(cx, |opened, _| {
            opened.remade(|menu| {
                if !menu.slides() {
                    return menu;
                }
                playback_options(menu.at_where_opened(), paced, sleeping)
                    .opened_on(menu.owner().cloned())
            });
        });
    }

    pub(crate) fn set_speed_pitch(&mut self, pitch: SpeedPitch, cx: &mut Context<Self>) {
        let zone = self.zone_acted_on(cx);

        self.send(Command::SetSpeedPitch(pitch), cx);
        self.store_for(zone, &Setting::SpeedPitch(pitch), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_custom_rail_runs_from_half_to_twice_in_twentieths() {
        assert_eq!(speed_along(0.0), Speed::SLOWEST);
        assert_eq!(speed_along(1.0), Speed::FASTEST);
        assert_eq!(speed_along(share_of(Speed::NORMAL)), Speed::NORMAL);
        assert_eq!(speed_along(0.57).hundredths(), 135);
        assert_eq!(speed_along(-3.0), Speed::SLOWEST);
        assert_eq!(speed_along(7.0), Speed::FASTEST);

        for speed in Speed::PRESETS {
            assert_eq!(speed_along(share_of(speed)), speed);
        }
    }

    #[test]
    fn a_key_on_the_custom_rail_moves_a_twentieth_and_stops_at_either_end() {
        assert_eq!(speed_stepped(Speed::NORMAL, true).hundredths(), 105);
        assert_eq!(speed_stepped(Speed::NORMAL, false).hundredths(), 95);
        assert_eq!(speed_stepped(Speed::FASTEST, true), Speed::FASTEST);
        assert_eq!(speed_stepped(Speed::SLOWEST, false), Speed::SLOWEST);
    }
}
