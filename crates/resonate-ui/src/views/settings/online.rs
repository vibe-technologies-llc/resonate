use std::{
    sync::atomic::Ordering,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{Context, SharedString, div, prelude::*};
use resonate_core::{SuggestionAlgorithm, Switch};
use resonate_listen::Listening;

use crate::{
    MirrorFollowed, MirrorFollows, MirrorStep, MirrorTold, ResonateApp, Setting, UpdateStanding,
    UpdateStep, UpdateUnmade,
    icons::Icon,
    views::{
        kit,
        root::RootView,
        settings::{
            Armed, Choice, Rows, SettingsPane, action, note, progress, reading, switch_row,
        },
    },
    words,
};

const MIRROR_REDRAWN_EVERY: Duration = Duration::from_secs(1);
const MIRROR_UPDATE_PACKETS: &str = "musicbrainz-update-packets";

const BYTES_IN_A_GIGABYTE: f64 = 1_000_000_000.0;
const WHOLE_PERCENT: f64 = 100.0;

fn step_said(step: MirrorStep) -> &'static str {
    match step {
        MirrorStep::Waiting => words::settings_online::mirror_step_waiting(),
        MirrorStep::Downloading => words::settings_online::mirror_step_downloading(),
        MirrorStep::Verifying => words::settings_online::mirror_step_verifying(),
        MirrorStep::Reading => words::settings_online::mirror_step_reading(),
        MirrorStep::Indexing => words::settings_online::mirror_step_indexing(),
        MirrorStep::Placing => words::settings_online::mirror_step_placing(),
        MirrorStep::Writing => words::settings_online::mirror_step_writing(),
        MirrorStep::Settling => words::settings_online::mirror_step_settling(),
    }
}

fn gigabytes(bytes: u64) -> String {
    resonate_words::decimal(bytes as f64 / BYTES_IN_A_GIGABYTE, 1)
}

fn step_standing(taken: MirrorStep, step: MirrorStep, done: Option<(u64, u64)>) -> (String, f32) {
    let (place, at) = (taken.place(), step.place());

    if place < at {
        return (words::settings_online::mirror_step_done().to_owned(), 1.0);
    }

    if place > at {
        return (
            words::settings_online::mirror_step_to_come().to_owned(),
            0.0,
        );
    }

    if step == MirrorStep::Waiting {
        return (words::settings_online::mirror_step_waits().to_owned(), 0.0);
    }
    match done {
        Some((read, of)) if of > 0 => {
            let read = read.min(of);
            let share = read as f64 / of as f64;

            let said = if taken.counts_bytes() {
                words::settings_online::MirrorStepBytes {
                    of: gigabytes(of),
                    read: gigabytes(read),
                }
                .said()
            } else {
                words::settings_online::mirror_step_share((share * WHOLE_PERCENT).floor() as u64)
            };
            (said, share as f32)
        }

        _ => (
            words::settings_online::mirror_step_under_way().to_owned(),
            0.0,
        ),
    }
}

fn mirror_steps(step: MirrorStep, done: Option<(u64, u64)>) -> gpui::Div {
    MirrorStep::TAKEN
        .into_iter()
        .fold(div().flex().flex_col().gap_2(), |steps, taken| {
            let (said, share) = step_standing(taken, step, done);
            steps.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(reading(step_said(taken), said))
                    .child(progress(share)),
            )
        })
}

fn mirror_said(told: &MirrorTold) -> String {
    match told {
        MirrorTold::Absent => words::settings_online::mirror_absent().to_owned(),

        MirrorTold::Building { step, .. } => {
            words::settings_online::mirror_building(step_said(*step))
        }

        MirrorTold::Updating(standing) => updating_said(standing),
        MirrorTold::Held { dump, bytes, .. } => words::settings_online::MirrorHeld {
            dump: dump.to_string(),
            held: gigabytes(*bytes),
        }
        .said(),
        MirrorTold::Stopped => words::settings_online::mirror_stopped().to_owned(),
        MirrorTold::Failed { why, .. } => words::settings_online::mirror_failed(why.to_string()),
    }
}

fn ago(at: u64) -> String {
    resonate_core::elapsed::since(UNIX_EPOCH + Duration::from_secs(at), SystemTime::now())
}

fn followed_said(followed: Option<MirrorFollowed>, follows: MirrorFollows) -> String {
    match (follows, followed) {
        (MirrorFollows::TheChanges, Some(followed)) => words::settings_online::MirrorFollowedTo {
            ago: ago(followed.at),
            packet: followed.packet.to_string(),
        }
        .said(),

        (MirrorFollows::TheChanges, None) => {
            words::settings_online::mirror_follows_from_the_export().to_owned()
        }

        (MirrorFollows::NoToken, Some(followed)) => {
            words::settings_online::MirrorFollowedNoFurther {
                ago: ago(followed.at),
                packet: followed.packet.to_string(),
            }
            .said()
        }

        (MirrorFollows::NoToken, None) => {
            words::settings_online::mirror_follows_without_a_token().to_owned()
        }

        (MirrorFollows::NoTables, _) => {
            words::settings_online::mirror_follows_without_its_tables().to_owned()
        }
    }
}

fn offered_said(offered: bool) -> &'static str {
    if offered {
        words::settings_online::mirror_offered()
    } else {
        words::settings_online::mirror_kept_here()
    }
}

fn unmade_said(unmade: UpdateUnmade) -> &'static str {
    match unmade {
        UpdateUnmade::Busy => words::settings_online::update_unmade_busy(),
        UpdateUnmade::OnlineOff => words::settings_online::update_unmade_online_off(),
        UpdateUnmade::NoToken => words::settings_online::update_unmade_no_token(),
        UpdateUnmade::MalformedToken => words::settings_online::update_unmade_malformed_token(),
        UpdateUnmade::TokenRefused => words::settings_online::update_unmade_token_refused(),
        UpdateUnmade::NoCopy => words::settings_online::update_unmade_no_copy(),
        UpdateUnmade::NoTables => words::settings_online::update_unmade_no_tables(),
        UpdateUnmade::NewSchema => words::settings_online::update_unmade_new_schema(),
        UpdateUnmade::Unreachable => words::settings_online::update_unmade_unreachable(),
        UpdateUnmade::Unapplied => words::settings_online::update_unmade_unapplied(),
    }
}

fn updating_said(standing: &UpdateStanding) -> String {
    let packet = standing.packet.to_string();

    match standing.newest {
        Some(newest) => words::settings_online::MirrorUpdating {
            newest: newest.max(standing.packet).to_string(),
            packet,
        }
        .said(),
        None => words::settings_online::mirror_updating_to_the_newest(packet),
    }
}

fn update_step_said(standing: &UpdateStanding) -> String {
    let packet = standing.packet.to_string();

    match standing.step {
        UpdateStep::Asking => words::settings_online::update_step_asking(packet),
        UpdateStep::Applying => words::settings_online::update_step_applying(packet),
        UpdateStep::Rewriting => words::settings_online::update_step_rewriting().to_owned(),
    }
}

fn share_of(done: u64, of: u64) -> f32 {
    if of == 0 {
        return 0.0;
    }
    (done.min(of) as f64 / of as f64) as f32
}

fn packets_standing(standing: &UpdateStanding) -> (String, f32) {
    match standing.due {
        Some(due) if due > 0 => (
            words::settings_online::UpdatePacketsApplied {
                applied: standing.applied,
                due,
            }
            .said(),
            share_of(standing.applied, due),
        ),
        _ => (
            words::settings_online::update_packets_applied_so_far(standing.applied),
            0.0,
        ),
    }
}

fn within_the_packet(standing: &UpdateStanding) -> (String, f32) {
    match (standing.step, standing.done) {
        (UpdateStep::Applying, Some((done, of))) if of > 0 => (
            words::settings_online::UpdateChanges {
                done: done.min(of),
                of,
            }
            .said(),
            share_of(done, of),
        ),
        (UpdateStep::Rewriting, Some((done, of))) if of > 0 => (
            words::settings_online::UpdateEntries {
                done: done.min(of),
                of,
            }
            .said(),
            share_of(done, of),
        ),
        _ => (
            words::settings_online::mirror_step_under_way().to_owned(),
            0.0,
        ),
    }
}

fn update_steps(standing: &UpdateStanding) -> gpui::Div {
    let (packets, packets_share) = packets_standing(standing);
    let (within, within_share) = within_the_packet(standing);

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .debug_selector(|| MIRROR_UPDATE_PACKETS.to_owned())
                .child(reading(words::settings_online::update_packets(), packets))
                .child(progress(packets_share)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(reading(update_step_said(standing), within))
                .child(progress(within_share)),
        )
}

fn found_by_its_words(text: String) -> gpui::Stateful<gpui::Div> {
    let selector = text.clone();

    note(text).debug_selector(move || selector.clone())
}

fn held_notes(told: &MirrorTold) -> gpui::Div {
    let notes = div().flex().flex_col().gap_1();

    match told {
        MirrorTold::Held {
            followed,
            follows,
            offered,
            unmade,
            ..
        } => notes
            .child(found_by_its_words(followed_said(*followed, *follows)))
            .child(note(offered_said(*offered)))
            .when_some(*unmade, |notes, unmade| {
                notes.child(found_by_its_words(unmade_said(unmade).to_owned()))
            }),
        _ => notes,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeardFrom {
    Desktop,
    Microphone,
}

impl HeardFrom {
    const fn of(from: &Listening) -> Self {
        match from {
            Listening::Desktop => Self::Desktop,
            Listening::Microphone(_) => Self::Microphone,
        }
    }
}

impl Choice for HeardFrom {
    const ALL: &'static [Self] = &[Self::Desktop, Self::Microphone];

    fn label(self) -> &'static str {
        match self {
            Self::Desktop => words::settings_online::the_desktop(),
            Self::Microphone => words::settings_online::a_microphone(),
        }
    }

    fn meaning(self) -> SharedString {
        SharedString::new_static(match self {
            Self::Desktop => words::settings_online::listen_names_what_this_machine_is(),
            Self::Microphone => words::settings_online::listen_names_what_is_playing_in(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClipLength(Duration);

impl Choice for ClipLength {
    const ALL: &'static [Self] = &[
        Self(Duration::from_secs(8)),
        Self(Duration::from_secs(12)),
        Self(Duration::from_secs(20)),
    ];

    fn label(self) -> &'static str {
        match self.0.as_secs() {
            8 => "8 s",
            12 => "12 s",
            20 => "20 s",
            _ => words::settings_online::other(),
        }
    }

    fn in_force(self) -> SharedString {
        SharedString::from(format!("{} s", self.0.as_secs()))
    }

    fn meaning(self) -> SharedString {
        SharedString::new_static(match self.0.as_secs() {
            8 => words::settings_online::quickest_to_answer_enough_for_a(),
            12 => words::settings_online::enough_for_most_songs_even_over(),
            20 => words::settings_online::the_best_chance_with_a_noisy(),
            _ => words::settings_online::a_length_of_your_own_set(),
        })
    }
}

impl Choice for SuggestionAlgorithm {
    const ALL: &'static [Self] = &SuggestionAlgorithm::ALL;

    fn label(self) -> &'static str {
        self.title()
    }

    fn meaning(self) -> SharedString {
        SharedString::new_static(match self {
            Self::Resonate => words::suggestions::suggested_by_resonate(),
            Self::Tidal => words::suggestions::suggested_by_tidal(),
            Self::YoutubeMusic => words::suggestions::suggested_by_youtube_music(),
        })
    }
}

impl RootView {
    pub(super) fn lookups_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let library = self.library.read(cx);
        let on = library.is_online();
        let reachable = library.has_reference();
        let online = &cx.global::<ResonateApp>().online;
        let (explore, chosen) = (!online.explore_disabled, online.suggestion_algorithm);

        let rows = kit::rows()
            .child(self.in_the_ring(
                "reference-lookups",
                switch_row(
                    words::settings_online::reach_the_network(),
                    words::settings_online::off_the_library_is_what_the(),
                    on,
                    "reference-lookups",
                ),
                move |this, _, cx| this.set_online(!on, cx),
                cx,
            ))
            .child(self.in_the_ring(
                "show-explore",
                switch_row(
                    words::suggestions::show_explore(),
                    words::suggestions::show_explore_detail(),
                    explore,
                    "show-explore",
                ),
                move |this, _, cx| this.set_explore(!explore, cx),
                cx,
            ))
            .when(explore, |rows| {
                rows.child(kit::field(
                    words::suggestions::suggested_by(),
                    self.choices("suggested-by", chosen, cx, |this, algorithm, cx| {
                        this.suggest_by(algorithm, cx);
                    }),
                ))
            })
            .when(on && !reachable, |body| {
                body.child(note(words::settings_online::next_start_note()))
            })
            .note(words::settings_online::lookups_note());

        self.mirror_rows(rows, cx)
    }

    fn mirror_rows(&mut self, rows: Rows, cx: &mut Context<Self>) -> Rows {
        let mirrors = cx.global::<ResonateApp>().online.musicbrainz_mirror;
        let offers = cx.global::<ResonateApp>().online.offer_musicbrainz_copy;
        let told = cx
            .global::<ResonateApp>()
            .mirroring
            .as_ref()
            .map(|mirroring| mirroring.told());
        let building = matches!(told, Some(MirrorTold::Building { .. }));
        let updating = matches!(told, Some(MirrorTold::Updating(_)));

        let busy = building || updating;
        let held = told.as_ref().is_some_and(MirrorTold::holds_a_copy);
        let updatable = matches!(
            told,
            Some(MirrorTold::Held {
                follows: MirrorFollows::TheChanges,
                ..
            })
        );

        if busy {
            self.settings_pane.update(cx, |pane, cx| {
                pane.remotely.mirror_redraws.beats_while_drawn(
                    MIRROR_REDRAWN_EVERY,
                    |pane: &mut SettingsPane| &mut pane.remotely.mirror_redraws,
                    cx,
                );
            });
        }

        rows.child(self.in_the_ring(
            "musicbrainz-mirror",
            switch_row(
                words::settings_online::keep_a_copy_of_musicbrainz_here(),
                words::settings_online::off_musicbrainz_is_asked_over_the(),
                mirrors,
                "musicbrainz-mirror",
            ),
            move |this, _, cx| this.set_musicbrainz_mirror(!mirrors, cx),
            cx,
        ))
        .when_some(told.filter(|_| mirrors), |body, told| {
            body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(note(mirror_said(&told)))
                    .child(held_notes(&told))
                    .when_some(
                        match told {
                            MirrorTold::Building { step, done, .. } => Some((step, done)),
                            _ => None,
                        },
                        |body, (step, done)| body.child(mirror_steps(step, done)),
                    )
                    .when_some(
                        match told {
                            MirrorTold::Updating(standing) => Some(standing),
                            _ => None,
                        },
                        |body, standing| body.child(update_steps(&standing)),
                    )
                    .child(
                        kit::action_row()
                            .child(action(
                                "musicbrainz-mirror-build",
                                if held {
                                    words::settings_online::build_it_again()
                                } else {
                                    words::settings_online::build_it_now()
                                },
                                Icon::Download,
                                busy,
                                |_, _, cx| {
                                    if let Some(mirroring) =
                                        cx.global::<ResonateApp>().mirroring.clone()
                                    {
                                        mirroring.build();
                                    }

                                    cx.notify();
                                },
                                self,
                                cx,
                            ))
                            .when(building, |row| {
                                row.child(action(
                                    "musicbrainz-mirror-stop",
                                    words::settings_online::stop_building(),
                                    Icon::Stop,
                                    false,
                                    |_, _, cx| {
                                        if let Some(mirroring) =
                                            cx.global::<ResonateApp>().mirroring.clone()
                                        {
                                            mirroring.cancel();
                                        }

                                        cx.notify();
                                    },
                                    self,
                                    cx,
                                ))
                            })
                            .when(updatable, |row| {
                                row.child(action(
                                    "musicbrainz-mirror-update",
                                    words::settings_online::update_now(),
                                    Icon::Import,
                                    false,
                                    |_, _, cx| {
                                        if let Some(mirroring) =
                                            cx.global::<ResonateApp>().mirroring.clone()
                                        {
                                            mirroring.update();
                                        }

                                        cx.notify();
                                    },
                                    self,
                                    cx,
                                ))
                            })
                            .when(updating, |row| {
                                row.child(action(
                                    "musicbrainz-mirror-stop-updating",
                                    words::settings_online::stop_updating(),
                                    Icon::Stop,
                                    false,
                                    |_, _, cx| {
                                        if let Some(mirroring) =
                                            cx.global::<ResonateApp>().mirroring.clone()
                                        {
                                            mirroring.stop_updating();
                                        }

                                        cx.notify();
                                    },
                                    self,
                                    cx,
                                ))
                            })
                            .when(held, |row| {
                                row.child(action(
                                    "musicbrainz-mirror-remove",
                                    words::settings_online::remove_the_copy(),
                                    Icon::Delete,
                                    busy,
                                    |_, _, cx| {
                                        if let Some(mirroring) =
                                            cx.global::<ResonateApp>().mirroring.clone()
                                        {
                                            mirroring.remove();
                                        }

                                        cx.notify();
                                    },
                                    self,
                                    cx,
                                ))
                            }),
                    ),
            )
        })
        .when(mirrors, |body| {
            body.child(self.in_the_ring(
                "offer-musicbrainz-copy",
                switch_row(
                    words::settings_online::offer_the_copy_to_your_phones(),
                    words::settings_online::off_a_phone_asks_this_copy_one(),
                    offers,
                    "offer-musicbrainz-copy",
                ),
                move |this, _, cx| this.set_offer_musicbrainz_copy(!offers, cx),
                cx,
            ))
        })
        .when(mirrors, |body| {
            body.child(
                kit::field(
                    "MetaBrainz",
                    self.text_field(
                        "musicbrainz-replication-token",
                        &self.settings_fields.read(cx).replication.clone(),
                        |this, window, cx| this.leave_replication_token(window, cx),
                        cx,
                    ),
                )
                .child(note(words::settings_online::replication_note())),
            )
        })
        .note(words::settings_online::mirror_note())
    }

    pub(crate) fn set_musicbrainz_mirror(&mut self, mirrors: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.musicbrainz_mirror = mirrors);
        self.store(&Setting::Switched(Switch::MusicbrainzMirror, mirrors), cx);
        cx.notify();
    }

    pub(crate) fn set_offer_musicbrainz_copy(&mut self, offers: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.offer_musicbrainz_copy = offers;
        });
        self.store(&Setting::Switched(Switch::OfferMusicbrainzCopy, offers), cx);
        cx.notify();
    }

    pub(super) fn after_scan_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let after_scan = self.library.read(cx).enriches_after_scan();

        kit::rows().child(self.in_the_ring(
            "after-a-scan",
            switch_row(
                words::settings_online::ask_as_soon_as_a_scan(),
                words::settings_online::off_the_reference_is_asked_only(),
                after_scan,
                "after-a-scan",
            ),
            move |this, _, cx| this.set_after_scan(!after_scan, cx),
            cx,
        ))
    }

    pub(super) fn metered_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let online = &cx.global::<ResonateApp>().online;
        let enriches = online.enrich_on_metered;
        let downloads = online.download_on_metered;
        let waiting = self.library.read(cx).is_waiting_on_the_meter();

        kit::rows()
            .child(self.in_the_ring(
                "enrich-on-metered",
                switch_row(
                    words::settings_online::look_things_up_on_a_metered(),
                    words::settings_online::off_the_reference_is_not_asked(),
                    enriches,
                    "enrich-on-metered",
                ),
                move |this, _, cx| this.set_enrich_on_metered(!enriches, cx),
                cx,
            ))
            .child(self.in_the_ring(
                "download-on-metered",
                switch_row(
                    words::settings_online::download_on_a_metered_connection(),
                    words::settings_online::off_a_providers_downloads_wait_for(),
                    downloads,
                    "download-on-metered",
                ),
                move |this, _, cx| this.set_download_on_metered(!downloads, cx),
                cx,
            ))
            .when(waiting, |body| {
                body.child(note(words::settings_online::waiting_on_the_meter()))
            })
            .note(words::settings_online::metered_note())
    }

    pub(crate) fn set_enrich_on_metered(&mut self, enriches: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.enrich_on_metered = enriches);
        self.store(&Setting::Switched(Switch::EnrichOnMetered, enriches), cx);
        cx.notify();
    }

    pub(crate) fn set_download_on_metered(&mut self, downloads: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.download_on_metered = downloads;
        });
        self.store(&Setting::Switched(Switch::DownloadOnMetered, downloads), cx);
        cx.notify();
    }

    pub(super) fn studies_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let studies = self.library.read(cx).studies();
        let by_sound = cx.global::<ResonateApp>().by_sound.load(Ordering::Acquire);

        kit::rows()
            .child(self.in_the_ring(
                "studying-tracks",
                switch_row(
                    words::settings_online::study_every_track_as_a_lookup(),
                    words::settings_online::off_a_track_is_decoded_only(),
                    studies,
                    "studying-tracks",
                ),
                move |this, _, cx| this.set_studies(!studies, cx),
                cx,
            ))
            .child(self.in_the_ring(
                "identifying-by-sound",
                switch_row(
                    words::settings_online::name_a_track_nothing_else_can(),
                    words::settings_online::off_no_tracks_sound_is_sent(),
                    by_sound,
                    "identifying-by-sound",
                ),
                move |this, _, cx| this.set_by_sound(!by_sound, cx),
                cx,
            ))
            .note(words::settings_online::by_sound_note())
    }

    pub(crate) fn set_by_sound(&mut self, by_sound: bool, cx: &mut Context<Self>) {
        cx.global::<ResonateApp>()
            .by_sound
            .store(by_sound, Ordering::Release);
        self.store(&Setting::Switched(Switch::IdentifyBySound, by_sound), cx);
        cx.notify();
    }

    pub(super) fn lyrics_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let lyrics = self.library.read(cx).fetches_lyrics();
        let by_the_locale = cx
            .global::<ResonateApp>()
            .lyrics_by_the_locale
            .load(Ordering::Acquire);

        kit::rows()
            .child(self.in_the_ring(
                "fetching-lyrics",
                switch_row(
                    words::settings_online::fetch_lyrics_for_every_track_as(),
                    words::settings_online::off_words_are_asked_for_only(),
                    lyrics,
                    "fetching-lyrics",
                ),
                move |this, _, cx| this.set_lyrics(!lyrics, cx),
                cx,
            ))
            .child(self.in_the_ring(
                "lyrics-by-the-locale",
                switch_row(
                    words::settings_online::choose_a_lyric_sheet_in_the(),
                    words::settings_online::off_of_sheets_in_several_languages(),
                    by_the_locale,
                    "lyrics-by-the-locale",
                ),
                move |this, _, cx| this.set_lyrics_by_the_locale(!by_the_locale, cx),
                cx,
            ))
    }

    pub(crate) fn set_lyrics_by_the_locale(&mut self, by_the_locale: bool, cx: &mut Context<Self>) {
        cx.global::<ResonateApp>()
            .lyrics_by_the_locale
            .store(by_the_locale, Ordering::Release);
        self.store(
            &Setting::Switched(Switch::LyricsLanguageFromLocale, by_the_locale),
            cx,
        );
        cx.notify();
    }

    pub(super) fn new_releases_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let online = &cx.global::<ResonateApp>().online;
        let looks = online.new_releases;
        let favourites_only = online.new_releases_favourites_only;

        kit::rows()
            .child(self.in_the_ring(
                "new-releases",
                switch_row(
                    words::settings_online::look_for_new_releases(),
                    words::settings_online::off_no_artist_is_asked_for_new(),
                    looks,
                    "new-releases",
                ),
                move |this, _, cx| this.look_for_new_releases(!looks, cx),
                cx,
            ))
            .child(self.in_the_ring(
                "new-releases-favourites-only",
                switch_row(
                    words::settings_online::only_from_favourite_artists(),
                    words::settings_online::off_every_artist_held_is_asked(),
                    favourites_only,
                    "new-releases-favourites-only",
                ),
                move |this, _, cx| this.look_only_among_favourites(!favourites_only, cx),
                cx,
            ))
            .note(words::settings_online::new_releases_note())
    }

    pub(crate) fn look_for_new_releases(&mut self, looks: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.new_releases = looks);
        self.store(&Setting::Switched(Switch::NewReleases, looks), cx);
        self.library.update(cx, |library, cx| match looks {
            true => library.look_for_new_releases(cx),
            false => library.stop_looking_for_new_releases(),
        });
        cx.notify();
    }

    pub(crate) fn look_only_among_favourites(&mut self, only: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.new_releases_favourites_only = only;
        });
        self.store(
            &Setting::Switched(Switch::NewReleasesFavouritesOnly, only),
            cx,
        );
        cx.notify();
    }

    pub(super) fn recognition_group(&mut self, cx: &mut Context<Self>) -> Rows {
        kit::rows()
            .child(
                kit::field(
                    "AcoustID",
                    self.text_field(
                        "acoustid-key",
                        &self.settings_fields.read(cx).acoustid.clone(),
                        |this, window, cx| this.leave_acoustid_key(window, cx),
                        cx,
                    ),
                )
                .child(note(words::settings_online::key_note())),
            )
            .child(
                kit::field(
                    "AudD",
                    self.text_field(
                        "audd-token",
                        &self.settings_fields.read(cx).audd.clone(),
                        |this, window, cx| this.leave_audd_token(window, cx),
                        cx,
                    ),
                )
                .child(note(words::settings_online::token_note())),
            )
    }

    pub(super) fn submitting_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let given = !self
            .settings_fields
            .read(cx)
            .listenbrainz
            .read(cx)
            .text()
            .trim()
            .is_empty();
        let armed = self.is_armed(&Armed::TellTheEarlierPlays, cx);
        let asked = self.settings_pane.read(cx).shown.earlier_plays_asked;

        kit::rows()
            .child(kit::field(
                words::settings_online::user_token(),
                self.text_field(
                    "listenbrainz-token",
                    &self.settings_fields.read(cx).listenbrainz.clone(),
                    |this, window, cx| this.leave_listenbrainz_token(window, cx),
                    cx,
                ),
            ))
            .when(given, |body| {
                body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(kit::action_row().child(action(
                            "send-the-earlier-plays",
                            if armed {
                                words::settings_online::press_again_to_send_every_earlier()
                            } else {
                                words::settings_online::send_earlier_plays()
                            },
                            Icon::Export,
                            asked,
                            move |this, _, cx| {
                                if armed {
                                    this.send_the_earlier_plays(cx);
                                } else {
                                    this.arm(Armed::TellTheEarlierPlays, cx);
                                    cx.notify();
                                }
                            },
                            self,
                            cx,
                        )))
                        .child(note(if asked {
                            words::settings_online::earlier_plays_asked()
                        } else {
                            words::settings_online::earlier_plays_note()
                        })),
                )
            })
            .note(words::settings_online::submitting_note())
    }

    fn send_the_earlier_plays(&mut self, cx: &mut Context<Self>) {
        self.lower(&Armed::TellTheEarlierPlays, cx);

        let asked = self
            .library
            .update(cx, |library, cx| library.tell_earlier_listens(cx));

        self.settings_pane
            .update(cx, |pane, _| pane.shown.earlier_plays_asked = asked);
        cx.notify();
    }

    pub(super) fn listening_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let listen = self.listen.read(cx);
        let from = HeardFrom::of(listen.from());
        let length = ClipLength(listen.length());

        kit::rows()
            .child(kit::field(
                words::settings_online::listen_to(),
                self.choices("listen-from", from, cx, |this, from: HeardFrom, cx| {
                    let listening = match from {
                        HeardFrom::Desktop => Listening::Desktop,
                        HeardFrom::Microphone => Listening::Microphone(None),
                    };

                    this.listen_from(listening, cx);
                }),
            ))
            .child(kit::field(
                words::settings_online::r#for(),
                self.choices("listen-for", length, cx, |this, length: ClipLength, cx| {
                    this.listen_for(length.0, cx);
                }),
            ))
            .note(words::settings_online::listening_note())
    }
}

impl RootView {
    pub(crate) fn set_explore(&mut self, enabled: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.explore_disabled = !enabled);
        self.clear_explore(cx);
        self.store(&Setting::Switched(Switch::Explore, enabled), cx);
        cx.refresh_windows();
    }

    pub(crate) fn suggest_by(&mut self, chosen: SuggestionAlgorithm, cx: &mut Context<Self>) {
        if cx.global::<ResonateApp>().online.suggestion_algorithm == chosen {
            return;
        }

        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.suggestion_algorithm = chosen;
        });
        self.store(&Setting::SuggestionAlgorithm(chosen), cx);
        cx.refresh_windows();
    }

    pub(crate) fn set_online(&mut self, on: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.enabled = on);
        self.library
            .update(cx, |library, cx| library.set_online(on, cx));
        self.analysis.update(cx, |analysis, cx| {
            analysis.reach(on);
            cx.notify();
        });
        self.store(&Setting::Switched(Switch::Online, on), cx);
    }

    pub(crate) fn set_after_scan(&mut self, after_scan: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.after_scan = after_scan);
        self.library
            .update(cx, |library, cx| library.set_after_scan(after_scan, cx));
        self.store(&Setting::Switched(Switch::EnrichAfterScan, after_scan), cx);
    }

    pub(crate) fn set_studies(&mut self, studies: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.studies = studies);
        self.library
            .update(cx, |library, cx| library.set_studies(studies, cx));
        self.store(&Setting::Switched(Switch::Study, studies), cx);
    }

    pub(crate) fn set_lyrics(&mut self, lyrics: bool, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| global.online.lyrics = lyrics);
        self.library
            .update(cx, |library, cx| library.set_lyrics(lyrics, cx));
        self.store(&Setting::Switched(Switch::FetchLyrics, lyrics), cx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use gpui::TestAppContext;
    use parking_lot::Mutex;
    use resonate_library::Library;

    use super::*;
    use crate::{
        Mirroring,
        driven::Driven,
        views::settings::{find::Category, pages::reach},
    };

    const SECONDS_IN_AN_HOUR: u64 = 3_600;
    const FOLLOWED_TO: u64 = 171_234;

    fn hours_ago(hours: u64) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock reads after the epoch")
            .as_secs()
            - hours * SECONDS_IN_AN_HOUR
    }

    fn held(followed: Option<MirrorFollowed>, unmade: Option<UpdateUnmade>) -> MirrorTold {
        MirrorTold::Held {
            dump: "20260301-001001".to_owned(),
            bytes: 4_200_000_000,
            followed,
            follows: MirrorFollows::TheChanges,
            offered: true,
            unmade,
        }
    }

    const UPDATING: UpdateStanding = UpdateStanding {
        step: UpdateStep::Applying,
        packet: FOLLOWED_TO + 2,
        newest: Some(FOLLOWED_TO + 4),
        applied: 1,
        due: Some(4),
        done: Some((120, 480)),
    };

    #[test]
    fn a_copy_held_says_its_export_its_size_and_the_packet_it_follows_the_changes_to() {
        let three_hours_ago = hours_ago(3);
        let followed = Some(MirrorFollowed {
            packet: FOLLOWED_TO,
            at: three_hours_ago,
        });

        assert_eq!(
            mirror_said(&held(followed, None)),
            "The export of 20260301-001001 is held, 4.2 GB on disc."
        );
        assert_eq!(
            followed_said(followed, MirrorFollows::TheChanges),
            "It follows MusicBrainz's changes up to packet 171234, applied 3 hours ago."
        );
        assert_eq!(
            followed_said(None, MirrorFollows::TheChanges),
            "It follows MusicBrainz's changes; no packet has been applied since the export yet."
        );
        assert_eq!(
            followed_said(None, MirrorFollows::NoToken),
            "It does not follow MusicBrainz's changes, since no MetaBrainz token is set."
        );
        assert_eq!(
            followed_said(followed, MirrorFollows::NoToken),
            "It followed MusicBrainz's changes up to packet 171234, applied 3 hours ago, and follows them no further, since no MetaBrainz token is set."
        );
    }

    #[test]
    fn an_update_says_the_packet_applied_of_the_newest_and_how_far_within_it() {
        let unbounded = UpdateStanding {
            newest: None,
            due: None,
            step: UpdateStep::Asking,
            done: None,
            ..UPDATING
        };

        assert_eq!(
            updating_said(&UPDATING),
            "Updating: packet 171236 of 171238."
        );
        assert_eq!(
            packets_standing(&UPDATING),
            ("1 of 4 packets".to_owned(), 0.25)
        );
        assert_eq!(
            within_the_packet(&UPDATING),
            ("120 of 480 changes".to_owned(), 0.25)
        );
        assert_eq!(updating_said(&unbounded), "Updating: packet 171236.");
        assert_eq!(
            packets_standing(&unbounded),
            ("1 packet applied".to_owned(), 0.0)
        );
        assert_eq!(update_step_said(&unbounded), "Asking for packet 171236");
        assert!(MirrorTold::Updating(UPDATING).holds_a_copy());
    }

    struct Followed {
        told: Mutex<MirrorTold>,
        updates: AtomicUsize,
        stops: AtomicUsize,
    }

    impl Mirroring for Followed {
        fn told(&self) -> MirrorTold {
            self.told.lock().clone()
        }

        fn build(&self) {}

        fn cancel(&self) {}

        fn update(&self) {
            self.updates.fetch_add(1, Ordering::Relaxed);
            *self.told.lock() = MirrorTold::Updating(UPDATING);
        }

        fn stop_updating(&self) {
            self.stops.fetch_add(1, Ordering::Relaxed);
            *self.told.lock() = held(None, None);
        }

        fn remove(&self) {}
    }

    #[gpui::test]
    fn a_held_copy_shows_its_packet_and_an_update_asked_draws_its_progress_until_stopped(
        cx: &mut TestAppContext,
    ) {
        let followed = Some(MirrorFollowed {
            packet: FOLLOWED_TO,
            at: hours_ago(3),
        });
        let seam = Arc::new(Followed {
            told: Mutex::new(held(followed, None)),
            updates: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
        });
        let mut driven = Driven::open(cx, Arc::new(Library::open_in_memory().expect("a catalog")));
        let mirroring = Arc::clone(&seam) as Arc<dyn Mirroring>;
        let root = driven.root.clone();
        let followed_line: &'static str =
            Box::leak(followed_said(followed, MirrorFollows::TheChanges).into_boxed_str());

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|app, _| {
                app.mirroring = Some(mirroring);
                app.online.musicbrainz_mirror = true;
            });
        });
        driven.click("tab-settings");
        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.open_the_place(Category::Online, None, cx)
            });
        });
        driven.settle();

        reach(&mut driven, followed_line);
        reach(&mut driven, "musicbrainz-mirror-remove");
        reach(&mut driven, "musicbrainz-mirror-update");
        driven.click("musicbrainz-mirror-update");
        driven.settle();
        reach(&mut driven, MIRROR_UPDATE_PACKETS);
        reach(&mut driven, "musicbrainz-mirror-stop-updating");

        let offered_again = driven
            .cx
            .debug_bounds("musicbrainz-mirror-update")
            .is_some();
        let removable = driven
            .cx
            .debug_bounds("musicbrainz-mirror-remove")
            .is_some();

        driven.click("musicbrainz-mirror-stop-updating");
        driven.settle();
        reach(&mut driven, "musicbrainz-mirror-update");

        assert!(!offered_again);
        assert!(removable);
        assert_eq!(seam.updates.load(Ordering::Relaxed), 1);
        assert_eq!(seam.stops.load(Ordering::Relaxed), 1);
        assert!(driven.cx.debug_bounds(MIRROR_UPDATE_PACKETS).is_none());
    }
}
