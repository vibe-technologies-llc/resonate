use std::collections::BTreeMap;

use resonate_core::{Balance, SetupName, Setups};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{
    ChannelFold, EqualiserCurve, Error, GainMode, LossyRestoration, MobilePlayer,
    PlaybackPreferences, Polarity, ResamplingPhase, ResamplingQuality, Result, StoreOp,
    equaliser::{equaliser_text, parse_eq_profile},
    playback::CrossfeedLevel,
};

const THE_SETUPS_OF_A_ROUTE: &str = "
SELECT name, curve, curve_name, replay_gain, quality, phase, restoration, crossfeed,
       room_correction, channels, balance, swap_channels, invert_polarity
  FROM output_setups
 WHERE route = ?1";

const THE_SETUP_CHOSEN: &str = "SELECT name FROM output_setups_chosen WHERE route = ?1";

const FORGET_THE_SETUPS: &str = "DELETE FROM output_setups WHERE route = ?1";

const KEEP_A_SETUP: &str = "
INSERT INTO output_setups
    (route, name, curve, curve_name, replay_gain, quality, phase, restoration, crossfeed,
     room_correction, channels, balance, swap_channels, invert_polarity)
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)";

const CHOOSE_A_SETUP: &str = "INSERT INTO output_setups_chosen (route, name) VALUES (?1, ?2)";

#[derive(Clone, Debug, PartialEq)]
struct PhoneSetup {
    equaliser: EqualiserCurve,
    replay_gain: GainMode,
    quality: ResamplingQuality,
    phase: ResamplingPhase,
    restoration: LossyRestoration,
    crossfeed: CrossfeedLevel,
    channel_fold: ChannelFold,
    balance: i8,
    swap_channels: bool,
    invert_polarity: Polarity,
    room_correction: bool,
}

impl PhoneSetup {
    fn of(preferences: &PlaybackPreferences, room_correction: bool) -> Self {
        Self {
            equaliser: preferences.equaliser.clone(),
            replay_gain: preferences.replay_gain,
            quality: preferences.quality,
            phase: preferences.phase,
            restoration: preferences.restoration,
            crossfeed: preferences.crossfeed,
            channel_fold: preferences.channel_fold,
            balance: Balance::clamped(preferences.balance).hundredths(),
            swap_channels: preferences.swap_channels,
            invert_polarity: preferences.invert_polarity,
            room_correction,
        }
    }

    fn worn_over(&self, standard: PlaybackPreferences) -> PlaybackPreferences {
        PlaybackPreferences {
            equaliser: self.equaliser.clone(),
            replay_gain: self.replay_gain,
            quality: self.quality,
            phase: self.phase,
            restoration: self.restoration,
            crossfeed: self.crossfeed,
            channel_fold: self.channel_fold,
            balance: self.balance,
            swap_channels: self.swap_channels,
            invert_polarity: self.invert_polarity,
            ..standard
        }
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<(String, Option<Self>)> {
        let name: String = row.get(0)?;
        let curve: String = row.get(1)?;
        let curve_name: String = row.get(2)?;
        let replay_gain = spelt(&row.get::<_, String>(3)?, GAINS);
        let quality = spelt(&row.get::<_, String>(4)?, QUALITIES);
        let phase = spelt(&row.get::<_, String>(5)?, PHASES);
        let restoration = spelt(&row.get::<_, String>(6)?, RESTORATIONS);
        let crossfeed = spelt(&row.get::<_, String>(7)?, CROSSFEEDS);
        let room_correction = row.get(8)?;
        let channel_fold = spelt(&row.get::<_, String>(9)?, FOLDS);
        let balance = Balance::clamped(row.get::<_, i8>(10)?).hundredths();
        let swap_channels = row.get(11)?;
        let invert_polarity = spelt(&row.get::<_, String>(12)?, POLARITIES);

        let read = parse_eq_profile(curve.into_bytes(), curve_name).map(|read| Self {
            equaliser: read.curve,
            replay_gain,
            quality,
            phase,
            restoration,
            crossfeed,
            channel_fold,
            balance,
            swap_channels,
            invert_polarity,
            room_correction,
        });

        Ok((name, read.ok()))
    }
}

const GAINS: &[(GainMode, &str)] = &[
    (GainMode::Off, "off"),
    (GainMode::Track, "track"),
    (GainMode::Album, "album"),
    (GainMode::Auto, "auto"),
];

const QUALITIES: &[(ResamplingQuality, &str)] = &[
    (ResamplingQuality::LowLatency, "low-latency"),
    (ResamplingQuality::Balanced, "balanced"),
    (ResamplingQuality::High, "high"),
    (ResamplingQuality::VeryHigh, "very-high"),
];

const PHASES: &[(ResamplingPhase, &str)] = &[
    (ResamplingPhase::Linear, "linear"),
    (ResamplingPhase::Intermediate, "intermediate"),
    (ResamplingPhase::Minimum, "minimum"),
];

const RESTORATIONS: &[(LossyRestoration, &str)] = &[
    (LossyRestoration::Off, "off"),
    (LossyRestoration::Repair, "repair"),
    (LossyRestoration::Extend, "extend"),
];

const CROSSFEEDS: &[(CrossfeedLevel, &str)] = &[
    (CrossfeedLevel::Off, "off"),
    (CrossfeedLevel::Light, "light"),
    (CrossfeedLevel::Moderate, "moderate"),
    (CrossfeedLevel::Strong, "strong"),
];

const FOLDS: &[(ChannelFold, &str)] = &[
    (ChannelFold::Source, "source"),
    (ChannelFold::Stereo, "stereo"),
    (ChannelFold::Mono, "mono"),
];

const POLARITIES: &[(Polarity, &str)] = &[
    (Polarity::Normal, "none"),
    (Polarity::InvertLeft, "left"),
    (Polarity::InvertRight, "right"),
    (Polarity::InvertBoth, "both"),
];

fn spelt<T: Copy + Default>(text: &str, spellings: &[(T, &str)]) -> T {
    spellings
        .iter()
        .find(|(_, spelling)| *spelling == text)
        .map_or_else(T::default, |(value, _)| *value)
}

fn spelling<T: Copy + PartialEq>(value: T, spellings: &[(T, &'static str)]) -> &'static str {
    spellings
        .iter()
        .find(|(held, _)| *held == value)
        .map_or("", |(_, spelling)| spelling)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct OutputSetupsHeld {
    pub names: Vec<String>,
    pub chosen: Option<String>,
}

impl OutputSetupsHeld {
    fn of(setups: &Setups<PhoneSetup>) -> Self {
        Self {
            names: setups
                .names()
                .map(|name| name.as_str().to_owned())
                .collect(),
            chosen: setups.chosen_name().map(|name| name.as_str().to_owned()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct WornOutputSetup {
    pub preferences: PlaybackPreferences,
    pub setup: Option<String>,
    pub room_correction: Option<bool>,
}

#[uniffi::export]
pub fn standard_beside_a_setup(
    changed: PlaybackPreferences,
    standard: PlaybackPreferences,
) -> PlaybackPreferences {
    PhoneSetup::of(&standard, false).worn_over(changed)
}

fn read_setups(connection: &Connection, route: &str) -> rusqlite::Result<Setups<PhoneSetup>> {
    let mut statement = connection.prepare_cached(THE_SETUPS_OF_A_ROUTE)?;

    let rows = statement.query_map(params![route], PhoneSetup::read)?;
    let mut named = BTreeMap::new();

    for row in rows {
        let (name, setup) = row?;

        let (Ok(name), Some(setup)) = (SetupName::new(&name), setup) else {
            tracing::warn!(
                route,
                "a kept setup whose name or curve will not read is passed over"
            );
            continue;
        };

        named.insert(name, setup);
    }

    let chosen = connection
        .query_row(THE_SETUP_CHOSEN, params![route], |row| {
            row.get::<_, String>(0)
        })
        .optional()?
        .and_then(|name| SetupName::new(&name).ok());

    Ok(Setups::from_parts(named, chosen))
}

fn write_setups(
    connection: &mut Connection,
    route: &str,
    setups: &Setups<PhoneSetup>,
) -> Result<()> {
    let written: Vec<(&SetupName, String, &PhoneSetup)> = setups
        .named()
        .map(|(name, setup)| Ok((name, equaliser_text(setup.equaliser.clone())?, setup)))
        .collect::<Result<_>>()?;
    let write = |connection: &mut Connection| -> rusqlite::Result<()> {
        let transaction = connection.transaction()?;

        transaction.execute(FORGET_THE_SETUPS, params![route])?;

        for (name, curve, setup) in &written {
            transaction.execute(
                KEEP_A_SETUP,
                params![
                    route,
                    name.as_str(),
                    curve,
                    setup.equaliser.name,
                    spelling(setup.replay_gain, GAINS),
                    spelling(setup.quality, QUALITIES),
                    spelling(setup.phase, PHASES),
                    spelling(setup.restoration, RESTORATIONS),
                    spelling(setup.crossfeed, CROSSFEEDS),
                    setup.room_correction,
                    spelling(setup.channel_fold, FOLDS),
                    setup.balance,
                    setup.swap_channels,
                    spelling(setup.invert_polarity, POLARITIES),
                ],
            )?;
        }

        if let Some(chosen) = setups.chosen_name() {
            transaction.execute(CHOOSE_A_SETUP, params![route, chosen.as_str()])?;
        }
        transaction.commit()
    };

    write(connection).map_err(|source| Error::store(StoreOp::Write, source))
}

impl MobilePlayer {
    fn setups_of(&self, route: &str) -> Result<Setups<PhoneSetup>> {
        read_setups(&self.catalog.0.lock(), route)
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    fn changed_setups(
        &self,
        route: &str,
        change: impl FnOnce(&mut Setups<PhoneSetup>) -> resonate_core::Result<()>,
    ) -> Result<OutputSetupsHeld> {
        let mut connection = self.catalog.0.lock();

        let mut setups = read_setups(&connection, route)
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        change(&mut setups)?;
        write_setups(&mut connection, route, &setups)?;
        Ok(OutputSetupsHeld::of(&setups))
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn output_setups(&self, route: String) -> Result<OutputSetupsHeld> {
        Ok(OutputSetupsHeld::of(&self.setups_of(&route)?))
    }

    pub fn save_output_setup(
        &self,
        route: String,
        name: String,
        room_correction: bool,
    ) -> Result<OutputSetupsHeld> {
        let name = SetupName::new(&name)?;
        let setup = PhoneSetup::of(&self.playback_preferences(), room_correction);

        self.changed_setups(&route, |setups| {
            setups.add(name.clone(), setup)?;
            setups.choose(Some(&name)).map(|_| ())
        })
    }

    pub fn rename_output_setup(
        &self,
        route: String,
        from: String,
        to: String,
    ) -> Result<OutputSetupsHeld> {
        let (from, to) = (SetupName::new(&from)?, SetupName::new(&to)?);

        self.changed_setups(&route, |setups| setups.rename(&from, to))
    }

    pub fn forget_output_setup(&self, route: String, name: String) -> Result<OutputSetupsHeld> {
        let name = SetupName::new(&name)?;

        self.changed_setups(&route, |setups| setups.forget(&name).map(|_| ()))
    }

    pub fn choose_output_setup(
        &self,
        route: String,
        name: Option<String>,
    ) -> Result<OutputSetupsHeld> {
        let name = name.as_deref().map(SetupName::new).transpose()?;

        self.changed_setups(&route, |setups| setups.choose(name.as_ref()).map(|_| ()))
    }

    pub fn worn_output_setup(
        &self,
        route: Option<String>,
        standard: PlaybackPreferences,
    ) -> Result<WornOutputSetup> {
        let setups = match route {
            Some(route) => self.setups_of(&route)?,
            None => Setups::default(),
        };

        Ok(match setups.chosen_name().zip(setups.chosen()) {
            Some((name, setup)) => WornOutputSetup {
                preferences: setup.worn_over(standard),
                setup: Some(name.as_str().to_owned()),
                room_correction: Some(setup.room_correction),
            },
            None => WornOutputSetup {
                preferences: standard,
                setup: None,
                room_correction: None,
            },
        })
    }

    pub fn keep_in_output_setup(
        &self,
        route: Option<String>,
        preferences: PlaybackPreferences,
        room_correction: Option<bool>,
    ) -> Result<bool> {
        let Some(route) = route else {
            return Ok(false);
        };
        let mut connection = self.catalog.0.lock();

        let mut setups = read_setups(&connection, &route)
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        let Some(setup) = setups.chosen_mut() else {
            return Ok(false);
        };

        *setup = PhoneSetup::of(
            &preferences,
            room_correction.unwrap_or(setup.room_correction),
        );
        write_setups(&mut connection, &route, &setups)?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "output_setups_tests.rs"]
mod tests;
