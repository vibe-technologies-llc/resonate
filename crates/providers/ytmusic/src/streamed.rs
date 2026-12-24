use std::{
    collections::BTreeMap,
    fmt,
    io::{self, ErrorKind, Read, Seek, SeekFrom},
    sync::Arc,
    time::{Duration, Instant},
};

use resonate_core::SourceId;
use resonate_fetch::{
    MediaHosts, Patience, Ranged, SKIPPED_RATHER_THAN_ASKED, Trusted, Unfetched, configured,
    downloading_agent,
};
use resonate_providers::{Error, ProviderOp, Result, Streamed, not_offered};
use serde::Deserialize;
use ureq::{
    Agent, Body, SendBody,
    http::{HeaderName, HeaderValue, Request, Response},
    middleware::MiddlewareNext,
};

use crate::{Tool, VideoId};

const THE_BEST_AUDIO: &str = "bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio";
const ASKED_AGAIN_WITHIN_AT_MOST: Duration = Duration::from_secs(60);
const LAPSED_WITH: [u16; 2] = [403, 410];
const MEDIA_SCHEME: &str = "https";
const MEDIA_DOMAIN: &str = "googlevideo.com";
const HEADERS_THE_READER_SETS: [&str; 5] = [
    "range",
    "accept-encoding",
    "authorization",
    "host",
    "content-length",
];
const PASSED_OVER_IN: usize = 8 * 1024;
const WITHHELD: &str = "<withheld>";
const THE_STREAM: ProviderOp = ProviderOp::Stream;

pub fn youtube_media() -> MediaHosts {
    MediaHosts::new(MEDIA_SCHEME, MEDIA_DOMAIN)
}

#[derive(Deserialize)]
struct Entry {
    url: Option<String>,
    ext: Option<String>,
    format_id: Option<String>,
    #[serde(default)]
    http_headers: BTreeMap<String, String>,
    filesize: Option<u64>,
    filesize_approx: Option<u64>,
}

#[derive(Deserialize)]
struct Listing {
    #[serde(default)]
    requested_downloads: Vec<Entry>,
    #[serde(default)]
    formats: Vec<Entry>,
    format_id: Option<String>,
}

impl Listing {
    fn chosen(self) -> Option<Entry> {
        let named = self.format_id;
        let mut requested = self.requested_downloads.into_iter();

        requested.next().or_else(|| {
            let mut formats = self.formats;

            let at = formats
                .iter()
                .rposition(|format| named.is_some() && format.format_id == named)
                .or_else(|| formats.len().checked_sub(1))?;
            Some(formats.swap_remove(at))
        })
    }
}

#[derive(Clone)]
pub(crate) struct Located {
    url: String,
    headers: Vec<(HeaderName, HeaderValue)>,
    length: Option<u64>,
    approximate_length: Option<u64>,
    media_type: &'static str,
}

impl fmt::Debug for Located {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Located")
            .field("url", &WITHHELD)
            .field(
                "headers",
                &format_args!("{WITHHELD} x{}", self.headers.len()),
            )
            .field("length", &self.length)
            .field("approximate_length", &self.approximate_length)
            .field("media_type", &self.media_type)
            .finish()
    }
}

fn media_type_of(ext: &str) -> Option<&'static str> {
    match ext {
        "m4a" => Some("audio/mp4"),
        "webm" => Some("audio/webm"),
        _ => None,
    }
}

fn headers_of(named: BTreeMap<String, String>) -> Vec<(HeaderName, HeaderValue)> {
    named
        .into_iter()
        .filter(|(name, _)| !HEADERS_THE_READER_SETS.contains(&name.to_ascii_lowercase().as_str()))
        .filter_map(|(name, value)| {
            Some((
                HeaderName::from_bytes(name.as_bytes()).ok()?,
                HeaderValue::from_str(&value).ok()?,
            ))
        })
        .collect()
}

impl Tool {
    pub(crate) fn located(&self, video: &VideoId) -> Result<Located> {
        self.refused_while_lapsed(THE_STREAM)?;

        let Some(listing) = self.video_listed_asking(
            THE_STREAM,
            &["-J", "--skip-download", "-f", THE_BEST_AUDIO],
            video,
        )?
        else {
            return Err(not_offered(self.provider(), THE_STREAM));
        };
        let chosen = serde_json::from_slice::<Listing>(&listing)
            .ok()
            .and_then(Listing::chosen)
            .ok_or_else(|| self.unreadable(THE_STREAM))?;
        let url = chosen.url.ok_or_else(|| self.unreadable(THE_STREAM))?;
        let media_type = chosen
            .ext
            .as_deref()
            .and_then(media_type_of)
            .ok_or_else(|| not_offered(self.provider(), THE_STREAM))?;

        Ok(Located {
            url,
            headers: headers_of(chosen.http_headers),
            length: chosen.filesize,
            approximate_length: chosen.filesize_approx,
            media_type,
        })
    }
}

fn media_agent(headers: Vec<(HeaderName, HeaderValue)>, trusted: Trusted) -> Agent {
    let patience = Patience::default();
    let named = move |mut request: Request<SendBody>,
                      next: MiddlewareNext|
          -> std::result::Result<Response<Body>, ureq::Error> {
        for (name, value) in &headers {
            request.headers_mut().insert(name.clone(), value.clone());
        }
        next.handle(request)
    };

    downloading_agent(
        configured(patience.answered_within, trusted).middleware(named),
        patience.broken_off_after,
    )
}

fn resumed_after() -> Duration {
    Patience::default().resumed_after
}

pub(crate) struct Lapsing {
    provider: SourceId,
    video: VideoId,
    tool: Arc<Tool>,
    hosts: MediaHosts,
    trusted: Trusted,
    agent: Agent,
    url: String,
    length: Option<u64>,
    exact_length: Option<u64>,
    media_type: &'static str,
    at: u64,
    reading: Option<Ranged>,
    asked_again: Option<Instant>,
}

pub(crate) fn opened(
    tool: Arc<Tool>,
    hosts: MediaHosts,
    trusted: Trusted,
    video: VideoId,
    located: Located,
) -> Result<Streamed> {
    let media_type = located.media_type;
    let provider = tool.provider().clone();

    if !hosts.holds(&located.url) {
        tracing::warn!("yt-dlp named a media url outside YouTube's media hosts");
        return Err(Error::OffItsHosts {
            provider,
            op: THE_STREAM,
        });
    }

    let fallback_length = located.length.or(located.approximate_length);
    let url = located.url;
    let agent = media_agent(located.headers, trusted);

    let first = Ranged::opened(agent.clone(), url.clone(), resumed_after())
        .map_err(|unfetched| unfetched_as(&provider, unfetched))?;
    let length = first.total().or(fallback_length);
    let exact_length = first.total().or(located.length);

    let lapsing = Lapsing {
        provider,
        video,
        tool,
        hosts,
        trusted,
        agent,
        url,
        length,
        exact_length,
        media_type,
        at: 0,
        reading: Some(first),
        asked_again: None,
    };

    Ok(Streamed::seeking(
        lapsing,
        length,
        Some(media_type.to_owned()),
    ))
}

fn unfetched_as(provider: &SourceId, unfetched: Unfetched) -> Error {
    match unfetched.status() {
        Some(status) => Error::Refused {
            provider: provider.clone(),
            op: THE_STREAM,
            status,
        },
        None => Error::Io {
            provider: provider.clone(),
            op: THE_STREAM,
            source: unfetched.into_io(),
        },
    }
}

fn is_a_lapse(error: &io::Error) -> bool {
    error.kind() == ErrorKind::PermissionDenied && error.get_ref().is_none()
}

impl Lapsing {
    fn refused(&self, status: u16) -> Error {
        Error::Refused {
            provider: self.provider.clone(),
            op: THE_STREAM,
            status,
        }
    }

    fn asked_for_again(&mut self, status: u16) -> Result<()> {
        if self
            .asked_again
            .is_some_and(|at| at.elapsed() < ASKED_AGAIN_WITHIN_AT_MOST)
        {
            return Err(self.refused(status));
        }

        let located = self.tool.located(&self.video)?;

        if !self.hosts.holds(&located.url) {
            return Err(Error::OffItsHosts {
                provider: self.provider.clone(),
                op: THE_STREAM,
            });
        }

        let another_file = located.media_type != self.media_type
            || located
                .length
                .zip(self.exact_length)
                .is_some_and(|(asked, held)| asked != held);

        if another_file {
            tracing::warn!("a url asked for again names another file than the one being read");
            return Err(self.refused(status));
        }

        self.agent = media_agent(located.headers, self.trusted);
        self.url = located.url;
        self.reading = None;
        self.asked_again = Some(Instant::now());
        Ok(())
    }

    fn opened_at_the_place(&self) -> std::result::Result<Ranged, Unfetched> {
        Ranged::opened_from(
            self.agent.clone(),
            self.url.clone(),
            self.at,
            resumed_after(),
        )
    }

    fn reading(&mut self) -> io::Result<&mut Ranged> {
        if self.reading.is_none() {
            let opened = match self.opened_at_the_place() {
                Err(Unfetched::Refused(status)) if LAPSED_WITH.contains(&status) => {
                    self.asked_for_again(status).map_err(io::Error::other)?;
                    self.opened_at_the_place()
                }

                other => other,
            }
            .map_err(|unfetched| io::Error::other(unfetched_as(&self.provider, unfetched)))?;

            self.reading = Some(opened);
        }
        self.reading
            .as_mut()
            .ok_or_else(|| io::Error::from(ErrorKind::NotConnected))
    }

    fn read_on(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.reading()?.read(buf)?;

        self.at += read as u64;
        Ok(read)
    }

    fn passed_over(&mut self, bytes: u64) -> bool {
        let Some(reading) = self.reading.as_mut() else {
            return false;
        };
        let mut sink = [0; PASSED_OVER_IN];
        let mut left = bytes;

        while left > 0 {
            let wanted = sink.len().min(usize::try_from(left).unwrap_or(usize::MAX));

            match reading.read(&mut sink[..wanted]) {
                Ok(0) | Err(_) => {
                    self.reading = None;
                    return false;
                }

                Ok(read) => {
                    self.at += read as u64;
                    left -= read as u64;
                }
            }
        }
        true
    }
}

impl Read for Lapsing {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.length.is_some_and(|length| self.at >= length) {
            return Ok(0);
        }
        match self.read_on(buf) {
            Err(error) if is_a_lapse(&error) => {
                self.reading = None;
                self.asked_for_again(LAPSED_WITH[0])
                    .map_err(io::Error::other)?;
                self.read_on(buf)
            }

            read => read,
        }
    }
}

impl Seek for Lapsing {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(target) => Some(target),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self
                .length
                .ok_or_else(|| io::Error::from(ErrorKind::Unsupported))?
                .checked_add_signed(by),
        }
        .ok_or_else(|| io::Error::from(ErrorKind::InvalidInput))?;

        if target == self.at {
            return Ok(target);
        }

        let ahead = target.checked_sub(self.at);
        let within_reach = ahead.is_some_and(|ahead| ahead <= SKIPPED_RATHER_THAN_ASKED);
        let still_reading = self.length.is_none_or(|length| target <= length);

        if within_reach && still_reading && self.passed_over(ahead.unwrap_or_default()) {
            return Ok(target);
        }

        self.reading = None;
        self.at = target;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_located_prints_neither_its_url_nor_its_headers() {
        let located = Located {
            url: "https://rr1.googlevideo.com/videoplayback?sig=hush".to_owned(),
            headers: vec![(
                HeaderName::from_static("cookie"),
                HeaderValue::from_static("sesame"),
            )],
            length: Some(7),
            approximate_length: None,
            media_type: "audio/mp4",
        };
        let printed = format!("{located:?}");

        assert!(printed.contains("audio/mp4"));
        assert!(!printed.contains("googlevideo"));
        assert!(!printed.contains("hush"));
        assert!(!printed.contains("sesame"));
        assert!(!printed.contains("cookie"));
    }
}
