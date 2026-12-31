#![allow(
    clippy::needless_borrow,
    clippy::needless_range_loop,
    clippy::type_complexity
)]

use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};

use crate::auth::{AuthError, adi_tables as d};

const MASK32: u32 = 0xffff_ffff;

fn bad(what: &str) -> AuthError {
    AuthError::Unexpected(200, format!("ADI: {what}"))
}

fn decrypt(key: &[u8], block: &[u8]) -> [u8; 16] {
    let cipher = aes::Aes128::new_from_slice(key).expect("aes");
    let mut buffer = [0u8; 16];

    buffer.copy_from_slice(&block[..16]);
    cipher.decrypt_block((&mut buffer).into());
    buffer
}

fn encrypt(key: &[u8], block: &[u8]) -> [u8; 16] {
    let cipher = aes::Aes128::new_from_slice(key).expect("aes");
    let mut buffer = [0u8; 16];

    buffer.copy_from_slice(&block[..16]);
    cipher.encrypt_block((&mut buffer).into());
    buffer
}

fn linear(columns: &[u8], value: u8) -> u8 {
    let mut result = 0u8;

    for bit in 0..8 {
        if value >> bit & 1 == 1 {
            result ^= columns[bit];
        }
    }
    result
}

fn rotr(value: u32, count: u32) -> u32 {
    value.rotate_right(count)
}

type Words = [u32; 8];

fn arith_round(state: Words, message: u32, constant: u32) -> Words {
    let [a, b, c, dd, e, f, g, h] = state;

    let first = h
        .wrapping_add(rotr(e, 25))
        .wrapping_add(rotr(e, 6) ^ rotr(e, 11))
        .wrapping_add(g.wrapping_mul(2))
        .wrapping_add(e)
        .wrapping_add(f ^ e)
        .wrapping_add(message)
        .wrapping_add(constant);
    let second = c
        .wrapping_sub(a)
        .wrapping_sub(a ^ c)
        .wrapping_add(b.wrapping_mul(2))
        .wrapping_add(rotr(a, 2))
        .wrapping_sub(rotr(a, 13))
        .wrapping_sub(rotr(a, 22));
    [
        first.wrapping_add(second),
        a,
        b,
        c,
        dd.wrapping_add(first),
        e,
        f,
        g,
    ]
}

fn arith_schedule(oldest: u32, fifteen: u32, seven: u32, two: u32) -> u32 {
    let first = rotr(fifteen, 7)
        .wrapping_add(rotr(fifteen, 18))
        .wrapping_sub(fifteen >> 3);
    let second = rotr(two, 17)
        .wrapping_sub(rotr(two, 19))
        .wrapping_sub(two >> 10);
    seven.wrapping_sub(oldest).wrapping_add(first ^ second)
}

fn arith_compress(mut initial: Words, block: &[u8]) -> Words {
    let mut words = [0u32; 64];

    for index in 0..16 {
        words[index] = u32::from_be_bytes([
            block[index * 4],
            block[index * 4 + 1],
            block[index * 4 + 2],
            block[index * 4 + 3],
        ]);
    }

    for index in 16..64 {
        words[index] = arith_schedule(
            words[index - 16],
            words[index - 15],
            words[index - 7],
            words[index - 2],
        );
    }

    let init = initial;
    let mut state = initial;

    for index in 0..64 {
        state = arith_round(state, words[index], d::ARITHMETIC_ROUND_CONSTANTS[index]);
    }

    state[0] = state[0].wrapping_sub(init[0]);
    state[1] = state[1].wrapping_sub(init[1]);
    state[2] = state[2].wrapping_sub(init[2]);
    state[3] = state[3].wrapping_add(init[3]);
    state[4] = state[4].wrapping_sub(init[4]);
    state[5] = state[5].wrapping_add(init[5]);
    state[6] ^= init[6];
    state[7] ^= init[7];
    initial = state;
    initial
}

fn arithmetic_hash(message: &[u8]) -> [u8; 32] {
    let mut state: Words = d::ARITHMETIC_INITIAL_STATE
        .try_into()
        .expect("initial state");
    let complete = message.len() - message.len() % 64;

    for offset in (0..complete).step_by(64) {
        state = arith_compress(state, &message[offset..offset + 64]);
    }

    let mut tail = [0u8; 128];
    let remaining = message.len() - complete;

    tail[..remaining].copy_from_slice(&message[complete..]);
    tail[remaining] = 0x80;

    let padded = if remaining < 56 { 64 } else { 128 };
    let bits = (message.len() as u64) * 8;

    for byte in 0..8 {
        tail[padded - 1 - byte] = (bits >> (byte * 8)) as u8;
    }

    for offset in (0..padded).step_by(64) {
        state = arith_compress(state, &tail[offset..offset + 64]);
    }

    let mut digest = [0u8; 32];

    for index in 0..8 {
        digest[index * 4..index * 4 + 4].copy_from_slice(&state[index].to_be_bytes());
    }
    digest
}

fn expand_digest(digest: &[u8; 32]) -> [u8; 64] {
    let mut out = [0u8; 64];

    for index in 0..64 {
        let left = (5 * index + 7) % 32;
        let right = (5 * index * index + 9) % 32;

        out[index] = digest[left] ^ digest[right].wrapping_add(42);
    }
    out
}

fn counter_message(seed: &[u8], counter: u32) -> [u8; 55] {
    let mut message = [0u8; 55];

    for (index, modulus) in d::COUNTER_MODULI.iter().enumerate() {
        let remainder = counter % modulus;

        message[index * 2] = (remainder >> 8) as u8;
        message[index * 2 + 1] = remainder as u8;
    }

    let mut rolling: u32 = 0x6B53_2D89;

    for index in 0..seed.len() * 3 {
        let destination = (index + 7) % 55;
        let mixed =
            (((rolling ^ 0x1A) & 0xFF) as u8).wrapping_add(seed[(index * 2 + 1) % seed.len()]);

        message[destination] ^= mixed;
        rolling ^= (message[destination] as u32).wrapping_mul(0x5D80_9044);
    }
    message
}

fn otp_mac(material: [&[u8]; 3], device_key: &[u8]) -> [u8; 16] {
    let mut state = [0u8; 16];

    for digest in material {
        for offset in (0..digest.len()).step_by(16) {
            for byte in 0..16 {
                state[byte] ^= digest[offset + byte];
            }

            state = encrypt(device_key, &state);
        }
    }
    state
}

fn recover_key(round_key: &[u8; 16]) -> [u8; 16] {
    let mut current = *round_key;

    for round in (1..=10).rev() {
        let mut previous = [0u8; 16];

        for byte in 4..16 {
            previous[byte] = current[byte] ^ current[byte - 4];
        }

        let transformed = [
            d_round(previous[13], round - 1),
            d::AES_SBOX_PLACEHOLDER[previous[14] as usize],
            d::AES_SBOX_PLACEHOLDER[previous[15] as usize],
            d::AES_SBOX_PLACEHOLDER[previous[12] as usize],
        ];

        for byte in 0..4 {
            previous[byte] = current[byte] ^ transformed[byte];
        }

        current = previous;
    }
    current
}

fn d_round(value: u8, round: usize) -> u8 {
    d::AES_SBOX_PLACEHOLDER[value as usize] ^ d::ROUND_CONSTANTS[round]
}

fn decode_secondary(ciphertext: &[u8]) -> Result<Vec<u8>, AuthError> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
        return Err(bad("secondary length"));
    }

    let maps = [
        d::STORE_SECONDARY_MAP_0,
        d::STORE_SECONDARY_MAP_1,
        d::STORE_SECONDARY_MAP_2,
        d::STORE_SECONDARY_MAP_3,
    ];
    let mut previous: [u8; 16] = d::STORE_SECONDARY_IV.try_into().expect("iv");
    let mut out = vec![0u8; ciphertext.len()];

    for offset in (0..ciphertext.len()).step_by(16) {
        let plaintext = decrypt(d::STORE_SECONDARY_KEY, &ciphertext[offset..offset + 16]);

        for index in 0..16 {
            let value = plaintext[index] ^ previous[index] ^ d::STORE_SECONDARY_WHITENING[index];

            out[offset + (index ^ 3)] = linear(&maps[index % 4], value);
        }

        previous.copy_from_slice(&ciphertext[offset..offset + 16]);
    }
    Ok(out)
}

fn device_key(secondary: &[u8]) -> Result<[u8; 16], AuthError> {
    let decoded = decode_secondary(secondary)?;
    let parameters = &decoded[208..272];
    let mut maps = vec![[0u8; 8]; d::MATRIX_CODECS.len()];

    for (index, (_, basis, columns)) in d::MATRIX_CODECS.iter().enumerate() {
        let mut basis_bytes: [u8; 8] = **basis;

        for (source, row_mask, column_map) in columns.iter() {
            let image = linear(*column_map, parameters[*source as usize]);

            for bit in 0..8 {
                if row_mask & (1 << bit) != 0 {
                    basis_bytes[bit] ^= image;
                }
            }
        }

        if index < maps.len() {
            maps[index] = basis_bytes;
        }
    }

    let mut round_key = [0u8; 16];

    for index in 0..16 {
        let position = 160 + index;
        let encoded = decoded[position]
            ^ decoded[176 + position % 32]
            ^ d::WORD_MASK[index % 4]
            ^ d::ENCODED_KEY_OFFSETS[index];
        let intermediate = linear(&maps[index % 4], encoded);
        let shifted = index ^ 3;

        round_key[shifted] = linear(
            &d::KEY_OUTPUT_MAPS[8 * (index % 4)..8 * (index % 4) + 8],
            intermediate,
        ) ^ d::DECODED_KEY_OFFSETS[index];
    }
    Ok(recover_key(&round_key))
}

fn decrypt_seed(encrypted: &[u8]) -> Result<[u8; 32], AuthError> {
    if encrypted.len() != 32 {
        return Err(bad("seed length"));
    }

    let mut previous: [u8; 16] = d::STATE_SEED_IV.try_into().expect("iv");
    let mut out = [0u8; 32];

    for offset in (0..32).step_by(16) {
        let plaintext = decrypt(d::STATE_SEED_KEY, &encrypted[offset..offset + 16]);

        for index in 0..16 {
            out[offset + index] = plaintext[index] ^ previous[index];
        }

        previous.copy_from_slice(&encrypted[offset..offset + 16]);
    }
    Ok(out)
}

fn android_device_key(state: &[u8]) -> Result<[u8; 16], AuthError> {
    if state.len() != 384 {
        return Err(bad("android384 state expected"));
    }

    let parameters = d::ANDROID_SECONDARY_CIPHER;
    let mut previous: [u8; 16] = parameters[16..32].try_into().expect("iv");
    let mut decoded = vec![0u8; 384];

    for offset in (0..384).step_by(16) {
        let plaintext = decrypt(&parameters[..16], &state[offset..offset + 16]);

        for index in 0..16 {
            let value = plaintext[index] ^ previous[index] ^ parameters[32 + index];
            let columns = &parameters[48 + 8 * (index % 4)..48 + 8 * (index % 4) + 8];

            decoded[offset + index] = linear(columns, value);
        }

        previous.copy_from_slice(&state[offset..offset + 16]);
    }

    let mut value: Vec<u8> = decoded.iter().map(|b| b ^ 0x46).collect();

    let mut feedback = value[378]
        .wrapping_add(value[286])
        .wrapping_add(value[106])
        .wrapping_add(value[93]);

    value[74] = value[74].wrapping_sub(feedback);

    for destination in d::ANDROID_MIXING_POSITIONS {
        let at = *destination as usize;
        let current = value[at];
        let mixed = match feedback & 3 {
            0 => current.wrapping_add(feedback),
            1 => current.wrapping_sub(feedback),
            2 => current ^ feedback,
            _ => current,
        };

        value[at] = mixed;
        feedback = (feedback ^ mixed).wrapping_add(0x1B);
    }

    for byte in value.iter_mut() {
        *byte ^= 0x46;
    }

    let mut round_key = [0u8; 16];
    let stride = d::ANDROID_KEY_SOURCES.len() / 16;

    for index in 0..16 {
        let sources = &d::ANDROID_KEY_SOURCES[stride * index..stride * index + 3];

        round_key[index] = d::ANDROID_KEY_OFFSETS[index]
            ^ value[sources[0] as usize]
            ^ linear(
                &d::ANDROID_KEY_MAP,
                value[sources[1] as usize] ^ value[sources[2] as usize],
            );
    }
    Ok(recover_key(&round_key))
}

fn windows_device_key(state: &[u8]) -> Result<[u8; 16], AuthError> {
    use crate::auth::adi_windows_tables as w;

    if state.len() != 208 {
        return Err(bad("windows208 state expected"));
    }

    let maps = [
        w::WINDOWS_SECONDARY_MAP_0,
        w::WINDOWS_SECONDARY_MAP_1,
        w::WINDOWS_SECONDARY_MAP_2,
        w::WINDOWS_SECONDARY_MAP_3,
    ];
    let mut previous: [u8; 16] = w::WINDOWS_SECONDARY_IV.try_into().expect("iv");
    let mut decoded = vec![0u8; 208];

    for offset in (0..208).step_by(16) {
        let plaintext = decrypt(w::WINDOWS_SECONDARY_KEY, &state[offset..offset + 16]);

        for index in 0..16 {
            let value = plaintext[index] ^ previous[index] ^ w::WINDOWS_SECONDARY_WHITENING[index];

            decoded[offset + index] = linear(&maps[index % 4], value);
        }

        previous.copy_from_slice(&state[offset..offset + 16]);
    }

    let mut value: Vec<u8> = decoded.iter().map(|b| b ^ 5).collect();

    let mut feedback = value[207]
        .wrapping_add(value[147])
        .wrapping_add(value[8])
        .wrapping_add(value[123]);

    value[31] = value[31].wrapping_sub(feedback);

    for destination in w::WINDOWS_MIX_POSITIONS {
        let at = *destination as usize;
        let current = value[at];
        let mixed = match feedback & 7 {
            3 => current.wrapping_sub(feedback),
            5 => current.wrapping_add(feedback),
            6 | 7 => current ^ feedback,
            _ => current,
        };

        value[at] = mixed;
        feedback = (feedback ^ mixed).wrapping_add(0x6E);
    }

    for byte in value.iter_mut() {
        *byte ^= 5;
    }

    let mut round_key = [0u8; 16];

    for index in 0..16 {
        let sources = w::WINDOWS_MIXED_SOURCES[index];
        let mapped = value[sources[1] as usize] ^ value[sources[2] as usize];

        round_key[index] = w::WINDOWS_MIXED_OFFSETS[index]
            ^ value[sources[0] as usize]
            ^ linear(&w::WINDOWS_MIXED_MAP, mapped);
    }
    Ok(recover_key(&round_key))
}

fn windows_hash_round(state: [u32; 8], message: u32, constant: u32) -> [u32; 8] {
    let [a, b, c, dd, e, f, g, h] = state;
    let sigma_a = rotr(a, 2)
        .wrapping_add(rotr(a, 13))
        .wrapping_sub(rotr(a, 22));

    let mixed_abc = (a ^ b).wrapping_sub(a ^ c).wrapping_sub(b).wrapping_sub(c);
    let sigma_e = rotr(e, 6).wrapping_sub(rotr(e, 11)) ^ rotr(e, 25);
    let mixed_efg = ((f.wrapping_add(e)) ^ e ^ g).wrapping_add(g);

    let first = (h
        .wrapping_add(sigma_e)
        .wrapping_sub(mixed_efg)
        .wrapping_add(constant))
        ^ message;
    let second = sigma_a ^ mixed_abc;
    [
        first.wrapping_add(second),
        a,
        b,
        c,
        dd.wrapping_add(first),
        e,
        f,
        g,
    ]
}

fn windows_hash_schedule(oldest: u32, fifteen: u32, seven: u32, two: u32) -> u32 {
    let first = rotr(fifteen, 7)
        .wrapping_sub(rotr(fifteen, 18))
        .wrapping_sub(fifteen >> 3);
    let second = (rotr(two, 17) ^ rotr(two, 19)).wrapping_add(two >> 10);
    first.wrapping_sub(second).wrapping_sub(seven) ^ oldest
}

fn windows_hash_compress(initial: [u32; 8], block: &[u8]) -> [u32; 8] {
    use crate::auth::adi_windows_tables as w;

    let mut words = [0u32; 64];

    for index in 0..16 {
        words[index] = u32::from_be_bytes([
            block[index * 4],
            block[index * 4 + 1],
            block[index * 4 + 2],
            block[index * 4 + 3],
        ]);
    }

    for index in 16..64 {
        words[index] = windows_hash_schedule(
            words[index - 16],
            words[index - 15],
            words[index - 7],
            words[index - 2],
        );
    }

    let mut state = initial;

    for index in 0..64 {
        state = windows_hash_round(state, words[index], w::WINDOWS_HASH_ROUND_CONSTANTS[index]);
    }

    state[0] = state[0].wrapping_sub(initial[0]);
    state[1] = state[1].wrapping_add(initial[1]);
    state[2] ^= initial[2];
    state[3] ^= initial[3];
    state[4] = state[4].wrapping_sub(initial[4]);
    state[5] = state[5].wrapping_sub(initial[5]);
    state[6] = state[6].wrapping_sub(initial[6]);
    state[7] = state[7].wrapping_add(initial[7]);
    state
}

fn windows_hash(message: &[u8]) -> [u8; 32] {
    use crate::auth::adi_windows_tables as w;

    let mut state: [u32; 8] = w::WINDOWS_HASH_INITIAL.try_into().expect("initial");
    let complete = message.len() - message.len() % 64;

    for offset in (0..complete).step_by(64) {
        state = windows_hash_compress(state, &message[offset..offset + 64]);
    }

    let remaining = message.len() - complete;
    let padded = if remaining < 56 { 64 } else { 128 };
    let mut tail = vec![0u8; padded];

    tail[..remaining].copy_from_slice(&message[complete..]);
    tail[remaining] = 0x80;

    let bits = (message.len() as u64) * 8;

    tail[padded - 8..].copy_from_slice(&bits.to_be_bytes());

    for offset in (0..padded).step_by(64) {
        state = windows_hash_compress(state, &tail[offset..offset + 64]);
    }

    let mut digest = [0u8; 32];

    for index in 0..8 {
        digest[index * 4..index * 4 + 4].copy_from_slice(&state[index].to_be_bytes());
    }
    digest
}

fn windows_otp(seed: &[u8; 32], counter: u32, key: &[u8]) -> [u8; 16] {
    let seed_hash = windows_hash(seed);
    let second = windows_hash(&expand_digest(&seed_hash));
    let third = windows_hash(&counter_message(seed, counter));
    otp_mac([&seed_hash, &second, &third], key)
}

#[derive(Clone, Debug)]
pub struct State {
    pub profile_data: Vec<u8>,
    pub secondary: Vec<u8>,
    pub encrypted_seed: Vec<u8>,
    pub routing_info: Option<String>,
    pub local_user_hash: Option<String>,
    pub device_id: Option<String>,

    pub guid: Option<String>,
    pub user_agent: Option<String>,
}

pub fn otp_header(state: &State, seconds: u64) -> Result<String, AuthError> {
    let (key, grandslam, platform) = if state.secondary.len() == 272 {
        (device_key(&state.secondary)?, false, 1u8)
    } else if state.secondary.len() == 384 {
        (android_device_key(&state.secondary)?, true, 4u8)
    } else if state.secondary.len() == 208 {
        (windows_device_key(&state.secondary)?, true, 2u8)
    } else {
        return Err(bad("unsupported state size"));
    };
    let seed = decrypt_seed(&state.encrypted_seed)?;
    let counter = ((seconds / 30) & u64::from(MASK32)) as u32;
    let seed_hash = arithmetic_hash(&seed);
    let expanded = expand_digest(&seed_hash);
    let second = arithmetic_hash(&expanded);

    let third = arithmetic_hash(&counter_message(&seed, counter));
    let material = [seed_hash.as_slice(), second.as_slice(), third.as_slice()];
    let payload = if state.secondary.len() == 208 {
        windows_otp(&seed, counter, &key)
    } else {
        otp_mac(material, &key)
    };
    let mut envelope = vec![0u8, 0, 0, if grandslam { 5 } else { 4 }, 0, 0, 0, 16];

    envelope.extend_from_slice(&payload);

    if grandslam {
        envelope.extend_from_slice(&[0, 0, 0, platform]);
    }

    use base64::Engine as _;
    Ok(base64::engine::general_purpose::STANDARD.encode(&envelope))
}

pub fn machine_header(state: &State) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(&state.profile_data)
}

impl State {
    pub fn from_json(text: &str) -> Result<Self, AuthError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| AuthError::Unexpected(200, e.to_string()))?;
        let state = value
            .get("state")
            .ok_or_else(|| bad("device.json without state"))?;
        let hex = |key: &str| -> Result<Vec<u8>, AuthError> {
            let raw = state
                .get(key)
                .and_then(|v| v.as_str())
                .ok_or_else(|| bad("missing field"))?;
            (0..raw.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).map_err(|_| bad("hex")))
                .collect()
        };
        let text_of = |object: &serde_json::Value, key: &str| -> Option<String> {
            object
                .get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        };
        Ok(Self {
            profile_data: hex("profile_data")?,
            secondary: hex("secondary")?,
            encrypted_seed: hex("encrypted_seed")?,
            routing_info: text_of(&value, "routing_info"),
            local_user_hash: text_of(&value, "local_user_hash"),
            device_id: text_of(&value, "device_id"),
            guid: text_of(&value, "guid"),
            user_agent: text_of(&value, "user_agent"),
        })
    }
}
