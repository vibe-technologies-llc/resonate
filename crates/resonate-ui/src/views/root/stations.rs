use std::sync::Arc;

use ahash::AHashSet;
use gpui::{Context, Div, Entity, Stateful, prelude::*};
use resonate_core::{MediaLocation, ZoneId};
use resonate_engine::{Command, Placement, QueueItem, QueueRows, Unclaimed};
use resonate_providers::{Error as ProviderError, Named};

use super::{Pane, RootView, gathering::QueuePress};
use crate::{
    Notice, PlayerModel,
    icons::Icon,
    serving::{Failure, Place},
    theme,
    views::{kit, menu::Menu},
    words,
};

const SONGS_LEFT_BEFORE_MORE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    Loading,
    Queued,
}

pub(crate) struct Tuned {
    zone: ZoneId,
    station: MediaLocation,
    given: AHashSet<MediaLocation>,
    standing: Standing,
    asked_at: Option<MediaLocation>,
}

impl Tuned {
    fn to(zone: ZoneId, station: MediaLocation, given: &[MediaLocation]) -> Self {
        Self {
            zone,
            station,
            given: given.iter().cloned().collect(),
            standing: Standing::Loading,
            asked_at: None,
        }
    }

    fn stands(&self, queue: &QueueRows, at: Option<usize>) -> Stands {
        if !queue.iter().any(|item| self.given.contains(&item.location)) {
            return match self.standing {
                Standing::Loading => Stands::NotYetQueued,
                Standing::Queued => Stands::LeftBehind,
            };
        }

        let Some((at, playing)) = at.and_then(|at| Some((at, &queue.get(at)?.location))) else {
            return Stands::WellSupplied;
        };
        let left = queue.len().saturating_sub(at.saturating_add(1));

        if left >= SONGS_LEFT_BEFORE_MORE || self.asked_at.as_ref() == Some(playing) {
            return Stands::WellSupplied;
        }
        Stands::RunningOut {
            playing: playing.clone(),
        }
    }
}

enum Stands {
    NotYetQueued,
    LeftBehind,
    WellSupplied,
    RunningOut { playing: MediaLocation },
}

impl Menu {
    pub(crate) fn starts_a_station(self, from: MediaLocation) -> Self {
        self.does(
            Icon::Suggestions,
            words::menu::start_a_station(),
            move |this, _, cx| this.start_a_station(from.clone(), cx),
        )
    }
}

impl RootView {
    pub(crate) fn tune_in(&mut self, cx: &mut Context<Self>) {
        self.server.update(cx, |server, cx| server.tune_in(cx));
        self.step_to_the_pane(Pane::Server, cx);
        self.clear_the_services_search(cx);
    }

    pub(super) fn radio_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.pane == Pane::Server && self.server.read(cx).is_at_the_radio();
        let label = words::serving::radio();
        let about = words::root::about_radio();

        let drawn = if theme::sidebar().compact {
            kit::navigation_mark(label, about, Icon::Radio, chosen)
        } else {
            kit::navigation_row(label, about, Icon::Radio, chosen)
        };
        self.in_the_standing_ring(
            label,
            drawn.debug_selector(|| "tab-radio".to_owned()),
            |this, _, cx| this.tune_in(cx),
            cx,
        )
    }

    pub(crate) fn play_a_station(
        &mut self,
        station: MediaLocation,
        songs: Vec<MediaLocation>,
        start_at: usize,
        cx: &mut Context<Self>,
    ) {
        if songs.is_empty() {
            return;
        }

        let tuned = Tuned::to(self.zone_acted_on(cx), station, &songs);

        self.services
            .update(cx, |services, _| services.station = Some(tuned));
        self.play_served(songs, start_at, cx);
    }

    pub(crate) fn play_from_the_page(
        &mut self,
        songs: Vec<MediaLocation>,
        start_at: usize,
        cx: &mut Context<Self>,
    ) {
        match self.server.read(cx).place().clone() {
            Place::Station { location, .. } => self.play_a_station(location, songs, start_at, cx),
            _ => self.play_served(songs, start_at, cx),
        }
    }

    pub(crate) fn start_a_station(&mut self, from: MediaLocation, cx: &mut Context<Self>) {
        let model = self.server.read(cx);
        let Some(serves) = model.serving(&from) else {
            return;
        };
        let leaving = model.leaving();

        self.read_in_turn(
            QueuePress::Plays,
            move || {
                let station = serves.station_from(&from)?.location;
                let mut songs = serves.expand(&station, &|| leaving.is_raised())?;

                if matches!(Named::read(&from, from.source()), Some(Named::Song(_))) {
                    songs.retain(|song| *song != from);
                    songs.insert(0, from);
                }
                Ok((station, songs))
            },
            cx,
            |this, started: Result<_, ProviderError>, cx| match started {
                Ok((station, songs)) => this.play_a_station(station, songs, 0, cx),
                Err(error) => this.a_station_was_unread(&error, cx),
            },
        );
    }

    fn a_station_was_unread(&mut self, error: &ProviderError, cx: &mut Context<Self>) {
        tracing::warn!(%error, "a station could not be read");
        self.report(
            Notice::Trouble(words::served::unread(Failure::of(error).said_after())),
            cx,
        );
    }

    pub(crate) fn follow_the_station(
        &mut self,
        zone: ZoneId,
        player: &Entity<PlayerModel>,
        cx: &mut Context<Self>,
    ) {
        let Some(tuned) = self.services.read(cx).station.as_ref() else {
            return;
        };

        if tuned.zone != zone {
            return;
        }

        let model = player.read(cx);
        let stands = tuned.stands(&model.queue(), model.state().queue_position);

        let owed = self
            .services
            .update(cx, |services, _| match (stands, &mut services.station) {
                (Stands::LeftBehind, station) => {
                    *station = None;
                    None
                }

                (Stands::WellSupplied, Some(tuned)) => {
                    tuned.standing = Standing::Queued;
                    None
                }

                (Stands::RunningOut { playing }, Some(tuned)) => {
                    tuned.standing = Standing::Queued;
                    tuned.asked_at = Some(playing);
                    Some(tuned.station.clone())
                }

                (Stands::NotYetQueued, _) | (_, None) => None,
            });

        if let Some(station) = owed {
            self.ask_the_station_for_more(station, cx);
        }
    }

    fn ask_the_station_for_more(&mut self, station: MediaLocation, cx: &mut Context<Self>) {
        let model = self.server.read(cx);
        let Some(serves) = model.serving(&station) else {
            return;
        };
        let leaving = model.leaving();
        let asked = station.clone();

        cx.spawn(async move |this, cx| {
            let songs = cx
                .background_executor()
                .spawn(async move { serves.expand(&asked, &|| leaving.is_raised()) })
                .await;
            let _ = this.update(cx, |this, cx| match songs {
                Ok(songs) => this.add_what_the_station_gave(&station, songs, cx),
                Err(error) => this.a_station_was_unread(&error, cx),
            });
        })
        .detach();
    }

    fn add_what_the_station_gave(
        &mut self,
        station: &MediaLocation,
        songs: Vec<MediaLocation>,
        cx: &mut Context<Self>,
    ) {
        let Some(tuned) = self
            .services
            .read(cx)
            .station
            .as_ref()
            .filter(|tuned| tuned.station == *station)
        else {
            return;
        };
        let zone = tuned.zone;
        let Some(player) = self.zones.read(cx).player_of(zone) else {
            return;
        };

        let queue = player.read(cx).queue();
        let held: AHashSet<&MediaLocation> = queue.iter().map(|item| &item.location).collect();
        let fresh: Vec<MediaLocation> = songs
            .into_iter()
            .filter(|song| !held.contains(song))
            .collect();

        if fresh.is_empty() || held.is_disjoint(&tuned.given.iter().collect()) {
            self.services
                .update(cx, |services, _| services.station = None);
            return;
        }

        let mut minting = Unclaimed::beside(queue.iter().map(Arc::as_ref));

        self.services.update(cx, |services, _| {
            if let Some(tuned) = &mut services.station {
                tuned.given.extend(fresh.iter().cloned());
            }
        });

        let items = fresh
            .into_iter()
            .map(|location| QueueItem::whole(minting.mint(), location))
            .collect();

        self.send_to(
            zone,
            Command::Insert {
                items,
                at: Placement::Queued,
                play: false,
            },
            cx,
        );
    }
}
