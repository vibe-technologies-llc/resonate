use std::any::Any;

use gpui::{
    Action, Context, Div, Keymap, OperatingSystem, ParentElement, SharedString, div, prelude::*,
    px, relative, rgb,
};

use crate::{
    Pane,
    app::{
        About, BandHigher, BandLouder, BandLower, BandNarrower, BandQuieter, BandWider,
        BookmarkTheMoment, ChooseATheme, ChooseReached, ClearTheLoop, ClearTheQueue,
        CloseTheWindow, CycleRepeat, DropReached, EndTheLoopEarlier, EndTheLoopLater, FocusFilter,
        FocusSearch, GoToTheResults, Hide, HideOthers, HoldThePicture, HopAbove, HopBelow,
        LeaveControl, LeaveSearch, Listen, LoopFromHere, LoopToHere, LowerRow, Minimise, Next,
        NextPane, OpenCommandPalette, OpenTheMenu, OrderAbove, OrderBelow, OrderFirst, OrderLast,
        PaletteAbove, PaletteBelow, PalettePageAbove, PalettePageBelow, PasteAway, Pause,
        PlayPauseUnlessTyping, PlayReached, PressControl, Previous, PreviousPane, Quit, RailBack,
        RailLeft, RailOn, RailRight, RaiseRow, ReachAbove, ReachBelow, ReachEverything, ReachFirst,
        ReachLast, ReachNext, ReachPageAbove, ReachPageBelow, ReachPrevious, ReadTheFirstWay,
        ReadTheOtherWay, RedoEdit, ScanTheLibrary, SeekAStep, SeekAStepBack, SeekBackward,
        SeekForward, SeekFurtherBackward, SeekFurtherForward, SetTheSleepTimer, ShowShortcuts,
        ShowThePane, StartTheLoopEarlier, StartTheLoopLater, Stop, SwitchTheEqualiser, TabOnward,
        TakeTheOrder, ToggleFullScreen, ToggleListeningView, ToggleMute, TogglePlayPause,
        ToggleQueue, ToggleShuffle, UndoEdit, VolumeDown, VolumeUp, WidenAbove, WidenBelow, Zoom,
    },
    icons::Icon,
    keymap::{Pressed, Where},
    keys, motion, theme,
    views::{
        command_palette::keycap,
        field::{
            CaretLeft, CaretRight, CaretToEnd, CaretToStart, CaretWordLeft, CaretWordRight,
            CopySelection, CutSelection, DeleteBackward, DeleteForward, DeleteWordBackward,
            DeleteWordForward, PasteClipboard, Redo, SelectEverything, SelectLeft, SelectRight,
            SelectToEnd, SelectToStart, SelectWordLeft, SelectWordRight, Submit, Undo,
        },
        kit,
        kit::Reading as _,
        root::RootView,
        sheets,
        spoken::Spoken,
    },
    words,
};

const SHORTCUTS_CLOSE: &str = "shortcuts-close";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub(crate) held: Where,
    pub(crate) rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) what: &'static str,
    pub(crate) keys: Vec<String>,
}

macro_rules! said_for {
    ($any:expr, [$($kind:ty => $word:ident),* $(,)?]) => {{
        $(
            if $any.is::<$kind>() {
                return Some(words::shortcuts::$word());
            }
        )*
    }};
}

pub(crate) fn what_it_does(action: &dyn Action) -> Option<&'static str> {
    let any: &dyn Any = action;

    if let Some(Pressed(pressed)) = any.downcast_ref::<Pressed>() {
        return what_it_does(pressed.action().as_ref());
    }

    if let Some(ShowThePane(pane)) = any.downcast_ref::<ShowThePane>() {
        return Some(showing(*pane));
    }

    said_for!(any, [
        TogglePlayPause => play_or_pause,
        PlayPauseUnlessTyping => play_or_pause,
        Pause => pause,
        Stop => stop,
        Next => next,
        Previous => previous,
        SeekForward => seek_forward,
        SeekBackward => seek_back,
        SeekFurtherForward => seek_further_forward,
        SeekFurtherBackward => seek_further_back,
        ToggleMute => mute,
        ToggleQueue => queue,
        HoldThePicture => hold_the_picture,
        ToggleShuffle => shuffle,
        CycleRepeat => repeat,
        VolumeUp => louder,
        VolumeDown => quieter,
        ReachAbove => reach_above,
        ReachBelow => reach_below,
        ReachFirst => reach_first,
        ReachLast => reach_last,
        ReachPageAbove => reach_page_above,
        ReachPageBelow => reach_page_below,
        ReachEverything => reach_everything,
        ChooseReached => choose_reached,
        HopAbove => hop_above,
        HopBelow => hop_below,
        DropReached => drop_reached,
        WidenAbove => widen_above,
        WidenBelow => widen_below,
        RaiseRow => raise_row,
        LowerRow => lower_row,
        PlayReached => play_reached,
        OpenTheMenu => open_the_menu,
        UndoEdit => undo,
        RedoEdit => redo,
        PasteAway => paste_into_the_search,
        FocusSearch => search,
        LeaveSearch => leave_the_field,
        FocusFilter => settings,
        ReachNext => next_control,
        ReachPrevious => previous_control,
        NextPane => next_pane,
        PreviousPane => previous_pane,
        PressControl => press,
        LeaveControl => leave_the_control,
        GoToTheResults => go_to_the_results,
        TabOnward => next_control,
        Listen => listen,
        Quit => quit,
        About => about,
        Hide => hide,
        HideOthers => hide_others,
        Minimise => minimise,
        Zoom => zoom,
        CloseTheWindow => close_the_window,
        ToggleFullScreen => full_screen,
        BandHigher => band_higher,
        BandLower => band_lower,
        BandLouder => band_louder,
        BandQuieter => band_quieter,
        BandNarrower => band_narrower,
        BandWider => band_wider,
        RailOn => step_on,
        RailBack => step_back,
        RailRight => step_on,
        RailLeft => step_back,
        OrderAbove => order_above,
        OrderBelow => order_below,
        OrderFirst => order_first,
        OrderLast => order_last,
        ReadTheFirstWay => read_the_first_way,
        ReadTheOtherWay => read_the_other_way,
        TakeTheOrder => take_the_order,
        OpenCommandPalette => command_palette,
        PaletteAbove => entry_above,
        PaletteBelow => entry_below,
        PalettePageAbove => page_above,
        PalettePageBelow => page_below,
        ShowShortcuts => shortcuts,
        ToggleListeningView => listening_view,
        SeekAStep => seek_a_step,
        SeekAStepBack => seek_a_step_back,
        LoopFromHere => loop_from_here,
        LoopToHere => loop_to_here,
        StartTheLoopEarlier => start_the_loop_earlier,
        StartTheLoopLater => start_the_loop_later,
        EndTheLoopEarlier => end_the_loop_earlier,
        EndTheLoopLater => end_the_loop_later,
        ClearTheLoop => clear_the_loop,
        BookmarkTheMoment => bookmark_the_moment,
        ClearTheQueue => clear_the_queue,
        SwitchTheEqualiser => switch_the_equaliser,
        ChooseATheme => choose_a_theme,
        SetTheSleepTimer => set_the_sleep_timer,
        ScanTheLibrary => scan_the_library,
        CaretLeft => caret_left,
        CaretRight => caret_right,
        CaretWordLeft => caret_word_left,
        CaretWordRight => caret_word_right,
        CaretToStart => caret_to_start,
        CaretToEnd => caret_to_end,
        SelectLeft => select_left,
        SelectRight => select_right,
        SelectWordLeft => select_word_left,
        SelectWordRight => select_word_right,
        SelectToStart => select_to_start,
        SelectToEnd => select_to_end,
        SelectEverything => select_everything,
        DeleteBackward => delete_back,
        DeleteForward => delete_forward,
        DeleteWordBackward => delete_word_back,
        DeleteWordForward => delete_word_forward,
        CopySelection => copy,
        CutSelection => cut,
        PasteClipboard => paste,
        Undo => undo,
        Redo => redo,
        Submit => submit,
    ]);
    None
}

fn showing(pane: Pane) -> &'static str {
    match pane {
        Pane::Albums => words::shortcuts::show_the_albums(),
        Pane::Artists => words::shortcuts::show_the_artists(),
        Pane::Tracks => words::shortcuts::show_the_tracks(),
        Pane::Statistics => words::shortcuts::show_the_statistics(),
        Pane::Party => words::shortcuts::show_the_listening_party(),
        Pane::Queue => words::shortcuts::queue(),
        Pane::Playlists => words::shortcuts::show_the_playlists(),
        Pane::Favourites => words::shortcuts::show_the_favourites(),
        Pane::Suggestions => words::shortcuts::show_the_suggestions(),
        Pane::Missing => words::shortcuts::show_what_is_missing(),
        Pane::Server => words::shortcuts::show_the_services(),
        Pane::Lyrics => words::shortcuts::show_the_lyrics(),
        Pane::Inspector => words::shortcuts::show_the_inspector(),
        Pane::Visualiser => words::shortcuts::show_the_visualiser(),
        Pane::Analysis => words::shortcuts::show_the_analysis(),
        Pane::Settings => words::shortcuts::settings(),
    }
}

pub(crate) fn in_force(keymap: &Keymap, system: OperatingSystem) -> Vec<Group> {
    let mut groups: Vec<Group> = Where::ALL
        .into_iter()
        .map(|held| Group {
            held,
            rows: Vec::new(),
        })
        .collect();

    for binding in keymap.bindings() {
        let predicate = binding.predicate();
        let (Some(held), Some(what)) = (
            Where::of(predicate.as_deref()),
            what_it_does(binding.action()),
        ) else {
            tracing::warn!(
                action = binding.action().name(),
                "a key is bound to what the list of keys cannot name"
            );
            continue;
        };
        let named = keys::named_on(&crate::keymap::spelt(binding, system), system);
        let Some(group) = groups.iter_mut().find(|group| group.held == held) else {
            continue;
        };

        match group.rows.iter_mut().find(|row| row.what == what) {
            Some(row) if !row.keys.contains(&named) => row.keys.push(named),
            Some(_) => {}
            None => group.rows.push(Row {
                what,
                keys: vec![named],
            }),
        }
    }

    groups.retain(|group| !group.rows.is_empty());
    groups
}

impl RootView {
    pub(crate) fn show_the_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.sheets
            .update(cx, |sheets, cx| sheets.turn_the_shortcuts_over(cx));
        cx.notify();
    }

    pub(crate) fn open_the_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.sheets
            .update(cx, |sheets, cx| sheets.show_the_shortcuts(true, cx));
        cx.notify();
    }

    pub(crate) fn close_the_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.sheets
            .update(cx, |sheets, cx| sheets.show_the_shortcuts(false, cx));
        cx.notify();
    }

    pub(crate) fn shortcuts_sheet(&self, cx: &mut Context<Self>) -> Div {
        let system = cx.platform_info().os;
        let groups = in_force(&cx.key_bindings().borrow(), system);

        let scroll = self.sheets.read(cx).shortcuts_scroll().clone();

        let card = kit::sheet()
            .id("shortcuts-sheet")
            .debug_selector(|| "shortcuts-sheet".to_owned())
            .dialog(words::shortcuts::heading())
            .track_focus(&self.sheet_panels.holding(sheets::SHORTCUTS_PANEL, cx))
            .w(px(theme::wrapped_width()))
            .max_h(relative(0.94))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_the_shortcuts(cx)))
            .child(
                kit::sheet_heading(
                    "shortcuts-heading",
                    Icon::Info,
                    theme::accent(),
                    words::shortcuts::heading(),
                )
                .child(div().flex_1())
                .child(self.in_the_pane_ring(
                    kit::icon_button(
                        SHORTCUTS_CLOSE,
                        Icon::Close,
                        keys::keyed(words::shortcuts::close(), &[key!(leave)]),
                    ),
                    |this, _, cx| this.close_the_shortcuts(cx),
                    cx,
                )),
            )
            .child(
                div()
                    .text_size(px(theme::text_xs()))
                    .text_color(rgb(theme::muted()))
                    .child(kit::paragraph(words::shortcuts::changed_in_the_settings())),
            )
            .children(groups.into_iter().map(group_drawn));

        kit::over_a_scrim(motion::lifted_in(card, "shortcuts-sheet-arrives"))
    }
}

fn group_drawn(group: Group) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(theme::text_sm()))
                .text_color(rgb(theme::text()))
                .child(group.held.said()),
        )
        .children(group.rows.into_iter().map(row_drawn))
}

fn row_drawn(row: Row) -> Div {
    div()
        .flex_in_reading_order()
        .items_center()
        .justify_between()
        .gap_3()
        .min_h(px(theme::row_height()))
        .child(
            div()
                .text_size(px(theme::text_sm()))
                .text_color(rgb(theme::muted()))
                .child(row.what),
        )
        .child(
            div()
                .flex_in_reading_order()
                .flex_wrap()
                .justify_at_the_end()
                .gap_1()
                .children(row.keys.into_iter().map(SharedString::from).map(keycap)),
        )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Action as _, Keymap, OperatingSystem, TestAppContext};
    use resonate_library::Library;

    use super::{Group, in_force, what_it_does};
    use crate::{
        app::{self, Next, ShowShortcuts},
        driven::Driven,
        keymap::{self, Rebinding, Where, spelt},
        keys, words,
    };

    const SYSTEMS: [OperatingSystem; 3] = [
        OperatingSystem::Linux,
        OperatingSystem::Windows,
        OperatingSystem::Mac,
    ];

    fn keys_of(groups: &[Group], held: Where, what: &str) -> Vec<String> {
        groups
            .iter()
            .filter(|group| group.held == held)
            .flat_map(|group| group.rows.iter())
            .filter(|row| row.what == what)
            .flat_map(|row| row.keys.clone())
            .collect()
    }

    #[test]
    fn every_key_bound_is_drawn_under_where_it_answers_and_what_it_does_on_every_system() {
        for system in SYSTEMS {
            let bindings = app::bindings(system);
            let groups = in_force(&Keymap::new(bindings.clone()), system);

            for binding in &bindings {
                let held = Where::of(binding.predicate().as_deref()).unwrap_or_else(|| {
                    panic!(
                        "{} answers where the list cannot say",
                        binding.action().name()
                    )
                });
                let what = what_it_does(binding.action()).unwrap_or_else(|| {
                    panic!("{} does what the list cannot say", binding.action().name())
                });
                let named = keys::named_on(&spelt(binding, system), system);

                assert!(
                    keys_of(&groups, held, what).contains(&named),
                    "{named} for {what} is missing from the list on {system:?}"
                );
            }
        }
    }

    #[gpui::test]
    fn the_list_and_the_menus_read_one_keymap_so_a_rebinding_reaches_both(cx: &mut TestAppContext) {
        let mut rebinding = Rebinding::default();

        rebinding
            .bind("next", &["ctrl-n"])
            .expect("ctrl-n reads as a key");
        cx.update(|cx| keymap::bind(&rebinding, cx));

        let system = cx.update(|cx| cx.platform_info().os);
        let (groups, first_for_next) = cx.update(|cx| {
            let bound = cx.key_bindings();
            let bound = bound.borrow();
            let first = bound
                .bindings_for_action(&Next)
                .next()
                .map(|binding| spelt(binding, system));

            (in_force(&bound, system), first)
        });
        let next = words::shortcuts::next();

        assert_eq!(first_for_next.as_deref(), Some("ctrl-n"));
        assert_eq!(
            keys_of(&groups, Where::AwayFromAField, next),
            [keys::named_on("ctrl-n", system)]
        );
        assert!(keys_of(&groups, Where::Anywhere, next).len() <= 2);
    }

    #[gpui::test]
    fn a_question_mark_away_from_a_field_lists_the_keys_and_escape_puts_them_away(
        cx: &mut TestAppContext,
    ) {
        let library = Arc::new(Library::open_in_memory().expect("an in-memory catalog"));
        let mut driven = Driven::open(cx, library);

        driven.cx.simulate_keystrokes("?");
        driven.settle();

        assert!(driven.read(|root, cx| root.sheets.read(cx).shortcuts_open()));

        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert!(driven.read(|root, cx| !root.sheets.read(cx).shortcuts_open()));
    }

    #[gpui::test]
    fn the_sidebars_button_opens_the_keys_and_escape_puts_them_away(cx: &mut TestAppContext) {
        let library = Arc::new(Library::open_in_memory().expect("an in-memory catalog"));
        let mut driven = Driven::open(cx, library);

        driven.click("keyboard-shortcuts");
        driven.settle();

        assert!(driven.read(|root, cx| root.sheets.read(cx).shortcuts_open()));

        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert!(driven.read(|root, cx| !root.sheets.read(cx).shortcuts_open()));
    }

    #[gpui::test]
    fn the_menus_item_opens_the_keys_though_no_key_of_a_field_is_taken(cx: &mut TestAppContext) {
        let library = Arc::new(Library::open_in_memory().expect("an in-memory catalog"));
        let mut driven = Driven::open(cx, library);

        driven.cx.update(|window, cx| {
            window.dispatch_action(ShowShortcuts.boxed_clone(), cx);
        });
        driven.settle();

        assert!(driven.read(|root, cx| root.sheets.read(cx).shortcuts_open()));

        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert!(driven.read(|root, cx| !root.sheets.read(cx).shortcuts_open()));
    }

    #[gpui::test]
    fn a_question_mark_typed_into_the_search_is_typed(cx: &mut TestAppContext) {
        let library = Arc::new(Library::open_in_memory().expect("an in-memory catalog"));
        let mut driven = Driven::open(cx, library);

        driven.cx.simulate_keystrokes("secondary-f");
        driven.settle();
        driven.cx.simulate_input("why?");
        driven.settle();

        assert!(driven.read(|root, cx| !root.sheets.read(cx).shortcuts_open()));
        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "why?"
        );
    }
}
