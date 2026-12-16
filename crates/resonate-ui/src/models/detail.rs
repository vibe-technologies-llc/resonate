use std::sync::Arc;

use gpui::{Context, SharedString};
use resonate_core::{AlbumId, ArtistId, ReleaseTrackId, WantId};
use resonate_library::{Album, Found, HeldReleaseTrack, Link, Mbid, ReleaseDetail, wikipedia_urls};

use super::{AroundTheRows, LibraryModel, ListedRow, ShortOf};
use crate::downloads::{self, Fetched, Fetching};

impl LibraryModel {
    pub fn rows(&self) -> Arc<[ListedRow]> {
        Arc::clone(&self.browse.rows)
    }

    pub fn release_tracks(&self) -> Arc<[HeldReleaseTrack]> {
        Arc::clone(&self.detail.release_tracks)
    }

    pub const fn release(&self) -> Option<&ReleaseDetail> {
        self.detail.release.as_ref()
    }

    pub fn scoped_album(&self, id: AlbumId) -> Option<&Album> {
        self.detail.album.as_ref().filter(|album| album.id == id)
    }

    pub fn wanted(&self, release_track: ReleaseTrackId) -> Option<WantId> {
        self.wishes.wanted.get(&release_track).copied()
    }

    pub fn recording_of(&self, release_track: ReleaseTrackId) -> Option<Mbid> {
        self.detail
            .release_tracks
            .iter()
            .find(|row| row.id == release_track)
            .and_then(|row| row.recording.clone())
    }

    pub(crate) fn told_want(&self, release_track: ReleaseTrackId) -> Option<SharedString> {
        let want = self.wanted(release_track)?;
        let fetching = self.fetching_want(release_track)?;
        Some(downloads::saying_while(
            fetching,
            self.fetched_for(want).as_ref(),
        ))
    }

    pub(crate) fn told_found(&self, found: &Found) -> Option<SharedString> {
        let download = self.delivered.downloads.of(&found.recording)?;
        Some(downloads::saying_while(
            self.fetching(download),
            self.fetched(download).as_ref(),
        ))
    }

    pub(super) fn fetched_for(&self, want: WantId) -> Option<Fetched> {
        let progress = self.running.work.polling()?;
        Some(Fetched {
            provider: progress.provider_of(want)?,
            opening: progress.is_opening(want),
            received: progress.received_for(want),
        })
    }

    pub fn fetching_want(&self, release_track: ReleaseTrackId) -> Option<Fetching> {
        let want = self.wanted(release_track)?;
        let fetching = self.wishes.standings.get(&want)?.fetching();

        Some(fetching.while_polling(Some(want), &self.polling()))
    }

    pub(crate) const fn take_what_is_short(&mut self) -> Option<ShortOf> {
        self.landed.short_of.take()
    }

    pub(crate) const fn take_what_goes_around_the_rows(&mut self) -> Option<AroundTheRows> {
        self.landed.around.take()
    }

    pub fn artist_biography(
        &mut self,
        artist: ArtistId,
        links: &[Link],
        cx: &mut Context<Self>,
    ) -> Option<SharedString> {
        if let Some(cached) = self.detail.biographies.get(&artist) {
            return cached.clone();
        }

        if !self.choices.online
            || wikipedia_urls(links).next().is_none()
            || !self.detail.asking_biographies.may_ask(&artist)
        {
            return None;
        }

        let reference = self.reference.clone()?;
        let links: Vec<Link> = links.to_vec();
        let asked = self.detail.asking_biographies.begin(artist);

        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { reference.artist_biography(&links) })
                .await;

            let _ = this.update(cx, |this, cx| match read {
                Ok(summary) => {
                    if this.detail.asking_biographies.answered(&artist, asked) {
                        this.detail
                            .biographies
                            .insert(artist, summary.map(SharedString::from));
                        cx.notify();
                    }
                }

                Err(error) => {
                    this.detail.asking_biographies.failed(artist, asked);
                    tracing::debug!(%error, "an artist biography could not be read");
                }
            });
        })
        .detach();
        None
    }

    #[cfg(test)]
    pub fn cached_biography(&self, artist: ArtistId) -> Option<SharedString> {
        self.detail.biographies.peek(&artist).cloned().flatten()
    }
}
