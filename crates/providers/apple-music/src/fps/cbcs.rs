use crate::fps::{Result, bad, crypto::aes128_cbc_block_decrypt};

const BLOCK: usize = 16;

pub fn decrypt_subsamples(
    sample: &[u8],
    key: &[u8; 16],
    iv: &[u8],
    subsamples: &[(usize, usize)],
    crypt_blocks: u8,
    skip_blocks: u8,
) -> Result<Vec<u8>> {
    if iv.len() != 8 && iv.len() != 16 {
        return Err(bad("sample IV must be 8 or 16 bytes"));
    }

    if key.len() != 16 {
        return Err(bad("content key must be 16 bytes"));
    }

    let full_iv = if iv.len() == 8 {
        let mut out = [0u8; 16];

        out[..8].copy_from_slice(iv);
        out
    } else {
        let mut out = [0u8; 16];

        out.copy_from_slice(iv);
        out
    };

    let owned;
    let ranges: &[(usize, usize)] = if subsamples.is_empty() {
        owned = [(0usize, sample.len())];
        &owned
    } else {
        subsamples
    };

    if crypt_blocks == 0 && skip_blocks == 0 && ranges.len() > 1 {
        let mut encrypted = Vec::new();
        let mut positions: Vec<(usize, usize)> = Vec::new();
        let mut cursor = 0usize;

        for &(clear, encrypted_len) in ranges {
            cursor += clear;

            if cursor + encrypted_len > sample.len() {
                return Err(bad("subsample range exceeds sample"));
            }

            positions.push((cursor, encrypted_len));
            encrypted.extend_from_slice(&sample[cursor..cursor + encrypted_len]);
            cursor += encrypted_len;
        }

        let aligned = encrypted.len() / BLOCK * BLOCK;

        if aligned > 0 {
            let decrypted = cbc_decrypt(key, &full_iv, &encrypted[..aligned]);

            encrypted[..aligned].copy_from_slice(&decrypted);
        }

        let mut out = sample.to_vec();
        let mut offset = 0usize;

        for (start, size) in positions {
            out[start..start + size].copy_from_slice(&encrypted[offset..offset + size]);
            offset += size;
        }

        return Ok(out);
    }

    let mut out = Vec::with_capacity(sample.len());
    let mut cursor = 0usize;

    for &(clear, encrypted_len) in ranges {
        let clear_end = (cursor + clear).min(sample.len());

        out.extend_from_slice(&sample[cursor..clear_end]);
        cursor = clear_end;

        let end = (cursor + encrypted_len).min(sample.len());
        let region = &sample[cursor..end];

        out.extend_from_slice(&decrypt_region(
            region,
            key,
            &full_iv,
            crypt_blocks,
            skip_blocks,
        )?);
        cursor = end;
    }

    if cursor < sample.len() {
        out.extend_from_slice(&sample[cursor..]);
    }
    Ok(out)
}

fn decrypt_region(
    region: &[u8],
    key: &[u8; 16],
    iv: &[u8; 16],
    crypt_blocks: u8,
    skip_blocks: u8,
) -> Result<Vec<u8>> {
    if crypt_blocks == 0 || skip_blocks == 0 {
        let aligned = region.len() / BLOCK * BLOCK;
        let mut out = Vec::with_capacity(region.len());

        if aligned > 0 {
            out.extend_from_slice(&cbc_decrypt(key, iv, &region[..aligned]));
        }

        out.extend_from_slice(&region[aligned..]);
        return Ok(out);
    }

    let crypt_len = usize::from(crypt_blocks) * BLOCK;
    let pattern = crypt_len + usize::from(skip_blocks) * BLOCK;
    let mut out = Vec::with_capacity(region.len());
    let mut chain_iv = *iv;
    let mut index = 0usize;

    while index < region.len() {
        let crypt_end = (index + crypt_len).min(region.len());
        let crypted = &region[index..crypt_end];
        let aligned = crypted.len() / BLOCK * BLOCK;

        if aligned > 0 {
            let decrypted = cbc_decrypt(key, &chain_iv, &crypted[..aligned]);

            out.extend_from_slice(&decrypted);
            chain_iv.copy_from_slice(&crypted[aligned - BLOCK..aligned]);
        }

        out.extend_from_slice(&crypted[aligned..]);

        let plain_end = (index + pattern).min(region.len());

        out.extend_from_slice(&region[crypt_end..plain_end]);
        index += pattern;
    }
    Ok(out)
}

fn cbc_decrypt(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut previous = *iv;

    for chunk in data.as_chunks::<BLOCK>().0 {
        let block: [u8; 16] = *chunk;
        let plain = aes128_cbc_block_decrypt(key, &previous, &block);

        out.extend_from_slice(&plain);
        previous = block;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fps::crypto::aes128_cbc_encrypt;

    #[test]
    fn round_trips_through_cbc() {
        let key = [7u8; 16];
        let iv = [3u8; 16];
        let plain: Vec<u8> = (0u8..64).collect();

        let cipher = aes128_cbc_encrypt(&key, &iv, &plain);
        let decrypted = decrypt_subsamples(&cipher, &key, &iv, &[], 0, 0).unwrap();

        assert_eq!(decrypted, plain);
    }

    #[test]
    fn leaves_clear_prefix_untouched() {
        let key = [1u8; 16];
        let iv = [2u8; 16];
        let clear = vec![0xAAu8; 7];
        let plain: Vec<u8> = (0u8..48).collect();

        let cipher = aes128_cbc_encrypt(&key, &iv, &plain);
        let mut sample = clear.clone();

        sample.extend_from_slice(&cipher);

        let decrypted = decrypt_subsamples(&sample, &key, &iv, &[(7, 48)], 0, 0).unwrap();

        assert_eq!(&decrypted[..7], &clear[..]);
        assert_eq!(&decrypted[7..], &plain[..]);
    }
}
