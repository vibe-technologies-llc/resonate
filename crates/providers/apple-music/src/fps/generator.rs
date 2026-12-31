use std::time::{SystemTime, UNIX_EPOCH};

use crate::fps::{
    Result, bad, container,
    fields::{build_ext_device_auth_body, sample_default_layout},
    movieid,
    rng::ByteRng,
    session_key::{build_session_key_r1, verify_session_key_r1},
    tables::TAG_ANTI_REPLAY_SEED,
    tllv::{TllvParams, build_tllv_stream, parse_tllv_stream, tag_value},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpcMaterials {
    pub spc: Vec<u8>,
    pub tllv: Vec<u8>,
    pub r2: [u8; 21],
    pub sk: [u8; 16],
    pub hu: [u8; 20],
    pub r1: [u8; 44],
    pub r1_integrity: [u8; 16],
    pub anti_replay_seed: [u8; 16],
    pub spck: [u8; 16],
    pub data_iv: [u8; 16],
    pub movie_id: u64,
    pub now: u64,
}

#[derive(Default)]
pub struct SpcOptions {
    pub now: Option<u64>,
    pub movie_id: Option<u64>,
}

pub fn build_spc(
    cert_der: &[u8],
    key_uri: &str,
    options: &SpcOptions,
    rng: &mut dyn ByteRng,
) -> Result<SpcMaterials> {
    let now = options.now.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    });
    let movie_id = options.movie_id.unwrap_or_else(movieid::generate_movie_id);
    let _ = container::select_leaf_cert(cert_der)?;

    let r2_vec = rng.bytes(21);
    let mut r2 = [0u8; 21];

    r2.copy_from_slice(&r2_vec);

    let sk_vec = rng.bytes(16);
    let hu_vec = rng.bytes(20);
    let r1_vec = rng.bytes(44);
    let iv_vec = rng.bytes(16);
    let integrity_vec = rng.bytes(16);
    let mut sk = [0u8; 16];
    let mut hu = [0u8; 20];
    let mut r1 = [0u8; 44];
    let mut iv = [0u8; 16];
    let mut r1_integrity = [0u8; 16];

    sk.copy_from_slice(&sk_vec);
    hu.copy_from_slice(&hu_vec);
    r1.copy_from_slice(&r1_vec);
    iv.copy_from_slice(&iv_vec);
    r1_integrity.copy_from_slice(&integrity_vec);

    let session_key_r1 = build_session_key_r1(&r2, &sk, &hu, &r1, &iv, &r1_integrity)?;
    let check = verify_session_key_r1(&r2, &session_key_r1, &r1_integrity)?;

    if !check.valid || check.sk != sk || check.r1 != r1 {
        return Err(bad("SessionKeyR1 self-check failed"));
    }

    let spck_vec = rng.bytes(16);
    let data_iv_vec = rng.bytes(16);
    let mut spck = [0u8; 16];
    let mut data_iv = [0u8; 16];

    spck.copy_from_slice(&spck_vec);
    data_iv.copy_from_slice(&data_iv_vec);

    let nonce_vec = rng.bytes(16);
    let tail_vec = rng.bytes(32);

    let ext_body = build_ext_device_auth_body(cert_der, Some(&nonce_vec), Some(&tail_vec), rng)?;

    let layout = sample_default_layout(key_uri.len(), rng);
    let params = TllvParams {
        key_uri,
        movie_id,
        now,
        layout: Some(layout),
        return_request_decoy_count: 5,
        ext_device_auth_body: Some(&ext_body),
        session_key_r1_integrity: Some(&r1_integrity),
        session_key_r1: Some(&session_key_r1),
        r2: Some(&r2),
        include_segment2: true,
    };
    let tllv = build_tllv_stream(&params, rng)?;
    let blocks = parse_tllv_stream(&tllv)?;
    let anti =
        tag_value(&blocks, TAG_ANTI_REPLAY_SEED).ok_or(bad("SPC missing anti-replay seed"))?;

    if anti.len() != 16 {
        return Err(bad("anti-replay seed must be 16 bytes"));
    }

    let mut anti_replay_seed = [0u8; 16];

    anti_replay_seed.copy_from_slice(anti);

    let spc = container::build_spc(&tllv, cert_der, &spck, &data_iv, rng)?;
    let parsed = container::parse_spc(&spc)?;
    let leaf = container::select_leaf_cert(cert_der)?;

    if parsed.cert_hash != leaf.sha1 {
        return Err(bad("SPC certificate hash mismatch"));
    }
    Ok(SpcMaterials {
        spc,
        tllv,
        r2,
        sk,
        hu,
        r1,
        r1_integrity,
        anti_replay_seed,
        spck,
        data_iv,
        movie_id,
        now,
    })
}
