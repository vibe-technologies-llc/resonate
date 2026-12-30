use std::{
    collections::hash_map::RandomState,
    ffi::OsString,
    fmt, fs,
    hash::BuildHasher,
    path::{Path, PathBuf},
    process,
    time::{SystemTime, UNIX_EPOCH},
};

use super::prefs::Quality;

const INSTANCE_FILE: &str = "instance";
const NAME_HEX_DIGITS: usize = 6;
const CACHE_MEGABYTES: &str = "512";
const WS_ADDRESS: &str = "127.0.0.1:0";
const KEY_SHOWN_AS: &str = "…";

#[derive(Clone, PartialEq, Eq)]
pub struct SoloistKey(String);

impl SoloistKey {
    #[must_use]
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    pub(crate) fn text(&self) -> &str {
        &self.0
    }

    pub(crate) fn withheld_from(&self, line: &str) -> String {
        if self.0.is_empty() {
            line.to_owned()
        } else {
            line.replace(&self.0, KEY_SHOWN_AS)
        }
    }
}

impl fmt::Debug for SoloistKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SoloistKey(<withheld>)")
    }
}

impl fmt::Display for SoloistKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<withheld>")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub key: SoloistKey,
    pub device: String,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub output: Option<String>,
    pub quality: Quality,
    pub normalise: bool,
}

impl Launch {
    pub(crate) fn arguments(&self) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = vec![
            "--device-name".into(),
            (&self.device).into(),
            "--api-key".into(),
            self.key.text().into(),
            "--ws".into(),
            WS_ADDRESS.into(),
            "--cache-size".into(),
            CACHE_MEGABYTES.into(),
            "--data-dir".into(),
            (&self.data).into(),
            "--cache-dir".into(),
            (&self.cache).into(),
        ];

        if let Some(output) = &self.output {
            arguments.extend(["--pipewire-device".into(), output.into()]);
        }

        arguments.push("--verbose".into());
        arguments
    }
}

#[must_use]
pub fn device_name(data: &Path, chosen: &str) -> String {
    let chosen = chosen.trim();

    if !chosen.is_empty() {
        return chosen.to_owned();
    }

    let instance = data.join(INSTANCE_FILE);
    let kept = fs::read_to_string(&instance)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| is_an_instance(text));

    let hex = kept.unwrap_or_else(|| {
        let fresh = fresh_hex();

        if fs::create_dir_all(data)
            .and_then(|()| fs::write(&instance, &fresh))
            .is_err()
        {
            tracing::debug!("the device's instance could not be kept");
        }
        fresh
    });

    format!("Resonate ({hex})")
}

fn is_an_instance(text: &str) -> bool {
    text.len() == NAME_HEX_DIGITS && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn fresh_hex() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let hashed = RandomState::new().hash_one((now, process::id()));

    format!("{hashed:016x}")[..NAME_HEX_DIGITS].to_owned()
}
