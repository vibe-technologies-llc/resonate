use resonate_core::{Balance, ChannelLayout, ChannelPosition, ChannelSwap, Polarity, StreamSpec};

use crate::{ProcessCount, Processor, Result};

const RAMP_SECONDS: f64 = 0.020;
const STEREO_CHANNELS: usize = 2;

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct BalanceConfig {
    pub balance: Balance,
    pub swap: ChannelSwap,
    pub polarity: Polarity,
}

impl BalanceConfig {
    pub const NEUTRAL: Self = Self {
        balance: Balance::CENTER,
        swap: ChannelSwap::Normal,
        polarity: Polarity::Normal,
    };

    pub const fn is_neutral(self) -> bool {
        self.balance.is_center() && !self.swap.is_swapped() && self.polarity.is_normal()
    }

    pub fn resolved_for(self, layout: ChannelLayout) -> Option<Self> {
        let positions = layout.positions();

        if positions.len() != usize::from(layout.count().get()) {
            return None;
        }

        let has_left = positions.iter().any(|position| position.is_left());
        let has_right = positions.iter().any(|position| position.is_right());
        let has_pair = positions.iter().any(|position| {
            position
                .opposite()
                .is_some_and(|opposite| positions.contains(&opposite))
        });

        let balance = if (self.balance.hundredths() < 0 && has_right)
            || (self.balance.hundredths() > 0 && has_left)
        {
            self.balance
        } else {
            Balance::CENTER
        };
        let swap = if self.swap.is_swapped() && has_pair {
            ChannelSwap::Swapped
        } else {
            ChannelSwap::Normal
        };
        let polarity = match (
            self.polarity.inverts_left() && has_left,
            self.polarity.inverts_right() && has_right,
        ) {
            (false, false) => Polarity::Normal,
            (true, false) => Polarity::InvertLeft,
            (false, true) => Polarity::InvertRight,
            (true, true) => Polarity::InvertBoth,
        };

        let resolved = Self {
            balance,
            swap,
            polarity,
        };
        (!resolved.is_neutral()).then_some(resolved)
    }

    pub fn affects(self, layout: ChannelLayout) -> bool {
        self.resolved_for(layout).is_some()
    }
}

#[derive(Clone, Copy, Debug)]
struct Route {
    source: usize,
    from: f64,
    target: f64,
    current: f64,
}

impl Route {
    const fn steady(source: usize, gain: f64) -> Self {
        Self {
            source,
            from: gain,
            target: gain,
            current: gain,
        }
    }
}

pub struct Balancer {
    config: BalanceConfig,
    layout: ChannelLayout,
    channels: usize,
    routes: Vec<Route>,
    ramp_frames: usize,
    ramp_done: usize,
}

impl Balancer {
    pub fn new(config: BalanceConfig) -> Self {
        Self {
            config,
            layout: ChannelLayout::Stereo,
            channels: STEREO_CHANNELS,
            routes: Vec::new(),
            ramp_frames: 1,
            ramp_done: 1,
        }
    }

    pub const fn config(&self) -> BalanceConfig {
        self.config
    }

    fn channel_route(
        config: BalanceConfig,
        positions: &[ChannelPosition],
        index: usize,
    ) -> (usize, f64) {
        let Some(&position) = positions.get(index) else {
            return (index, 1.0);
        };

        let source = if config.swap.is_swapped() {
            position
                .opposite()
                .and_then(|opposite| {
                    positions
                        .iter()
                        .position(|candidate| *candidate == opposite)
                })
                .unwrap_or(index)
        } else {
            index
        };

        let (left_gain, right_gain) = config.balance.gains();

        let gain = if position.is_left() {
            left_gain * config.polarity.left_sign()
        } else if position.is_right() {
            right_gain * config.polarity.right_sign()
        } else {
            1.0
        };
        (source, gain)
    }

    fn process_steady(&self, input: &[f64], output: &mut [f64]) -> usize {
        if self.channels == STEREO_CHANNELS
            && let [left_route, right_route] = self.routes.as_slice()
        {
            let (heard, _) = input.as_chunks::<STEREO_CHANNELS>();
            let (written, _) = output.as_chunks_mut::<STEREO_CHANNELS>();

            let frames = heard.len().min(written.len());
            let (left_src, left_gain) = (left_route.source, left_route.target);
            let (right_src, right_gain) = (right_route.source, right_route.target);

            for (frame, out) in heard.iter().zip(written.iter_mut()) {
                let left = frame.get(left_src).copied().unwrap_or_default() * left_gain;
                let right = frame.get(right_src).copied().unwrap_or_default() * right_gain;

                *out = [left, right];
            }

            return frames;
        }

        let channels = self.channels;
        let frames = (input.len() / channels).min(output.len() / channels);

        for (frame, out) in input
            .chunks_exact(channels)
            .zip(output.chunks_exact_mut(channels))
            .take(frames)
        {
            for (slot, route) in out.iter_mut().zip(&self.routes) {
                *slot = frame.get(route.source).copied().unwrap_or_default() * route.target;
            }
        }
        frames
    }
}

impl Processor for Balancer {
    fn prepare(&mut self, spec: StreamSpec, max_frames_in: usize) -> Result<usize> {
        let channels = usize::from(spec.channel_count().get());
        let positions = spec.channels.positions();

        let known = positions.len() == channels;

        self.layout = spec.channels;
        self.channels = channels;
        self.ramp_frames = ((RAMP_SECONDS * f64::from(spec.rate.hz())).round() as usize).max(1);
        self.ramp_done = self.ramp_frames;
        self.routes.clear();
        self.routes.reserve(channels);

        for index in 0..channels {
            let (source, gain) = if known {
                Self::channel_route(self.config, positions, index)
            } else {
                (index, 1.0)
            };

            self.routes.push(Route::steady(source, gain));
        }
        Ok(max_frames_in)
    }

    fn reset(&mut self) {
        for route in &mut self.routes {
            route.from = route.target;
            route.current = route.target;
        }

        self.ramp_done = self.ramp_frames;
    }

    fn latency_frames(&self) -> f64 {
        0.0
    }

    fn is_transparent(&self) -> bool {
        self.config.is_neutral()
    }

    fn set_balance(&mut self, config: BalanceConfig) {
        self.config = config;

        let positions = self.layout.positions();
        let known = positions.len() == self.channels;
        let mut moves = false;

        for (index, route) in self.routes.iter_mut().enumerate() {
            let (source, target) = if known {
                Self::channel_route(config, positions, index)
            } else {
                (index, 1.0)
            };

            route.source = source;
            route.from = route.current;
            route.target = target;

            if route.from.to_bits() != route.target.to_bits() {
                moves = true;
            }
        }

        self.ramp_done = if moves { 0 } else { self.ramp_frames };
    }

    fn is_ramping(&self) -> bool {
        self.ramp_done < self.ramp_frames
    }

    fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount {
        let channels = self.channels;

        if channels == 0 {
            return ProcessCount::default();
        }

        if self.ramp_done >= self.ramp_frames {
            let frames = self.process_steady(input, output);

            return ProcessCount {
                frames_in: frames,
                frames_out: frames,
            };
        }

        let frames = (input.len() / channels).min(output.len() / channels);
        let ramping = (self.ramp_frames - self.ramp_done).min(frames);
        let ramp_len = self.ramp_frames as f64;

        for (frame, out) in input
            .chunks_exact(channels)
            .zip(output.chunks_exact_mut(channels))
            .take(ramping)
        {
            self.ramp_done += 1;

            let weight = self.ramp_done as f64 / ramp_len;

            for (slot, route) in out.iter_mut().zip(&mut self.routes) {
                let gain = if self.ramp_done >= self.ramp_frames {
                    route.target
                } else {
                    route.from + (route.target - route.from) * weight
                };

                route.current = gain;
                *slot = frame.get(route.source).copied().unwrap_or_default() * gain;
            }
        }

        if frames > ramping {
            let offset = ramping * channels;

            if let (Some(rest_in), Some(rest_out)) = (input.get(offset..), output.get_mut(offset..))
            {
                self.process_steady(rest_in, rest_out);
            }
        }

        ProcessCount {
            frames_in: frames,
            frames_out: frames,
        }
    }

    fn flush(&mut self, _output: &mut [f64]) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::{ChannelCount, Places, SampleFormat, SampleRate};

    use super::*;

    const RATE: SampleRate = SampleRate::HZ_48000;

    fn spec(layout: ChannelLayout) -> StreamSpec {
        StreamSpec::new(RATE, layout, SampleFormat::F32)
    }

    fn run(layout: ChannelLayout, config: BalanceConfig, input: &[f64]) -> Vec<f64> {
        let mut stage = Balancer::new(config);
        let channels = usize::from(layout.count().get());
        let frames = input.len() / channels;

        stage
            .prepare(spec(layout), frames.max(1))
            .expect("prepared");

        let mut output = vec![0.0; input.len()];

        let counted = stage.process(input, &mut output);

        assert_eq!(counted.frames_in, frames);
        assert_eq!(counted.frames_out, frames);
        output
    }

    #[test]
    fn stereo_balance_attenuates_only_the_opposite_side_and_never_boosts() {
        let input = [0.8, -0.4, 1.0, 1.0];

        let centred = run(ChannelLayout::Stereo, BalanceConfig::NEUTRAL, &input);
        let half_left = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                balance: Balance::from_hundredths(-50).expect("in range"),
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );
        let full_left = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                balance: Balance::LEFT,
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );
        let quarter_right = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                balance: Balance::from_hundredths(25).expect("in range"),
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );
        let full_right = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                balance: Balance::RIGHT,
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );

        assert_eq!(centred, input);
        assert_eq!(half_left, [0.8, -0.2, 1.0, 0.5]);
        assert_eq!(full_left, [0.8, 0.0, 1.0, 0.0]);
        assert!((quarter_right[0] - 0.6).abs() < 1e-12);
        assert_eq!(&quarter_right[1..], &[-0.4, 0.75, 1.0]);
        assert_eq!(full_right, [0.0, -0.4, 0.0, 1.0]);
    }

    #[test]
    fn stereo_swap_and_polarity_act_sample_for_sample_on_the_output_sides() {
        let input = [0.8, -0.4, 0.25, 0.5];

        let swapped = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                swap: ChannelSwap::Swapped,
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );
        let invert_left = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                polarity: Polarity::InvertLeft,
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );
        let invert_right = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                polarity: Polarity::InvertRight,
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );
        let invert_both = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                polarity: Polarity::InvertBoth,
                ..BalanceConfig::NEUTRAL
            },
            &input,
        );
        let combined = run(
            ChannelLayout::Stereo,
            BalanceConfig {
                balance: Balance::from_hundredths(-50).expect("in range"),
                swap: ChannelSwap::Swapped,
                polarity: Polarity::InvertLeft,
            },
            &input,
        );

        assert_eq!(swapped, [-0.4, 0.8, 0.5, 0.25]);
        assert_eq!(invert_left, [-0.8, -0.4, -0.25, 0.5]);
        assert_eq!(invert_right, [0.8, 0.4, 0.25, -0.5]);
        assert_eq!(invert_both, [-0.8, 0.4, -0.25, -0.5]);
        assert_eq!(combined, [0.4, 0.4, -0.5, 0.125]);
    }

    #[test]
    fn surround_treats_front_side_and_rear_pairs_alike_and_leaves_centre_and_lfe_alone() {
        let frame_51 = [0.2, 0.4, 0.6, 0.8, 0.5, 0.7];
        let config = BalanceConfig {
            balance: Balance::from_hundredths(-50).expect("in range"),
            swap: ChannelSwap::Swapped,
            polarity: Polarity::InvertLeft,
        };

        let out_51 = run(ChannelLayout::Surround51, config, &frame_51);

        assert_eq!(out_51, [-0.4, 0.1, 0.6, 0.8, -0.7, 0.25]);

        let frame_71 = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        let out_71 = run(
            ChannelLayout::Surround71,
            BalanceConfig {
                balance: Balance::from_hundredths(50).expect("in range"),
                swap: ChannelSwap::Swapped,
                polarity: Polarity::InvertRight,
            },
            &frame_71,
        );

        assert_eq!(out_71, [0.1, -0.1, 0.3, 0.4, 0.3, -0.5, 0.4, -0.7]);
    }

    #[test]
    fn mono_and_discrete_layouts_do_nothing_and_resolve_to_none() {
        let active = BalanceConfig {
            balance: Balance::LEFT,
            swap: ChannelSwap::Swapped,
            polarity: Polarity::InvertBoth,
        };
        let discrete = ChannelLayout::Discrete(ChannelCount::new(4).expect("4 is in range"));

        assert_eq!(active.resolved_for(ChannelLayout::Mono), None);
        assert_eq!(active.resolved_for(discrete), None);
        assert!(!active.affects(ChannelLayout::Mono));
        assert!(!active.affects(discrete));
        assert_eq!(
            run(ChannelLayout::Mono, active, &[0.5, -0.25]),
            [0.5, -0.25]
        );
        assert_eq!(
            run(discrete, active, &[0.1, 0.2, 0.3, 0.4]),
            [0.1, 0.2, 0.3, 0.4]
        );
    }

    #[test]
    fn a_placed_layout_with_only_one_side_keeps_only_the_settings_that_touch_it() {
        let left_only = ChannelLayout::placed(Places::of([
            ChannelPosition::FrontLeft,
            ChannelPosition::FrontCenter,
            ChannelPosition::Lfe,
        ]))
        .expect("three places");

        assert_eq!(
            BalanceConfig {
                balance: Balance::LEFT,
                swap: ChannelSwap::Swapped,
                polarity: Polarity::InvertRight,
            }
            .resolved_for(left_only),
            None
        );

        let right_leaning = BalanceConfig {
            balance: Balance::from_hundredths(50).expect("in range"),
            swap: ChannelSwap::Swapped,
            polarity: Polarity::InvertBoth,
        };

        assert_eq!(
            right_leaning.resolved_for(left_only),
            Some(BalanceConfig {
                balance: Balance::from_hundredths(50).expect("in range"),
                swap: ChannelSwap::Normal,
                polarity: Polarity::InvertLeft,
            })
        );
        assert_eq!(
            run(left_only, right_leaning, &[0.8, 0.5, 0.3]),
            [-0.4, 0.5, 0.3]
        );
    }

    #[test]
    fn retuning_balance_in_place_ramps_smoothly_without_stepping() {
        let mut stage = Balancer::new(BalanceConfig::NEUTRAL);

        stage
            .prepare(spec(ChannelLayout::Stereo), 2_048)
            .expect("prepared");
        stage.set_balance(BalanceConfig {
            balance: Balance::LEFT,
            ..BalanceConfig::NEUTRAL
        });

        assert!(stage.is_ramping());

        let input = vec![1.0; 2_048 * 2];
        let mut output = vec![0.0; 2_048 * 2];

        stage.process(&input, &mut output);

        assert!(!stage.is_ramping());

        let right: Vec<f64> = output
            .as_chunks::<2>()
            .0
            .iter()
            .map(|frame| frame[1])
            .collect();

        assert!(
            right[0] > 0.99 && right[0] < 1.0,
            "first right sample {}",
            right[0]
        );
        assert_eq!(*right.last().expect("a tail"), 0.0);

        for pair in right.windows(2) {
            assert!(
                pair[1] <= pair[0] + 1e-12 && (pair[0] - pair[1]) < 0.01,
                "step from {} to {}",
                pair[0],
                pair[1]
            );
        }
    }
}
