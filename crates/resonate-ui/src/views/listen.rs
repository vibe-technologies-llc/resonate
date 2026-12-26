use std::{f32::consts::TAU, sync::Arc, time::Duration};

use gpui::{
    AnyElement, Canvas, Context, Div, ElementId, FontWeight, ObjectFit, PathBuilder, Pixels, Point,
    Rgba, Role, SharedString, Stateful, Window, canvas, div, img, point, prelude::*, px, rgb,
};
use resonate_core::SourceId;
use resonate_engine::NodeName;
use resonate_listen::{Heard, Hearing, Listening, SLICES, desktop_is_heard};

use crate::{
    Pane, ResonateApp, Setting, SettingsCategory,
    icons::{self, Icon},
    keys,
    listening::{FOLLOWED_EVERY, Following, Found, Stage, TRIES_ON_A_MISS},
    models::Picture,
    motion,
    system::sound_system,
    theme,
    views::{
        hint::Names,
        kit::{self, Cast, Casts as _, EndsInAnEllipsis as _, Press, Reading as _, Tone},
        root::RootView,
        scrollbar::Scrollbars,
        sheets,
        spoken::{self, Spoken, Urgency},
    },
    words,
};

const MICROPHONES_DRAWN_AT_MOST: f32 = 168.0;

const EARLIER_DRAWN_AT_MOST: f32 = 168.0;

const EARLIER_ROW_INSET: f32 = 8.0;

const DIAL_OF_THE_WINDOW: f32 = 0.25;

const DIAL_SHRINKS_TO: f32 = 0.6;

const DISC_SHARE: f32 = 0.5;

const DISC_MARK_SHARE: f32 = 0.42;

const RING_INNER_SHARE: f32 = 0.32;

const BAR_HALF_WIDTH_SHARE: f32 = 0.008;

const QUIETEST_BAR_DB: f32 = -48.0;

const LOUDEST_BAR_DB: f32 = -6.0;

const SWEPT_AT_LEAST: u8 = 0x38;

const WORDS_KEEP_LINES: f32 = 4.0;

const COVER_CORNER: Pixels = px(12.0);

const SMALL_COVER_CORNER: Pixels = px(6.0);

const SETTING_ROW_INSET: f32 = 12.0;

const CLEAR_OF_THE_WINDOW: f32 = 32.0;

const TITLE_LEADING: f32 = 1.2;

const EARLIER_GROUP: &str = "listen-earlier";

const READY: Ending = Ending {
    weight: Weight::Ready,
    said: Said::Ready,
    next: Next::Listen,
};

const NO_MATCH: Ending = Ending {
    weight: Weight::Aside,
    said: Said::NoMatch,
    next: Next::ListenAgain,
};

const NOTHING_HEARD: Ending = Ending {
    weight: Weight::Aside,
    said: Said::NothingHeard,
    next: Next::ListenAgain,
};

const DESKTOP_UNRECORDED: Ending = Ending {
    weight: Weight::Trouble,
    said: Said::DesktopUnrecorded,
    next: Next::ListenAgain,
};

const MICROPHONE_UNRECORDED: Ending = Ending {
    weight: Weight::Trouble,
    said: Said::MicrophoneUnrecorded,
    next: Next::ListenAgain,
};

const UNREACHED: Ending = Ending {
    weight: Weight::Trouble,
    said: Said::Unreached,
    next: Next::ListenAgain,
};

const REFUSED: Ending = Ending {
    weight: Weight::Trouble,
    said: Said::Refused,
    next: Next::ListenAgain,
};

const OFFLINE: Ending = Ending {
    weight: Weight::Aside,
    said: Said::Offline,
    next: Next::OpenTheSettings,
};

const NO_SERVICE: Ending = Ending {
    weight: Weight::Aside,
    said: Said::NoService,
    next: Next::Nothing,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    Ready,
    NoMatch,
    NothingHeard,
    DesktopUnrecorded,
    MicrophoneUnrecorded,
    Unreached,
    Refused,
    Offline,
    NoService,
}

impl Said {
    fn headline(self) -> &'static str {
        match self {
            Self::Ready => words::listen::ready(),
            Self::NoMatch => words::listen::no_match(),
            Self::NothingHeard => words::listen::nothing_heard(),

            Self::DesktopUnrecorded | Self::MicrophoneUnrecorded => {
                words::listen::could_not_record()
            }

            Self::Unreached => words::listen::unreached(),
            Self::Refused => words::listen::refused(),
            Self::Offline => words::listen::offline(),
            Self::NoService => words::listen::no_service(),
        }
    }

    fn sentence(self) -> String {
        match self {
            Self::Ready => words::listen::ready_more().to_owned(),
            Self::NoMatch => words::listen::no_match_more().to_owned(),
            Self::NothingHeard => words::listen::nothing_heard_more().to_owned(),
            Self::DesktopUnrecorded => words::listen::desktop_unrecorded(sound_system!()),
            Self::MicrophoneUnrecorded => words::listen::microphone_unrecorded(sound_system!()),
            Self::Unreached => words::listen::unreached_more().to_owned(),
            Self::Refused => words::listen::refused_more().to_owned(),
            Self::Offline => words::listen::offline_more().to_owned(),
            Self::NoService => words::listen::no_service_more().to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Weight {
    Ready,
    Aside,
    Trouble,
}

impl Weight {
    fn mark(self) -> (Icon, u32) {
        match self {
            Self::Ready => (Icon::Listen, theme::accent()),
            Self::Aside => (Icon::Info, theme::muted()),
            Self::Trouble => (Icon::Alert, theme::failure()),
        }
    }

    const fn urgency(self) -> Urgency {
        match self {
            Self::Ready | Self::Aside => Urgency::Told,
            Self::Trouble => Urgency::Warned,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Listen,
    ListenAgain,
    OpenTheSettings,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ending {
    weight: Weight,
    said: Said,
    next: Next,
}

impl Ending {
    fn headline(self) -> &'static str {
        self.said.headline()
    }

    fn sentence(self) -> String {
        self.said.sentence()
    }
}

const fn ending_of(stage: &Stage, from: &Listening) -> Option<Ending> {
    Some(match stage {
        Stage::Recording { .. } | Stage::Asking { .. } | Stage::Found(_) => return None,
        Stage::Idle => READY,
        Stage::Unknown => NO_MATCH,
        Stage::Silent => NOTHING_HEARD,
        Stage::CaptureFailed => match from {
            Listening::Desktop => DESKTOP_UNRECORDED,
            Listening::Microphone(_) => MICROPHONE_UNRECORDED,
        },
        Stage::Unreached => UNREACHED,
        Stage::Refused => REFUSED,
        Stage::Offline => OFFLINE,
        Stage::NoService => NO_SERVICE,
    })
}

fn stage_key(stage: &Stage) -> SharedString {
    match stage {
        Stage::Idle => "listen-idle".into(),
        Stage::Recording { nth, .. } => format!("listen-recording-{nth}").into(),
        Stage::Asking { .. } => "listen-asking".into(),
        Stage::Found(found) => format!(
            "listen-found-{}-{}",
            found.heard.title,
            found.heard.artist.as_deref().unwrap_or_default()
        )
        .into(),
        Stage::Unknown => "listen-unknown".into(),
        Stage::Silent => "listen-silent".into(),
        Stage::CaptureFailed => "listen-capture-failed".into(),
        Stage::Unreached => "listen-unreached".into(),
        Stage::Refused => "listen-refused".into(),
        Stage::Offline => "listen-offline".into(),
        Stage::NoService => "listen-no-service".into(),
    }
}

fn service_named(by: &SourceId) -> &str {
    match by.as_str() {
        "shazam" => "Shazam",
        "audd" => "AudD",
        other => other,
    }
}

fn heard_from(from: &Listening, microphones: &[(String, String)]) -> String {
    match from {
        Listening::Desktop => words::listen::the_desktop().to_owned(),
        Listening::Microphone(Some(node)) => microphones
            .iter()
            .find(|(name, _)| name.as_str() == node.as_str())
            .map_or_else(
                || words::listen::the_microphone().to_owned(),
                |(_, said)| said.clone(),
            ),
        Listening::Microphone(None) => words::listen::the_microphone().to_owned(),
    }
}

fn recording_said(from: &Listening, microphones: &[(String, String)]) -> String {
    words::listen::recording(heard_from(from, microphones))
}

fn tries_said(nth: u8) -> String {
    match nth {
        1 => words::listen::keep_it_playing().to_owned(),
        _ => words::listen::TryingAgain {
            nth,
            tries: TRIES_ON_A_MISS,
        }
        .said(),
    }
}

fn following_said(following: &Following) -> Option<String> {
    match following {
        Following::Off => None,
        Following::Waiting => Some(words::listen::following_every(FOLLOWED_EVERY.as_secs())),
        Following::Listening { .. } => Some(words::listen::following_now().to_owned()),
    }
}

fn album_and_year(heard: &Heard) -> String {
    [heard.album.clone(), heard.year.map(|year| year.to_string())]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn headline(said: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme::text_xl()))
        .line_height(px(theme::text_xl() * TITLE_LEADING))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(theme::text()))
        .child(kit::paragraph(said.into()))
}

fn sentence(said: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme::text_sm()))
        .text_color(rgb(theme::muted()))
        .child(kit::paragraph(said.into()))
}

fn under(said: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(theme::text_xs()))
        .text_color(rgb(theme::faint()))
        .child(kit::paragraph(said.into()))
}

fn dial_side(whole: f32, window_height: f32) -> f32 {
    (window_height * DIAL_OF_THE_WINDOW).clamp(whole * DIAL_SHRINKS_TO, whole)
}

fn reach_of(rms: f32) -> f32 {
    let level = 20.0 * rms.max(f32::MIN_POSITIVE).log10();

    ((level - QUIETEST_BAR_DB) / (LOUDEST_BAR_DB - QUIETEST_BAR_DB)).clamp(0.0, 1.0)
}

fn is_filled(at: usize, share: f32) -> bool {
    (at as f32) < share * SLICES as f32
}

fn swept_alpha(at: usize, head: f32) -> u8 {
    let behind = (head - at as f32 / SLICES as f32).rem_euclid(1.0);
    let lit = (1.0 - behind).powi(2);

    motion::between(f32::from(SWEPT_AT_LEAST), f32::from(u8::MAX), lit).round() as u8
}

#[derive(Clone, Copy)]
struct Bar {
    reach: f32,
    shade: Rgba,
}

type Bars = [Bar; SLICES];

fn resting_bars() -> Bars {
    [Bar {
        reach: 0.0,
        shade: rgb(theme::outline()),
    }; SLICES]
}

fn heard_bars(hearing: &Hearing, shade_of: impl Fn(usize) -> Option<Rgba>) -> Bars {
    let loudness = hearing.loudness();
    let mut bars = resting_bars();

    for (at, (bar, rms)) in bars.iter_mut().zip(loudness).enumerate() {
        if let Some(shade) = shade_of(at) {
            *bar = Bar {
                reach: reach_of(rms),
                shade,
            };
        }
    }
    bars
}

fn bar_path(centre: Point<Pixels>, angle: f32, from: f32, to: f32, half: f32) -> PathBuilder {
    let (across, up) = angle.sin_cos();

    let at = |along: f32, aside: f32| {
        point(
            centre.x + px(across.mul_add(along, up * aside)),
            centre.y + px(across.mul_add(aside, -up * along)),
        )
    };
    let rounded = point(px(half), px(half));
    let mut bar = PathBuilder::fill();

    bar.move_to(at(from, -half));
    bar.line_to(at(to, -half));
    bar.arc_to(rounded, px(0.0), false, true, at(to, half));
    bar.line_to(at(from, half));
    bar.arc_to(rounded, px(0.0), false, true, at(from, -half));
    bar.close();
    bar
}

fn ring(bars: Bars) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let side = f32::from(bounds.size.width);
            let half = side * BAR_HALF_WIDTH_SHARE;
            let inner = side * RING_INNER_SHARE;

            let room = side.mul_add(0.5, -inner) - half * 2.0;

            for (at, bar) in bars.iter().enumerate() {
                let angle = at as f32 / SLICES as f32 * TAU;
                let to = bar.reach.mul_add(room, inner + half);

                let drawn = bar_path(bounds.center(), angle, inner + half, to, half).build();

                match drawn {
                    Ok(path) => window.paint_path(path, bar.shade),
                    Err(error) => tracing::debug!(%error, "a bar of the dial could not be drawn"),
                }
            }
        },
    )
    .absolute()
    .size_full()
}

fn disc(mark: Icon, ink: u32, ground: u32, side: f32) -> Div {
    let across = side * DISC_SHARE;

    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(across))
        .rounded_full()
        .bg(rgb(ground))
        .child(icons::icon(mark, across * DISC_MARK_SHARE, ink))
}

fn dial(side: f32, disc: Div) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .child(disc)
}

fn working_disc(side: f32) -> Div {
    disc(Icon::Listen, theme::accent_ink(), theme::accent(), side)
}

fn staged(pictured: impl IntoElement, words: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap_4()
        .child(pictured)
        .child(
            words
                .flex()
                .flex_col()
                .items_center()
                .w_full()
                .min_h(px(theme::text_base() * WORDS_KEEP_LINES))
                .text_center(),
        )
}

fn recording(hearing: &Hearing, said: String, nth: u8, side: f32) -> Div {
    let share = hearing.share();
    let bars = heard_bars(hearing, |at| {
        is_filled(at, share).then(|| rgb(theme::accent()))
    });

    staged(
        dial(side, working_disc(side)).child(ring(bars)),
        div()
            .gap_1()
            .child(headline(said))
            .child(sentence(tries_said(nth))),
    )
}

fn asking(hearing: &Arc<Hearing>, side: f32) -> Div {
    let hearing = Arc::clone(hearing);
    let sweeping = motion::swept(
        div().absolute().inset_0(),
        "listen-asking-sweeps",
        move |ground, head| {
            ground.child(ring(heard_bars(&hearing, |at| {
                Some(theme::tinted(theme::accent(), swept_alpha(at, head)))
            })))
        },
    );

    staged(
        dial(side, working_disc(side)).child(sweeping),
        div()
            .gap_1()
            .child(headline(words::listen::asking()))
            .child(sentence(words::listen::asking_under())),
    )
}

fn ended(ending: Ending, side: f32) -> Div {
    let disc = match ending.weight {
        Weight::Ready => working_disc(side),

        Weight::Aside | Weight::Trouble => {
            let (mark, shade) = ending.weight.mark();
            disc(mark, shade, theme::raised(), side)
        }
    };

    staged(
        dial(side, disc).child(ring(resting_bars())),
        div()
            .gap_1()
            .child(headline(ending.headline()))
            .child(sentence(ending.sentence())),
    )
}

fn heard_cover(picture: Option<Picture>, side: f32, corner: Pixels) -> Div {
    let cover = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(corner)
        .bg(rgb(theme::raised()));

    match picture {
        Some(picture) => cover.child(
            img(picture)
                .size(px(side))
                .rounded(corner)
                .object_fit(ObjectFit::Cover),
        ),
        None => cover.child(kit::uncovered_mark(side)),
    }
}

fn found_card(found: &Found, side: f32) -> Div {
    let heard = &found.heard;
    let beneath = album_and_year(heard);
    let line = |text: String| {
        div()
            .max_w_full()
            .truncate()
            .ends_in_an_ellipsis()
            .child(text)
    };

    staged(
        heard_cover(
            found.covers.clone().map(|covers| covers.whole),
            side,
            COVER_CORNER,
        )
        .casting(Cast::Short),
        div()
            .gap_0p5()
            .child(
                line(heard.title.clone())
                    .text_size(px(theme::text_xl()))
                    .line_height(px(theme::text_xl() * TITLE_LEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::text())),
            )
            .when_some(heard.artist.clone(), |lines, artist| {
                lines.child(
                    line(artist)
                        .text_size(px(theme::text_base()))
                        .text_color(rgb(theme::text())),
                )
            })
            .when(!beneath.is_empty(), |lines| {
                lines.child(
                    line(beneath)
                        .text_size(px(theme::text_sm()))
                        .text_color(rgb(theme::muted())),
                )
            })
            .child(under(words::listen::named_by(service_named(&heard.by))).pt_1()),
    )
}

fn setting_named(name: &'static str, said_under: Option<String>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap_0p5()
        .child(
            div()
                .text_size(px(theme::text_sm()))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(theme::text()))
                .child(kit::paragraph(name)),
        )
        .when_some(said_under, |named, said| named.child(under(said)))
}

fn earlier_row(at: usize, found: &Found) -> Stateful<Div> {
    let heard = &found.heard;
    let said = spoken::song(&heard.title, heard.artist.as_deref());

    div()
        .id(("listen-earlier", at))
        .named_as(Role::Button, &said, words::listen::earlier_hint())
        .group(EARLIER_GROUP)
        .flex_in_reading_order()
        .flex_none()
        .items_center()
        .gap_3()
        .py_1()
        .px(px(EARLIER_ROW_INSET))
        .rounded_md()
        .cursor_pointer()
        .text_size(px(theme::text_sm()))
        .hover(|row| row.bg(rgb(theme::hover())))
        .child(heard_cover(
            found.covers.clone().map(|covers| covers.small),
            theme::heard_cover(),
            SMALL_COVER_CORNER,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_color(rgb(theme::text()))
                        .truncate()
                        .ends_in_an_ellipsis()
                        .child(SharedString::from(heard.title.clone())),
                )
                .when_some(heard.artist.clone(), |lines, artist| {
                    lines.child(kit::detail(artist))
                }),
        )
        .child(icons::lit_on_hover(
            icons::icon(Icon::Search, theme::menu_icon(), theme::faint()),
            EARLIER_GROUP,
        ))
        .names(words::listen::earlier_hint())
}

impl RootView {
    pub(crate) fn open_the_listener(&mut self, cx: &mut Context<Self>) {
        self.listen.update(cx, |listen, cx| {
            listen.open();
            listen.look_for_microphones(cx);
        });
        self.listen_now(cx);
        cx.notify();
    }

    fn listen_now(&mut self, cx: &mut Context<Self>) {
        let online = cx.global::<ResonateApp>().online.enabled;

        self.listen
            .update(cx, |listen, cx| listen.listen(online, cx));
    }

    pub(crate) fn close_the_listener(&mut self, cx: &mut Context<Self>) {
        self.listen.update(cx, |listen, cx| {
            listen.stop(cx);
            listen.close();
        });
        self.window_scrolls
            .heard_earlier
            .set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    pub(crate) fn listen_from(&mut self, from: Listening, cx: &mut Context<Self>) {
        if self.listen.read(cx).is_listening() {
            return;
        }

        self.store(&Setting::ListenFrom(from.clone()), cx);
        self.listen.update(cx, |listen, cx| listen.choose(from, cx));
    }

    fn keep_listening(&mut self, cx: &mut Context<Self>) {
        self.listen.update(cx, |listen, cx| {
            let keeps = !listen.keeps_listening();

            listen.keep_listening(keeps, cx);
        });
    }

    pub(crate) fn listen_for(&mut self, length: Duration, cx: &mut Context<Self>) {
        self.store(&Setting::ListenFor(length), cx);
        self.listen
            .update(cx, |listen, cx| listen.listen_for(length, cx));
    }

    fn find_what_was_heard(&mut self, found: &Found, window: &mut Window, cx: &mut Context<Self>) {
        let heard = &found.heard;
        let asked = match heard.artist.as_deref() {
            Some(artist) => format!("{} {artist}", heard.title),
            None => heard.title.clone(),
        };

        self.close_the_listener(cx);
        self.search_instead(asked, window, cx);
        self.choose_pane(Pane::Tracks, cx);
    }

    fn open_the_online_settings(&mut self, cx: &mut Context<Self>) {
        self.close_the_listener(cx);
        self.set_pane(Pane::Settings, cx);
        self.show_settings(SettingsCategory::Online, cx);
    }

    pub(crate) fn listen_sheet(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let window_height = f32::from(window.viewport_size().height);
        let listen = self.listen.read(cx);
        let stage = listen.stage();
        let from = listen.from().clone();
        let microphones = listen.microphones().to_vec();

        let unheard = from.is_a_microphone() && listen.hears_no_microphone();
        let shown_above = usize::from(matches!(stage, Stage::Found(_)));
        let earlier: Vec<Found> = listen.heard().iter().skip(shown_above).cloned().collect();
        let listening = listen.is_listening();
        let keeps_listening = listen.keeps_listening();
        let following = listen.following();

        let card = kit::sheet()
            .id("listen-sheet")
            .dialog(words::listen::listen_label())
            .track_focus(&self.sheet_panels.holding(sheets::LISTEN_PANEL, cx))
            .w(px(theme::listen_width()))
            .max_h(px(window_height - CLEAR_OF_THE_WINDOW))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_the_listener(cx)))
            .child(
                kit::sheet_heading(
                    "listen-heading",
                    Icon::Listen,
                    theme::accent(),
                    words::listen::listen_label(),
                )
                .child(self.in_the_pane_ring(
                    kit::icon_button(
                        sheets::LISTEN_CLOSE,
                        Icon::Close,
                        keys::keyed(words::listen::close(), &[key!(leave)]),
                    ),
                    |this, _, cx| this.close_the_listener(cx),
                    cx,
                )),
            )
            .child(listen_stage(
                &stage,
                &from,
                &microphones,
                dial_side(theme::listen_dial(), window_height),
            ))
            .when_some(
                self.stage_actions(&stage, &from, unheard, cx),
                ParentElement::child,
            )
            .child(
                div()
                    .id("listen-beneath")
                    .flex()
                    .flex_col()
                    .gap_4()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(self.listen_settings(
                        &from,
                        &microphones,
                        unheard,
                        listening,
                        keeps_listening,
                        &following,
                        cx,
                    ))
                    .when(!earlier.is_empty(), |beneath| {
                        beneath.child(self.heard_earlier(&earlier, cx))
                    }),
            );

        kit::over_a_scrim(motion::lifted_in(card, "listen-sheet-arrives"))
    }

    fn stage_actions(
        &self,
        stage: &Stage,
        from: &Listening,
        unheard: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let actions = kit::sheet_actions().flex_none().justify_center();

        match stage {
            Stage::Recording { .. } | Stage::Asking { .. } => {
                Some(actions.child(self.in_the_pane_ring(
                    kit::button(
                        "listen-stop",
                        Some(Icon::Stop),
                        words::listen::stop(),
                        words::listen::stop_hint(),
                        Tone::Outlined,
                    ),
                    |this, _, cx| this.listen.update(cx, |listen, cx| listen.stop(cx)),
                    cx,
                )))
            }

            Stage::Found(found) => Some(self.found_actions(actions, found, cx)),

            _ => {
                let ending = ending_of(stage, from)?;
                self.what_comes_next(ending.next, unheard, cx)
                    .map(|next| actions.child(next))
            }
        }
    }

    fn what_comes_next(
        &self,
        next: Next,
        unheard: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (label, saying) = match next {
            Next::Nothing => return None,

            Next::OpenTheSettings => {
                return Some(self.in_the_pane_ring(
                    kit::button(
                        "listen-settings",
                        Some(Icon::Settings),
                        words::listen::open_the_settings(),
                        words::listen::settings_hint(),
                        Tone::Primary,
                    ),
                    |this, _, cx| this.open_the_online_settings(cx),
                    cx,
                ));
            }

            Next::Listen => (words::listen::listen(), words::listen::listen_hint()),
            Next::ListenAgain => (
                words::listen::listen_again(),
                words::listen::listen_again_hint(),
            ),
        };

        Some(match unheard {
            true => kit::button_when(
                Press::Greyed,
                "listen-again",
                Some(Icon::Listen),
                label,
                words::listen::no_microphone_hint(),
                Tone::Primary,
            ),
            false => self.in_the_pane_ring(
                kit::button(
                    "listen-again",
                    Some(Icon::Listen),
                    label,
                    saying,
                    Tone::Primary,
                ),
                |this, _, cx| this.listen_now(cx),
                cx,
            ),
        })
    }

    fn found_actions(&self, actions: Div, found: &Found, cx: &mut Context<Self>) -> Div {
        let link = found.heard.link.clone();
        let finding = found.clone();

        actions
            .when_some(link, |actions, link| {
                actions.child(self.in_the_pane_ring(
                    kit::button(
                        "listen-open",
                        Some(Icon::Link),
                        words::listen::open(),
                        words::listen::open_hint(),
                        Tone::Ghost,
                    ),
                    move |_, _, cx| cx.open_url(&link),
                    cx,
                ))
            })
            .child(self.in_the_pane_ring(
                kit::button(
                    "listen-again",
                    Some(Icon::Listen),
                    words::listen::listen_again(),
                    words::listen::listen_again_hint(),
                    Tone::Outlined,
                ),
                |this, _, cx| this.listen_now(cx),
                cx,
            ))
            .child(self.in_the_pane_ring(
                kit::button(
                    "listen-find",
                    Some(Icon::Search),
                    words::listen::find(),
                    words::listen::find_hint(),
                    Tone::Primary,
                ),
                move |this, window, cx| this.find_what_was_heard(&finding, window, cx),
                cx,
            ))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each is one reading of the listen model the settings are drawn from"
    )]
    fn listen_settings(
        &self,
        from: &Listening,
        microphones: &[(String, String)],
        unheard: bool,
        listening: bool,
        keeps: bool,
        following: &Following,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded_lg()
            .border_1()
            .border_color(rgb(theme::border()))
            .child(self.listen_sources(from, microphones, unheard, listening, cx))
            .child(kit::rule().bg(rgb(theme::border())))
            .child(self.keeps_listening_row(keeps, following, cx))
    }

    fn listen_sources(
        &self,
        from: &Listening,
        microphones: &[(String, String)],
        unheard: bool,
        listening: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let pressable = !listening;
        let source = |id: &'static str, label: &'static str, hint: &'static str, held: bool| {
            let segment = kit::segment(id, label, held).names(hint);
            match pressable {
                true => segment,
                false => segment.cursor_default().greyed_for_a_reader(),
            }
        };
        let desktop = source(
            "listen-desktop",
            words::listen::desktop(),
            words::listen::desktop_hint(),
            !from.is_a_microphone(),
        );
        let microphone = source(
            "listen-microphone",
            words::listen::microphone(),
            words::listen::microphone_hint(),
            from.is_a_microphone(),
        );

        let sources = kit::segmented()
            .children(desktop_is_heard().then(|| match pressable {
                true => self.in_the_pane_ring(
                    desktop,
                    |this, _, cx| this.listen_from(Listening::Desktop, cx),
                    cx,
                ),
                false => desktop,
            }))
            .child(match pressable {
                true => self.in_the_pane_ring(
                    microphone,
                    |this, _, cx| this.listen_from(Listening::Microphone(None), cx),
                    cx,
                ),
                false => microphone,
            });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .px(px(SETTING_ROW_INSET))
            .py_2()
            .when(listening, |sources| sources.opacity(kit::GREYED))
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(setting_named(words::listen::source_label(), None))
                    .child(sources),
            )
            .when(from.is_a_microphone(), |sources| {
                sources.child(self.microphone_choices(from, microphones, unheard, pressable, cx))
            })
    }

    fn microphone_choices(
        &self,
        from: &Listening,
        microphones: &[(String, String)],
        unheard: bool,
        pressable: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if unheard {
            return div()
                .flex_in_reading_order()
                .items_center()
                .gap_2()
                .child(icons::icon(
                    Icon::Alert,
                    theme::menu_icon(),
                    theme::failure(),
                ))
                .child(
                    div()
                        .id("listen-no-microphone")
                        .debug_selector(|| "listen-no-microphone".into())
                        .read_plainly(words::listen::no_microphone())
                        .child(sentence(words::listen::no_microphone())),
                )
                .into_any_element();
        }

        let scroll = self.listen.read(cx).microphones_scroll().clone();
        let held = match from {
            Listening::Microphone(Some(node)) => Some(node.as_str()),
            Listening::Microphone(None) | Listening::Desktop => None,
        };
        match microphones {
            [] => div().into_any_element(),
            [(_, only)] => under(only.clone()).into_any_element(),
            _ => microphones
                .iter()
                .enumerate()
                .fold(
                    div()
                        .id("listen-microphones")
                        .debug_selector(|| "listen-microphones".to_owned())
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .max_h(px(MICROPHONES_DRAWN_AT_MOST))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .child(self.microphone_row(
                            kit::radio_row(
                                "listen-microphone-default",
                                words::listen::default_microphone(),
                                held.is_none(),
                            ),
                            Listening::Microphone(None),
                            pressable,
                            cx,
                        )),
                    |rows, (at, (name, said))| {
                        rows.child(self.microphone_row(
                            kit::radio_row(
                                ("listen-microphone-choice", at),
                                said.clone(),
                                held == Some(name.as_str()),
                            ),
                            Listening::Microphone(Some(NodeName::new(name.clone()))),
                            pressable,
                            cx,
                        ))
                    },
                )
                .into_any_element(),
        }
    }

    fn microphone_row(
        &self,
        row: Stateful<Div>,
        from: Listening,
        pressable: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        match pressable {
            true => self.in_the_pane_ring(
                row,
                move |this, _, cx| this.listen_from(from.clone(), cx),
                cx,
            ),
            false => row.cursor_default().greyed_for_a_reader(),
        }
    }

    fn keeps_listening_row(
        &self,
        keeps: bool,
        following: &Following,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = div()
            .id("listen-keep")
            .named_as(
                Role::Switch,
                words::listen::keep_listening(),
                words::listen::keep_listening_hint(),
            )
            .thrown(keeps)
            .flex_in_reading_order()
            .items_center()
            .justify_between()
            .gap_3()
            .px(px(SETTING_ROW_INSET))
            .py_2()
            .rounded_b_lg()
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme::hover())))
            .child(setting_named(
                words::listen::keep_listening(),
                Some(
                    following_said(following)
                        .unwrap_or_else(|| words::listen::keep_listening_under().to_owned()),
                ),
            ))
            .child(kit::switch("listen-keep-track", keeps))
            .names(words::listen::keep_listening_hint());

        self.in_the_pane_ring(row, |this, _, cx| this.keep_listening(cx), cx)
    }

    fn heard_earlier(&self, earlier: &[Found], cx: &mut Context<Self>) -> Div {
        let rows = earlier.iter().enumerate().fold(
            div()
                .id("listen-earlier-rows")
                .debug_selector(|| "listen-earlier-rows".to_owned())
                .flex()
                .flex_col()
                .gap_0p5()
                .max_h(px(EARLIER_DRAWN_AT_MOST))
                .overflow_y_scroll()
                .track_scroll(&self.window_scrolls.heard_earlier),
            |rows, (at, found)| {
                let finding = found.clone();
                rows.child(self.in_the_pane_ring(
                    earlier_row(at, found),
                    move |this, window, cx| this.find_what_was_heard(&finding, window, cx),
                    cx,
                ))
            },
        );

        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .child(kit::eyebrow(words::listen::heard_earlier()))
            .child(
                div()
                    .relative()
                    .child(rows)
                    .child(Scrollbars::of(cx).vertical(
                        "heard-earlier-scrollbar",
                        self.window_scrolls.heard_earlier.clone(),
                    )),
            )
    }
}

fn listen_stage(
    stage: &Stage,
    from: &Listening,
    microphones: &[(String, String)],
    side: f32,
) -> impl IntoElement {
    let key = stage_key(stage);
    let (drawn, said, urgency) = match stage {
        Stage::Recording { hearing, from, nth } => {
            let said = recording_said(from, microphones);
            (
                recording(hearing, said.clone(), *nth, side),
                said,
                Urgency::Told,
            )
        }

        Stage::Asking { hearing } => (
            asking(hearing, side),
            words::listen::asking().to_owned(),
            Urgency::Told,
        ),
        Stage::Found(found) => (
            found_card(found, side),
            spoken::song(&found.heard.title, found.heard.artist.as_deref()).to_string(),
            Urgency::Told,
        ),

        _ => {
            let ending = ending_of(stage, from).unwrap_or(READY);
            (
                ended(ending, side),
                words::listen::Ended {
                    headline: ending.headline(),
                    sentence: ending.sentence(),
                }
                .said(),
                ending.weight.urgency(),
            )
        }
    };

    motion::faded_in(
        div()
            .id(key.clone())
            .told(said, urgency)
            .flex()
            .flex_col()
            .child(drawn),
        ElementId::Name(format!("{key}-arrives").into()),
        motion::ARRIVES_OVER,
    )
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, sync::Arc};

    use gpui::{TestAppContext, px};
    use resonate_core::SourceId;
    use resonate_engine::NodeName;
    use resonate_library::Library;
    use resonate_listen::{Heard, Hearing, Listening, Picture, PictureFormat, SLICES};

    use super::{
        DESKTOP_UNRECORDED, DIAL_SHRINKS_TO, MICROPHONE_UNRECORDED, Next, OFFLINE, SWEPT_AT_LEAST,
        Weight, dial_side, ending_of, is_filled, reach_of, swept_alpha,
    };
    use crate::{Pane, SettingsCategory, driven::Driven, listening::Stage};

    fn catalog() -> Arc<Library> {
        Arc::new(Library::open_in_memory().expect("a catalog in memory"))
    }

    fn stage(driven: &mut Driven) -> Stage {
        driven.read(|root, cx| root.listen.read(cx).stage())
    }

    #[test]
    fn every_way_a_listen_ends_is_a_headline_and_a_sentence_that_offers_what_comes_next() {
        let ended = [
            Stage::Idle,
            Stage::Unknown,
            Stage::Silent,
            Stage::CaptureFailed,
            Stage::Unreached,
            Stage::Refused,
            Stage::Offline,
            Stage::NoService,
        ];

        for stage in &ended {
            for from in [Listening::Desktop, Listening::Microphone(None)] {
                let ending = ending_of(stage, &from).expect("an ending says how it ended");

                assert!(!ending.headline().ends_with('.'), "{stage:?}");
                assert!(ending.sentence().ends_with(['.', '?']), "{stage:?}");
                assert_eq!(
                    ending.headline().chars().next().map(char::is_uppercase),
                    Some(true),
                    "{stage:?}"
                );
            }
        }

        assert!(
            ending_of(
                &Stage::Asking {
                    hearing: Hearing::new()
                },
                &Listening::Desktop
            )
            .is_none()
        );
    }

    #[test]
    fn a_recording_that_failed_names_the_source_it_was_taken_from() {
        assert_eq!(
            ending_of(&Stage::CaptureFailed, &Listening::Desktop),
            Some(DESKTOP_UNRECORDED)
        );
        assert_eq!(
            ending_of(&Stage::CaptureFailed, &Listening::Microphone(None)),
            Some(MICROPHONE_UNRECORDED)
        );
        assert_eq!(DESKTOP_UNRECORDED.weight, Weight::Trouble);
        assert_eq!(OFFLINE.next, Next::OpenTheSettings);
    }

    #[test]
    fn a_bar_of_the_dial_grows_with_the_sound_between_its_floor_and_its_ceiling() {
        assert_eq!(reach_of(0.0), 0.0);
        assert_eq!(reach_of(0.001), 0.0);
        assert_eq!(reach_of(1.0), 1.0);
        assert!(reach_of(0.05) < reach_of(0.1));
        assert!(reach_of(0.1) < reach_of(0.3));
    }

    #[test]
    fn a_dial_fills_its_bars_as_the_clip_is_taken() {
        let filled = |share: f32| (0..SLICES).filter(|at| is_filled(*at, share)).count();

        assert_eq!(filled(0.0), 0);
        assert_eq!(filled(0.5), SLICES / 2);
        assert_eq!(filled(1.0), SLICES);
    }

    #[test]
    fn the_sweep_is_brightest_at_its_head_and_fades_behind_it() {
        let at = SLICES / 2;
        let head = 0.5;

        assert_eq!(swept_alpha(at, head), u8::MAX);
        assert!(swept_alpha(at - 5, head) < u8::MAX);
        assert!(swept_alpha(at - 5, head) > swept_alpha(at - 20, head));
        assert!(swept_alpha(at + 1, head) < swept_alpha(at - 1, head));
        assert!(swept_alpha(at + 1, head) >= SWEPT_AT_LEAST);
    }

    #[test]
    fn the_dial_gives_way_in_a_short_window_and_never_vanishes() {
        assert_eq!(dial_side(184.0, 1_000.0), 184.0);
        assert!(dial_side(184.0, 520.0) < 184.0);
        assert_eq!(dial_side(184.0, 0.0), 184.0 * DIAL_SHRINKS_TO);
    }

    #[gpui::test]
    fn a_source_pressed_while_recording_is_refused_and_the_recording_names_its_own(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven.click("listen");

        let listen = driven.read(|root, _| root.listen.clone());

        driven.cx.update(|_, cx| {
            listen.update(cx, |listen, cx| {
                listen.recording_without_a_device();
                cx.notify();
            });
        });
        driven.settle();

        driven.click("listen-microphone");

        assert_eq!(
            driven.read(|root, cx| root.listen.read(cx).from().clone()),
            Listening::Desktop
        );
        assert!(matches!(
            stage(&mut driven),
            Stage::Recording {
                from: Listening::Desktop,
                ..
            }
        ));
    }

    #[gpui::test]
    fn a_microphone_nobody_connected_is_said_to_be_missing_and_the_default_one_can_be_chosen_again(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        let listen = driven.read(|root, _| root.listen.clone());
        let heard_from =
            |driven: &mut Driven| driven.read(|root, cx| root.listen.read(cx).from().clone());
        let hearing = |driven: &mut Driven, microphones: Vec<(String, String)>| {
            let listen = listen.clone();

            driven.cx.update(|_, cx| {
                listen.update(cx, |listen, cx| {
                    listen.hearing_of(microphones);
                    cx.notify();
                });
            });
            driven.settle();
        };

        driven.click("listen");
        driven.click("listen-microphone");
        hearing(&mut driven, Vec::new());
        driven.bounds_of("listen-no-microphone");

        hearing(
            &mut driven,
            vec![
                ("alsa_input.desk".to_owned(), "Desk microphone".to_owned()),
                ("alsa_input.headset".to_owned(), "Headset".to_owned()),
            ],
        );

        assert!(driven.cx.debug_bounds("listen-no-microphone").is_none());

        driven.click("listen-microphone-choice-0");

        assert_eq!(
            heard_from(&mut driven),
            Listening::Microphone(Some(NodeName::new("alsa_input.desk")))
        );

        driven.click("listen-microphone-default");

        assert_eq!(heard_from(&mut driven), Listening::Microphone(None));
    }

    #[gpui::test]
    fn online_off_offers_the_online_settings_and_leaves_the_sheet_for_them(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven.click("listen");

        assert!(matches!(stage(&mut driven), Stage::Offline));

        driven.click("listen-settings");

        assert!(!driven.read(|root, cx| root.listen.read(cx).is_open()));
        assert_eq!(driven.read(|root, _| root.pane), Pane::Settings);
        assert_eq!(
            driven.read(|root, cx| root.settings_pane.read(cx).shown.category),
            SettingsCategory::Online
        );
    }

    #[gpui::test]
    fn online_switched_on_in_this_run_is_not_said_to_be_off(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        driven.click("listen");

        assert!(matches!(stage(&mut driven), Stage::Offline));

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.close_the_listener(cx);
                root.set_online(true, cx);
                root.open_the_listener(cx);
            });
        });
        driven.settle();

        assert!(matches!(stage(&mut driven), Stage::NoService));
    }

    fn hearing_many(driven: &mut Driven) {
        let listen = driven.read(|root, _| root.listen.clone());
        let microphones = (0..12)
            .map(|at| (format!("alsa_input.{at}"), format!("Microphone {at}")))
            .collect();

        driven.cx.update(|_, cx| {
            listen.update(cx, |listen, cx| {
                listen.hearing_of(microphones);
                cx.notify();
            });
        });
        driven.settle();
    }

    fn among_many_microphones(cx: &mut TestAppContext) -> Driven {
        let mut driven = Driven::open(cx, catalog());

        driven.click("listen");
        driven.click("listen-microphone");
        hearing_many(&mut driven);
        driven
    }

    #[gpui::test]
    fn a_press_on_a_microphone_the_list_scrolled_out_of_view_is_refused(cx: &mut TestAppContext) {
        let mut driven = among_many_microphones(cx);

        let said = driven.refusal_of_a_press_on("listen-microphone-choice-11");

        assert!(said.contains("listen-microphone-choice-11"), "{said}");
        assert!(said.contains("scroll it into reach first"), "{said}");

        driven.scroll("listen-microphones", 100_000.0);

        let said = driven.refusal_of_a_press_on("listen-microphone-default");

        assert!(said.contains("listen-microphone-default"), "{said}");
    }

    #[gpui::test]
    fn the_microphones_are_back_at_their_top_once_the_sheet_closes_or_the_desktop_is_chosen(
        cx: &mut TestAppContext,
    ) {
        let mut driven = among_many_microphones(cx);

        let handle = driven.scroll_handle_of("listen-microphones");
        let root = driven.root.clone();

        driven.scroll("listen-microphones", 100_000.0);

        assert!(handle.offset().y < px(0.0));

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.close_the_listener(cx)));
        driven.settle();

        assert_eq!(handle.offset().y, px(0.0));

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.open_the_listener(cx)));
        driven.settle();
        hearing_many(&mut driven);
        driven.scroll("listen-microphones", 100_000.0);

        assert!(handle.offset().y < px(0.0));

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.listen_from(Listening::Desktop, cx));
        });
        driven.settle();

        assert_eq!(handle.offset().y, px(0.0));
    }

    #[gpui::test]
    fn the_cover_a_service_sends_is_drawn_for_the_song_it_named(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());
        let mut bytes = Vec::new();

        image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 40, 40, 255]))
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("a picture encodes");

        let listen = driven.read(|root, _| root.listen.clone());

        driven.click("listen");
        driven.cx.update(|_, cx| {
            listen.update(cx, |listen, cx| {
                listen.heard_in_run(
                    Heard {
                        title: "Slow Water".to_owned(),
                        artist: None,
                        album: None,
                        year: None,
                        isrc: None,
                        recording: None,
                        picture: Some(Picture {
                            format: PictureFormat::Png,
                            bytes,
                        }),
                        link: None,
                        by: SourceId::new("shazam").expect("a source name"),
                    },
                    cx,
                );
            });
        });

        driven.until(|root, cx| {
            let listen = root.listen.read(cx);

            matches!(listen.stage(), Stage::Found(found) if found.covers.is_some())
                && listen.heard().iter().all(|found| found.covers.is_some())
        });
    }

    #[gpui::test]
    fn the_earlier_hearings_are_back_at_their_top_once_the_sheet_closes(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let listen = driven.read(|root, _| root.listen.clone());
        let service = SourceId::new("shazam").expect("a source name");

        driven.click("listen");
        driven.cx.update(|_, cx| {
            listen.update(cx, |listen, cx| {
                for at in 0..8 {
                    listen.heard_in_run(
                        Heard {
                            title: format!("Heard song {at}"),
                            artist: Some(format!("Artist {at}")),
                            album: None,
                            year: None,
                            isrc: None,
                            recording: None,
                            picture: None,
                            link: None,
                            by: service.clone(),
                        },
                        cx,
                    );
                }
            });
        });
        driven.settle();

        let titles = |driven: &mut Driven| {
            driven.read(|root, cx| {
                root.listen
                    .read(cx)
                    .heard()
                    .iter()
                    .map(|found| found.heard.title.clone())
                    .collect::<Vec<_>>()
            })
        };
        let expected = titles(&mut driven);

        assert_eq!(expected.len(), 8);

        let handle = driven.scroll_handle_of("listen-earlier-rows");
        let root = driven.root.clone();

        driven.scroll("listen-earlier-rows", 100_000.0);

        assert!(handle.offset().y < px(0.0));

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.close_the_listener(cx)));
        driven.settle();

        assert_eq!(handle.offset().y, px(0.0));
        assert_eq!(titles(&mut driven), expected);

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.open_the_listener(cx)));
        driven.settle();
        driven.bounds_of("listen-earlier-rows");

        assert!(handle.max_offset().y > px(0.0));
        assert_eq!(handle.offset().y, px(0.0));
        assert_eq!(titles(&mut driven), expected);
    }
}
