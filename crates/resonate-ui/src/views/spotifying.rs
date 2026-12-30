use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Context, Corners, Div, Entity, FontWeight, ObjectFit, Pixels, Role,
    SharedString, Stateful, Task, div, img, prelude::*, px, relative, rgb,
};
use resonate_engine::{Command, RepeatMode};

use crate::{
    ConnectKey, ConnectRepeat, ConnectShown, ConnectSong, Drawn, ResonateApp, ServedCover,
    SoloistShown,
    icons::{self, Icon},
    models::Picture,
    theme::{self, Inks},
    views::{
        hint::Names as _,
        kit::{self, EndsInAnEllipsis as _},
        root::{RootView, row},
        slider::{Handle, Marked, Pointed},
        spoken::{self, Reading, Spoken as _},
        transport::{
            Within, Worn, bar_inset, clock, repeating, shuffling, spoken_position, volume_reading,
        },
        zones::ZoneSwitcher,
    },
    words,
};

const READ_EVERY: Duration = Duration::from_secs(1);
const TICKS_A_READ: u32 = 4;
const COVER_HOST: &str = "i.scdn.co";
const COVER_DIRECTORY: &str = "image/";
const HTTPS: &str = "https://";
const VOLUME_WHOLE: f32 = 100.0;
const UPCOMING_AT_MOST: usize = 10;
const SIDE_AT_LEAST: f32 = 180.0;
const CENTRE_AT_LEAST: f32 = 260.0;
const TITLE_SEPARATOR: &str = "·";
const SEPARATOR_PADDING: f32 = 6.0;
const RAIL_ROOM_UNDER_THE_TRACK: f32 = (theme::RAIL_HEIGHT - theme::RAIL_TRACK) / 2.0;

pub(crate) const fn offers(soloist: &SoloistShown) -> bool {
    matches!(
        soloist,
        SoloistShown::Pairing { .. } | SoloistShown::Ready { .. } | SoloistShown::Expired { .. }
    )
}

pub(crate) fn cover_name(url: &str) -> Option<String> {
    let rest = url.strip_prefix(HTTPS)?;
    let (host, path) = rest.split_once('/')?;
    let name = path.strip_prefix(COVER_DIRECTORY)?;

    (host == COVER_HOST
        && !name.is_empty()
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    .then(|| name.to_owned())
}

pub(crate) struct Spotifying {
    shown: ConnectShown,
    read_at: Instant,
    pub(crate) reading: Task<()>,
}

impl Spotifying {
    pub(crate) fn resting() -> Self {
        Self {
            shown: ConnectShown::resting(SoloistShown::Unoffered),
            read_at: Instant::now(),
            reading: Task::ready(()),
        }
    }

    pub(crate) const fn shown(&self) -> &ConnectShown {
        &self.shown
    }

    pub(crate) fn read(&mut self, shown: ConnectShown, at: Instant) -> bool {
        let changed = self.shown != shown;

        self.shown = shown;
        self.read_at = at;
        changed
    }

    pub(crate) fn position_at(&self, now: Instant) -> Duration {
        if !self.shown.playing {
            return self.shown.position;
        }

        let played_on = self.shown.position + now.saturating_duration_since(self.read_at);

        match self.shown.length {
            Some(length) => played_on.min(length),
            None => played_on,
        }
    }

    pub(crate) fn advert(&self) -> bool {
        self.shown.song.as_ref().is_some_and(|song| song.advert)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Press(ConnectKey),
    Swallow,
    NotTransport,
}

fn verdict_on(command: &Command, shown: &ConnectShown) -> Verdict {
    let toggle_where = |wanted: bool| match shown.playing == wanted {
        true => Verdict::Press(ConnectKey::Toggle),
        false => Verdict::Swallow,
    };

    match command {
        Command::TogglePlayPause => Verdict::Press(ConnectKey::Toggle),
        Command::Play => toggle_where(false),
        Command::Pause | Command::Stop => toggle_where(true),
        Command::Next => Verdict::Press(ConnectKey::Next),
        Command::Previous => Verdict::Press(ConnectKey::Previous),
        Command::SetShuffle(on) => Verdict::Press(ConnectKey::Shuffle(*on)),

        Command::SetRepeat(RepeatMode::Off) => {
            Verdict::Press(ConnectKey::Repeat(ConnectRepeat::Off))
        }

        Command::SetRepeat(RepeatMode::Queue) => {
            Verdict::Press(ConnectKey::Repeat(ConnectRepeat::Context))
        }

        Command::SetRepeat(RepeatMode::Track) => {
            Verdict::Press(ConnectKey::Repeat(ConnectRepeat::Track))
        }

        Command::Seek(_)
        | Command::SeekToMoment(_)
        | Command::SeekBy(_)
        | Command::JumpTo(_)
        | Command::SetVolume(_)
        | Command::Release => Verdict::Swallow,
        _ => Verdict::NotTransport,
    }
}

fn volume_key(share: f32) -> ConnectKey {
    ConnectKey::Volume((share.clamp(0.0, 1.0) * VOLUME_WHOLE).round() as u16)
}

const fn repeat_mode_of(repeat: ConnectRepeat) -> RepeatMode {
    match repeat {
        ConnectRepeat::Off => RepeatMode::Off,
        ConnectRepeat::Context => RepeatMode::Queue,
        ConnectRepeat::Track => RepeatMode::Track,
    }
}

const fn repeat_after(repeat: ConnectRepeat) -> ConnectRepeat {
    match repeat {
        ConnectRepeat::Off => ConnectRepeat::Context,
        ConnectRepeat::Context => ConnectRepeat::Track,
        ConnectRepeat::Track => ConnectRepeat::Off,
    }
}

impl RootView {
    pub(crate) fn watch_spotify(zones: &Entity<ZoneSwitcher>, cx: &mut Context<Self>) {
        let reading = Self::reading_spotify(cx);

        zones.update(cx, |zones, _| zones.spotifying_mut().reading = reading);
    }

    pub(crate) fn spotifying<'a>(&self, cx: &'a App) -> &'a Spotifying {
        self.zones.read(cx).spotifying()
    }

    fn reading_spotify(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut tick = 0_u32;

            loop {
                if tick.is_multiple_of(TICKS_A_READ) {
                    let connecting = this
                        .update(cx, |_, cx| cx.global::<ResonateApp>().connecting.clone())
                        .ok();
                    let Some(connecting) = connecting else {
                        break;
                    };
                    let shown = match connecting {
                        Some(connecting) => {
                            cx.background_executor()
                                .spawn(async move { connecting.shown() })
                                .await
                        }

                        None => ConnectShown::resting(SoloistShown::Unoffered),
                    };

                    if this
                        .update(cx, |this, cx| this.spotify_read(shown, cx))
                        .is_err()
                    {
                        break;
                    }
                } else if this
                    .update(cx, |this, cx| {
                        if this.spotify_shown(cx) && this.spotifying(cx).shown().playing {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }

                tick = tick.wrapping_add(1);
                cx.background_executor()
                    .timer(READ_EVERY / TICKS_A_READ)
                    .await;
            }
        })
    }

    pub(crate) fn spotify_read(&mut self, shown: ConnectShown, cx: &mut Context<Self>) {
        let offered = offers(&shown.soloist);
        let changed = self.zones.update(cx, |zones, _| {
            zones.spotifying_mut().read(shown, Instant::now())
        });
        let entry = self
            .zones
            .update(cx, |zones, cx| zones.offering_spotify(offered, cx));

        if changed || entry {
            cx.notify();
        }
    }

    pub(crate) fn show_spotify(&mut self, cx: &mut Context<Self>) {
        if !self.zones.update(cx, |zones, cx| zones.choose_spotify(cx)) {
            return;
        }

        self.keep_the_volume(cx);
        self.leave_the_rails(cx);
        self.queue.update(cx, |queue, _| queue.another_zone_shown());
        cx.notify();
    }

    pub(crate) fn leave_the_rails(&mut self, cx: &mut Context<Self>) {
        self.rails
            .update(cx, |rails, _| rails.let_go_of_every_rail());
        cx.notify();
    }

    pub(crate) fn press_spotify(&self, key: ConnectKey, cx: &mut Context<Self>) {
        let Some(connecting) = cx.global::<ResonateApp>().connecting.clone() else {
            return;
        };

        cx.spawn(async move |this, cx| {
            let (answer, shown) = cx
                .background_executor()
                .spawn(async move { (connecting.press(key), connecting.shown()) })
                .await;

            let _ = this.update(cx, |this, cx| {
                this.spotify_read(shown, cx);
                this.connect_answered(answer, cx);
            });
        })
        .detach();
    }

    pub(crate) fn spotify_shown(&self, cx: &App) -> bool {
        self.zones.read(cx).switcher().spotify_chosen()
    }

    pub(crate) fn sent_to_spotify(&self, command: &Command, cx: &mut Context<Self>) -> bool {
        if !self.spotify_shown(cx) || self.acting_on_another_zone(cx) {
            return false;
        }
        match verdict_on(command, self.spotifying(cx).shown()) {
            Verdict::Press(key) => {
                self.press_spotify(key, cx);
                true
            }

            Verdict::Swallow => true,
            Verdict::NotTransport => false,
        }
    }

    pub(crate) fn spotify_volume(&self, share: f32, cx: &mut Context<Self>) {
        self.press_spotify(volume_key(share), cx);
    }

    pub(crate) fn spotify_volume_now(&self, cx: &App) -> f32 {
        f32::from(self.spotifying(cx).shown().volume) / VOLUME_WHOLE
    }

    pub(crate) fn spotify_seek_to(&self, fraction: f32, cx: &mut Context<Self>) {
        let shown = self.spotifying(cx).shown();
        let Some(length) = shown.length.filter(|_| shown.seekable) else {
            return;
        };

        self.press_spotify(
            ConnectKey::Seek(length.mul_f32(fraction.clamp(0.0, 1.0))),
            cx,
        );
    }

    pub(crate) fn spotify_seek_by(&self, seconds: i64, cx: &mut Context<Self>) {
        let spotifying = self.spotifying(cx);
        let shown = spotifying.shown();

        if !shown.seekable {
            return;
        }

        let position = spotifying.position_at(Instant::now());
        let step = Duration::from_secs(seconds.unsigned_abs());

        let to = match seconds < 0 {
            true => position.saturating_sub(step),
            false => position + step,
        };
        let to = shown.length.map_or(to, |length| to.min(length));

        self.press_spotify(ConnectKey::Seek(to), cx);
    }

    pub(crate) fn spotify_seek_to_moment(&self, at: Duration, cx: &mut Context<Self>) {
        if self.spotifying(cx).shown().seekable {
            self.press_spotify(ConnectKey::Seek(at), cx);
        }
    }

    fn spotify_cover(&mut self, song: &ConnectSong, cx: &mut Context<Self>) -> Option<Picture> {
        let name = song.cover.as_deref().and_then(cover_name)?;
        let location = song.location.clone()?;
        let known = ServedCover(name);

        self.server.update(cx, |server, cx| {
            server.cover(&location, Some(&known), Drawn::NowPlaying, cx)
        })
    }

    pub(crate) fn spotify_transport(
        &mut self,
        corners: Corners<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spotifying = self.spotifying(cx);
        let shown = spotifying.shown().clone();
        let advert = spotifying.advert();
        let length = shown.length;
        let played = spotifying.position_at(Instant::now());
        let position = match (self.grabbed_fraction(Handle::Seek, cx), length) {
            (Some(fraction), Some(length)) => length.mul_f32(fraction),
            _ => played,
        };

        let now_playing = self.spotify_now_playing(&shown, cx);
        let controls = self.spotify_controls(&shown, cx);
        let seek = self.spotify_seek_bar(position, &shown, advert, cx);
        let status = self.spotify_status(&shown, cx);

        div()
            .id("playback-bar")
            .named_as(Role::Group, words::transport::playback(), "")
            .flex()
            .flex_col()
            .flex_none()
            .border_t_1()
            .border_color(rgb(theme::soft_edge()))
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .bg(rgb(theme::surface()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_6()
                    .h(px(theme::transport_height()))
                    .px(px(bar_inset()))
                    .child(now_playing)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_basis(px(theme::transport_centre()))
                            .flex_shrink(1.0)
                            .min_w(px(CENTRE_AT_LEAST))
                            .items_center()
                            .gap_1()
                            .pt(px(RAIL_ROOM_UNDER_THE_TRACK))
                            .child(controls)
                            .child(seek),
                    )
                    .child(status),
            )
            .into_any_element()
    }

    fn spotify_now_playing(
        &mut self,
        shown: &ConnectShown,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let song = shown.song.clone().unwrap_or_default();
        let advert = song.advert;
        let idle = shown.song.is_none();

        let title = match (advert, idle) {
            (true, _) => words::transport::advertisement().to_owned(),
            (false, true) => words::transport::nothing_playing().to_owned(),
            (false, false) => song.title.clone().unwrap_or_default(),
        };
        let artist = match advert {
            true => String::new(),
            false => song.artist.clone().unwrap_or_default(),
        };
        let album = match advert {
            true => None,
            false => song.album.clone().filter(|album| !album.is_empty()),
        };

        let picture = self.spotify_cover(&song, cx);
        let side = theme::now_playing_cover();

        let cover = div()
            .relative()
            .flex()
            .flex_none()
            .size(px(side))
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(theme::raised()))
            .border_1()
            .border_color(kit::cover_edge())
            .child(match picture {
                Some(art) => div().size_full().child(
                    img(art)
                        .size(px(side))
                        .object_fit(ObjectFit::Cover)
                        .rounded_md(),
                ),
                None => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(kit::uncovered_mark(side)),
            });

        let saying = SharedString::from(words::transport::now_playing_saying(
            spoken::song(&title, (!artist.is_empty()).then_some(artist.as_str())).as_ref(),
        ));

        let by_line = div()
            .flex()
            .items_center()
            .min_w(px(0.0))
            .text_size(px(theme::text_sm()))
            .text_color(rgb(theme::muted()))
            .child(
                div()
                    .min_w(px(0.0))
                    .ends_in_an_ellipsis()
                    .child(SharedString::from(artist)),
            )
            .children(album.map(|album| {
                div()
                    .flex()
                    .items_center()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .flex_none()
                            .px(px(SEPARATOR_PADDING))
                            .child(TITLE_SEPARATOR),
                    )
                    .child(div().min_w(px(0.0)).ends_in_an_ellipsis().child(album))
            }));

        div()
            .id("now-playing")
            .named_as(Role::Group, &saying, "")
            .flex()
            .flex_1()
            .flex_basis(px(0.0))
            .min_w(px(SIDE_AT_LEAST))
            .overflow_hidden()
            .items_center()
            .gap_3()
            .child(cover)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_0p5()
                    .child(
                        div()
                            .id("playing-title")
                            .debug_selector({
                                let title = title.clone();
                                move || title.clone()
                            })
                            .min_w(px(0.0))
                            .text_size(px(theme::text_base()))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if idle { theme::muted() } else { theme::text() }))
                            .ends_in_an_ellipsis()
                            .child(SharedString::from(title)),
                    )
                    .child(by_line),
            )
    }

    fn spotify_step(
        &self,
        id: &'static str,
        glyph: Icon,
        saying: String,
        key: ConnectKey,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let step = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(theme::transport_step()))
            .rounded_full()
            .child(icons::icon(
                glyph,
                theme::transport_step_icon(),
                theme::muted(),
            ))
            .said_as(Role::Button, &saying)
            .names(saying);

        if !enabled {
            return step.opacity(kit::GREYED);
        }

        self.in_the_standing_ring(
            id,
            step.cursor_pointer(),
            move |this, _, cx| this.press_spotify(key, cx),
            cx,
        )
    }

    fn spotify_controls(&self, shown: &ConnectShown, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .child(self.spotify_step(
                "previous",
                Icon::Previous,
                words::transport::previous_hint(key!(previous)),
                ConnectKey::Previous,
                shown.skippable,
                cx,
            ))
            .child(self.play_button(shown.playing, Within::TheBar, Inks::of_the_theme(), cx))
            .child(self.spotify_step(
                "next",
                Icon::Next,
                words::transport::next_hint(key!(next)),
                ConnectKey::Next,
                shown.skippable,
                cx,
            ))
    }

    fn spotify_seek_bar(
        &self,
        position: Duration,
        shown: &ConnectShown,
        advert: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let length = shown.length.filter(|length| !length.is_zero());
        let share = match length {
            Some(length) => (position.as_secs_f32() / length.as_secs_f32()).clamp(0.0, 1.0),
            None => 0.0,
        };
        let elapsed = resonate_core::elapsed::clock(position);
        let far_end = match length {
            Some(length) => resonate_core::elapsed::clock(length),
            None => "–:––".to_owned(),
        };
        let seeks = shown.seekable && !advert && length.is_some();
        let inks = Inks::of_the_theme();

        let reading = spoken::listening().then(|| Reading {
            share,
            said: spoken_position(&elapsed, length.map(resonate_core::elapsed::clock)),
        });
        let pointed = self
            .grabbed_fraction(Handle::Seek, cx)
            .or(self.rails.read(cx).seek_pointed())
            .zip(length)
            .map(|(fraction, length)| Pointed {
                fraction,
                reading: resonate_core::elapsed::clock(length.mul_f32(fraction)).into(),
            });

        let track = match seeks {
            true => div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .debug_selector(|| "spotify-seek".to_owned())
                .child(self.rail(
                    Handle::Seek,
                    share,
                    Marked {
                        pointed,
                        looped: None,
                    },
                    reading,
                    Within::TheBar.laid(inks),
                    cx,
                )),
            false => div()
                .flex_1()
                .min_w(px(0.0))
                .h(theme::width(theme::RAIL_TRACK))
                .rounded_full()
                .bg(rgb(theme::soft_edge()))
                .child(
                    div()
                        .h_full()
                        .w(relative(share))
                        .rounded_full()
                        .bg(rgb(theme::muted())),
                ),
        };

        div()
            .flex()
            .w_full()
            .items_center()
            .gap_3()
            .child(clock(elapsed, Within::TheBar, inks).text_right())
            .child(track)
            .child(clock(far_end, Within::TheBar, inks))
    }

    fn spotify_status(&self, shown: &ConnectShown, cx: &mut Context<Self>) -> Div {
        let shuffle = shown.shuffle;
        let repeat = shown.repeat;
        let repeat_glyph = match repeat {
            ConnectRepeat::Off | ConnectRepeat::Context => Icon::Repeat,
            ConnectRepeat::Track => Icon::RepeatTrack,
        };
        let level = self
            .grabbed_fraction(Handle::Volume, cx)
            .unwrap_or_else(|| self.spotify_volume_now(cx));
        let inks = Inks::of_the_theme();

        div()
            .flex()
            .relative()
            .flex_1()
            .flex_basis(px(0.0))
            .min_w(px(SIDE_AT_LEAST))
            .overflow_hidden()
            .items_center()
            .justify_end()
            .gap_1()
            .child(self.queue_button(cx))
            .child(self.in_the_standing_ring(
                "shuffle",
                self.toggle(
                    "shuffle",
                    words::transport::shuffle(),
                    Icon::Shuffle,
                    shuffling(shuffle),
                    shuffle,
                    Worn {
                        within: Within::TheBar,
                        inks,
                    },
                ),
                move |this, _, cx| this.press_spotify(ConnectKey::Shuffle(!shuffle), cx),
                cx,
            ))
            .child(self.in_the_standing_ring(
                "repeat",
                self.toggle(
                    "repeat",
                    words::transport::repeat(),
                    repeat_glyph,
                    repeating(repeat_mode_of(repeat)),
                    repeat != ConnectRepeat::Off,
                    Worn {
                        within: Within::TheBar,
                        inks,
                    },
                ),
                move |this, _, cx| {
                    this.press_spotify(ConnectKey::Repeat(repeat_after(repeat)), cx);
                },
                cx,
            ))
            .child(
                div()
                    .id("volume-bar")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .ml_2()
                    .child(icons::icon(
                        Icon::Volume,
                        theme::toggle_icon(),
                        theme::muted(),
                    ))
                    .child(self.rail(
                        Handle::Volume,
                        level,
                        Marked::default(),
                        spoken::listening().then(|| Reading {
                            share: level,
                            said: volume_reading(level, false),
                        }),
                        Within::TheBar.laid(inks),
                        cx,
                    )),
            )
    }

    pub(crate) fn spotify_queue(&self, cx: &App) -> AnyElement {
        let upcoming: Vec<ConnectSong> = self
            .spotifying(cx)
            .shown()
            .upcoming
            .iter()
            .take(UPCOMING_AT_MOST)
            .cloned()
            .collect();

        let heading = kit::eyebrow(words::queue::up_next_on_spotify());

        if upcoming.is_empty() {
            return div()
                .id("spotify-queue")
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(heading)
                .child(kit::empty(
                    Icon::Queue,
                    words::queue::nothing_up_next_on_spotify(),
                    None,
                ))
                .into_any_element();
        }

        div()
            .id("spotify-queue")
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .child(heading)
            .children(upcoming.into_iter().enumerate().map(|(at, song)| {
                let title = match song.advert {
                    true => words::transport::advertisement().to_owned(),
                    false => song.title.unwrap_or_default(),
                };
                let artist = song.artist.unwrap_or_default();

                row(false)
                    .id(("spotify-up-next", at))
                    .debug_selector(move || format!("spotify-up-next-{at}"))
                    .gap_3()
                    .child(
                        div()
                            .min_w(px(0.0))
                            .flex_1()
                            .text_color(rgb(theme::text()))
                            .ends_in_an_ellipsis()
                            .child(SharedString::from(title)),
                    )
                    .child(
                        div()
                            .min_w(px(0.0))
                            .flex_1()
                            .text_color(rgb(theme::muted()))
                            .ends_in_an_ellipsis()
                            .child(SharedString::from(artist)),
                    )
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing_at(position: Duration, length: Option<Duration>) -> ConnectShown {
        ConnectShown {
            playing: true,
            position,
            length,
            ..ConnectShown::resting(SoloistShown::Ready {
                build: None,
                expires: None,
            })
        }
    }

    #[test]
    fn the_position_plays_on_between_reads_and_stops_at_the_length() {
        let began = Instant::now();
        let mut spotifying = Spotifying::resting();

        spotifying.read(
            playing_at(Duration::from_secs(10), Some(Duration::from_secs(12))),
            began,
        );

        assert_eq!(spotifying.position_at(began), Duration::from_secs(10));
        assert_eq!(
            spotifying.position_at(began + Duration::from_millis(1_500)),
            Duration::from_millis(11_500)
        );
        assert_eq!(
            spotifying.position_at(began + Duration::from_secs(30)),
            Duration::from_secs(12)
        );

        spotifying.read(
            ConnectShown {
                playing: false,
                ..playing_at(Duration::from_secs(10), None)
            },
            began,
        );

        assert_eq!(
            spotifying.position_at(began + Duration::from_secs(30)),
            Duration::from_secs(10)
        );
    }

    #[test]
    fn a_read_says_whether_anything_but_the_clock_changed() {
        let at = Instant::now();
        let mut spotifying = Spotifying::resting();
        let shown = playing_at(Duration::from_secs(1), None);

        assert!(spotifying.read(shown.clone(), at));
        assert!(!spotifying.read(shown, at + Duration::from_secs(1)));
    }

    #[test]
    fn only_a_soloist_that_is_pairing_ready_or_expired_offers_the_entry() {
        let offered = [
            SoloistShown::Pairing {
                device: String::new(),
            },
            SoloistShown::Ready {
                build: None,
                expires: None,
            },
            SoloistShown::Expired { expired: None },
        ];
        let withheld = [
            SoloistShown::Unoffered,
            SoloistShown::Missing,
            SoloistShown::Fetching,
            SoloistShown::Stopped,
            SoloistShown::Failed,
        ];

        assert!(offered.iter().all(offers));
        assert!(!withheld.iter().any(offers));
    }

    #[test]
    fn a_cover_is_loaded_from_spotifys_image_host_over_https_and_from_no_other() {
        assert_eq!(
            cover_name("https://i.scdn.co/image/ab67616d00001e02AbC9").as_deref(),
            Some("ab67616d00001e02AbC9")
        );

        for refused in [
            "http://i.scdn.co/image/abc",
            "https://i.scdn.co.example/image/abc",
            "https://example.com/image/abc",
            "https://user@i.scdn.co/image/abc",
            "https://i.scdn.co:8443/image/abc",
            "https://I.SCDN.CO/image/abc",
            "https://i.scdn.co/other/abc",
            "https://i.scdn.co/image/",
            "https://i.scdn.co/image/abc?size=1",
            "https://i.scdn.co/image/a/b",
            "i.scdn.co/image/abc",
            "",
        ] {
            assert_eq!(cover_name(refused), None, "{refused}");
        }
    }

    #[test]
    fn the_keys_a_zone_would_take_become_spotifys_and_no_transport_command_reaches_the_hidden_zone()
    {
        let playing = playing_at(Duration::ZERO, None);
        let paused = ConnectShown {
            playing: false,
            ..playing.clone()
        };

        assert_eq!(
            verdict_on(&Command::TogglePlayPause, &paused),
            Verdict::Press(ConnectKey::Toggle)
        );
        assert_eq!(verdict_on(&Command::Play, &playing), Verdict::Swallow);
        assert_eq!(
            verdict_on(&Command::Play, &paused),
            Verdict::Press(ConnectKey::Toggle)
        );
        assert_eq!(verdict_on(&Command::Pause, &paused), Verdict::Swallow);
        assert_eq!(
            verdict_on(&Command::Stop, &playing),
            Verdict::Press(ConnectKey::Toggle)
        );
        assert_eq!(verdict_on(&Command::Stop, &paused), Verdict::Swallow);
        assert_eq!(
            verdict_on(&Command::Next, &paused),
            Verdict::Press(ConnectKey::Next)
        );
        assert_eq!(
            verdict_on(&Command::SetRepeat(RepeatMode::Queue), &paused),
            Verdict::Press(ConnectKey::Repeat(ConnectRepeat::Context))
        );
        assert_eq!(verdict_on(&Command::SeekBy(5), &paused), Verdict::Swallow);
        assert_eq!(verdict_on(&Command::Clear, &paused), Verdict::NotTransport);
        assert_eq!(volume_key(0.504), ConnectKey::Volume(50));
        assert_eq!(volume_key(4.0), ConnectKey::Volume(100));
        assert_eq!(repeat_after(ConnectRepeat::Track), ConnectRepeat::Off);
    }
}
