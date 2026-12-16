use std::{iter, num::NonZeroU16};

use libspa::{
    param::{
        audio::{AudioFormat, AudioInfoRaw, AudioInfoRawFlags},
        format::{MediaSubtype, MediaType},
        format_utils,
    },
    pod::{ChoiceValue, Object, Pod, Property, Value, ValueArray},
    sys,
    utils::{ChoiceEnum, Direction, Id},
};
use resonate_core::{
    ChannelCount, ChannelLayout, ChannelPosition, Gain, Places, SampleFormat, SampleRate,
    StreamSpec,
};
use smallvec::{SmallVec, smallvec};

use crate::{
    CardProfile, HardwareVolume, Plugged, ProfileIndex, SinkPort, StreamEvent, Words,
    process::{Asked, Taken, Took},
};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub(crate) enum WireWord {
    #[default]
    Padded,
    Packed,
}

impl WireWord {
    pub(crate) const fn of(format: AudioFormat) -> Self {
        match format {
            AudioFormat::S24LE => Self::Packed,
            _ => Self::Padded,
        }
    }
}

pub(crate) fn sample_format(raw: u32) -> Option<SampleFormat> {
    match AudioFormat(raw) {
        AudioFormat::S16LE => Some(SampleFormat::S16),
        AudioFormat::S24LE | AudioFormat::S24_32LE => Some(SampleFormat::S24),
        AudioFormat::S32LE => Some(SampleFormat::S32),
        AudioFormat::F32LE => Some(SampleFormat::F32),
        _ => None,
    }
}

pub(crate) const fn spa_format(format: SampleFormat, word: WireWord) -> AudioFormat {
    match (format, word) {
        (SampleFormat::S16, _) => AudioFormat::S16LE,
        (SampleFormat::S24, WireWord::Padded) => AudioFormat::S24_32LE,
        (SampleFormat::S24, WireWord::Packed) => AudioFormat::S24LE,
        (SampleFormat::S32, _) => AudioFormat::S32LE,
        (SampleFormat::F32, _) => AudioFormat::F32LE,
    }
}

pub(crate) const fn packs_narrower(format: SampleFormat) -> bool {
    matches!(format, SampleFormat::S24)
}

fn one_of_each(raw: impl Iterator<Item = u32>) -> Vec<(SampleFormat, Words)> {
    let mut kept: Vec<(SampleFormat, Words)> = Vec::new();

    for raw in raw {
        let Some(format) = sample_format(raw) else {
            continue;
        };
        let named = words_of(format, WireWord::of(AudioFormat(raw)));
        match kept.iter_mut().find(|(held, _)| *held == format) {
            Some((_, words)) => *words = words.and(named),
            None => kept.push((format, named)),
        }
    }
    kept
}

pub(crate) const PLACES_AT_MOST: usize = ChannelPosition::IN_WAVE_ORDER.len();

const fn spa_channel(position: ChannelPosition) -> u32 {
    match position {
        ChannelPosition::FrontLeft => sys::SPA_AUDIO_CHANNEL_FL,
        ChannelPosition::FrontRight => sys::SPA_AUDIO_CHANNEL_FR,
        ChannelPosition::FrontCenter => sys::SPA_AUDIO_CHANNEL_FC,
        ChannelPosition::Lfe => sys::SPA_AUDIO_CHANNEL_LFE,
        ChannelPosition::RearLeft => sys::SPA_AUDIO_CHANNEL_RL,
        ChannelPosition::RearRight => sys::SPA_AUDIO_CHANNEL_RR,
        ChannelPosition::RearCenter => sys::SPA_AUDIO_CHANNEL_RC,
        ChannelPosition::SideLeft => sys::SPA_AUDIO_CHANNEL_SL,
        ChannelPosition::SideRight => sys::SPA_AUDIO_CHANNEL_SR,
    }
}

fn placed_at(channel: u32) -> Option<ChannelPosition> {
    match channel {
        sys::SPA_AUDIO_CHANNEL_MONO => Some(ChannelPosition::FrontCenter),
        other => ChannelPosition::IN_WAVE_ORDER
            .into_iter()
            .find(|position| spa_channel(*position) == other),
    }
}

pub(crate) fn spa_position(layout: ChannelLayout) -> [u32; PLACES_AT_MOST] {
    let mut position = [0; PLACES_AT_MOST];

    if layout == ChannelLayout::Mono {
        position[0] = sys::SPA_AUDIO_CHANNEL_MONO;
        return position;
    }

    for (slot, place) in position.iter_mut().zip(layout.positions()) {
        *slot = spa_channel(*place);
    }
    position
}

fn first_id(value: &Value) -> Option<u32> {
    match value {
        Value::Id(Id(raw)) => Some(*raw),
        Value::Choice(ChoiceValue::Id(choice)) => match &choice.1 {
            ChoiceEnum::None(Id(raw))
            | ChoiceEnum::Enum {
                default: Id(raw), ..
            }
            | ChoiceEnum::Range {
                default: Id(raw), ..
            }
            | ChoiceEnum::Step {
                default: Id(raw), ..
            }
            | ChoiceEnum::Flags {
                default: Id(raw), ..
            } => Some(*raw),
        },
        _ => None,
    }
}

fn ids(value: &Value) -> Offering<u32> {
    match value {
        Value::Choice(ChoiceValue::Id(choice)) => match &choice.1 {
            ChoiceEnum::Enum {
                default: Id(raw),
                alternatives,
            } => iter::once(*raw)
                .chain(alternatives.iter().map(|Id(raw)| *raw))
                .collect(),
            _ => first_id(value).into_iter().collect(),
        },
        _ => first_id(value).into_iter().collect(),
    }
}

const OFFERED_HELD_INLINE: usize = 16;

type Offering<T> = SmallVec<[T; OFFERED_HELD_INLINE]>;

const RATES_A_CONTINUUM_IS_READ_AS: [i32; OFFERED_HELD_INLINE] = [
    8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 64_000, 88_200, 96_000, 176_400,
    192_000, 352_800, 384_000, 705_600, 768_000,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spanned {
    default: i32,
    min: i32,
    max: i32,
    step: i32,
}

impl Spanned {
    const fn holds(self, value: i32) -> bool {
        value >= self.min
            && value <= self.max
            && (self.step <= 1
                || value
                    .abs_diff(self.min)
                    .is_multiple_of(self.step.unsigned_abs()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Offered {
    Listed(Offering<i32>),
    Spanned(Spanned),
}

impl Offered {
    fn read_as(self, named: impl Iterator<Item = i32>) -> Offering<i32> {
        match self {
            Self::Listed(values) => values,

            Self::Spanned(span) => {
                let mut values: Offering<i32> = iter::once(span.default)
                    .chain(named.filter(|value| span.holds(*value)))
                    .collect();

                values.sort_unstable();
                values.dedup();
                values
            }
        }
    }
}

fn offered(value: &Value) -> Option<Offered> {
    match value {
        Value::Int(raw) => Some(Offered::Listed(smallvec![*raw])),
        Value::Choice(ChoiceValue::Int(choice)) => Some(match &choice.1 {
            ChoiceEnum::None(raw) => Offered::Listed(smallvec![*raw]),
            ChoiceEnum::Enum {
                default,
                alternatives,
            } => Offered::Listed(
                iter::once(*default)
                    .chain(alternatives.iter().copied())
                    .collect(),
            ),
            ChoiceEnum::Range { default, min, max } => Offered::Spanned(Spanned {
                default: *default,
                min: *min,
                max: *max,
                step: 1,
            }),
            ChoiceEnum::Step {
                default,
                min,
                max,
                step,
            } => Offered::Spanned(Spanned {
                default: *default,
                min: *min,
                max: *max,
                step: *step,
            }),
            ChoiceEnum::Flags { default, .. } => Offered::Listed(smallvec![*default]),
        }),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AdvertisedFormat {
    pub formats: Vec<(SampleFormat, Words)>,
    pub rates: Vec<SampleRate>,
    pub layouts: Vec<ChannelLayout>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Negotiated {
    pub spec: StreamSpec,
    pub word: WireWord,
}

impl Negotiated {
    pub(crate) const fn changed(self) -> StreamEvent {
        StreamEvent::FormatChanged {
            spec: self.spec,
            words: words_of(self.spec.format, self.word),
        }
    }

    pub(crate) fn taken_against(self, asked: StreamSpec) -> Taken {
        if self.spec == asked {
            return Taken::AsAsked(self.word);
        }
        Taken::Otherwise {
            frame: self.frame(),
        }
    }

    pub(crate) fn took(self, asked: Asked) -> Took {
        Took {
            asking: asked.asking,
            frame: self.frame(),
            taken: self.taken_against(asked.spec),
        }
    }

    fn frame(self) -> NonZeroU16 {
        let word = match self.word {
            WireWord::Packed => PACKED_WORD_BYTES,
            WireWord::Padded => NonZeroU16::from(self.spec.format.bytes_per_sample()),
        };
        NonZeroU16::new(u16::from(self.spec.channel_count().get()))
            .unwrap_or(NonZeroU16::MIN)
            .saturating_mul(word)
    }
}

const PACKED_WORD_BYTES: NonZeroU16 = match NonZeroU16::new(3) {
    Some(bytes) => bytes,
    None => NonZeroU16::MIN,
};

fn placed(info: &AudioInfoRaw, channels: ChannelCount, asked: StreamSpec) -> ChannelLayout {
    let count = usize::from(channels.get());
    let unspoken = info.flags().contains(AudioInfoRawFlags::UNPOSITIONED)
        || info
            .position()
            .iter()
            .take(count)
            .all(|channel| *channel == 0);

    if unspoken {
        return if asked.channel_count() == channels {
            asked.channels
        } else {
            ChannelLayout::from_count(channels)
        };
    }

    named_by(&info.position(), channels)
}

fn named_by(answered: &[u32], channels: ChannelCount) -> ChannelLayout {
    let count = usize::from(channels.get());
    let said = answered.get(..count);
    said.and_then(|said| {
        let places = said
            .iter()
            .map(|channel| placed_at(*channel))
            .collect::<Option<SmallVec<[ChannelPosition; PLACES_AT_MOST]>>>()?;
        Places::in_order(places)
    })
    .and_then(ChannelLayout::placed)
    .filter(|layout| layout.count() == channels && spa_position(*layout).get(..count) == said)
    .unwrap_or(ChannelLayout::Discrete(channels))
}

fn advertised_layout(position: &[u32], channels: ChannelCount) -> ChannelLayout {
    let spoken = position.len() == usize::from(channels.get())
        && position.iter().any(|channel| *channel != 0);

    if !spoken {
        return ChannelLayout::from_count(channels);
    }

    position
        .iter()
        .map(|channel| placed_at(*channel))
        .collect::<Option<SmallVec<[ChannelPosition; PLACES_AT_MOST]>>>()
        .map(Places::of)
        .and_then(ChannelLayout::placed)
        .filter(|layout| layout.count() == channels)
        .unwrap_or(ChannelLayout::Discrete(channels))
}

pub(crate) fn negotiated(param: &Pod, asked: StreamSpec) -> Option<Negotiated> {
    let (media_type, media_subtype) = format_utils::parse_format(param)
        .inspect_err(|error| tracing::debug!(%error, "a stream format pod named no media type"))
        .ok()?;

    if media_type != MediaType::Audio || media_subtype != MediaSubtype::Raw {
        return None;
    }

    let mut info = AudioInfoRaw::default();

    info.parse(param)
        .inspect_err(|error| tracing::debug!(%error, "a raw audio format pod would not parse"))
        .ok()?;

    let raw = info.format();
    let format = sample_format(raw.as_raw())?;
    let rate = SampleRate::new(info.rate()).ok()?;
    let channels = ChannelCount::new(u16::try_from(info.channels()).ok()?).ok()?;

    Some(Negotiated {
        spec: StreamSpec::new(rate, placed(&info, channels, asked), format),
        word: WireWord::of(raw),
    })
}

pub(crate) fn running_rate(param: &Pod) -> Option<SampleRate> {
    let (media_type, media_subtype) = format_utils::parse_format(param).ok()?;

    if media_type != MediaType::Audio || media_subtype != MediaSubtype::Raw {
        return None;
    }

    let mut info = AudioInfoRaw::default();

    info.parse(param).ok()?;
    SampleRate::new(info.rate()).ok()
}

pub(crate) fn parse_enum_format(value: &Value) -> Option<AdvertisedFormat> {
    let Value::Object(object) = value else {
        return None;
    };

    if object.type_ != sys::SPA_TYPE_OBJECT_Format {
        return None;
    }

    let mut advertised = AdvertisedFormat::default();
    let mut media_type = None;
    let mut media_subtype = None;
    let mut counts = None;
    let mut position = Vec::new();

    for property in &object.properties {
        match property.key {
            sys::SPA_FORMAT_mediaType => media_type = first_id(&property.value),
            sys::SPA_FORMAT_mediaSubtype => media_subtype = first_id(&property.value),

            sys::SPA_FORMAT_AUDIO_format => {
                advertised.formats = one_of_each(ids(&property.value).into_iter());
            }

            sys::SPA_FORMAT_AUDIO_rate => {
                advertised.rates = offered(&property.value)
                    .map(|choice| choice.read_as(RATES_A_CONTINUUM_IS_READ_AS.into_iter()))
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|hz| u32::try_from(hz).ok())
                    .filter_map(|hz| SampleRate::new(hz).ok())
                    .collect();
            }

            sys::SPA_FORMAT_AUDIO_channels => counts = offered(&property.value),
            sys::SPA_FORMAT_AUDIO_position => position = positions(&property.value),
            _ => {}
        }
    }

    if media_type != Some(sys::SPA_MEDIA_TYPE_audio)
        || media_subtype != Some(sys::SPA_MEDIA_SUBTYPE_raw)
    {
        return None;
    }

    advertised.layouts = counts
        .map(|choice| choice.read_as(1..=i32::from(ChannelCount::MAX.get())))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|count| u16::try_from(count).ok())
        .filter_map(|count| ChannelCount::new(count).ok())
        .map(|count| advertised_layout(&position, count))
        .collect();
    Some(advertised)
}

fn positions(value: &Value) -> Vec<u32> {
    match value {
        Value::ValueArray(ValueArray::Id(channels)) => {
            channels.iter().map(|Id(raw)| *raw).collect()
        }

        _ => Vec::new(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AdvertisedRoute {
    pub(crate) index: Option<i32>,
    pub(crate) seats: Vec<i32>,
    pub(crate) channel_volumes: Vec<f32>,
    pub(crate) port: SinkPort,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RouteSetting {
    Volume(Gain),
    Mute(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RouteChange {
    pub(crate) index: i32,
    pub(crate) seat: i32,
    pub(crate) channel_volumes: Vec<f32>,
    pub(crate) setting: RouteSetting,
}

impl RouteChange {
    pub(crate) fn can_be_made(&self) -> bool {
        match self.setting {
            RouteSetting::Volume(_) => !self.channel_volumes.is_empty(),
            RouteSetting::Mute(_) => true,
        }
    }

    fn props(&self) -> Property {
        match self.setting {
            RouteSetting::Volume(gain) => Property::new(
                sys::SPA_PROP_channelVolumes,
                Value::ValueArray(ValueArray::Float(self.balanced(gain))),
            ),
            RouteSetting::Mute(muted) => Property::new(sys::SPA_PROP_mute, Value::Bool(muted)),
        }
    }

    fn balanced(&self, gain: Gain) -> Vec<f32> {
        let loudest = self
            .channel_volumes
            .iter()
            .copied()
            .filter(|volume| volume.is_finite())
            .fold(0.0_f32, f32::max);
        let wanted = gain.get();

        if loudest <= 0.0 {
            return vec![wanted; self.channel_volumes.len()];
        }
        self.channel_volumes
            .iter()
            .map(|volume| {
                let share = if volume.is_finite() {
                    volume.max(0.0) / loudest
                } else {
                    1.0
                };
                wanted * share
            })
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Levels {
    channel_volumes: Vec<f32>,
    loudest: Option<Gain>,
    muted: bool,
}

impl Levels {
    fn of(value: &Value) -> Self {
        let Value::Object(object) = value else {
            return Self::default();
        };
        let mut levels = Self::default();

        for property in &object.properties {
            match (property.key, &property.value) {
                (sys::SPA_PROP_channelVolumes, Value::ValueArray(ValueArray::Float(volumes))) => {
                    levels.channel_volumes.clone_from(volumes);
                    levels.loudest = volumes
                        .iter()
                        .copied()
                        .filter_map(|volume| Gain::new(volume).ok())
                        .reduce(|loudest, volume| if volume > loudest { volume } else { loudest });
                }

                (sys::SPA_PROP_mute, Value::Bool(muted)) => levels.muted = *muted,
                _ => {}
            }
        }
        levels
    }
}

pub(crate) fn parse_route(value: &Value) -> Option<AdvertisedRoute> {
    let Value::Object(object) = value else {
        return None;
    };

    if object.type_ != sys::SPA_TYPE_OBJECT_ParamRoute {
        return None;
    }

    let mut index = None;
    let mut seat = None;
    let mut seats = Vec::new();
    let mut description = None;
    let mut name = None;
    let mut plugged = Plugged::Unsaid;
    let mut hardware_volume = HardwareVolume::Unsaid;
    let mut levels = Levels::default();
    let mut direction = None;

    for property in &object.properties {
        match (property.key, &property.value) {
            (sys::SPA_PARAM_ROUTE_direction, value) => direction = first_id(value),
            (sys::SPA_PARAM_ROUTE_index, Value::Int(held)) => index = Some(*held),
            (sys::SPA_PARAM_ROUTE_device, Value::Int(index)) => seat = Some(*index),

            (sys::SPA_PARAM_ROUTE_devices, Value::ValueArray(ValueArray::Int(indexes))) => {
                seats = indexes.clone();
            }

            (sys::SPA_PARAM_ROUTE_name, Value::String(named)) => name = Some(named.clone()),

            (sys::SPA_PARAM_ROUTE_description, Value::String(drawn)) => {
                description = Some(drawn.clone());
            }

            (sys::SPA_PARAM_ROUTE_available, value) => {
                plugged = first_id(value).map_or(Plugged::Unsaid, plugged_as);
            }

            (sys::SPA_PARAM_ROUTE_info, Value::Struct(items)) => {
                hardware_volume = hardware_volume_of(items);
            }

            (sys::SPA_PARAM_ROUTE_props, value) => levels = Levels::of(value),
            _ => {}
        }
    }

    if direction != Some(Direction::Output.as_raw()) {
        return None;
    }

    seats.extend(seat.filter(|held| !seats.contains(held)));

    if seats.is_empty() {
        return None;
    }

    Some(AdvertisedRoute {
        index,
        seats,
        channel_volumes: levels.channel_volumes,
        port: SinkPort {
            description: description.or(name)?,
            plugged,
            hardware_volume,
            volume: levels.loudest,
            muted: levels.muted,
        },
    })
}

pub(crate) fn route_change(turned: &RouteChange) -> Value {
    Value::Object(Object {
        type_: sys::SPA_TYPE_OBJECT_ParamRoute,
        id: sys::SPA_PARAM_Route,
        properties: vec![
            Property::new(sys::SPA_PARAM_ROUTE_index, Value::Int(turned.index)),
            Property::new(sys::SPA_PARAM_ROUTE_device, Value::Int(turned.seat)),
            Property::new(
                sys::SPA_PARAM_ROUTE_props,
                Value::Object(Object {
                    type_: sys::SPA_TYPE_OBJECT_Props,
                    id: sys::SPA_PARAM_Route,
                    properties: vec![turned.props()],
                }),
            ),
            Property::new(sys::SPA_PARAM_ROUTE_save, Value::Bool(true)),
        ],
    })
}

const ROUTE_HARDWARE_VOLUME: &str = "route.hw-volume";

fn hardware_volume_of(items: &[Value]) -> HardwareVolume {
    let mut said = items.iter().filter_map(|item| match item {
        Value::String(text) => Some(text.as_str()),
        _ => None,
    });

    while let Some(key) = said.next() {
        let Some(value) = said.next() else {
            return HardwareVolume::Unsaid;
        };

        if key == ROUTE_HARDWARE_VOLUME {
            return match value {
                "true" => HardwareVolume::Yes,
                "false" => HardwareVolume::No,
                _ => HardwareVolume::Unsaid,
            };
        }
    }
    HardwareVolume::Unsaid
}

pub(crate) fn parse_profile(value: &Value) -> Option<CardProfile> {
    let Value::Object(object) = value else {
        return None;
    };

    if object.type_ != sys::SPA_TYPE_OBJECT_ParamProfile {
        return None;
    }

    let mut index = None;
    let mut description = None;
    let mut name = None;

    for property in &object.properties {
        match (property.key, &property.value) {
            (sys::SPA_PARAM_PROFILE_index, Value::Int(held)) => {
                index = u32::try_from(*held).ok().map(ProfileIndex::new);
            }

            (sys::SPA_PARAM_PROFILE_description, Value::String(drawn)) => {
                description = Some(drawn.clone());
            }

            (sys::SPA_PARAM_PROFILE_name, Value::String(named)) => name = Some(named.clone()),
            _ => {}
        }
    }

    Some(CardProfile {
        index: index?,
        description: description.or(name)?,
    })
}

const fn plugged_as(availability: u32) -> Plugged {
    match availability {
        sys::SPA_PARAM_AVAILABILITY_no => Plugged::No,
        sys::SPA_PARAM_AVAILABILITY_yes => Plugged::Yes,
        _ => Plugged::Unsaid,
    }
}

pub(crate) fn parse_allowed_rates(json: &str) -> Vec<SampleRate> {
    json.trim_matches(|c: char| c == '[' || c == ']' || c.is_whitespace())
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|piece| !piece.is_empty())
        .filter_map(|piece| piece.parse::<u32>().ok())
        .filter_map(|hz| SampleRate::new(hz).ok())
        .collect()
}

pub(crate) fn parse_rate(value: &str) -> Option<SampleRate> {
    let hz = value.trim().parse::<u32>().ok()?;
    SampleRate::new(hz).ok()
}

pub(crate) fn parse_default_sink(json: &str) -> Option<String> {
    let key = "\"name\"";
    let rest = json.split_once(key)?.1;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let (name, _) = rest.split_once('"')?;
    Some(name.to_owned())
}

const fn words_of(format: SampleFormat, word: WireWord) -> Words {
    match (format, word) {
        (SampleFormat::S24, WireWord::Packed) => Words::Packed,
        (SampleFormat::S24, WireWord::Padded) => Words::Padded,
        _ => Words::Whole,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use libspa::{
        pod::{deserialize::PodDeserializer, serialize::PodSerializer},
        utils::{Choice, ChoiceFlags},
    };

    use super::*;

    fn spanning(kind: ChoiceEnum<i32>) -> Value {
        Value::Choice(ChoiceValue::Int(Choice(ChoiceFlags::empty(), kind)))
    }

    fn advertising(key: u32, value: Value) -> Value {
        Value::Object(Object {
            type_: sys::SPA_TYPE_OBJECT_Format,
            id: sys::SPA_PARAM_EnumFormat,
            properties: vec![
                Property::new(
                    sys::SPA_FORMAT_mediaType,
                    Value::Id(Id(sys::SPA_MEDIA_TYPE_audio)),
                ),
                Property::new(
                    sys::SPA_FORMAT_mediaSubtype,
                    Value::Id(Id(sys::SPA_MEDIA_SUBTYPE_raw)),
                ),
                Property::new(
                    sys::SPA_FORMAT_AUDIO_format,
                    Value::Id(Id(sys::SPA_AUDIO_FORMAT_S16_LE)),
                ),
                Property::new(key, value),
            ],
        })
    }

    fn routed(direction: u32, properties: Vec<Property>) -> Value {
        let mut held = vec![Property::new(
            sys::SPA_PARAM_ROUTE_direction,
            Value::Id(Id(direction)),
        )];

        held.extend(properties);

        Value::Object(Object {
            type_: sys::SPA_TYPE_OBJECT_ParamRoute,
            id: sys::SPA_PARAM_Route,
            properties: held,
        })
    }

    fn a_headphone_jack(available: u32) -> Vec<Property> {
        vec![
            Property::new(sys::SPA_PARAM_ROUTE_device, Value::Int(1)),
            Property::new(
                sys::SPA_PARAM_ROUTE_name,
                Value::String("analog-output-headphones".to_owned()),
            ),
            Property::new(
                sys::SPA_PARAM_ROUTE_description,
                Value::String("Headphones".to_owned()),
            ),
            Property::new(sys::SPA_PARAM_ROUTE_available, Value::Id(Id(available))),
        ]
    }

    fn running(format: AudioFormat, hz: u32) -> Vec<u8> {
        let mut info = AudioInfoRaw::new();

        info.set_format(format);
        info.set_rate(hz);
        info.set_channels(2);

        let object = Value::Object(Object {
            type_: sys::SPA_TYPE_OBJECT_Format,
            id: sys::SPA_PARAM_Format,
            properties: info.into(),
        });

        libspa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &object)
            .expect("a format pod serialises")
            .0
            .into_inner()
    }

    #[test]
    fn a_running_device_names_its_rate_whatever_sample_format_it_runs_in() {
        for format in [AudioFormat::F32P, AudioFormat::S32LE, AudioFormat::S24_32LE] {
            let bytes = running(format, 44_100);
            let pod = Pod::from_bytes(&bytes).expect("a pod");

            assert_eq!(running_rate(pod), Some(SampleRate::HZ_44100));
        }
    }

    #[test]
    fn a_route_names_the_seat_it_serves_and_whether_anything_is_plugged_into_it() {
        let plugged = parse_route(&routed(
            Direction::Output.as_raw(),
            a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes),
        ))
        .expect("an output route");

        assert_eq!(plugged.seats, vec![1]);
        assert_eq!(plugged.port.description, "Headphones");
        assert_eq!(plugged.port.plugged, Plugged::Yes);

        for (available, read_as) in [
            (sys::SPA_PARAM_AVAILABILITY_no, Plugged::No),
            (sys::SPA_PARAM_AVAILABILITY_unknown, Plugged::Unsaid),
        ] {
            let route = parse_route(&routed(
                Direction::Output.as_raw(),
                a_headphone_jack(available),
            ))
            .expect("an output route");

            assert_eq!(route.port.plugged, read_as);
        }
    }

    fn told(pairs: &[(&str, &str)]) -> Property {
        let mut items = vec![Value::Int(pairs.len() as i32)];

        for (key, value) in pairs {
            items.push(Value::String((*key).to_owned()));
            items.push(Value::String((*value).to_owned()));
        }

        Property::new(sys::SPA_PARAM_ROUTE_info, Value::Struct(items))
    }

    #[test]
    fn a_route_says_whether_the_volume_on_its_port_is_the_hardwares_own() {
        for (said, read_as) in [
            ("true", HardwareVolume::Yes),
            ("false", HardwareVolume::No),
            ("neither", HardwareVolume::Unsaid),
        ] {
            let mut properties = a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes);

            properties.push(told(&[
                ("port.type", "headphones"),
                ("route.hw-mute", "true"),
                ("route.hw-volume", said),
            ]));

            let route = parse_route(&routed(Direction::Output.as_raw(), properties))
                .expect("an output route");

            assert_eq!(route.port.hardware_volume, read_as, "reading {said}");
        }
    }

    fn at_levels(volumes: &[f32], muted: bool) -> Property {
        Property::new(
            sys::SPA_PARAM_ROUTE_props,
            Value::Object(Object {
                type_: sys::SPA_TYPE_OBJECT_Props,
                id: sys::SPA_PARAM_Route,
                properties: vec![
                    Property::new(
                        sys::SPA_PROP_channelVolumes,
                        Value::ValueArray(ValueArray::Float(volumes.to_vec())),
                    ),
                    Property::new(sys::SPA_PROP_mute, Value::Bool(muted)),
                ],
            }),
        )
    }

    #[test]
    fn a_route_reads_its_loudest_channel_as_its_volume_and_its_mute_apart_from_it() {
        let mut properties = a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes);

        properties.push(Property::new(sys::SPA_PARAM_ROUTE_index, Value::Int(4)));
        properties.push(at_levels(&[0.125, 0.25], false));

        let route =
            parse_route(&routed(Direction::Output.as_raw(), properties)).expect("an output route");

        assert_eq!(route.index, Some(4));
        assert_eq!(route.channel_volumes, vec![0.125, 0.25]);
        assert_eq!(route.port.volume, Gain::new(0.25).ok());

        let mut properties = a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes);

        properties.push(at_levels(&[0.125, 0.25], true));

        let muted =
            parse_route(&routed(Direction::Output.as_raw(), properties)).expect("an output route");

        assert_eq!(muted.port.volume, Gain::new(0.25).ok());
        assert!(muted.port.muted);
        assert!(!route.port.muted);

        let bare = parse_route(&routed(
            Direction::Output.as_raw(),
            a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes),
        ))
        .expect("an output route");

        assert_eq!(bare.port.volume, None);
        assert!(bare.channel_volumes.is_empty());
    }

    fn changed(channel_volumes: &[f32], setting: RouteSetting) -> Vec<Property> {
        let Value::Object(object) = route_change(&RouteChange {
            index: 4,
            seat: 1,
            channel_volumes: channel_volumes.to_vec(),
            setting,
        }) else {
            panic!("a route is an object");
        };
        let said = |key| {
            object
                .properties
                .iter()
                .find(|property| property.key == key)
                .map(|property| property.value.clone())
        };

        assert_eq!(said(sys::SPA_PARAM_ROUTE_index), Some(Value::Int(4)));
        assert_eq!(said(sys::SPA_PARAM_ROUTE_device), Some(Value::Int(1)));
        assert_eq!(said(sys::SPA_PARAM_ROUTE_save), Some(Value::Bool(true)));
        match said(sys::SPA_PARAM_ROUTE_props) {
            Some(Value::Object(props)) => props.properties,
            _ => panic!("a route's props are an object"),
        }
    }

    fn volumes_in(props: &[Property]) -> Option<Vec<f32>> {
        props
            .iter()
            .find_map(|property| match (property.key, &property.value) {
                (sys::SPA_PROP_channelVolumes, Value::ValueArray(ValueArray::Float(volumes))) => {
                    Some(volumes.clone())
                }

                _ => None,
            })
    }

    fn mute_in(props: &[Property]) -> Option<bool> {
        props
            .iter()
            .find_map(|property| match (property.key, &property.value) {
                (sys::SPA_PROP_mute, Value::Bool(muted)) => Some(*muted),
                _ => None,
            })
    }

    #[test]
    fn a_turned_route_keeps_its_balance_leaves_its_mute_and_asks_to_be_remembered() {
        let eighth = Gain::new(0.125).expect("in range");
        let half = Gain::new(0.5).expect("in range");

        let turned = changed(&[0.5, 0.25, 0.0], RouteSetting::Volume(eighth));
        let silent = changed(&[0.0, 0.0], RouteSetting::Volume(half));

        assert_eq!(volumes_in(&turned), Some(vec![0.125, 0.0625, 0.0]));
        assert_eq!(
            mute_in(&turned),
            None,
            "turning the route said whether it is muted"
        );
        assert_eq!(volumes_in(&silent), Some(vec![0.5, 0.5]));
    }

    #[test]
    fn a_muted_route_is_told_its_mute_and_nothing_of_its_volume() {
        let muted = changed(&[0.5, 0.25], RouteSetting::Mute(true));
        let unmuted = changed(&[], RouteSetting::Mute(false));

        assert_eq!(mute_in(&muted), Some(true));
        assert_eq!(volumes_in(&muted), None);
        assert_eq!(mute_in(&unmuted), Some(false));
        assert!(
            RouteChange {
                index: 0,
                seat: 0,
                channel_volumes: Vec::new(),
                setting: RouteSetting::Mute(false),
            }
            .can_be_made()
        );
        assert!(
            !RouteChange {
                index: 0,
                seat: 0,
                channel_volumes: Vec::new(),
                setting: RouteSetting::Volume(Gain::UNITY),
            }
            .can_be_made()
        );
    }

    #[test]
    fn a_route_that_says_nothing_about_its_volume_is_unsaid_rather_than_software() {
        let bare = parse_route(&routed(
            Direction::Output.as_raw(),
            a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes),
        ))
        .expect("an output route");

        assert_eq!(bare.port.hardware_volume, HardwareVolume::Unsaid);

        let mut properties = a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes);

        properties.push(told(&[("port.type", "headphones")]));

        let quiet =
            parse_route(&routed(Direction::Output.as_raw(), properties)).expect("an output route");

        assert_eq!(quiet.port.hardware_volume, HardwareVolume::Unsaid);
    }

    fn a_profile(properties: Vec<Property>) -> Value {
        Value::Object(Object {
            type_: sys::SPA_TYPE_OBJECT_ParamProfile,
            id: sys::SPA_PARAM_Profile,
            properties,
        })
    }

    #[test]
    fn a_profile_is_drawn_by_what_it_calls_itself_and_named_where_it_describes_nothing() {
        let described = a_profile(vec![
            Property::new(sys::SPA_PARAM_PROFILE_index, Value::Int(1)),
            Property::new(
                sys::SPA_PARAM_PROFILE_name,
                Value::String("output:analog-stereo+input:analog-stereo".to_owned()),
            ),
            Property::new(
                sys::SPA_PARAM_PROFILE_description,
                Value::String("Analog Stereo Duplex".to_owned()),
            ),
        ]);

        assert_eq!(
            parse_profile(&described),
            Some(CardProfile {
                index: ProfileIndex::new(1),
                description: "Analog Stereo Duplex".to_owned(),
            })
        );

        let bare = a_profile(vec![
            Property::new(sys::SPA_PARAM_PROFILE_index, Value::Int(0)),
            Property::new(sys::SPA_PARAM_PROFILE_name, Value::String("off".to_owned())),
        ]);
        let off = parse_profile(&bare).expect("a profile");

        assert_eq!(off.description, "off");

        let unnumbered = a_profile(vec![Property::new(
            sys::SPA_PARAM_PROFILE_name,
            Value::String("off".to_owned()),
        )]);

        assert_eq!(parse_profile(&unnumbered), None);
    }

    #[test]
    fn a_route_is_not_read_as_a_profile() {
        assert_eq!(
            parse_profile(&routed(
                Direction::Output.as_raw(),
                a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes),
            )),
            None
        );
    }

    #[test]
    fn a_route_that_is_not_an_output_or_names_no_seat_is_not_a_port_a_sink_comes_out_of() {
        assert_eq!(
            parse_route(&routed(
                Direction::Input.as_raw(),
                a_headphone_jack(sys::SPA_PARAM_AVAILABILITY_yes)
            )),
            None,
            "a microphone was read as a port a sink comes out of"
        );
        assert_eq!(
            parse_route(&routed(Direction::Output.as_raw(), Vec::new())),
            None
        );
    }

    #[test]
    fn a_route_the_card_offers_names_every_seat_it_would_serve() {
        let offered = parse_route(&routed(
            Direction::Output.as_raw(),
            vec![
                Property::new(
                    sys::SPA_PARAM_ROUTE_devices,
                    Value::ValueArray(ValueArray::Int(vec![7, 8, 9])),
                ),
                Property::new(
                    sys::SPA_PARAM_ROUTE_description,
                    Value::String("HDMI / DisplayPort 2".to_owned()),
                ),
                Property::new(
                    sys::SPA_PARAM_ROUTE_available,
                    Value::Id(Id(sys::SPA_PARAM_AVAILABILITY_no)),
                ),
            ],
        ))
        .expect("an output route");

        assert_eq!(offered.seats, vec![7, 8, 9]);
        assert_eq!(offered.port.plugged, Plugged::No);
    }

    #[test]
    fn a_route_that_describes_itself_with_nothing_but_a_name_is_drawn_by_that_name() {
        let named = parse_route(&routed(
            Direction::Output.as_raw(),
            vec![
                Property::new(sys::SPA_PARAM_ROUTE_device, Value::Int(4)),
                Property::new(
                    sys::SPA_PARAM_ROUTE_name,
                    Value::String("analog-output".to_owned()),
                ),
            ],
        ))
        .expect("an output route");

        assert_eq!(named.seats, vec![4]);
        assert_eq!(named.port.description, "analog-output");
        assert_eq!(named.port.plugged, Plugged::Unsaid);
    }

    fn rates_of(value: Value) -> Vec<SampleRate> {
        parse_enum_format(&advertising(sys::SPA_FORMAT_AUDIO_rate, value))
            .expect("an audio format")
            .rates
    }

    fn layouts_of(value: Value) -> Vec<ChannelLayout> {
        parse_enum_format(&advertising(sys::SPA_FORMAT_AUDIO_channels, value))
            .expect("an audio format")
            .layouts
    }

    fn placed_advertisement(count: i32, position: Option<Vec<u32>>) -> Value {
        let mut properties = vec![
            Property::new(
                sys::SPA_FORMAT_mediaType,
                Value::Id(Id(sys::SPA_MEDIA_TYPE_audio)),
            ),
            Property::new(
                sys::SPA_FORMAT_mediaSubtype,
                Value::Id(Id(sys::SPA_MEDIA_SUBTYPE_raw)),
            ),
            Property::new(
                sys::SPA_FORMAT_AUDIO_format,
                Value::Id(Id(sys::SPA_AUDIO_FORMAT_S32_LE)),
            ),
            Property::new(sys::SPA_FORMAT_AUDIO_channels, Value::Int(count)),
        ];

        if let Some(position) = position {
            properties.push(Property::new(
                sys::SPA_FORMAT_AUDIO_position,
                Value::ValueArray(ValueArray::Id(position.into_iter().map(Id).collect())),
            ));
        }

        Value::Object(Object {
            type_: sys::SPA_TYPE_OBJECT_Format,
            id: sys::SPA_PARAM_EnumFormat,
            properties,
        })
    }

    fn advertised_as(layout: ChannelLayout) -> Vec<ChannelLayout> {
        let count = i32::from(layout.count().get());
        let position = spa_position(layout)[..usize::from(layout.count().get())].to_vec();

        parse_enum_format(&placed_advertisement(count, Some(position)))
            .expect("an audio format")
            .layouts
    }

    #[test]
    fn every_named_layout_a_sink_places_is_advertised_as_itself() {
        for layout in ChannelLayout::NAMED {
            assert_eq!(
                advertised_as(layout),
                vec![layout],
                "{layout} was advertised as another layout"
            );
        }
    }

    #[test]
    fn a_five_point_oh_or_six_point_one_sink_is_not_listed_as_unnamed_channels() {
        assert_eq!(
            advertised_as(ChannelLayout::Surround50),
            vec![ChannelLayout::Surround50]
        );
        assert_eq!(
            advertised_as(ChannelLayout::Surround61),
            vec![ChannelLayout::Surround61]
        );
    }

    #[test]
    fn six_channels_without_a_low_frequency_channel_are_not_listed_as_five_point_one() {
        let six_oh = vec![
            sys::SPA_AUDIO_CHANNEL_FL,
            sys::SPA_AUDIO_CHANNEL_FR,
            sys::SPA_AUDIO_CHANNEL_FC,
            sys::SPA_AUDIO_CHANNEL_RC,
            sys::SPA_AUDIO_CHANNEL_SL,
            sys::SPA_AUDIO_CHANNEL_SR,
        ];

        assert_eq!(
            parse_enum_format(&placed_advertisement(6, Some(six_oh)))
                .expect("an audio format")
                .layouts,
            vec![
                ChannelLayout::placed(Places::of([
                    ChannelPosition::FrontLeft,
                    ChannelPosition::FrontRight,
                    ChannelPosition::FrontCenter,
                    ChannelPosition::RearCenter,
                    ChannelPosition::SideLeft,
                    ChannelPosition::SideRight,
                ]))
                .expect("six places")
            ]
        );
    }

    #[test]
    fn a_layout_no_name_covers_is_advertised_and_settled_as_the_places_it_holds() {
        let placed = |positions: &[ChannelPosition]| {
            ChannelLayout::placed(Places::of(positions.iter().copied())).expect("places")
        };

        for layout in [
            placed(&[
                ChannelPosition::FrontLeft,
                ChannelPosition::FrontRight,
                ChannelPosition::FrontCenter,
            ]),
            placed(&[
                ChannelPosition::FrontLeft,
                ChannelPosition::FrontRight,
                ChannelPosition::Lfe,
            ]),
            placed(&[
                ChannelPosition::FrontLeft,
                ChannelPosition::FrontRight,
                ChannelPosition::FrontCenter,
                ChannelPosition::RearLeft,
                ChannelPosition::RearRight,
                ChannelPosition::SideLeft,
                ChannelPosition::SideRight,
            ]),
        ] {
            let count = layout.count();
            let asked = spa_position(layout);

            assert_eq!(advertised_as(layout), vec![layout]);
            assert_eq!(
                named_by(&asked, count),
                layout,
                "{layout} did not read back as itself once the graph settled on it"
            );
        }

        let crossed = [
            sys::SPA_AUDIO_CHANNEL_FL,
            sys::SPA_AUDIO_CHANNEL_FC,
            sys::SPA_AUDIO_CHANNEL_FR,
        ];

        assert_eq!(
            named_by(&crossed, ChannelCount::new(3).expect("three channels")),
            ChannelLayout::Discrete(ChannelCount::new(3).expect("three channels")),
            "a format echoing its places in another order was read as the order asked"
        );
    }

    #[test]
    fn a_five_point_one_sink_is_itself_in_alsa_order_or_with_its_rears_on_the_sides() {
        let alsa_order = vec![
            sys::SPA_AUDIO_CHANNEL_FL,
            sys::SPA_AUDIO_CHANNEL_FR,
            sys::SPA_AUDIO_CHANNEL_RL,
            sys::SPA_AUDIO_CHANNEL_RR,
            sys::SPA_AUDIO_CHANNEL_FC,
            sys::SPA_AUDIO_CHANNEL_LFE,
        ];
        let on_the_sides = vec![
            sys::SPA_AUDIO_CHANNEL_FL,
            sys::SPA_AUDIO_CHANNEL_FR,
            sys::SPA_AUDIO_CHANNEL_FC,
            sys::SPA_AUDIO_CHANNEL_LFE,
            sys::SPA_AUDIO_CHANNEL_SL,
            sys::SPA_AUDIO_CHANNEL_SR,
        ];
        let layouts = |position| {
            parse_enum_format(&placed_advertisement(6, Some(position)))
                .expect("an audio format")
                .layouts
        };

        assert_eq!(layouts(alsa_order), vec![ChannelLayout::Surround51]);
        assert_eq!(layouts(on_the_sides), vec![ChannelLayout::Surround51]);
    }

    #[test]
    fn a_sink_naming_no_positions_is_listed_by_its_count() {
        let layouts = |position| {
            parse_enum_format(&placed_advertisement(6, position))
                .expect("an audio format")
                .layouts
        };

        assert_eq!(layouts(None), vec![ChannelLayout::Surround51]);
        assert_eq!(layouts(Some(vec![0; 6])), vec![ChannelLayout::Surround51]);
        assert_eq!(layouts(Some(Vec::new())), vec![ChannelLayout::Surround51]);
    }

    #[test]
    fn positions_for_another_count_than_the_one_offered_leave_it_listed_by_count() {
        let stereo = vec![sys::SPA_AUDIO_CHANNEL_FL, sys::SPA_AUDIO_CHANNEL_FR];

        assert_eq!(
            parse_enum_format(&placed_advertisement(6, Some(stereo)))
                .expect("an audio format")
                .layouts,
            vec![ChannelLayout::Surround51]
        );
    }

    #[test]
    fn positions_are_read_whichever_property_comes_first() {
        let mut advertisement = placed_advertisement(
            5,
            Some(spa_position(ChannelLayout::Surround50)[..5].to_vec()),
        );

        if let Value::Object(object) = &mut advertisement {
            object.properties.reverse();
        }

        assert_eq!(
            parse_enum_format(&advertisement)
                .expect("an audio format")
                .layouts,
            vec![ChannelLayout::Surround50]
        );
    }

    #[test]
    fn an_advertisement_through_the_real_parser_keeps_its_positions() {
        let advertisement = placed_advertisement(
            6,
            Some(spa_position(ChannelLayout::Surround51)[..6].to_vec()),
        );
        let bytes = PodSerializer::serialize(Cursor::new(Vec::new()), &advertisement)
            .expect("a serialised pod")
            .0
            .into_inner();
        let (_, parsed) = PodDeserializer::deserialize_any_from(&bytes).expect("a parsed pod");

        assert_eq!(
            parse_enum_format(&parsed).expect("an audio format").layouts,
            vec![ChannelLayout::Surround51]
        );
    }

    #[test]
    fn a_rate_range_names_every_standard_rate_inside_it_rather_than_three() {
        let rates = rates_of(spanning(ChoiceEnum::Range {
            default: 48_000,
            min: 8_000,
            max: 192_000,
        }));

        assert_eq!(
            rates.iter().map(|rate| rate.hz()).collect::<Vec<_>>(),
            vec![
                8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 64_000, 88_200, 96_000,
                176_400, 192_000
            ]
        );
        assert!(
            rates.contains(&SampleRate::HZ_96000),
            "a rate the hardware would have taken natively was discarded"
        );
        assert!(
            !rates.contains(&SampleRate::HZ_352800),
            "a rate past the span was named"
        );
    }

    #[test]
    fn a_rate_range_keeps_the_rate_it_defaults_to_even_where_the_span_holds_nothing() {
        let rates = rates_of(spanning(ChoiceEnum::Range {
            default: 48_000,
            min: 1,
            max: -1,
        }));

        assert_eq!(rates, vec![SampleRate::HZ_48000]);
    }

    #[test]
    fn a_stepped_rate_names_only_the_values_the_step_lands_on() {
        let rates = rates_of(spanning(ChoiceEnum::Step {
            default: 48_000,
            min: 48_000,
            max: 192_000,
            step: 48_000,
        }));

        assert_eq!(
            rates,
            vec![
                SampleRate::HZ_48000,
                SampleRate::HZ_96000,
                SampleRate::HZ_192000
            ],
            "a step that skips 44.1 kHz still offered it"
        );
    }

    #[test]
    fn a_step_from_the_lowest_integer_answers_without_overflowing() {
        let widest = Spanned {
            default: 0,
            min: i32::MIN,
            max: i32::MAX,
            step: 3,
        };

        assert!(widest.holds(i32::MIN));
        assert!(widest.holds(i32::MAX));
        assert!(widest.holds(1));
        assert!(!widest.holds(0));
        assert!(!widest.holds(48_000));

        let rates = rates_of(spanning(ChoiceEnum::Step {
            default: 48_000,
            min: i32::MIN,
            max: i32::MAX,
            step: 2,
        }));

        assert_eq!(
            rates.iter().map(|rate| rate.hz()).collect::<Vec<_>>(),
            vec![
                8_000, 16_000, 22_050, 32_000, 44_100, 48_000, 64_000, 88_200, 96_000, 176_400,
                192_000, 352_800, 384_000, 705_600, 768_000
            ],
            "an odd rate was taken as a step of two from an even floor"
        );
    }

    #[test]
    fn an_enumerated_rate_list_is_taken_exactly_as_the_device_gave_it() {
        let rates = rates_of(spanning(ChoiceEnum::Enum {
            default: 48_000,
            alternatives: vec![44_100, 96_000],
        }));

        assert_eq!(
            rates,
            vec![
                SampleRate::HZ_48000,
                SampleRate::HZ_44100,
                SampleRate::HZ_96000
            ]
        );
    }

    #[test]
    fn a_single_rate_is_the_whole_of_what_that_device_offers() {
        assert_eq!(rates_of(Value::Int(48_000)), vec![SampleRate::HZ_48000]);
        assert_eq!(
            rates_of(spanning(ChoiceEnum::None(44_100))),
            vec![SampleRate::HZ_44100]
        );
    }

    #[test]
    fn a_channel_range_names_every_count_inside_it_rather_than_its_ends() {
        let layouts = layouts_of(spanning(ChoiceEnum::Range {
            default: 2,
            min: 1,
            max: 8,
        }));

        assert_eq!(
            layouts,
            vec![
                ChannelLayout::Mono,
                ChannelLayout::Stereo,
                ChannelLayout::from_count(ChannelCount::new(3).expect("three channels")),
                ChannelLayout::Quad,
                ChannelLayout::from_count(ChannelCount::new(5).expect("five channels")),
                ChannelLayout::Surround51,
                ChannelLayout::from_count(ChannelCount::new(7).expect("seven channels")),
                ChannelLayout::Surround71,
            ]
        );
    }

    #[test]
    fn a_channel_range_is_capped_at_the_widest_count_the_domain_carries() {
        let layouts = layouts_of(spanning(ChoiceEnum::Range {
            default: 2,
            min: 1,
            max: i32::MAX,
        }));

        assert_eq!(
            layouts.len(),
            usize::from(ChannelCount::MAX.get()),
            "a range past the domain named a layout it cannot hold"
        );
        assert_eq!(layouts.first(), Some(&ChannelLayout::Mono));
    }

    #[test]
    fn allowed_rates_parse_the_daemons_json_array() {
        let rates = parse_allowed_rates("[ 44100, 48000, 96000 ]");

        assert_eq!(
            rates,
            vec![
                SampleRate::HZ_44100,
                SampleRate::HZ_48000,
                SampleRate::HZ_96000
            ]
        );
    }

    #[test]
    fn a_single_allowed_rate_parses() {
        assert_eq!(parse_allowed_rates("[ 48000 ]"), vec![SampleRate::HZ_48000]);
    }

    #[test]
    fn an_empty_allowed_rates_list_yields_nothing() {
        assert!(parse_allowed_rates("[ ]").is_empty());
        assert!(parse_allowed_rates("").is_empty());
    }

    #[test]
    fn rates_the_domain_rejects_are_dropped_rather_than_panicking() {
        assert_eq!(
            parse_allowed_rates("[ 0, 48000, 999999999 ]"),
            vec![SampleRate::HZ_48000]
        );
    }

    #[test]
    fn the_graph_rate_parses_as_a_bare_integer() {
        assert_eq!(parse_rate("48000"), Some(SampleRate::HZ_48000));
        assert_eq!(parse_rate(" 44100 "), Some(SampleRate::HZ_44100));
    }

    #[test]
    fn an_unforced_graph_rate_of_zero_is_not_a_rate() {
        assert_eq!(parse_rate("0"), None);
        assert_eq!(parse_rate(""), None);
        assert_eq!(parse_rate("1/48000"), None);
    }

    #[test]
    fn the_default_sink_name_is_lifted_out_of_its_json() {
        assert_eq!(
            parse_default_sink(r#"{"name":"alsa_output.pci-0000_00_1f.3.analog-stereo"}"#),
            Some("alsa_output.pci-0000_00_1f.3.analog-stereo".to_owned())
        );
        assert_eq!(
            parse_default_sink(r#"{ "name" : "auto_null" }"#),
            Some("auto_null".to_owned())
        );
    }

    #[test]
    fn a_default_sink_payload_without_a_name_is_not_a_sink() {
        assert_eq!(parse_default_sink("{}"), None);
        assert_eq!(parse_default_sink(""), None);
    }

    #[test]
    fn spa_sample_formats_map_only_to_the_four_we_carry() {
        assert_eq!(
            sample_format(sys::SPA_AUDIO_FORMAT_S16_LE),
            Some(SampleFormat::S16)
        );
        assert_eq!(
            sample_format(sys::SPA_AUDIO_FORMAT_S24_32_LE),
            Some(SampleFormat::S24)
        );
        assert_eq!(
            sample_format(sys::SPA_AUDIO_FORMAT_S32_LE),
            Some(SampleFormat::S32)
        );
        assert_eq!(
            sample_format(sys::SPA_AUDIO_FORMAT_F32_LE),
            Some(SampleFormat::F32)
        );
        assert_eq!(
            sample_format(sys::SPA_AUDIO_FORMAT_S24_LE),
            Some(SampleFormat::S24)
        );
        assert_eq!(sample_format(sys::SPA_AUDIO_FORMAT_UNKNOWN), None);
    }

    #[test]
    fn every_format_round_trips_through_its_spa_identifier() {
        for format in [
            SampleFormat::S16,
            SampleFormat::S24,
            SampleFormat::S32,
            SampleFormat::F32,
        ] {
            for word in [WireWord::Padded, WireWord::Packed] {
                assert_eq!(sample_format(spa_format(format, word).0), Some(format));
            }
        }
    }

    #[test]
    fn only_the_twenty_four_bit_word_is_narrower_on_the_wire_than_it_is_in_memory() {
        assert!(packs_narrower(SampleFormat::S24));

        for format in [SampleFormat::S16, SampleFormat::S32, SampleFormat::F32] {
            assert!(!packs_narrower(format));
            assert_eq!(
                spa_format(format, WireWord::Packed),
                spa_format(format, WireWord::Padded),
                "{format} named a packed word it does not have"
            );
        }
    }

    #[test]
    fn the_two_twenty_four_bit_words_are_told_apart_by_the_one_that_is_packed() {
        assert_eq!(
            WireWord::of(spa_format(SampleFormat::S24, WireWord::Packed)),
            WireWord::Packed
        );
        assert_eq!(
            WireWord::of(spa_format(SampleFormat::S24, WireWord::Padded)),
            WireWord::Padded
        );
        assert_eq!(
            WireWord::of(AudioFormat(sys::SPA_AUDIO_FORMAT_S32_LE)),
            WireWord::Padded
        );
    }

    #[test]
    fn a_device_advertising_both_twenty_four_bit_words_offers_the_depth_once() {
        let advertised = one_of_each(
            [
                sys::SPA_AUDIO_FORMAT_S24_LE,
                sys::SPA_AUDIO_FORMAT_S24_32_LE,
                sys::SPA_AUDIO_FORMAT_S16_LE,
                sys::SPA_AUDIO_FORMAT_UNKNOWN,
            ]
            .into_iter(),
        );

        assert_eq!(
            advertised,
            vec![
                (SampleFormat::S24, Words::PackedAndPadded),
                (SampleFormat::S16, Words::Whole)
            ]
        );
    }

    #[test]
    fn a_device_naming_one_twenty_four_bit_word_is_read_as_naming_that_one() {
        for (raw, words, spelled) in [
            (sys::SPA_AUDIO_FORMAT_S24_LE, Words::Packed, "S24LE"),
            (sys::SPA_AUDIO_FORMAT_S24_32_LE, Words::Padded, "S24_32LE"),
        ] {
            assert_eq!(
                one_of_each([raw, sys::SPA_AUDIO_FORMAT_F32_LE].into_iter()),
                vec![
                    (SampleFormat::S24, words),
                    (SampleFormat::F32, Words::Whole)
                ]
            );
            assert_eq!(words.spelled(SampleFormat::S24), spelled);
        }

        assert_eq!(
            Words::PackedAndPadded.spelled(SampleFormat::S24),
            "S24LE, S24_32LE"
        );
        assert_eq!(Words::Whole.spelled(SampleFormat::S32), "S32LE");
    }

    #[test]
    fn named_layouts_declare_a_channel_position_each() {
        for layout in [
            ChannelLayout::Mono,
            ChannelLayout::Stereo,
            ChannelLayout::Quad,
            ChannelLayout::Surround51,
            ChannelLayout::Surround71,
        ] {
            let positions = spa_position(layout);
            let named = positions
                .iter()
                .take(layout.count().get() as usize)
                .filter(|channel| **channel != 0)
                .count();

            assert_eq!(
                named,
                layout.count().get() as usize,
                "{layout} is incomplete"
            );
        }
    }
}
