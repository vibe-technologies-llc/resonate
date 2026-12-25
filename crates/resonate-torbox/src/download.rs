use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Torrent,
    Usenet,
    Web,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Torrent, Self::Usenet, Self::Web];

    pub(crate) const fn route(self) -> &'static str {
        match self {
            Self::Torrent => "torrents",
            Self::Usenet => "usenet",
            Self::Web => "webdl",
        }
    }

    pub(crate) const fn adding_route(self) -> &'static str {
        match self {
            Self::Torrent => "createtorrent",
            Self::Usenet => "createusenetdownload",
            Self::Web => "createwebdownload",
        }
    }

    pub(crate) const fn controlling_route(self) -> &'static str {
        match self {
            Self::Torrent => "controltorrent",
            Self::Usenet => "controlusenetdownload",
            Self::Web => "controlwebdownload",
        }
    }

    pub(crate) const fn id_when_added(self) -> &'static str {
        match self {
            Self::Torrent => "torrent_id",
            Self::Usenet => "usenetdownload_id",
            Self::Web => "webdownload_id",
        }
    }

    pub(crate) const fn id_when_linked(self) -> &'static str {
        match self {
            Self::Torrent => "torrent_id",
            Self::Usenet => "usenet_id",
            Self::Web => "web_id",
        }
    }

    pub(crate) const fn id_when_controlled(self) -> &'static str {
        match self {
            Self::Torrent => "torrent_id",
            Self::Usenet => "usenet_id",
            Self::Web => "webdl_id",
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct DownloadId {
    pub kind: Kind,
    pub number: u64,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileId {
    pub download: DownloadId,
    pub number: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Queued,
    FetchingMetadata,
    Checking,
    Downloading,
    Stalled,
    Paused,
    Processing,
    Seeding,
    Completed,
    Cached,
    Failed,
    Unrecognised,
}

impl State {
    fn read(state: &str) -> Self {
        let state = state.trim().to_ascii_lowercase();
        let word = state
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();

        match word {
            "queued" | "queueddl" | "queuedup" => Self::Queued,
            "metadl" | "forcedmetadl" => Self::FetchingMetadata,
            "checking" | "checkingdl" | "checkingup" | "checkingresumedata" => Self::Checking,
            "downloading" | "forceddl" | "allocating" => Self::Downloading,
            "stalled" | "stalleddl" => Self::Stalled,
            "paused" | "pauseddl" | "pausedup" | "stoppeddl" | "stoppedup" => Self::Paused,

            "processing" | "repairing" | "verifying" | "extracting" | "unpacking" | "moving" => {
                Self::Processing
            }

            "uploading" | "forcedup" | "stalledup" => Self::Seeding,
            "completed" => Self::Completed,
            "cached" => Self::Cached,
            "failed" | "error" | "missingfiles" => Self::Failed,
            _ => Self::Unrecognised,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub id: DownloadId,
    pub hash: Option<String>,
    pub name: String,
    pub size: Option<u64>,
    pub state: State,
    pub progress: f32,
    pub bytes_a_second: Option<u64>,
    pub is_ready: bool,
    pub files: Vec<File>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub id: FileId,
    pub path: String,
    pub size: Option<u64>,
    pub media_type: Option<String>,
    pub is_infected: bool,
}

pub(crate) fn readable<T: DeserializeOwned>(listed: Vec<Value>) -> Vec<T> {
    listed
        .into_iter()
        .filter_map(|item| {
            serde_json::from_value(item)
                .inspect_err(|error| {
                    tracing::debug!(%error, "a TorBox listing that does not read is passed over");
                })
                .ok()
        })
        .collect()
}

fn files_readable<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<FileDoc>, D::Error> {
    Ok(readable(
        Option::<Vec<Value>>::deserialize(deserializer)?.unwrap_or_default(),
    ))
}

fn whole_figure<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<u64>, D::Error> {
    let figure = Option::<Value>::deserialize(deserializer)?;

    Ok(figure.and_then(|figure| {
        figure.as_u64().or_else(|| {
            figure
                .as_f64()
                .filter(|figure| *figure >= 0.0)
                .map(|figure| figure as u64)
        })
    }))
}

#[derive(Deserialize)]
pub(crate) struct DownloadDoc {
    pub(crate) id: u64,
    #[serde(default)]
    hash: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "whole_figure")]
    size: Option<u64>,
    #[serde(default)]
    download_state: Option<String>,
    #[serde(default)]
    progress: Option<f32>,
    #[serde(default, deserialize_with = "whole_figure")]
    download_speed: Option<u64>,
    #[serde(default)]
    download_present: Option<bool>,
    #[serde(default)]
    download_finished: Option<bool>,
    #[serde(default, deserialize_with = "files_readable")]
    files: Vec<FileDoc>,
}

#[derive(Deserialize)]
struct FileDoc {
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    short_name: Option<String>,
    #[serde(default, deserialize_with = "whole_figure")]
    size: Option<u64>,
    #[serde(default)]
    mimetype: Option<String>,
    #[serde(default)]
    infected: Option<bool>,
}

fn path_that_stays_within(named: &str) -> Option<String> {
    let steps: Vec<&str> = named
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|step| !matches!(*step, "" | "." | ".."))
        .collect();

    (!steps.is_empty()).then(|| steps.join("/"))
}

impl FileDoc {
    fn read(self, download: DownloadId) -> File {
        let path = [self.name, self.short_name]
            .into_iter()
            .flatten()
            .find_map(|named| path_that_stays_within(&named))
            .unwrap_or_else(|| self.id.to_string());

        File {
            id: FileId {
                download,
                number: self.id,
            },
            path,
            size: self.size,
            media_type: self.mimetype.filter(|named| !named.is_empty()),
            is_infected: self.infected == Some(true),
        }
    }
}

impl DownloadDoc {
    pub(crate) fn read(self, kind: Kind) -> Download {
        let id = DownloadId {
            kind,
            number: self.id,
        };
        let name = self
            .name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.id.to_string());

        Download {
            id,
            hash: self.hash.filter(|hash| !hash.is_empty()),
            name,
            size: self.size,
            state: self
                .download_state
                .as_deref()
                .map_or(State::Unrecognised, State::read),
            progress: self
                .progress
                .filter(|share| share.is_finite())
                .unwrap_or_default()
                .clamp(0.0, 1.0),
            bytes_a_second: self.download_speed,
            is_ready: self.download_finished == Some(true) && self.download_present == Some(true),
            files: self.files.into_iter().map(|file| file.read(id)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_torbox_documents_is_told_apart() {
        for (spelt, state) in [
            ("downloading", State::Downloading),
            ("uploading", State::Seeding),
            ("stalled (no seeds)", State::Stalled),
            ("paused", State::Paused),
            ("completed", State::Completed),
            ("cached", State::Cached),
            ("metaDL", State::FetchingMetadata),
            ("checkingResumeData", State::Checking),
            ("queuedDL", State::Queued),
            ("failed (Aborted, cannot be completed)", State::Failed),
            ("something new", State::Unrecognised),
        ] {
            assert_eq!(State::read(spelt), state, "{spelt}");
        }
    }

    #[test]
    fn a_files_path_never_climbs_out_of_the_folder_it_is_saved_in() {
        for (named, within) in [
            ("Album/01 Song.flac", Some("Album/01 Song.flac")),
            ("../../etc/passwd", Some("etc/passwd")),
            ("/etc/passwd", Some("etc/passwd")),
            ("a\\..\\b.flac", Some("a/b.flac")),
            ("..", None),
            ("", None),
        ] {
            assert_eq!(path_that_stays_within(named).as_deref(), within, "{named}");
        }
    }
}
