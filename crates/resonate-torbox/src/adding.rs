use std::fmt;

use resonate_fetch::escaped;

use crate::download::{DownloadId, Kind};

const MULTIPART: &str = "multipart/form-data; boundary=";
const FORM: &str = "application/x-www-form-urlencoded";

#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    Magnet(String),
    TorrentFile(Vec<u8>),
    NzbLink(String),
    NzbFile(Vec<u8>),
    WebLink(String),
}

impl Source {
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Magnet(_) | Self::TorrentFile(_) => Kind::Torrent,
            Self::NzbLink(_) | Self::NzbFile(_) => Kind::Usenet,
            Self::WebLink(_) => Kind::Web,
        }
    }
}

impl fmt::Debug for Source {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Source")
            .field("kind", &self.kind())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Taking {
    #[default]
    Whatever,
    CachedAlone,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Adding {
    source: Source,
    name: Option<String>,
    password: Option<String>,
    taking: Taking,
}

impl fmt::Debug for Adding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Adding")
            .field("source", &self.source)
            .field("taking", &self.taking)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Added {
    Held(DownloadId),
    Queued { hash: String },
}

pub(crate) struct Form {
    pub(crate) media_type: String,
    pub(crate) body: Vec<u8>,
}

impl Adding {
    pub fn of(source: Source) -> Self {
        Self {
            source,
            name: None,
            password: None,
            taking: Taking::default(),
        }
    }

    #[must_use]
    pub fn named(self, name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            ..self
        }
    }

    #[must_use]
    pub fn unlocked_by(self, password: impl Into<String>) -> Self {
        Self {
            password: Some(password.into()),
            ..self
        }
    }

    #[must_use]
    pub fn taking(self, taking: Taking) -> Self {
        Self { taking, ..self }
    }

    pub const fn kind(&self) -> Kind {
        self.source.kind()
    }

    fn fields(&self) -> Vec<(&'static str, &str)> {
        let mut fields = Vec::new();

        match &self.source {
            Source::Magnet(magnet) => fields.push(("magnet", magnet.as_str())),
            Source::NzbLink(link) | Source::WebLink(link) => fields.push(("link", link.as_str())),
            Source::TorrentFile(_) | Source::NzbFile(_) => {}
        }

        if let Some(name) = &self.name {
            fields.push(("name", name));
        }

        if let Some(password) = &self.password
            && self.kind() != Kind::Torrent
        {
            fields.push(("password", password));
        }

        if self.taking == Taking::CachedAlone {
            fields.push(("add_only_if_cached", "true"));
        }
        fields
    }

    pub(crate) fn form(&self) -> Form {
        let file = match &self.source {
            Source::TorrentFile(bytes) => Some(("resonate.torrent", bytes)),
            Source::NzbFile(bytes) => Some(("resonate.nzb", bytes)),
            Source::Magnet(_) | Source::NzbLink(_) => None,

            Source::WebLink(_) => {
                let pairs: Vec<String> = self
                    .fields()
                    .into_iter()
                    .map(|(name, value)| format!("{name}={}", escaped(value)))
                    .collect();

                return Form {
                    media_type: FORM.to_owned(),
                    body: pairs.join("&").into_bytes(),
                };
            }
        };

        let boundary = format!("resonate{}", uuid::Uuid::new_v4().simple());
        let mut body = Vec::new();

        for (name, value) in self.fields() {
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                )
                .as_bytes(),
            );
        }

        if let Some((named, bytes)) = file {
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{named}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        }

        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

        Form {
            media_type: format!("{MULTIPART}{boundary}"),
            body,
        }
    }
}
