use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, EntityId, EventEmitter, MouseButton, Pixels, Point, Role,
    SharedString, Subscription, Window, div, prelude::*, px, rgb,
};
use resonate_core::{KeptZone, PlaybackSpeed, Volume, ZoneId, ZoneName};
use resonate_engine::{
    Command, Counting, Error, Keep, Keeping, Listening, NodeName, PlaybackState, PlayerState,
    QueueRows, Queued, Zone, Zones,
};

use crate::{
    Notice, PlayerModel, ResonateApp,
    app::Moved,
    icons::{self, Icon},
    theme, toast,
    views::{
        field::{Field, Submitted},
        hint::Names as _,
        kit::{self, EndsInAnEllipsis as _, Reading as _},
        menu::{self, Menu},
        root::RootView,
        spoken::Spoken as _,
        spotifying::Spotifying,
    },
    words,
};

const SWITCHER: &str = "zones";
const SWITCHER_GROUP: &str = "zone-switcher";
const NAME_SHOWN_AT_MOST: f32 = 120.0;
pub(crate) const NAMING_FIELD_WIDTH: f32 = 140.0;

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
        speed: PlaybackSpeed,
        sing_along: bool,
    ) -> Option<KeptZone> {
        let name = self.name_of(id)?.clone();
        Some(match id.is_first() {
            true => KeptZone {
                id,
                name,
                device: None,
                volume: None,
                speed: None,
                sing_along: None,
            },
            false => KeptZone {
                id,
                name,
                device: device.map(|device| device.as_str().into()),
                volume: Some(volume),
                speed: Some(speed),
                sing_along: Some(sing_along),
            },
        })
    }
}

struct ZoneShown {
    id: ZoneId,
    player: Entity<PlayerModel>,
    listening: Listening,
    resuming: Keeping,
    kept: Option<KeptZone>,
    _watched: Subscription,
}

pub(crate) struct ZoneMoved(pub(crate) ZoneId);

pub(crate) struct ZoneNameGiven;

pub(crate) struct ZoneSwitcher {
    shown: Vec<ZoneShown>,
    switcher: Switcher,
    spotifying: Spotifying,
    acting_on: Option<ZoneId>,
    naming: Option<ZoneId>,
    pub(crate) name: Entity<Field>,
    _name_given: Subscription,
}

impl EventEmitter<ZoneMoved> for ZoneSwitcher {}

impl EventEmitter<ZoneNameGiven> for ZoneSwitcher {}

impl ZoneSwitcher {
    pub(crate) fn new(held: &[Zone], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let switcher = Switcher::of(held.iter().map(|zone| (zone.id, zone.name.clone())));
        let shown = held.iter().map(|zone| Self::watch(zone, cx)).collect();
        let name = cx.new(|cx| Field::new(words::zones::name_this_zone, window, cx));

        let name_given = cx.subscribe(&name, |_, _, _: &Submitted, cx| cx.emit(ZoneNameGiven));

        Self {
            shown,
            switcher,
            spotifying: Spotifying::resting(),
            acting_on: None,
            naming: None,
            name,
            _name_given: name_given,
        }
    }

    fn watch(zone: &Zone, cx: &mut Context<Self>) -> ZoneShown {
        let id = zone.id;
        let player = Arc::clone(&zone.player);
        let model = cx.new(|cx| PlayerModel::new(player, cx));

        let watched = cx.observe(&model, move |_, _, cx| cx.emit(ZoneMoved(id)));

        ZoneShown {
            id,
            player: model,
            listening: Listening::default(),
            resuming: Keeping::default(),
            kept: None,
            _watched: watched,
        }
    }

    pub(crate) const fn switcher(&self) -> &Switcher {
        &self.switcher
    }

    pub(crate) const fn selected(&self) -> ZoneId {
        self.switcher.selected()
    }

    pub(crate) const fn spotifying(&self) -> &Spotifying {
        &self.spotifying
    }

    pub(crate) const fn spotifying_mut(&mut self) -> &mut Spotifying {
        &mut self.spotifying
    }

    pub(crate) const fn naming(&self) -> Option<ZoneId> {
        self.naming
    }

    fn shown(&self, id: ZoneId) -> Option<&ZoneShown> {
        self.shown.iter().find(|zone| zone.id == id)
    }

    fn shown_mut(&mut self, id: ZoneId) -> Option<&mut ZoneShown> {
        self.shown.iter_mut().find(|zone| zone.id == id)
    }

    pub(crate) fn player_of(&self, id: ZoneId) -> Option<Entity<PlayerModel>> {
        self.shown(id).map(|zone| zone.player.clone())
    }

    pub(crate) fn zone_of(&self, player: EntityId) -> Option<ZoneId> {
        self.shown
            .iter()
            .find(|zone| zone.player.entity_id() == player)
            .map(|zone| zone.id)
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = ZoneId> {
        self.shown.iter().map(|zone| zone.id)
    }

    pub(crate) fn players(&self) -> impl Iterator<Item = &Entity<PlayerModel>> {
        self.shown.iter().map(|zone| &zone.player)
    }

    fn is_any_playing(&self, cx: &App) -> bool {
        self.players()
            .any(|player| player.read(cx).state().playback == PlaybackState::Playing)
    }

    pub(crate) fn acted_on(&self) -> ZoneId {
        self.acting_on.unwrap_or_else(|| self.switcher.selected())
    }

    pub(crate) const fn acting_on_another_zone(&self) -> bool {
        self.acting_on.is_some()
    }

    pub(crate) fn player_acted_on(&self) -> Option<Entity<PlayerModel>> {
        self.acting_on
            .and_then(|acting_on| self.player_of(acting_on))
    }

    pub(crate) fn aim_at(&mut self, zone: ZoneId) -> Option<Option<ZoneId>> {
        self.shown(zone)?;
        Some(self.acting_on.replace(zone))
    }

    pub(crate) fn aim_back(&mut self, around: Option<ZoneId>) {
        self.acting_on = around;
    }

    pub(crate) fn heard(
        &mut self,
        id: ZoneId,
        state: &PlayerState,
        queue: &QueueRows,
    ) -> Option<Counting> {
        self.shown_mut(id)?.listening.heard(state, queue)
    }

    pub(crate) fn queue_to_keep(
        &mut self,
        id: ZoneId,
        state: &PlayerState,
        queued: &Queued,
    ) -> Option<Keep> {
        self.shown_mut(id)?.resuming.kept(state, queued)
    }

    fn zone_to_keep(&mut self, id: ZoneId, model: &PlayerModel) -> Option<KeptZone> {
        let kept = self.switcher.kept(
            id,
            model.output_settings().sink.as_ref(),
            model.state().volume,
            model.state().speed.chosen,
            model.state().sing_along.chosen,
        )?;
        let shown = self.shown_mut(id)?;

        if shown.kept.as_ref() == Some(&kept) {
            return None;
        }

        shown.kept = Some(kept.clone());
        Some(kept)
    }

    fn select(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        if self.switcher.select(id) {
            cx.notify();
        }
    }

    pub(crate) fn offering_spotify(&mut self, offered: bool, cx: &mut Context<Self>) -> bool {
        let changed = self.switcher.offering_spotify(offered);

        if changed {
            cx.notify();
        }
        changed
    }

    pub(crate) fn choose_spotify(&mut self, cx: &mut Context<Self>) -> bool {
        let chosen = self.switcher.choose_spotify();

        if chosen {
            cx.notify();
        }
        chosen
    }

    fn added(&mut self, zone: &Zone, cx: &mut Context<Self>) {
        let shown = Self::watch(zone, cx);

        self.shown.push(shown);
        self.shown.sort_by_key(|zone| zone.id);
        self.switcher.added(zone.id, zone.name.clone());
        cx.notify();
    }

    fn removed(&mut self, id: ZoneId, cx: &mut Context<Self>) -> bool {
        if !self.switcher.removed(id) {
            return false;
        }

        self.shown.retain(|zone| zone.id != id);
        cx.notify();
        true
    }

    fn renamed(&mut self, id: ZoneId, name: ZoneName, cx: &mut Context<Self>) -> bool {
        let renamed = self.switcher.renamed(id, name);

        if renamed {
            cx.notify();
        }
        renamed
    }

    fn name_the_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.switcher.selected();
        let held = self
            .switcher
            .name_of(selected)
            .map(ToString::to_string)
            .unwrap_or_default();

        self.naming = Some(selected);
        self.name.update(cx, |field, cx| {
            field.set_text(held, cx);
            field.take_focus_and_select(window, cx);
        });
        cx.notify();
    }

    fn stop_naming(&mut self, cx: &mut Context<Self>) -> bool {
        if self.naming.take().is_none() {
            return false;
        }

        self.name.update(cx, |field, cx| field.clear(cx));
        cx.notify();
        true
    }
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

    pub(crate) fn zone_shown(&self, cx: &App) -> ZoneId {
        self.zones.read(cx).selected()
    }

    pub(crate) fn refused(&self, error: &Error, cx: &App) -> String {
        refusal(error, self.zones.read(cx).switcher())
    }

    pub(crate) fn zone_moved(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        let Some(player) = self.zones.read(cx).player_of(id) else {
            return;
        };
        let playing = self.zones.read(cx).is_any_playing(cx);

        self.library
            .update(cx, |library, _| library.heard_playing(playing));
        self.count_a_play(id, &player, cx);
        self.keep_the_queue(id, &player, cx);
        self.keep_the_zone(id, &player, cx);
        self.carry_bindings_to_renamed_sinks(&player, cx);

        if player.read(cx).moved() == Moved::More {
            self.wear_the_setup_of(id, cx);
        }

        if id != self.zone_shown(cx) {
            return;
        }

        self.follow_the_queue_reach(cx);
        self.follow_the_playing_row(&player, cx);
        self.look_for_lyrics(cx);
        match player.read(cx).moved() {
            Moved::Clock if self.listening_view.read(cx).is_open() => {
                self.parts.the_stage_moved(cx)
            }

            Moved::Clock => self
                .parts
                .the_clock_moved(self.pane.follows_the_clock(), cx),

            Moved::More => {
                self.hold_the_album_whole(cx);
                cx.notify();
            }
        }
    }

    fn keep_the_zone(&mut self, id: ZoneId, player: &Entity<PlayerModel>, cx: &mut Context<Self>) {
        if !self.library.read(cx).resumes() {
            return;
        }

        let model = player.clone();
        let Some(kept) = self.zones.update(cx, |zones, cx| {
            let model = model.read(cx);
            zones.zone_to_keep(id, model)
        }) else {
            return;
        };

        self.library
            .update(cx, |library, cx| library.keep_the_zone(kept, cx));
    }

    pub(crate) fn show_zone(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        let Some(player) = self.zones.read(cx).player_of(id) else {
            return;
        };

        self.keep_the_volume(cx);
        self.rails.update(cx, |rails, _| rails.stop_settling());

        let was_spotify = self.zones.read(cx).switcher().spotify_chosen();

        self.zones.update(cx, |zones, cx| zones.select(id, cx));

        if was_spotify {
            self.leave_the_rails(cx);
        }

        if player.entity_id() == self.player.entity_id() {
            return;
        }

        self.player.read(cx).listen_in(false);
        self.player = player;
        self.player.read(cx).listen_in(true);
        self.show_the_room_worn(cx);

        let shown = self.player.clone();

        self.visualiser
            .update(cx, |visualiser, cx| visualiser.follow(shown, cx));
        self.rails.update(cx, |rails, _| rails.another_zone_shown());
        self.set_reach(None, cx);
        self.typed_ahead
            .update(cx, |typed, _| typed.forget_the_jump());
        self.queue.update(cx, |queue, _| queue.another_zone_shown());
        self.hold_the_album_whole(cx);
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

                    let said = this.refused(&error, cx);

                    toast::tell(Notice::Trouble(said), cx);
                }
            });
        })
        .detach();
    }

    fn zone_added(&mut self, zone: &Zone, cx: &mut Context<Self>) {
        self.zones.update(cx, |zones, cx| zones.added(zone, cx));
        self.show_zone(zone.id, cx);

        let player = self.player.clone();

        self.keep_the_zone(zone.id, &player, cx);
        toast::tell(
            Notice::Done(words::zones::zone_added(zone.name.as_str())),
            cx,
        );
    }

    pub(crate) fn remove_the_zone(&mut self, id: ZoneId, cx: &mut Context<Self>) {
        if self.zone_shown(cx) == id {
            let back = self.zones.read(cx).switcher().before(id);

            self.show_zone(back, cx);
        }

        if !self.zones.update(cx, |zones, cx| zones.removed(id, cx)) {
            return;
        }

        self.library
            .update(cx, |library, cx| library.forget_the_zone(id, cx));
        cx.update_global::<ResonateApp, _>(|global, _| global.setups.let_go_of(id));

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
        let from = self.zone_shown(cx);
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
                Ok(()) => {
                    let said = this.zones.read(cx).switcher().moved_to(to);

                    toast::tell(Notice::Done(said), cx);
                }

                Err(error) => {
                    tracing::warn!(%error, from = %from, to = %to, "playback was not moved");

                    if this.zone_shown(cx) == to {
                        this.show_zone(from, cx);
                    }

                    let said = this.refused(&error, cx);

                    toast::tell(Notice::Trouble(said), cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn name_the_zone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_naming_a_bookmark(window, cx);
        self.zones
            .update(cx, |zones, cx| zones.name_the_selected(window, cx));
        cx.notify();
    }

    pub(crate) fn zone_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.zones.read(cx).naming() else {
            return;
        };
        let Some(name) = ZoneName::given(self.zones.read(cx).name.read(cx).text()) else {
            self.stop_naming_the_zone(window, cx);
            return;
        };

        if self
            .zones
            .update(cx, |zones, cx| zones.renamed(id, name.clone(), cx))
            && let Err(error) = Self::zones(cx).rename(id, name)
        {
            tracing::warn!(%error, zone = %id, "a zone could not be renamed");
        }

        if let Some(player) = self.zones.read(cx).player_of(id) {
            self.keep_the_zone(id, &player, cx);
        }

        self.stop_naming_the_zone(window, cx);
    }

    pub(crate) fn stop_naming_the_zone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.zones.update(cx, |zones, cx| zones.stop_naming(cx)) {
            return;
        }

        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn route_to(&mut self, sink: Option<NodeName>, cx: &mut Context<Self>) {
        let routed = Self::zones(cx).send(self.zone_shown(cx), Command::SetSink(sink.clone()));
        match routed {
            Ok(()) => self.store(&crate::Setting::Sink(sink), cx),

            Err(error) => {
                tracing::warn!(%error, "a device was refused");

                let said = self.refused(&error, cx);

                toast::tell(Notice::Trouble(said), cx);
            }
        }
    }

    pub(crate) fn zone_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let zones = self.zones.read(cx);

        if zones.naming().is_some() {
            let name = zones.name.clone();

            return kit::framed_field("zone-naming", true)
                .w(px(NAMING_FIELD_WIDTH))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    this.stop_naming_the_zone(window, cx);
                }))
                .child(name)
                .into_any_element();
        }

        let label = zones.switcher().label();
        let saying = zones.switcher().saying();
        let several = zones.switcher().listing();

        let control = div()
            .id(SWITCHER)
            .debug_selector(|| SWITCHER.to_owned())
            .group(SWITCHER_GROUP)
            .flex_in_reading_order()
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
                let menu = this.zone_menu(at, cx);

                this.open_a_menu(menu, cx);
            },
            cx,
        );

        menu::opens_a_menu(control, |this, at, cx| this.zone_menu(at, cx), cx).into_any_element()
    }

    pub(crate) fn zone_menu(&self, at: Point<Pixels>, cx: &App) -> Menu {
        let switcher = self.zones.read(cx).switcher();
        let mut menu = Menu::at(at);

        for zone in switcher.shown() {
            let id = zone.id;
            let icon = match id == switcher.selected() && !switcher.spotify_chosen() {
                true => Icon::Check,
                false => Icon::Volume,
            };

            menu = menu.does(icon, zone.name.to_string(), move |this, _, cx| {
                this.show_zone(id, cx);
            });
        }

        if switcher.spotify_offered() {
            let icon = match switcher.spotify_chosen() {
                true => Icon::Check,
                false => Icon::Volume,
            };

            menu = menu.does(icon, words::zones::spotify().to_owned(), |this, _, cx| {
                this.show_spotify(cx);
            });
        }

        let selected = switcher.selected();

        if switcher.several() && !switcher.spotify_chosen() {
            menu = menu.apart();

            for zone in switcher.elsewhere() {
                let id = zone.id;
                let Some(said) = switcher.moving_to(id) else {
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
        match switcher.can_remove() {
            true => menu.apart().does(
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
    use resonate_core::{Speed, SpeedPitch};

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
    fn the_first_zone_keeps_only_its_name_and_another_its_device_volume_speed_and_sing_along_too() {
        let switcher = three();
        let dac = NodeName::new("alsa_output.usb");
        let half = Volume::new(0.5).expect("half way");
        let slower = PlaybackSpeed {
            speed: Speed::SLOWEST,
            pitch: SpeedPitch::Tape,
        };

        assert_eq!(
            switcher.kept(ZoneId::FIRST, Some(&dac), half, slower, true),
            Some(KeptZone {
                id: ZoneId::FIRST,
                name: named("Zone 1"),
                device: None,
                volume: None,
                speed: None,
                sing_along: None,
            })
        );
        assert_eq!(
            switcher.kept(zone(3), Some(&dac), half, slower, true),
            Some(KeptZone {
                id: zone(3),
                name: named("Study"),
                device: Some("alsa_output.usb".into()),
                volume: Some(half),
                speed: Some(slower),
                sing_along: Some(true),
            })
        );
        assert_eq!(switcher.kept(zone(9), None, half, slower, false), None);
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
