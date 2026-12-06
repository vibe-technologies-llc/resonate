use std::{sync::Arc, time::Duration};

use gpui::{Bounds, Modifiers, MouseButton, Pixels, Point, TestAppContext, point};
use resonate_core::{Volume, ZoneId};
use resonate_library::Library;

use crate::{
    driven::{Driven, Folder},
    equaliser::{Cell as BandCell, Editing},
    views::{
        root::{RootView, VOLUME_STEP},
        settings::curve::{Plot, Plotted},
        slider::Handle,
    },
};

const CLOSE_ENOUGH: f32 = 0.01;
const SETTLED_BY: Duration = Duration::from_secs(1);

fn playing(cx: &mut TestAppContext) -> Driven {
    let folder = Folder::new();
    let file = folder.tone("song.wav", 10);
    let mut driven = Driven::opened_in(
        cx,
        Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        &folder,
    );

    driven.play(&[file]);
    driven
}

fn painted(driven: &mut Driven, handle: Handle) -> Bounds<Pixels> {
    driven.settle();
    driven.read(|root, _| {
        match handle {
            Handle::Seek => &root.rails.seek,
            Handle::Volume => &root.rails.volume,
            Handle::Speed => &root.rails.speed,
        }
        .painted_as()
        .get()
    })
}

fn plotted(driven: &mut Driven) -> Plotted {
    driven.settle();
    driven.read(|root, _| root.rails.curve_plotted.get())
}

fn along(rail: Bounds<Pixels>, share: f32) -> Point<Pixels> {
    point(rail.origin.x + rail.size.width * share, rail.center().y)
}

fn close(volume: f32, to: f32) -> bool {
    (volume - to).abs() < CLOSE_ENOUGH
}

fn heard(root: &RootView, cx: &gpui::App) -> f32 {
    root.player.read(cx).state().volume.get()
}

fn acted(driven: &mut Driven, act: impl FnOnce(&mut RootView, &mut gpui::Context<RootView>)) {
    let root = driven.root.clone();

    driven.cx.update(|_, cx| root.update(cx, act));
    driven.settle();
}

fn pressed(driven: &mut Driven, at: Point<Pixels>, button: MouseButton) {
    driven.hover(at);
    driven.cx.simulate_mouse_down(at, button, Modifiers::none());
    driven.settle();
}

fn moved(driven: &mut Driven, to: Point<Pixels>, button: MouseButton) {
    driven
        .cx
        .simulate_mouse_move(to, Some(button), Modifiers::none());
    driven.settle();
}

fn released(driven: &mut Driven, at: Point<Pixels>, button: MouseButton) {
    driven.cx.simulate_mouse_up(at, button, Modifiers::none());
    driven.settle();
}

fn held_on_the_volume(driven: &mut Driven) -> (Option<f32>, f32, bool) {
    driven.read(|root, cx| {
        (
            root.grabbed_fraction(Handle::Volume),
            root.volume_now(cx),
            root.hints_are_wanted(cx),
        )
    })
}

#[gpui::test]
fn a_volume_rail_held_follows_every_move_quiets_the_hints_and_lets_go_on_the_release(
    cx: &mut TestAppContext,
) {
    let mut driven = playing(cx);

    let rail = painted(&mut driven, Handle::Volume);
    let pressed_at = along(rail, 0.3);
    let moved_to = along(rail, 0.7);

    pressed(&mut driven, pressed_at, MouseButton::Left);

    let on_the_press = held_on_the_volume(&mut driven);

    moved(&mut driven, moved_to, MouseButton::Left);

    let on_the_move = held_on_the_volume(&mut driven);

    released(&mut driven, moved_to, MouseButton::Left);
    driven.until(|root, cx| close(heard(root, cx), 0.7));

    let let_go = held_on_the_volume(&mut driven);

    assert!(on_the_press.0.is_some_and(|grabbed| close(grabbed, 0.3)));
    assert!(close(on_the_press.1, 0.3));
    assert!(!on_the_press.2, "a hint was asked for over a held rail");
    assert!(on_the_move.0.is_some_and(|grabbed| close(grabbed, 0.7)));
    assert!(close(on_the_move.1, 0.7));
    assert!(!on_the_move.2);
    assert_eq!(let_go.0, None);
    assert!(close(let_go.1, 0.7));
    assert!(let_go.2, "the hints stayed quiet once the rail was let go");
}

#[gpui::test]
fn a_volume_rail_pressed_on_the_right_lands_on_a_step_for_its_whole_drag(cx: &mut TestAppContext) {
    let mut driven = playing(cx);

    let rail = painted(&mut driven, Handle::Volume);
    let pressed_at = along(rail, 0.33);
    let moved_to = along(rail, 0.52);

    pressed(&mut driven, pressed_at, MouseButton::Right);

    let on_the_press = held_on_the_volume(&mut driven);

    moved(&mut driven, moved_to, MouseButton::Right);

    let on_the_move = held_on_the_volume(&mut driven);

    released(&mut driven, moved_to, MouseButton::Right);
    driven.until(|root, cx| close(heard(root, cx), 0.5));

    assert!(on_the_press.0.is_some_and(|grabbed| close(grabbed, 0.35)));
    assert!(close(on_the_press.1, 0.35));
    assert!(on_the_move.0.is_some_and(|grabbed| close(grabbed, 0.5)));
    assert_eq!(held_on_the_volume(&mut driven).0, None);
}

#[gpui::test]
fn steps_taken_before_the_engine_answers_each_add_to_the_level_aimed_at(cx: &mut TestAppContext) {
    let mut driven = playing(cx);

    acted(&mut driven, |root, cx| {
        root.set_volume(0.5, cx);
        for _ in 0..3 {
            root.volume_by(VOLUME_STEP, cx);
        }
    });

    let aimed = driven.read(|root, cx| root.volume_now(cx));

    driven.until(|root, cx| close(heard(root, cx), 0.65));
    driven.cx.executor().advance_clock(SETTLED_BY);
    driven.settle();

    let settled = driven.read(|root, cx| (root.volume_now(cx), heard(root, cx)));

    assert!(close(aimed, 0.65), "the steps reached {aimed}");
    assert!(close(settled.0, settled.1));
}

#[gpui::test]
fn a_mute_keeps_the_level_heard_and_a_second_press_or_a_step_up_brings_it_back(
    cx: &mut TestAppContext,
) {
    let mut driven = playing(cx);

    acted(&mut driven, |root, cx| root.set_volume(0.4, cx));
    driven.until(|root, cx| close(heard(root, cx), 0.4));
    acted(&mut driven, |root, cx| root.toggle_mute(cx));
    driven.until(|root, cx| heard(root, cx) == Volume::MUTE.get());

    let muted = driven.read(|root, cx| (root.muted_at(cx), root.is_muted(cx)));

    acted(&mut driven, |root, cx| root.toggle_mute(cx));
    driven.until(|root, cx| close(heard(root, cx), 0.4));

    let unmuted = driven.read(|root, cx| (root.muted_at(cx), root.is_muted(cx)));

    acted(&mut driven, |root, cx| root.toggle_mute(cx));
    driven.until(|root, cx| heard(root, cx) == Volume::MUTE.get());
    acted(&mut driven, |root, cx| root.volume_by(VOLUME_STEP, cx));
    driven.until(|root, cx| close(heard(root, cx), 0.45));

    let stepped_up = driven.read(|root, cx| root.is_muted(cx));

    assert!(muted.0.is_some_and(|level| close(level.get(), 0.4)));
    assert!(muted.1);
    assert_eq!(unmuted, (None, false));
    assert!(!stepped_up);
}

#[gpui::test]
fn showing_another_zone_lets_go_of_the_grab_and_forgets_the_mute(cx: &mut TestAppContext) {
    let mut driven = playing(cx);

    acted(&mut driven, |root, cx| root.add_a_zone(cx));
    driven.until(|root, cx| root.zones.read(cx).switcher().shown().len() == 2);

    let second = driven.read(|root, cx| root.zone_shown(cx));

    acted(&mut driven, |root, cx| root.show_zone(ZoneId::FIRST, cx));
    acted(&mut driven, |root, cx| {
        root.set_volume(0.4, cx);
        root.toggle_mute(cx);
    });
    driven.until(|root, cx| heard(root, cx) == Volume::MUTE.get());

    let rail = painted(&mut driven, Handle::Seek);
    let pressed_at = along(rail, 0.5);

    pressed(&mut driven, pressed_at, MouseButton::Left);

    let grabbed = driven.read(|root, cx| {
        (
            root.grabbed_fraction(Handle::Seek).is_some(),
            root.is_muted(cx),
        )
    });

    acted(&mut driven, |root, cx| root.show_zone(second, cx));

    let shown_away = driven.read(|root, _| root.grabbed_fraction(Handle::Seek));

    released(&mut driven, pressed_at, MouseButton::Left);
    acted(&mut driven, |root, cx| root.show_zone(ZoneId::FIRST, cx));

    let back = driven.read(|root, cx| (root.is_muted(cx), heard(root, cx)));

    assert_eq!(grabbed, (true, true));
    assert_eq!(shown_away, None);
    assert_eq!(back, (false, Volume::MUTE.get()));
}

#[gpui::test]
fn a_band_held_on_the_curve_keeps_the_range_drawn_and_the_hints_quiet_until_it_is_let_go(
    cx: &mut TestAppContext,
) {
    let mut driven = Driven::open(
        cx,
        Arc::new(Library::open_in_memory().expect("a catalog in memory")),
    );

    driven.click("tab-settings");
    driven.click("category-Equaliser");

    let curve = driven.bounds_of("equaliser-curve");

    driven.click_at(point(
        curve.origin.x + curve.size.width * 0.3,
        curve.origin.y + curve.size.height * 0.3,
    ));

    let taken = driven.root.update(&mut driven.cx, |root, cx| {
        let editing = Editing {
            row: 0,
            cell: BandCell::Gain,
        };

        root.equaliser
            .update(cx, |model, cx| model.take(editing, "18", cx))
    });

    assert!(taken, "the band refused 18 dB");

    let before = plotted(&mut driven);
    let band = driven.read(|root, cx| root.equaliser.read(cx).shown_bands()[0]);

    let (x, y) = Plot::of(before).handle(band);

    let handle = point(gpui::px(x), gpui::px(y));
    let flat = point(gpui::px(x), curve.center().y);

    pressed(&mut driven, handle, MouseButton::Left);

    let quiet = driven.read(|root, cx| root.hints_are_wanted(cx));

    moved(&mut driven, flat, MouseButton::Left);

    let held = plotted(&mut driven);
    let dragged = driven.read(|root, cx| root.equaliser.read(cx).shown_bands()[0]);

    released(&mut driven, flat, MouseButton::Left);

    let after = plotted(&mut driven);
    let asked = driven.read(|root, cx| root.hints_are_wanted(cx));

    assert!(before.widest > 15.0, "an 18 dB band drew {}", before.widest);
    assert!(!quiet, "a hint was asked for over a held band");
    assert!(dragged.gain.decibels().abs() < 1.0, "{dragged:?}");
    assert_eq!(held.widest, before.widest);
    assert!(after.widest < before.widest);
    assert!(asked, "the hints stayed quiet once the band was let go");
}
