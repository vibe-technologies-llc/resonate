use std::sync::Arc;

use gpui::TestAppContext;
use resonate_core::{ChannelFold, ChannelLayout, SampleFormat, SampleRate, SetupName};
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
