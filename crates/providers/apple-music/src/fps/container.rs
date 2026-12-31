use num_bigint::BigUint;
use sha1::{Digest, Sha1};
use sha2::Sha256;

use crate::fps::{Result, bad, crypto::aes128_cbc_encrypt, read_array, read_u32_be, rng::ByteRng};

pub const SPC_V2_VERSION: u32 = 2;
pub const SPC_V2_HEADER_LEN: usize = 304;
pub const RSA_KEY_BYTES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeafCertificate {
    pub der: Vec<u8>,
    pub sha1: [u8; 20],
    pub modulus: Vec<u8>,
}

fn read_length(data: &[u8]) -> Option<(usize, usize)> {
    let first = *data.first()?;

    if first < 0x80 {
        return Some((first as usize, 1));
    }

    let count = (first & 0x7f) as usize;

    if count == 0 || count > 8 || data.len() < 1 + count {
        return None;
    }

    let mut value = 0usize;

    for index in 0..count {
        value = (value << 8) | usize::from(data[1 + index]);
    }
    Some((value, 1 + count))
}

pub fn split_der_certificates(bundle: &[u8]) -> Result<Vec<&[u8]>> {
    if bundle.is_empty() {
        return Err(bad("empty certificate bundle"));
    }

    let mut out = Vec::new();
    let mut offset = 0usize;

    while offset < bundle.len() {
        if bundle[offset] != 0x30 {
            return Err(bad("certificate is not a DER SEQUENCE"));
        }

        let (length, header) = read_length(&bundle[offset + 1..]).ok_or(bad("bad DER length"))?;

        let end = offset
            .checked_add(1 + header)
            .and_then(|v| v.checked_add(length))
            .ok_or(bad("DER length overflow"))?;

        if end > bundle.len() {
            return Err(bad("truncated DER certificate"));
        }

        out.push(&bundle[offset..end]);
        offset = end;
    }
    Ok(out)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub fn rsa_modulus(der: &[u8]) -> Option<Vec<u8>> {
    let position = find(
        der,
        &[
            0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01,
        ],
    )?;
    let rest = der.get(position + 11..)?;
    let bit = find(rest, &[0x03])?;

    let after = rest.get(bit + 1..)?;
    let (_, body_after_len) = read_length(after)?;

    let body = after.get(body_after_len..)?;
    let sequence = body.get(1..)?;
    let integer = find(sequence, &[0x02])?;

    let (length, header) = read_length(sequence.get(integer + 1..)?)?;
    let start = integer.checked_add(1)?.checked_add(header)?;

    let end = start.checked_add(length)?;
    let value = sequence.get(start..end)?;
    Some(
        value
            .iter()
            .copied()
            .skip_while(|byte| *byte == 0)
            .collect(),
    )
}

pub fn select_leaf_cert(cert_bundle: &[u8]) -> Result<LeafCertificate> {
    let certs = split_der_certificates(cert_bundle)?;
    let mut selected: Option<LeafCertificate> = None;

    for der in certs {
        let Some(modulus) = rsa_modulus(der) else {
            continue;
        };

        if BigUint::from_bytes_be(&modulus).bits() == 2048 {
            let mut hash = Sha1::new();

            hash.update(der);

            let digest = hash.finalize();
            let mut sha1 = [0u8; 20];

            sha1.copy_from_slice(&digest);
            selected = Some(LeafCertificate {
                der: der.to_vec(),
                sha1,
                modulus,
            });
        }
    }
    selected.ok_or(bad("no RSA-2048 leaf certificate"))
}

pub fn cert_sha1(cert_der: &[u8]) -> Result<[u8; 20]> {
    Ok(select_leaf_cert(cert_der)?.sha1)
}

fn mgf1_sha256(seed: &[u8], length: usize) -> Vec<u8> {
    use sha2::Digest as _;

    let mut output = Vec::with_capacity(length + 32);
    let mut counter = 0u32;

    while output.len() < length {
        let mut hash = Sha256::new();

        hash.update(seed);
        hash.update(counter.to_be_bytes());
        output.extend_from_slice(&hash.finalize());
        counter += 1;
    }

    output.truncate(length);
    output
}

fn rsa_public_encrypt(block: &[u8], modulus: &[u8]) -> Vec<u8> {
    let value = BigUint::from_bytes_be(block);
    let m = BigUint::from_bytes_be(modulus);

    if value >= m {
        return Vec::new();
    }

    let result = value.modpow(&BigUint::from(65537u32), &m).to_bytes_be();
    let mut out = vec![0u8; RSA_KEY_BYTES];
    let start = RSA_KEY_BYTES.saturating_sub(result.len());

    out[start..].copy_from_slice(&result);
    out
}

pub fn rsa_oaep_sha256_encrypt(modulus: &[u8], message: &[u8], seed: &[u8; 32]) -> Result<Vec<u8>> {
    const HASH_LEN: usize = 32;

    let k = RSA_KEY_BYTES;

    if message.len() > k - 2 * HASH_LEN - 2 {
        return Err(bad("OAEP message too long"));
    }

    let label_hash = Sha256::digest(b"");
    let db_len = k - HASH_LEN - 1;
    let mut database = Vec::with_capacity(db_len);

    database.extend_from_slice(&label_hash);

    let ps_len = db_len - HASH_LEN - 1 - message.len();

    database.resize(database.len() + ps_len, 0);
    database.push(1);
    database.extend_from_slice(message);

    debug_assert_eq!(database.len(), db_len);

    let db_mask = mgf1_sha256(seed, db_len);

    for index in 0..db_len {
        database[index] ^= db_mask[index];
    }

    let seed_mask = mgf1_sha256(&database, HASH_LEN);
    let mut masked_seed = [0u8; 32];

    for index in 0..HASH_LEN {
        masked_seed[index] = seed[index] ^ seed_mask[index];
    }

    let mut encoded = Vec::with_capacity(k);

    encoded.push(0);
    encoded.extend_from_slice(&masked_seed);
    encoded.extend_from_slice(&database);

    let cipher = rsa_public_encrypt(&encoded, modulus);

    if cipher.len() != RSA_KEY_BYTES || cipher.iter().all(|b| *b == 0) {
        return Err(bad("RSA encryption failed"));
    }
    Ok(cipher)
}

pub fn wrap_spck(leaf: &LeafCertificate, spck: &[u8], rng: &mut dyn ByteRng) -> Result<Vec<u8>> {
    if spck.len() != 16 {
        return Err(bad("SPCK must be 16 bytes"));
    }

    let seed_bytes = rng.bytes(32);
    let mut seed = [0u8; 32];

    seed.copy_from_slice(&seed_bytes);
    rsa_oaep_sha256_encrypt(&leaf.modulus, spck, &seed)
}

pub fn build_spc(
    tllv_bytes: &[u8],
    cert_der: &[u8],
    spck: &[u8],
    data_iv: &[u8],
    rng: &mut dyn ByteRng,
) -> Result<Vec<u8>> {
    if tllv_bytes.is_empty() || !tllv_bytes.len().is_multiple_of(16) {
        return Err(bad("TLLV length must be a positive multiple of 16"));
    }

    if spck.len() != 16 || data_iv.len() != 16 {
        return Err(bad("SPCK and data IV must be 16 bytes"));
    }

    let leaf = select_leaf_cert(cert_der)?;
    let wrapped_key = wrap_spck(&leaf, spck, rng)?;
    let payload = aes128_cbc_encrypt(spck, data_iv, tllv_bytes);
    let mut header = Vec::with_capacity(SPC_V2_HEADER_LEN);

    header.extend_from_slice(&SPC_V2_VERSION.to_be_bytes());
    header.extend_from_slice(&0u32.to_be_bytes());
    header.extend_from_slice(data_iv);
    header.extend_from_slice(&wrapped_key);
    header.extend_from_slice(&leaf.sha1);
    header.extend_from_slice(&(payload.len() as u32).to_be_bytes());

    debug_assert_eq!(header.len(), SPC_V2_HEADER_LEN);

    header.extend_from_slice(&payload);
    Ok(header)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSpc {
    pub version: u32,
    pub reserved: u32,
    pub data_iv: [u8; 16],
    pub wrapped_key: Vec<u8>,
    pub cert_hash: [u8; 20],
    pub payload: Vec<u8>,
}

pub fn parse_spc(data: &[u8]) -> Result<ParsedSpc> {
    if data.len() < SPC_V2_HEADER_LEN {
        return Err(bad("SPC shorter than header"));
    }

    let version = read_u32_be(data, 0, "SPC shorter than header")?;
    let reserved = read_u32_be(data, 4, "SPC shorter than header")?;
    let data_iv = read_array::<16>(data, 8, "SPC shorter than header")?;
    let wrapped_key = data
        .get(24..280)
        .ok_or(bad("SPC shorter than header"))?
        .to_vec();
    let cert_hash = read_array::<20>(data, 280, "SPC shorter than header")?;
    let payload_len = read_u32_be(data, 300, "SPC shorter than header")? as usize;
    let expected_len = SPC_V2_HEADER_LEN
        .checked_add(payload_len)
        .ok_or(bad("SPC payload length mismatch"))?;

    if payload_len == 0 || !payload_len.is_multiple_of(16) || expected_len != data.len() {
        return Err(bad("SPC payload length mismatch"));
    }

    if version != SPC_V2_VERSION || reserved != 0 {
        return Err(bad("unexpected SPC version"));
    }

    let payload = data
        .get(SPC_V2_HEADER_LEN..)
        .ok_or(bad("SPC shorter than header"))?
        .to_vec();
    let result = ParsedSpc {
        version,
        reserved,
        data_iv,
        wrapped_key,
        cert_hash,
        payload,
    };
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn der_split_and_leaf_selection_on_real_bundle() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/fps_certbundle.der");

        if let Ok(bundle) = std::fs::read(path) {
            let certs = split_der_certificates(&bundle).unwrap();

            assert!(certs.len() >= 2);

            let leaf = select_leaf_cert(&bundle).unwrap();

            assert_eq!(leaf.modulus.len(), 256);
            assert_eq!(
                leaf.sha1
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>(),
                "ff9fd86d95d8e7bd2c78f5a3f224ed27e3c489cd"
            );
            assert_eq!(leaf.der.len(), 1364);
        }
    }

    #[test]
    fn truncated_and_overflowing_spc_and_der_return_errors() {
        assert!(parse_spc(&[0u8; 303]).is_err());

        let mut bad_spc = vec![0u8; 320];

        bad_spc[0..4].copy_from_slice(&SPC_V2_VERSION.to_be_bytes());
        bad_spc[300..304].copy_from_slice(&u32::MAX.to_be_bytes());

        assert!(parse_spc(&bad_spc).is_err());

        assert!(split_der_certificates(&[]).is_err());
        assert!(split_der_certificates(&[0x30, 0x82, 0x10, 0x00, 0x01]).is_err());
    }
}
