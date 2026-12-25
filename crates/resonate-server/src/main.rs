use std::{
    env,
    io::{self, IsTerminal},
    net::SocketAddr,
    num::NonZeroU64,
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    time::Duration,
};

use clap::{CommandFactory, Parser, error::ErrorKind};
use resonate_server::{
    Allowance, Cache, Capacity, Credentials, Error, Gateway, Hifi, Keeping, Limits, Minted, Server,
    Store, Web, gateway_tls, listening, serving,
};
use resonate_sync::wire::LARGEST_RECORD;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const SECONDS_PER_MINUTE: u64 = 60;
const CLOSE_FLUSH_WITHIN: Duration = Duration::from_millis(50);

#[derive(Parser)]
#[command(
    name = "resonate-server",
    version,
    about = "Keep the sealed sync records of Resonate's devices and introduce them to each other"
)]
struct Args {
    #[arg(
        long,
        help = "Mint a hifi-api key: print the secret to hand out and the digest to list in the config, then exit"
    )]
    hifi_key: bool,

    #[arg(
        long,
        default_value = "[::]:443",
        help = "The UDP address QUIC listens on"
    )]
    listen: SocketAddr,

    #[arg(
        long,
        value_name = "PEM",
        required_unless_present = "hifi_key",
        help = "The certificate chain the server presents, read again with its key on SIGHUP"
    )]
    certificate: Option<PathBuf>,

    #[arg(
        long,
        value_name = "PEM",
        required_unless_present = "hifi_key",
        help = "The private key of that certificate"
    )]
    key: Option<PathBuf>,

    #[arg(
        long,
        value_name = "FILE",
        required_unless_present = "hifi_key",
        help = "The SQLite file the records are kept in"
    )]
    store: Option<PathBuf>,

    #[arg(long, default_value_t = LARGEST_RECORD, help = "The largest one record may be, in bytes")]
    record_bytes: usize,

    #[arg(long, default_value_t = 64 * 1024 * 1024, help = "The most one space may hold, in bytes")]
    space_bytes: u64,

    #[arg(
        long,
        default_value_t = 16,
        help = "The most devices of one space connected at once"
    )]
    devices: usize,

    #[arg(
        long,
        default_value_t = 240,
        help = "The most frames one connection may send a minute"
    )]
    frames_per_minute: u32,

    #[arg(
        long,
        default_value_t = 2 * 1024 * 1024,
        help = "The most bytes a second one device may have relayed to its others, for devices that cannot reach each other; 0 relays nothing"
    )]
    relay_bytes_per_second: u64,

    #[arg(
        long,
        default_value_t = 256 * 1024 * 1024,
        help = "The most bytes the frames being read may hold across every session at once; a frame past it is refused as busy"
    )]
    frame_bytes: usize,

    #[arg(
        long,
        default_value_t = Limits::default().idle_days,
        help = "Days a space may go untouched before it is swept, at least 1"
    )]
    idle_days: NonZeroU64,

    #[arg(
        long,
        default_value_t = 10_000,
        help = "The most spaces the server keeps"
    )]
    spaces: u64,

    #[arg(
        long,
        default_value_t = 16 * 1024 * 1024 * 1024,
        help = "The most bytes all spaces may hold together"
    )]
    total_bytes: u64,

    #[arg(
        long,
        default_value_t = 2048,
        help = "The most connections open at once, from everyone"
    )]
    connections: usize,

    #[arg(
        long,
        default_value_t = 64,
        help = "The most connections open at once from one address (an IPv6 /64 counts as one)"
    )]
    connections_per_address: usize,

    #[arg(
        long,
        default_value_t = 30,
        help = "The most connections one address may open a minute"
    )]
    attempts_per_minute: u32,

    #[arg(
        long,
        default_value_t = 5,
        help = "The most new spaces one address may make a day (an IPv6 /56 or IPv4 /24 four times as many, a /48 eight)"
    )]
    spaces_per_address_per_day: u32,

    #[arg(
        long,
        default_value_t = 50,
        help = "The most shared playlists one address may start a day (an IPv6 /56 or IPv4 /24 four times as many, a /48 eight)"
    )]
    shared_spaces_per_address_per_day: u32,

    #[arg(
        long,
        default_value_t = 50,
        help = "The most listening parties one address may start a day (an IPv6 /56 or IPv4 /24 four times as many, a /48 eight)"
    )]
    rooms_per_address_per_day: u32,

    #[arg(
        long,
        default_value_t = 1024,
        help = "The most listening parties held at once, from everyone"
    )]
    rooms: usize,

    #[arg(
        long,
        default_value_t = 32,
        help = "The most people in one listening party at once"
    )]
    room_members: usize,

    #[arg(
        long,
        value_name = "DIR",
        help = "Where the gateway keeps the tracks it has downloaded, so a track asked for again is not downloaded again"
    )]
    cache: Option<PathBuf>,

    #[arg(
        long,
        default_value_t = 2 * 1024 * 1024 * 1024,
        help = "The most bytes the track cache may hold; 0 keeps no tracks"
    )]
    cache_bytes: u64,

    #[arg(
        long,
        default_value_t = 10,
        help = "Minutes the gateway remembers an answer to a search; 0 remembers none"
    )]
    search_minutes: u64,

    #[arg(
        long,
        value_name = "TOML",
        help = "The config file; its [hifi] table opens the keyed hifi-api gateway and its [web] table the WebSocket listener"
    )]
    config: Option<PathBuf>,
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_ansi(logs_in_colour())
        .init();

    let args = Args::parse();
    let outcome = if args.hifi_key { mint() } else { run(args) };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            tracing::error!(%error, "the server stopped");
            ExitCode::FAILURE
        }
    }
}

fn logs_in_colour() -> bool {
    let colour_refused = env::var_os("NO_COLOR").is_some_and(|refused| !refused.is_empty());

    io::stdout().is_terminal() && !colour_refused
}

fn mint() -> Result<(), Error> {
    let minted = Minted::new()?;

    println!("secret: {}", minted.secret);
    println!("digest: {}", minted.digest.hex());
    Ok(())
}

fn required(value: Option<PathBuf>, flag: &str) -> PathBuf {
    value.unwrap_or_else(|| {
        Args::command()
            .error(
                ErrorKind::MissingRequiredArgument,
                format!("--{flag} is required"),
            )
            .exit()
    })
}

fn run(args: Args) -> Result<(), Error> {
    let credentials = Credentials::read(
        &required(args.certificate, "certificate"),
        &required(args.key, "key"),
    )?;
    let hifi = args
        .config
        .as_deref()
        .map(Hifi::read)
        .transpose()?
        .flatten();
    let web = args.config.as_deref().map(Web::read).transpose()?.flatten();
    let tracks = match (&hifi, &args.cache) {
        (Some(_), Some(directory)) if args.cache_bytes > 0 => {
            Some(Cache::open(directory, args.cache_bytes)?)
        }

        _ => None,
    };
    let keeping = Keeping {
        tracks,
        searches_for: Duration::from_secs(args.search_minutes.saturating_mul(SECONDS_PER_MINUTE)),
        ..Keeping::default()
    };

    let gateway_acceptor = hifi
        .as_ref()
        .map(|_| gateway_tls(credentials.presented()))
        .transpose()?;
    let config = serving(credentials.presented())?;
    let store = Store::open(&required(args.store, "store"))?.limited(Capacity {
        spaces: args.spaces,
        bytes: args.total_bytes,
    });
    let limits = Limits {
        record_bytes: args.record_bytes,
        space_bytes: args.space_bytes,
        devices: args.devices,
        frames_per_minute: args.frames_per_minute,
        relay_bytes_per_second: args.relay_bytes_per_second,
        frame_bytes: args.frame_bytes,
        idle_days: args.idle_days,
        allowance: Allowance {
            connections: args.connections,
            connections_per_address: args.connections_per_address,
            attempts_per_minute: args.attempts_per_minute,
            spaces_per_address_per_day: args.spaces_per_address_per_day,
            shared_spaces_per_address_per_day: args.shared_spaces_per_address_per_day,
            rooms_per_address_per_day: args.rooms_per_address_per_day,
        },
        rooms: args.rooms,
        room_members: args.room_members,
        ..Limits::default()
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(Error::Runtime)?;
    runtime.block_on(async {
        let endpoint = listening(config, args.listen)?;

        tracing::info!(listen = %args.listen, "serving sync");

        let server = Server::new(store, limits);
        let gateway = match (hifi, gateway_acceptor) {
            (Some(hifi), Some(acceptor)) => {
                let listener = TcpListener::bind(hifi.listen).await.map_err(Error::Listen)?;

                tracing::info!(listen = %hifi.listen, upstream = %hifi.upstream, keys = hifi.keys.len(), "serving hifi-api");
                Some(Gateway::keeping(hifi.keys, hifi.upstream, keeping).serve(listener, acceptor))
            }

            _ => None,
        };
        let web_server = Arc::clone(&server);
        let serving_web = async {
            match web {
                Some(web) => {
                    let listener = TcpListener::bind(web.listen).await.map_err(Error::Listen)?;

                    tracing::info!(listen = %web.listen, forwarded_by = ?web.forwarded_by, "serving sync over web sockets");

                    if web.forwarded_by.is_some() && !web.listen.ip().is_loopback() {
                        tracing::warn!(listen = %web.listen, "the proxy's header is trusted only from a peer on this machine; others are counted by their own address");
                    }

                    web_server
                        .serve_web_claiming(listener, web.forwarded_by, web.android_certificates)
                        .await;
                    Ok::<(), Error>(())
                }

                None => std::future::pending().await,
            }
        };
        let serving_hifi = async {
            match gateway {
                Some(serving) => serving.await,
                None => std::future::pending().await,
            }
        };
        let terminated = termination()?;

        tokio::spawn(renewals(credentials)?);

        tokio::select! {
            () = server.serve(endpoint.clone()) => {}
            () = serving_hifi => {}
            bound = serving_web => bound?,
            _ = tokio::signal::ctrl_c() => tracing::info!("asked to stop"),
            () = terminated => tracing::info!("asked to stop"),
        }
        endpoint.close(0_u32.into(), b"stopping");

        let _ = tokio::time::timeout(CLOSE_FLUSH_WITHIN, endpoint.wait_idle()).await;
        Ok(())
    })
}

#[cfg(unix)]
fn termination() -> Result<impl std::future::Future<Output = ()>, Error> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut terminated = signal(SignalKind::terminate()).map_err(Error::Signals)?;
    Ok(async move {
        terminated.recv().await;
    })
}

#[cfg(unix)]
fn renewals(credentials: Credentials) -> Result<impl Future<Output = ()>, Error> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut hangups = signal(SignalKind::hangup()).map_err(Error::Signals)?;
    Ok(async move {
        while hangups.recv().await.is_some() {
            match credentials.reload() {
                Ok(()) => tracing::info!("presenting the certificate read again"),

                Err(error) => {
                    tracing::error!(%error, "kept presenting the certificate in use");
                }
            }
        }
    })
}

#[cfg(windows)]
fn renewals(_: Credentials) -> Result<impl Future<Output = ()>, Error> {
    Ok(std::future::pending::<()>())
}

#[cfg(windows)]
fn termination() -> Result<impl std::future::Future<Output = ()>, Error> {
    Ok(std::future::pending::<()>())
}
