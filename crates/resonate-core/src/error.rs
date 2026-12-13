use std::result;

use thiserror::Error;

use crate::{
    ChannelCount, SampleRate, Trim,
    eq::{BandGain, Frequency, MAX_BANDS, Q},
};

#[derive(Clone, Copy, Debug, PartialEq, Error)]
pub enum Error {
    #[error("{0} Hz is outside the supported range {min} Hz..={max} Hz", min = SampleRate::MIN_HZ, max = SampleRate::MAX_HZ)]
    SampleRateOutOfRange(u32),

    #[error("{0} channels is outside the supported range 1..={max}", max = ChannelCount::MAX.get())]
    ChannelCountOutOfRange(u16),

    #[error("{0} bits is not a representable bit depth")]
    BitDepthNotRepresentable(u8),

    #[error("{0} is not a finite decibel value")]
    DecibelsNotFinite(f32),

    #[error("a trim of {0} millibels is outside -{max}..={max}", max = Trim::WIDEST_MILLIBELS)]
    TrimOutOfRange(i32),

    #[error("gain {0} is not a finite, non-negative linear multiplier")]
    GainNotFinite(f32),

    #[error("volume {0} is outside 0.0..=1.0")]
    VolumeOutOfRange(f32),

    #[error("{0} centihertz is outside the band range {min}..={max}", min = Frequency::LOWEST_CENTIHERTZ, max = Frequency::HIGHEST_CENTIHERTZ)]
    BandFrequencyOutOfRange(u32),

    #[error("{0} millidecibels is outside the band gain range -{max}..={max}", max = BandGain::WIDEST_MILLI_DECIBELS)]
    BandGainOutOfRange(i32),

    #[error("a Q of {0} milli-units is outside {min}..={max}", min = Q::WIDEST_MILLI, max = Q::NARROWEST_MILLI)]
    BandQOutOfRange(u32),

    #[error("a preamp of {0} millidecibels is outside -{max}..={max}", max = BandGain::WIDEST_MILLI_DECIBELS)]
    PreampOutOfRange(i32),

    #[error("a speaker angle of {0} degrees is outside {min}..={max}", min = crate::eq::SpeakerAngle::NARROWEST_DEGREES, max = crate::eq::SpeakerAngle::WIDEST_DEGREES)]
    SpeakerAngleOutOfRange(u16),

    #[error("a speaker elevation of {0} degrees is outside {min}..={max}", min = crate::eq::SpeakerElevation::LOWEST_DEGREES, max = crate::eq::SpeakerElevation::HIGHEST_DEGREES)]
    SpeakerElevationOutOfRange(i16),

    #[error("a head yaw of {0} degrees is outside {min}..={max}", min = crate::eq::HeadYaw::RIGHTMOST_DEGREES, max = crate::eq::HeadYaw::LEFTMOST_DEGREES)]
    HeadYawOutOfRange(i16),

    #[error("a profile of {0} bands is more than the {MAX_BANDS} a chain carries")]
    TooManyBands(usize),

    #[error("a listening test of {0} trials is outside 1..={max}", max = crate::abx::TRIALS_AT_MOST)]
    AbxTrialsOutOfRange(usize),

    #[error("every trial of the listening test has been answered")]
    AbxFinished,

    #[error("the two arms of the listening test differ by {millibels} millibels after levelling")]
    LevelsNotMatched { millibels: i32 },

    #[error("an identifier must be non-zero")]
    ZeroId,

    #[error("a media source is named in lowercase letters, digits, dashes and underscores")]
    SourceNameNotUsable,

    #[error("not a MusicBrainz identifier")]
    NotAnMbid,

    #[error("not an ISRC")]
    NotAnIsrc,

    #[error("not a Chromaprint written in URL-safe base64")]
    NotAChromaprint,

    #[error("the year {0} is outside {first}..={last}", first = crate::wrapped::FIRST_YEAR_HELD, last = crate::wrapped::LAST_YEAR_HELD)]
    YearNotHeld(i64),

    #[error("a setup needs a name")]
    SetupUnnamed,

    #[error("a setup name of {0} letters is longer than {max}", max = crate::setups::LONGEST_SETUP_NAME)]
    SetupNameTooLong(usize),

    #[error("a setup name holds a control character")]
    SetupNameUnwritable,

    #[error("the output already keeps a setup of that name")]
    SetupNameTaken,

    #[error("the output keeps no setup of that name")]
    NoSuchSetup,

    #[error("an output keeps at most {max} setups", max = crate::setups::SETUPS_AT_MOST)]
    TooManySetups,
}

pub type Result<T> = result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_stays_copy_and_small_enough_for_result_large_err() {
        assert!(!std::mem::needs_drop::<Error>());
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
