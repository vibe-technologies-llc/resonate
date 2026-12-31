use std::fmt;

use aes::cipher::{BlockDecrypt, KeyInit};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::auth::AuthError;

fn bad(what: impl Into<String>) -> AuthError {
    AuthError::Unexpected(200, what.into())
}

fn hmac(key: &[u8], label: &[u8]) -> Vec<u8> {
    let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(key).expect("hmac key");

    mac.update(label);
    mac.finalize().into_bytes().to_vec()
}

pub fn decrypt(blob: &[u8], session_key: &[u8]) -> Result<Vec<u8>, AuthError> {
    if blob.is_empty() || !blob.len().is_multiple_of(16) {
        return Err(bad("spd is not a multiple of 16 bytes"));
    }

    let key = Zeroizing::new(hmac(session_key, b"extra data key:"));
    let iv = Zeroizing::new(hmac(session_key, b"extra data iv:"));
    let cipher = aes::Aes256::new_from_slice(&key).map_err(|_| bad("spd key"))?;
    let mut out = Zeroizing::new(Vec::with_capacity(blob.len()));
    let mut previous = [0u8; 16];

    previous.copy_from_slice(&iv[..16]);

    for offset in (0..blob.len()).step_by(16) {
        let mut block = [0u8; 16];

        block.copy_from_slice(&blob[offset..offset + 16]);
        cipher.decrypt_block((&mut block).into());

        for index in 0..16 {
            out.push(block[index] ^ previous[index]);
        }

        block.zeroize();
        previous.copy_from_slice(&blob[offset..offset + 16]);
    }

    if out.is_empty() {
        return Err(bad("empty spd"));
    }

    let pad = out[out.len() - 1] as usize;

    if pad == 0 || pad > 16 || out.len() < pad {
        return Err(bad("invalid spd padding"));
    }

    if out[out.len() - pad..]
        .iter()
        .any(|byte| *byte as usize != pad)
    {
        return Err(bad("invalid spd padding"));
    }

    let new_len = out.len() - pad;

    out.truncate(new_len);
    Ok(std::mem::take(&mut *out))
}

#[derive(Clone, Default)]
pub struct Session {
    pub dsid: Option<String>,
    pub adsid: Option<String>,
    #[allow(dead_code)]
    pub pet: Option<String>,

    pub gs_idms_token: Option<String>,
    pub status_code: Option<i64>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("dsid", &self.dsid.as_ref().map(|_| "[REDACTED]"))
            .field("adsid", &self.adsid.as_ref().map(|_| "[REDACTED]"))
            .field("pet", &self.pet.as_ref().map(|_| "[REDACTED]"))
            .field(
                "gs_idms_token",
                &self.gs_idms_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("status_code", &self.status_code)
            .finish()
    }
}

fn value_after(text: &str, key: &str, tags: &[&str]) -> Option<String> {
    let marker = format!("<key>{key}</key>");
    let mut from = 0;

    while let Some(found) = text[from..].find(&marker) {
        let start = from + found + marker.len();
        let rest = &text[start..];

        for tag in tags {
            let open = format!("<{tag}>");
            let close = format!("</{tag}>");

            if let Some(value) = rest.trim_start().strip_prefix(&open) {
                if let Some(end) = value.find(&close) {
                    let raw = value[..end].trim();

                    if !raw.is_empty() {
                        return Some(raw.to_string());
                    }
                }
            }
        }

        from = start;
    }
    None
}

impl Session {
    pub fn parse(text: &[u8]) -> Result<Self, AuthError> {
        let body = String::from_utf8_lossy(text).to_string();
        let pet_region = body
            .find("<key>com.apple.gs.idms.pet</key>")
            .map(|start| &body[start..])
            .unwrap_or("");
        Ok(Self {
            dsid: value_after(&body, "DsPrsId", &["string", "integer"]),
            adsid: value_after(&body, "adsid", &["string", "integer"]),
            pet: value_after(pet_region, "token", &["string"]),
            gs_idms_token: value_after(&body, "GsIdmsToken", &["string"]),
            status_code: value_after(&body, "status-code", &["integer"])
                .and_then(|value| value.parse().ok()),
        })
    }
}

pub fn open(blob: &[u8], session_key: &[u8]) -> Result<Session, AuthError> {
    let clear = Zeroizing::new(decrypt(blob, session_key)?);
    Session::parse(&clear)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_session_tokens() {
        let session = Session {
            dsid: Some("secret-dsid".into()),
            adsid: Some("secret-adsid".into()),
            pet: Some("secret-pet".into()),
            gs_idms_token: Some("secret-idms".into()),
            status_code: Some(200),
        };
        let dbg = format!("{session:?}");

        for secret in ["secret-dsid", "secret-adsid", "secret-pet", "secret-idms"] {
            assert!(!dbg.contains(secret), "leaked {secret} in {dbg}");
        }

        assert!(dbg.contains("[REDACTED]"));
        assert!(dbg.contains("200"));
    }
}
