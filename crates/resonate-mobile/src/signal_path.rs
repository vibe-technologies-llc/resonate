use parking_lot::Mutex;
use resonate_codec::{Codec, MediaInfo};
use resonate_core::StreamSpec;
use resonate_engine::{OutputMode, OutputStatus, Player, PlayerState, SinkInfo, Stage};

use crate::{
    MobilePlayer, Polarity,
    output::{OutputPath, OutputStream},
    zoning::Zoned,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SignalStage {
    Remix,
    Speed,
    Restoration,
    SingAlong,
    Resample,
    RoomCorrection,
    Crossfeed,
    Equaliser,
    ReplayGain,
    Volume,
    Balance,
    PeakGuard,
    Dither,
    Rounding,
}

impl SignalStage {
    const fn of(stage: Stage) -> Option<Self> {
        match stage {
            Stage::Remix => Some(Self::Remix),
            Stage::Speed => Some(Self::Speed),
            Stage::Restoration => Some(Self::Restoration),
            Stage::SingAlong => Some(Self::SingAlong),
            Stage::Resample => Some(Self::Resample),
            Stage::Convolution => Some(Self::RoomCorrection),
            Stage::Crossfeed => Some(Self::Crossfeed),
            Stage::Equaliser => Some(Self::Equaliser),
            Stage::ReplayGain => Some(Self::ReplayGain),
            Stage::Volume => Some(Self::Volume),
            Stage::Balance => Some(Self::Balance),
            Stage::TruePeak => Some(Self::PeakGuard),
            Stage::Dither => Some(Self::Dither),
            Stage::Rounding => Some(Self::Rounding),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SignalMode {
    BitPerfect,
    Repacked,
    Dithered,
    Converted,
    Mixed,
}

impl SignalMode {
    const fn of(mode: OutputMode, path: Option<OutputPath>) -> Self {
        match (path, mode) {
            (Some(OutputPath::Mixed), _) => Self::Mixed,
            (_, OutputMode::BitPerfect) => Self::BitPerfect,
            (_, OutputMode::Repacked) => Self::Repacked,
            (_, OutputMode::Dithered) => Self::Dithered,
            (_, OutputMode::Converted) => Self::Converted,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum RouteKind {
    BuiltIn,
    Wired,
    Usb,
    Bluetooth,
    Hdmi,
    AirPlay,
    Car,
    Renderer,
    CastReceiver,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OutputDevice {
    pub device: i32,
    pub kind: RouteKind,
    pub name: String,
    pub chosen_by_the_system: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SignalFormat {
    pub rate: u32,
    pub bits: u32,
    pub float: bool,
    pub channels: u32,
}

impl SignalFormat {
    fn of(spec: StreamSpec) -> Self {
        Self {
            rate: spec.rate.hz(),
            bits: u32::from(spec.format.valid_bits()),
            float: spec.format.is_float(),
            channels: u32::from(spec.channel_count().get()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SignalSource {
    pub codec: String,
    pub lossless: bool,
    pub rate: u32,
    pub bits: Option<u32>,
    pub channels: u32,
}

impl SignalSource {
    fn of(info: &MediaInfo) -> Self {
        let codec = Codec::from_id(info.codec);

        Self {
            codec: codec.to_string(),
            lossless: codec.is_lossless(),
            rate: info.spec.rate.hz(),
            bits: info.bits_per_coded_sample.map(u32::from),
            channels: u32::from(info.spec.channel_count().get()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SignalRoute {
    pub kind: Option<RouteKind>,
    pub name: Option<String>,
    pub format: SignalFormat,
    pub path: Option<OutputPath>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SignalBalance {
    pub balance: i8,
    pub swap_channels: bool,
    pub invert_polarity: Polarity,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SignalPath {
    pub source: SignalSource,
    pub stages: Vec<SignalStage>,
    pub folded_through: Option<u32>,
    pub balance: Option<SignalBalance>,
    pub mode: SignalMode,
    pub route: SignalRoute,
}

#[derive(Default)]
pub(crate) struct Devices(Mutex<Vec<OutputDevice>>);

impl Devices {
    fn described(&self, devices: Vec<OutputDevice>) -> bool {
        let mut held = self.0.lock();

        if *held == devices {
            return false;
        }

        *held = devices;
        true
    }

    fn reached(&self, actual: i32, requested: i32) -> Option<OutputDevice> {
        let held = self.0.lock();

        [actual, requested]
            .into_iter()
            .filter(|device| *device != 0)
            .find_map(|device| held.iter().find(|described| described.device == device))
            .or_else(|| held.iter().find(|described| described.chosen_by_the_system))
            .cloned()
    }
}

struct Named {
    kind: Option<RouteKind>,
    name: Option<String>,
    stream: Option<OutputStream>,
}

impl Named {
    fn network(sink: &SinkInfo) -> Option<Self> {
        let kind = if sink.name.names_a_upnp_renderer() {
            RouteKind::Renderer
        } else if sink.name.names_a_cast_receiver() {
            RouteKind::CastReceiver
        } else {
            return None;
        };
        Some(Self {
            kind: Some(kind),
            name: Some(sink.description.clone()),
            stream: None,
        })
    }

    fn device(described: Option<OutputDevice>, stream: Option<OutputStream>) -> Self {
        Self {
            kind: described.as_ref().map(|device| device.kind),
            name: described.map(|device| device.name),
            stream,
        }
    }
}

fn path_of(info: &MediaInfo, output: &OutputStatus, named: Named) -> SignalPath {
    let path = named.stream.map(|stream| stream.path);

    SignalPath {
        source: SignalSource::of(info),
        stages: output
            .stages
            .in_order()
            .filter_map(SignalStage::of)
            .collect(),
        folded_through: output
            .stages
            .folded_through()
            .map(|layout| u32::from(layout.count().get())),
        balance: output.stages.balance().map(|config| SignalBalance {
            balance: config.balance.hundredths(),
            swap_channels: config.swap.is_swapped(),
            invert_polarity: config.polarity.into(),
        }),
        mode: SignalMode::of(output.mode, path),
        route: SignalRoute {
            kind: named.kind,
            name: named.name,
            format: SignalFormat::of(output.negotiated),
            path,
        },
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn describe_output_devices(&self, devices: Vec<OutputDevice>) {
        if self.services.devices.described(devices) {
            self.services.watching.tell();
        }
    }
}

impl MobilePlayer {
    pub(crate) fn signal_path(
        &self,
        player: &Player,
        zoned: &Zoned,
        state: &PlayerState,
    ) -> Option<SignalPath> {
        let output = state.output.as_ref()?;
        let playing = state.current.as_ref()?;
        let digest = player
            .digest()
            .filter(|digest| digest.track == playing.id)?;

        let sinks = player.sinks();
        let named = sinks
            .iter()
            .find(|sink| sink.id == output.sink)
            .and_then(Named::network)
            .unwrap_or_else(|| {
                Named::device(
                    self.services
                        .devices
                        .reached(zoned.routing.actual(), zoned.routing.requested()),
                    zoned.routing.stream(),
                )
            });
        Some(path_of(&digest.info, output, named))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;
    use crate::{
        ChannelFold, PlaybackPreferences, PlayerWatch,
        harness::{Harness, RATE},
        ten_band_curve,
    };

    const STREAMED_AT: u32 = 48_000;

    struct Told(Arc<AtomicUsize>);

    impl PlayerWatch for Told {
        fn moved(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn described(device: i32, kind: RouteKind, name: &str, chosen: bool) -> OutputDevice {
        OutputDevice {
            device,
            kind,
            name: name.to_owned(),
            chosen_by_the_system: chosen,
        }
    }

    fn headphones() -> OutputDevice {
        described(3, RouteKind::Wired, "Headphones", true)
    }

    fn speaker(chosen: bool) -> OutputDevice {
        described(2, RouteKind::BuiltIn, "Speaker", chosen)
    }

    fn usb_dac() -> OutputDevice {
        described(7, RouteKind::Usb, "USB DAC", true)
    }

    fn sixteen_bit_stereo(rate: u32) -> SignalFormat {
        SignalFormat {
            rate,
            bits: 16,
            float: false,
            channels: 2,
        }
    }

    fn path_when(harness: &Harness, until: impl Fn(&SignalPath) -> bool) -> SignalPath {
        harness
            .settled(|snapshot| snapshot.signal_path.as_ref().is_some_and(&until))
            .signal_path
            .expect("a signal path")
    }

    #[test]
    fn a_song_the_route_takes_as_it_is_reaches_it_bit_perfect_with_nothing_done_to_it() {
        let harness = Harness::sounding();

        harness.player.describe_output_devices(vec![headphones()]);
        harness.resumed("a", 0, 0);
        harness.player.play().expect("played");

        let path = path_when(&harness, |_| true);

        assert_eq!(
            path,
            SignalPath {
                source: SignalSource {
                    codec: harness.song('a').codec.clone(),
                    lossless: true,
                    rate: RATE,
                    bits: Some(16),
                    channels: 2,
                },
                stages: Vec::new(),
                folded_through: None,
                balance: None,
                mode: SignalMode::BitPerfect,
                route: SignalRoute {
                    kind: Some(RouteKind::Wired),
                    name: Some("Headphones".to_owned()),
                    format: sixteen_bit_stereo(RATE),
                    path: None,
                },
            }
        );
    }

    #[test]
    fn a_song_resampled_for_the_route_with_the_equaliser_on_names_each_stage_in_the_chains_order() {
        let harness = Harness::sounding_at(STREAMED_AT);
        let mut gains = vec![0.0; 10];

        gains[4] = 6.0;
        harness
            .player
            .configure_playback(PlaybackPreferences {
                equaliser_enabled: true,
                equaliser: ten_band_curve(0.0, gains),
                ..PlaybackPreferences::default()
            })
            .expect("the equaliser on");
        harness.resumed("a", 0, 0);
        harness.player.play().expect("played");

        let path = path_when(&harness, |path| {
            path.stages.contains(&SignalStage::Equaliser)
        });

        assert_eq!(
            path.stages,
            [
                SignalStage::Resample,
                SignalStage::Equaliser,
                SignalStage::PeakGuard,
                SignalStage::Dither,
            ]
        );
        assert_eq!(path.mode, SignalMode::Converted);
        assert_eq!(path.source.rate, RATE);
        assert_eq!(path.route.format, sixteen_bit_stereo(STREAMED_AT));
        assert_eq!(path.route.kind, None);
        assert_eq!(path.route.name, None);
    }

    #[test]
    fn a_stereo_song_folded_to_mono_for_a_stereo_route_names_the_fold_its_remix_passes_through() {
        let harness = Harness::sounding();

        harness.resumed("a", 0, 0);
        harness.player.play().expect("played");
        path_when(&harness, |path| path.stages.is_empty());
        harness
            .player
            .configure_playback(PlaybackPreferences {
                channel_fold: ChannelFold::Mono,
                ..PlaybackPreferences::default()
            })
            .expect("a fold to mono");

        let folded = path_when(&harness, |path| path.stages.contains(&SignalStage::Remix));

        harness
            .player
            .configure_playback(PlaybackPreferences::default())
            .expect("every channel again");

        let unfolded = path_when(&harness, |path| !path.stages.contains(&SignalStage::Remix));

        assert_eq!(folded.folded_through, Some(1));
        assert_eq!(folded.source.channels, 2);
        assert_eq!(folded.route.format.channels, 2);
        assert_eq!(folded.mode, SignalMode::Converted);
        assert_eq!(unfolded.folded_through, None);
        assert_eq!(unfolded.mode, SignalMode::BitPerfect);
    }

    #[test]
    fn a_stereo_song_with_balance_swap_or_polarity_names_the_stage_and_what_is_in_force() {
        let harness = Harness::sounding();

        harness
            .player
            .configure_playback(PlaybackPreferences {
                balance: -25,
                swap_channels: true,
                invert_polarity: Polarity::InvertLeft,
                ..PlaybackPreferences::default()
            })
            .expect("balance stage");
        harness.resumed("a", 0, 0);
        harness.player.play().expect("played");

        let balanced = path_when(&harness, |path| path.stages.contains(&SignalStage::Balance));

        assert_eq!(
            balanced.stages,
            [
                SignalStage::Balance,
                SignalStage::PeakGuard,
                SignalStage::Dither,
            ]
        );
        assert_eq!(
            balanced.balance,
            Some(SignalBalance {
                balance: -25,
                swap_channels: true,
                invert_polarity: Polarity::InvertLeft,
            })
        );
        assert_eq!(balanced.mode, SignalMode::Converted);
    }

    #[test]
    fn a_route_described_anew_tells_the_watch_once_and_the_path_names_it() {
        let harness = Harness::sounding();
        let told = Arc::new(AtomicUsize::new(0));

        harness
            .player
            .watch_player(Box::new(Told(Arc::clone(&told))));
        harness.player.describe_output_devices(vec![speaker(true)]);
        harness.player.describe_output_devices(vec![speaker(true)]);

        let told_for_the_speaker = told.load(Ordering::Relaxed);

        harness
            .player
            .describe_output_devices(vec![speaker(false), usb_dac()]);

        let told_for_the_dac = told.load(Ordering::Relaxed);

        assert_eq!(told_for_the_speaker, 1);
        assert_eq!(told_for_the_dac, 2);

        harness.resumed("a", 0, 0);
        harness.player.play().expect("played");

        let on_the_dac = path_when(&harness, |_| true);

        harness.player.describe_output_devices(vec![speaker(true)]);

        let on_the_speaker =
            path_when(&harness, |path| path.route.kind == Some(RouteKind::BuiltIn));

        assert_eq!(on_the_dac.route.kind, Some(RouteKind::Usb));
        assert_eq!(on_the_dac.route.name.as_deref(), Some("USB DAC"));
        assert_eq!(on_the_speaker.route.name.as_deref(), Some("Speaker"));
        assert_eq!(on_the_speaker.source, on_the_dac.source);
    }

    #[test]
    fn the_device_a_zone_opened_on_names_its_route_before_the_one_the_system_would_choose() {
        let devices = Devices::default();

        devices.described(vec![speaker(true), usb_dac(), headphones()]);

        let chosen_by_the_system = devices.reached(0, 0).map(|device| device.name);
        let asked_for = devices.reached(0, 3).map(|device| device.name);
        let opened_on = devices.reached(7, 3).map(|device| device.name);
        let gone = devices.reached(9, 0).map(|device| device.name);

        assert_eq!(chosen_by_the_system.as_deref(), Some("Speaker"));
        assert_eq!(asked_for.as_deref(), Some("Headphones"));
        assert_eq!(opened_on.as_deref(), Some("USB DAC"));
        assert_eq!(gone.as_deref(), Some("Speaker"));
    }

    #[test]
    fn a_system_mixer_between_the_stream_and_the_route_is_the_mode_whatever_the_plan_did() {
        let mixed = SignalMode::of(OutputMode::BitPerfect, Some(OutputPath::Mixed));
        let exclusive = SignalMode::of(OutputMode::BitPerfect, Some(OutputPath::Exclusive));
        let unreported = SignalMode::of(OutputMode::Dithered, None);

        assert_eq!(mixed, SignalMode::Mixed);
        assert_eq!(exclusive, SignalMode::BitPerfect);
        assert_eq!(unreported, SignalMode::Dithered);
    }
}
