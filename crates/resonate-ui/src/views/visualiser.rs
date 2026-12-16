use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Canvas, Context, Corners, Div, Entity, Pixels, Point, Render,
    SharedString, Subscription, Task, Window, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, rems, rgb,
};
use resonate_core::{Frames, SampleRate, Spectral, SpectrumBands, SpectrumTilt};
use resonate_engine::{Caught, PlaybackState, Tap, Tapped};
use smallvec::SmallVec;

use crate::{
    PlayerModel, ResonateApp,
    icons::Icon,
    keys,
    spectrum::{self, CEILING_DB, Column, MARKED_EVERY_DB, Spectrum, height_within, rising_edge},
    stereo::{self, Heard, Meter, Metered, Stereo},
    theme,
    views::{
        hint::{self, Names},
        kit::{self, Reading as _, Tone},
        plot,
        root::RootView,
        settings::marked_at,
        spoken::Spoken as _,
        transport::Playing,
    },
    words,
};

fn hold_hint() -> String {
    keys::keyed(words::visualiser::hold(), &[key!(hold_the_picture)])
}

fn resume_hint() -> String {
    keys::keyed(
        words::visualiser::resume_moving(),
        &[key!(hold_the_picture)],
    )
}

fn band_width(bands: SpectrumBands) -> &'static str {
    match bands {
        SpectrumBands::Thirds => words::visualiser::third_octave(),
        SpectrumBands::Sixths => words::visualiser::sixth_octave(),
        SpectrumBands::Twelfths => words::visualiser::twelfth_octave(),
    }
}

fn band_width_opening(bands: SpectrumBands) -> &'static str {
    match bands {
        SpectrumBands::Thirds => words::visualiser::third_octave_opening(),
        SpectrumBands::Sixths => words::visualiser::sixth_octave_opening(),
        SpectrumBands::Twelfths => words::visualiser::twelfth_octave_opening(),
    }
}

fn tilt_clause(tilt: SpectrumTilt) -> String {
    let tilted_by = format!("{}", tilt.db_per_octave());

    match tilt {
        SpectrumTilt::Flat => words::visualiser::untilted().to_owned(),
        SpectrumTilt::Pink => words::visualiser::tilted_pink(tilted_by),
        SpectrumTilt::Steep => words::visualiser::tilted(tilted_by),
    }
}

fn reads_hint(spectral: Spectral) -> String {
    words::visualiser::ReadsHint {
        tilt: tilt_clause(spectral.tilt),
        width: band_width(spectral.bands),
    }
    .said()
}

fn spectrum_hint(spectral: Spectral) -> String {
    words::visualiser::spectrum_hint(band_width_opening(spectral.bands))
}

const DRAWN_BEFORE_ANYTHING_IS_HEARD: SampleRate = SampleRate::HZ_48000;
const SCOPE_SPAN: Duration = Duration::from_millis(20);
const LABEL_ROOM: f32 = 22.0;
const HEAD_ROOM: f32 = 12.0;
const BAR_GAP: f32 = 3.0;
const BAR_ROUNDING: f32 = 2.0;
const PEAK_THICKNESS: f32 = 2.0;
const BAR_FOOT_ALPHA: u8 = 0x30;
const TRACE_LINE: f32 = 1.5;
const TRACE_POINTS_AT_MOST: usize = 960;
const BARS_HELD_INLINE: usize = 80;

type Levels = SmallVec<[f32; TRACE_POINTS_AT_MOST]>;
type Traced = SmallVec<[Point<Pixels>; TRACE_POINTS_AT_MOST]>;
type Columns = SmallVec<[Column; BARS_HELD_INLINE]>;
const RIGHT_TRACE_ALPHA: u8 = 0x80;
const DOTS_AT_MOST: usize = 2_048;
const DOT: f32 = 1.5;
const DOT_ALPHA: u8 = 0x90;
const METER_WIDTH: f32 = 10.0;
const METER_GAP: f32 = 6.0;
const METERS_ROOM: f32 = 2.0 * METER_WIDTH + METER_GAP + 2.0 * PLOT_INSET;
const CORRELATION_ROOM: f32 = 28.0;
const CORRELATION_TRACK: f32 = 6.0;
const CORRELATION_MARK: f32 = 3.0;
const PLOT_INSET: f32 = 16.0;

type Dots = SmallVec<[(f32, f32); DOTS_AT_MOST]>;
const SCOPE_FILLS: f32 = 0.9;
const HALF: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Showing {
    #[default]
    Spectrum,
    Scope,
    Stereo,
}

impl Showing {
    const ALL: [Self; 3] = [Self::Spectrum, Self::Scope, Self::Stereo];

    fn label(self) -> &'static str {
        match self {
            Self::Spectrum => words::visualiser::spectrum(),
            Self::Scope => words::visualiser::scope(),
            Self::Stereo => words::visualiser::stereo(),
        }
    }

    fn about(self, spectral: Spectral) -> String {
        match self {
            Self::Spectrum => spectrum_hint(spectral),
            Self::Scope => words::visualiser::scope_hint().to_owned(),
            Self::Stereo => words::visualiser::stereo_hint().to_owned(),
        }
    }
}

pub(crate) struct Visualiser {
    player: Entity<PlayerModel>,
    _watched: Subscription,
    showing: Showing,
    spectrum: Spectrum,
    stereo: Stereo,
    left: Vec<f32>,
    right: Vec<f32>,
    mid: Vec<f32>,
    side: Vec<f32>,
    traced: Option<usize>,
    drawn_at: Option<Instant>,
    settling: Task<()>,
    held: bool,
    still_of: Option<Showing>,
}

impl Visualiser {
    pub(crate) fn new(player: Entity<PlayerModel>, cx: &mut Context<Self>) -> Self {
        let watched = cx.observe(&player, |_, _, cx| cx.notify());

        Self {
            player,
            _watched: watched,
            showing: Showing::default(),
            spectrum: Spectrum::new(DRAWN_BEFORE_ANYTHING_IS_HEARD, Spectral::default()),
            stereo: Stereo::default(),
            left: Vec::new(),
            right: Vec::new(),
            mid: Vec::new(),
            side: Vec::new(),
            traced: None,
            drawn_at: None,
            settling: Task::ready(()),
            held: false,
            still_of: None,
        }
    }

    pub(crate) fn follow(&mut self, player: Entity<PlayerModel>, cx: &mut Context<Self>) {
        self._watched = cx.observe(&player, |_, _, cx| cx.notify());
        self.player = player;
        self.traced = None;
        cx.notify();
    }

    pub(crate) const fn showing(&self) -> Showing {
        self.showing
    }

    pub(crate) fn show(&mut self, showing: Showing) {
        self.showing = showing;
    }

    pub(crate) const fn is_held(&self) -> bool {
        self.held
    }

    pub(crate) fn hold_the_picture(&mut self, held: bool) {
        self.held = held;
        self.still_of = None;
    }

    fn stands_still(&self, cx: &App) -> bool {
        self.held || cx.reduce_motion()
    }

    fn needs_its_still_frame(&self) -> bool {
        self.still_of != Some(self.showing)
    }

    fn readback(&self) -> SharedString {
        let rate = self.spectrum.rate().kilohertz();
        match self.showing {
            Showing::Spectrum => words::visualiser::PointsRead {
                points: self.spectrum.points(),
                rate,
            }
            .said(),
            Showing::Scope => words::visualiser::SpanRead {
                millis: SCOPE_SPAN.as_millis() as u64,
                rate,
            }
            .said(),
            Showing::Stereo => words::visualiser::SpanRead {
                millis: Frames(self.spectrum.points() as u64)
                    .to_duration(self.spectrum.rate())
                    .as_millis() as u64,
                rate,
            }
            .said(),
        }
        .into()
    }

    fn catch(&mut self, tap: Option<&Tap>, now: Instant, frames: usize) -> Caught {
        self.left.resize(frames, 0.0);
        self.right.resize(frames, 0.0);

        let caught = match tap {
            Some(tap) => tap.around(now, &mut self.left, &mut self.right),

            None => {
                self.left.fill(0.0);
                self.right.fill(0.0);
                Caught {
                    tapped: 0,
                    heard: 0,
                }
            }
        };

        self.mid.clear();
        self.mid.extend(
            self.left
                .iter()
                .zip(self.right.iter())
                .map(|(left, right)| (left + right) * HALF),
        );
        caught
    }

    fn read_the_spectrum(&mut self, tap: Option<&Tap>, now: Instant, step: Duration) -> bool {
        let points = self.spectrum.points();
        let caught = self.catch(tap, now, points);

        self.spectrum.take(&self.mid, step);

        caught.tapped == 0 && !self.spectrum.is_at_rest()
    }

    fn read_the_stereo(&mut self, tap: Option<&Tap>, now: Instant, step: Duration) -> bool {
        let points = self.spectrum.points();
        let caught = self.catch(tap, now, points);

        self.stereo.take(
            Heard {
                left: &self.left,
                right: &self.right,
                heard: caught.heard,
            },
            step,
        );

        caught.tapped == 0 && !self.stereo.is_at_rest()
    }

    fn dots(&self) -> Dots {
        let step = self.left.len().div_ceil(DOTS_AT_MOST).max(1);
        stereo::sides_and_mids(&self.left, &self.right)
            .step_by(step)
            .collect()
    }

    fn read_the_scope(&mut self, tap: Option<&Tap>, now: Instant) {
        let span = spanned(self.spectrum.rate());
        let caught = self.catch(tap, now, span * 2);

        self.side.clear();
        self.side
            .extend(stereo::sides_and_mids(&self.left, &self.right).map(|(side, _)| side));
        self.traced = (caught.tapped > 0)
            .then(|| rising_edge(spectrum::louder_of(&self.mid, &self.side), span));
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        self.settling = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(PlayerModel::poll_interval())
                .await;

            let settled = this.update(cx, |_, cx| cx.notify());
            let _ = settled;
        });
    }

    fn trace(&self) -> Option<(Levels, Levels)> {
        let from = self.traced?;
        let span = spanned(self.spectrum.rate());
        let step = span.div_ceil(TRACE_POINTS_AT_MOST).max(1);

        let thinned = |levels: &[f32]| -> Levels {
            levels
                .iter()
                .skip(from)
                .take(span)
                .step_by(step)
                .copied()
                .collect()
        };

        Some((thinned(&self.left), thinned(&self.right)))
    }
}

fn spanned(rate: SampleRate) -> usize {
    usize::try_from(Frames::from_duration(SCOPE_SPAN, rate).get()).unwrap_or(0)
}

impl Render for Visualiser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = self.player.read(cx).state().playback == PlaybackState::Playing;
        let tapped = self.player.read(cx).tap();
        let tap = match &tapped {
            Tapped::Samples(tap) => Some(tap.as_ref()),
            Tapped::Nothing | Tapped::Markers => None,
        };
        let rate = tap.map_or(self.spectrum.rate(), Tap::rate);
        let spectral = cx.global::<ResonateApp>().spectral;

        if rate != self.spectrum.rate() || spectral != self.spectrum.spectral() {
            self.spectrum = Spectrum::new(rate, spectral);
        }

        let now = Instant::now();
        let step = self
            .drawn_at
            .map_or(Duration::ZERO, |then| now.saturating_duration_since(then));

        self.drawn_at = Some(now);

        let still = self.stands_still(cx);
        let reads = !still || self.needs_its_still_frame();
        let settling = reads
            && match self.showing {
                Showing::Spectrum => self.read_the_spectrum(tap, now, step),

                Showing::Scope => {
                    self.read_the_scope(tap, now);
                    false
                }

                Showing::Stereo => self.read_the_stereo(tap, now, step),
            };

        if still && reads {
            self.still_of = Some(self.showing);
        }

        if !still {
            self.still_of = None;
        }

        if settling && !still {
            self.settle(cx);
        }

        let plot = div()
            .id("visualiser-plot")
            .pictured_as(self.showing.label(), || self.showing.about(spectral))
            .relative()
            .size_full()
            .child(follows_the_display(playing && tap.is_some() && !still));
        match self.showing {
            Showing::Spectrum => {
                let top = self.spectrum.top();
                plot.child(bars(
                    self.spectrum.columns().collect(),
                    top,
                    self.spectrum.floor(),
                ))
                .children(marked_at(spectrum::marked(top), |hertz| {
                    spectrum::across(hertz, top)
                }))
            }

            Showing::Scope => plot.child(traced(self.trace())),

            Showing::Stereo => {
                let metered = self.stereo.metered();
                plot.child(stereo_plot(self.dots(), metered))
                    .child(stereo_readings(metered))
            }
        }
    }
}

fn follows_the_display(moving: bool) -> Canvas<()> {
    canvas(
        move |_, window, _| {
            if moving {
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0()
}

fn bars(columns: Columns, heard_to: f64, floor: f32) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let left = f32::from(bounds.origin.x);
            let wide = f32::from(bounds.size.width);
            let top = f32::from(bounds.top()) + HEAD_ROOM;
            let bottom = f32::from(bounds.bottom()) - LABEL_ROOM;

            let tall = (bottom - top).max(0.0);
            let across = |hertz: f64| left + spectrum::across(hertz, heard_to) * wide;
            let down = |height: f32| bottom - height * tall;

            let mut level = CEILING_DB;

            while level >= floor {
                let y = down(height_within(level, floor));

                window.paint_quad(fill(
                    Bounds::from_corners(
                        point(px(left), px(y)),
                        point(px(left + wide), px(y + 1.0)),
                    ),
                    rgb(theme::border()),
                ));
                level -= MARKED_EVERY_DB;
            }

            let accent = theme::accent();

            for column in columns {
                let from = across(column.low_hz) + BAR_GAP * HALF;
                let to = across(column.high_hz) - BAR_GAP * HALF;

                if to <= from {
                    continue;
                }

                if column.level > 0.0 {
                    window.paint_quad(
                        fill(
                            Bounds::from_corners(
                                point(px(from), px(down(column.level))),
                                point(px(to), px(bottom)),
                            ),
                            linear_gradient(
                                180.0,
                                linear_color_stop(rgb(accent), 0.0),
                                linear_color_stop(theme::tinted(accent, BAR_FOOT_ALPHA), 1.0),
                            ),
                        )
                        .corner_radii(Corners {
                            top_left: px(BAR_ROUNDING),
                            top_right: px(BAR_ROUNDING),
                            bottom_right: px(0.0),
                            bottom_left: px(0.0),
                        }),
                    );
                }

                if column.peak > 0.0 {
                    let y = down(column.peak);

                    window.paint_quad(fill(
                        Bounds::from_corners(
                            point(px(from), px(y - PEAK_THICKNESS)),
                            point(px(to), px(y)),
                        ),
                        rgb(accent),
                    ));
                }
            }
        },
    )
    .absolute()
    .size_full()
}

fn traced(trace: Option<(Levels, Levels)>) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let left = f32::from(bounds.origin.x);
            let wide = f32::from(bounds.size.width);
            let middle = f32::from(bounds.center().y);
            let reach = f32::from(bounds.size.height) * HALF * SCOPE_FILLS;

            window.paint_quad(fill(
                Bounds::from_corners(
                    point(px(left), px(middle)),
                    point(px(left + wide), px(middle + 1.0)),
                ),
                rgb(theme::soft_edge()),
            ));

            let Some((on_the_left, on_the_right)) = trace else {
                return;
            };
            let accent = theme::accent();
            let drawn = |levels: &[f32]| -> Traced {
                let steps = levels.len().saturating_sub(1).max(1) as f32;
                levels
                    .iter()
                    .enumerate()
                    .map(|(at, level)| {
                        point(
                            px(left + at as f32 / steps * wide),
                            px(middle - level.clamp(-1.0, 1.0) * reach),
                        )
                    })
                    .collect()
            };

            stroke(
                window,
                &drawn(&on_the_right),
                theme::tinted(accent, RIGHT_TRACE_ALPHA),
            );
            stroke(window, &drawn(&on_the_left), rgb(accent));
        },
    )
    .absolute()
    .size_full()
}

fn stereo_readings(metered: Metered) -> Div {
    let level = |channel: &str, meter: Meter| {
        words::visualiser::TruePeak {
            channel,
            peak: format!("{:.1}", meter.peak_db),
        }
        .said()
    };
    let correlation = metered.correlation.map_or_else(
        || words::visualiser::correlation_unknown().to_owned(),
        |held| words::visualiser::correlation(format!("{held:+.2}")),
    );

    div()
        .absolute()
        .top_2()
        .inset_at_the_start(rems(0.75))
        .flex_in_reading_order()
        .gap_3()
        .child(
            div()
                .id("stereo-levels")
                .names(words::visualiser::level_hint())
                .child(kit::figure(format!(
                    "{} · {}",
                    level(words::visualiser::left_channel(), metered.left),
                    level(words::visualiser::right_channel(), metered.right)
                ))),
        )
        .child(
            div()
                .id("stereo-correlation")
                .names(words::visualiser::correlation_hint())
                .child(kit::figure(correlation)),
        )
}

fn stereo_plot(dots: Dots, metered: Metered) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let left = f32::from(bounds.origin.x) + PLOT_INSET;
            let top = f32::from(bounds.origin.y) + HEAD_ROOM + LABEL_ROOM;
            let wide = (f32::from(bounds.size.width) - METERS_ROOM - 2.0 * PLOT_INSET).max(0.0);
            let tall = (f32::from(bounds.size.height)
                - HEAD_ROOM
                - LABEL_ROOM
                - CORRELATION_ROOM
                - PLOT_INSET)
                .max(0.0);

            let side = wide.min(tall);
            let centre = point(left + wide * HALF, top + tall * HALF);
            let reach = side * HALF * SCOPE_FILLS;

            goniometer(window, centre, reach, &dots);

            let meters_left = left + wide + PLOT_INSET;

            meter(window, meters_left, top, tall, metered.left);
            meter(
                window,
                meters_left + METER_WIDTH + METER_GAP,
                top,
                tall,
                metered.right,
            );
            correlation_meter(
                window,
                left,
                top + tall + CORRELATION_ROOM * HALF,
                wide,
                metered.correlation,
            );
        },
    )
    .absolute()
    .size_full()
}

fn goniometer(window: &mut Window, centre: Point<f32>, reach: f32, dots: &[(f32, f32)]) {
    let guide = rgb(theme::border());

    window.paint_quad(fill(
        Bounds::from_corners(
            point(px(centre.x), px(centre.y - reach)),
            point(px(centre.x + 1.0), px(centre.y + reach)),
        ),
        guide,
    ));
    window.paint_quad(fill(
        Bounds::from_corners(
            point(px(centre.x - reach), px(centre.y)),
            point(px(centre.x + reach), px(centre.y + 1.0)),
        ),
        guide,
    ));

    let steps = (reach as usize).max(1);

    for at in 0..=steps {
        let along = (at as f32 / steps as f32).mul_add(2.0, -1.0) * reach * HALF;

        for (x, y) in [
            (centre.x + along, centre.y - along),
            (centre.x + along, centre.y + along),
        ] {
            window.paint_quad(fill(
                Bounds::from_corners(point(px(x), px(y)), point(px(x + 1.0), px(y + 1.0))),
                guide,
            ));
        }
    }

    let colour = theme::tinted(theme::accent(), DOT_ALPHA);

    for (side, mid) in dots {
        let x = centre.x + side.clamp(-1.0, 1.0) * reach;
        let y = centre.y - mid.clamp(-1.0, 1.0) * reach;

        window.paint_quad(fill(
            Bounds::from_corners(
                point(px(x - DOT * HALF), px(y - DOT * HALF)),
                point(px(x + DOT * HALF), px(y + DOT * HALF)),
            ),
            colour,
        ));
    }
}

fn meter(window: &mut Window, left: f32, top: f32, tall: f32, meter: Meter) {
    let bottom = top + tall;
    let right = left + METER_WIDTH;

    window.paint_quad(
        fill(
            Bounds::from_corners(point(px(left), px(top)), point(px(right), px(bottom))),
            rgb(theme::soft_edge()),
        )
        .corner_radii(Corners::all(px(BAR_ROUNDING))),
    );

    let accent = theme::accent();

    if meter.level > 0.0 {
        window.paint_quad(
            fill(
                Bounds::from_corners(
                    point(px(left), px(bottom - meter.level * tall)),
                    point(px(right), px(bottom)),
                ),
                linear_gradient(
                    180.0,
                    linear_color_stop(rgb(accent), 0.0),
                    linear_color_stop(theme::tinted(accent, BAR_FOOT_ALPHA), 1.0),
                ),
            )
            .corner_radii(Corners::all(px(BAR_ROUNDING))),
        );
    }

    if meter.peak > 0.0 {
        let y = bottom - meter.peak * tall;

        window.paint_quad(fill(
            Bounds::from_corners(
                point(px(left), px(y - PEAK_THICKNESS)),
                point(px(right), px(y)),
            ),
            rgb(accent),
        ));
    }
}

fn correlation_meter(window: &mut Window, left: f32, middle: f32, wide: f32, held: Option<f32>) {
    let half_track = CORRELATION_TRACK * HALF;

    window.paint_quad(
        fill(
            Bounds::from_corners(
                point(px(left), px(middle - half_track)),
                point(px(left + wide), px(middle + half_track)),
            ),
            rgb(theme::soft_edge()),
        )
        .corner_radii(Corners::all(px(half_track))),
    );

    let centre = left + wide * HALF;

    window.paint_quad(fill(
        Bounds::from_corners(
            point(px(centre), px(middle - CORRELATION_TRACK)),
            point(px(centre + 1.0), px(middle + CORRELATION_TRACK)),
        ),
        rgb(theme::border()),
    ));

    let Some(held) = held else {
        return;
    };
    let x = centre + held.clamp(-1.0, 1.0) * wide * HALF;
    let colour = if held < 0.0 {
        theme::failure()
    } else {
        theme::accent()
    };

    window.paint_quad(
        fill(
            Bounds::from_corners(
                point(px(x - CORRELATION_MARK), px(middle - CORRELATION_TRACK)),
                point(px(x + CORRELATION_MARK), px(middle + CORRELATION_TRACK)),
            ),
            rgb(colour),
        )
        .corner_radii(Corners::all(px(CORRELATION_MARK))),
    );
}

fn stroke(window: &mut Window, points: &[Point<Pixels>], colour: gpui::Rgba) {
    plot::stroke(window, points, TRACE_LINE, colour);
}

impl RootView {
    pub(crate) fn visualiser_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let model = self.player.read(cx);
        let state = model.state().clone();
        let digest = model.digest();
        let tapped = model.tap();

        if state.current.is_none() {
            return kit::empty(
                Icon::Visualiser,
                words::visualiser::nothing_playing(),
                Some(words::visualiser::play_to_draw()),
            );
        }

        let playing = self.playing(&state, digest.as_deref(), cx);
        let heading = self.visualiser_heading(&playing, cx);
        let body = match tapped {
            Tapped::Markers => kit::empty(
                Icon::Visualiser,
                words::visualiser::marked(),
                Some(words::visualiser::marked_more()),
            ),
            Tapped::Nothing | Tapped::Samples(_) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .p_6()
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .rounded_lg()
                        .bg(rgb(theme::surface()))
                        .border_1()
                        .border_color(rgb(theme::border()))
                        .overflow_hidden()
                        .child(self.visualiser.clone()),
                )
                .into_any_element(),
        };

        kit::pane().child(heading).child(body).into_any_element()
    }

    pub(crate) fn hold_the_picture(&mut self, cx: &mut Context<Self>) {
        self.visualiser.update(cx, |visualiser, cx| {
            let held = visualiser.is_held();

            visualiser.hold_the_picture(!held);
            cx.notify();
        });
    }

    fn visualiser_heading(&self, playing: &Playing, cx: &mut Context<Self>) -> Div {
        let spectral = cx.global::<ResonateApp>().spectral;
        let (chosen, readback, held) = {
            let visualiser = self.visualiser.read(cx);
            (
                visualiser.showing(),
                visualiser.readback(),
                visualiser.is_held(),
            )
        };

        kit::heading().child(
            kit::heading_row()
                .child(self.playing_heading("visualiser-title", "visualiser-artist", playing, cx))
                .child(
                    kit::actions()
                        .child(kit::figure(readback))
                        .child(hint::explains("visualiser-reads", reads_hint(spectral)))
                        .child(
                            self.in_the_pane_ring(
                                kit::button(
                                    "visualiser-hold",
                                    Some(if held { Icon::Play } else { Icon::Pause }),
                                    if held {
                                        words::visualiser::resume()
                                    } else {
                                        words::visualiser::pause()
                                    },
                                    if held { resume_hint() } else { hold_hint() },
                                    Tone::Ghost,
                                )
                                .thrown(held),
                                |this, _, cx| this.hold_the_picture(cx),
                                cx,
                            ),
                        )
                        .child(
                            kit::segmented().children(Showing::ALL.into_iter().enumerate().map(
                                |(index, showing)| {
                                    self.in_the_pane_ring(
                                        kit::segment(
                                            ("visualiser-showing", index),
                                            showing.label(),
                                            showing == chosen,
                                        )
                                        .names(showing.about(spectral)),
                                        move |this, _, cx| {
                                            this.visualiser.update(cx, |visualiser, cx| {
                                                visualiser.show(showing);
                                                cx.notify();
                                            });
                                        },
                                        cx,
                                    )
                                },
                            )),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hints_describe_the_bands_and_tilt_that_are_set() {
        let steep_twelfths = Spectral {
            bands: SpectrumBands::Twelfths,
            tilt: SpectrumTilt::Steep,
            ..Spectral::default()
        };
        let flat_thirds = Spectral {
            bands: SpectrumBands::Thirds,
            tilt: SpectrumTilt::Flat,
            ..Spectral::default()
        };

        let reads = reads_hint(steep_twelfths);

        assert!(reads.contains("twelfth-octave bands"), "{reads}");
        assert!(reads.contains("tilted up 4.5 dB an octave"), "{reads}");
        assert!(spectrum_hint(steep_twelfths).starts_with("Twelfth-octave bands"));

        let reads = reads_hint(flat_thirds);

        assert!(reads.contains("third-octave bands"), "{reads}");
        assert!(!reads.contains("tilted"), "{reads}");
        assert!(spectrum_hint(flat_thirds).starts_with("Third-octave bands"));
    }
}
