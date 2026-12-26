use std::{sync::Arc, time::Duration};

use gpui::{
    App, Canvas, Context, Div, FontWeight, Pixels, Role, SharedString, Stateful, Window, canvas,
    div, prelude::*, px, rgb,
};
use resonate_core::{Recording, elapsed};
use resonate_library::{Library, Track};

use crate::{
    Drawn, RemoteKey, RemoteShown, RemoteZoneShown, ResonateApp, SyncedDevice, SyncedPlatform,
    Syncing,
    icons::{self, Icon},
    settings::Setting,
    theme,
    views::{
        hint::Names,
        kit::{self, EndsInAnEllipsis, Press, Reading as _},
        listing::Pictured,
        root::{RootView, framed_cover},
        scrollbar::Scrollbars,
        settings::SettingsPane,
        spoken::Spoken,
    },
    words,
};

pub(in crate::views) const READ_EVERY: Duration = Duration::from_secs(1);
const IDLE_READ_EVERY: Duration = Duration::from_secs(5);
pub(in crate::views) const QUIET_READS_HELD: u32 = 15;
const ROOM_MOVES_BY_AT_LEAST: Pixels = px(0.5);
const SHARE_OF_THE_WINDOW: f32 = 0.45;
const SIDEBAR_WIDTHS_AT_MOST: f32 = 2.0;

#[derive(Clone, PartialEq)]
pub(in crate::views) struct RemoteSong {
    device: SyncedDevice,
    zone: RemoteZoneShown,
    recording: Recording,
    track: Option<Track>,
    album: Option<String>,
    quiet_reads: u32,
}

enum Heard {
    Answered(Vec<RemoteSong>),
    Quiet,
}

impl RemoteSong {
    fn new(device: SyncedDevice, mut zone: RemoteZoneShown) -> Option<Self> {
        let song = zone.song.as_ref()?;
        let row = zone
            .playing
            .and_then(|playing| playing.checked_sub(zone.first_row))
            .and_then(|row| zone.rows.get(row));
        let recording = Recording {
            mbid: None,
            title: row.map_or_else(|| song.clone(), |row| row.title.clone()),
            artist: row.map_or_else(String::new, |row| row.artist.clone()),
            album: String::new(),
            length: zone.length,
        };

        zone.rows.clear();
        Some(Self {
            device,
            zone,
            recording,
            track: None,
            album: None,
            quiet_reads: 0,
        })
    }

    pub(in crate::views) const fn is_quiet(&self) -> bool {
        self.quiet_reads > 0
    }

    const fn press(&self) -> Press {
        if self.is_quiet() {
            Press::Greyed
        } else {
            Press::Takes
        }
    }

    fn held_quiet(&self) -> Option<Self> {
        (self.quiet_reads < QUIET_READS_HELD).then(|| Self {
            quiet_reads: self.quiet_reads + 1,
            ..self.clone()
        })
    }

    fn read_album(&mut self, library: &Library) -> resonate_library::Result<()> {
        let Some(cut) = library.resolve_recording(&self.recording)? else {
            return Ok(());
        };
        let Some(path) = cut.location.as_path() else {
            return Ok(());
        };

        self.track = library.track_at(path, cut.span)?;

        if let Some(album) = self.track.as_ref().and_then(|track| track.album_id) {
            self.album = library.album(album)?.map(|album| album.title);
        }
        Ok(())
    }
}

fn heard_from(syncing: &dyn Syncing, device: &SyncedDevice) -> Heard {
    match syncing.watch(&device.id) {
        RemoteShown::Zones(zones) => Heard::Answered(
            zones
                .into_iter()
                .filter_map(|zone| RemoteSong::new(device.clone(), zone))
                .collect(),
        ),
        RemoteShown::Refused => Heard::Answered(Vec::new()),
        RemoteShown::Waiting | RemoteShown::Expired(_) => Heard::Quiet,
    }
}

fn standing(previous: &[RemoteSong], heard: Vec<(String, Heard)>) -> Vec<RemoteSong> {
    heard
        .into_iter()
        .flat_map(|(device, heard)| match heard {
            Heard::Answered(songs) => songs,
            Heard::Quiet => previous
                .iter()
                .filter(|song| song.device.id == device)
                .filter_map(RemoteSong::held_quiet)
                .collect(),
        })
        .collect()
}

impl SettingsPane {
    pub(super) fn watch_remote_playback(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut watched: Vec<String> = Vec::new();
            let mut previous_syncing: Option<Arc<dyn Syncing>> = None;
            let mut previous_songs: Vec<RemoteSong> = Vec::new();
            let mut previous_stamp = None;
            let mut wait = READ_EVERY;

            loop {
                cx.background_executor().timer(wait).await;

                let Ok((mut songs, library, active)) = this.update(cx, |_, cx| {
                    let syncing = cx.global::<ResonateApp>().syncing.clone();

                    if let Some(previous) = previous_syncing.as_ref()
                        && syncing
                            .as_ref()
                            .is_none_or(|current| !Arc::ptr_eq(previous, current))
                    {
                        for id in watched.drain(..) {
                            previous.unwatch(&id);
                        }
                    }

                    let mut heard = Vec::new();

                    if let Some(syncing) = syncing.as_ref() {
                        let mut current = Vec::new();

                        for device in syncing
                            .shown()
                            .devices
                            .into_iter()
                            .filter(|device| !device.this)
                        {
                            if device.online {
                                current.push(device.id.clone());
                                heard.push((device.id.clone(), heard_from(&**syncing, &device)));
                            } else {
                                heard.push((device.id, Heard::Quiet));
                            }
                        }

                        for id in watched.iter().filter(|id| !current.contains(id)) {
                            syncing.unwatch(id);
                        }

                        watched = current;
                    }

                    let active = syncing.is_some();

                    previous_syncing = syncing;
                    (
                        standing(&previous_songs, heard),
                        Arc::clone(&cx.global::<ResonateApp>().library),
                        active,
                    )
                }) else {
                    break;
                };

                wait = if active { READ_EVERY } else { IDLE_READ_EVERY };

                if songs.is_empty() {
                    if !previous_songs.is_empty() {
                        previous_songs.clear();

                        if this
                            .update(cx, |this, cx| {
                                if !this.remotely.songs.is_empty() {
                                    this.remotely.songs.clear();
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }

                    continue;
                }

                let (enriched, stamp) = cx
                    .background_executor()
                    .spawn(async move {
                        let stamp = library.names_stamp();

                        for song in &mut songs {
                            if previous_stamp == Some(stamp)
                                && let Some(previous) = previous_songs
                                    .iter()
                                    .find(|previous| previous.recording == song.recording)
                            {
                                song.track.clone_from(&previous.track);
                                song.album.clone_from(&previous.album);
                            } else if let Err(error) = song.read_album(&library) {
                                tracing::warn!(%error, "a remote song's album could not be read");
                            }
                        }
                        (songs, stamp)
                    })
                    .await;

                previous_songs = enriched.clone();
                previous_stamp = Some(stamp);

                if this
                    .update(cx, |this, cx| {
                        if this.remotely.songs != enriched {
                            this.remotely.songs = enriched;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }

            if let Some(syncing) = previous_syncing {
                for id in watched {
                    syncing.unwatch(&id);
                }
            }
        })
        .detach();
    }
}

impl RootView {
    pub(super) fn remote_playback(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let remotely = &self.settings_pane.read(cx).remotely;

        remotely.controls.opening();

        if remotely.songs.is_empty() {
            return None;
        }

        let songs = remotely.songs.clone();
        let collapsed = remotely.collapsed;
        let room = self.room_for_the_cards(window, cx);
        let label = if collapsed {
            words::remote::expand()
        } else {
            words::remote::collapse()
        };

        let chevron = if collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };

        let mut heading = div()
            .id("toggle-other-devices")
            .debug_selector(|| "toggle-other-devices".to_owned())
            .named_as(Role::Button, words::remote::other_devices(), label)
            .when(super::spoken::listening(), |heading| {
                heading.aria_expanded(!collapsed)
            })
            .flex_in_reading_order()
            .items_center()
            .gap_2p5()
            .h(px(theme::sidebar_row()))
            .px_3()
            .rounded_lg()
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme::hover())))
            .names(label)
            .text_size(px(theme::text_sm()))
            .text_color(rgb(theme::muted()))
            .child(kit::level_mark(
                icons::icon(chevron, theme::pane_icon(), theme::muted())
                    .debug_selector(|| "other-devices-chevron".to_owned()),
                theme::pane_icon(),
            ))
            .child(
                kit::level(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .ends_in_an_ellipsis()
                        .child(words::remote::other_devices()),
                )
                .filling_the_row(),
            );
        let controls = &self.settings_pane.read(cx).remotely.controls;

        controls.captioned_by_its_name("toggle-other-devices", &mut heading);

        let handle = controls.at("toggle-other-devices", cx);
        let heading = Self::ringed(
            &handle,
            heading,
            |this, _, cx| this.fold_the_other_devices(cx),
            cx,
        );
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .py_1()
                .child(heading)
                .when(!collapsed, |panel| {
                    let cards: Vec<_> = songs
                        .iter()
                        .map(|song| self.remote_card(song, cx))
                        .collect();
                    let scroll = self.settings_pane.read(cx).remotely.scroll.clone();

                    panel.child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id("remote-devices")
                                    .debug_selector(|| "remote-devices".to_owned())
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .max_h(room)
                                    .overflow_y_scroll()
                                    .track_scroll(&scroll)
                                    .children(cards),
                            )
                            .child(Scrollbars::of(cx).vertical("remote-devices-scrollbar", scroll)),
                    )
                }),
        )
    }

    fn fold_the_other_devices(&mut self, cx: &mut Context<Self>) {
        let folded = self.settings_pane.update(cx, |pane, _| {
            pane.remotely.collapsed = !pane.remotely.collapsed;
            pane.remotely.collapsed
        });

        cx.update_global::<ResonateApp, _>(|global, _| global.other_devices_folded = folded);
        self.store(&Setting::OtherDevicesFolded(folded), cx);
        cx.notify();
    }

    fn room_for_the_cards(&self, window: &Window, cx: &App) -> Pixels {
        let remotely = &self.settings_pane.read(cx).remotely;
        let at_most = ((window.viewport_size().height
            - px(theme::header_height() + theme::transport_height()))
            * SHARE_OF_THE_WINDOW)
            .min(px(theme::sidebar_width() * SIDEBAR_WIDTHS_AT_MOST));
        let one_card = remotely
            .scroll
            .bounds_for_item(0)
            .map_or(px(0.0), |card| card.size.height);

        remotely
            .room_left
            .map_or(at_most, |left| left.max(one_card).min(at_most))
    }

    pub(super) fn leave_the_categories_their_room(&self, cx: &Context<Self>) -> Canvas<()> {
        let remotely = &self.settings_pane.read(cx).remotely;
        let open = !remotely.collapsed && !remotely.songs.is_empty();
        let was = remotely.room_left;
        let categories = self.window_scrolls.sidebar.clone();
        let cards = remotely.scroll.clone();
        let this = cx.entity().downgrade();

        canvas(
            |_, _, _| (),
            move |_, _, _, cx| {
                if !open {
                    return;
                }

                let Some(content) = categories.bounds_for_item(0) else {
                    return;
                };

                let left = categories.bounds().size.height + cards.bounds().size.height
                    - content.size.height;

                if was.is_some_and(|was| (was - left).abs() < ROOM_MOVES_BY_AT_LEAST) {
                    return;
                }

                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.settings_pane
                            .update(cx, |pane, _| pane.remotely.room_left = Some(left));
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn remote_card(&self, song: &RemoteSong, cx: &mut Context<Self>) -> Stateful<Div> {
        let at = song.zone.zone;
        let device = &song.device;
        let id = format!("remote-{}-{at}", device.id);
        let state = if song.zone.sounding {
            words::remote::playing()
        } else {
            words::remote::paused()
        };
        let mark = match device.platform {
            SyncedPlatform::Android | SyncedPlatform::Ios => Icon::Phone,
            SyncedPlatform::Linux
            | SyncedPlatform::Windows
            | SyncedPlatform::MacOs
            | SyncedPlatform::Other => Icon::Computer,
        };
        let colour = if song.zone.sounding {
            theme::accent()
        } else {
            theme::muted()
        };
        let cover = song.track.as_ref().map_or_else(
            || framed_cover(None, theme::now_playing_cover()),
            |track| {
                self.cover_sized(
                    Pictured::Track {
                        album: track.album_id,
                        file: &track.location,
                    },
                    Drawn::NowPlaying,
                    theme::now_playing_cover(),
                    cx,
                )
            },
        );
        let mut words = div()
            .id("remote-song-details")
            .read_plainly_as(|| {
                SharedString::from(format!(
                    "{}, {}, {state}",
                    song.recording.title, song.recording.artist
                ))
            })
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                remote_line(&song.recording.title, theme::text())
                    .text_size(px(theme::text_sm()))
                    .font_weight(FontWeight::MEDIUM),
            );

        if !song.recording.artist.is_empty() {
            words = words.child(remote_line(&song.recording.artist, theme::muted()));
        }

        if let Some(album) = &song.album {
            words = words.child(remote_line(album, theme::faint()));
        }

        let mut controls = div()
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .h(px(theme::row_control()))
            .gap_1();

        for (which, icon, label, key) in [
            (
                "previous",
                Icon::Previous,
                words::remote::previous_song(),
                RemoteKey::Previous,
            ),
            (
                "toggle",
                if song.zone.sounding {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                if song.zone.sounding {
                    words::remote::pause()
                } else {
                    words::remote::play()
                },
                RemoteKey::Toggle,
            ),
            (
                "next",
                Icon::Next,
                words::remote::next_song(),
                RemoteKey::Next,
            ),
        ] {
            let named = format!("{id}-{which}");
            let saying = words::remote::ControlOn {
                device: &device.name,
                label,
                zone: &song.zone.name,
            }
            .said();

            let press = song.press();
            let mut button = match (press, key) {
                (Press::Takes, RemoteKey::Toggle) => {
                    kit::lit_mark(SharedString::from(named.clone()), icon, saying)
                        .rounded_full()
                        .bg(kit::mark_wash(theme::accent()))
                }

                _ => kit::icon_button_when(press, SharedString::from(named.clone()), icon, saying),
            };

            if press == Press::Greyed {
                controls = controls.child(button);
                continue;
            }

            let handle = self.settings_pane.read(cx).remotely.controls.at(&named, cx);

            self.settings_pane
                .read(cx)
                .remotely
                .controls
                .captioned_by_its_name(&named, &mut button);

            let device = device.id.clone();

            controls = controls.child(Self::ringed(
                &handle,
                button,
                move |this, _, cx| this.press_on_the_device(&device, at, key, None, cx),
                cx,
            ));
        }

        let place = song.zone.length.map_or_else(
            || elapsed::clock(song.zone.position),
            |length| {
                format!(
                    "{} / {}",
                    elapsed::clock(song.zone.position),
                    elapsed::clock(length)
                )
            },
        );
        div()
            .id(SharedString::from(id))
            .named_as(Role::Group, &device.name, &song.zone.name)
            .flex()
            .flex_none()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_lg()
            .bg(rgb(theme::raised()))
            .border_1()
            .border_color(rgb(theme::soft_edge()))
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_2()
                    .child(icons::icon(mark, theme::menu_icon(), colour))
                    .child(remote_line(&device.name, theme::muted()).flex_1().min_w_0())
                    .child(remote_line(state, colour).flex_none()),
            )
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_2p5()
                    .child(cover)
                    .child(words),
            )
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .justify_between()
                    .h(px(theme::row_control()))
                    .w_full()
                    .gap_1()
                    .child(
                        kit::figure(place)
                            .flex_in_reading_order()
                            .items_center()
                            .h(px(theme::row_control())),
                    )
                    .child(controls),
            )
    }
}

fn remote_line(text: &str, colour: u32) -> Div {
    div()
        .text_size(px(theme::text_xs()))
        .text_color(rgb(colour))
        .truncate()
        .ends_in_an_ellipsis()
        .child(SharedString::from(text.to_owned()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        RemoteRowShown,
        driven::{Driven, Folder},
        settings::SettingChange,
    };

    pub(crate) fn song() -> RemoteSong {
        song_on(7)
    }

    pub(crate) fn song_on(zone: u32) -> RemoteSong {
        RemoteSong::new(
            SyncedDevice {
                id: "phone".to_owned(),
                name: "Phone".to_owned(),
                platform: SyncedPlatform::Android,
                online: true,
                nearby: true,
                this: false,
            },
            RemoteZoneShown {
                zone,
                name: "Headphones".to_owned(),
                song: Some("Slow Water — Example Band".to_owned()),
                playing: Some(501),
                first_row: 500,
                length: Some(Duration::from_secs(1)),
                rows: vec![
                    RemoteRowShown {
                        title: "Time".to_owned(),
                        ..RemoteRowShown::default()
                    },
                    RemoteRowShown {
                        title: "Slow Water".to_owned(),
                        artist: "Example Band".to_owned(),
                        ..RemoteRowShown::default()
                    },
                ],
                ..RemoteZoneShown::default()
            },
        )
        .expect("a song in a mirrored window")
    }

    fn playing_elsewhere(driven: &mut Driven, songs: Vec<RemoteSong>) {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.settings_pane
                .update(cx, |pane, _| pane.remotely.songs = songs);
            cx.notify();
        });
        driven.settle();
        driven.settle();
    }

    fn folded(driven: &mut Driven) -> bool {
        driven.read(|root, cx| root.settings_pane.read(cx).remotely.collapsed)
    }

    fn cards_tall(driven: &mut Driven) -> Pixels {
        driven.bounds_of("remote-devices").size.height
    }

    fn one_card_tall(driven: &mut Driven) -> Pixels {
        driven.read(|root, cx| {
            root.settings_pane
                .read(cx)
                .remotely
                .scroll
                .bounds_for_item(0)
                .expect("a card drawn")
                .size
                .height
        })
    }

    fn categories_scroll_by(driven: &mut Driven) -> Pixels {
        driven.read(|root, _| root.window_scrolls.sidebar.max_offset().y)
    }

    fn resized_to(driven: &mut Driven, height: f32) {
        driven
            .cx
            .simulate_resize(gpui::size(px(crate::driven::WIDE), px(height)));
        driven.settle();
        driven.settle();
    }

    fn fold_stored(recorded: &parking_lot::Mutex<Vec<SettingChange>>, folded: bool) -> bool {
        recorded
            .lock()
            .contains(&SettingChange::Store(Setting::OtherDevicesFolded(folded)))
    }

    #[gpui::test]
    fn the_other_devices_card_stands_while_songs_play_elsewhere_and_stays_folded_as_they_change(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut driven = Driven::open(cx, Arc::new(Library::open_in_memory().expect("a catalog")));

        driven.settle();

        assert!(driven.cx.debug_bounds("toggle-other-devices").is_none());

        playing_elsewhere(&mut driven, vec![song()]);

        assert!(driven.cx.debug_bounds("remote-devices").is_some());
        assert!(!folded(&mut driven));

        driven.click("toggle-other-devices");
        playing_elsewhere(&mut driven, vec![song(), song_on(8)]);

        assert!(folded(&mut driven));
        assert!(driven.cx.debug_bounds("remote-devices").is_none());

        playing_elsewhere(&mut driven, Vec::new());

        assert!(driven.cx.debug_bounds("toggle-other-devices").is_none());

        playing_elsewhere(&mut driven, vec![song()]);

        assert!(folded(&mut driven));

        driven.click("toggle-other-devices");

        assert!(!folded(&mut driven));
        assert!(driven.cx.debug_bounds("remote-devices").is_some());
    }

    #[gpui::test]
    fn the_other_devices_heading_stands_its_chevron_on_the_margin_of_the_rows_beneath(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut driven = Driven::open(cx, Arc::new(Library::open_in_memory().expect("a catalog")));

        playing_elsewhere(&mut driven, vec![song()]);

        for _ in 0..2 {
            let heading = driven.bounds_of("toggle-other-devices");
            let chevron = driven.bounds_of("other-devices-chevron");
            let margin = driven.cx.update(|window, _| window.rem_size()) * 0.75;

            assert!((chevron.left() - heading.left() - margin).abs() <= px(1.0));

            driven.click("toggle-other-devices");
        }
    }

    #[gpui::test]
    fn other_devices_are_folded_and_opened_by_the_heading_and_the_fold_is_kept_for_the_next_run(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut driven = Driven::open(cx, Arc::new(Library::open_in_memory().expect("a catalog")));

        let recorded = crate::driven::recording_what_is_stored(&mut driven);

        playing_elsewhere(&mut driven, vec![song()]);

        assert!(driven.cx.debug_bounds("remote-devices").is_some());

        driven.click("toggle-other-devices");
        driven.until(|_, _| fold_stored(&recorded, true));

        assert!(folded(&mut driven));
        assert!(driven.cx.debug_bounds("remote-devices").is_none());
        assert!(driven.read(|_, cx| cx.global::<ResonateApp>().other_devices_folded));

        let root = driven.root.clone();
        let next_run = driven.cx.update(|_, cx| {
            let category = root.read(cx).settings_pane.read(cx).shown.category;

            cx.new(|cx| SettingsPane::new(category, cx))
        });

        assert!(
            driven
                .cx
                .update(|_, cx| next_run.read(cx).remotely.collapsed)
        );

        let handle = driven.read(|root, cx| {
            root.settings_pane
                .read(cx)
                .remotely
                .controls
                .at("toggle-other-devices", cx)
        });

        driven.cx.update(|window, cx| handle.focus(window, cx));
        driven.cx.simulate_keystrokes("enter");
        driven.until(|_, _| fold_stored(&recorded, false));

        assert!(!folded(&mut driven));
        assert!(driven.cx.debug_bounds("remote-devices").is_some());
        assert!(!driven.read(|_, cx| cx.global::<ResonateApp>().other_devices_folded));
    }

    #[gpui::test]
    fn devices_without_room_give_way_to_the_categories_down_to_one_card_and_never_fold(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut driven = Driven::open(cx, Arc::new(Library::open_in_memory().expect("a catalog")));

        playing_elsewhere(&mut driven, vec![song_on(1), song_on(2), song_on(3)]);

        let whole = cards_tall(&mut driven);
        let one_card = one_card_tall(&mut driven);
        let spare = driven.read(|root, _| {
            let categories = &root.window_scrolls.sidebar;

            categories.bounds().size.height
                - categories
                    .bounds_for_item(0)
                    .expect("the categories")
                    .size
                    .height
        });

        assert!(whole > one_card * 2.0);
        assert!(spare > px(0.0));
        assert_eq!(categories_scroll_by(&mut driven), px(0.0));

        let height = crate::driven::TALL - f32::from(spare) - f32::from(whole) / 2.0;

        resized_to(&mut driven, height);

        let given_way = cards_tall(&mut driven);

        assert!(!folded(&mut driven));
        assert!((given_way - whole / 2.0).abs() <= px(1.0));
        assert!(categories_scroll_by(&mut driven) <= px(1.0));
        assert!(driven.bounds_of("tab-settings").bottom() <= px(height));

        driven.click("tab-settings");
        driven.settle();

        assert!(!folded(&mut driven));
        assert!(driven.cx.debug_bounds("remote-devices").is_some());

        resized_to(&mut driven, height - f32::from(whole));

        assert!(!folded(&mut driven));
        assert!((cards_tall(&mut driven) - one_card).abs() <= px(1.0));
        assert!(categories_scroll_by(&mut driven) > px(0.0));

        resized_to(&mut driven, crate::driven::TALL);

        assert!(!folded(&mut driven));
        assert!((cards_tall(&mut driven) - whole).abs() <= px(1.0));
        assert_eq!(categories_scroll_by(&mut driven), px(0.0));
    }

    #[test]
    fn a_device_gone_quiet_keeps_its_cards_greyed_for_a_while_and_one_that_answers_is_taken_at_its_word()
     {
        let quiet =
            |previous: &[RemoteSong]| standing(previous, vec![("phone".to_owned(), Heard::Quiet)]);

        let live = standing(
            &[],
            vec![("phone".to_owned(), Heard::Answered(vec![song()]))],
        );

        assert_eq!(live.len(), 1);
        assert!(!live[0].is_quiet());
        assert_eq!(live[0].press(), Press::Takes);

        let mut held = live.clone();

        for _ in 0..QUIET_READS_HELD {
            held = quiet(&held);

            assert_eq!(held.len(), 1);
            assert!(held[0].is_quiet());
            assert_eq!(held[0].press(), Press::Greyed);
            assert_eq!(held[0].recording, live[0].recording);
        }

        let back = standing(
            &held,
            vec![("phone".to_owned(), Heard::Answered(vec![song()]))],
        );

        assert!(quiet(&held).is_empty());
        assert!(!back[0].is_quiet());
        assert!(
            standing(
                &live,
                vec![("phone".to_owned(), Heard::Answered(Vec::new()))]
            )
            .is_empty()
        );
        assert!(standing(&live, Vec::new()).is_empty());
        assert!(standing(&live, vec![("desk".to_owned(), Heard::Quiet)]).is_empty());
        assert!(quiet(&[]).is_empty());
    }

    #[test]
    fn a_remote_song_reads_the_playing_row_relative_to_the_mirrored_window() {
        let song = song();

        assert_eq!(song.recording.title, "Slow Water");
        assert_eq!(song.recording.artist, "Example Band");

        let mut outside = song.zone.clone();

        outside.playing = Some(499);

        let outside = RemoteSong::new(song.device.clone(), outside).expect("a billed song");

        assert_eq!(outside.recording.title, "Slow Water — Example Band");
        assert!(outside.recording.artist.is_empty());

        let mut idle = song.zone;

        idle.song = None;

        assert!(RemoteSong::new(song.device, idle).is_none());
    }

    #[test]
    fn a_remote_song_finds_its_local_album_and_leaves_an_unheld_recording_unpictured() {
        let library = Library::open_in_memory().expect("a catalog");
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[
                (b"INAM", "Slow Water"),
                (b"IART", "Example Band"),
                (b"IPRD", "Low Tide"),
            ],
        );
        Driven::scanned(&library, &folder);

        let mut held = song();

        held.read_album(&library).expect("the matched album");

        assert_eq!(held.album.as_deref(), Some("Low Tide"));
        assert!(held.track.is_some());

        let mut unheld = song();

        unheld.recording.artist = "Another artist".to_owned();
        unheld.read_album(&library).expect("an unheld recording");

        assert!(unheld.album.is_none());
        assert!(unheld.track.is_none());
    }
}
