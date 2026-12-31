use sha1::{Digest, Sha1};

use crate::fps::{
    Result, bad,
    crypto::{aes128_cbc_decrypt, aes128_cbc_encrypt, aes128_ecb_encrypt},
    tables::{K3, STAGE3_INIT, STAGE3_SBOX, TAIL27},
};

pub fn stage1(r2: &[u8]) -> Result<[u8; 16]> {
    if r2.len() != 21 {
        return Err(bad("R2 must be 21 bytes"));
    }

    let mut hash = Sha1::new();

    hash.update(r2);
    hash.update(TAIL27);

    let digest = hash.finalize();
    let mut out = [0u8; 16];

    out.copy_from_slice(&digest[..16]);
    Ok(out)
}

pub fn stage3(r2: &[u8]) -> Result<[u8; 16]> {
    if r2.len() != 21 {
        return Err(bad("R2 must be 21 bytes"));
    }

    let mut buf = Vec::with_capacity(48);

    buf.extend_from_slice(r2);
    buf.extend_from_slice(TAIL27);

    let mut state = [0u8; 16];

    state.copy_from_slice(STAGE3_INIT);

    for &c in &buf[..47] {
        for lane in state.iter_mut() {
            *lane = STAGE3_SBOX[(usize::from(*lane) ^ usize::from(c)) & 0xff];
        }
    }

    let last = buf[47];

    for lane in state.iter_mut() {
        *lane ^= last;
    }
    Ok(state)
}

pub fn stage5_aes3(h16: &[u8; 16]) -> [u8; 16] {
    let out = aes128_ecb_encrypt(K3, h16);
    let mut result = [0u8; 16];

    result.copy_from_slice(&out);
    result
}

pub fn dfunc(r2: &[u8]) -> Result<[u8; 16]> {
    let h16 = stage1(r2)?;
    let s3 = stage3(r2)?;
    let y = stage5_aes3(&h16);
    let mut out = [0u8; 16];

    for index in 0..16 {
        out[index] = y[index] ^ s3[index];
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionKeyFields {
    pub valid: bool,
    pub dask: [u8; 16],
    pub sk: [u8; 16],
    pub hu: [u8; 20],
    pub r1: [u8; 44],
    pub integrity: [u8; 16],
}

pub fn build_session_key_r1(
    r2: &[u8],
    sk: &[u8; 16],
    hu: &[u8; 20],
    r1: &[u8; 44],
    iv: &[u8; 16],
    integrity: &[u8; 16],
) -> Result<[u8; 112]> {
    let dask = dfunc(r2)?;
    let mut plaintext = Vec::with_capacity(96);

    plaintext.extend_from_slice(sk);
    plaintext.extend_from_slice(hu);
    plaintext.extend_from_slice(r1);
    plaintext.extend_from_slice(integrity);

    let ciphertext = aes128_cbc_encrypt(&dask, iv, &plaintext);
    let mut out = [0u8; 112];

    out[..16].copy_from_slice(iv);
    out[16..].copy_from_slice(&ciphertext);
    Ok(out)
}

pub fn verify_session_key_r1(
    r2: &[u8],
    session_key_r1: &[u8],
    integrity: &[u8],
) -> Result<SessionKeyFields> {
    if session_key_r1.len() != 112 || integrity.len() != 16 {
        return Err(bad("SessionKeyR1 must be 112 bytes with 16-byte integrity"));
    }

    let dask = dfunc(r2)?;
    let iv = &session_key_r1[..16];
    let ciphertext = &session_key_r1[16..112];

    let plaintext = aes128_cbc_decrypt(&dask, iv, ciphertext);

    if plaintext.len() != 96 {
        return Err(bad("SessionKeyR1 ciphertext length"));
    }

    let valid = plaintext[80..96] == *integrity;
    let mut fields = SessionKeyFields {
        valid,
        dask,
        sk: [0u8; 16],
        hu: [0u8; 20],
        r1: [0u8; 44],
        integrity: [0u8; 16],
    };

    fields.sk.copy_from_slice(&plaintext[..16]);
    fields.hu.copy_from_slice(&plaintext[16..36]);
    fields.r1.copy_from_slice(&plaintext[36..80]);
    fields.integrity.copy_from_slice(&plaintext[80..96]);
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fps::tables::STAGE3_SBOX;

    #[test]
    fn d_func_matches_reference() {
        let r2: Vec<u8> = (0u8..21).collect();
        let got = dfunc(&r2).unwrap();

        assert_eq!(hex(&got), "0eb83b1d1b437acce3fb5163a3e99f8c");
        assert_eq!(
            hex(&stage1(&r2).unwrap()),
            "1a4170cae003e4939d15d391a0e5d4bf"
        );
        assert_eq!(
            hex(&stage3(&r2).unwrap()),
            "edc403874f83cabe04846fb85258809a"
        );
    }

    #[test]
    fn sbox_is_permutation() {
        let mut seen = [false; 256];

        for &value in STAGE3_SBOX {
            assert!(!seen[usize::from(value)]);

            seen[usize::from(value)] = true;
        }

        assert!(seen.iter().all(|v| *v));
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
}
