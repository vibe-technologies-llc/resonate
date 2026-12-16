use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, MouseButton, Pixels, Point, Role, SharedString, Subscription,
    Task, Window, div, prelude::*, px, rgb,
};
use resonate_core::{KeptZone, Volume, ZoneId, ZoneName};
use resonate_engine::{Command, Error, Keeping, Listening, NodeName, PlaybackState, Zone, Zones};

use crate::{
    Notice, PlayerModel, ResonateApp,
    app::Moved,
    icons::{self, Icon},
    theme, toast,
    views::{
        hint::Names as _,
        kit::{self, EndsInAnEllipsis as _},
        menu::{self, Menu},
        root::RootView,
        spoken::Spoken as _,
    },
    words,
};

const SWITCHER: &str = "zones";
const SWITCHER_GROUP: &str = "zone-switcher";
const NAME_SHOWN_AT_MOST: f32 = 120.0;
const NAMING_FIELD_WIDTH: f32 = 140.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) id: ZoneId,
    pub(crate) name: ZoneName,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SpotifyEntry {
    #[default]
    Absent,
    Offered,
    Chosen,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Switcher {
    shown: Vec<Shown>,
    selected: ZoneId,
    spotify: SpotifyEntry,
}

impl Switcher {
    pub(crate) fn of(zones: impl IntoIterator<Item = (ZoneId, ZoneName)>) -> Self {
        let mut shown: Vec<Shown> = zones
            .into_iter()
            .map(|(id, name)| Shown { id, name })
            .collect();

        shown.sort_by_key(|zone| zone.id);

        Self {
            shown,
            selected: ZoneId::FIRST,
            spotify: SpotifyEntry::Absent,
        }
    }

    pub(crate) fn offering_spotify(&mut self, offered: bool) -> bool {
        let now = match (offered, self.spotify) {
            (false, _) => SpotifyEntry::Absent,
            (true, SpotifyEntry::Absent) => SpotifyEntry::Offered,
            (true, held) => held,
        };

        std::mem::replace(&mut self.spotify, now) != now
    }

    pub(crate) fn choose_spotify(&mut self) -> bool {
        if self.spotify != SpotifyEntry::Offered {
            return false;
        }
        self.spotify = SpotifyEntry::Chosen;
        true
    }

    pub(crate) fn spotify_offered(&self) -> bool {
        self.spotify != SpotifyEntry::Absent
    }

    pub(crate) fn spotify_chosen(&self) -> bool {
        self.spotify == SpotifyEntry::Chosen
    }

    pub(crate) fn listing(&self) -> bool {
        self.several() || self.spotify_offered()
    }

    fn entries(&self) -> usize {
        self.shown.len() + usize::from(self.spotify_offered())
    }

    pub(crate) const fn selected(&self) -> ZoneId {
        self.selected
    }

    pub(crate) fn shown(&self) -> &[Shown] {
        &self.shown
    }

    pub(crate) fn several(&self) -> bool {
        self.shown.len() > 1
    }

    pub(crate) fn name_of(&self, id: ZoneId) -> Option<&ZoneName> {
        self.shown
            .iter()
            .find(|zone| zone.id == id)
            .map(|zone| &zone.name)
    }

    pub(crate) fn select(&mut self, id: ZoneId) -> bool {
        if self.name_of(id).is_none() {
            return false;
        }

        let left_spotify = self.spotify_chosen();

        if left_spotify {
            self.spotify = SpotifyEntry::Offered;
        }
        if id == self.selected {
            return left_spotify;
        }
        self.selected = id;
        true
    }

    pub(crate) fn added(&mut self, id: ZoneId, name: ZoneName) {
        if self.spotify_chosen() {
            self.spotify = SpotifyEntry::Offered;
        }
        if self.name_of(id).is_none() {
            self.shown.push(Shown { id, name });
            self.shown.sort_by_key(|zone| zone.id);
        }
        self.selected = id;
    }

    pub(crate) fn removed(&mut self, id: ZoneId) -> bool {
        if id.is_first() {
            return false;
        }

        let Some(at) = self.shown.iter().position(|zone| zone.id == id) else {
            return false;
        };

        self.shown.remove(at);
        if self.selected == id {
            self.selected = self
                .shown
                .get(at.saturating_sub(1))
                .map_or(ZoneId::FIRST, |zone| zone.id);
        }
        true
    }

    pub(crate) fn before(&self, id: ZoneId) -> ZoneId {
        self.shown
            .iter()
            .take_while(|zone| zone.id != id)
            .last()
            .map_or(ZoneId::FIRST, |zone| zone.id)
    }

    pub(crate) fn renamed(&mut self, id: ZoneId, name: ZoneName) -> bool {
        match self.shown.iter_mut().find(|zone| zone.id == id) {
            Some(zone) if zone.name != name => {
                zone.name = name;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn elsewhere(&self) -> impl Iterator<Item = &Shown> {
        let chosen = self.spotify_chosen();

        self.shown
            .iter()
            .filter(move |zone| !chosen && zone.id != self.selected)
    }

    pub(crate) fn moving_to(&self, id: ZoneId) -> Option<String> {
        self.name_of(id)
            .map(|name| words::zones::move_playback_to(name.as_str()))
    }

    pub(crate) fn moved_to(&self, id: ZoneId) -> String {
        match self.name_of(id) {
            Some(name) => words::zones::playing_in(name.as_str()),
            None => words::zones::playing_in_the_other_zone().to_owned(),
        }
    }

    pub(crate) fn can_remove(&self) -> bool {
        !self.selected.is_first() && !self.spotify_chosen()
    }

    pub(crate) fn label(&self) -> Option<SharedString> {
        if self.spotify_chosen() {
            return Some(SharedString::new_static(words::zones::spotify()));
        }
        self.listing()
            .then(|| self.name_of(self.selected))
            .flatten()
            .map(|name| SharedString::from(name.as_str().to_owned()))
    }

    pub(crate) fn saying(&self) -> String {
        let count = self.entries();

        if self.spotify_chosen() {
            return words::zones::ZoneSaying {
                at: count,
                count,
                zone: words::zones::spotify(),
            }
            .said();
        }

        let at = self
            .shown
            .iter()
            .position(|zone| zone.id == self.selected)
            .map_or(1, |at| at + 1);
        match self.name_of(self.selected) {
            Some(name) if self.listing() => words::zones::ZoneSaying {
                at,
                count,
                zone: name.as_str(),
            }
            .said(),
            _ => words::zones::zones_saying().to_owned(),
        }
    }

    pub(crate) fn kept(
        &self,
        id: ZoneId,
        device: Option<&NodeName>,
        volume: Volume,
    ) -> Option<KeptZone> {
        let name = self.name_of(id)?.clone();
        Some(match id.is_first() {
            true => KeptZone {
                id,
                name,
                device: None,
                volume: None,
            },
            false => KeptZone {
                id,
                name,
                device: device.map(|device| device.as_str().into()),
                volume: Some(volume),
            },
        })
    }
}

pub(crate) struct ZoneShown {
    pub(crate) id: ZoneId,
    pub(crate) player: Entity<PlayerModel>,
    pub(crate) listening: Listening,
    pub(crate) resuming: Keeping,
    pub(crate) kept: Option<KeptZone>,
    _watched: Subscription,
}

pub(crate) fn refusal(error: &Error, switcher: &Switcher) -> String {
    match error {
        Error::DeviceHeld { by } => match switcher.name_of(*by) {
            Some(zone) => words::zones::device_held_by(zone.as_str()),
            None => words::zones::device_held_by_another_zone().to_owned(),
        },
        Error::NothingToHandOver { .. } => words::zones::nothing_to_hand_over().to_owned(),
        Error::HandoverUnheard { zone } => match switcher.name_of(*zone) {
            Some(zone) => words::zones::handover_unheard_by(zone.as_str()),
            None => words::zones::handover_unheard_by_the_other_zone().to_owned(),
        },
        other => toast::would_not_do(Command::Stop.kind(), other.cause()),
    }
}

impl RootView {
    pub(crate) fn zones(cx: &gpui::App) -> Arc<Zones> {
        Arc::clone(&cx.global::<ResonateApp>().zones)
    }

    pub(crate) fn watch_the_zone(zone: &Zone, cx: &mut Context<Self>) -> ZoneShown {
        let id = zone.id;
        let player = Arc::clone(&zone.player);
        let model = cx.new(|cx| PlayerModel::new(player, cx));

        let watched = cx.observe(&model, move |this, player, cx| {
            this.zone_moved(id, &player, cx);
        });

        ZoneShown {
            id,
            player: model,
            listening: Listening::default(),
            resuming: Keeping::default(),
            kept: None,
            _watched: watched,
        }
    }

    fn zone_moved(&mut self, id: ZoneId, player: &Entity<PlayerModel>, cx: &mut Context<Self>) {
        let playing = self
            .zones
            .iter()
            .any(|zone| zone.player.read(cx).state().playback == PlaybackState::Playing);

        self.library
            .update(cx, |library, _| library.heard_playing(playing));
        self.count_a_play(id, player, cx);
        self.keep_the_queue(id, player, cx);
        self.keep_the_zone(id, player, cx);
        self.carry_bindings_to_renamed_sinks(player, cx);
        if id != self.switcher.selected() {
            return;
        }

        self.follow_the_queue_reach(cx);
        self.follow_the_playing_row(player, cx);
        self.look_for_lyrics(cx);
        match player.read(cx).moved() {
            Moved::Clock => self
                .parts
                .the_clock_moved(self.pane.follows_the_clock(), cx),
            Moved::More => cx.notify(),
        }
    }

    fn keep_the_zone(&mut self, id: ZoneId, player: &Entity<PlayerModel>, cx: &mut Context<Self>) {
        if !self.library.read(cx).resumes() {
            return;
        }

        let kept = {
            let model = player.read(cx);
            self.switcher.kept(
                id,
                model.output_settings().sink.as_ref(),
                model.state().volume,
            )
        };
        let Some(shown) = self.zones.iter_mut().find(|zone| zone.id == id) else {
            return;
        };

        if kept.is_none() || shown.kept == kept {
            return;
        }
        shown.kept.clone_from(&kept);

        if let Some(kept) = kept {
            self.library
                .update(cx, |library, cx| library.keep_the_zone(kept, cx));
        }
    }

    pub(crate) fn show_zone(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        let Some(player) = self
            .zones
            .iter()
            .find(|zone| zone.id == id)
            .map(|zone| zone.player.clone())
        else {
            return;
        };

        self.keep_the_volume(cx);
        self.rails.volume_settled = Task::ready(());

        let was_spotify = self.switcher.spotify_chosen();

        self.switcher.select(id);
        if was_spotify {
            self.leave_the_rails(cx);
        }
        if player.entity_id() == self.player.entity_id() {
            return;
        }

        self.player.read(cx).listen_in(false);
        self.player = player;
        self.player.read(cx).listen_in(true);

        let shown = self.player.clone();

        self.visualiser
            .update(cx, |visualiser, cx| visualiser.follow(shown, cx));
        self.rails.volume_aimed = None;
        self.rails.muted_from = None;
        self.rails.grabbed = None;
        self.set_reach(None, cx);
        self.typing.landed_by_a_jump = None;
        self.rails.seek_pointed = None;
        self.queue.update(cx, |queue, _| queue.another_zone_shown());
        cx.notify();
    }

    pub(crate) fn add_a_zone(&mut self, cx: &mut Context<Self>) {
        let zones = Self::zones(cx);
        let adding = cx.background_executor().spawn(async move { zones.add() });

        cx.spawn(async move |this, cx| {
            let added = adding.await;
            let _ = this.update(cx, |this, cx| match added {
                Ok(zone) => this.zone_added(&zone, cx),
                Err(error) => {
                    tracing::warn!(%error, "a zone could not be added");

                    let said = refusal(&error, &this.switcher);

                    toast::tell(Notice::Trouble(said), cx);
                }
            });
        })
        .detach();
    }

    fn zone_added(&mut self, zone: &Zone, cx: &mut Context<Self>) {
        let shown = Self::watch_the_zone(zone, cx);

        self.zones.push(shown);
        self.zones.sort_by_key(|zone| zone.id);
        self.switcher.added(zone.id, zone.name.clone());
        self.show_zone(zone.id, cx);

        let player = self.player.clone();

        self.keep_the_zone(zone.id, &player, cx);
        toast::tell(
            Notice::Done(words::zones::zone_added(zone.name.as_str())),
            cx,
        );
    }

    pub(crate) fn remove_the_zone(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        if self.switcher.selected() == id {
            let back = self.switcher.before(id);

            self.show_zone(back, cx);
        }
        if !self.switcher.removed(id) {
            return;
        }
        self.zones.retain(|zone| zone.id != id);
        self.library
            .update(cx, |library, cx| library.forget_the_zone(id, cx));

        let zones = Self::zones(cx);
        let together = cx.global::<ResonateApp>().together.clone();

        cx.background_executor()
            .spawn(async move {
                if let Some(together) = together {
                    crate::together::leave_a_party_seated_on(together.as_ref(), id);
                }
                if let Err(error) = zones.remove(id) {
                    tracing::warn!(%error, zone = %id, "a zone could not be taken away");
                }
            })
            .detach();
        cx.notify();
    }

    pub(crate) fn move_playback_to(&mut self, to: ZoneId, cx: &mut Context<Self>) {
        let from = self.switcher.selected();
        let zones = Self::zones(cx);

        let handing = cx.background_executor().spawn(async move {
            zones
                .hand_over(from, to)
                .and_then(|handover| handover.wait())
        });

        self.show_zone(to, cx);
        cx.spawn(async move |this, cx| {
            let handed = handing.await;
            let _ = this.update(cx, |this, cx| match handed {
                Ok(()) => toast::tell(Notice::Done(this.switcher.moved_to(to)), cx),
                Err(error) => {
                    tracing::warn!(%error, from = %from, to = %to, "playback was not moved");
                    if this.switcher.selected() == to {
                        this.show_zone(from, cx);
                    }
                    toast::tell(Notice::Trouble(refusal(&error, &this.switcher)), cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn name_the_zone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.switcher.selected();
        let held = self
            .switcher
            .name_of(selected)
            .map(ToString::to_string)
            .unwrap_or_default();

        self.naming_the_zone = Some(selected);
        self.typed.zone_name.update(cx, |field, cx| {
            field.set_text(held, cx);
            field.take_focus_and_select(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn zone_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.naming_the_zone else {
            return;
        };
        let Some(name) = ZoneName::given(self.typed.zone_name.read(cx).text()) else {
            self.stop_naming_the_zone(window, cx);
            return;
        };

        if self.switcher.renamed(id, name.clone())
            && let Err(error) = Self::zones(cx).rename(id, name)
        {
            tracing::warn!(%error, zone = %id, "a zone could not be renamed");
        }
        if let Some(player) = self
            .zones
            .iter()
            .find(|zone| zone.id == id)
            .map(|zone| zone.player.clone())
        {
            self.keep_the_zone(id, &player, cx);
        }
        self.stop_naming_the_zone(window, cx);
    }

    pub(crate) fn stop_naming_the_zone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming_the_zone.take().is_none() {
            return;
        }
        self.typed.zone_name.update(cx, |field, cx| field.clear(cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn route_to(&mut self, sink: Option<NodeName>, cx: &mut Context<Self>) {
        let routed = Self::zones(cx).send(self.switcher.selected(), Command::SetSink(sink.clone()));
        match routed {
            Ok(()) => self.store(&crate::Setting::Sink(sink), cx),
            Err(error) => {
                tracing::warn!(%error, "a device was refused");

                let said = refusal(&error, &self.switcher);

                toast::tell(Notice::Trouble(said), cx);
            }
        }
    }

    pub(crate) fn zone_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.naming_the_zone.is_some() {
            return kit::framed_field("zone-naming", true)
                .w(px(NAMING_FIELD_WIDTH))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    this.stop_naming_the_zone(window, cx);
                }))
                .child(self.typed.zone_name.clone())
                .into_any_element();
        }

        let label = self.switcher.label();
        let saying = self.switcher.saying();
        let several = self.switcher.listing();

        let control = div()
            .id(SWITCHER)
            .group(SWITCHER_GROUP)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1p5()
            .h(px(theme::toggle_control()))
            .min_w(px(theme::toggle_control()))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme::hover())))
            .when(several, |button| button.bg(kit::mark_wash(theme::accent())))
            .child(match several {
                true => icons::icon(Icon::Volume, theme::toggle_icon(), theme::accent()),
                false => icons::lit_on_hover(
                    icons::icon(Icon::Volume, theme::toggle_icon(), theme::muted()),
                    SWITCHER_GROUP,
                ),
            })
            .when_some(label, |button, label| {
                button.child(
                    div()
                        .max_w(px(NAME_SHOWN_AT_MOST))
                        .text_size(px(theme::text_sm()))
                        .text_color(rgb(theme::accent()))
                        .ends_in_an_ellipsis()
                        .child(label),
                )
            })
            .child(icons::icon(
                Icon::ChevronDown,
                theme::toggle_icon() * 0.75,
                theme::faint(),
            ))
            .said_as(Role::Button, &saying)
            .names(saying)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        let control = self.in_the_standing_ring_at(
            SWITCHER,
            control,
            |this, at, cx| {
                let menu = this.zone_menu(at);

                this.open_a_menu(menu, cx);
            },
            cx,
        );

        menu::opens_a_menu(control, |this, at, _| this.zone_menu(at), cx).into_any_element()
    }

    pub(crate) fn zone_menu(&self, at: Point<Pixels>) -> Menu {
        let mut menu = Menu::at(at);

        for zone in self.switcher.shown() {
            let id = zone.id;
            let icon = match id == self.switcher.selected() && !self.switcher.spotify_chosen() {
                true => Icon::Check,
                false => Icon::Volume,
            };

            menu = menu.does(icon, zone.name.to_string(), move |this, _, cx| {
                this.show_zone(id, cx);
            });
        }
        if self.switcher.spotify_offered() {
            let icon = match self.switcher.spotify_chosen() {
                true => Icon::Check,
                false => Icon::Volume,
            };

            menu = menu.does(icon, words::zones::spotify().to_owned(), |this, _, cx| {
                this.show_spotify(cx);
            });
        }

        let selected = self.switcher.selected();

        if self.switcher.several() && !self.switcher.spotify_chosen() {
            menu = menu.apart();
            for zone in self.switcher.elsewhere() {
                let id = zone.id;
                let Some(said) = self.switcher.moving_to(id) else {
                    continue;
                };

                menu = menu.does(Icon::Export, said, move |this, _, cx| {
                    this.move_playback_to(id, cx);
                });
            }
        }
        menu = menu
            .apart()
            .does(Icon::Plus, words::zones::add_a_zone(), |this, _, cx| {
                this.add_a_zone(cx)
            })
            .does(
                Icon::Rename,
                words::zones::rename_the_zone(),
                |this, window, cx| {
                    this.name_the_zone(window, cx);
                },
            );
        match self.switcher.can_remove() {
            true => menu.does(
                Icon::Delete,
                words::zones::remove_the_zone(),
                move |this, _, cx| {
                    this.remove_the_zone(selected, cx);
                },
            ),
            false => menu,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> ZoneName {
        ZoneName::given(name).expect("a name")
    }

    fn zone(raw: u32) -> ZoneId {
        ZoneId::new(raw).expect("a zone number")
    }

    fn three() -> Switcher {
        Switcher::of([
            (zone(3), named("Study")),
            (ZoneId::FIRST, named("Zone 1")),
            (zone(2), named("Kitchen")),
        ])
    }

    #[test]
    fn the_switcher_opens_on_the_first_zone_with_every_zone_in_number_order() {
        let switcher = three();

        assert_eq!(switcher.selected(), ZoneId::FIRST);
        assert_eq!(
            switcher
                .shown()
                .iter()
                .map(|zone| zone.id.get())
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(switcher.several());
        assert!(!switcher.can_remove());
    }

    #[test]
    fn selecting_a_zone_moves_the_switcher_and_an_unknown_or_the_same_one_does_nothing() {
        let mut switcher = three();

        assert!(switcher.select(zone(2)));
        assert!(!switcher.select(zone(2)));
        assert!(!switcher.select(zone(9)));
        assert_eq!(switcher.selected(), zone(2));
        assert!(switcher.can_remove());
        assert_eq!(switcher.label().as_deref(), Some("Kitchen"));
        assert_eq!(
            switcher.saying(),
            "Zone: Kitchen, 2 of 3. Each zone plays its own queue to its own device"
        );
    }

    #[test]
    fn a_zone_added_is_shown_in_its_place_and_selected() {
        let mut switcher = Switcher::of([(ZoneId::FIRST, named("Zone 1"))]);

        assert_eq!(switcher.label(), None);

        switcher.added(zone(2), ZoneName::first_given_to(zone(2)));

        assert_eq!(switcher.selected(), zone(2));
        assert_eq!(switcher.label().as_deref(), Some("Zone 2"));
    }

    #[test]
    fn removing_the_selected_zone_falls_back_to_the_one_before_and_the_first_is_never_removed() {
        let mut switcher = three();

        switcher.select(zone(3));

        assert_eq!(switcher.before(zone(3)), zone(2));
        assert_eq!(switcher.before(ZoneId::FIRST), ZoneId::FIRST);
        assert!(!switcher.removed(ZoneId::FIRST));
        assert!(switcher.removed(zone(3)));
        assert_eq!(switcher.selected(), zone(2));
        assert!(!switcher.removed(zone(3)));
        assert!(switcher.removed(zone(2)));
        assert_eq!(switcher.selected(), ZoneId::FIRST);
        assert!(!switcher.several());
    }

    #[test]
    fn renaming_holds_the_new_name_and_a_rename_to_the_same_name_is_nothing() {
        let mut switcher = three();

        assert!(switcher.renamed(zone(2), named("Living room")));
        assert!(!switcher.renamed(zone(2), named("Living room")));
        assert!(!switcher.renamed(zone(9), named("Nowhere")));
        assert_eq!(
            switcher.name_of(zone(2)).map(ZoneName::as_str),
            Some("Living room")
        );
    }

    #[test]
    fn the_first_zone_keeps_only_its_name_and_another_its_device_and_volume_too() {
        let switcher = three();
        let dac = NodeName::new("alsa_output.usb");
        let half = Volume::new(0.5).expect("half way");

        assert_eq!(
            switcher.kept(ZoneId::FIRST, Some(&dac), half),
            Some(KeptZone {
                id: ZoneId::FIRST,
                name: named("Zone 1"),
                device: None,
                volume: None,
            })
        );
        assert_eq!(
            switcher.kept(zone(3), Some(&dac), half),
            Some(KeptZone {
                id: zone(3),
                name: named("Study"),
                device: Some("alsa_output.usb".into()),
                volume: Some(half),
            })
        );
        assert_eq!(switcher.kept(zone(9), None, half), None);
    }

    #[test]
    fn playback_is_offered_to_every_zone_but_the_one_shown_and_a_failed_move_names_the_zone() {
        let mut switcher = three();

        switcher.select(zone(2));

        assert_eq!(
            switcher
                .elsewhere()
                .map(|zone| zone.id.get())
                .collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(
            switcher.moving_to(zone(3)).as_deref(),
            Some("Move playback to Study")
        );
        assert_eq!(switcher.moving_to(zone(9)), None);
        assert_eq!(switcher.moved_to(zone(3)), "Playing in Study now");
        assert_eq!(
            refusal(&Error::HandoverUnheard { zone: zone(3) }, &switcher),
            "Study didn't start playing, so the music stayed where it was and its own queue was put back"
        );
        assert_eq!(
            refusal(&Error::NothingToHandOver { zone: zone(2) }, &switcher),
            "There's nothing in this zone's queue to move"
        );
    }

    #[test]
    fn a_device_held_by_another_zone_is_refused_in_that_zones_name() {
        let switcher = three();

        assert_eq!(
            refusal(&Error::DeviceHeld { by: zone(3) }, &switcher),
            "Study plays that device bit-perfect, so it can't be shared"
        );
    }

    #[test]
    fn spotify_is_listed_after_the_zones_once_offered_and_chosen_apart_from_them() {
        let mut switcher = three();

        assert!(!switcher.spotify_offered());
        assert!(!switcher.choose_spotify());

        assert!(switcher.offering_spotify(true));
        assert!(!switcher.offering_spotify(true));
        assert!(switcher.spotify_offered());
        assert!(switcher.choose_spotify());
        assert!(!switcher.choose_spotify());
        assert!(switcher.spotify_chosen());
        assert_eq!(switcher.selected(), ZoneId::FIRST);
        assert_eq!(switcher.label().as_deref(), Some("Spotify"));
        assert_eq!(
            switcher.saying(),
            "Zone: Spotify, 4 of 4. Each zone plays its own queue to its own device"
        );
        assert!(!switcher.can_remove());
        assert_eq!(switcher.elsewhere().count(), 0);
    }

    #[test]
    fn choosing_a_zone_leaves_spotify_and_spotify_no_longer_offered_drops_back_to_the_zone() {
        let mut switcher = three();

        switcher.offering_spotify(true);
        switcher.choose_spotify();

        assert!(switcher.select(ZoneId::FIRST));
        assert!(!switcher.spotify_chosen());
        assert!(switcher.spotify_offered());

        switcher.choose_spotify();

        assert!(switcher.offering_spotify(false));
        assert!(!switcher.spotify_chosen());
        assert!(!switcher.spotify_offered());
        assert_eq!(switcher.selected(), ZoneId::FIRST);

        switcher.offering_spotify(true);
        switcher.choose_spotify();
        switcher.added(zone(4), ZoneName::first_given_to(zone(4)));

        assert!(!switcher.spotify_chosen());
        assert_eq!(switcher.selected(), zone(4));
    }

    #[test]
    fn one_zone_and_spotify_make_a_list_with_a_name_to_show() {
        let mut switcher = Switcher::of([(ZoneId::FIRST, named("Zone 1"))]);

        assert_eq!(switcher.label(), None);

        switcher.offering_spotify(true);

        assert!(switcher.listing());
        assert_eq!(switcher.label().as_deref(), Some("Zone 1"));
        assert_eq!(
            switcher.saying(),
            "Zone: Zone 1, 1 of 2. Each zone plays its own queue to its own device"
        );
    }
}
