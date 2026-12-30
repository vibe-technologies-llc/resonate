use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use parking_lot::Mutex;
use resonate_audio::{
    AudioSource, Downstream, Error as SinkError, Operation, SinkResult, SinkStream, StreamClock,
    StreamCommand, StreamEvent, StreamRequest, StreamState, Words,
};
use resonate_core::{Frames, SampleFormat};

use crate::{
    Action, Asked, COVER_WAITED_FOR, Carriage, Error, OfferedCover, Renderer, Result, Udn,
    feed::Feed,
    renderer::Metadata,
    serve::{Server, Token},
};

const POSITION_ASKED_EVERY: Duration = Duration::from_secs(2);

const POSITION_FAILURES_AT_MOST: u32 = 6;

const HEARD_TO_THE_SECOND: Duration = Duration::from_secs(1);

const NO_FAULT_CODE: i32 = -1;

enum Steer {
    Active(bool),
    Drain,
    Close,
}

struct Steering(Sender<Steer>);

type Lane = Arc<Mutex<Option<u64>>>;

#[derive(Default)]
pub(crate) struct Holders {
    lanes: Mutex<BTreeMap<Udn, Lane>>,
    minted: AtomicU64,
}

impl Holders {
    fn lane(&self, udn: &Udn) -> Lane {
        Arc::clone(self.lanes.lock().entry(udn.clone()).or_default())
    }

    fn mint(&self) -> u64 {
        self.minted.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn idle(&self, udn: &Udn) -> Option<Hold> {
        let lane = self.lane(udn);
        let mine = self.mint();

        {
            let mut held = lane.lock();

            if held.is_some() {
                return None;
            }

            *held = Some(mine);
        }
        Some(Hold { lane, mine })
    }
}

pub(crate) struct Hold {
    lane: Lane,
    mine: u64,
}

impl Hold {
    pub(crate) fn steer<T>(&self, call: impl FnOnce() -> T) -> Option<T> {
        let held = self.lane.lock();
        (*held == Some(self.mine)).then(call)
    }

    pub(crate) fn let_go<T>(&self, call: impl FnOnce() -> T) -> Option<T> {
        let mut held = self.lane.lock();

        if *held != Some(self.mine) {
            return None;
        }

        *held = None;
        Some(call())
    }
}

struct Offer {
    server: Arc<Server>,
    token: Token,
    feed: Arc<Feed>,
    cover: Option<OfferedCover>,
    hold: Hold,
}

impl Offer {
    fn withdrawn<T>(&self, stopping: impl FnOnce() -> T) -> Option<T> {
        self.feed.close();
        self.server.withdraw(self.token);

        if let Some(cover) = &self.cover {
            self.server.withdraw(cover.token());
        }

        self.hold.let_go(stopping)
    }
}

impl Drop for Offer {
    fn drop(&mut self) {
        self.withdrawn(|| ());
    }
}

type Spawn = fn(thread::Builder, Box<dyn FnOnce() + Send>) -> io::Result<thread::JoinHandle<()>>;

fn a_thread(
    builder: thread::Builder,
    work: Box<dyn FnOnce() + Send>,
) -> io::Result<thread::JoinHandle<()>> {
    builder.spawn(work)
}

fn apart(work: impl FnOnce() + Send + 'static, spawn: Spawn) -> SinkResult<()> {
    let builder = thread::Builder::new().name("resonate-upnp-stream".to_owned());
    spawn(builder, Box::new(work))
        .map(drop)
        .map_err(|source| SinkError::Backend {
            op: Operation::Open,
            source,
        })
}

impl Drop for Steering {
    fn drop(&mut self) {
        let _ = self.0.send(Steer::Close);
    }
}

pub(crate) fn open(
    renderer: Arc<Renderer>,
    server: &Arc<Server>,
    holders: &Holders,
    request: &StreamRequest,
    source: Box<dyn AudioSource>,
) -> SinkResult<SinkStream> {
    let spec = request.spec;
    let carriage = renderer
        .carriage_for(spec)
        .ok_or(Error::FormatRefused(spec))?
        .clone();

    let hold = Hold {
        lane: holders.lane(renderer.udn()),
        mine: holders.mint(),
    };
    let clock = Arc::new(StreamClock::behind_by(Frames::ZERO));
    let feed = Arc::new(Feed::new(
        spec,
        carriage.clone(),
        source,
        Arc::clone(&clock),
    ));
    let token = server.offer(Arc::clone(&feed));

    let cover = request
        .shown
        .cover
        .clone()
        .map(|cover| server.offer_cover(cover));

    let offer = Offer {
        server: Arc::clone(server),
        token,
        feed,
        cover,
        hold,
    };
    let pictured = offer.cover.as_ref().and_then(|cover| {
        let extension = cover.extension_within(COVER_WAITED_FOR)?;
        Some((cover.token(), extension))
    });

    {
        let mut held = offer.hold.lane.lock();

        if held.replace(offer.hold.mine).is_some()
            && let Err(error) = renderer.stop()
        {
            tracing::debug!(%error, renderer = %renderer.udn(), "a renderer did not stop what it held before a new stream");
        }
        offered(&renderer, &carriage, server, token, pictured, request)
    }?;

    let (announce, events) = unbounded();
    let (steer, steered) = unbounded();
    let words = match spec.format {
        SampleFormat::S24 => Words::Packed,
        SampleFormat::S16 | SampleFormat::S32 | SampleFormat::F32 => Words::Whole,
    };

    let _ = announce.send(StreamEvent::FormatChanged { spec, words });

    let watched = Watch {
        renderer,
        offer,
        announce,
    };

    apart(move || watched.run(&steered), a_thread)?;

    let steering = Steering(steer);
    Ok(SinkStream::new(
        events,
        clock,
        Box::new(move |command| {
            let steer = match command {
                StreamCommand::SetActive(active) => Steer::Active(active),
                StreamCommand::Drain => Steer::Drain,
                StreamCommand::Close => Steer::Close,
            };
            steering.0.send(steer).map_err(|_| SinkError::LoopStopped)
        }),
    )
    .holding(Downstream::Seconds))
}

fn offered(
    renderer: &Renderer,
    carriage: &Carriage,
    server: &Server,
    token: Token,
    pictured: Option<(Token, &str)>,
    request: &StreamRequest,
) -> Result<()> {
    let reached = renderer
        .transport_reached_at()
        .reached_at()
        .map_err(|source| Error::Network {
            asked: Asked::Action(Action::SetAvTransportUri),
            source,
        })?;
    let address = server.address_toward(reached, token, carriage.extension())?;
    let cover = pictured.and_then(|(cover, extension)| {
        server
            .address_toward(reached, cover, extension)
            .inspect_err(|error| {
                tracing::debug!(%error, renderer = %renderer.udn(), "a renderer is told of no cover");
            })
            .ok()
    });
    let metadata = Metadata {
        title: &request.media_name,
        artist: request.shown.artist.as_deref(),
        album: request.shown.album.as_deref(),
        cover: cover.as_deref(),
    };

    renderer.set_uri(carriage, &address, &metadata, request.spec)
}

struct Watch {
    renderer: Arc<Renderer>,
    offer: Offer,
    announce: Sender<StreamEvent>,
}

impl Watch {
    fn run(self, steered: &Receiver<Steer>) {
        let mut state = StreamState::Paused;
        let mut playing_asked = false;
        let mut drain_asked = false;
        let mut drained = false;
        let mut unanswered = 0;
        let mut asked_at = Instant::now();

        loop {
            let received = if state == StreamState::Streaming {
                steered.recv_timeout(POSITION_ASKED_EVERY.saturating_sub(asked_at.elapsed()))
            } else {
                steered.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };

            match received {
                Ok(Steer::Active(true)) => {
                    self.offer.feed.set_active(true);
                    match self.offer.hold.steer(|| self.renderer.play()) {
                        Some(Ok(())) => {
                            playing_asked = true;
                            state = self.moved(state, StreamState::Streaming);
                        }

                        Some(Err(error)) => state = self.failed(state, &error),
                        None => {}
                    }
                }

                Ok(Steer::Active(false)) => {
                    self.offer.feed.set_active(false);

                    if playing_asked
                        && let Some(Err(error)) = self.offer.hold.steer(|| self.renderer.pause())
                    {
                        tracing::debug!(%error, renderer = %self.renderer.udn(), "a renderer did not pause");
                    }

                    if state == StreamState::Streaming {
                        state = self.moved(state, StreamState::Paused);
                    }
                }

                Ok(Steer::Drain) => {
                    self.offer.feed.drain();
                    drain_asked = true;
                }

                Ok(Steer::Close) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }

            if state != StreamState::Streaming || asked_at.elapsed() < POSITION_ASKED_EVERY {
                continue;
            }

            asked_at = Instant::now();

            let Some(heard) = self.offer.hold.steer(|| self.renderer.heard()) else {
                continue;
            };
            match heard {
                Ok(Some(heard)) => {
                    unanswered = 0;
                    self.offer.feed.heard_through(heard);

                    if drain_asked
                        && !drained
                        && let Some(ended) = self.offer.feed.ended_at()
                        && self
                            .offer
                            .feed
                            .frames_of(heard.at().saturating_add(HEARD_TO_THE_SECOND))
                            >= ended
                    {
                        drained = true;

                        let _ = self.announce.send(StreamEvent::Drained);
                    }
                }

                Ok(None) => unanswered = 0,

                Err(error) => {
                    unanswered += 1;
                    tracing::debug!(%error, renderer = %self.renderer.udn(), "a renderer did not say where it is");

                    if unanswered >= POSITION_FAILURES_AT_MOST {
                        state = self.failed(state, &error);
                    }
                }
            }
        }

        let stopped = self.offer.withdrawn(|| {
            if playing_asked {
                self.renderer.stop()
            } else {
                Ok(())
            }
        });

        if let Some(Err(error)) = stopped {
            tracing::debug!(%error, renderer = %self.renderer.udn(), "a renderer did not stop");
        }
    }

    fn moved(&self, from: StreamState, to: StreamState) -> StreamState {
        if from != to {
            let _ = self.announce.send(StreamEvent::StateChanged { from, to });
        }
        to
    }

    fn failed(&self, from: StreamState, error: &Error) -> StreamState {
        tracing::warn!(%error, renderer = %self.renderer.udn(), "a renderer stopped taking the stream");

        let event = match error {
            Error::Fault { action, code } => StreamEvent::Refused {
                from,
                op: match action {
                    Action::Play => Operation::Start,
                    _ => Operation::Connect,
                },
                status: code
                    .and_then(|code| i32::try_from(code).ok())
                    .unwrap_or(NO_FAULT_CODE),
            },
            _ => StreamEvent::StateChanged {
                from,
                to: StreamState::Failed,
            },
        };
        let _ = self.announce.send(event);
        StreamState::Failed
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use crate::testing::silent_feed;

    fn refused(
        _: thread::Builder,
        _: Box<dyn FnOnce() + Send>,
    ) -> io::Result<thread::JoinHandle<()>> {
        Err(io::ErrorKind::WouldBlock.into())
    }

    #[test]
    fn a_stream_whose_thread_cannot_start_withdraws_its_offer_and_frees_its_renderer() {
        let server = Server::start(IpAddr::V4(Ipv4Addr::LOCALHOST)).expect("a stream server");
        let holders = Holders::default();
        let udn = Udn::new("uuid:4c1b3a27-0000-4000-8000-000000000001");
        let feed = silent_feed();

        let offer = Offer {
            server: Arc::clone(&server),
            token: server.offer(Arc::clone(&feed)),
            feed: Arc::clone(&feed),
            cover: None,
            hold: holders.idle(&udn).expect("an idle renderer"),
        };

        let started = apart(move || drop(offer), refused);

        assert!(started.is_err());
        assert_eq!(Arc::strong_count(&feed), 1, "the feed is still served");
        assert!(holders.idle(&udn).is_some(), "the renderer is still held");
    }
}
