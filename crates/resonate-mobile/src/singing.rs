use resonate_core::ZoneId;
use resonate_engine::{Command, SingAlongRefused};
use rusqlite::params;

use crate::{Error, MobilePlayer, Result, StoreOp, catalog::Catalog};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SingAlongRefusal {
    MonoSource,
    SurroundSource,
    OutputNotStereo,
    ReachesTheDeviceUntouched,
}

impl From<SingAlongRefused> for SingAlongRefusal {
    fn from(refused: SingAlongRefused) -> Self {
        match refused {
            SingAlongRefused::MonoSource => Self::MonoSource,
            SingAlongRefused::SurroundSource => Self::SurroundSource,
            SingAlongRefused::OutputNotStereo => Self::OutputNotStereo,
            SingAlongRefused::ReachesTheDeviceUntouched => Self::ReachesTheDeviceUntouched,
        }
    }
}

impl Catalog {
    pub(crate) fn zones_singing_along(&self) -> Result<Vec<ZoneId>> {
        let connection = self.0.lock();
        let mut query = connection
            .prepare("SELECT id FROM zones WHERE sing_along = 1 ORDER BY id")
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        let ids = query
            .query_map([], |row| row.get::<_, u32>(0))
            .map_err(|source| Error::store(StoreOp::Read, source))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        Ok(ids.into_iter().filter_map(ZoneId::new).collect())
    }

    pub(crate) fn keep_sing_along(&self, zone: &crate::zoning::KeptZone, on: bool) -> Result<()> {
        self.0
            .lock()
            .execute(
                "INSERT INTO zones(id, name, route, sing_along) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET sing_along = excluded.sing_along",
                params![zone.id.get(), zone.name, zone.route, on],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        Ok(())
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn set_sing_along(&self, on: bool) -> Result<()> {
        let zone = self.playing.shown();
        let zoned = self.playing.zoned(zone)?;
        let name = self
            .playing
            .zones()?
            .zone(zone)
            .ok_or(Error::NoZone { zone: zone.get() })?
            .name;

        self.playing.send_to(zone, Command::SetSingAlong(on))?;
        self.catalog.keep_sing_along(&zoned.kept(zone, &name), on)
    }
}

impl MobilePlayer {
    pub(crate) fn restore_sing_along(&self) -> Result<()> {
        for zone in self.catalog.zones_singing_along()? {
            if let Err(error) = self.playing.send_to(zone, Command::SetSingAlong(true)) {
                tracing::warn!(%error, %zone, "a zone's sing-along kept from the last run was not taken up");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::{CatalogFile, Harness};

    fn showing(harness: &Harness, zone: ZoneId) {
        harness
            .player
            .show_zone(zone.get())
            .expect("the zone shown");
    }

    #[test]
    fn a_zone_sings_along_on_its_own_and_the_choice_is_published_for_the_zone_shown() {
        let harness = Harness::new();

        let kitchen = harness
            .player
            .zone_added("Kitchen", 0, String::new())
            .expect("a second zone")
            .id;

        assert!(!harness.player.snapshot().expect("a snapshot").sing_along);

        harness.player.set_sing_along(true).expect("sing along on");

        let first = harness.settled(|snapshot| snapshot.sing_along);

        showing(&harness, kitchen);

        let second = harness.settled(|snapshot| snapshot.zone == kitchen.get());

        assert_eq!(first.zone, ZoneId::FIRST.get());
        assert!(!second.sing_along);
        assert_eq!(second.sing_along_refused, None);
        assert_eq!(
            harness.player.catalog.zones_singing_along().expect("kept"),
            vec![ZoneId::FIRST]
        );

        harness
            .player
            .set_sing_along(true)
            .expect("the kitchen too");
        showing(&harness, ZoneId::FIRST);
        harness.player.set_sing_along(false).expect("the first off");

        harness.settled(|snapshot| snapshot.zone == ZoneId::FIRST.get() && !snapshot.sing_along);

        assert_eq!(
            harness.player.catalog.zones_singing_along().expect("kept"),
            vec![kitchen]
        );
    }

    #[test]
    fn a_zone_that_sang_along_sings_along_again_after_a_relaunch_and_one_that_did_not_does_not() {
        let file = CatalogFile::new();

        let kitchen = {
            let harness = Harness::launched_over(&file);

            let kitchen = harness
                .player
                .zone_added("Kitchen", 0, String::new())
                .expect("a second zone")
                .id;

            harness
                .player
                .set_sing_along(true)
                .expect("the first sings");
            harness.player.save().expect("every zone saved");
            harness.player.shutdown().expect("shut down");
            kitchen
        };

        let harness = Harness::launched_over(&file);

        harness.settled(|snapshot| snapshot.sing_along);
        showing(&harness, kitchen);

        let second = harness.settled(|snapshot| snapshot.zone == kitchen.get());

        assert!(!second.sing_along);
    }

    #[test]
    fn a_zone_named_with_no_row_yet_gets_one_when_it_first_sings_along() {
        let harness = Harness::new();

        harness.player.set_sing_along(true).expect("sing along on");

        let kept = harness.player.catalog.kept_zones().expect("the zones");

        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, ZoneId::FIRST);
    }

    #[test]
    fn every_reason_the_engine_gives_is_a_reason_the_phones_can_word() {
        let reasons = [
            SingAlongRefused::MonoSource,
            SingAlongRefused::SurroundSource,
            SingAlongRefused::OutputNotStereo,
            SingAlongRefused::ReachesTheDeviceUntouched,
        ]
        .map(SingAlongRefusal::from);

        assert_eq!(
            reasons,
            [
                SingAlongRefusal::MonoSource,
                SingAlongRefusal::SurroundSource,
                SingAlongRefusal::OutputNotStereo,
                SingAlongRefusal::ReachesTheDeviceUntouched,
            ]
        );
    }
}
