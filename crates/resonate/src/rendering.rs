use std::{sync::Arc, thread};

use resonate_cast::{CAST_NODES, Casting, Searching as CastSearching};
use resonate_codec::Sources;
use resonate_core::Switch;
use resonate_engine::{
    Backend, EngineConfig, Learning, NodeName, Player, SinkInfo, desktop_backend,
};
use resonate_upnp::{Beside, FirstSearch, Network, RENDERER_NODES, Searching};

use crate::{
    config::Config,
    error::{Error, Result},
};

pub(crate) struct Heard {
    pub sink: SinkInfo,
    pub learning: Learning,
}

#[derive(Clone, Default)]
pub(crate) struct Rendering(Option<Kinds>);

#[derive(Clone)]
struct Kinds {
    upnp: Option<Arc<Network>>,
    cast: Option<Arc<Casting>>,
}

impl Kinds {
    fn resting(config: &Config) -> Option<Self> {
        Self::started(
            config,
            Network::resting(Searching::on_the_network()),
            Casting::resting(CastSearching::on_the_network()),
        )
    }

    fn started(
        config: &Config,
        upnp: resonate_upnp::Result<Network>,
        cast: resonate_cast::Result<Casting>,
    ) -> Option<Self> {
        let upnp = upnp
            .inspect_err(|error| {
                tracing::warn!(%error, "UPnP renderers on the network cannot be played to");
            })
            .ok()
            .map(|upnp| {
                upnp.vouch(config.renderers_vouched_for());
                upnp.teach(config.formats_learnt_for().clone());

                for address in config.renderers_at() {
                    if let Err(error) = upnp.locate(address.clone()) {
                        tracing::warn!(%error, %address, "a renderer given by address could not be held");
                    }
                }
                Arc::new(upnp)
            });
        let cast = cast
            .inspect_err(|error| {
                tracing::warn!(%error, "Cast receivers on the network cannot be played to");
            })
            .ok()
            .map(|cast| {
                cast.teach(config.formats_learnt_for().clone());

                for address in config.cast_at() {
                    if let Err(error) = cast.locate(address.clone()) {
                        tracing::warn!(%error, %address, "a Cast receiver given by address could not be held");
                    }
                }
                Arc::new(cast)
            });

        (upnp.is_some() || cast.is_some()).then_some(Self { upnp, cast })
    }

    fn look(&self, first: FirstSearch) {
        let (upnp, cast) = thread::scope(|scope| {
            let cast = scope.spawn(|| self.cast.as_ref().map(|cast| cast.look(first)));
            (self.upnp.as_ref().map(|upnp| upnp.look(first)), cast.join())
        });

        if let Some(Err(error)) = upnp {
            tracing::warn!(%error, "the network could not be searched for UPnP renderers");
        }
        match cast {
            Ok(None | Some(Ok(()))) => {}

            Ok(Some(Err(error))) => {
                tracing::warn!(%error, "the network could not be browsed for Cast receivers");
            }

            Err(_) => tracing::warn!("browsing for Cast receivers panicked"),
        }
    }

    fn reach_addresses(&self, first: FirstSearch) {
        let (upnp, cast) = thread::scope(|scope| {
            let cast = scope.spawn(|| self.cast.as_ref().map(|cast| cast.look_at_addresses(first)));
            (
                self.upnp.as_ref().map(|upnp| upnp.look_at_addresses(first)),
                cast.join(),
            )
        });

        if let Some(Err(error)) = upnp {
            tracing::warn!(%error, "the renderers given by address could not be reached");
        }
        match cast {
            Ok(None | Some(Ok(()))) => {}

            Ok(Some(Err(error))) => {
                tracing::warn!(%error, "the Cast receivers given by address could not be reached");
            }

            Err(_) => tracing::warn!("reaching Cast receivers by address panicked"),
        }
    }

    fn sinks(&self) -> Vec<SinkInfo> {
        let mut sinks = self
            .upnp
            .as_ref()
            .map_or_else(Vec::new, |upnp| upnp.sinks());

        sinks.extend(self.cast.iter().flat_map(|cast| cast.sinks()));
        sinks
    }

    fn beside(&self, graph: Box<dyn Backend>) -> Box<dyn Backend> {
        match (&self.upnp, &self.cast) {
            (Some(upnp), Some(cast)) => {
                Box::new(Beside::over(graph, upnp.clone()).and(cast.clone()))
            }

            (Some(upnp), None) => Box::new(Beside::over(graph, upnp.clone())),
            (None, Some(cast)) => Box::new(Beside::over(graph, cast.clone())),
            (None, None) => graph,
        }
    }

    fn learn(&self, wanted: &NodeName) -> Result<Heard> {
        if let Some(upnp) = &self.upnp
            && let Some(sink) = upnp.sinks().into_iter().find(|sink| sink.is_named(wanted))
        {
            let learning = upnp
                .learn(sink.id)
                .map_err(|source| Error::RendererUnlearnt {
                    sink: sink.name.clone(),
                    source: Box::new(source),
                })?;

            return Ok(Heard { sink, learning });
        }

        if let Some(cast) = &self.cast
            && let Some(sink) = cast.sinks().into_iter().find(|sink| sink.is_named(wanted))
        {
            let learning = cast
                .learn(sink.id)
                .map_err(|source| Error::ReceiverUnlearnt {
                    sink: sink.name.clone(),
                    source: Box::new(source),
                })?;

            return Ok(Heard { sink, learning });
        }
        Err(Error::NotANetworkDevice(wanted.clone()))
    }

    #[cfg(feature = "ui")]
    fn rest(&self) {
        if let Some(upnp) = &self.upnp {
            upnp.stop_multicasting();
        }

        if let Some(cast) = &self.cast {
            cast.stop_browsing();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Nothing,
    Addresses,
    Network,
}

impl Rendering {
    pub(crate) fn of(config: &Config, wanted: Option<&NodeName>, asked: Asked) -> Self {
        let names_one = wanted.is_some_and(names_a_renderer);
        let searches = asked == Asked::Network || names_one || config.is_on(Switch::Renderers);
        let reaches = asked == Asked::Addresses || config.holds_receiver_addresses();

        if !(searches || reaches) {
            return Self(None);
        }

        let first = if asked != Asked::Nothing || names_one {
            FirstSearch::Awaited
        } else {
            FirstSearch::Behind
        };
        let kinds = Kinds::resting(config);

        if let Some(kinds) = &kinds {
            if searches {
                kinds.look(first);
            } else {
                kinds.reach_addresses(first);
            }
        }
        Self(kinds)
    }

    #[cfg(feature = "ui")]
    pub(crate) fn for_the_window(config: &Config, wanted: Option<&NodeName>) -> Self {
        let names_one = wanted.is_some_and(names_a_renderer);
        let kinds = Kinds::resting(config);

        if let Some(kinds) = &kinds {
            let first = if names_one {
                FirstSearch::Awaited
            } else {
                FirstSearch::Behind
            };
            if names_one || config.is_on(Switch::Renderers) {
                kinds.look(first);
            } else if config.holds_receiver_addresses() {
                kinds.reach_addresses(first);
            }
        }
        Self(kinds)
    }

    #[cfg(feature = "ui")]
    pub(crate) fn switch(&self) -> Option<Arc<dyn resonate_ui::Renderers>> {
        self.0
            .as_ref()
            .map(|kinds| Arc::new(Switched(kinds.clone())) as Arc<dyn resonate_ui::Renderers>)
    }

    pub(crate) fn learn(&self, wanted: &NodeName) -> Result<Heard> {
        self.0
            .as_ref()
            .ok_or_else(|| Error::NotANetworkDevice(wanted.clone()))?
            .learn(wanted)
    }

    pub(crate) fn sinks(&self) -> Vec<SinkInfo> {
        self.0.as_ref().map_or_else(Vec::new, Kinds::sinks)
    }

    pub(crate) fn player(
        &self,
        engine: EngineConfig,
        sources: Arc<Sources>,
    ) -> resonate_engine::Result<Player> {
        let Some(kinds) = self.0.clone() else {
            return Player::with_sources(engine, sources);
        };
        Player::with_sources_and_backend(engine, sources, move |config| {
            let graph = desktop_backend(&config.app_name)?;
            Ok(kinds.beside(graph))
        })
    }
}

pub(crate) fn names_a_renderer(sink: &NodeName) -> bool {
    let name = sink.as_str();
    name.starts_with(RENDERER_NODES) || name.starts_with(CAST_NODES)
}

#[cfg(feature = "ui")]
use std::collections::BTreeSet;

#[cfg(feature = "ui")]
use resonate_engine::{Learnt, Unlearnt};
#[cfg(feature = "ui")]
use resonate_upnp::{Udn, Vouched};

#[cfg(feature = "ui")]
struct Switched(Kinds);

#[cfg(feature = "ui")]
impl resonate_ui::Renderers for Switched {
    fn looking(&self) -> bool {
        self.0.upnp.as_ref().is_some_and(|upnp| upnp.is_looking())
            || self.0.cast.as_ref().is_some_and(|cast| cast.is_looking())
    }

    fn look(&self, on: bool) {
        if on {
            self.0.look(FirstSearch::Behind);
        } else {
            self.0.rest();
        }
    }

    fn vouch(&self, renderers: &BTreeSet<NodeName>) {
        let vouched = Vouched::flac_at_any_rate(renderers.iter().filter_map(Udn::from_node));
        let Some(upnp) = self.0.upnp.clone() else {
            return;
        };

        thread::spawn(move || upnp.vouch(vouched));
    }

    fn learn(&self, sink: &NodeName) -> std::result::Result<Learning, Unlearnt> {
        self.0
            .learn(sink)
            .map(|heard| heard.learning)
            .map_err(|error| {
                tracing::warn!(%error, %sink, "what a device plays was not learnt");
                unlearnt(&error)
            })
    }

    fn teach(&self, learnt: &Learnt) {
        let upnp = self.0.upnp.clone();
        let cast = self.0.cast.clone();
        let learnt = learnt.clone();

        thread::spawn(move || {
            if let Some(upnp) = upnp {
                upnp.teach(learnt.clone());
            }

            if let Some(cast) = cast {
                cast.teach(learnt);
            }
        });
    }
}

#[cfg(feature = "ui")]
fn unlearnt(error: &Error) -> Unlearnt {
    match error {
        Error::NotANetworkDevice(_) => Unlearnt::NotListed,

        Error::RendererUnlearnt { source, .. }
            if matches!(**source, resonate_upnp::Error::InUse(_)) =>
        {
            Unlearnt::InUse
        }

        Error::ReceiverUnlearnt { source, .. }
            if matches!(**source, resonate_cast::Error::InUse(_)) =>
        {
            Unlearnt::InUse
        }

        _ => Unlearnt::Unreached,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
        time::Duration,
    };

    use resonate_cast::{Error as CastError, LinkOp};
    use resonate_upnp::Located;

    use super::*;

    const DESCRIPTION: &str = r#"<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><friendlyName>Kitchen</friendlyName><UDN>uuid:kitchen</UDN><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/av</controlURL></service></serviceList></device></root>"#;

    fn a_renderer_describing_itself() -> Located {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let at = listener.local_addr().expect("its address");

        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut asked = [0; 1024];

                let _ = stream.read(&mut asked);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DESCRIPTION}",
                    DESCRIPTION.len()
                );
            }
        });
        Located::parse(&format!("http://{at}/description.xml")).expect("reads")
    }

    fn searching_nowhere() -> Searching {
        Searching {
            to: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9),
            within: Duration::from_millis(100),
            every: Duration::from_secs(3_600),
            serving_on: IpAddr::V4(Ipv4Addr::LOCALHOST),
        }
    }

    fn cast_refused() -> resonate_cast::Result<Casting> {
        Err(CastError::Link {
            at: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
            op: LinkOp::Spawn,
            source: std::io::ErrorKind::Other.into(),
        })
    }

    #[test]
    fn upnp_renderers_are_still_listed_when_cast_cannot_start() {
        let renderer = a_renderer_describing_itself();
        let upnp = Network::resting(searching_nowhere()).expect("rests");

        upnp.locate(renderer).expect("holds the address");

        let kinds = Kinds::started(&Config::default(), Ok(upnp), cast_refused())
            .expect("one kind started is enough");

        kinds.reach_addresses(FirstSearch::Awaited);

        let rendering = Rendering(Some(kinds));
        let sinks = rendering.sinks();

        assert_eq!(sinks.len(), 1);
        assert_eq!(sinks[0].description, "Kitchen");
    }

    #[test]
    fn cast_receivers_are_kept_when_upnp_cannot_start_and_nothing_started_is_no_rendering() {
        let upnp_refused = || {
            Err(resonate_upnp::Error::Serve {
                op: resonate_upnp::ServeOp::Listen,
                source: std::io::ErrorKind::Other.into(),
            })
        };

        let cast = Casting::resting(CastSearching::on_the_network()).expect("rests");
        let kept = Kinds::started(&Config::default(), upnp_refused(), Ok(cast))
            .expect("one kind started is enough");

        assert!(kept.upnp.is_none());
        assert!(kept.cast.is_some());
        assert!(Kinds::started(&Config::default(), upnp_refused(), cast_refused()).is_none());
    }

    struct LoopbackRenderer {
        location: Located,
        sets: Arc<parking_lot::Mutex<Vec<String>>>,
    }

    impl LoopbackRenderer {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
            let at = listener.local_addr().expect("its address");
            let sets = Arc::new(parking_lot::Mutex::new(Vec::new()));
            let recorded = Arc::clone(&sets);

            thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let request = read_http_request(&mut stream);
                    let response = if request.starts_with("GET /description.xml ") {
                        http_ok("text/xml", DESCRIPTION)
                    } else if request.contains("SetAVTransportURI") {
                        recorded.lock().push(request);
                        http_ok(
                            "text/xml",
                            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:SetAVTransportURIResponse xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"/></s:Body></s:Envelope>"#,
                        )
                    } else if request.contains("Play") {
                        http_ok(
                            "text/xml",
                            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:PlayResponse xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"/></s:Body></s:Envelope>"#,
                        )
                    } else if request.contains("GetPositionInfo") {
                        http_ok(
                            "text/xml",
                            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:GetPositionInfoResponse xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><RelTime>0:00:00</RelTime></u:GetPositionInfoResponse></s:Body></s:Envelope>"#,
                        )
                    } else if request.contains("GetTransportInfo") {
                        http_ok(
                            "text/xml",
                            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:GetTransportInfoResponse xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><CurrentTransportState>PLAYING</CurrentTransportState></u:GetTransportInfoResponse></s:Body></s:Envelope>"#,
                        )
                    } else {
                        http_ok(
                            "text/xml",
                            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:StopResponse xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"/></s:Body></s:Envelope>"#,
                        )
                    };

                    let _ = stream.write_all(response.as_bytes());
                }
            });

            Self {
                location: Located::parse(&format!("http://{at}/description.xml")).expect("reads"),
                sets,
            }
        }
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        let mut held = Vec::new();
        let mut chunk = [0_u8; 4_096];

        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));

        let mut head_ends = None;
        let mut length = 0;

        while let Ok(read) = stream.read(&mut chunk) {
            if read == 0 {
                break;
            }

            held.extend_from_slice(&chunk[..read]);

            if head_ends.is_none()
                && let Some(end) = held.windows(4).position(|window| window == b"\r\n\r\n")
            {
                let head = String::from_utf8_lossy(&held[..end]);

                length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                head_ends = Some(end + 4);
            }

            if let Some(start) = head_ends
                && held.len() >= start + length
            {
                break;
            }
        }

        String::from_utf8_lossy(&held).into_owned()
    }

    fn http_ok(kind: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn fetch_cover(address: &str) -> (String, Vec<u8>) {
        let without = address
            .strip_prefix("http://")
            .expect("an HTTP cover address");
        let (host, rest) = without.split_once('/').expect("a host and path");
        let mut stream = std::net::TcpStream::connect(host).expect("connects to cover server");

        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("sets timeout");
        write!(
            stream,
            "GET /{rest} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
        .expect("writes GET");

        let mut held = Vec::new();

        stream.read_to_end(&mut held).expect("reads response");

        let split = held
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("an HTTP header");

        (
            String::from_utf8_lossy(&held[..split]).into_owned(),
            held[split + 4..].to_vec(),
        )
    }

    fn wave_with_album(title: &str, album: &str) -> Vec<u8> {
        let mut info = Vec::new();

        for (tag, value) in [(b"INAM", title), (b"IPRD", album), (b"IART", "Wren")] {
            info.extend_from_slice(tag);

            let mut text = value.as_bytes().to_vec();

            text.push(0);
            info.extend_from_slice(&(text.len() as u32).to_le_bytes());
            info.extend_from_slice(&text);

            if text.len() % 2 == 1 {
                info.push(0);
            }
        }

        let mut list = b"INFO".to_vec();

        list.extend_from_slice(&info);

        let pcm = vec![0_u8; 44_100 * 4];
        let mut riff = Vec::new();

        riff.extend_from_slice(b"RIFF");
        riff.extend_from_slice(&0_u32.to_le_bytes());
        riff.extend_from_slice(b"WAVEfmt ");
        riff.extend_from_slice(&16_u32.to_le_bytes());
        riff.extend_from_slice(&1_u16.to_le_bytes());
        riff.extend_from_slice(&2_u16.to_le_bytes());
        riff.extend_from_slice(&44_100_u32.to_le_bytes());
        riff.extend_from_slice(&(44_100_u32 * 4).to_le_bytes());
        riff.extend_from_slice(&4_u16.to_le_bytes());
        riff.extend_from_slice(&16_u16.to_le_bytes());
        riff.extend_from_slice(b"LIST");
        riff.extend_from_slice(&(list.len() as u32).to_le_bytes());
        riff.extend_from_slice(&list);
        riff.extend_from_slice(b"data");
        riff.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        riff.extend_from_slice(&pcm);

        let size = (riff.len() - 8) as u32;

        riff[4..8].copy_from_slice(&size.to_le_bytes());
        riff
    }

    fn png_bytes(side: u32, shade: u8) -> Vec<u8> {
        let mut bytes = Vec::new();

        let mut encoder = png::Encoder::new(&mut bytes, side, side);

        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);

        let mut writer = encoder.write_header().expect("a PNG header");
        let mut pixels = vec![0_u8; (side * side * 4) as usize];

        for y in 0..side {
            for x in 0..side {
                let offset = ((y * side + x) * 4) as usize;

                pixels[offset] = shade.wrapping_add(((x * 7 + y * 13) % 251) as u8);
                pixels[offset + 1] = shade.wrapping_add(((x * 17 + y * 3) % 251) as u8);
                pixels[offset + 2] = shade.wrapping_add(((x * 5 + y * 23) % 251) as u8);
                pixels[offset + 3] = 255;
            }
        }

        writer.write_image_data(&pixels).expect("PNG pixels");
        drop(writer);
        bytes
    }

    struct QuietLocal;

    impl resonate_engine::Surveyor for QuietLocal {
        fn enumerate_sinks(&self, _: Duration) -> resonate_engine::SinkResult<Vec<SinkInfo>> {
            Ok(Vec::new())
        }
    }

    impl resonate_engine::Opener for QuietLocal {
        fn open(
            &self,
            _: &resonate_engine::StreamRequest,
            _: Box<dyn resonate_engine::AudioSource>,
        ) -> resonate_engine::SinkResult<resonate_engine::SinkStream> {
            Err(resonate_engine::SinkError::NoSink)
        }
    }

    impl resonate_engine::Backend for QuietLocal {
        fn surveyor(&self) -> Arc<dyn resonate_engine::Surveyor> {
            Arc::new(Self)
        }

        fn opener(&self) -> Arc<dyn resonate_engine::Opener> {
            Arc::new(Self)
        }

        fn subscribe_sinks(&self) -> crossbeam_channel::Receiver<resonate_engine::SinkChange> {
            crossbeam_channel::never()
        }

        fn set_device_volume(
            &self,
            _: resonate_engine::SinkId,
            _: resonate_core::Gain,
        ) -> resonate_engine::SinkResult<()> {
            Ok(())
        }

        fn set_device_mute(
            &self,
            _: resonate_engine::SinkId,
            _: bool,
        ) -> resonate_engine::SinkResult<()> {
            Ok(())
        }

        fn shutdown(self: Box<Self>) -> resonate_engine::SinkResult<()> {
            Ok(())
        }
    }

    #[test]
    fn fetched_folder_and_vault_covers_reach_a_upnp_renderer_from_the_desktop_wiring() {
        use std::{
            env, fs,
            num::NonZeroUsize,
            path::PathBuf,
            process,
            sync::atomic::{AtomicU64, Ordering},
            time::Instant,
        };

        use resonate_codec::{CoverArt, ImageFormat};
        use resonate_core::{MediaLocation, TrackId};
        use resonate_engine::{Command, QueueItem};
        use resonate_library::{AlbumQuery, Library, ScanOptions};
        use resonate_vault::Vault;

        static NEXT: AtomicU64 = AtomicU64::new(0);

        let root = env::temp_dir().join(format!(
            "resonate-rendering-covers-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a scratch folder");

        let root = root.canonicalize().expect("a canonical scratch folder");
        let music = root.join("music");
        let vault_root = root.join("vault");

        fs::create_dir_all(music.join("Fetched")).expect("fetched folder");
        fs::create_dir_all(music.join("FolderArt")).expect("folder art folder");
        fs::create_dir_all(music.join("Vaulted")).expect("vaulted folder");

        let fetched_track = music.join("Fetched/01.wav");
        let folder_track = music.join("FolderArt/01.wav");
        let vaulted_track = music.join("Vaulted/01.wav");

        fs::write(&fetched_track, wave_with_album("First", "Fetched Album")).expect("track");
        fs::write(&folder_track, wave_with_album("Second", "Folder Album")).expect("track");
        fs::write(&vaulted_track, wave_with_album("Third", "Vaulted Album")).expect("track");

        let folder_jpeg = b"\xff\xd8\xff\xe0folder-picture-bytes".to_vec();

        fs::write(music.join("FolderArt/cover.jpg"), &folder_jpeg).expect("folder cover");

        let db = root.join("library.sqlite");
        let fetched_png = png_bytes(32, 40);

        {
            let plain = Library::open(&db).expect("a plain library");

            plain
                .scan(ScanOptions {
                    roots: vec![music.clone()],
                    incremental: false,
                    follow_symlinks: false,
                    extract_cover_art: true,
                    workers: NonZeroUsize::MIN,
                })
                .expect("scan starts")
                .join()
                .expect("scan ends");

            let fetched_album = plain
                .albums(&AlbumQuery::default())
                .expect("albums")
                .into_iter()
                .find(|album| album.title == "Fetched Album")
                .expect("fetched album");

            assert!(
                plain
                    .land_archive_cover(
                        fetched_album.id,
                        &CoverArt {
                            format: ImageFormat::Png,
                            bytes: fetched_png.clone(),
                        },
                    )
                    .expect("fetched cover lands in album_covers")
            );
        }

        let vault = Arc::new(Vault::make(&vault_root).expect("a vault"));
        let library = Library::open_with_vault(&db, Arc::clone(&vault)).expect("a library");
        let vaulted_album = library
            .albums(&AlbumQuery::default())
            .expect("albums")
            .into_iter()
            .find(|album| album.title == "Vaulted Album")
            .expect("vaulted album");
        let vault_source = CoverArt {
            format: ImageFormat::Png,
            bytes: png_bytes(64, 110),
        };

        assert!(
            library
                .land_archive_cover(vaulted_album.id, &vault_source)
                .expect("vaulted album cover lands as JXL")
        );
        assert!(
            vault
                .covers()
                .expect("vault covers")
                .iter()
                .any(|cover| cover.path.extension().and_then(|ext| ext.to_str()) == Some("jxl")),
            "the vaulted cover was not stored as JXL"
        );

        let renderer = LoopbackRenderer::start();
        let upnp = Arc::new(Network::resting(searching_nowhere()).expect("rests"));

        upnp.locate(renderer.location.clone()).expect("located");
        upnp.look_at_addresses(FirstSearch::Awaited)
            .expect("reaches");

        let served = crate::served::Served::of(&Config::default(), None);
        let sources = crate::playing_from(Some(&library), &served);
        let network = Arc::clone(&upnp);

        let player = Player::with_sources_and_backend(
            EngineConfig {
                sink: Some(NodeName::new("upnp:uuid:kitchen")),
                buffer: Duration::from_millis(200),
                ..EngineConfig::default()
            },
            sources,
            move |_| {
                Ok(Box::new(resonate_upnp::Beside::over(
                    Box::new(QuietLocal),
                    network,
                )))
            },
        )
        .expect("a player");

        let cases: [(&str, PathBuf, &str, Option<&[u8]>); 3] = [
            ("fetched", fetched_track, "image/png", Some(&fetched_png)),
            ("folder", folder_track, "image/jpeg", Some(&folder_jpeg)),
            ("vault", vaulted_track, "image/png", None),
        ];

        for (index, (label, path, expected_mime, expected_bytes)) in cases.iter().enumerate() {
            let before = renderer.sets.lock().len();

            player
                .send(Command::Load {
                    items: vec![QueueItem {
                        id: TrackId::new(index as u64 + 1).expect("id"),
                        location: MediaLocation::local(path),
                        span: None,
                    }],
                    start_at: 0,
                    autoplay: true,
                })
                .expect("loads");

            let since = Instant::now();
            let set = loop {
                let sets = renderer.sets.lock();

                if sets.len() > before {
                    break sets[before].clone();
                }

                drop(sets);

                assert!(
                    since.elapsed() < Duration::from_secs(10),
                    "{label}: SetAVTransportURI never arrived"
                );

                thread::sleep(Duration::from_millis(10));
            };

            let address = set
                .split_once("albumArtURI&gt;")
                .and_then(|(_, after)| after.split_once("&lt;/upnp:albumArtURI"))
                .map(|(address, _)| address.to_owned())
                .unwrap_or_else(|| panic!("{label}: no albumArtURI in {set}"));

            assert!(
                !address.contains("cover.jpg")
                    && !address.contains(".jxl")
                    && !address.contains("Vaulted"),
                "{label}: a disk path reached {address}"
            );

            let (head, body) = fetch_cover(&address);

            assert!(head.starts_with("HTTP/1.1 200 OK"), "{label}: {head}");
            assert!(
                head.contains(&format!("Content-Type: {expected_mime}")),
                "{label}: {head}"
            );

            if let Some(expected_bytes) = expected_bytes {
                assert_eq!(body.as_slice(), *expected_bytes, "{label}");
            } else {
                assert_eq!(ImageFormat::sniff(&body), Some(ImageFormat::Png), "{label}");
            }
        }

        let _ = player.shutdown();
        let _ = fs::remove_dir_all(&root);
    }
}
