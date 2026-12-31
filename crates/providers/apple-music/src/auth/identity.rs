use rand::RngCore as _;
use sha1::Sha1;
use sha2::Digest as _;

use crate::auth::AuthError;

const ZERO_SEGMENT: &str = "00000000000000";
const ANDROID_MODELS: [(&str, &str, &str, &str); 10] = [
    ("Pixel 7", "13", "TQ3A.230805.001", "66"),
    ("Pixel 8", "14", "UQ1A.240205.004", "66"),
    ("Pixel 8 Pro", "14", "UQ1A.240205.004", "66"),
    ("SM-S918B", "14", "UP1A.231005.007", "66"),
    ("SM-G991B", "13", "TP1A.220624.014", "66"),
    ("22081212C", "13", "TP1A.220624.014", "66"),
    ("V2134A", "13", "TP1A.220624.014", "66"),
    ("SM-A536B", "14", "UP1A.231005.007", "66"),
    ("moto g84 5G", "14", "U1SMS34.102-13-6", "66"),
    ("CPH2451", "13", "TP1A.220905.001", "66"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub android_id: String,
    pub guid: String,
    pub device_id: String,
}

fn identity_error(message: impl Into<String>) -> AuthError {
    AuthError::Unexpected(200, format!("device identity: {}", message.into()))
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut hasher = Sha1::new();

    hasher.update(data);
    hasher.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn normalize_android_id(android_id: &str) -> Result<String, AuthError> {
    let android_id = android_id.trim().to_ascii_lowercase();

    if android_id.len() != 16 || !android_id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(identity_error(
            "android_id must be 16 hexadecimal characters",
        ));
    }
    Ok(android_id)
}

impl DeviceIdentity {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 8];

        rand::thread_rng().fill_bytes(&mut bytes);

        let android_id = hex(&bytes);
        Self::from_android_id(&android_id).expect("generated android_id")
    }

    pub fn from_android_id(android_id: &str) -> Result<Self, AuthError> {
        let android_id = normalize_android_id(android_id)?;
        let aid = android_id.as_bytes();
        let f1 = hex(&sha1(format!("apple-music-rust:guid-f1:v1:{android_id}").as_bytes())[..18]);
        let f2 = hex(&sha1(format!("hiro:guid-f2:v1:{android_id}").as_bytes())[..7]);
        let f4 = hex(&sha1(aid)[13..]);
        let guid = format!("{f1}.{f2}.{ZERO_SEGMENT}.{f4}.{ZERO_SEGMENT}.{ZERO_SEGMENT}");
        let digest = sha1(format!("hiro:device-id:v1:{android_id}").as_bytes());
        let device_id = format!(
            "{}-{}-{}-{}-{}",
            hex(&digest[0..4]),
            hex(&digest[4..6]),
            hex(&digest[6..8]),
            hex(&digest[8..10]),
            hex(&digest[10..16]),
        );
        Ok(Self {
            android_id,
            guid,
            device_id,
        })
    }

    pub fn from_json(text: &str) -> Result<Self, AuthError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| identity_error(e.to_string()))?;
        let android_id = value
            .get("android_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| identity_error("identity.json without android_id"))?;
        let derived = Self::from_android_id(android_id)?;

        let guid = value
            .get("guid")
            .and_then(|v| v.as_str())
            .filter(|guid| guid.len() == 111 && guid.split('.').count() == 6)
            .map(str::to_string)
            .unwrap_or(derived.guid);
        let device_id = value
            .get("device_id")
            .and_then(|v| v.as_str())
            .filter(|id| id.len() == 36)
            .map(str::to_string)
            .unwrap_or(derived.device_id);
        Ok(Self {
            android_id: derived.android_id,
            guid,
            device_id,
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::json!({
            "username": "",
            "android_id": self.android_id,
            "guid": self.guid,
            "device_id": self.device_id,
        })
        .to_string()
    }

    pub fn store_guid(&self) -> String {
        let digest = sha1(format!("hiro:store-guid:v1:{}", self.android_id).as_bytes());
        hex(&digest[..6]).to_ascii_uppercase()
    }

    pub fn hardware_hash(&self) -> [u8; 20] {
        sha1(format!("hiro:hardware:v1:{}", self.android_id).as_bytes())
    }

    fn android_model(&self) -> &'static (&'static str, &'static str, &'static str, &'static str) {
        let digest = sha1(format!("hiro:ua-model:v1:{}", self.android_id).as_bytes());
        let mut index = 0usize;

        for byte in digest {
            index = (index * 256 + usize::from(byte)) % ANDROID_MODELS.len();
        }
        &ANDROID_MODELS[index]
    }

    pub fn user_agent(&self) -> String {
        let (model, os, build, dt) = *self.android_model();
        format!("Music/6.0 Android/{os} model/{model} build/{build} (dt:{dt})")
    }

    pub fn client_info(&self) -> String {
        let (model, os, build, _dt) = *self.android_model();
        format!(
            "<{model}> <Android;{os};{build}> <com.apple.AuthKit/1 (com.apple.android.music/6.0)>"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_identity_has_expected_shapes() {
        let identity = DeviceIdentity::generate();

        assert_eq!(identity.android_id.len(), 16);
        assert_eq!(identity.guid.len(), 111);
        assert_eq!(identity.guid.split('.').count(), 6);
        assert_eq!(
            identity.guid.split('.').map(str::len).collect::<Vec<_>>(),
            vec![36, 14, 14, 14, 14, 14]
        );
        assert_eq!(identity.device_id.len(), 36);
        assert_eq!(identity.store_guid().len(), 12);
        assert_eq!(identity.hardware_hash().len(), 20);
        assert!(identity.user_agent().starts_with("Music/6.0 Android/"));
        assert!(identity.client_info().contains("com.apple.android.music"));
    }

    #[test]
    fn identity_json_round_trips() {
        let identity = DeviceIdentity::generate();
        let parsed = DeviceIdentity::from_json(&identity.to_json()).unwrap();

        assert_eq!(parsed, identity);
    }

    #[test]
    fn deterministic_derivation() {
        let first = DeviceIdentity::from_android_id("0123456789abcdef").unwrap();
        let second = DeviceIdentity::from_android_id("0123456789ABCDEF").unwrap();

        assert_eq!(first, second);
    }

    #[test]
    fn reference_derivation_for_android_id() {
        let identity = DeviceIdentity::from_android_id("0123456789abcdef").unwrap();

        assert_eq!(
            identity.guid,
            "7b19e20af5ac14d58b84ca5006dac55102c3.8e806658064b34.00000000000000.d74bb16dff8e29.00000000000000.00000000000000"
        );
        assert_eq!(identity.device_id, "6bb5272f-f3ad-e28a-90b5-3b61f715fecc");
        assert_eq!(identity.store_guid(), "60698ADC506C");
        assert_eq!(
            hex(&identity.hardware_hash()),
            "98fb60ddd94345f5f462ea0bace0f1d62d3eac62"
        );
        assert_eq!(
            identity.user_agent(),
            "Music/6.0 Android/13 model/Pixel 7 build/TQ3A.230805.001 (dt:66)"
        );
        assert_eq!(
            identity.client_info(),
            "<Pixel 7> <Android;13;TQ3A.230805.001> <com.apple.AuthKit/1 (com.apple.android.music/6.0)>"
        );
    }

    #[test]
    fn existing_guid_is_preserved() {
        let identity = DeviceIdentity::from_android_id("0123456789abcdef").unwrap();
        let text = serde_json::json!({
            "android_id": identity.android_id,
            "guid": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.bbbbbbbbbbbbbb.00000000000000.cccccccccccccc.00000000000000.00000000000000",
            "device_id": identity.device_id,
        })
        .to_string();
        let loaded = DeviceIdentity::from_json(&text).unwrap();

        assert_eq!(
            loaded.guid,
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.bbbbbbbbbbbbbb.00000000000000.cccccccccccccc.00000000000000.00000000000000"
        );
    }
}
