use std::sync::Arc;

use gpui::{BorrowAppContext, TestAppContext};
use resonate_core::{
    Balance, ChannelFold, ChannelLayout, ChannelSwap, Polarity, SampleFormat, SampleRate, SetupName,
};
use resonate_engine::{
    Command, Crossfeed, NodeName, SinkFormats, SinkId, SinkInfo, Words as SinkWords,
};
use resonate_library::Library;

use crate::{
    ResonateApp, Setting, SettingChange, SettingsCategory,
    driven::{Driven, recording_what_is_stored},
    views::root::Pane,
};

const DAC: &str = "alsa_output.usb-dac";

fn a_dac() -> SinkInfo {
    SinkInfo {
        id: SinkId::new(1),
        name: NodeName::new(DAC),
        aliases: Vec::new(),
        description: "USB DAC".to_owned(),
        is_default: true,
        is_hardware: true,
        port: None,
        profile: None,
        formats: vec![SinkFormats {
            format: SampleFormat::S32,
            words: SinkWords::offered_for(SampleFormat::S32),
            rates: vec![SampleRate::HZ_48000],
            channels: vec![ChannelLayout::Stereo],
        }],
        allowed_rates: vec![SampleRate::HZ_48000],
        current_rate: Some(SampleRate::HZ_48000),
    }
}

fn crossfeed(driven: &mut Driven) -> Crossfeed {
    driven.read(|root, cx| root.player.read(cx).output_settings().crossfeed)
}

fn until_crossfeed(driven: &mut Driven, wanted: Crossfeed) {
    driven.until(|root, cx| root.player.read(cx).output_settings().crossfeed == wanted);
}

#[gpui::test]
fn a_second_setup_saved_from_the_pane_is_switched_to_and_from_and_each_plays_its_crossfeed(
    cx: &mut TestAppContext,
) {
    let mut driven = Driven::hearing(
        cx,
        Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        vec![a_dac()],
    );

    let stored = recording_what_is_stored(&mut driven);

    driven.until(|root, cx| root.player.read(cx).sinks().len() == 1);
    driven.root.update(&mut driven.cx, |root, cx| {
        root.set_pane(Pane::Settings, cx);
        root.settings_pane
            .update(cx, |pane, _| pane.shown.category = SettingsCategory::Output);
        cx.notify();
    });
    driven.settle();

    let standard = crossfeed(&mut driven);

    driven.click("setup-name");
    driven.cx.simulate_input("Speakers");
    driven.click("setup-save");
    driven.settle();

    let chosen = driven.read(|_, cx| {
        cx.global::<ResonateApp>()
            .setups
            .chosen_for(&NodeName::new(DAC))
            .cloned()
    });

    driven.root.update(&mut driven.cx, |root, cx| {
        root.send(Command::SetCrossfeed(Crossfeed::Strong), cx);
        root.store(&Setting::Crossfeed(Crossfeed::Strong), cx);
    });
    until_crossfeed(&mut driven, Crossfeed::Strong);

    driven.click("setup-standard");
    until_crossfeed(&mut driven, standard);

    let standard_kept = driven.read(|_, cx| {
        cx.global::<ResonateApp>()
            .setups
            .standard()
            .processing
            .crossfeed
    });

    driven.click("setup-Speakers");
    until_crossfeed(&mut driven, Crossfeed::Strong);

    let written = stored.lock().clone();

    assert_eq!(standard, Crossfeed::Off);
    assert_eq!(chosen, Some(SetupName::new("Speakers").expect("a name")));
    assert_eq!(standard_kept, Crossfeed::Off);
    assert!(
        !written
            .iter()
            .any(|change| matches!(change, SettingChange::Store(Setting::Crossfeed(_))))
    );
    assert!(written.iter().any(|change| matches!(
        change,
        SettingChange::Store(Setting::OutputSetupsFor { setups, .. })
            if setups.chosen().is_some_and(|setup| setup.processing.crossfeed == Crossfeed::Strong)
    )));
}

fn a_surround_dac() -> SinkInfo {
    let mut dac = a_dac();

    for formats in &mut dac.formats {
        formats.channels = vec![ChannelLayout::Stereo, ChannelLayout::Surround51];
    }
    dac
}

fn until_folded(driven: &mut Driven, wanted: ChannelFold) {
    driven.until(|root, cx| root.player.read(cx).output_settings().channel_fold == wanted);
}

#[gpui::test]
fn a_stereo_fold_chosen_in_a_headphones_setup_is_kept_in_it_and_the_speakers_play_every_channel(
    cx: &mut TestAppContext,
) {
    let mut driven = Driven::hearing(
        cx,
        Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        vec![a_surround_dac()],
    );

    let stored = recording_what_is_stored(&mut driven);

    driven.until(|root, cx| root.player.read(cx).sinks().len() == 1);
    driven.root.update(&mut driven.cx, |root, cx| {
        root.set_pane(Pane::Settings, cx);
        root.settings_pane
            .update(cx, |pane, _| pane.shown.category = SettingsCategory::Output);
        cx.notify();
    });
    driven.settle();

    driven.click("setup-name");
    driven.cx.simulate_input("Headphones");
    driven.click("setup-save");
    driven.settle();
    driven.click("channels-1");
    until_folded(&mut driven, ChannelFold::Stereo);

    driven.click("setup-standard");
    until_folded(&mut driven, ChannelFold::Source);

    let standard_kept = driven.read(|_, cx| {
        cx.global::<ResonateApp>()
            .setups
            .standard()
            .processing
            .channel_fold
    });

    driven.click("setup-Headphones");
    until_folded(&mut driven, ChannelFold::Stereo);

    let written = stored.lock().clone();

    assert_eq!(standard_kept, ChannelFold::Source);
    assert!(
        !written
            .iter()
            .any(|change| matches!(change, SettingChange::Store(Setting::ChannelFold(_))))
    );
    assert!(written.iter().any(|change| matches!(
        change,
        SettingChange::Store(Setting::OutputSetupsFor { setups, .. })
            if setups
                .chosen()
                .is_some_and(|setup| setup.processing.channel_fold == ChannelFold::Stereo)
    )));
}

#[gpui::test]
fn balance_swap_and_polarity_controls_drive_the_engine_keep_their_setup_and_reset_to_default(
    cx: &mut TestAppContext,
) {
    let mut driven = Driven::hearing(
        cx,
        Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        vec![a_surround_dac()],
    );

    let stored = recording_what_is_stored(&mut driven);

    driven.until(|root, cx| root.player.read(cx).sinks().len() == 1);
    driven.root.update(&mut driven.cx, |root, cx| {
        root.set_pane(Pane::Settings, cx);
        root.settings_pane
            .update(cx, |pane, _| pane.shown.category = SettingsCategory::Output);
        cx.notify();
    });
    driven.settle();

    driven.click("setup-name");
    driven.cx.simulate_input("Headphones");
    driven.click("setup-save");
    driven.settle();

    driven.click("find-a-setting");
    driven.cx.simulate_input("balance");
    driven.settle();

    let rail = driven.bounds_of("balance");
    let left_quarter = gpui::point(
        rail.origin.x + rail.size.width * 0.25,
        rail.origin.y + rail.size.height * 0.5,
    );

    driven.click_at(left_quarter);
    driven.until(|root, cx| root.player.read(cx).output_settings().balance.hundredths() < 0);

    driven.click("swap-channels-track");
    driven.until(|root, cx| {
        root.player.read(cx).output_settings().channel_swap == ChannelSwap::Swapped
    });

    driven.click("invert-polarity-1");
    driven
        .until(|root, cx| root.player.read(cx).output_settings().polarity == Polarity::InvertLeft);

    driven.root.update(&mut driven.cx, |root, cx| {
        root.settings_fields
            .read(cx)
            .finding
            .clone()
            .update(cx, |finding, cx| finding.clear(cx));
        cx.notify();
    });
    driven.settle();

    let moved_balance = driven.read(|root, cx| root.player.read(cx).output_settings().balance);

    driven.click("setup-standard");
    driven.until(|root, cx| {
        let settings = root.player.read(cx).output_settings();
        settings.balance == Balance::CENTER
            && settings.channel_swap == ChannelSwap::Normal
            && settings.polarity == Polarity::Normal
    });

    driven.click("setup-Headphones");
    driven.until(|root, cx| {
        let settings = root.player.read(cx).output_settings();
        settings.balance == moved_balance
            && settings.channel_swap == ChannelSwap::Swapped
            && settings.polarity == Polarity::InvertLeft
    });

    driven.root.update(&mut driven.cx, |root, cx| {
        root.put_back(crate::views::settings::Group::Balance, cx);
    });
    driven.until(|root, cx| {
        let settings = root.player.read(cx).output_settings();
        settings.balance == Balance::CENTER
            && settings.channel_swap == ChannelSwap::Normal
            && settings.polarity == Polarity::Normal
    });

    let written = stored.lock().clone();

    assert!(written.iter().any(|change| matches!(
        change,
        SettingChange::Store(Setting::OutputSetupsFor { setups, .. })
            if setups.chosen().is_some_and(|setup| {
                setup.processing.balance == moved_balance
                    && setup.processing.channel_swap == ChannelSwap::Swapped
                    && setup.processing.polarity == Polarity::InvertLeft
            })
    )));
}

#[gpui::test]
fn the_balance_controls_lay_out_and_keep_physical_left_and_right_in_english_and_hebrew(
    cx: &mut TestAppContext,
) {
    for (language, query) in [
        (resonate_words::Language::English, "balance"),
        (resonate_words::Language::Hebrew, "איזון"),
    ] {
        resonate_words::speak(language);

        let mut driven = Driven::hearing(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
            vec![a_surround_dac()],
        );

        driven.until(|root, cx| root.player.read(cx).sinks().len() == 1);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Settings, cx);
            root.settings_pane
                .update(cx, |pane, _| pane.shown.category = SettingsCategory::Output);
            cx.notify();
        });
        driven.settle();

        driven.click("find-a-setting");
        driven.cx.simulate_input(query);
        driven.settle();

        let rail = driven.bounds_of("balance");
        let swap = driven.bounds_of("swap-channels-track");
        let polarity = driven.bounds_of("invert-polarity-0");

        assert!(rail.size.width > gpui::px(0.0) && rail.size.height > gpui::px(0.0));
        assert!(swap.size.width > gpui::px(0.0) && swap.size.height > gpui::px(0.0));
        assert!(polarity.size.width > gpui::px(0.0) && polarity.size.height > gpui::px(0.0));

        let physical_left = gpui::point(
            rail.origin.x + rail.size.width * 0.25,
            rail.origin.y + rail.size.height * 0.5,
        );

        driven.click_at(physical_left);
        driven.until(|root, cx| root.player.read(cx).output_settings().balance.hundredths() < 0);
    }

    resonate_words::speak(resonate_words::Language::English);
}

#[gpui::test]
fn a_balance_still_held_as_the_output_is_learnt_is_kept_and_not_put_back(cx: &mut TestAppContext) {
    let mut driven = Driven::hearing(
        cx,
        Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        vec![a_surround_dac()],
    );

    driven.until(|root, cx| root.output_shown(cx).is_some());
    driven.root.update(&mut driven.cx, |root, cx| {
        root.set_pane(Pane::Settings, cx);
        root.settings_pane
            .update(cx, |pane, _| pane.shown.category = SettingsCategory::Output);
        cx.notify();
    });
    driven.settle();
    driven.click("find-a-setting");
    driven.cx.simulate_input("balance");
    driven.settle();

    let rail = driven.bounds_of("balance");
    let left_quarter = gpui::point(
        rail.origin.x + rail.size.width * 0.25,
        rail.origin.y + rail.size.height * 0.5,
    );

    driven.hover(left_quarter);
    driven.cx.simulate_mouse_down(
        left_quarter,
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    driven.until(|root, cx| root.player.read(cx).output_settings().balance.hundredths() < 0);

    let held = driven.read(|root, cx| root.player.read(cx).output_settings().balance);

    driven.root.update(&mut driven.cx, |root, cx| {
        let zone = root.zone_shown(cx);

        cx.update_global::<ResonateApp, _>(|global, _| global.setups.let_go_of(zone));
        root.wear_the_setup_of(zone, cx);
        root.send(Command::SetChannelSwap(ChannelSwap::Swapped), cx);
    });
    driven.until(|root, cx| {
        root.player.read(cx).output_settings().channel_swap == ChannelSwap::Swapped
    });

    let (playing, standard) = driven.read(|root, cx| {
        (
            root.player.read(cx).output_settings().balance,
            cx.global::<ResonateApp>()
                .setups
                .standard()
                .processing
                .balance,
        )
    });

    assert_eq!(playing, held);
    assert_eq!(standard, held);
}
