use gpui::{
    AnimationElement, Context, Div, Entity, FontWeight, SharedString, Stateful, div, prelude::*,
    px, relative, rgb,
};

use super::{
    Account, Step, WelcomeTour, eyebrow_of,
    guide::{Lesson, sketch_ground},
    step_heading,
};
use crate::{
    ResonateApp,
    icons::{self, Icon},
    motion, theme,
    views::{
        kit::{self, Reading as _, Tone},
        root::RootView,
        settings::Group,
        spoken::Spoken as _,
    },
    words,
};

const RING_WASHES: [u8; 3] = [0x66, 0x3d, 0x1f];

const MARK_SHARE: f32 = 0.44;

const MARK_ICON_SHARE: f32 = 0.24;

const WAVE: [f32; 17] = [
    0.25, 0.4, 0.62, 0.48, 0.8, 0.58, 0.95, 0.7, 1.0, 0.72, 0.9, 0.55, 0.78, 0.46, 0.6, 0.38, 0.22,
];

const WAVE_RISES_TO: f32 = 30.0;

const WAVE_BAR: f32 = 4.0;

const GREETING_WORDS_AT_MOST: f32 = 520.0;

const FOLDER_TILE: f32 = 56.0;

const FOLDER_MARK: f32 = 28.0;

const ACCOUNT_TILE: f32 = 38.0;

const ACCOUNT_MARK: f32 = 18.0;

const STANDING_MARK: f32 = 12.0;

const SUMMARY_TILE: f32 = 28.0;

const SUMMARY_MARK: f32 = 14.0;

const SUMMARY_LABEL: f32 = 116.0;

const PROGRESS: f32 = 4.0;

const WASH: u8 = 0x24;

const LINKED_SEPARATOR: &str = " · ";

const CHOOSE_A_FOLDER: &str = "welcome-choose-a-folder";

fn hero() -> AnimationElement<Div> {
    let side = theme::welcome_hero();

    motion::sketched(
        div().relative().flex_none().size(px(side)),
        "welcome-hero",
        0,
        move |holder, share| {
            let mut holder = holder;

            for (ring, wash) in RING_WASHES.into_iter().enumerate() {
                let begins = ring as f32 * 0.12;
                let grown = motion::settling(((share - begins) / 0.7).clamp(0.0, 1.0));
                let resting = side * (0.62 + 0.19 * ring as f32);

                holder = holder.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(resting * motion::between(0.72, 1.0, grown)))
                                .rounded_full()
                                .border_1()
                                .border_color(theme::tinted(theme::accent(), wash))
                                .opacity(grown),
                        ),
                );
            }

            let settled = motion::settling((share / 0.5).clamp(0.0, 1.0));
            let mark = side * MARK_SHARE * motion::between(0.82, 1.0, settled);

            holder.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(mark))
                            .rounded_2xl()
                            .bg(rgb(theme::accent()))
                            .opacity(settled)
                            .child(icons::icon(
                                Icon::Resonate,
                                side * MARK_ICON_SHARE,
                                theme::accent_ink(),
                            )),
                    ),
            )
        },
    )
}

fn wave() -> AnimationElement<Div> {
    motion::sketched(
        div()
            .flex_in_reading_order()
            .items_center()
            .justify_center()
            .gap(px(3.0))
            .h(px(WAVE_RISES_TO)),
        "welcome-wave",
        2,
        |holder, share| {
            let mut holder = holder;

            for (place, height) in WAVE.into_iter().enumerate() {
                let begins = place as f32 / (WAVE.len() as f32 * 2.0);
                let risen = motion::settling(((share - begins) / 0.5).clamp(0.0, 1.0));

                holder = holder.child(
                    div()
                        .w(px(WAVE_BAR))
                        .h(px((WAVE_RISES_TO * height * risen).max(WAVE_BAR)))
                        .rounded_full()
                        .bg(theme::tinted(
                            theme::accent(),
                            motion::between(80.0, 255.0, height) as u8,
                        )),
                );
            }
            holder
        },
    )
}

fn read(id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();

    div().id(id).read_plainly(&text).child(kit::paragraph(text))
}

fn progress(read_so_far: f32) -> Div {
    div()
        .flex_in_reading_order()
        .h(px(PROGRESS))
        .w_full()
        .rounded_full()
        .bg(rgb(theme::soft_edge()))
        .child(
            div()
                .h_full()
                .w(relative(read_so_far.clamp(0.0, 1.0)))
                .rounded_full()
                .bg(rgb(theme::accent())),
        )
}

fn tile(icon: Icon, side: f32, mark: f32, shade: u32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded_lg()
        .bg(theme::tinted(shade, WASH))
        .child(icons::icon(icon, mark, shade))
}

impl RootView {
    pub(super) fn step_drawn(
        &mut self,
        step: Step,
        tour: &Entity<WelcomeTour>,
        cx: &mut Context<Self>,
    ) -> Div {
        let eyebrow = eyebrow_of(tour.read(cx));
        let opened = tour.read(cx).opened();
        let main = tour.read(cx).main();

        match step {
            Step::Greeting => self.greeting(cx),
            Step::Look => self.look(eyebrow, cx),
            Step::Library => self.library_step(eyebrow, cx),
            Step::Accounts => self.accounts_step(eyebrow, opened, main, cx),
            Step::Guide => guide(eyebrow),
            Step::Done => self.done(eyebrow, cx),
        }
    }

    fn greeting(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .py_6()
            .child(hero())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .max_w(px(GREETING_WORDS_AT_MOST))
                    .text_center()
                    .child(
                        div()
                            .id("welcome-greeting-title")
                            .headed(1, words::welcome::greeting_title())
                            .text_size(px(theme::text_lyric()))
                            .line_height(px(theme::text_lyric() * 1.2))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(theme::text()))
                            .child(kit::paragraph(words::welcome::greeting_title())),
                    )
                    .child(
                        read("welcome-greeting-lead", words::welcome::greeting_lead())
                            .w_full()
                            .text_size(px(theme::text_lg()))
                            .line_height(px(theme::text_lg() * 1.5))
                            .text_color(rgb(theme::muted())),
                    ),
            )
            .child(wave())
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(self.onward(
                        words::welcome::get_started(),
                        words::welcome::get_started_hint(),
                        cx,
                    ))
                    .child(self.skip_quietly(cx)),
            )
    }

    fn look(&mut self, eyebrow: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let groups = self.groups_drawn(&[Group::Colour, Group::Layout, Group::Language], cx);

        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(eyebrow)
                    .child(step_heading(
                        words::welcome::look_title(),
                        words::welcome::look_lead(),
                    )),
            )
            .children(groups)
    }

    fn library_step(&mut self, eyebrow: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let folders = library.roots().len();
        let songs = library.tracks_counted();
        let scanned = library.stats();

        let held = if folders == 0 {
            SharedString::new_static(words::welcome::no_folder_yet())
        } else {
            SharedString::from(words::welcome::in_folders(folders))
        };

        let card = kit::card()
            .p_5()
            .gap_4()
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_wrap()
                    .items_center()
                    .gap_4()
                    .child(tile(
                        Icon::Folder,
                        FOLDER_TILE,
                        FOLDER_MARK,
                        theme::accent(),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_0p5()
                            .child(
                                read("welcome-songs-held", words::welcome::songs_held(songs))
                                    .text_size(px(theme::text_title()))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(theme::text())),
                            )
                            .child(
                                read("welcome-folders-held", held)
                                    .text_size(px(theme::text_sm()))
                                    .text_color(rgb(theme::muted())),
                            ),
                    )
                    .child(self.in_the_ring(
                        CHOOSE_A_FOLDER,
                        kit::button(
                            CHOOSE_A_FOLDER,
                            Some(Icon::Folder),
                            words::welcome::choose_a_folder(),
                            words::welcome::choose_a_folder_hint(),
                            Tone::Outlined,
                        ),
                        |this, _, cx| this.choose_music_folder(cx),
                        cx,
                    )),
            )
            .when_some(scanned, |card, stats| {
                let so_far = if stats.discovered == 0 {
                    0.0
                } else {
                    stats.processed as f32 / stats.discovered as f32
                };

                card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(progress(so_far))
                        .child(
                            read(
                                "welcome-reading",
                                words::welcome::ReadingTheFolders {
                                    found: stats.discovered,
                                    read: stats.processed,
                                }
                                .said(),
                            )
                            .text_size(px(theme::text_xs()))
                            .text_color(rgb(theme::muted())),
                        ),
                )
            });

        let groups = self.groups_drawn(&[Group::Folders], cx);

        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(eyebrow)
                    .child(step_heading(
                        words::welcome::library_title(),
                        words::welcome::library_lead(),
                    )),
            )
            .child(card)
            .children(groups)
            .child(kit::note(words::welcome::library_later()))
    }

    fn accounts_step(
        &mut self,
        eyebrow: Stateful<Div>,
        opened: Option<Account>,
        main: Option<Account>,
        cx: &mut Context<Self>,
    ) -> Div {
        let offered = Account::offered_in(cx.global::<ResonateApp>());
        let main = self.main_service_card(main, cx);
        let mut cards = div().flex().flex_col().gap_3();

        for (place, account) in offered.into_iter().enumerate() {
            let card = self.account_card(account, opened == Some(account), cx);

            cards = cards.child(motion::staggered_in(
                card,
                SharedString::from(format!("welcome-account-card-{}", account.key())),
                place,
            ));
        }

        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(eyebrow)
                    .child(step_heading(
                        words::welcome::accounts_title(),
                        words::welcome::accounts_lead(),
                    )),
            )
            .children(main)
            .child(cards)
            .child(kit::note(words::welcome::accounts_later()))
    }

    fn main_service_card(&self, main: Option<Account>, cx: &mut Context<Self>) -> Option<Div> {
        let app = cx.global::<ResonateApp>();
        let offered = Account::mains_offered_in(app);
        let main = main.or_else(|| Account::leading(&app.online.search_order));
        let waits_for = main.filter(|main| !main.is_linked_in(app));

        if offered.is_empty() {
            return None;
        }

        let choices = offered.into_iter().map(Some).chain([None]).fold(
            kit::segmented(),
            |choices, offered| {
                let (key, label) = match offered {
                    Some(account) => (account.key(), account.name()),
                    None => ("none", words::welcome::main_service_none()),
                };
                let id = format!("welcome-main-{key}");

                choices.child(self.option_named(
                    kit::segment(SharedString::from(id.clone()), label, offered == main),
                    id,
                    move |this, _, cx| this.lead_the_search_with(offered, cx),
                    cx,
                ))
            },
        );
        let follows = match (main, waits_for) {
            (_, Some(waits_for)) => words::welcome::main_service_waits(waits_for.name()),
            (Some(main), None) => words::welcome::main_service_leads(main.name()),
            (None, None) => words::welcome::main_service_none_means().to_owned(),
        };

        Some(
            kit::card()
                .gap_3()
                .child(kit::card_title(words::welcome::main_service_title()))
                .child(div().flex_in_reading_order().child(choices.max_w_full()))
                .child(kit::note(follows)),
        )
    }

    fn account_card(&mut self, account: Account, opened: bool, cx: &mut Context<Self>) -> Div {
        let linked = account.is_linked_in(cx.global::<ResonateApp>());
        let name = account.name();
        let pressed = SharedString::from(format!("welcome-account-{}", account.key()));

        let (label, saying) = if opened {
            (words::welcome::fold(), words::welcome::fold_hint(name))
        } else if linked {
            (words::welcome::change(), words::welcome::change_hint(name))
        } else {
            (words::welcome::set_up(), words::welcome::set_up_hint(name))
        };
        let (standing, shade, mark) = if linked {
            (account.linked_said(), theme::done(), Icon::Check)
        } else {
            (words::welcome::not_set_up(), theme::faint(), Icon::Minus)
        };

        let groups = if opened {
            self.groups_drawn(account.groups(), cx)
        } else {
            Vec::new()
        };

        let toggle = self.in_the_pane_ring(
            kit::button(pressed, None, label, saying, Tone::Outlined),
            move |this, _, cx| this.open_the_account(account, cx),
            cx,
        );

        kit::card()
            .when(opened, |card| card.border_color(rgb(theme::accent())))
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(tile(
                        account.icon(),
                        ACCOUNT_TILE,
                        ACCOUNT_MARK,
                        theme::accent(),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_0p5()
                            .child(kit::card_title(name))
                            .child(
                                div()
                                    .text_size(px(theme::text_sm()))
                                    .text_color(rgb(theme::muted()))
                                    .child(kit::paragraph(account.about())),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "welcome-standing-{}",
                                account.key()
                            )))
                            .read_plainly(standing)
                            .flex_in_reading_order()
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .child(icons::icon(mark, STANDING_MARK, shade))
                            .child(kit::badge(standing, shade)),
                    )
                    .child(toggle),
            )
            .when(opened, |card| {
                card.child(kit::rule()).child(motion::faded_in(
                    div().flex().flex_col().gap_4().pt_2().children(groups),
                    SharedString::from(format!("welcome-account-opened-{}", account.key())),
                    motion::ARRIVES_OVER,
                ))
            })
    }

    fn done(&mut self, eyebrow: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let worn = theme::worn();
        let look = words::welcome::LookWorn {
            palette: worn.theme.label(),
            size: worn.text_size.label(),
        }
        .said();

        let library = self.library.read(cx);
        let folders = library.roots().len();
        let songs = library.tracks_counted();

        let held = if folders == 0 {
            words::welcome::no_library().to_owned()
        } else {
            words::welcome::LibraryHeld { folders, songs }.said()
        };

        let app = cx.global::<ResonateApp>();
        let offered = Account::offered_in(app);

        let linked: Vec<&str> = offered
            .iter()
            .filter(|account| account.is_linked_in(app))
            .map(|account| account.name())
            .collect();
        let accounts = if linked.is_empty() {
            words::welcome::no_accounts().to_owned()
        } else {
            linked.join(LINKED_SEPARATOR)
        };

        let search = Account::leading(&app.online.search_order)
            .filter(|main| main.is_linked_in(app))
            .map(|main| words::welcome::searched_first(main.name()));

        let summary = kit::card()
            .p_0()
            .gap_0()
            .child(summary_row(
                Icon::Palette,
                words::welcome::done_look(),
                look,
                true,
                false,
            ))
            .child(summary_row(
                Icon::Folder,
                words::welcome::done_library(),
                held,
                folders > 0,
                true,
            ))
            .when(!offered.is_empty(), |summary| {
                summary.child(summary_row(
                    Icon::Sync,
                    words::welcome::done_accounts(),
                    accounts,
                    !linked.is_empty(),
                    true,
                ))
            })
            .when_some(search, |summary, search| {
                summary.child(summary_row(
                    Icon::Search,
                    words::welcome::done_search(),
                    search,
                    true,
                    true,
                ))
            });

        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(eyebrow)
                    .child(step_heading(
                        words::welcome::done_title(),
                        words::welcome::done_lead(),
                    )),
            )
            .child(motion::lifted_in(summary, "welcome-summary"))
    }
}

fn summary_row(icon: Icon, label: &'static str, value: String, set: bool, ruled: bool) -> Div {
    let shade = if set { theme::done() } else { theme::faint() };
    let said = SharedString::from(value);

    div()
        .flex_in_reading_order()
        .items_center()
        .gap_3()
        .px_4()
        .py_3()
        .when(ruled, |row| {
            row.border_t_1().border_color(rgb(theme::border()))
        })
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(SUMMARY_TILE))
                .rounded_full()
                .bg(theme::tinted(shade, WASH))
                .child(icons::icon(icon, SUMMARY_MARK, shade)),
        )
        .child(
            div()
                .flex_none()
                .w(px(SUMMARY_LABEL))
                .text_size(px(theme::text_sm()))
                .text_color(rgb(theme::muted()))
                .child(kit::paragraph(label)),
        )
        .child(
            div()
                .id(label)
                .read_plainly(&said)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(theme::text_sm()))
                .text_color(rgb(theme::text()))
                .child(kit::paragraph(said)),
        )
}

fn guide(eyebrow: Stateful<Div>) -> Div {
    let mut cards = div().flex_in_reading_order().flex_wrap().gap_3();

    for (place, lesson) in Lesson::ALL.into_iter().enumerate() {
        let about = lesson.about();

        let card = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap_3()
            .p_3()
            .rounded_xl()
            .bg(rgb(theme::surface()))
            .border_1()
            .border_color(rgb(theme::border()))
            .child(motion::sketched(
                sketch_ground(),
                ("welcome-sketch", place),
                place,
                move |ground, share| ground.child(lesson.sketch(share)),
            ))
            .child(kit::card_title(lesson.heading()))
            .child(
                read(about, about)
                    .text_size(px(theme::text_sm()))
                    .line_height(px(theme::text_sm() * 1.45))
                    .text_color(rgb(theme::muted())),
            );

        cards = cards.child(
            div()
                .flex()
                .flex_col()
                .flex_grow_1()
                .flex_basis(px(theme::guide_card()))
                .min_w(px(0.0))
                .child(motion::staggered_in(card, ("welcome-lesson", place), place)),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_6()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(eyebrow)
                .child(step_heading(
                    words::welcome::guide_title(),
                    words::welcome::guide_lead(),
                )),
        )
        .child(cards)
}
