use std::{path::PathBuf, sync::Arc};

use clap::ValueEnum;
#[cfg(feature = "online")]
use parking_lot::Mutex;
use resonate_core::{Switch, Trim};
use resonate_engine::{
    DitherKind, FilterPhase, NodeName, NoiseShaping, Plays, PreviousRestarts, Quality,
    ReplayGainMode, SkipUnderRepeat,
};
use resonate_eq::Binding;
use resonate_library::{
    HistoryKept, Library, ListeningService, SearchOrder, SearchSource, ServiceOrder,
};
use resonate_ui::{ChordSpelling, KeyAction, Setting, SettingChange, Settings};
use toml_edit::{Array, Value};

#[cfg(feature = "online")]
use crate::online;
use crate::{
    ConfigKey,
    cli::{DitherArg, FilterPhaseArg, NoiseShapingArg, QualityArg},
    config::{self, Config, Editing},
    metered,
    vocabulary::Meaning,
};

mod setups;

const MILLIBELS_PER_DECIBEL: f64 = 100.0;

pub struct File {
    path: PathBuf,
    #[cfg(feature = "online")]
    held: Mutex<Config>,
    catalog: Option<Arc<Library>>,
}

impl File {
    #[cfg(feature = "online")]
    pub fn at(path: PathBuf, held: Config) -> Self {
        Self {
            path,
            held: Mutex::new(held),
            catalog: None,
        }
    }

    #[cfg(not(feature = "online"))]
    pub fn at(path: PathBuf, _: Config) -> Self {
        Self {
            path,
            catalog: None,
        }
    }

    pub fn signing_out_in(self, catalog: &Arc<Library>) -> Self {
        Self {
            catalog: Some(Arc::clone(catalog)),
            ..self
        }
    }

    #[cfg(feature = "online")]
    fn reread(&self) -> Config {
        let mut held = self.held.lock();

        match config::load(Some(&self.path)) {
            Ok(read) => *held = read,

            Err(error) => {
                tracing::warn!(%error, "the settings file would not read again after a write; the last read stands")
            }
        }
        held.clone()
    }

    fn signed_out(&self, changes: &[SettingChange]) {
        let Some(catalog) = &self.catalog else {
            return;
        };

        for service in changes.iter().filter_map(signs_out_of) {
            match catalog.stop_telling(service) {
                Ok(true) => tracing::info!(
                    service = service.name(),
                    "a service signed out of holds the history back no longer"
                ),
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "a service's mark could not be let go of"),
            }
        }
    }
}

fn signs_out_of(change: &SettingChange) -> Option<ListeningService> {
    match change {
        SettingChange::Store(Setting::ListenbrainzToken(token)) if token.trim().is_empty() => {
            Some(ListeningService::ListenBrainz)
        }

        SettingChange::Store(Setting::LastfmSession(session)) if session.trim().is_empty() => {
            Some(ListeningService::LastFm)
        }

        SettingChange::Forget(ConfigKey::ListenbrainzToken) => Some(ListeningService::ListenBrainz),
        SettingChange::Forget(ConfigKey::LastfmSession) => Some(ListeningService::LastFm),
        _ => None,
    }
}

fn written(editing: &mut Editing<'_>, key: ConfigKey, value: Option<Value>) {
    match value {
        Some(value) => editing.store(key, value),
        None => editing.clear(key),
    }
}

fn bound(
    editing: &mut Editing<'_>,
    sink: &NodeName,
    binding: Option<&Binding>,
) -> crate::Result<()> {
    match binding {
        Some(binding) => editing.store_in_table(
            ConfigKey::EqualiserFor,
            sink.as_str(),
            config::written(binding),
        ),

        None => {
            editing.clear_in_table(ConfigKey::EqualiserFor, sink.as_str());
            Ok(())
        }
    }
}

fn preferred(
    editing: &mut Editing<'_>,
    sink: &NodeName,
    measurer: Option<&str>,
) -> crate::Result<()> {
    match measurer
        .map(str::trim)
        .filter(|measurer| !measurer.is_empty())
    {
        Some(measurer) => {
            editing.store_in_table(ConfigKey::EqualiserMeasurerFor, sink.as_str(), measurer)
        }

        None => {
            editing.clear_in_table(ConfigKey::EqualiserMeasurerFor, sink.as_str());
            Ok(())
        }
    }
}

fn learnt(editing: &mut Editing<'_>, sink: &NodeName, plays: Option<&Plays>) -> crate::Result<()> {
    match plays {
        Some(plays) => editing.store_in_table(
            ConfigKey::FormatsLearntFor,
            sink.as_str(),
            config::learnt_written(plays),
        ),

        None => {
            editing.clear_in_table(ConfigKey::FormatsLearntFor, sink.as_str());
            Ok(())
        }
    }
}

fn rebound(
    editing: &mut Editing<'_>,
    action: KeyAction,
    chords: Option<&[ChordSpelling]>,
) -> crate::Result<()> {
    match chords {
        Some(chords) => editing.store_in_table(
            ConfigKey::Keys,
            action.as_str(),
            chords.iter().map(ChordSpelling::as_str).collect::<Array>(),
        ),

        None => {
            editing.clear_in_table(ConfigKey::Keys, action.as_str());
            Ok(())
        }
    }
}

impl Settings for File {
    fn apply(&self, changes: &[SettingChange]) -> resonate_ui::Result<()> {
        let Some(first) = changes.first() else {
            return Ok(());
        };
        let mut refused = None;

        let written = config::edit(&self.path, |editing| {
            for change in changes {
                let applied = match change {
                    SettingChange::Store(setting) => stored(editing, setting),

                    SettingChange::Forget(key) => {
                        forgotten(editing, *key);
                        Ok(())
                    }
                };

                if let Err(error) = applied {
                    refused.get_or_insert(error);
                }
            }
            Ok(())
        });

        if let Err(error) = written {
            tracing::error!(%error, "the settings file could not be written");
            return Err(resonate_ui::Error::SettingNotStored { key: first.key() });
        }

        self.signed_out(changes);

        for change in changes {
            match change {
                #[cfg(feature = "online")]
                SettingChange::Store(Setting::Switched(Switch::Online, on)) => {
                    online::reach(&self.reread(), *on);
                }

                #[cfg(feature = "online")]
                SettingChange::Forget(ConfigKey::Online) => {
                    online::reach(&self.reread(), ConfigKey::Online.switched(None));
                }

                #[cfg(feature = "online")]
                SettingChange::Store(Setting::Switched(Switch::EnrichOnMetered, allowed)) => {
                    metered::allow_lookups(*allowed);
                }

                #[cfg(feature = "online")]
                SettingChange::Forget(ConfigKey::EnrichOnMetered) => {
                    metered::allow_lookups(ConfigKey::EnrichOnMetered.switched(None));
                }

                #[cfg(feature = "online")]
                SettingChange::Store(Setting::Switched(Switch::MusicbrainzMirror, mirrors)) => {
                    crate::musicbrainz::follow(&self.reread(), *mirrors);
                }

                #[cfg(feature = "online")]
                SettingChange::Store(Setting::MusicbrainzReplicationToken(_)) => {
                    crate::musicbrainz::follow_the_changes(&self.reread());
                }

                #[cfg(feature = "online")]
                SettingChange::Forget(ConfigKey::MusicbrainzMirror) => {
                    crate::musicbrainz::follow(
                        &self.reread(),
                        ConfigKey::MusicbrainzMirror.switched(None),
                    );
                }

                SettingChange::Store(Setting::Switched(Switch::DownloadOnMetered, allowed)) => {
                    metered::allow_downloads(*allowed);
                }

                SettingChange::Forget(ConfigKey::DownloadOnMetered) => {
                    metered::allow_downloads(ConfigKey::DownloadOnMetered.switched(None));
                }

                _ => {}
            }
        }
        refused.map_or(Ok(()), Err)
    }
}

fn stored(editing: &mut Editing<'_>, setting: &Setting) -> resonate_ui::Result<()> {
    let key = setting.key();
    let value: Option<Value> = match setting {
        Setting::EqualiserFor { sink, binding } => {
            return written_as_a_binding(setting, bound(editing, sink, binding.as_ref()));
        }

        Setting::Roles { scheme, roles } => {
            return written_as_a_binding(setting, editing.store_roles(scheme, *roles));
        }

        Setting::EqualiserMeasurerFor { sink, measurer } => {
            return written_as_a_binding(setting, preferred(editing, sink, measurer.as_deref()));
        }

        Setting::FormatsLearntFor { sink, plays } => {
            return written_as_a_binding(setting, learnt(editing, sink, plays.as_ref()));
        }

        Setting::KeysFor { action, chords } => {
            return written_as_a_binding(setting, rebound(editing, *action, chords.as_deref()));
        }

        Setting::OutputSetupsFor { sink, setups } => {
            return written_as_a_binding(setting, setups::put(editing, sink, setups));
        }

        Setting::EqualiserMeasurer(measurer) => given_or_cleared(measurer.as_deref().unwrap_or("")),
        Setting::EqualiserProfile(binding) => binding.as_ref().map(config::written),
        Setting::Sink(name) => name.as_ref().map(|name| name.as_str().into()),
        Setting::Quality(quality) => Some(quality_text(*quality).into()),
        Setting::FilterPhase(phase) => Some(phase_text(*phase).into()),
        Setting::TruePeak(guarded) => Some((*guarded).into()),
        Setting::Restoration(restoration) => Some(restoration.as_str().into()),
        Setting::Crossfeed(crossfeed) => Some(crossfeed.as_str().into()),
        Setting::ChannelFold(fold) => Some(fold.as_str().into()),
        Setting::Balance(balance) => Some(balance.fraction().into()),
        Setting::ChannelSwap(swap) => Some(swap.is_swapped().into()),
        Setting::Polarity(polarity) => Some(polarity.as_str().into()),
        Setting::Dither(dither) => Some(dither_text(*dither).into()),
        Setting::NoiseShaping(shaping) => Some(shaping_text(*shaping).into()),
        Setting::ReplayGain(mode) => Some(replay_gain_text(*mode).into()),
        Setting::PreAmp(trim) => Some(decibels_of(*trim).into()),
        Setting::Untagged(trim) => Some(decibels_of(*trim).into()),
        Setting::BitPerfect(wanted) => Some((*wanted).into()),
        Setting::Dop(marked) => Some((*marked).into()),
        Setting::DsdLikePcm(raised) => Some((*raised).into()),
        Setting::DeviceVolume(handed) => Some((*handed).into()),
        Setting::ForceGraphRate(forced) => Some((*forced).into()),
        Setting::BluetoothWake(on) => Some((*on).into()),

        Setting::BluetoothLead(lead) => {
            let millis = i64::try_from(lead.as_millis())
                .map_err(|_| resonate_ui::Error::SettingNotStored { key: setting.key() })?;
            Some(millis.into())
        }

        Setting::BluetoothAwake(awake) => {
            let seconds = i64::try_from(awake.as_secs())
                .map_err(|_| resonate_ui::Error::SettingNotStored { key: setting.key() })?;
            Some(seconds.into())
        }

        Setting::Buffer(held) => {
            let millis = i64::try_from(held.as_millis())
                .map_err(|_| resonate_ui::Error::SettingNotStored { key: setting.key() })?;
            Some(millis.into())
        }

        Setting::Switched(_, on) => Some((*on).into()),
        Setting::Volume(volume) => Some(as_typed(volume.get()).into()),
        Setting::Speed(speed) => Some(speed.rate().into()),
        Setting::SpeedPitch(pitch) => Some(pitch.as_str().into()),
        Setting::SingAlong(on) => Some((*on).into()),
        Setting::Theme(theme) => Some(theme.as_str().into()),
        Setting::Accent(accent) => accent.map(|accent| accent.as_str().into()),
        Setting::TextSize(size) => Some(size.as_str().into()),
        Setting::Language(chosen) => Some(chosen.as_str().into()),
        Setting::Region(chosen) => Some(chosen.to_string().into()),
        Setting::FollowDesktopScheme(follows) => Some((*follows).into()),
        Setting::FollowDesktopTextSize(follows) => Some((*follows).into()),
        Setting::SkipUnderRepeat(skip) => Some((*skip == SkipUnderRepeat::RepeatsTheQueue).into()),

        Setting::PreviousRestarts(previous) => {
            Some((*previous == PreviousRestarts::RestartsTheTrack).into())
        }

        Setting::ShuffleStyle(style) => Some(style.as_str().into()),
        Setting::SuggestionAlgorithm(chosen) => Some(chosen.as_str().into()),
        Setting::RecompressTo(ceiling) => Some(ceiling.as_str().into()),
        Setting::ShuffleSpreadsArtists(spreads) => Some((*spreads).into()),
        Setting::ShuffleSpreadsAlbums(spreads) => Some((*spreads).into()),
        Setting::ShuffleFreshFirst(fresh) => Some((*fresh).into()),

        Setting::AcoustidKey(key) => {
            let key = key.trim();
            (!key.is_empty()).then(|| key.into())
        }

        Setting::MusicbrainzReplicationToken(token) => {
            let token = token.trim();
            (!token.is_empty()).then(|| token.into())
        }

        Setting::AuddToken(token) => {
            let token = token.trim();
            (!token.is_empty()).then(|| token.into())
        }

        Setting::ListenbrainzToken(token) => {
            let token = token.trim();
            (!token.is_empty()).then(|| token.into())
        }

        Setting::LastfmKey(key) => given_or_cleared(key),
        Setting::LastfmSecret(secret) => given_or_cleared(secret),
        Setting::LastfmSession(session) => given_or_cleared(session),
        Setting::ListenFrom(from) => Some(from.written().into()),

        Setting::ListenFor(length) => {
            Some(i64::try_from(length.as_secs()).unwrap_or(i64::MAX).into())
        }

        Setting::ProviderOrder(order) => (*order != ServiceOrder::default()).then(|| {
            Value::Array(
                order
                    .kinds()
                    .iter()
                    .map(|service| service.scheme())
                    .collect::<Array>(),
            )
        }),

        Setting::SearchOrder(order) => (*order != SearchOrder::default()).then(|| {
            Value::Array(
                order
                    .sources()
                    .iter()
                    .copied()
                    .map(SearchSource::key)
                    .collect::<Array>(),
            )
        }),

        Setting::FlacAbove96kFor(renderers) => (!renderers.is_empty()).then(|| {
            Value::Array(
                renderers
                    .iter()
                    .map(|renderer| renderer.as_str())
                    .collect::<Array>(),
            )
        }),
        Setting::HistoryKept(kept) => Some(match kept {
            HistoryKept::Forever => kept.to_string().into(),
            HistoryKept::Days(days) => i64::from(days.get()).into(),
        }),
        Setting::UpdateDismissed(version) => given_or_cleared(version),
        Setting::WrappedReminded(year) => Some((*year).into()),
        Setting::Welcomed(welcomed) => Some((*welcomed).into()),
        Setting::Discord(on) => Some((*on).into()),
        Setting::DiscordApp(app) => app.map(|app| app.to_string().into()),
        Setting::DiscordShows(shown) => Some(shown.as_str().into()),
        Setting::DiscordArt(pictured) => Some(pictured.as_str().into()),
        Setting::DiscordIcon(icon) => icon.as_ref().map(|icon| icon.as_str().into()),
        Setting::DiscordProgress(shown) => Some((*shown).into()),
        Setting::DiscordPaused(stays) => Some((*stays).into()),
        Setting::SyncServer(given) => given_or_cleared(given),
        Setting::SyncKey(given) => given_or_cleared(given),
        Setting::SyncDevice(given) => given_or_cleared(given),
        Setting::SharedName(given) => given_or_cleared(given),
        Setting::OfferName(given) => given_or_cleared(given),

        Setting::SyncSongs(songs) => {
            Some(Value::Array(songs.named().into_iter().collect::<Array>()))
        }

        Setting::SyncControl(trust) => Some(trust.as_str().into()),
        Setting::MinimiseButton(shown) => Some((*shown).into()),
        Setting::MaximiseButton(shown) => Some((*shown).into()),
        Setting::ReducedMotion(reduced) => Some((*reduced).into()),
        Setting::Scrollbars(mode) => Some(mode.as_str().into()),
        Setting::SpectrumTilt(tilt) => Some(tilt.as_str().into()),
        Setting::SpectrumFloor(floor) => Some(floor.as_str().into()),
        Setting::SpectrumBands(bands) => Some(bands.as_str().into()),
        Setting::SpectrumFalls(falls) => Some(falls.as_str().into()),
        Setting::SuggestionsTab(shown) => Some((*shown).into()),
        Setting::MissingTab(shown) => Some((*shown).into()),
        Setting::TabCounts(shown) => Some((*shown).into()),
        Setting::LastTab(tab) => Some(tab.as_str().into()),
        Setting::ArtistsDrawn(drawn) => Some(drawn.as_str().into()),
        Setting::OtherDevicesFolded(folded) => Some((*folded).into()),
        Setting::SidebarWidth(width) => Some(i64::from(width.get()).into()),
        Setting::CompactSidebar(compact) => Some((*compact).into()),
        Setting::WindowSize(size) => Some(format!("{}x{}", size.width(), size.height()).into()),
        Setting::LastSettingsCategory(category) => Some(category.as_str().into()),
        Setting::OrganiseAs(template) => Some(template.as_str().into()),

        Setting::Inbox(folder) => {
            let folder = folder
                .to_str()
                .ok_or(resonate_ui::Error::SettingNotStored { key: setting.key() })?;
            Some(folder.into())
        }

        Setting::Vault(folder) => {
            let folder = folder
                .to_str()
                .ok_or(resonate_ui::Error::SettingNotStored { key: setting.key() })?;
            Some(folder.into())
        }

        Setting::MusicExtensions(extensions) => Some(Value::Array(
            extensions
                .selected()
                .map(|extension| format!(".{extension}"))
                .collect::<Array>(),
        )),
        Setting::MinimumLength(length) => Some(i64::from(length.seconds()).into()),

        Setting::MusicFolder(folder) => {
            let folder = folder
                .to_str()
                .ok_or(resonate_ui::Error::SettingNotStored { key: setting.key() })?;
            Some(folder.into())
        }

        Setting::Convolution(held) => {
            let held = held
                .as_deref()
                .map(|path| {
                    path.to_str()
                        .ok_or(resonate_ui::Error::SettingNotStored { key: setting.key() })
                })
                .transpose()?;
            held.map(Into::into)
        }

        Setting::SpeakerAngle(angle) => Some(i64::from(angle.degrees()).into()),
        Setting::SpeakerElevation(elevation) => Some(i64::from(elevation.degrees()).into()),
        Setting::HeadYaw(yaw) => Some(i64::from(yaw.degrees()).into()),
        Setting::Subsonic(given) => given_or_cleared(given),
        Setting::SubsonicUser(given) => given_or_cleared(given),
        Setting::SubsonicPassword(given) => given_or_cleared(given),
        Setting::Jellyfin(given) => given_or_cleared(given),
        Setting::JellyfinUser(given) => given_or_cleared(given),
        Setting::JellyfinPassword(given) => given_or_cleared(given),
        Setting::JellyfinToken(given) => given_or_cleared(given),
        Setting::JellyfinUserId(given) => given_or_cleared(given),
        Setting::JellyfinDevice(given) => given_or_cleared(given),
        Setting::TidalClientId(given) => given_or_cleared(given),
        Setting::TidalClientSecret(given) => given_or_cleared(given),
        Setting::TidalRefreshToken(given) => given_or_cleared(given),
        Setting::AppleMusicSession(given) => given_or_cleared(given),
        Setting::SpotifyClientId(given) => given_or_cleared(given),
        Setting::SpotifyRefreshToken(given) => given_or_cleared(given),
        Setting::HifiApi(given) => given_or_cleared(given),
        Setting::HifiSecret(given) => given_or_cleared(given),
        Setting::TorboxKey(given) => given_or_cleared(given),
        Setting::Monochrome(given) => given_or_cleared(given),
        Setting::YoutubeMusicCookies(given) => given_or_cleared(given),
        Setting::YtDlp(given) => given_or_cleared(given),
    };

    written(editing, key, value);
    Ok(())
}

fn forgotten(editing: &mut Editing<'_>, key: ConfigKey) {
    match key {
        ConfigKey::RememberTab => {
            editing.clear(ConfigKey::RememberTab);
            editing.clear(ConfigKey::LastTab);
        }

        ConfigKey::RememberWindowSize => {
            editing.clear(ConfigKey::RememberWindowSize);
            editing.clear(ConfigKey::WindowSize);
        }

        ConfigKey::RememberSettingsCategory => {
            editing.clear(ConfigKey::RememberSettingsCategory);
            editing.clear(ConfigKey::LastSettingsCategory);
        }

        _ => editing.clear(key),
    }
}

fn given_or_cleared(given: &str) -> Option<Value> {
    let given = given.trim();
    (!given.is_empty()).then(|| given.into())
}

fn as_typed(single: f32) -> f64 {
    single
        .to_string()
        .parse()
        .unwrap_or_else(|_| f64::from(single))
}

fn written_as_a_binding(setting: &Setting, written: crate::Result<()>) -> resonate_ui::Result<()> {
    written.map_err(|error| {
        tracing::error!(%error, "a binding could not be written");
        resonate_ui::Error::SettingNotStored { key: setting.key() }
    })
}

fn quality_text(quality: Quality) -> String {
    spelt(Meaning::<QualityArg>::meaning(quality))
}

fn phase_text(phase: FilterPhase) -> String {
    spelt(Meaning::<FilterPhaseArg>::meaning(phase))
}

fn dither_text(dither: DitherKind) -> String {
    spelt(Meaning::<DitherArg>::meaning(dither))
}

fn shaping_text(shaping: NoiseShaping) -> String {
    spelt(Meaning::<NoiseShapingArg>::meaning(shaping))
}

fn spelt(value: impl ValueEnum) -> String {
    value
        .to_possible_value()
        .map(|possible| possible.get_name().to_owned())
        .unwrap_or_default()
}

fn decibels_of(trim: Trim) -> f64 {
    f64::from(trim.millibels()) / MILLIBELS_PER_DECIBEL
}

const fn replay_gain_text(mode: ReplayGainMode) -> &'static str {
    match mode {
        ReplayGainMode::Off => "off",
        ReplayGainMode::Track => "track",
        ReplayGainMode::Album => "album",
        ReplayGainMode::Auto => "auto",
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, env, fs, process};

    use resonate_core::{
        Accent, AppId, HeadYaw, Pictured, Presence, RemoteTrust, Shown, SpeakerAngle,
        SpeakerElevation, Switch, TextSize, Theme, os_bytes,
    };
    use resonate_engine::Trial;

    use super::*;

    #[test]
    #[cfg(feature = "online")]
    fn a_file_that_will_not_read_again_leaves_the_last_read_standing_rather_than_the_defaults() {
        let folder = env::temp_dir().join(format!("resonate-settings-reread-{}", process::id()));
        let path = folder.join("config.toml");

        fs::create_dir_all(&folder).expect("a folder");
        fs::write(&path, "musicbrainz-mirror = true\n").expect("a file");

        let file = File::at(path.clone(), Config::default());

        let read = file.reread();

        assert!(read.is_on(Switch::MusicbrainzMirror));

        fs::write(&path, "musicbrainz-mirror = [\n").expect("a broken file");

        let again = file.reread();
        let _ = fs::remove_dir_all(&folder);

        assert!(
            again.is_on(Switch::MusicbrainzMirror),
            "a file that would not read started or stopped the copy as if under defaults"
        );
    }

    #[test]
    fn a_token_cleared_in_the_pane_lets_go_of_its_service_mark_and_a_new_one_keeps_it() {
        let folder =
            env::temp_dir().join(format!("resonate-settings-signed-out-{}", process::id()));
        let path = folder.join("config.toml");
        let library = Arc::new(Library::open_in_memory().expect("a catalog"));
        let services = [ListeningService::ListenBrainz, ListeningService::LastFm];

        for service in services {
            library.tell_earlier_listens(service).expect("a mark");
        }

        let file = File::at(path.clone(), Config::default()).signing_out_in(&library);

        file.apply(&[SettingChange::Store(Setting::ListenbrainzToken(
            "another token".to_owned(),
        ))])
        .expect("a writable config");

        let kept_for_a_new_token = services.map(|service| {
            library
                .earlier_listens_owed(service)
                .expect("the marks read")
        });

        file.apply(&[
            SettingChange::Store(Setting::ListenbrainzToken(" ".to_owned())),
            SettingChange::Forget(ConfigKey::LastfmSession),
        ])
        .expect("a writable config");

        let kept_once_signed_out = services.map(|service| {
            library
                .earlier_listens_owed(service)
                .expect("the marks read")
        });
        let _ = fs::remove_dir_all(&folder);

        assert_eq!(kept_for_a_new_token, [true, true]);
        assert_eq!(kept_once_signed_out, [false, false]);
    }

    #[test]
    fn music_filters_written_by_the_pane_read_back_and_reset_to_the_current_behavior() {
        let folder = env::temp_dir().join(format!("resonate-settings-filters-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let filters = resonate_library::MusicFilters {
            extensions: resonate_library::MusicExtensions::parse(&[".MP3", ".flac", ".m4a"])
                .expect("supported extensions"),
            minimum_length: resonate_library::MinimumLength::new(600).expect("ten minutes"),
        };

        file.apply(&[
            SettingChange::Store(Setting::MusicExtensions(filters.extensions)),
            SettingChange::Store(Setting::MinimumLength(filters.minimum_length)),
        ])
        .expect("a writable config");

        assert_eq!(
            config::load(Some(&path))
                .expect("the config reads")
                .music_filters(),
            filters
        );

        file.apply(&[
            SettingChange::Forget(ConfigKey::MusicExtensions),
            SettingChange::Forget(ConfigKey::MinimumLength),
        ])
        .expect("resetting the filters");

        assert_eq!(
            config::load(Some(&path))
                .expect("the config reads")
                .music_filters(),
            resonate_library::MusicFilters::default()
        );

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_volume_is_written_as_the_figure_it_is_rather_than_the_float_widened() {
        assert_eq!(as_typed(0.7).to_string(), "0.7");
        assert_eq!(as_typed(0.25), 0.25);
        assert_eq!(as_typed(1.0), 1.0);
        assert_ne!(f64::from(0.7_f32).to_string(), "0.7");
    }

    #[test]
    fn every_noise_shaping_the_pane_writes_reads_back_as_itself() {
        let folder = env::temp_dir().join(format!("resonate-settings-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        for shaping in [
            NoiseShaping::None,
            NoiseShaping::Lipshitz,
            NoiseShaping::Threshold,
        ] {
            file.apply(&[SettingChange::Store(Setting::NoiseShaping(shaping))])
                .expect("a writable temporary directory");

            assert_eq!(
                config::load(Some(&path))
                    .expect("the file reads back")
                    .noise_shaping,
                Some(shaping)
            );
        }

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn every_replay_gain_mode_the_pane_writes_reads_back_as_itself() {
        let folder = env::temp_dir().join(format!("resonate-settings-gain-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        for mode in [
            ReplayGainMode::Off,
            ReplayGainMode::Track,
            ReplayGainMode::Album,
            ReplayGainMode::Auto,
        ] {
            file.apply(&[SettingChange::Store(Setting::ReplayGain(mode))])
                .expect("a writable temporary directory");

            assert_eq!(
                config::load(Some(&path))
                    .expect("the file reads back")
                    .replay_gain,
                Some(mode)
            );
        }

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn every_youtube_music_setting_the_pane_writes_reads_back_as_itself() {
        let folder = env::temp_dir().join(format!("resonate-settings-ytmusic-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        file.apply(&[
            SettingChange::Store(Setting::Switched(Switch::YoutubeMusic, true)),
            SettingChange::Store(Setting::YoutubeMusicCookies("firefox".to_owned())),
            SettingChange::Store(Setting::YtDlp("/opt/yt-dlp".to_owned())),
            SettingChange::Store(Setting::Switched(Switch::YoutubeMusicKeepOrder, false)),
        ])
        .expect("a writable temporary directory");

        let written = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[
            SettingChange::Store(Setting::YoutubeMusicCookies(String::new())),
            SettingChange::Store(Setting::YtDlp(String::new())),
        ])
        .expect("a writable temporary directory");

        let cleared = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(written.switches.said(Switch::YoutubeMusic), Some(true));
        assert_eq!(written.youtube_music_cookies.as_deref(), Some("firefox"));
        assert_eq!(written.yt_dlp.as_deref(), Some("/opt/yt-dlp"));
        assert_eq!(
            written.switches.said(Switch::YoutubeMusicKeepOrder),
            Some(false)
        );
        assert_eq!(cleared.youtube_music_cookies, None);
        assert_eq!(cleared.yt_dlp, None);
    }

    #[test]
    fn the_year_wrapped_was_recalled_for_is_kept_beside_a_file_written_before_it() {
        let folder = env::temp_dir().join(format!("resonate-settings-reminded-{}", process::id()));
        let path = folder.join("config.toml");

        fs::create_dir_all(&folder).expect("a writable temporary directory");
        fs::write(&path, "update-dismissed = \"0.9.0\"\n").expect("a writable temporary file");

        let older = config::load(Some(&path)).expect("a file from before the key reads");

        File::at(path.clone(), older.clone())
            .apply(&[SettingChange::Store(Setting::WrappedReminded(2026))])
            .expect("a writable temporary directory");

        let kept = config::load(Some(&path)).expect("the file reads back");
        let written = fs::read_to_string(&path).expect("the file is there");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(older.wrapped_reminded, None);
        assert_eq!(kept.wrapped_reminded, Some(2026));
        assert_eq!(kept.update_dismissed.as_deref(), Some("0.9.0"));
        assert!(written.contains("wrapped-reminded = 2026"), "{written}");
    }

    #[test]
    fn the_order_the_pane_writes_reads_back_and_the_order_as_built_takes_the_key_out() {
        let folder = env::temp_dir().join(format!("resonate-settings-order-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let raised = ServiceOrder::default().moved(resonate_library::ServiceKind::YoutubeMusic, 0);

        file.apply(&[SettingChange::Store(Setting::ProviderOrder(raised.clone()))])
            .expect("a writable temporary directory");

        let written = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Store(Setting::ProviderOrder(
            ServiceOrder::default(),
        ))])
        .expect("a writable temporary directory");

        let text = fs::read_to_string(&path).expect("the file is there");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(written.provider_order, raised);
        assert!(!text.contains("provider-order"), "{text}");
    }

    #[test]
    fn the_search_order_the_pane_writes_reads_back_and_the_order_as_built_takes_the_key_out() {
        let folder = env::temp_dir().join(format!("resonate-settings-search-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        let apple = SearchSource::Service(resonate_library::ServiceKind::AppleMusic);
        let orders = [
            SearchOrder::default().moved(apple, 0),
            SearchOrder::of([apple]),
            SearchOrder::of([]),
        ];

        for order in orders {
            file.apply(&[SettingChange::Store(Setting::SearchOrder(order.clone()))])
                .expect("a writable temporary directory");

            let written = config::load(Some(&path)).expect("the file reads back");

            assert_eq!(written.search_order, order);
        }

        file.apply(&[SettingChange::Store(Setting::SearchOrder(
            SearchOrder::default(),
        ))])
        .expect("a writable temporary directory");

        let text = fs::read_to_string(&path).expect("the file is there");
        let _ = fs::remove_dir_all(folder);

        assert!(!text.contains("search-order"), "{text}");
    }

    #[test]
    fn the_roles_the_pane_writes_read_back_as_the_backends_table() {
        let folder = env::temp_dir().join(format!("resonate-settings-roles-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let stream_only = resonate_providers::Roles {
            stream: true,
            download: false,
        };

        file.apply(&[
            SettingChange::Store(Setting::Roles {
                scheme: "tidal".to_owned(),
                roles: stream_only,
            }),
            SettingChange::Store(Setting::Roles {
                scheme: "ytmusic".to_owned(),
                roles: resonate_providers::Roles::NONE,
            }),
        ])
        .expect("a writable temporary directory");

        let written = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Forget(ConfigKey::Backends)])
            .expect("a writable temporary directory");

        let cleared = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(written.backends.chosen("tidal"), stream_only);
        assert_eq!(
            written.backends.chosen("ytmusic"),
            resonate_providers::Roles::NONE
        );
        assert_eq!(cleared.backends, resonate_providers::Backends::default());
    }

    #[test]
    fn a_pre_amp_and_an_untagged_gain_the_pane_writes_read_back_as_themselves() {
        let folder = env::temp_dir().join(format!("resonate-settings-levels-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let raised = Trim::from_millibels(300).expect("a trim");
        let lowered = Trim::from_millibels(-650).expect("a trim");

        file.apply(&[SettingChange::Store(Setting::PreAmp(raised))])
            .expect("a writable temporary directory");
        file.apply(&[SettingChange::Store(Setting::Untagged(lowered))])
            .expect("a writable temporary directory");

        let read = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(read.pre_amp, Some(raised));
        assert_eq!(read.untagged, Some(lowered));
    }

    #[test]
    fn a_device_given_its_own_curve_by_the_pane_reads_back_bound_to_it() {
        let folder = env::temp_dir().join(format!("resonate-settings-own-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let sink = NodeName::new("alsa_output.usb-Topping_E30-00.analog-stereo");

        file.apply(&[SettingChange::Store(Setting::EqualiserFor {
            sink: sink.clone(),
            binding: Some(Binding::Own),
        })])
        .expect("a writable temporary directory");
        file.apply(&[SettingChange::Store(Setting::EqualiserProfile(Some(
            Binding::Own,
        )))])
        .expect("a writable temporary directory");

        let bindings = config::load(Some(&path))
            .expect("the file reads back")
            .equaliser_for
            .expect("a table");

        assert_eq!(
            bindings.for_sink(Some(&sink)),
            Some((Some(&sink), &Binding::Own))
        );
        assert_eq!(bindings.fallback(), Some(&Binding::Own));

        file.apply(&[SettingChange::Store(Setting::EqualiserFor {
            sink: sink.clone(),
            binding: None,
        })])
        .expect("a writable temporary directory");

        let bindings = config::load(Some(&path))
            .expect("the file reads back")
            .equaliser_for
            .expect("the fallback is still there");

        assert_eq!(bindings.for_sink(Some(&sink)), Some((None, &Binding::Own)));

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_speaker_angle_the_pane_chooses_reads_back_and_one_put_back_is_gone() {
        let folder = env::temp_dir().join(format!("resonate-settings-angle-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let wide = SpeakerAngle::from_degrees(45).expect("an angle");

        file.apply(&[SettingChange::Store(Setting::SpeakerAngle(wide))])
            .expect("a writable temporary directory");

        let chosen = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Forget(ConfigKey::SpeakerAngle)])
            .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(chosen.speaker_angle(), wide);
        assert_eq!(forgotten.speaker_angle(), SpeakerAngle::STANDARD);
    }

    #[test]
    fn a_speaker_elevation_the_pane_chooses_reads_back_and_one_put_back_is_gone() {
        let folder = env::temp_dir().join(format!("resonate-settings-raised-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let lowered = SpeakerElevation::from_degrees(-15).expect("an elevation");

        file.apply(&[SettingChange::Store(Setting::SpeakerElevation(lowered))])
            .expect("a writable temporary directory");

        let chosen = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Forget(ConfigKey::SpeakerElevation)])
            .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(chosen.speaker_elevation(), lowered);
        assert_eq!(forgotten.speaker_elevation(), SpeakerElevation::LEVEL);
    }

    #[test]
    fn a_head_yaw_the_pane_chooses_reads_back_and_one_put_back_is_gone() {
        let folder = env::temp_dir().join(format!("resonate-settings-yawed-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let turned = HeadYaw::from_degrees(-35).expect("a yaw");

        file.apply(&[SettingChange::Store(Setting::HeadYaw(turned))])
            .expect("a writable temporary directory");

        let chosen = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Forget(ConfigKey::HeadYaw)])
            .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(chosen.head_yaw(), turned);
        assert_eq!(forgotten.head_yaw(), HeadYaw::AHEAD);
    }

    #[test]
    fn a_measurer_the_pane_prefers_reads_back_and_one_put_back_is_gone() {
        let folder = env::temp_dir().join(format!("resonate-settings-measurer-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        file.apply(&[SettingChange::Store(Setting::EqualiserMeasurer(Some(
            "Rtings".to_owned(),
        )))])
        .expect("a writable temporary directory");

        let preferred = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Forget(ConfigKey::EqualiserMeasurer)])
            .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(preferred.equaliser_measurer(), Some("Rtings"));
        assert_eq!(forgotten.equaliser_measurer(), None);
    }

    #[test]
    fn a_measurer_the_pane_prefers_for_one_device_reads_back_beside_the_rest_and_goes_when_cleared()
    {
        let folder =
            env::temp_dir().join(format!("resonate-settings-measurer-for-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let dac = NodeName::new("alsa_output.dac");

        file.apply(&[
            SettingChange::Store(Setting::EqualiserMeasurer(Some("Rtings".to_owned()))),
            SettingChange::Store(Setting::EqualiserMeasurerFor {
                sink: dac.clone(),
                measurer: Some("crinacle".to_owned()),
            }),
        ])
        .expect("a writable temporary directory");

        let preferred = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Store(Setting::EqualiserMeasurerFor {
            sink: dac.clone(),
            measurer: None,
        })])
        .expect("a writable temporary directory");

        let cleared = config::load(Some(&path)).expect("the file reads back");
        let text = fs::read_to_string(&path).expect("the file is there");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(
            preferred.equaliser_measurer_for(Some(&dac)),
            Some("crinacle")
        );
        assert_eq!(cleared.equaliser_measurer_for(Some(&dac)), Some("Rtings"));
        assert!(!text.contains("equaliser-measurer-for"), "{text}");
    }

    #[test]
    fn what_the_pane_learnt_of_a_device_reads_back_and_goes_when_forgotten() {
        let folder = env::temp_dir().join(format!(
            "resonate-settings-formats-learnt-{}",
            process::id()
        ));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let renderer = NodeName::new("upnp:uuid:streamer");
        let plays = Plays::from_iter([Trial::FlacAt192kHz, Trial::SixChannels]);

        file.apply(&[SettingChange::Store(Setting::FormatsLearntFor {
            sink: renderer.clone(),
            plays: Some(plays.clone()),
        })])
        .expect("a writable temporary directory");

        let learnt = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Store(Setting::FormatsLearntFor {
            sink: renderer.clone(),
            plays: None,
        })])
        .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let text = fs::read_to_string(&path).expect("the file is there");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(learnt.formats_learnt_for().of([&renderer]), Some(&plays));
        assert!(forgotten.formats_learnt_for().is_empty());
        assert!(!text.contains("formats-learnt-for"), "{text}");
    }

    #[test]
    fn an_inbox_the_pane_names_reads_back_and_one_put_back_is_gone() {
        let folder = env::temp_dir().join(format!("resonate-settings-inbox-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let inbox = PathBuf::from("/music/inbox");

        file.apply(&[SettingChange::Store(Setting::Inbox(inbox.clone()))])
            .expect("a writable temporary directory");

        let named = config::load(Some(&path))
            .expect("the file reads back")
            .inbox;

        file.apply(&[SettingChange::Forget(ConfigKey::Inbox)])
            .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path))
            .expect("the file reads back")
            .inbox;
        let _ = fs::remove_dir_all(folder);

        assert_eq!(named, Some(inbox));
        assert_eq!(forgotten, None);
    }

    #[test]
    fn what_other_devices_may_do_reads_back_as_chosen_and_one_forgotten_is_everything_again() {
        let folder = env::temp_dir().join(format!("resonate-settings-control-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        for trust in RemoteTrust::ALL {
            file.apply(&[SettingChange::Store(Setting::SyncControl(trust))])
                .expect("a writable temporary directory");

            let read = config::load(Some(&path)).expect("the file reads back");

            assert_eq!(read.sync_control, Some(trust));
        }

        file.apply(&[SettingChange::Forget(ConfigKey::SyncControl)])
            .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(forgotten.sync_control, None);
        assert_eq!(
            forgotten.sync_control.unwrap_or_default(),
            RemoteTrust::Everything
        );
    }

    #[test]
    fn the_metered_switches_read_back_and_one_forgotten_is_the_default_again() {
        let folder = env::temp_dir().join(format!("resonate-settings-metered-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        file.apply(&[
            SettingChange::Store(Setting::Switched(Switch::EnrichOnMetered, true)),
            SettingChange::Store(Setting::Switched(Switch::DownloadOnMetered, false)),
        ])
        .expect("a writable temporary directory");

        let allowed = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[
            SettingChange::Forget(ConfigKey::EnrichOnMetered),
            SettingChange::Forget(ConfigKey::DownloadOnMetered),
        ])
        .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert!(allowed.is_on(Switch::EnrichOnMetered));
        assert!(!allowed.is_on(Switch::DownloadOnMetered));
        assert_eq!(forgotten.switches.said(Switch::EnrichOnMetered), None);
        assert_eq!(forgotten.switches.said(Switch::DownloadOnMetered), None);
        assert!(!forgotten.is_on(Switch::EnrichOnMetered));
        assert!(forgotten.is_on(Switch::DownloadOnMetered));
    }

    #[test]
    fn renderers_the_pane_names_for_flac_read_back_as_vouched_and_none_left_clears_the_key() {
        let folder = env::temp_dir().join(format!("resonate-settings-flac-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let named: BTreeSet<NodeName> = [
            NodeName::new("upnp:uuid:streamer"),
            NodeName::new("upnp:uuid:amplifier"),
        ]
        .into();

        file.apply(&[SettingChange::Store(Setting::FlacAbove96kFor(
            named.clone(),
        ))])
        .expect("a writable temporary directory");

        let read = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Store(Setting::FlacAbove96kFor(
            BTreeSet::new(),
        ))])
        .expect("a writable temporary directory");

        let emptied = fs::read_to_string(&path).expect("the file");
        let cleared = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(read.flac_above_96k_for, named);
        assert!(cleared.flac_above_96k_for.is_empty());
        assert!(!emptied.contains("flac-above-96k-for"), "{emptied}");
    }

    #[test]
    fn a_vault_the_pane_names_reads_back_for_the_next_start() {
        let folder = env::temp_dir().join(format!("resonate-settings-vault-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let vault = PathBuf::from("/archive/vault");

        file.apply(&[SettingChange::Store(Setting::Vault(vault.clone()))])
            .expect("a writable temporary directory");

        let named = config::load(Some(&path))
            .expect("the file reads back")
            .vault;
        let _ = fs::remove_dir_all(folder);

        assert_eq!(named, Some(vault));
    }

    #[test]
    fn a_music_folder_the_pane_names_reads_back_and_one_put_back_is_gone() {
        let folder = env::temp_dir().join(format!("resonate-settings-music-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let music = PathBuf::from("/music/library");

        file.apply(&[SettingChange::Store(Setting::MusicFolder(music.clone()))])
            .expect("a writable temporary directory");

        let named = config::load(Some(&path))
            .expect("the file reads back")
            .music_folder;

        file.apply(&[SettingChange::Forget(ConfigKey::MusicFolder)])
            .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path))
            .expect("the file reads back")
            .music_folder;
        let _ = fs::remove_dir_all(folder);

        assert_eq!(named, Some(music));
        assert_eq!(forgotten, None);
    }

    #[test]
    fn a_batch_lands_whole_in_one_write_and_a_refused_setting_leaves_the_rest() {
        let folder = env::temp_dir().join(format!("resonate-settings-batch-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let unwritable = PathBuf::from(os_bytes::os_string_from(b"/music/\xed\xa0\x80".to_vec()));

        let refused = file.apply(&[
            SettingChange::Store(Setting::Inbox(PathBuf::from("/music/inbox"))),
            SettingChange::Store(Setting::Inbox(unwritable)),
            SettingChange::Store(Setting::Switched(Switch::Resume, false)),
            SettingChange::Store(Setting::Switched(Switch::Notify, false)),
            SettingChange::Forget(ConfigKey::Notify),
        ]);
        let read = config::load(Some(&path)).expect("the file reads back");
        let staged = fs::read_dir(&folder)
            .expect("the folder")
            .flatten()
            .filter(|entry| entry.path() != path)
            .count();
        let _ = fs::remove_dir_all(folder);

        assert!(matches!(
            refused,
            Err(resonate_ui::Error::SettingNotStored {
                key: ConfigKey::Inbox
            })
        ));
        assert_eq!(read.inbox, Some(PathBuf::from("/music/inbox")));
        assert_eq!(read.switches.said(Switch::Resume), Some(false));
        assert_eq!(
            read.switches.said(Switch::Notify),
            None,
            "a setting forgotten after it was stored stood"
        );
        assert_eq!(staged, 0, "a write left something beside the file");
    }

    #[test]
    fn every_discord_setting_the_pane_writes_reads_back_as_the_presence_it_named() {
        let folder = env::temp_dir().join(format!("resonate-settings-discord-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let named = Presence {
            enabled: true,
            app: AppId::parse("1234567890123456789"),
            shown: Shown::Application,
            pictured: Pictured::Nothing,
            icon: resonate_core::Icon::parse("resonate"),
            progress: false,
            while_paused: true,
        };

        for setting in [
            Setting::Discord(named.enabled),
            Setting::DiscordApp(named.app),
            Setting::DiscordShows(named.shown),
            Setting::DiscordArt(named.pictured),
            Setting::DiscordIcon(named.icon.clone()),
            Setting::DiscordProgress(named.progress),
            Setting::DiscordPaused(named.while_paused),
        ] {
            file.apply(&[SettingChange::Store(setting)])
                .expect("a writable temporary directory");
        }

        let read = config::load(Some(&path))
            .expect("the file reads back")
            .presence();

        file.apply(&[SettingChange::Store(Setting::DiscordApp(None))])
            .expect("a writable temporary directory");

        let cleared = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(read, named);
        assert_eq!(cleared.discord_app, None);
        assert!(!cleared.presence().active());
    }

    #[test]
    fn the_other_devices_fold_is_kept_and_a_file_written_before_it_leaves_them_open() {
        let folder = env::temp_dir().join(format!("resonate-settings-fold-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        fs::create_dir_all(&folder).expect("a writable temporary directory");
        fs::write(&path, "tab-counts = true\n").expect("a writable temporary directory");

        let older = config::load(Some(&path)).expect("a file from before the fold reads");

        file.apply(&[SettingChange::Store(Setting::OtherDevicesFolded(true))])
            .expect("a writable temporary directory");

        let folded = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Store(Setting::OtherDevicesFolded(false))])
            .expect("a writable temporary directory");

        let opened = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert!(!older.other_devices_folded());
        assert!(folded.other_devices_folded());
        assert!(folded.tabs().counts);
        assert!(!opened.other_devices_folded());
    }

    #[test]
    fn the_name_the_catalog_is_offered_under_is_written_and_read_back_and_cleared_when_blank() {
        let folder = env::temp_dir().join(format!("resonate-settings-offer-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        file.apply(&[SettingChange::Store(Setting::OfferName("Study".to_owned()))])
            .expect("a writable temporary directory");

        let named = config::load(Some(&path)).expect("the file reads back");

        file.apply(&[SettingChange::Store(Setting::OfferName(String::new()))])
            .expect("a writable temporary directory");

        let cleared = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(
            named.offer_name().map(resonate_upnp::ServerName::as_str),
            Some("Study")
        );
        assert_eq!(cleared.offer_name(), None);
    }

    #[test]
    fn balance_swap_and_polarity_written_by_the_pane_read_back_the_same() {
        let folder = env::temp_dir().join(format!("resonate-settings-balance-{}", process::id()));
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());

        file.apply(&[
            SettingChange::Store(Setting::Balance(resonate_core::Balance::clamped(-40))),
            SettingChange::Store(Setting::ChannelSwap(resonate_core::ChannelSwap::Swapped)),
            SettingChange::Store(Setting::Polarity(resonate_core::Polarity::InvertRight)),
        ])
        .expect("a writable temporary directory");

        let read = config::load(Some(&path)).expect("the file reads back");

        assert_eq!(read.balance, Some(resonate_core::Balance::clamped(-40)));
        assert_eq!(read.channel_swap, Some(resonate_core::ChannelSwap::Swapped));
        assert_eq!(read.polarity, Some(resonate_core::Polarity::InvertRight));

        file.apply(&[
            SettingChange::Forget(ConfigKey::Balance),
            SettingChange::Forget(ConfigKey::SwapChannels),
            SettingChange::Forget(ConfigKey::InvertPolarity),
        ])
        .expect("a writable temporary directory");

        let forgotten = config::load(Some(&path)).expect("the file reads back");
        let _ = fs::remove_dir_all(folder);

        assert_eq!(forgotten.balance, None);
        assert_eq!(forgotten.channel_swap, None);
        assert_eq!(forgotten.polarity, None);
    }

    #[test]
    fn no_two_settings_are_written_under_one_key() {
        let named_by_a_setting: Vec<ConfigKey> = ConfigKey::ALL
            .into_iter()
            .filter(|key| !matches!(key, ConfigKey::Library))
            .collect();

        for key in named_by_a_setting {
            let sharing = ConfigKey::ALL
                .into_iter()
                .filter(|other| other.as_str() == key.as_str())
                .count();

            assert_eq!(sharing, 1, "{key} is written under a name another claims");
        }
    }

    #[test]
    fn the_theme_and_accent_texts_are_the_ones_the_reader_answers_to() {
        for theme in Theme::ALL {
            assert_eq!(Theme::parse(theme.as_str()), Some(theme));
        }

        for accent in Accent::ALL {
            assert_eq!(Accent::parse(accent.as_str()), Some(accent));
        }

        for size in TextSize::ALL {
            assert_eq!(TextSize::parse(size.as_str()), Some(size));
        }
    }
}
