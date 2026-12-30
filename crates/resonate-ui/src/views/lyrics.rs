use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, Bounds, Canvas, ClickEvent, Context, Div, ElementId, Font, FontWeight,
    HighlightStyle, Hsla, IndentAdjustment, LineFragment, MouseMoveEvent, Pixels, Point, Role,
    ScrollEvent, SharedString, canvas, div, fill, linear_color_stop, linear_gradient, point,
    prelude::*, px, rgb, size,
};
use resonate_engine::{PlayerState, SingAlongRefused, SingAlongState, StreamDigest};
use resonate_library::LyricsAhead;
use resonate_lyrics::{Credits, Detail, Sweep, Voice, Wanted};

use crate::{
    clipboard,
    icons::Icon,
    lyrics::{
        Asked, Heard, Look, Measures, Reading, is_a_file_of_its_own, rising, wanted_from_spotify,
    },
    motion,
    theme::{self, Inks},
    views::{
        focus::by_the_pointer,
        hint::{self, Names},
        kit::{self, Found as _, Reading as _, Side, Tone},
        menu::{self, Menu},
        root::RootView,
        scrollbar::Scrollbars,
        spoken::{Placed, Spoken},
        transport::{Playing, playing_on_spotify},
    },
    words,
};

const BREATH_DOTS: usize = 3;

const DIM_DOT: f32 = 0.22;

const DOT_SWELLS_BY: f32 = 0.23;

const A_VOICE_OF_TWO_SPANS: f32 = 0.84;

const DOWNWARDS: f32 = 180.0;

const UNSUNG_SHARE: f32 = 0.38;

struct Attributed {
    timed: &'static str,
    source: SharedString,
    credit: Option<Credit>,
}

struct Credit {
    shown: SharedString,
    whole: SharedString,
}

struct Line {
    index: usize,
    of: usize,
    sounding: bool,
    text: SharedString,
    voice: Voice,
    two_voices: bool,
    at: Option<Duration>,
    standing: f32,
    lead: f32,
    offset: Pixels,
    width: Pixels,
    breathes: bool,
    breath: Option<Breath>,
    sweep: Option<Sweep>,
    resting: Option<Pixels>,
}

pub(crate) struct Followed {
    position: Duration,
    now: Instant,
    synced: bool,
    moving: bool,
    sounding: bool,
    look: Look,
    following: bool,
    sourced: bool,
    quiet: bool,
    kept_by_file: bool,
}

impl Followed {
    pub(crate) const fn look(&self) -> &Look {
        &self.look
    }

    pub(crate) const fn looks_quietly(&self) -> bool {
        self.quiet
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presented {
    InThePane,
    OnTheStage(Inks),
}

impl Presented {
    fn inks(self) -> Inks {
        match self {
            Self::InThePane => Inks::of_the_theme(),
            Self::OnTheStage(inks) => inks,
        }
    }

    const fn is_on_the_stage(self) -> bool {
        matches!(self, Self::OnTheStage(_))
    }
}

#[derive(Clone, Copy)]
struct Ending {
    standing: f32,
    offset: Pixels,
    width: Pixels,
}

#[derive(Clone, Copy)]
struct Breath {
    through: f32,
    swell: f32,
    opacity: f32,
}

impl RootView {
    pub(crate) fn look_for_lyrics(&mut self, cx: &mut Context<Self>) {
        let (asked, wanted) = match self.zones.read(cx).switcher().spotify_chosen() {
            true => {
                let wanted = self.spotify_wanted_lyrics(cx);
                let asked = wanted.clone().map(Asked::away);

                if !self.lyrics.read(cx).asks_again(asked.as_ref()) {
                    return;
                }

                (asked, wanted)
            }

            false => {
                let model = self.player.read(cx);
                let state = model.state().clone();
                let digest = model.digest();

                let asked = Asked::of(&state, digest.as_deref());

                if !self.lyrics.read(cx).asks_again(asked.as_ref()) {
                    return;
                }

                (asked, self.wanted_lyrics(&state, digest.as_deref(), cx))
            }
        };

        let catalog = self.library.read(cx).catalog();

        self.lyrics.update(cx, |model, cx| {
            model.follow(asked, wanted.clone(), cx);
            model.read_how_far_ahead(wanted, catalog, cx);
        });
    }

    fn nudge_the_lyrics(&mut self, ahead: LyricsAhead, cx: &mut Context<Self>) {
        let Some(wanted) = self
            .lyrics
            .read(cx)
            .looked_for()
            .filter(|wanted| is_a_file_of_its_own(wanted))
            .cloned()
        else {
            return;
        };

        self.lyrics.update(cx, |model, _| model.hold_ahead(ahead));
        self.library.update(cx, |library, cx| {
            library.hold_lyrics_ahead(&wanted, ahead, cx);
        });
        cx.notify();
    }

    fn seek_to_the_words(&mut self, at: Duration, cx: &mut Context<Self>) {
        let ahead = self.lyrics.update(cx, |model, _| {
            model.follow_again();
            model.ahead()
        });

        self.seek_to_moment(ahead.back(at), cx);
    }

    fn spotify_wanted_lyrics(&self, cx: &App) -> Option<Wanted> {
        let shown = self.spotifying(cx).shown();

        wanted_from_spotify(shown.song.as_ref()?, shown.length)
    }

    pub(crate) fn follow_the_words(&mut self, cx: &mut Context<Self>) -> Option<Followed> {
        if self.zones.read(cx).switcher().spotify_chosen() {
            return self.follow_the_words_on_spotify(cx);
        }

        let state = self.player.read(cx).state().clone();
        let current = state.current?;
        let now = Instant::now();
        let heard = Heard::of(&state);

        let heard_at = match heard {
            Some(heard) => self
                .lyrics
                .update(cx, |model, _| model.keep_time(heard, now)),
            None => current.position.to_duration(current.source.rate),
        };
        let position = self.lyrics.read(cx).ahead().read(heard_at);
        let sounding = heard.is_some_and(|heard| heard.playing);

        Some(self.followed_at(position, sounding, now, cx))
    }

    fn follow_the_words_on_spotify(&mut self, cx: &mut Context<Self>) -> Option<Followed> {
        self.spotifying(cx).shown().song.as_ref()?;

        let now = Instant::now();
        let played = self.spotifying(cx).position_at(now);
        let position = self.lyrics.read(cx).ahead().read(played);
        let sounding = self.spotifying(cx).shown().playing;

        Some(self.followed_at(position, sounding, now, cx))
    }

    fn followed_at(
        &mut self,
        position: Duration,
        sounding: bool,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Followed {
        let stilled = cx.reduce_motion();
        let moving = self.lyrics.update(cx, |model, _| {
            model.keep_still(stilled);
            model.follow_the_track(position, now);

            let placing = model.place(now);

            placing || model.is_turning(now)
        });

        let model = self.lyrics.read(cx);

        Followed {
            position,
            now,
            synced: model.is_synced(),
            moving,
            sounding,
            look: model.look().clone(),
            following: model.following(now),
            sourced: model.has_a_source(),
            quiet: model.looks_quietly(now),
            kept_by_file: model.looks_for_a_file(),
        }
    }

    pub(crate) fn lyrics_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.look_for_lyrics(cx);
        self.lyrics
            .update(cx, |model, _| model.fill_its_room(false));

        let Some(followed) = self.follow_the_words(cx) else {
            return kit::empty(
                Icon::Lyrics,
                words::lyrics_pane::nothing_playing(),
                Some(words::lyrics_pane::play_to_follow()),
            );
        };

        let playing = match self.zones.read(cx).switcher().spotify_chosen() {
            true => match self.spotifying(cx).shown().song.as_ref() {
                Some(song) => Rc::new(playing_on_spotify(song)),
                None => return kit::pane().into_any_element(),
            },

            false => {
                let model = self.player.read(cx);
                let state = model.state().clone();
                let digest = model.digest();

                self.playing(&state, digest.as_deref(), cx)
            }
        };
        let heading = self.lyrics_heading(
            &playing,
            &followed.look,
            followed.synced,
            followed.following,
            followed.kept_by_file,
            cx,
        );

        let body = match &followed.look {
            Look::Searching if followed.quiet => quietly(followed.moving),
            Look::Searching => kit::empty(
                Icon::Lyrics,
                words::lyrics_pane::searching(),
                Some(words::lyrics_pane::searching_more()),
            ),
            Look::Nothing | Look::Missing if followed.sourced => kit::empty(
                Icon::Lyrics,
                words::lyrics_pane::missing(),
                followed
                    .kept_by_file
                    .then_some(words::lyrics_pane::sidecar_hint()),
            ),
            Look::Nothing | Look::Missing => kit::empty(
                Icon::Lyrics,
                words::lyrics_pane::unsourced(),
                Some(words::lyrics_pane::unsourced_more()),
            ),
            Look::Refused => kit::trouble(
                Icon::Lyrics,
                words::lyrics_pane::refused(),
                Some(words::lyrics_pane::refused_more()),
            ),
            Look::Found(_) => self.lyric_sheet(&followed, Presented::InThePane, cx),
        };

        kit::pane().child(heading).child(body).into_any_element()
    }

    pub(crate) fn lyric_sheet(
        &self,
        followed: &Followed,
        presented: Presented,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.lyric_lines(
            followed.position,
            followed.now,
            followed.synced,
            followed.moving || (followed.synced && followed.sounding),
            presented,
            cx,
        )
    }

    fn lyrics_heading(
        &self,
        playing: &Playing,
        look: &Look,
        synced: bool,
        following: bool,
        kept_by_file: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let chosen = self.lyrics.read(cx).reading();
        let ahead = self.lyrics.read(cx).ahead();
        let sung = self.player.read(cx).state().sing_along;

        kit::heading().child(
            kit::heading_row()
                .child(self.playing_heading("lyrics-title", "lyrics-artist", playing, cx))
                .child(
                    kit::actions()
                        .child(self.sing_along_switch(sung, cx))
                        .when(synced && !following, |actions| {
                            actions.child(self.in_the_pane_ring(
                                kit::button(
                                    "follow-lyrics",
                                    Some(Icon::Lyrics),
                                    words::lyrics_pane::follow(),
                                    words::lyrics_pane::follow_hint(),
                                    Tone::Outlined,
                                ),
                                |this, _, cx| {
                                    this.lyrics.update(cx, |model, _| model.follow_again());
                                    cx.notify();
                                },
                                cx,
                            ))
                        })
                        .when(synced, |actions| {
                            actions.child(
                                kit::segmented().children(
                                    Reading::ALL
                                        .into_iter()
                                        .enumerate()
                                        .map(|(index, reading)| {
                                            self.in_the_pane_ring(
                                                kit::segment(
                                                    ("lyric-reading", index),
                                                    reading.label(),
                                                    reading == chosen,
                                                )
                                                .names(reading.about()),
                                                move |this, _, cx| {
                                                    this.lyrics.update(cx, |model, _| {
                                                        model.read_as(reading)
                                                    });
                                                    cx.notify();
                                                },
                                                cx,
                                            )
                                        }),
                                ),
                            )
                        })
                        .when(synced && kept_by_file, |actions| {
                            actions
                                .child(self.lyric_timing(ahead, cx))
                                .child(hint::explains(
                                    "lyric-press",
                                    words::lyrics_pane::press_hint(),
                                ))
                        })
                        .when_some(attribution(look), |actions, attributed| {
                            actions
                                .child(kit::badge(attributed.timed, theme::muted()))
                                .child(kit::figure(attributed.source))
                                .when_some(attributed.credit, |actions, credit| {
                                    actions.child(
                                        kit::figure(credit.shown)
                                            .id("lyric-credit")
                                            .names(credit.whole),
                                    )
                                })
                        }),
                ),
        )
    }

    fn sing_along_switch(&self, sung: SingAlongState, cx: &mut Context<Self>) -> AnyElement {
        let on = sung.chosen;
        let refusal = sung.refused.map(refused_because);

        let hint = match (refusal, on) {
            (Some(why), _) => why,
            (None, true) => words::lyrics_pane::sing_along_on_hint(),
            (None, false) => words::lyrics_pane::sing_along_off_hint(),
        };

        let id = ElementId::from("sing-along");

        let control = div()
            .id(id.clone())
            .found_as(&id)
            .named_as(Role::Switch, words::lyrics_pane::sing_along(), hint)
            .thrown(on)
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(theme::button_height()))
            .px_2()
            .rounded_md()
            .text_size(px(theme::text_sm()))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .text_color(rgb(theme::muted()))
            .child(words::lyrics_pane::sing_along())
            .child(kit::switch("sing-along-track", on))
            .names(hint);

        match refusal {
            Some(why) => div()
                .flex_in_reading_order()
                .flex_none()
                .items_center()
                .gap_2()
                .child(
                    control
                        .opacity(kit::GREYED)
                        .cursor_default()
                        .greyed_for_a_reader(),
                )
                .child(
                    kit::figure(why)
                        .id("sing-along-refused")
                        .found_as(&ElementId::from("sing-along-refused")),
                )
                .into_any_element(),
            None => self
                .in_the_pane_ring(
                    control.cursor_pointer().hover(|control| {
                        control
                            .bg(rgb(theme::hover()))
                            .text_color(rgb(theme::text()))
                    }),
                    move |this, _, cx| this.set_sing_along(!on, cx),
                    cx,
                )
                .into_any_element(),
        }
    }

    fn lyric_timing(&self, ahead: LyricsAhead, cx: &mut Context<Self>) -> Div {
        let reading = match ahead.is_zero() {
            true => kit::stepper_reading(said_ahead(ahead))
                .text_color(rgb(theme::faint()))
                .into_any_element(),
            false => self
                .in_the_pane_ring(
                    kit::stepper_reading_put_back(
                        "lyrics-ahead",
                        said_ahead(ahead),
                        words::lyrics_pane::put_back_hint(),
                    ),
                    |this, _, cx| {
                        this.nudge_the_lyrics(LyricsAhead::ZERO, cx);
                    },
                    cx,
                )
                .into_any_element(),
        };

        kit::stepper()
            .child(self.in_the_pane_ring(
                kit::step(
                    "lyrics-earlier",
                    Icon::Minus,
                    words::lyrics_pane::earlier_hint(),
                ),
                move |this, _, cx| {
                    this.nudge_the_lyrics(ahead.earlier(), cx);
                },
                cx,
            ))
            .child(reading)
            .child(self.in_the_pane_ring(
                kit::step("lyrics-later", Icon::Plus, words::lyrics_pane::later_hint()),
                move |this, _, cx| {
                    this.nudge_the_lyrics(ahead.later(), cx);
                },
                cx,
            ))
    }

    fn lyric_lines(
        &self,
        position: Duration,
        now: Instant,
        synced: bool,
        moving: bool,
        presented: Presented,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (scroll, edge, measures, shown, drawn, ending, moved_by_hand) = {
            let model = self.lyrics.read(cx);
            let text = model.text();
            let moments = model.moments();
            let voices = model.voices();
            let breathes = model.breathes();
            let has_two_voices = model.has_two_voices();
            let waiting = model.waiting_at(position);
            let in_play = model.in_play(position);
            let swell = model.breath(now);
            let width = model.column_width();

            let drawn: Vec<Line> = (0..text.len())
                .map(|index| {
                    let breath = model.breath_at(waiting, index, now).map(|breath| Breath {
                        through: breath.through,
                        swell,
                        opacity: breath.opacity,
                    });
                    let standing = model.standing(index, now);

                    Line {
                        index,
                        of: text.len(),
                        sounding: in_play.contains(&Some(index)),
                        text: text[index].clone(),
                        voice: voices[index],
                        two_voices: has_two_voices,
                        at: synced
                            .then(|| moments.get(index).copied().flatten())
                            .flatten(),
                        standing: breath
                            .map_or(standing, |breath| rising(standing, breath.through)),
                        lead: model.lead(index, now),
                        offset: model.inset(index, now),
                        width,
                        breathes: breathes.get(index).copied().unwrap_or(false),
                        breath,
                        sweep: in_play
                            .contains(&Some(index))
                            .then(|| model.sweep(index, position))
                            .flatten(),
                        resting: model.resting_height(index),
                    }
                })
                .collect();

            let ending = synced.then(|| {
                let end = model.end_of_the_sheet();
                Ending {
                    standing: model.standing(end, now),
                    offset: model.inset(end, now),
                    width,
                }
            });
            let shown = if model.is_placed() {
                model.arrival(now)
            } else {
                0.0
            };

            (
                model.scroll().clone(),
                model.edge(),
                model.measures(),
                shown,
                drawn,
                ending,
                model.moved_by_hand_lately(now),
            )
        };

        let sweeping = drawn.iter().any(|line| {
            line.sweep
                .as_ref()
                .is_some_and(|sweep| sweep.singing.is_some())
        });
        let lines: Vec<AnyElement> = drawn
            .into_iter()
            .map(|line| self.lyric(line, measures, presented, cx))
            .collect();

        let column = div()
            .id("lyric-sheet")
            .debug_selector(|| "lyric-sheet".to_owned())
            .named_as(Role::List, words::lyrics_pane::the_lyrics(), "")
            .track_scroll(&scroll)
            .overflow_y_scroll()
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, cx| {
                this.lyrics
                    .update(cx, |model, _| model.led_by_hand(Instant::now()));
                cx.notify();
            }))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .items_center()
            .gap(measures.spacing)
            .px(measures.gutter)
            .when(synced, |sheet| sheet.pt(edge))
            .when(!synced, |sheet| sheet.py(measures.margin))
            .children(lines)
            .when_some(ending, |sheet, ending| {
                sheet.child(end_of_the_words(ending, measures, presented))
            })
            .when(synced, |sheet| sheet.child(reaches_the_middle(edge)));

        div()
            .id("lyric-body")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .opacity(shown)
            .child(column)
            .child(Scrollbars::of(cx).vertical_while("lyrics-scrollbar", scroll, moved_by_hand))
            .when(presented == Presented::InThePane, |body| {
                body.child(dissolving(true, measures))
                    .child(dissolving(false, measures))
            })
            .child(self.follows_the_pointer(cx))
            .child(asks_for_a_frame(moving || sweeping))
            .into_any_element()
    }

    fn follows_the_pointer(&self, cx: &mut Context<Self>) -> Canvas<()> {
        let watching = cx.entity();

        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let moved = watching.clone();

                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    let at = event.position;

                    moved.update(cx, |this, cx| {
                        let near = this.lyrics.read(cx).opened_by(at);

                        if this.lyrics.update(cx, |model, _| model.open_out(near)) {
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .size(px(0.0))
    }

    fn lyric(
        &self,
        line: Line,
        measures: Measures,
        presented: Presented,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(height) = line.resting {
            return div()
                .id(("lyric", line.index))
                .listed_as(|| line.text.clone())
                .placed(Placed {
                    at: line.index,
                    of: line.of,
                })
                .flex_none()
                .w(line.width)
                .h(height)
                .into_any_element();
        }

        let second = line.voice == Voice::Two;
        let reads_from_a_side = line.two_voices || presented.is_on_the_stage();

        let voiced_on = reads_from_a_side.then(|| {
            let first = Side::reading_from(&line.text);

            if second { first.across() } else { first }
        });
        let inks = presented.inks();
        let row = div()
            .flex()
            .flex_col()
            .w(line.width)
            .flex_none()
            .when_some(voiced_on, kit::Reading::items_on)
            .when(!reads_from_a_side, |row| row.items_center());

        if line.text.is_empty() {
            return row.h(measures.pause).into_any_element();
        }

        let carried = div()
            .relative()
            .top(line.offset)
            .w_full()
            .flex()
            .flex_col()
            .when(line.breathes, |carried| {
                carried.child(breath_room(line.breath, voiced_on, measures))
            })
            .child(self.brings_into_view_when_reached(line.index, cx));

        let words = line.text.clone();
        let placed = Placed {
            at: line.index,
            of: line.of,
        };
        let inside = (line.width - measures.pad * 2.0).max(px(0.0));
        let share = if line.two_voices {
            A_VOICE_OF_TWO_SPANS
        } else {
            1.0
        };

        let shown = kept_with_its_marks(
            &line.text,
            theme::ui(FontWeight::BOLD),
            measures.words,
            inside * share,
            cx,
        );
        let drawn = div()
            .w_full()
            .flex()
            .flex_col()
            .when_some(voiced_on, kit::Reading::items_on)
            .when(!reads_from_a_side, |line| line.items_center())
            .gap(measures.padding)
            .px(measures.pad)
            .py(measures.padding)
            .rounded_xl()
            .opacity(line.standing)
            .child(
                div()
                    .w(inside * share)
                    .when_some(voiced_on, kit::Reading::text_on)
                    .when(!reads_from_a_side, |words| words.text_center())
                    .text_size(measures.words)
                    .line_height(measures.leading)
                    .font_weight(FontWeight::BOLD)
                    .map(|words| {
                        let lit = if second { theme::accent() } else { inks.loud };
                        let sung = motion::blended(inks.quiet, lit, line.lead);
                        match line.sweep {
                            Some(sweep) => {
                                let waiting =
                                    motion::blended(theme::background(), lit, UNSUNG_SHARE);
                                let unsung = motion::blended(inks.quiet, waiting, line.lead);
                                words
                                    .text_color(rgb(unsung))
                                    .child(swept(shown, &sweep, unsung, sung))
                            }

                            None => words.text_color(rgb(sung)).child(kit::paragraph(shown)),
                        }
                    }),
            );

        let Some(at) = line.at else {
            let offered = words.clone();
            let lit = self.in_the_pane_ring_for_keys_at(
                drawn
                    .id(("lyric", line.index))
                    .listed_as(|| words.clone())
                    .placed(placed)
                    .chosen(line.sounding),
                move |this, where_at, cx| {
                    let menu = this.copies_a_lyric(where_at, &offered, cx);

                    this.open_a_menu(menu, cx);
                },
                cx,
            );

            return row
                .child(carried.child(menu::opens_a_menu(
                    lit,
                    move |this, where_at, cx| this.copies_a_lyric(where_at, &words, cx),
                    cx,
                )))
                .into_any_element();
        };

        let offer = move |this: &RootView,
                          where_at: Point<Pixels>,
                          words: &SharedString,
                          cx: &Context<RootView>| {
            this.copies_a_lyric(where_at, words, cx).apart().does(
                Icon::Lyrics,
                words::lyrics_pane::seek_to_it(),
                move |this, _, cx| this.seek_to_the_words(at, cx),
            )
        };
        let offered = words.clone();

        let lit = self.in_the_pane_ring_for_keys_at(
            drawn
                .id(("lyric", line.index))
                .listed_as(|| words.clone())
                .placed(placed)
                .chosen(line.sounding)
                .debug_selector(move || format!("lyric-{}", line.index))
                .cursor_pointer()
                .hover(|line| line.bg(theme::tinted(inks.loud, 0x0e)))
                .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                    if by_the_pointer(click) {
                        this.seek_to_the_words(at, cx);
                    }
                })),
            move |this, where_at, cx| {
                let menu = offer(this, where_at, &offered, cx);

                this.open_a_menu(menu, cx);
            },
            cx,
        );
        let sung = menu::opens_a_menu(
            lit,
            move |this, where_at, cx| offer(this, where_at, &words, cx),
            cx,
        );

        row.child(carried.child(sung)).into_any_element()
    }

    fn brings_into_view_when_reached(&self, index: usize, cx: &App) -> Canvas<()> {
        let handle = self
            .controls
            .at(ElementId::from(("lyric", index)).to_string(), cx);
        let lyrics = self.lyrics.clone();

        canvas(
            move |_, window, cx| {
                if !handle.is_focused(window) {
                    lyrics.update(cx, |model, _| model.left(index));
                    return;
                }

                let moved = lyrics.update(cx, |model, _| model.reached(index, Instant::now()));

                if moved {
                    window.refresh();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn copies_a_lyric(&self, at: Point<Pixels>, line: &SharedString, cx: &Context<Self>) -> Menu {
        let words = line.to_string();
        let whole = self
            .lyrics
            .read(cx)
            .text()
            .iter()
            .map(SharedString::to_string)
            .collect::<Vec<String>>()
            .join("\n");

        Menu::at(at)
            .when_some(
                (!words.trim().is_empty()).then_some(words),
                |menu, words| {
                    menu.does(
                        Icon::Export,
                        words::lyrics_pane::copy_line(),
                        move |_, _, cx| {
                            clipboard::copy(words.clone(), cx);
                        },
                    )
                },
            )
            .does(
                Icon::Export,
                words::lyrics_pane::copy_sheet(),
                move |_, _, cx| {
                    clipboard::copy(whole.clone(), cx);
                },
            )
    }

    fn wanted_lyrics(
        &self,
        state: &PlayerState,
        digest: Option<&StreamDigest>,
        cx: &mut Context<Self>,
    ) -> Option<Wanted> {
        let current = state.current?;
        let item = self.queued_row(state, cx)?;
        let current_digest = digest.filter(|digest| digest.track == current.id);
        let tags = current_digest.map(|digest| &digest.info.tags);
        let file_artist = tags.and_then(|tags| tags.album_artist.clone());

        let file_duration = current_digest
            .and_then(|digest| digest.info.whole_file)
            .map(|whole| whole.to_duration(current.source.rate));
        let title = tags.and_then(|tags| tags.title.clone());
        let artist = tags.and_then(|tags| tags.artist.clone());
        let album = tags.and_then(|tags| tags.album.clone());
        let carried = tags.and_then(|tags| tags.lyrics.clone());
        let (scanned, scanned_album) = self.library.update(cx, |library, _| {
            let scanned = library.track_of(&item);
            let album = scanned
                .as_ref()
                .and_then(|track| track.album_id)
                .and_then(|album| library.album_title(album));
            (scanned, album)
        });
        let scanned_duration = scanned.as_ref().and_then(|track| {
            track
                .duration
                .map(|duration| duration.to_duration(track.spec.rate))
        });

        Some(Wanted {
            location: item.location.clone(),
            span: item.span,
            rate: Some(current.source.rate),
            title: title.or_else(|| scanned.as_ref().map(|track| track.title.clone())),
            artist: artist.or_else(|| scanned.as_ref().and_then(|track| track.artist.clone())),
            album: album.or(scanned_album),
            duration: current
                .duration
                .map(|duration| duration.to_duration(current.source.rate))
                .or(scanned_duration),
            file_artist,
            file_duration,
            carried,
        })
    }
}

fn kept_with_its_marks(
    text: &SharedString,
    font: Font,
    size: Pixels,
    width: Pixels,
    cx: &App,
) -> SharedString {
    if !text.contains(|mark: char| !mark.is_alphanumeric() && mark != ' ') {
        return text.clone();
    }

    let mut wrapper = cx.text_system().line_wrapper(font, size);

    let mended = mended(text, |segment| {
        wrapper
            .wrap_line(
                &[LineFragment::text(segment)],
                width,
                IndentAdjustment::NoIndent,
            )
            .map(|boundary| boundary.ix)
            .collect()
    });

    SharedString::from(mended)
}

fn mended(text: &str, mut breaking_at: impl FnMut(&str) -> Vec<usize>) -> String {
    let mut mended = text.to_owned();
    let mut from = 0;

    while from <= mended.len() {
        let end = mended[from..]
            .find('\n')
            .map_or(mended.len(), |at| from + at);
        let segment = &mended[from..end];
        let space = breaking_at(segment)
            .into_iter()
            .find(|at| leaves_a_mark_alone(segment, *at))
            .and_then(|at| segment[..at].rfind(' '));
        match space {
            Some(space) => mended.replace_range(from + space..from + space + 1, "\n"),
            None => from = end + 1,
        }
    }

    mended
}

fn leaves_a_mark_alone(segment: &str, at: usize) -> bool {
    let (before, after) = segment.split_at(at);
    let rest = after.split(' ').next().unwrap_or_default();

    before.chars().next_back().is_some_and(|last| last != ' ')
        && !rest.is_empty()
        && !rest.chars().any(char::is_alphanumeric)
}

fn swept(text: SharedString, sweep: &Sweep, unsung: u32, sung: u32) -> AnyElement {
    let coloured = |colour: u32| HighlightStyle {
        color: Some(rgb(colour).into()),
        ..HighlightStyle::default()
    };
    let wiped = sweep.wiped(&text);
    let mut runs = Vec::with_capacity(2);

    if wiped.sung_to > 0 {
        runs.push((0..wiped.sung_to, coloured(sung)));
    }

    if let Some(blending) = wiped.blending {
        runs.push((
            blending.letter,
            coloured(motion::blended(unsung, sung, blending.share)),
        ));
    }

    kit::highlighted(text, runs)
}

fn attribution(look: &Look) -> Option<Attributed> {
    let Look::Found(lyrics) = look else {
        return None;
    };
    let timed = match lyrics.detail() {
        Detail::Words => words::lyrics_pane::word_synced(),
        Detail::Lines => words::lyrics_pane::synced(),
        Detail::Unsynced => words::lyrics_pane::unsynced(),
    };

    Some(Attributed {
        timed,
        source: SharedString::from(lyrics.source().to_string()),
        credit: credited(lyrics.credits()),
    })
}

fn credited(credits: &Credits) -> Option<Credit> {
    let laid_down = laid_down_with(credits);
    let shown = credits
        .sheet_by
        .as_deref()
        .or(credits.words_by.as_deref())
        .map(str::to_owned)
        .or_else(|| laid_down.clone())
        .map(words::lyrics_pane::by)?;
    let whole: Vec<String> = [
        credits
            .words_by
            .as_deref()
            .map(words::lyrics_pane::words_by),
        credits
            .sheet_by
            .as_deref()
            .map(words::lyrics_pane::sheet_by),
        laid_down.map(words::lyrics_pane::laid_down_with),
        credits
            .album
            .as_deref()
            .map(words::lyrics_pane::from_the_record),
    ]
    .into_iter()
    .flatten()
    .collect();

    Some(Credit {
        shown: shown.into(),
        whole: whole.join(" ").into(),
    })
}

fn laid_down_with(credits: &Credits) -> Option<String> {
    let editor = credits.editor.as_deref()?;

    Some(match credits.version.as_deref() {
        Some(version) => format!("{editor} {version}"),
        None => editor.to_owned(),
    })
}

fn reaches_the_middle(edge: Pixels) -> Div {
    div().flex_none().w_full().h(edge)
}

fn end_of_the_words(ending: Ending, measures: Measures, presented: Presented) -> Div {
    let inks = presented.inks();
    let rule = || div().h(px(1.0)).w(measures.end_rule).bg(rgb(inks.faint));

    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(ending.width)
        .map(|end| {
            if presented.is_on_the_stage() {
                end.items_on(Side::start()).px(measures.pad)
            } else {
                end.items_center()
            }
        })
        .child(
            div()
                .relative()
                .top(ending.offset)
                .flex_in_reading_order()
                .items_center()
                .justify_center()
                .gap(measures.end_gap)
                .py(measures.end_padding)
                .opacity(ending.standing)
                .child(rule())
                .child(
                    div()
                        .text_size(measures.label_words)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(inks.quiet))
                        .child(kit::paragraph(words::lyrics_pane::end_of_lyrics())),
                )
                .child(rule()),
        )
}

fn breather(breath: Breath, measures: Measures) -> Div {
    let at_rest = f32::from(measures.dot);
    let swells_by = at_rest * DOT_SWELLS_BY;

    let widest = at_rest + swells_by;
    let apart = widest + f32::from(measures.dot_gap);
    #[expect(clippy::cast_precision_loss, reason = "three dots fit an f32 exactly")]
    let dots = BREATH_DOTS as f32;
    let accent = Hsla::from(rgb(theme::accent()));

    let swelling = canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let middle = bounds.center();

            for dot in 0..BREATH_DOTS {
                #[expect(clippy::cast_precision_loss, reason = "three dots fit an f32 exactly")]
                let dot = dot as f32;
                let lit = breath.through.mul_add(dots, -dot).clamp(0.0, 1.0);
                let side = px((swells_by * breath.swell).mul_add(lit.mul_add(0.5, 0.5), at_rest));
                let centre = point(middle.x + px(apart * (dot - (dots - 1.0) / 2.0)), middle.y);
                let shade = accent.opacity((1.0 - DIM_DOT).mul_add(lit, DIM_DOT));

                window.paint_quad(
                    fill(Bounds::centered_at(centre, size(side, side)), shade)
                        .corner_radii(side / 2.0),
                );
            }
        },
    )
    .w(px(apart.mul_add(dots - 1.0, widest)))
    .h(px(widest));

    div().opacity(breath.opacity).child(swelling)
}

fn breath_room(breath: Option<Breath>, voiced_on: Option<Side>, measures: Measures) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(measures.breath)
        .px(measures.pad)
        .when_some(voiced_on, kit::Reading::justify_on)
        .when(voiced_on.is_none(), |room| room.justify_center())
        .when_some(breath, |room, breath| {
            room.child(breather(breath, measures))
        })
}

fn dissolving(from_the_top: bool, measures: Measures) -> Div {
    let ground = theme::background();
    let (near, far) = if from_the_top {
        (theme::tinted(ground, 0xff), theme::tinted(ground, 0x00))
    } else {
        (theme::tinted(ground, 0x00), theme::tinted(ground, 0xff))
    };

    let edge = div()
        .absolute()
        .left_0()
        .right_0()
        .h(measures.dissolve)
        .bg(linear_gradient(
            DOWNWARDS,
            linear_color_stop(near, 0.0),
            linear_color_stop(far, 1.0),
        ));

    if from_the_top {
        edge.top_0()
    } else {
        edge.bottom_0()
    }
}

fn asks_for_a_frame(moving: bool) -> Canvas<()> {
    canvas(
        move |_, window, _| {
            if moving {
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size(px(0.0))
}

fn quietly(moving: bool) -> AnyElement {
    div()
        .flex_1()
        .child(asks_for_a_frame(moving))
        .into_any_element()
}

const MILLIS_PER_SECOND: f64 = 1_000.0;

fn refused_because(refused: SingAlongRefused) -> &'static str {
    match refused {
        SingAlongRefused::MonoSource => words::lyrics_pane::sing_along_mono(),
        SingAlongRefused::SurroundSource => words::lyrics_pane::sing_along_surround(),
        SingAlongRefused::OutputNotStereo => words::lyrics_pane::sing_along_not_stereo(),
        SingAlongRefused::ReachesTheDeviceUntouched => words::lyrics_pane::sing_along_untouched(),
    }
}

fn said_ahead(ahead: LyricsAhead) -> String {
    let seconds = f64::from(ahead.millis()) / MILLIS_PER_SECOND;
    let sign = match ahead.millis() {
        0 => "",
        sooner if sooner > 0 => "−",
        _ => "+",
    };
    words::lyrics_pane::SecondsAhead {
        seconds: format!("{:.1}", seconds.abs()),
        sign,
    }
    .said()
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use gpui::TestAppContext;
    use resonate_core::MediaLocation;
    use resonate_library::Library;

    use super::*;
    use crate::{
        Pane,
        driven::{Driven, Folder},
    };

    fn sung(
        cx: &mut TestAppContext,
        folder: &Folder,
        held: LyricsAhead,
    ) -> (Driven, Arc<Library>, MediaLocation) {
        let track = folder.tone("one.wav", 5);

        fs::write(
            folder.path().join("one.lrc"),
            "[00:00.50]first words\n[00:03.00]second words\n",
        )
        .expect("a sidecar beside the track");

        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, folder);

        let location = MediaLocation::local(&track);

        library
            .hold_lyrics_ahead(&location, None, held)
            .expect("the catalog keeps how far the words run ahead");

        let mut driven = Driven::singing(cx, Arc::clone(&library), folder);

        driven.play(&[track]);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Lyrics, cx);
        });
        driven.until(|root, cx| root.lyrics.read(cx).text().len() == 2);

        (driven, library, location)
    }

    fn ahead_of(driven: &mut Driven) -> LyricsAhead {
        driven.read(|root, cx| root.lyrics.read(cx).ahead())
    }

    fn kept_until(
        driven: &mut Driven,
        library: &Library,
        location: &MediaLocation,
        ahead: LyricsAhead,
    ) {
        driven.until(|_, _| library.lyrics_ahead(location, None).ok() == Some(ahead));
    }

    #[gpui::test]
    fn the_steps_move_the_words_later_and_earlier_and_the_catalog_keeps_how_far(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, library, location) = sung(cx, &folder, LyricsAhead::ZERO);

        driven.until_drawn("lyrics-later");

        assert_eq!(ahead_of(&mut driven), LyricsAhead::ZERO);
        assert!(driven.cx.debug_bounds("lyrics-ahead").is_none());

        driven.click("lyrics-later");
        driven.click("lyrics-later");

        let twice = LyricsAhead::ZERO.later().later();

        driven.until(|root, cx| root.lyrics.read(cx).ahead() == twice);
        kept_until(&mut driven, &library, &location, twice);
        driven.until_drawn("lyrics-ahead");

        driven.click("lyrics-earlier");
        driven.until(|root, cx| root.lyrics.read(cx).ahead() == LyricsAhead::ZERO.later());
        kept_until(&mut driven, &library, &location, LyricsAhead::ZERO.later());

        driven.click("lyrics-ahead");
        driven.until(|root, cx| root.lyrics.read(cx).ahead().is_zero());
        kept_until(&mut driven, &library, &location, LyricsAhead::ZERO);

        assert!(driven.cx.debug_bounds("lyrics-ahead").is_none());
    }

    #[gpui::test]
    fn how_far_the_words_were_moved_for_a_song_is_read_back_as_it_plays(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let held = LyricsAhead::of_millis(400).expect("within reach");

        let (mut driven, _, _) = sung(cx, &folder, held);

        driven.until(|root, cx| root.lyrics.read(cx).ahead() == held);
        driven.until_drawn("lyrics-ahead");

        assert_eq!(ahead_of(&mut driven), held);
    }

    #[gpui::test]
    fn asking_again_for_the_same_song_keeps_a_nudge_and_a_different_song_starts_from_none(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, library, _) = sung(cx, &folder, LyricsAhead::ZERO);
        let twice = LyricsAhead::ZERO.later().later();
        let wanted = driven
            .read(|root, cx| root.lyrics.read(cx).looked_for().cloned())
            .expect("the song being sung is looked for");
        let retagged = Wanted {
            title: Some("Retagged".to_owned()),
            ..wanted.clone()
        };
        let elsewhere = Wanted::for_media(MediaLocation::local(folder.path().join("two.wav")));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.lyrics.update(cx, |model, cx| {
                model.hold_ahead(twice);
                model.read_how_far_ahead(Some(retagged), Arc::clone(&library), cx);
            });
        });

        let straight_after = ahead_of(&mut driven);

        driven.settle();

        let settled = ahead_of(&mut driven);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.lyrics.update(cx, |model, cx| {
                model.read_how_far_ahead(Some(elsewhere), Arc::clone(&library), cx);
            });
        });

        let other_song = ahead_of(&mut driven);

        assert_eq!(straight_after, twice);
        assert_eq!(settled, twice);
        assert_eq!(other_song, LyricsAhead::ZERO);
    }

    #[gpui::test]
    fn the_lyrics_pane_reads_the_sheet_beside_the_song_and_draws_each_line(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, _, _) = sung(cx, &folder, LyricsAhead::ZERO);

        driven.until_drawn("lyric-0");
        driven.until_drawn("lyric-1");

        assert!(driven.read(|root, cx| root.lyrics.read(cx).is_synced()));
        assert!(driven.cx.debug_bounds("lyric-reading-0").is_some());
        assert!(driven.cx.debug_bounds("lyric-reading-1").is_some());

        driven.click("lyric-reading-1");

        assert_eq!(
            driven.read(|root, cx| root.lyrics.read(cx).reading()),
            crate::lyrics::Reading::Whole
        );
    }

    #[test]
    fn how_far_the_words_are_moved_is_said_in_tenths_of_a_second_minus_for_sooner() {
        let ahead = |millis| LyricsAhead::of_millis(millis).expect("within reach");

        assert_eq!(said_ahead(ahead(300)), "−0.3 s");
        assert_eq!(said_ahead(ahead(-1_200)), "+1.2 s");
        assert_eq!(said_ahead(LyricsAhead::ZERO.earlier()), "−0.1 s");
        assert_eq!(said_ahead(LyricsAhead::ZERO.later()), "+0.1 s");
        assert_eq!(said_ahead(LyricsAhead::ZERO), "0.0 s");
    }

    fn crediting(credits: Credits) -> Option<Credit> {
        credited(&credits)
    }

    #[test]
    fn a_sheet_crediting_nobody_and_nothing_draws_no_credit_at_all() {
        assert!(crediting(Credits::default()).is_none());
        assert!(
            crediting(Credits {
                album: Some("Low Tide".to_owned()),
                ..Credits::default()
            })
            .is_none()
        );
    }

    #[test]
    fn whoever_laid_the_sheet_down_is_what_the_row_draws_and_the_rest_is_behind_the_pointer() {
        let credit = crediting(Credits {
            album: Some("Low Tide".to_owned()),
            words_by: Some("Third Band".to_owned()),
            sheet_by: Some("a stranger".to_owned()),
            editor: Some("LRCGET".to_owned()),
            version: Some("0.5".to_owned()),
        })
        .expect("a sheet that credits itself");

        assert_eq!(credit.shown, "by a stranger");
        assert_eq!(
            credit.whole,
            "Words by Third Band. Sheet by a stranger. Laid down with LRCGET 0.5. From Low Tide."
        );
    }

    #[test]
    fn the_author_of_the_words_stands_in_where_nobody_signed_the_sheet() {
        let credit = crediting(Credits {
            words_by: Some("Third Band".to_owned()),
            ..Credits::default()
        })
        .expect("a sheet that credits itself");

        assert_eq!(credit.shown, "by Third Band");
        assert_eq!(credit.whole, "Words by Third Band.");
    }

    #[test]
    fn the_editor_stands_in_where_nobody_is_named_at_all() {
        let credit = crediting(Credits {
            editor: Some("LRCGET".to_owned()),
            ..Credits::default()
        })
        .expect("a sheet that names its editor");

        assert_eq!(credit.shown, "by LRCGET");
        assert_eq!(credit.whole, "Laid down with LRCGET.");
    }

    #[test]
    fn a_version_with_no_editor_behind_it_names_nothing() {
        assert!(
            crediting(Credits {
                version: Some("0.5".to_owned()),
                ..Credits::default()
            })
            .is_none()
        );
    }

    fn breaking_before_the_last_letter(segment: &str) -> Vec<usize> {
        if segment.len() > 12 {
            vec![segment.len() - 1]
        } else {
            Vec::new()
        }
    }

    #[test]
    fn a_closing_quote_never_wraps_alone() {
        let text = "she said \"hello world\"";

        assert_eq!(
            mended(text, breaking_before_the_last_letter),
            "she said \"hello\nworld\""
        );
    }

    #[test]
    fn a_wrap_between_words_is_left_alone() {
        let text = "she said hello world";

        assert_eq!(mended(text, |_| vec![9]), text);
    }

    #[test]
    fn a_wrap_inside_a_run_of_letters_is_left_alone() {
        let text = "你好世界你好世界你好世界";
        let wraps_in_the_middle = |segment: &str| {
            if segment.len() > 12 {
                vec![12]
            } else {
                Vec::new()
            }
        };

        assert_eq!(mended(text, wraps_in_the_middle), text);
    }

    #[test]
    fn a_mark_with_no_space_before_it_stays_put() {
        let text = "\"unbroken\"";

        assert_eq!(mended(text, |segment| vec![segment.len() - 1]), text);
    }

    #[test]
    fn the_text_keeps_its_length_so_a_sweep_keeps_its_letters() {
        let text = "say \"one two three\" again";
        let mended = mended(text, |segment| {
            if segment.len() > 14 {
                vec![segment.len() - 1]
            } else {
                Vec::new()
            }
        });

        assert_eq!(mended.len(), text.len());
    }

    #[cfg(not(target_os = "macos"))]
    mod drawn_text {
        use gpui::{Hsla, TextAlign};
        use resonate_lyrics::Singing;

        use super::*;
        use crate::views::kit::drawn::{self, Drawn};

        const SUNG_ON: u32 = 0x00ff_ffff;

        const UNSUNG_ON: u32 = 0x0040_4040;

        const SWEPT_LINE: &str = "הלכתי לאט לאט אל הים הכחול ושרתי שיר ישן בלילה";

        fn sung_in_a_box(
            cx: &mut TestAppContext,
            draw: impl Fn() -> AnyElement + 'static,
        ) -> Drawn {
            drawn::in_a_box(cx, px(160.0), move || {
                div()
                    .text_center()
                    .text_size(px(20.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(UNSUNG_ON))
                    .child(draw())
                    .into_any_element()
            });
            drawn::last(SWEPT_LINE).expect("the line was drawn")
        }

        #[gpui::test]
        fn a_hebrew_line_being_swept_breaks_as_unswept_with_its_sung_letters_lit_on_the_right(
            cx: &mut TestAppContext,
        ) {
            let word = SWEPT_LINE.find("הכחול").expect("the word is there");
            let sweep = Sweep {
                sung: word,
                singing: Some(Singing {
                    word: word..word + "הכחול ".len(),
                    through: 0.5,
                }),
            };
            let wiped = sweep.wiped(SWEPT_LINE);
            let blending = wiped.blending.clone().expect("a letter is part sung");
            let blended = Hsla::from(rgb(motion::blended(UNSUNG_ON, SUNG_ON, blending.share)));
            let mut shaped = drawn::shaped_as_on_screen(cx);

            let swept_drawn = sung_in_a_box(&mut shaped, move || {
                swept(
                    SharedString::new_static(SWEPT_LINE),
                    &sweep,
                    UNSUNG_ON,
                    SUNG_ON,
                )
            });
            let unswept = sung_in_a_box(&mut shaped, || kit::paragraph(SWEPT_LINE));

            let broken = |drawn: &Drawn| {
                drawn
                    .lines
                    .iter()
                    .map(|line| line.source.bytes.clone())
                    .collect::<Vec<_>>()
            };
            let letters = SWEPT_LINE
                .char_indices()
                .filter(|(_, letter)| !letter.is_whitespace())
                .map(|(at, _)| at)
                .collect::<Vec<_>>();
            let colour_at = |at: usize| {
                swept_drawn
                    .lines
                    .iter()
                    .find(|line| line.holds(at))
                    .and_then(|line| line.run_at(at))
                    .map(|run| run.color)
            };
            let expected = |at: usize| {
                if blending.letter.contains(&at) {
                    blended
                } else if at < wiped.sung_to {
                    Hsla::from(rgb(SUNG_ON))
                } else {
                    Hsla::from(rgb(UNSUNG_ON))
                }
            };

            assert!(swept_drawn.lines.len() > 1, "{:?}", swept_drawn.words());
            assert_eq!(broken(&swept_drawn), broken(&unswept));
            assert!(
                swept_drawn.stays_within_its_box(),
                "{:?}",
                swept_drawn.words()
            );
            assert!(swept_drawn.stands_as(TextAlign::Center));
            assert!(swept_drawn.goes_down_a_line_at_a_time());
            assert!(swept_drawn.says(SWEPT_LINE));
            assert!(
                letters
                    .iter()
                    .all(|at| colour_at(*at) == Some(expected(*at))),
                "{:?}",
                letters.iter().map(|at| colour_at(*at)).collect::<Vec<_>>()
            );

            for line in &swept_drawn.lines {
                let held = letters.iter().filter(|at| line.holds(**at));
                let sung = held
                    .clone()
                    .filter(|at| **at < blending.letter.start)
                    .map(|at| line.x_of(*at));
                let unsung = held
                    .filter(|at| **at >= blending.letter.end)
                    .map(|at| line.x_of(*at))
                    .fold(Pixels::MIN, Pixels::max);

                assert!(sung.into_iter().all(|x| x > unsung), "{:?}", line.words());
            }
        }
    }
}
