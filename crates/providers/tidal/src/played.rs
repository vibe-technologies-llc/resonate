use resonate_core::{Isrc, MediaLocation, Service, SourceId};
use resonate_fetch::{Patience, Seeking, followed, unreached};
use resonate_providers::{
    Delivery, Error, Extension, Identity, Obtained, Opened, Opening, ProviderOp, Result, Streamed,
};
use serde::Deserialize;
use ureq::Agent;

use crate::{
    MediaHosts,
    fetched::Fetched,
    manifest::{self, Container, Manifest, Media},
    remux::{Remuxed, Unremuxable},
};

const FULL: &str = "FULL";
const DELIVERED_AS: &str = "flac";
const STREAMED_AS: &str = "audio/flac";
const WHOLE: u16 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TrackId(pub(crate) u64);

impl TrackId {
    pub(crate) fn linked(url: &str) -> Option<Self> {
        let path = url.split(['?', '#']).next()?;
        let mut segments = path.split('/');

        segments.by_ref().find(|segment| *segment == "track")?;
        segments.next()?.parse().ok().map(Self)
    }
}

impl TrackId {
    pub(crate) fn taken_from(self, provider: &SourceId) -> MediaLocation {
        MediaLocation::new(provider.clone(), self.key())
    }

    pub(crate) fn key(self) -> Box<str> {
        format!("track/{}", self.0).into_boxed_str()
    }
}

pub(crate) fn named_by(isrc: &Isrc, held: Option<&str>) -> bool {
    held.is_some_and(|held| Isrc::new(held.trim()).is_ok_and(|held| held == *isrc))
}

pub(crate) trait Finds {
    fn provider(&self) -> &SourceId;

    fn tracks_for(&self, identity: &Identity) -> Result<Vec<TrackId>>;

    fn delivered(&self, track: TrackId) -> Result<Option<Delivery>>;
}

pub(crate) fn found(finds: &impl Finds, identity: &Identity) -> Result<Obtained> {
    let linked = identity
        .track_on(Service::Tidal)
        .and_then(TrackId::linked)
        .filter(|track| !identity.finds_gone(&track.taken_from(finds.provider())));

    if linked.is_none() && !identity.may_be_listed() {
        return Ok(Obtained::Nothing);
    }

    if let Some(track) = linked
        && let Some(delivery) = finds.delivered(track)?
    {
        return Ok(Obtained::Found(delivery));
    }

    if !identity.may_be_listed() {
        return Ok(Obtained::Nothing);
    }

    for track in finds
        .tracks_for(identity)?
        .into_iter()
        .filter(|track| Some(*track) != linked)
        .filter(|track| !identity.finds_gone(&track.taken_from(finds.provider())))
    {
        if let Some(delivery) = finds.delivered(track)? {
            return Ok(Obtained::Found(delivery));
        }
    }
    Ok(Obtained::Nothing)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Playback {
    asset_presentation: String,
    manifest_mime_type: String,
    manifest: String,
}

pub(crate) struct Player<'a> {
    pub(crate) source: &'a SourceId,
    pub(crate) hosts: &'a MediaHosts,
    pub(crate) media: &'a Agent,
}

impl Player<'_> {
    fn unreadable(&self, op: ProviderOp) -> Error {
        Error::Unreadable {
            provider: self.source.clone(),
            op,
        }
    }

    pub(crate) fn media_in(&self, track: TrackId, playback: &Playback) -> Result<Option<Media>> {
        self.media_from(
            track,
            &playback.asset_presentation,
            &playback.manifest_mime_type,
            manifest::read(&playback.manifest_mime_type, &playback.manifest, self.hosts),
        )
    }

    fn media_from(
        &self,
        track: TrackId,
        presentation: &str,
        mime: &str,
        read: std::result::Result<Manifest, manifest::Unread>,
    ) -> Result<Option<Media>> {
        let op = ProviderOp::Playback;

        if !presentation.eq_ignore_ascii_case(FULL) {
            tracing::debug!(track = track.0, %presentation, provider = %self.source, "offered less than the whole track");
            return Ok(None);
        }

        let media = match read {
            Ok(Manifest::Media(media)) => media,

            Ok(Manifest::Withheld(withheld)) => {
                tracing::debug!(track = track.0, ?withheld, provider = %self.source, "a stream this provider does not take");
                return Ok(None);
            }

            Err(manifest::Unread::OffItsHosts) => {
                tracing::warn!(track = track.0, provider = %self.source, "a manifest named media off TIDAL's audio hosts");
                return Err(Error::OffItsHosts {
                    provider: self.source.clone(),
                    op,
                });
            }

            Err(unread) => {
                tracing::debug!(track = track.0, ?unread, %mime, provider = %self.source, "a manifest could not be read");
                return Err(self.unreadable(op));
            }
        };

        if let Some(elsewhere) = media.urls.iter().find(|url| !self.hosts.holds(url)) {
            tracing::warn!(track = track.0, host = %elsewhere.split('/').nth(2).unwrap_or_default(), provider = %self.source, "a manifest named media off TIDAL's audio hosts");
            return Err(Error::OffItsHosts {
                provider: self.source.clone(),
                op,
            });
        }
        Ok(Some(media))
    }

    pub(crate) fn media_in_manifest(
        &self,
        track: TrackId,
        presentation: &str,
        mime: &str,
        document: &[u8],
    ) -> Result<Option<Media>> {
        self.media_from(
            track,
            presentation,
            mime,
            manifest::read_document(mime, document, self.hosts),
        )
    }

    pub(crate) fn delivered_media(
        &self,
        track: TrackId,
        media: Option<Media>,
    ) -> Result<Option<Delivery>> {
        media.map(|media| self.delivery(track, media)).transpose()
    }

    pub(crate) fn streamed(&self, media: Option<Media>) -> Result<Streamed> {
        let op = ProviderOp::Stream;
        let media = media.ok_or_else(|| resonate_providers::not_offered(self.source, op))?;
        streamed(self.source, self.media, media)
    }

    fn delivery(&self, track: TrackId, media: Media) -> Result<Delivery> {
        let provider = self.source.clone();
        let agent = self.media.clone();
        Ok(Delivery::Stream {
            key: track.key(),
            extension: Extension::new(DELIVERED_AS)?,
            opening: Opening::new(move || {
                downloaded(&provider, agent, media, ProviderOp::Download)
            }),
        })
    }
}

fn streamed(provider: &SourceId, agent: &Agent, media: Media) -> Result<Streamed> {
    let op = ProviderOp::Stream;

    if let (Container::Flac, [url]) = (media.container, media.urls.as_slice()) {
        let response = followed(url, |url| agent.get(url).call())
            .map_err(|error| unreached(provider.clone(), op, error))?;
        let status = response.status().as_u16();

        if status != WHOLE {
            return Err(Error::Refused {
                provider: provider.clone(),
                op,
                status,
            });
        }

        let reader = Seeking::continuing(
            agent.clone(),
            url.clone(),
            response,
            Patience::default().resumed_after,
        );
        let length = reader.length();

        return Ok(Streamed::seeking(
            reader,
            length,
            Some(STREAMED_AS.to_owned()),
        ));
    }
    match downloaded(provider, agent.clone(), media, op)? {
        Opened::Reading { reader, .. } => {
            Ok(Streamed::onward(reader, Some(STREAMED_AS.to_owned())))
        }

        Opened::Gone => Err(resonate_providers::not_offered(provider, op)),
    }
}

fn downloaded(provider: &SourceId, agent: Agent, media: Media, op: ProviderOp) -> Result<Opened> {
    let fetched =
        Fetched::opened(agent, media.urls).map_err(|unfetched| match unfetched.status() {
            Some(status) => Error::Refused {
                provider: provider.clone(),
                op,
                status,
            },
            None => Error::Io {
                provider: provider.clone(),
                op,
                source: unfetched.into_io(),
            },
        })?;
    match media.container {
        Container::Flac => Ok(Opened::Reading {
            length: fetched.length(),
            reader: Box::new(fetched),
        }),
        Container::Mp4 => match Remuxed::opened(fetched, media.timeline) {
            Ok(remuxed) => Ok(Opened::Reading {
                reader: Box::new(remuxed),
                length: None,
            }),
            Err(Unremuxable::Io(source)) => Err(Error::Io {
                provider: provider.clone(),
                op,
                source,
            }),

            Err(unremuxable) => {
                tracing::debug!(?unremuxable, %provider, "a stream held no FLAC track to take");
                Err(Error::Unreadable {
                    provider: provider.clone(),
                    op,
                })
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tidal_link_names_its_track() {
        for (link, track) in [
            ("https://tidal.com/track/55391743", 55_391_743),
            ("https://tidal.com/browse/track/55391743?u", 55_391_743),
            ("https://listen.tidal.com/track/12/", 12),
        ] {
            assert_eq!(TrackId::linked(link), Some(TrackId(track)), "{link}");
        }

        assert_eq!(TrackId::linked("https://tidal.com/album/55391740"), None);
        assert_eq!(TrackId::linked("https://tidal.com/track/slow-water"), None);
    }
}
