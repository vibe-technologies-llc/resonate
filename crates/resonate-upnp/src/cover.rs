use std::{convert::Infallible, thread, time::Duration};

use crossbeam_channel::{Receiver, bounded};
use resonate_audio::Cover;

use crate::serve::Token;

pub const COVER_WAITED_FOR: Duration = Duration::from_secs(1);

const EXTENSION_BEFORE_IT_IS_READ: &str = "jpg";

pub struct OfferedCover {
    token: Token,
    cover: Cover,
    read: Receiver<Infallible>,
}

impl OfferedCover {
    pub(crate) fn read_ahead(token: Token, cover: Cover) -> Self {
        let (done, read) = bounded::<Infallible>(0);
        let reading = cover.clone();

        let started = thread::Builder::new()
            .name("resonate-cover".to_owned())
            .spawn(move || {
                reading.image();
                drop(done);
            });

        if let Err(error) = started {
            tracing::debug!(%error, "a cover is read only once it is fetched");
        }

        Self { token, cover, read }
    }

    pub const fn token(&self) -> Token {
        self.token
    }

    pub fn extension_within(&self, within: Duration) -> Option<&'static str> {
        let _ = self.read.recv_timeout(within);

        match self.cover.image_if_read() {
            Some(image) => image.map(|image| image.kind.extension()),
            None => Some(EXTENSION_BEFORE_IT_IS_READ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{IpAddr, Ipv4Addr},
        time::Instant,
    };

    use resonate_audio::{CoverImage, CoverKind};

    use super::*;
    use crate::serve::Server;

    const PATIENCE: Duration = Duration::from_secs(20);

    fn offered(cover: Cover) -> OfferedCover {
        Server::start(IpAddr::V4(Ipv4Addr::LOCALHOST))
            .expect("a stream server")
            .offer_cover(cover)
    }

    #[test]
    fn a_picture_is_named_by_its_kind_and_a_song_carrying_none_names_no_picture() {
        let pictured = offered(Cover::read_by(|| {
            Some(CoverImage {
                kind: CoverKind::Png,
                bytes: vec![1, 2, 3],
            })
        }));
        let bare = offered(Cover::read_by(|| None));

        assert_eq!(pictured.extension_within(PATIENCE), Some("png"));
        assert_eq!(pictured.extension_within(PATIENCE), Some("png"));
        assert_eq!(bare.extension_within(PATIENCE), None);
    }

    #[test]
    fn a_cover_slow_to_be_read_is_offered_before_it_is_rather_than_waited_for() {
        let (finish, finished) = bounded::<()>(0);
        let slow = offered(Cover::read_by(move || {
            let _ = finished.recv_timeout(PATIENCE);
            None
        }));
        let began = Instant::now();

        let extension = slow.extension_within(Duration::from_millis(20));

        assert_eq!(extension, Some(EXTENSION_BEFORE_IT_IS_READ));
        assert!(began.elapsed() < PATIENCE);

        drop(finish);

        assert_eq!(slow.extension_within(PATIENCE), None);
    }
}
