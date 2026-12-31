use sha1::{Digest, Sha1};

use crate::fps::{
    Result, bad,
    crypto::{aes128_cbc_decrypt, aes128_ecb_decrypt, aes128_ecb_encrypt},
    read_array, read_u32_be, read_u64_be,
    tables::{CKC_TAG_ENCRYPTED_CK, CKC_TAG_EXTENDED_CK, CKC_TAG_R1},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CkcMessage {
    pub version: u32,
    pub reserved: u32,
    pub iv: [u8; 16],
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slab {
    pub tag: u64,
    pub total: u32,
    pub value: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CkcKey {
    pub key: [u8; 16],
    pub iv: [u8; 16],
    pub r1: Vec<u8>,
    pub slabs: Vec<Slab>,
}

pub fn parse_ckc(data: &[u8]) -> Result<CkcMessage> {
    if data.len() < 28 {
        return Err(bad("CKC shorter than header"));
    }

    let version = read_u32_be(data, 0, "CKC shorter than header")?;
    let reserved = read_u32_be(data, 4, "CKC shorter than header")?;
    let iv = read_array::<16>(data, 8, "CKC shorter than header")?;
    let payload_len = read_u32_be(data, 24, "CKC shorter than header")? as usize;
    let expected_len = 28usize
        .checked_add(payload_len)
        .ok_or(bad("CKC payload length mismatch"))?;

    if !payload_len.is_multiple_of(16) || expected_len != data.len() {
        return Err(bad("CKC payload length mismatch"));
    }

    let payload = data
        .get(28..)
        .ok_or(bad("CKC shorter than header"))?
        .to_vec();
    Ok(CkcMessage {
        version,
        reserved,
        iv,
        payload,
    })
}

pub fn parse_slabs(buffer: &[u8]) -> Result<Vec<Slab>> {
    let mut slabs = Vec::new();
    let mut offset = 0usize;

    while offset < buffer.len() {
        if buffer.len() - offset < 16 {
            return Err(bad("truncated CKC slab header"));
        }

        let tag = read_u64_be(buffer, offset, "truncated CKC slab header")?;
        let total = read_u32_be(buffer, offset + 8, "truncated CKC slab header")?;
        let vlen = read_u32_be(buffer, offset + 12, "truncated CKC slab header")?;

        if !total.is_multiple_of(16) || vlen > total {
            return Err(bad("invalid CKC slab geometry"));
        }

        let body_start = offset
            .checked_add(16)
            .ok_or(bad("CKC slab overruns the buffer"))?;
        let end = body_start
            .checked_add(total as usize)
            .ok_or(bad("CKC slab overruns the buffer"))?;

        if end > buffer.len() {
            return Err(bad("CKC slab overruns the buffer"));
        }

        let val_end = body_start
            .checked_add(vlen as usize)
            .ok_or(bad("CKC slab overruns the buffer"))?;
        let value = buffer
            .get(body_start..val_end)
            .ok_or(bad("CKC slab overruns the buffer"))?
            .to_vec();

        slabs.push(Slab { tag, total, value });
        offset = end;
    }
    Ok(slabs)
}

pub fn ckc_wrap_key(r1: &[u8], anti_replay_seed: &[u8]) -> Result<[u8; 16]> {
    if anti_replay_seed.len() != 16 || r1.is_empty() {
        return Err(bad("bad R1 or anti-replay seed"));
    }

    let mut hash = Sha1::new();

    hash.update(r1);

    let digest = hash.finalize();
    let encrypted = aes128_ecb_encrypt(&digest[..16], anti_replay_seed);
    let mut key = [0u8; 16];

    key.copy_from_slice(&encrypted);
    Ok(key)
}

pub fn decrypt_ckc_slabs(
    ckc: &CkcMessage,
    r1: &[u8],
    anti_replay_seed: &[u8],
) -> Result<Vec<Slab>> {
    let wrap_key = ckc_wrap_key(r1, anti_replay_seed)?;
    let plaintext = aes128_cbc_decrypt(&wrap_key, &ckc.iv, &ckc.payload);
    let slabs = parse_slabs(&plaintext)?;

    if let Some(slab) = slabs.iter().find(|slab| slab.tag == CKC_TAG_R1) {
        if slab.value != r1 {
            return Err(bad("CKC R1 does not echo the SPC R1"));
        }
    }
    Ok(slabs)
}

pub fn unwrap_ckc(
    ckc: &CkcMessage,
    r1: &[u8],
    anti_replay_seed: &[u8],
    sk: &[u8],
) -> Result<CkcKey> {
    if sk.len() != 16 {
        return Err(bad("session key must be 16 bytes"));
    }

    let slabs = decrypt_ckc_slabs(ckc, r1, anti_replay_seed)?;
    let Some(encrypted) = slabs.iter().find(|slab| slab.tag == CKC_TAG_ENCRYPTED_CK) else {
        if slabs.iter().any(|slab| slab.tag == CKC_TAG_EXTENDED_CK) {
            return Err(bad("CKC uses extended video key format"));
        }

        return Err(bad("CKC has no EncryptedCK block"));
    };

    if encrypted.value.len() != 32 {
        return Err(bad(
            "EncryptedCK must hold a 16-byte IV and a 16-byte parcel",
        ));
    }

    let encrypted_parcel = encrypted.value.get(16..32).ok_or(bad(
        "EncryptedCK must hold a 16-byte IV and a 16-byte parcel",
    ))?;
    let encrypted_iv = encrypted.value.get(..16).ok_or(bad(
        "EncryptedCK must hold a 16-byte IV and a 16-byte parcel",
    ))?;
    let content_key = aes128_ecb_decrypt(sk, encrypted_parcel);
    let mut key = [0u8; 16];
    let mut iv = [0u8; 16];

    key.copy_from_slice(&content_key);
    iv.copy_from_slice(encrypted_iv);
    Ok(CkcKey {
        key,
        iv,
        r1: r1.to_vec(),
        slabs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_key_matches_reference() {
        let r1: Vec<u8> = (0u8..44).collect();
        let seed: Vec<u8> = (0u8..16).collect();

        let got = ckc_wrap_key(&r1, &seed).unwrap();

        assert_eq!(hex(&got), "d4a36b0b984f1c7e0aa77bf41387b2a9");
    }

    #[test]
    fn unwraps_a_reference_ckc() {
        let blob = unhex(
            "0000000100000000101112131415161718191a1b1c1d1e1f00000070f3ce62318c23be8811b8b9389c8884dae419eaae85e4c0e8fb2b13af28e1cbc040ffeedff11dded90706c8bcb0cc9464f9f5407e56abaf484d2e1d5542ef1a5b03cc6cceae0fbfe86cd2f553cfe6d116e778d24eea3a53aaf9d810a1ad9989bcbc0a82c0a8edd4f018f18e173f1f5167",
        );
        let r1: Vec<u8> = (0u8..44).collect();
        let anti: Vec<u8> = (0u8..16).collect();
        let sk: Vec<u8> = (0u8..16).collect();
        let message = parse_ckc(&blob).unwrap();

        let key = unwrap_ckc(&message, &r1, &anti, &sk).unwrap();

        assert_eq!(&key.key[..], &(16u8..32).collect::<Vec<_>>()[..]);
        assert_eq!(&key.iv[..], &(32u8..48).collect::<Vec<_>>()[..]);
    }

    #[test]
    fn truncated_and_overflowing_ckc_inputs_return_errors() {
        assert!(parse_ckc(&[0u8; 27]).is_err());

        let mut bad_len = vec![0u8; 28];

        bad_len[24..28].copy_from_slice(&u32::MAX.to_be_bytes());

        assert!(parse_ckc(&bad_len).is_err());

        assert!(parse_slabs(&[0u8; 15]).is_err());

        let mut slab_overrun = vec![0u8; 32];

        slab_overrun[8..12].copy_from_slice(&32u32.to_be_bytes());
        slab_overrun[12..16].copy_from_slice(&16u32.to_be_bytes());

        assert!(parse_slabs(&slab_overrun).is_err());
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
            .collect()
    }
}
