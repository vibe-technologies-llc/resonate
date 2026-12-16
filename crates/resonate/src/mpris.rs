use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use clap::ValueEnum;
use crossbeam_channel::{Receiver, Sender};
use resonate_codec::Sources;
use resonate_core::{FrameSpan, MediaLocation, SourceId, TrackId, ZoneId, ZoneName};
use resonate_engine::{Command, NodeName, Placement, Player, QueueItem, Unclaimed, Zones};
use resonate_library::Library;
use resonate_mpris::{
    HandedOver, Heard, Host, Mpris, Opened, Reloadable, Reloaded, Tunable, Tuned,
};

use crate::{
    arguments::{names_a_sheet, sheet_items},
    cli::{DitherArg, FilterPhaseArg, NoiseShapingArg, QualityArg},
    config, equaliser,
    playlists::Collection,
    vocabulary::Meaning,
};

const IDENTITY: &str = "Resonate";
const DESKTOP_ENTRY: &str = "resonate";
const SANDBOXED_AS: &str = "FLATPAK_ID";
const OPENS_IN_FRONT: bool = true;
const NOW_PLAYING_NEEDS_A_MAIN_LOOP: bool = cfg!(target_os = "macos");
const MIME_TYPES: [&str; 20] = [
    "audio/flac",
    "audio/x-flac",
    "audio/mpeg",
    "audio/mp4",
    "audio/x-m4b",
    "audio/aac",
    "audio/ogg",
    "audio/x-vorbis+ogg",
    "audio/opus",
    "audio/x-opus+ogg",
    "audio/x-wav",
    "audio/wav",
    "audio/x-matroska",
    "audio/x-aiff",
    "audio/aiff",
    "audio/x-caf",
    "audio/x-dsf",
    "audio/x-dff",
    "audio/x-wavpack",
    "audio/x-ape",
];

fn entry_named(sandboxed_as: Option<&str>) -> String {
    sandboxed_as
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or(DESKTOP_ENTRY)
        .to_owned()
}

fn offered_on_the_bus(sources: Vec<SourceId>) -> Vec<SourceId> {
    sources
        .into_iter()
        .filter(crate::served::is_played_in_place)
        .collect()
}

struct Attention {
    changes: Receiver<bool>,
    held: AtomicBool,
}

impl Attention {
    fn held(&self) -> bool {
        for held in self.changes.try_iter() {
            self.held.store(held, Ordering::Release);
        }
        self.held.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub(crate) struct Serving {
    sources: Arc<Sources>,
    library: Option<Arc<Library>>,
    settings: Option<PathBuf>,
    quit: Option<Sender<()>>,
    attention: Option<Arc<Attention>>,
    raise: Option<Sender<()>>,
    #[cfg(feature = "ui")]
    followed: Option<Sender<resonate_ui::Followed>>,
    notify: Arc<AtomicBool>,
    heard_on_the_main_loop: bool,
}

impl Serving {
    pub(crate) fn new(
        sources: &Arc<Sources>,
        library: Option<&Arc<Library>>,
        settings: Option<PathBuf>,
        quit: Option<Sender<()>>,
        window: Option<Window>,
        notify: &Arc<AtomicBool>,
    ) -> Self {
        #[cfg(feature = "ui")]
        let followed = window.as_ref().map(|window| window.followed.clone());
        let (attention, raise) = match window {
            Some(window) => (Some(window.attention), Some(window.raise)),
            None => (None, None),
        };

        Self {
            sources: Arc::clone(sources),
            library: library.map(Arc::clone),
            settings,
            quit,
            attention: attention.map(|changes| {
                Arc::new(Attention {
                    changes,
                    held: AtomicBool::new(OPENS_IN_FRONT),
                })
            }),
            raise,
            #[cfg(feature = "ui")]
            followed,
            notify: Arc::clone(notify),
            heard_on_the_main_loop: false,
        }
    }

    pub(crate) fn heard_on_the_main_loop(self) -> Self {
        Self {
            heard_on_the_main_loop: true,
            ..self
        }
    }
}

struct Zoned {
    zones: Weak<Zones>,
    zone: ZoneId,
}

struct Desktop {
    serving: Serving,
    player: Arc<Player>,
    zoned: Option<Zoned>,
}

pub(crate) struct Window {
    pub(crate) attention: Receiver<bool>,
    pub(crate) raise: Sender<()>,
    #[cfg(feature = "ui")]
    pub(crate) followed: Sender<resonate_ui::Followed>,
}

impl Host for Desktop {
    fn identity(&self) -> String {
        let Some((zones, zone)) = self.zones() else {
            return IDENTITY.to_owned();
        };
        identity_of(
            zones.count(),
            zones.zone(zone).map(|zone| zone.name).as_ref(),
        )
    }

    fn zone(&self) -> ZoneName {
        self.zones()
            .and_then(|(zones, zone)| zones.zone(zone))
            .map_or_else(|| ZoneName::first_given_to(ZoneId::FIRST), |zone| zone.name)
    }

    fn device(&self) -> Option<String> {
        let sinks = self.player.sinks();
        let chosen = self.player.output_settings().sink.clone();
        let sounding = self.player.state().output.map(|output| output.sink);

        let found = match (sounding, &chosen) {
            (Some(id), _) => sinks.iter().find(|sink| sink.id == id),
            (None, Some(name)) => sinks.iter().find(|sink| sink.is_named(name)),
            (None, None) => sinks.iter().find(|sink| sink.is_default),
        };

        match found {
            Some(sink) if !sink.description.is_empty() => Some(sink.description.clone()),
            Some(sink) => Some(sink.name.as_str().to_owned()),
            None => chosen.map(|name| name.as_str().to_owned()),
        }
    }

    fn desktop_entry(&self) -> Option<String> {
        Some(entry_named(env::var(SANDBOXED_AS).ok().as_deref()))
    }

    fn can_quit(&self) -> bool {
        self.serving.quit.is_some()
    }

    fn can_raise(&self) -> bool {
        self.serving.raise.is_some()
    }

    fn raise(&self) {
        let Some(raise) = self.serving.raise.as_ref() else {
            return;
        };

        if raise.try_send(()).is_err() {
            tracing::debug!("a raise from the session bus arrived while one was already pending");
        }
    }

    fn attended(&self) -> bool {
        self.serving
            .attention
            .as_ref()
            .is_some_and(|attention| attention.held())
    }

    fn notifies(&self) -> bool {
        self.serving.notify.load(Ordering::Acquire)
    }

    fn answers_headsets(&self) -> bool {
        self.is_the_first_zone()
    }

    fn answers_media_keys(&self) -> bool {
        self.is_the_first_zone()
            && (!NOW_PLAYING_NEEDS_A_MAIN_LOOP
                || self.serving.raise.is_some()
                || self.serving.heard_on_the_main_loop)
    }

    fn quit(&self) {
        let Some(quit) = self.serving.quit.as_ref() else {
            return;
        };

        if quit.try_send(()).is_err() {
            tracing::debug!("a quit from the session bus arrived while one was already pending");
        }
    }

    fn sources(&self) -> Vec<SourceId> {
        offered_on_the_bus(self.serving.sources.names())
    }

    fn mime_types(&self) -> Vec<String> {
        MIME_TYPES.iter().map(|kind| (*kind).to_owned()).collect()
    }

    #[cfg(feature = "sync")]
    fn invited(&self, uri: &str) -> bool {
        crate::together::accepted(uri, crate::together::Arrival::FromTheBus)
    }

    fn open(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Opened {
        let queue = self.player.queue();
        let mut minting = Unclaimed::beside(queue.iter().map(Arc::as_ref));

        let items = match location.as_path().filter(|_| names_a_sheet(location)) {
            Some(sheet) => sheet_items(&self.serving.sources, sheet, &mut minting),
            None => vec![QueueItem {
                id: self
                    .held_as(location, span)
                    .unwrap_or_else(|| minting.mint()),
                location: location.clone(),
                span,
            }],
        };

        if items.is_empty() {
            return Opened::Refused;
        }

        let insert = Command::Insert {
            items,
            at: Placement::Next,
            play: true,
        };

        match self.player.send(insert) {
            Ok(()) => Opened::Accepted,

            Err(error) => {
                tracing::warn!(%error, "a file opened from the session bus did not reach the engine");
                Opened::Refused
            }
        }
    }

    fn heard(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<Heard> {
        let catalog = self.serving.library.as_ref()?;
        let path = location.as_path()?;

        match catalog.track_at(path, span) {
            Ok(track) => track.map(|track| Heard {
                plays: track.plays,
                played: track.played,
                favourite: track.favourite.is_some(),
            }),

            Err(error) => {
                tracing::debug!(%error, "a play count asked for on the session bus could not be read");
                None
            }
        }
    }

    fn held_as(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<TrackId> {
        held_as(self.serving.library.as_deref()?, location, span)
    }

    fn tune(&self, setting: Tunable, value: &str) -> Tuned {
        let Some(command) = tuning_command(setting, value) else {
            return Tuned::Refused;
        };

        match self.send(command) {
            Ok(()) => Tuned::Applied,

            Err(error) => {
                tracing::warn!(%error, "a setting handed over the session bus did not reach the engine");
                Tuned::Refused
            }
        }
    }

    fn reload(&self, group: Reloadable, settings: &str) -> Reloaded {
        if !self.reads(settings) {
            return Reloaded::Refused;
        }

        match group {
            Reloadable::Equaliser => self.equalised_again(Path::new(settings)),

            Reloadable::Submission | Reloadable::Sync if self.serving.library.is_some() => {
                Reloaded::Applied
            }

            Reloadable::Submission | Reloadable::Sync => Reloaded::Refused,
            Reloadable::Tidal => self.tidal_signed_in_again(Path::new(settings)),
            Reloadable::Spotify => self.spotify_signed_in_again(Path::new(settings)),
            Reloadable::Renderers => self.renderers_learnt_again(Path::new(settings)),
        }
    }

    fn hand_over(&self, to: ZoneId) -> HandedOver {
        let Some((zones, from)) = self.zones() else {
            return HandedOver::Refused;
        };
        match zones.hand_over(from, to) {
            Ok(_) => HandedOver::Moving,

            Err(error) => {
                tracing::warn!(%error, %from, %to, "playback asked over the session bus to move was not");
                HandedOver::Refused
            }
        }
    }
}

impl Desktop {
    fn is_the_first_zone(&self) -> bool {
        self.zoned
            .as_ref()
            .is_none_or(|zoned| zoned.zone.is_first())
    }

    fn zones(&self) -> Option<(Arc<Zones>, ZoneId)> {
        let zoned = self.zoned.as_ref()?;
        Some((zoned.zones.upgrade()?, zoned.zone))
    }

    fn send(&self, command: Command) -> resonate_engine::Result<()> {
        match self.zones() {
            Some((zones, zone)) => zones.send(zone, command),
            None => self.player.send(command),
        }
    }

    fn reads(&self, settings: &str) -> bool {
        self.serving
            .settings
            .as_deref()
            .is_some_and(|own| same_file(own, Path::new(settings)))
    }

    fn equalised_again(&self, settings: &Path) -> Reloaded {
        let config = match config::load(Some(settings)) {
            Ok(config) => config,

            Err(error) => {
                tracing::warn!(%error, "the equaliser could not be read again from the settings");
                return Reloaded::Refused;
            }
        };
        let equalisation = Arc::new(equaliser::resolved(&config));

        match self.send(Command::SetEqualisation(equalisation)) {
            Ok(()) => {
                self.tell_the_window_of_the_bindings(&config);
                Reloaded::Applied
            }

            Err(error) => {
                tracing::warn!(%error, "the equaliser read again did not reach the engine");
                Reloaded::Refused
            }
        }
    }
}

#[cfg(feature = "ui")]
impl Desktop {
    fn tell_the_window(&self, followed: resonate_ui::Followed) -> Reloaded {
        let Some(window) = self.serving.followed.as_ref() else {
            return Reloaded::Refused;
        };

        match window.send(followed) {
            Ok(()) => Reloaded::Applied,

            Err(error) => {
                tracing::debug!(%error, "the window was not told of a change to the settings");
                Reloaded::Refused
            }
        }
    }

    fn tell_the_window_of_the_bindings(&self, config: &config::Config) {
        self.tell_the_window(resonate_ui::Followed::Bindings(equaliser::bound(config)));
    }

    fn spotify_signed_in_again(&self, settings: &Path) -> Reloaded {
        match config::load(Some(settings)) {
            Ok(config) => {
                self.tell_the_window(resonate_ui::Followed::Spotify(resonate_ui::SpotifySignIn {
                    client_id: config.spotify_client_id.clone().unwrap_or_default(),
                    refresh_token: config.spotify_refresh_token.clone().unwrap_or_default(),
                }))
            }

            Err(error) => {
                tracing::warn!(%error, "the Spotify account could not be read again from the settings");
                Reloaded::Refused
            }
        }
    }

    fn tidal_signed_in_again(&self, settings: &Path) -> Reloaded {
        match config::load(Some(settings)) {
            Ok(config) => {
                self.tell_the_window(resonate_ui::Followed::Tidal(tidal_sign_in(&config)))
            }

            Err(error) => {
                tracing::warn!(%error, "the TIDAL account could not be read again from the settings");
                Reloaded::Refused
            }
        }
    }

    fn renderers_learnt_again(&self, settings: &Path) -> Reloaded {
        match config::load(Some(settings)) {
            Ok(config) => self.tell_the_window(resonate_ui::Followed::Learnt(
                config.formats_learnt_for().clone(),
            )),

            Err(error) => {
                tracing::warn!(%error, "what renderers play could not be read again from the settings");
                Reloaded::Refused
            }
        }
    }
}

#[cfg(not(feature = "ui"))]
impl Desktop {
    fn tell_the_window_of_the_bindings(&self, _config: &config::Config) {}

    fn tidal_signed_in_again(&self, _settings: &Path) -> Reloaded {
        Reloaded::Refused
    }

    fn spotify_signed_in_again(&self, _settings: &Path) -> Reloaded {
        Reloaded::Refused
    }

    fn renderers_learnt_again(&self, _settings: &Path) -> Reloaded {
        Reloaded::Refused
    }
}

#[cfg(feature = "ui")]
fn tidal_sign_in(config: &config::Config) -> resonate_ui::TidalSignIn {
    resonate_ui::TidalSignIn {
        client_id: config.tidal_client_id.clone().unwrap_or_default(),
        client_secret: config.tidal_client_secret.clone().unwrap_or_default(),
        refresh_token: config.tidal_refresh_token.clone().unwrap_or_default(),
    }
}

fn same_file(first: &Path, second: &Path) -> bool {
    match (fs::canonicalize(first), fs::canonicalize(second)) {
        (Ok(first), Ok(second)) => first == second,
        _ => first == second,
    }
}

fn tuning_command(setting: Tunable, value: &str) -> Option<Command> {
    Some(match setting {
        Tunable::Sink => Command::SetSink(Some(NodeName::new(value))),
        Tunable::Quality => Command::SetQuality(spelled::<QualityArg>(value)?.meaning()),

        Tunable::FilterPhase => {
            Command::SetFilterPhase(spelled::<FilterPhaseArg>(value)?.meaning())
        }

        Tunable::Dither => Command::SetDither(spelled::<DitherArg>(value)?.meaning()),

        Tunable::NoiseShaping => {
            Command::SetNoiseShaping(spelled::<NoiseShapingArg>(value)?.meaning())
        }

        Tunable::BitPerfect => Command::SetBitPerfect(value.parse().ok()?),
    })
}

fn spelled<Choice: ValueEnum>(value: &str) -> Option<Choice> {
    Choice::from_str(value, false).ok()
}

#[cfg(feature = "ui")]
pub(crate) fn tuning_of(cli: &crate::cli::Cli) -> Vec<(Tunable, String)> {
    let mut tuning = Vec::new();

    if let Some(sink) = &cli.sink {
        tuning.push((Tunable::Sink, sink.clone()));
    }

    if let Some(quality) = cli.quality {
        tuning.push((Tunable::Quality, name_of(quality)));
    }

    if let Some(phase) = cli.filter_phase {
        tuning.push((Tunable::FilterPhase, name_of(phase)));
    }

    if let Some(dither) = cli.dither {
        tuning.push((Tunable::Dither, name_of(dither)));
    }

    if let Some(shaping) = cli.noise_shaping {
        tuning.push((Tunable::NoiseShaping, name_of(shaping)));
    }

    if cli.bit_perfect || cli.no_bit_perfect {
        tuning.push((Tunable::BitPerfect, cli.bit_perfect.to_string()));
    }
    tuning
}

#[cfg(feature = "ui")]
fn name_of<Choice: ValueEnum>(choice: Choice) -> String {
    choice
        .to_possible_value()
        .map(|spelling| spelling.get_name().to_owned())
        .unwrap_or_default()
}

pub(crate) fn held_as(
    library: &Library,
    location: &MediaLocation,
    span: Option<FrameSpan>,
) -> Option<TrackId> {
    match library.track_at(location.as_path()?, span) {
        Ok(track) => track.map(|track| track.id),

        Err(error) => {
            tracing::debug!(%error, "whether the catalog holds a queued file could not be read");
            None
        }
    }
}

pub(crate) fn claimed_by(library: Option<&Library>, items: Vec<QueueItem>) -> Vec<QueueItem> {
    let Some(library) = library else {
        return items;
    };
    items
        .into_iter()
        .map(|item| match held_as(library, &item.location, item.span) {
            Some(id) => QueueItem { id, ..item },
            None => item,
        })
        .collect()
}

pub(crate) fn start(serving: &Serving, player: &Arc<Player>) -> Option<Mpris> {
    serve(serving, ZoneId::FIRST, player, None)
}

#[cfg(feature = "ui")]
pub(crate) fn start_zone(
    serving: &Serving,
    zones: &Arc<Zones>,
    zone: &resonate_engine::Zone,
) -> Option<Mpris> {
    serve(
        serving,
        zone.id,
        &zone.player,
        Some(Zoned {
            zones: Arc::downgrade(zones),
            zone: zone.id,
        }),
    )
}

fn serve(
    serving: &Serving,
    zone: ZoneId,
    player: &Arc<Player>,
    zoned: Option<Zoned>,
) -> Option<Mpris> {
    let host = Desktop {
        serving: serving.clone(),
        player: Arc::clone(player),
        zoned,
    };
    let playlists = serving.library.as_ref().map(|library| {
        Arc::new(Collection::new(library, player)) as Arc<dyn resonate_mpris::Playlists>
    });

    match Mpris::start(zone, Arc::clone(player), Arc::new(host), playlists) {
        Ok(mpris) => Some(mpris),

        Err(error) => {
            tracing::warn!(%error, %zone, "media keys and desktop controls are unavailable");
            None
        }
    }
}

fn identity_of(zones: usize, named: Option<&ZoneName>) -> String {
    match named {
        Some(name) if zones > 1 => format!("{IDENTITY} ({name})"),
        _ => IDENTITY.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "online")]
    #[test]
    fn the_bus_is_offered_every_scheme_played_in_place_and_none_besides() {
        let scheme = |name: &str| SourceId::new(name).expect("a scheme");

        let offered = offered_on_the_bus(vec![
            SourceId::local(),
            scheme("tidal"),
            scheme("ytmusic"),
            scheme("elsewhere"),
        ]);

        assert_eq!(
            offered,
            [SourceId::local(), scheme("tidal"), scheme("ytmusic")]
        );
    }

    fn entry_mime_types() -> Vec<&'static str> {
        let entry = include_str!("../../../packaging/resonate.desktop");
        entry
            .lines()
            .find_map(|line| line.strip_prefix("MimeType="))
            .expect("the desktop entry declares its mime types")
            .split(';')
            .filter(|kind| !kind.is_empty())
            .collect()
    }

    fn metainfo_media_types() -> Vec<&'static str> {
        let metainfo = include_str!("../../../packaging/org.resonate.Resonate.metainfo.xml");
        metainfo
            .lines()
            .filter_map(|line| {
                line.trim()
                    .strip_prefix("<mediatype>")?
                    .strip_suffix("</mediatype>")
            })
            .collect()
    }

    #[test]
    fn a_zone_names_itself_to_the_desktop_only_once_there_is_more_than_one() {
        let study = ZoneName::given("Study").expect("a name");

        assert_eq!(identity_of(1, Some(&study)), "Resonate");
        assert_eq!(identity_of(2, Some(&study)), "Resonate (Study)");
        assert_eq!(identity_of(2, None), "Resonate");
    }

    #[test]
    fn a_setting_handed_over_the_bus_becomes_the_command_that_sets_it_or_is_refused() {
        assert!(matches!(
            tuning_command(Tunable::Quality, "very-high"),
            Some(Command::SetQuality(resonate_engine::Quality::VeryHigh))
        ));
        assert!(matches!(
            tuning_command(Tunable::FilterPhase, "minimum"),
            Some(Command::SetFilterPhase(
                resonate_engine::FilterPhase::Minimum
            ))
        ));
        assert!(matches!(
            tuning_command(Tunable::Dither, "none"),
            Some(Command::SetDither(resonate_engine::DitherKind::None))
        ));
        assert!(matches!(
            tuning_command(Tunable::NoiseShaping, "lipshitz"),
            Some(Command::SetNoiseShaping(
                resonate_engine::NoiseShaping::Lipshitz
            ))
        ));
        assert!(matches!(
            tuning_command(Tunable::BitPerfect, "true"),
            Some(Command::SetBitPerfect(true))
        ));
        assert!(matches!(
            tuning_command(Tunable::Sink, "alsa_output.usb"),
            Some(Command::SetSink(Some(_)))
        ));

        assert!(tuning_command(Tunable::Quality, "ultra").is_none());
        assert!(tuning_command(Tunable::BitPerfect, "maybe").is_none());
    }

    #[test]
    fn every_setting_the_bus_takes_is_spelled_as_its_flag_spells_it() {
        for setting in Tunable::ALL {
            assert_eq!(Tunable::named(setting.name()), Some(setting));
        }

        assert_eq!(
            spelled::<QualityArg>("very-high"),
            Some(QualityArg::VeryHigh)
        );
        assert_eq!(spelled::<QualityArg>("VeryHigh"), None);
    }

    #[test]
    fn the_metainfo_provides_the_media_types_the_bus_offers_and_no_others() {
        let provided = metainfo_media_types();

        for kind in MIME_TYPES {
            assert!(
                provided.contains(&kind),
                "{kind} is missing from the metainfo"
            );
        }

        for kind in provided {
            assert!(
                MIME_TYPES.contains(&kind),
                "{kind} is provided by the metainfo and not offered on the bus"
            );
        }
    }

    #[test]
    fn under_flatpak_the_bus_names_the_entry_the_sandbox_exports() {
        assert_eq!(entry_named(None), DESKTOP_ENTRY);
        assert_eq!(entry_named(Some("")), DESKTOP_ENTRY);
        assert_eq!(
            entry_named(Some("org.resonate.Resonate")),
            "org.resonate.Resonate"
        );
    }

    #[test]
    fn the_desktop_entry_and_the_bus_advertise_the_same_media_types() {
        let declared: Vec<_> = entry_mime_types()
            .into_iter()
            .filter(|kind| !kind.starts_with("x-scheme-handler/"))
            .collect();

        for kind in MIME_TYPES {
            assert!(declared.contains(&kind), "{kind} is missing from the entry");
        }

        for kind in declared {
            assert!(
                MIME_TYPES.contains(&kind),
                "{kind} is claimed by the entry and not offered on the bus"
            );
        }
    }

    fn extensions_of(kind: &str) -> &'static [&'static str] {
        match kind {
            "audio/flac" | "audio/x-flac" => &["flac"],
            "audio/mpeg" => &["mp3"],
            "audio/mp4" => &["m4a", "mp4"],
            "audio/x-m4b" => &["m4b"],
            "audio/aac" => &["aac"],
            "audio/ogg" | "audio/x-vorbis+ogg" => &["ogg", "oga"],
            "audio/opus" | "audio/x-opus+ogg" => &["opus"],
            "audio/x-wav" | "audio/wav" => &["wav", "wave"],
            "audio/x-matroska" => &["mka"],
            "audio/x-aiff" | "audio/aiff" => &["aif", "aiff"],
            "audio/x-caf" => &["caf"],
            "audio/x-dsf" => &["dsf"],
            "audio/x-dff" => &["dff"],
            "audio/x-wavpack" => &["wv"],
            "audio/x-ape" => &["ape"],
            other => panic!("{other} has no extension the Windows installer could register"),
        }
    }

    #[test]
    fn the_windows_installer_registers_an_extension_for_every_media_type_the_bus_offers() {
        let installer = include_str!("../../../packaging/windows/resonate.iss");

        for kind in MIME_TYPES {
            for extension in extensions_of(kind) {
                assert!(
                    installer.contains(&format!("ValueName: \".{extension}\"")),
                    "{kind} is offered on the bus and .{extension} is not registered by the installer"
                );
            }
        }
    }

    #[test]
    fn a_settings_file_is_the_same_one_however_it_is_spelled_and_another_is_not() {
        let folder = crate::fixtures::scratch("mpris-settings");
        let settings = folder.join("config.toml");
        let other = folder.join("other.toml");

        fs::write(&settings, "").expect("a settings file");
        fs::write(&other, "").expect("another settings file");

        let roundabout = folder.join(".").join("config.toml");

        assert!(same_file(&settings, &roundabout));
        assert!(!same_file(&settings, &other));
        assert!(same_file(
            &folder.join("missing.toml"),
            &folder.join("missing.toml")
        ));

        let _ = fs::remove_dir_all(&folder);
    }
}
