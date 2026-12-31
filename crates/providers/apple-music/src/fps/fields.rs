use crate::fps::{
    Result,
    container::select_leaf_cert,
    crypto::aes128_cbc_encrypt,
    rng::ByteRng,
    tables::{ALL_SEMANTIC_TAGS, EXT_AUTH_CONST8, IV_EXT, K_EXT},
    tllv::{PaddingBlockSpec, StreamLayout},
};

pub fn build_ext_device_auth_body(
    cert_der: &[u8],
    nonce16: Option<&[u8]>,
    tail32: Option<&[u8]>,
    rng: &mut dyn ByteRng,
) -> Result<[u8; 80]> {
    let leaf = select_leaf_cert(cert_der)?;
    let nonce = match nonce16 {
        Some(value) => value.to_vec(),
        None => rng.bytes(16),
    };
    let tail = match tail32 {
        Some(value) => value.to_vec(),
        None => rng.bytes(32),
    };

    if nonce.len() != 16 || tail.len() != 32 {
        return Err(crate::fps::bad("ExtDeviceAuth nonce/tail length"));
    }

    let mut plaintext = Vec::with_capacity(80);

    plaintext.extend_from_slice(&nonce);
    plaintext.extend_from_slice(EXT_AUTH_CONST8);
    plaintext.extend_from_slice(&leaf.sha1);
    plaintext.extend_from_slice(&32u32.to_be_bytes());
    plaintext.extend_from_slice(&tail);

    let cipher = aes128_cbc_encrypt(K_EXT, IV_EXT, &plaintext);
    let mut out = [0u8; 80];

    out.copy_from_slice(&cipher);
    Ok(out)
}

pub fn sample_semantic_pad_len(vlen: usize, rng: &mut dyn ByteRng) -> usize {
    let extra_blocks = usize::from(rng.bytes(1)[0]) % 12;
    let base_pad = 16 - (vlen % 16);
    base_pad + 16 * extra_blocks
}

pub fn sample_gap_decoys(rng: &mut dyn ByteRng) -> Vec<(usize, usize)> {
    let budget_blocks = usize::from(rng.bytes(1)[0]) % 25;

    if budget_blocks < 2 {
        return Vec::new();
    }

    let rem = usize::from(rng.bytes(1)[0]) % 16;
    let mut rem_blocks = budget_blocks;
    let mut out = Vec::new();

    while rem_blocks >= 2 {
        let max_body = rem_blocks - 1;
        let total_blocks = if rem_blocks <= 3 {
            max_body
        } else {
            let r = usize::from(rng.bytes(1)[0]);
            let mut k = 1 + (r % max_body);

            if rem_blocks - (1 + k) == 1 {
                k = max_body;
            }
            k
        };
        let vlen_blocks = usize::from(rng.bytes(1)[0]) % total_blocks;
        let total = total_blocks * 16;
        let vlen = vlen_blocks * 16 + rem;

        out.push((total, vlen));
        rem_blocks -= 1 + total_blocks;
    }
    out
}

pub fn sample_default_layout(key_uri_len: usize, rng: &mut dyn ByteRng) -> StreamLayout {
    let sem_vlens = [
        20usize,
        16,
        key_uri_len,
        8,
        4,
        4,
        16,
        88,
        64,
        8,
        8,
        16,
        8,
        40,
        16,
        16,
        16,
        112,
        21,
    ];
    let mut semantic_totals = std::collections::HashMap::new();
    let mut gaps_before: Vec<Vec<PaddingBlockSpec>> = vec![Vec::new()];
    let mut pads_before_rr = 0usize;
    let mut tail_gap: Vec<PaddingBlockSpec> = Vec::new();

    for (sem_idx, (tag, vl)) in ALL_SEMANTIC_TAGS.iter().copied().zip(sem_vlens).enumerate() {
        let pad_len = sample_semantic_pad_len(vl, rng);

        semantic_totals.insert(tag, vl + pad_len);

        let mut gap_pads = sample_gap_decoys(rng);

        if sem_idx == 7 {
            while pads_before_rr + gap_pads.len() < 5 {
                let extra = sample_gap_decoys(rng);
                if extra.is_empty() {
                    gap_pads.push((32, usize::from(rng.bytes(1)[0]) % 16));
                } else {
                    gap_pads.extend(extra);
                }
            }
        }

        let specs: Vec<PaddingBlockSpec> = gap_pads
            .into_iter()
            .map(|(total, vlen)| PaddingBlockSpec {
                total,
                vlen,
                tag: None,
            })
            .collect();

        if sem_idx < 18 {
            gaps_before.push(specs);
        } else {
            tail_gap = specs;
        }

        if sem_idx < 8 {
            pads_before_rr += gaps_before.last().map(Vec::len).unwrap_or(0);
        }
    }

    StreamLayout {
        semantic_totals,
        gaps_before,
        tail_gap,
        return_request_decoy_count: 5,
        include_segment2: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fps::rng::FixedRng;

    #[test]
    fn layout_has_eighteen_inter_gaps_and_a_tail() {
        let mut rng = FixedRng { fill: 0xAA };

        let layout = sample_default_layout(31, &mut rng);

        assert_eq!(layout.gaps_before.len(), 19);
        assert_eq!(layout.semantic_totals.len(), 19);
        assert!(layout.gaps_before.iter().all(|gap| {
            gap.iter()
                .all(|spec| spec.total % 16 == 0 && spec.vlen <= spec.total)
        }));
    }

    #[test]
    fn ext_device_auth_body_is_80_bytes() {
        let cert = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/fps_certbundle.der"
        ));

        if let Ok(cert) = cert {
            let nonce: Vec<u8> = (0u8..16).collect();
            let tail: Vec<u8> = (32u8..64).collect();
            let mut rng = FixedRng { fill: 0x11 };

            let body =
                build_ext_device_auth_body(&cert, Some(&nonce), Some(&tail), &mut rng).unwrap();

            assert_eq!(body.len(), 80);
            assert_eq!(
                body.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                "e92c2ed8770c3303ccd8a474b1bf1d54f740360de8527b8f87e3200b094242da0bf38def83ea6929234b9de6085e0e9065823f872f82abe9c7d50eeb2a1610a7d028759c811a614e011f16939c9b71dc"
            );
        }
    }
}
