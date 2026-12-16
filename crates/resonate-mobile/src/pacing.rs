use std::sync::atomic::Ordering;

use resonate_core::{PlaybackSpeed, Speed, SpeedPitch, ZoneId};
use resonate_engine::{Command, SpeedState};
use rusqlite::params;

use crate::{
    Error, MobilePlayer, Result, StoreOp,
    catalog::Catalog,
    zoning::{KeptZone, Zoned},
};

const PITCH_KEPT: u8 = 0;
const PITCH_MOVED_AS_A_TAPE: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SpeedHold {
    Party,
    ListeningTest,
    Stream,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pace {
    pub(crate) speed: f64,
    pub(crate) pitch_follows_speed: bool,
    pub(crate) speed_heard: f64,
    pub(crate) speed_held: Option<SpeedHold>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeptSpeed {
    pub(crate) hundredths: u16,
    pub(crate) pitch: u8,
}

impl KeptSpeed {
    pub(crate) const fn of(chosen: PlaybackSpeed) -> Self {
        Self {
            hundredths: chosen.speed.hundredths(),
            pitch: match chosen.pitch {
                SpeedPitch::Kept => PITCH_KEPT,
                SpeedPitch::Tape => PITCH_MOVED_AS_A_TAPE,
            },
        }
    }

    pub(crate) fn chosen(self) -> PlaybackSpeed {
        PlaybackSpeed {
            speed: Speed::from_hundredths(self.hundredths).unwrap_or(Speed::NORMAL),
            pitch: if self.pitch == PITCH_MOVED_AS_A_TAPE {
                SpeedPitch::Tape
            } else {
                SpeedPitch::Kept
            },
        }
    }
}

const fn pitch_following(follows: bool) -> SpeedPitch {
    if follows {
        SpeedPitch::Tape
    } else {
        SpeedPitch::Kept
    }
}

#[uniffi::export]
pub fn speed_steps() -> Vec<f64> {
    Speed::STEPS.into_iter().map(Speed::rate).collect()
}

#[uniffi::export]
impl MobilePlayer {
    pub fn set_speed(&self, rate: f64) -> Result<()> {
        let speed = Speed::from_rate(rate).ok_or(Error::SpeedOutOfRange { rate })?;

        self.paced(Command::SetSpeed(speed), |chosen| PlaybackSpeed {
            speed,
            ..chosen
        })
    }

    pub fn set_pitch_follows_speed(&self, follows: bool) -> Result<()> {
        let pitch = pitch_following(follows);

        self.paced(Command::SetSpeedPitch(pitch), |chosen| PlaybackSpeed {
            pitch,
            ..chosen
        })
    }
}

impl MobilePlayer {
    fn paced(
        &self,
        command: Command,
        choose: impl FnOnce(PlaybackSpeed) -> PlaybackSpeed,
    ) -> Result<()> {
        let id = self.playing.shown();
        let zoned = self.playing.zoned(id)?;
        let _keeping = zoned.keeping.lock();
        let name = self
            .playing
            .zones()?
            .zone(id)
            .ok_or(Error::NoZone { zone: id.get() })?
            .name;

        self.playing.send_to(id, command)?;

        let chosen = choose(*zoned.speed.lock());

        self.catalog.keep_speed(&KeptZone {
            speed: chosen,
            ..zoned.kept(id, &name)
        })?;
        *zoned.speed.lock() = chosen;
        Ok(())
    }

    pub(crate) fn pace_of(&self, zone: ZoneId, zoned: &Zoned, speed: SpeedState) -> Pace {
        Pace {
            speed: speed.chosen.speed.rate(),
            pitch_follows_speed: speed.chosen.pitch == SpeedPitch::Tape,
            speed_heard: speed.heard.rate(),
            speed_held: speed.held.then(|| self.hold_of(zone, zoned)),
        }
    }

    fn hold_of(&self, zone: ZoneId, zoned: &Zoned) -> SpeedHold {
        if self.party_seated_on(zone) {
            SpeedHold::Party
        } else if zoned.auditioning.load(Ordering::Acquire) {
            SpeedHold::ListeningTest
        } else {
            SpeedHold::Stream
        }
    }

    pub(crate) fn auditioned(&self, auditioning: bool) {
        if let Ok(zoned) = self.playing.zoned(self.playing.shown()) {
            zoned.auditioning.store(auditioning, Ordering::Release);
        }
    }
}

impl Catalog {
    pub(crate) fn keep_speed(&self, zone: &KeptZone) -> Result<()> {
        let kept = KeptSpeed::of(zone.speed);

        self.0
            .lock()
            .execute(
                "INSERT INTO zones(id, name, route, volume, renderer, renderer_name, speed, pitch) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(id) DO UPDATE SET speed = excluded.speed, pitch = excluded.pitch",
                params![
                    zone.id.get(),
                    zone.name,
                    zone.route,
                    zone.volume.get(),
                    zone.renderer.as_ref().map(|renderer| renderer.node.as_str()),
                    zone.renderer.as_ref().map(|renderer| renderer.name.as_str()),
                    kept.hundredths,
                    kept.pitch,
                ],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use rusqlite::{Connection, functions::FunctionFlags};

    use super::*;
    use crate::{
        Transport,
        abx::{TestedDither, TestedSetting},
        catalog::{MIGRATIONS, refolding_on},
        harness::{CatalogFile, Harness},
    };

    const SETTING_TEST_TRIALS: u32 = 4;

    fn paced_at(harness: &Harness, speed: f64, follows: bool) -> crate::Snapshot {
        harness.settled(|snapshot| {
            snapshot.speed == speed
                && snapshot.speed_heard == speed
                && snapshot.pitch_follows_speed == follows
        })
    }

    #[test]
    fn the_steps_offered_are_the_desktops_from_half_to_twice() {
        let steps = speed_steps();

        assert_eq!(steps, vec![0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0]);
    }

    #[test]
    fn a_speed_and_its_pitch_reach_the_zone_shown_and_the_snapshot_says_what_is_heard() {
        let harness = Harness::new();

        let untouched = harness.player.snapshot().expect("a snapshot");

        harness.player.set_speed(1.5).expect("a speed chosen");
        harness
            .player
            .set_pitch_follows_speed(true)
            .expect("the pitch chosen");

        let paced = paced_at(&harness, 1.5, true);
        let first_zone = harness
            .player
            .playing
            .player_of(ZoneId::FIRST)
            .expect("the first zone")
            .state()
            .speed
            .chosen;

        assert_eq!(
            (
                untouched.speed,
                untouched.speed_heard,
                untouched.pitch_follows_speed
            ),
            (1.0, 1.0, false)
        );
        assert_eq!(paced.speed_held, None);
        assert_eq!(
            first_zone,
            PlaybackSpeed {
                speed: Speed::from_hundredths(150).expect("a speed"),
                pitch: SpeedPitch::Tape,
            }
        );
    }

    #[test]
    fn a_speed_outside_half_to_twice_is_refused_in_a_sentence_and_nothing_moves() {
        let harness = Harness::new();

        let refused = harness.player.set_speed(2.5);
        let not_a_number = harness.player.set_speed(f64::NAN);
        let kept = harness.player.catalog.kept_zones().expect("read");

        assert!(matches!(refused, Err(Error::SpeedOutOfRange { .. })));
        assert!(matches!(not_a_number, Err(Error::SpeedOutOfRange { .. })));
        assert_eq!(
            refused.err().map(|error| error.to_string()).as_deref(),
            Some("A speed is from 0.5× to 2× the song's own, not 2.50×")
        );
        assert!(kept.is_empty());
    }

    #[test]
    fn each_zone_reopens_at_the_speed_and_pitch_it_was_left_at() {
        let file = CatalogFile::new();

        let kitchen = {
            let harness = Harness::launched_over(&file);
            let kitchen = harness
                .player
                .zone_added("Kitchen", 0, String::new())
                .expect("a second zone")
                .id;

            harness.player.set_speed(1.25).expect("the first quicker");
            harness
                .player
                .show_zone(kitchen.get())
                .expect("the kitchen shown");
            harness.player.set_speed(0.75).expect("the kitchen slower");
            harness
                .player
                .set_pitch_follows_speed(true)
                .expect("the kitchen as a tape");
            paced_at(&harness, 0.75, true);
            harness.player.shutdown().expect("shut down");
            kitchen
        };

        let harness = Harness::launched_over(&file);

        let first = paced_at(&harness, 1.25, false);

        harness
            .player
            .show_zone(kitchen.get())
            .expect("the kitchen shown");

        let second = paced_at(&harness, 0.75, true);

        assert_eq!(first.zone, ZoneId::FIRST.get());
        assert_eq!(second.zone, kitchen.get());
    }

    #[test]
    fn a_setting_test_holds_the_speed_at_normal_and_says_so_until_it_ends() {
        let harness = Harness::sounding();

        harness.resumed("ab", 0, 0);
        harness.player.set_speed(1.5).expect("a speed chosen");
        harness.player.play().expect("played");
        harness.settled(|snapshot| {
            snapshot.transport == Transport::Playing && snapshot.speed_heard == 1.5
        });

        let test = harness.player.begin_setting_test(
            TestedSetting::Dither {
                a: TestedDither::Shaped,
                b: TestedDither::Off,
            },
            SETTING_TEST_TRIALS,
        );

        assert!(test.is_ok());

        let held = harness
            .settled(|snapshot| snapshot.speed_held.is_some() && snapshot.speed_heard == 1.0);

        harness.player.end_listening_test().expect("the test ended");

        let free = harness
            .settled(|snapshot| snapshot.speed_held.is_none() && snapshot.speed_heard == 1.5);

        assert_eq!(held.speed_held, Some(SpeedHold::ListeningTest));
        assert_eq!((held.speed, free.speed), (1.5, 1.5));
    }

    #[test]
    fn a_catalog_from_before_zones_kept_their_speed_keeps_its_zones_at_the_normal_speed() {
        let path = env::temp_dir().join(format!(
            "resonate-mobile-speeds-{}-{}.sqlite",
            process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("a clock")
                .as_nanos()
        ));
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == crate::catalog::ZONES_KEEP_THEIR_SPEED)
            .expect("a step of the chain");
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");
        refolding_on(&connection).expect("the refold");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO zones (id, name, route, volume) VALUES (2, 'Kitchen', 'v1:usb:dac', 0.5)",
            )
            .expect("a zone of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(before).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let kept = opened.kept_zones().expect("the zones");
        let too_fast = opened.0.lock().execute("UPDATE zones SET speed = 201", []);
        let no_such_pitch = opened.0.lock().execute("UPDATE zones SET pitch = 2", []);

        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "Kitchen");
        assert_eq!(kept[0].volume.get(), 0.5);
        assert_eq!(kept[0].speed, PlaybackSpeed::NORMAL);
        assert!(too_fast.is_err());
        assert!(no_such_pitch.is_err());

        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_kept_speed_reads_back_what_it_wrote_and_an_unknown_one_reads_as_normal() {
        let tape = PlaybackSpeed {
            speed: Speed::from_hundredths(175).expect("a speed"),
            pitch: SpeedPitch::Tape,
        };

        assert_eq!(KeptSpeed::of(tape).chosen(), tape);
        assert_eq!(
            KeptSpeed::of(PlaybackSpeed::NORMAL).chosen(),
            PlaybackSpeed::NORMAL
        );
        assert_eq!(
            KeptSpeed {
                hundredths: 400,
                pitch: 7
            }
            .chosen(),
            PlaybackSpeed::NORMAL
        );
    }
}
