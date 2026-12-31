use aes::{
    Aes128,
    cipher::{BlockDecrypt, BlockEncrypt, KeyInit},
};
use rand::RngCore as _;
use sha1::Sha1;
use sha2::{Digest as _, Sha256};

use crate::auth::{
    AuthError,
    adi_provisioning_adjust::{adjust_hardware_mixer, adjust_hardware_seed},
    adi_provisioning_tables::{END_DATA, REQUEST_DATA},
};

pub(crate) const PROFILE_STORE: u64 = u64::MAX;
pub(crate) const PROFILE_GRANDSLAM: u64 = u64::MAX - 1;

pub(crate) const STATE_SIZE: usize = 384;

fn err(message: impl Into<String>) -> AuthError {
    AuthError::Unexpected(200, format!("ADI provisioning: {}", message.into()))
}

fn aes_encrypt_block(key: &[u8; 16], block: &[u8; 16]) -> [u8; 16] {
    let cipher = Aes128::new_from_slice(key).expect("AES-128 key");
    let mut out = *block;

    cipher.encrypt_block((&mut out).into());
    out
}

fn aes_decrypt_block(key: &[u8; 16], block: &[u8; 16]) -> [u8; 16] {
    let cipher = Aes128::new_from_slice(key).expect("AES-128 key");
    let mut out = *block;

    cipher.decrypt_block((&mut out).into());
    out
}

fn word_at(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut difference = 0u8;

    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

fn sha1_digest20(data: &[u8]) -> [u8; 20] {
    let mut hasher = Sha1::new();

    hasher.update(data);
    hasher.finalize().into()
}

struct Reader<'a> {
    data: &'a [u8],
    cursor: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, cursor: 0 }
    }

    fn byte(&mut self) -> Result<u8, AuthError> {
        if self.cursor >= self.data.len() {
            return Err(err("truncated algorithm parameters"));
        }

        let value = self.data[self.cursor];

        self.cursor += 1;
        Ok(value)
    }

    fn read(&mut self, size: usize) -> Result<&'a [u8], AuthError> {
        if size > self.data.len() - self.cursor {
            return Err(err("truncated algorithm parameters"));
        }

        let value = &self.data[self.cursor..self.cursor + size];

        self.cursor += size;
        Ok(value)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], AuthError> {
        let bytes = self.read(N)?;
        Ok(bytes.try_into().expect("slice length"))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SpimParameters {
    pub(crate) key: [u8; 16],
    pub(crate) iv: [u8; 16],
}

#[derive(Clone, Debug)]
pub(crate) struct MatrixColumn {
    pub(crate) source_byte: u8,
    pub(crate) row_mask: u8,
    pub(crate) column_map: [u8; 8],
}

#[derive(Clone, Debug)]
pub(crate) struct MatrixCodec {
    pub(crate) basis_offset: [u8; 8],
    pub(crate) columns: Vec<MatrixColumn>,
}

#[derive(Clone, Debug)]
pub(crate) struct ResponseKeyParameters {
    pub(crate) input_matrix_codecs: Vec<MatrixCodec>,
    pub(crate) encoded_key_maps: Vec<[u8; 8]>,
    pub(crate) decoded_key_maps: Vec<[u8; 8]>,
    pub(crate) round_key_masks: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(crate) struct SelectorParameters {
    pub(crate) key: [u8; 16],
    pub(crate) iv: [u8; 16],
    pub(crate) input_mask: [u8; 16],
}

#[derive(Clone, Debug)]
pub(crate) struct StartParameters {
    pub(crate) selector: SelectorParameters,
    pub(crate) hardware: Vec<u8>,
    pub(crate) spim: SpimParameters,
    pub(crate) response_key: ResponseKeyParameters,
    pub(crate) hash_suffix: [u8; 24],
    pub(crate) digest_key: [u8; 16],
}

#[derive(Clone, Debug)]
pub(crate) struct EndPacketParametersFull {
    pub(crate) spim: SpimParameters,
    pub(crate) response_key: ResponseKeyParameters,
    pub(crate) key_derivation_key: [u8; 16],
    pub(crate) authentication_key: [u8; 16],
}

fn read_response_key(reader: &mut Reader<'_>) -> Result<ResponseKeyParameters, AuthError> {
    let mut codecs = Vec::with_capacity(4);

    for _ in 0..4 {
        let _offset = reader.byte()?;
        let basis_offset = reader.array::<8>()?;
        let mut columns = Vec::with_capacity(8);

        for _ in 0..8 {
            columns.push(MatrixColumn {
                source_byte: reader.byte()?,
                row_mask: reader.byte()?,
                column_map: reader.array::<8>()?,
            });
        }

        codecs.push(MatrixCodec {
            basis_offset,
            columns,
        });
    }

    let mut encoded_key_maps = Vec::with_capacity(4);

    for _ in 0..4 {
        encoded_key_maps.push(reader.array::<8>()?);
    }

    let mut decoded_key_maps = Vec::with_capacity(4);

    for _ in 0..4 {
        decoded_key_maps.push(reader.array::<8>()?);
    }

    let round_key_masks = reader.read(176)?.to_vec();
    Ok(ResponseKeyParameters {
        input_matrix_codecs: codecs,
        encoded_key_maps,
        decoded_key_maps,
        round_key_masks,
    })
}

pub(crate) fn parse_start_parameters() -> Result<StartParameters, AuthError> {
    let mut reader = Reader::new(REQUEST_DATA);

    let selector = SelectorParameters {
        key: reader.array::<16>()?,
        iv: reader.array::<16>()?,
        input_mask: reader.array::<16>()?,
    };
    let hardware = reader.read(272)?.to_vec();
    let spim = SpimParameters {
        key: reader.array::<16>()?,
        iv: reader.array::<16>()?,
    };
    let response_key = read_response_key(&mut reader)?;
    let hash_suffix = reader.array::<24>()?;
    let digest_key = reader.array::<16>()?;

    if reader.cursor != 988 {
        return Err(err("request parameters do not match the documented layout"));
    }
    Ok(StartParameters {
        selector,
        hardware,
        spim,
        response_key,
        hash_suffix,
        digest_key,
    })
}

pub(crate) fn parse_selector_source() -> Result<([u8; 16], [u8; 16]), AuthError> {
    if REQUEST_DATA.len() != 1020 {
        return Err(err("request_data must be 1020 bytes"));
    }

    let mut key = [0u8; 16];
    let mut iv = [0u8; 16];

    key.copy_from_slice(&REQUEST_DATA[988..1004]);
    iv.copy_from_slice(&REQUEST_DATA[1004..1020]);
    Ok((key, iv))
}

pub(crate) fn parse_end_parameters() -> Result<EndPacketParametersFull, AuthError> {
    let mut reader = Reader::new(END_DATA);

    let spim = SpimParameters {
        key: reader.array::<16>()?,
        iv: reader.array::<16>()?,
    };
    let response_key = read_response_key(&mut reader)?;
    let key_derivation_key = reader.array::<16>()?;
    let authentication_key = reader.array::<16>()?;

    if reader.cursor != END_DATA.len() {
        return Err(err("end parameters have unread bytes"));
    }
    Ok(EndPacketParametersFull {
        spim,
        response_key,
        key_derivation_key,
        authentication_key,
    })
}

fn apply_linear(basis: &[u8; 8], value: u8) -> u8 {
    let mut result = 0u8;

    for (bit, column) in basis.iter().enumerate() {
        if (value >> bit) & 1 != 0 {
            result ^= *column;
        }
    }
    result
}

fn invert_provisioning_byte_map(basis: &[u8; 8]) -> Result<[u8; 8], AuthError> {
    let mut rows = [0u16; 8];

    for (row, slot) in rows.iter_mut().enumerate() {
        let mut value = 1u16 << (8 + row);

        for (column, byte) in basis.iter().enumerate() {
            if byte & (1 << row) != 0 {
                value |= 1u16 << column;
            }
        }

        *slot = value;
    }

    for column in 0..8 {
        let mut pivot = column;

        while pivot < 8 && rows[pivot] & (1 << column) == 0 {
            pivot += 1;
        }

        if pivot == 8 {
            return Err(err("the linear map is singular"));
        }

        rows.swap(column, pivot);

        for row in 0..8 {
            if row != column && rows[row] & (1 << column) != 0 {
                rows[row] ^= rows[column];
            }
        }
    }

    let mut inverse = [0u8; 8];

    for (column, slot) in inverse.iter_mut().enumerate() {
        for (row, value) in rows.iter().enumerate() {
            if value & (1 << (8 + column)) != 0 {
                *slot |= 1 << row;
            }
        }
    }
    Ok(inverse)
}

fn decode_response_input_matrices(
    encoded: &[u8],
    parameters: &ResponseKeyParameters,
) -> Result<Vec<[u8; 8]>, AuthError> {
    if encoded.len() != 64 {
        return Err(err("expected a 64-byte matrix block"));
    }

    let mut result = Vec::with_capacity(parameters.input_matrix_codecs.len());

    for codec in &parameters.input_matrix_codecs {
        let mut basis = codec.basis_offset;

        for column in &codec.columns {
            if usize::from(column.source_byte) >= encoded.len() {
                return Err(err("SPIM matrix codec has an invalid source byte"));
            }

            let image = apply_linear(&column.column_map, encoded[usize::from(column.source_byte)]);

            for (bit, slot) in basis.iter_mut().enumerate() {
                if column.row_mask & (1 << bit) != 0 {
                    *slot ^= image;
                }
            }
        }

        result.push(basis);
    }
    Ok(result)
}

fn expand_aes128_key(key: &[u8; 16]) -> Vec<[u8; 16]> {
    let mut schedule = Vec::with_capacity(11);

    schedule.push(*key);

    for round in 0..10 {
        let previous = *schedule.last().expect("key schedule");
        let sbox = &crate::auth::adi_tables::AES_SBOX_PLACEHOLDER;

        let transformed = [
            sbox[usize::from(previous[13])] ^ crate::auth::adi_tables::ROUND_CONSTANTS[round],
            sbox[usize::from(previous[14])],
            sbox[usize::from(previous[15])],
            sbox[usize::from(previous[12])],
        ];
        let mut current = [0u8; 16];

        for index in 0..16 {
            let word = if index < 4 {
                transformed[index]
            } else {
                current[index - 4]
            };

            current[index] = previous[index] ^ word;
        }

        schedule.push(current);
    }
    schedule
}

fn decode_response_round_keys(
    material: &[u8],
    parameters: &ResponseKeyParameters,
) -> Result<Vec<[u8; 16]>, AuthError> {
    if material.len() != 240 {
        return Err(err("expected 240 bytes of SPIM response material"));
    }

    let matrices = decode_response_input_matrices(&material[176..240], parameters)?;
    let mut inverses = Vec::with_capacity(matrices.len());

    for matrix in &matrices {
        inverses.push(invert_provisioning_byte_map(matrix)?);
    }

    let mut schedule: Vec<[u8; 16]> = vec![[0u8; 16]; 11];

    for position in 0..parameters.round_key_masks.len() {
        let row = position % 4;
        let encoded = apply_linear(&parameters.encoded_key_maps[row], material[position])
            ^ parameters.round_key_masks[position];

        let decoded = apply_linear(&inverses[row], encoded);

        schedule[position / 16][position % 16] =
            apply_linear(&parameters.decoded_key_maps[row], decoded);
    }

    if schedule != expand_aes128_key(&schedule[0]) {
        return Err(err(
            "SPIM response round keys do not form an AES-128 schedule",
        ));
    }
    Ok(schedule)
}

fn decode_response_key(
    material: &[u8],
    parameters: &ResponseKeyParameters,
) -> Result<[u8; 16], AuthError> {
    Ok(decode_response_round_keys(material, parameters)?[0])
}

fn decode_spim_material(
    ciphertext: &[u8],
    parameters: &SpimParameters,
) -> Result<Vec<u8>, AuthError> {
    if ciphertext.len() != 240 {
        return Err(err("expected 240 SPIM ciphertext bytes"));
    }

    let mut previous = parameters.iv;
    let mut out = vec![0u8; 240];

    for offset in (0..240).step_by(16) {
        let mut block = [0u8; 16];

        block.copy_from_slice(&ciphertext[offset..offset + 16]);

        let plaintext = aes_decrypt_block(&parameters.key, &block);

        for index in 0..16 {
            out[offset + index] = plaintext[index] ^ previous[index];
        }

        previous = block;
    }
    Ok(out)
}

fn derive_end_payload_key(
    spim_ciphertext: &[u8],
    trust_key: &[u8; 16],
    parameters: &EndPacketParametersFull,
) -> Result<[u8; 16], AuthError> {
    let material = decode_spim_material(spim_ciphertext, &parameters.spim)?;
    let response_key = decode_response_key(&material, &parameters.response_key)?;
    let intermediate = aes_encrypt_block(&response_key, trust_key);
    Ok(aes_encrypt_block(
        &parameters.key_derivation_key,
        &intermediate,
    ))
}

pub(crate) fn transform_end_digest(digest: &[u8; 20], key: &[u8; 16]) -> [u8; 20] {
    let mut block = [0u8; 16];

    block.copy_from_slice(&digest[..16]);

    let encrypted = aes_encrypt_block(key, &block);
    let mut out = [0u8; 20];

    out[..16].copy_from_slice(&encrypted);
    out[16..].copy_from_slice(&digest[16..]);
    out
}

fn has_end_packet_format(packet: &[u8]) -> bool {
    if ![311usize, 375, 487, 503].contains(&packet.len()) {
        return false;
    }

    let version = word_at(packet, 0);
    let payload_size = word_at(packet, 20);
    let marker = word_at(packet, packet.len() - 31);
    version == Some(4)
        && payload_size == Some((packet.len() - 55) as u32)
        && marker == Some(0xED92_81D8)
}

fn compute_end_packet_tag(packet: &[u8], key: &[u8; 16]) -> Result<[u8; 20], AuthError> {
    if ![311usize, 375, 487, 503].contains(&packet.len()) {
        return Err(err("unsupported PTM version-4 packet length"));
    }

    let body = &packet[4..packet.len() - 27];
    Ok(transform_end_digest(&sha1_digest20(body), key))
}

pub(crate) fn verify_end_packet(packet: &[u8], key: &[u8; 16]) -> bool {
    if !has_end_packet_format(packet) {
        return false;
    }

    let expected = match compute_end_packet_tag(packet, key) {
        Ok(value) => value,
        Err(_) => return false,
    };
    let start = packet.len() - 27;
    constant_time_eq(&expected, &packet[start..start + 20])
}

fn decrypt_authenticated_end_packet(
    spim_ciphertext: &[u8],
    packet: &[u8],
    trust_key: &[u8; 16],
    parameters: &EndPacketParametersFull,
) -> Result<Vec<u8>, AuthError> {
    if !verify_end_packet(packet, &parameters.authentication_key) {
        return Err(err("PTM packet framing or authentication is invalid"));
    }

    let key = derive_end_payload_key(spim_ciphertext, trust_key, parameters)?;
    let mut previous = [0u8; 16];

    previous.copy_from_slice(&packet[4..20]);

    let size = packet.len() - 55;
    let mut out = vec![0u8; size];

    for offset in (0..size).step_by(16) {
        let mut block = [0u8; 16];

        block.copy_from_slice(&packet[24 + offset..24 + offset + 16]);

        let plaintext = aes_decrypt_block(&key, &block);

        for index in 0..16.min(size - offset) {
            out[offset + index] = plaintext[index] ^ previous[index];
        }

        previous = block;
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub(crate) struct ChallengeFields {
    pub(crate) encrypted_material: [u8; 240],
    pub(crate) encrypted_digest_parameter: [u8; 16],
    pub(crate) echoed_server_field: [u8; 60],
}

fn read_challenge_fields(spim: &[u8]) -> Result<ChallengeFields, AuthError> {
    if spim.len() < 324 {
        return Err(err("provisioning challenge is truncated"));
    }

    if word_at(spim, 0) != Some(4)
        || word_at(spim, 4) != Some(240)
        || word_at(spim, 264) != Some(52)
        || word_at(spim, 268) != Some(4)
    {
        return Err(err("unsupported provisioning challenge field layout"));
    }

    let mut encrypted_material = [0u8; 240];

    encrypted_material.copy_from_slice(&spim[8..248]);

    let mut encrypted_digest_parameter = [0u8; 16];

    encrypted_digest_parameter.copy_from_slice(&spim[248..264]);

    let mut echoed_server_field = [0u8; 60];

    echoed_server_field.copy_from_slice(&spim[264..324]);
    Ok(ChallengeFields {
        encrypted_material,
        encrypted_digest_parameter,
        echoed_server_field,
    })
}

pub(crate) fn verify_challenge(spim: &[u8], authentication_key: &[u8; 16]) -> bool {
    if spim.len() != 347 {
        return false;
    }

    if word_at(spim, 0) != Some(4)
        || word_at(spim, 4) != Some(240)
        || word_at(spim, 264) != Some(52)
        || word_at(spim, 268) != Some(4)
        || word_at(spim, 320) != Some(0xED92_81D8)
    {
        return false;
    }

    let digest = sha1_digest20(&spim[4..324]);
    let tag = transform_end_digest(&digest, authentication_key);
    constant_time_eq(&tag, &spim[324..344])
}

fn take_selector_entropy(random_bytes: &[u8]) -> Result<[u8; 32], AuthError> {
    let mut accepted = [0u8; 32];
    let mut count = 0;

    for value in random_bytes {
        if *value != 0 {
            accepted[count] = *value;
            count += 1;

            if count == 32 {
                return Ok(accepted);
            }
        }
    }
    Err(err("provisioning selector needs 32 nonzero random bytes"))
}

fn encrypt_input(
    data: &[u8; 32],
    key: &[u8; 16],
    iv: &[u8; 16],
    input_mask: &[u8; 16],
) -> [u8; 32] {
    let mut previous = *iv;
    let mut out = [0u8; 32];

    for offset in (0..32).step_by(16) {
        let mut block = [0u8; 16];

        for index in 0..16 {
            block[index] = data[offset + index] ^ input_mask[index] ^ previous[index];
        }

        previous = aes_encrypt_block(key, &block);
        out[offset..offset + 16].copy_from_slice(&previous);
    }
    out
}

fn decrypt_digest_parameter(ciphertext: &[u8; 16], key: &[u8; 16]) -> [u8; 16] {
    aes_decrypt_block(key, ciphertext)
}

fn make_selector_input(
    random_bytes: &[u8; 32],
    source_key: &[u8; 16],
    source_iv: &[u8; 16],
    input_mask: &[u8; 16],
) -> [u8; 32] {
    let zero = [0u8; 16];
    let mut output = encrypt_input(random_bytes, source_key, source_iv, &zero);

    for (index, byte) in output.iter_mut().enumerate() {
        *byte ^= input_mask[index % 16];
    }
    output
}

#[derive(Clone, Debug)]
pub(crate) struct BodyEntropy {
    pub(crate) session_random: [u8; 32],
    pub(crate) first_nonce: [u8; 20],
    pub(crate) second_nonce: [u8; 20],
    pub(crate) padding: [u8; 12],
}

impl BodyEntropy {
    pub(crate) fn random() -> Self {
        let mut rng = rand::thread_rng();
        let mut session_random = [0u8; 32];
        let mut first_nonce = [0u8; 20];
        let mut second_nonce = [0u8; 20];
        let mut padding = [0u8; 12];

        rng.fill_bytes(&mut session_random);
        rng.fill_bytes(&mut first_nonce);
        rng.fill_bytes(&mut second_nonce);
        rng.fill_bytes(&mut padding);
        Self {
            session_random,
            first_nonce,
            second_nonce,
            padding,
        }
    }
}

fn make_body(
    encrypted_material: &[u8; 32],
    device_tag: &[u8; 20],
    entropy: &BodyEntropy,
    dsid: i64,
    unix_seconds: u64,
    platform: u32,
) -> [u8; 160] {
    let mut body = [0u8; 160];

    body[0..4].copy_from_slice(&32u32.to_be_bytes());
    body[4..36].copy_from_slice(encrypted_material);
    body[36..40].copy_from_slice(&32u32.to_be_bytes());
    body[40..72].copy_from_slice(&entropy.session_random);
    body[72..92].copy_from_slice(device_tag);
    body[92..112].copy_from_slice(&entropy.first_nonce);
    body[112..132].copy_from_slice(&entropy.second_nonce);
    body[132..140].copy_from_slice(&(dsid as u64).to_be_bytes());
    body[140..144].copy_from_slice(&(unix_seconds as u32).to_be_bytes());
    body[144..148].copy_from_slice(&platform.to_be_bytes());
    body[148..160].copy_from_slice(&entropy.padding);
    body
}

fn rotl8(value: u8, count: u8) -> u8 {
    value.rotate_left(u32::from(count))
}

fn wrap_sub_index(index: usize, offset: usize, size: usize) -> usize {
    (((index as i64 - offset as i64) & 0xFFFF_FFFF) as u64 % size as u64) as usize
}

fn mix_state(state: &mut [u8], distance_forward: bool) {
    for index in 0..1536 {
        let (first, second, third) = if distance_forward {
            (
                state[(index + STATE_SIZE - (13 % STATE_SIZE)) % STATE_SIZE],
                state[(index + STATE_SIZE - (57 % STATE_SIZE)) % STATE_SIZE],
                state[(index + STATE_SIZE - (155 % STATE_SIZE)) % STATE_SIZE],
            )
        } else {
            (
                state[wrap_sub_index(index, 13, STATE_SIZE)],
                state[wrap_sub_index(index, 57, STATE_SIZE)],
                state[wrap_sub_index(index, 155, STATE_SIZE)],
            )
        };
        let slot = index % STATE_SIZE;

        let mut value = i32::from(state[slot] ^ rotl8(first, 3));

        value = value.wrapping_add(i32::from(rotl8(second, 5)));
        value = value.wrapping_sub(i32::from(rotl8(third, 7)));
        state[slot] = (value & 0xff) as u8;
    }
}

pub(crate) fn make_provisioning_hardware_seed(
    hardware_hash: &[u8; 20],
    parameters: &[u8],
) -> Result<Vec<u8>, AuthError> {
    if parameters.len() != 128 {
        return Err(err("expected 128 hardware parameters"));
    }

    let mut length_sum = 43usize;

    for index in 0..146 {
        length_sum = (length_sum + 14 * (usize::from(hardware_hash[index % 20]) % 177)) % 177;
    }

    let mut output = vec![0xE5u8; 80 + length_sum];
    let mut state = vec![0u8; STATE_SIZE];

    for index in 0..STATE_SIZE {
        state[index] = hardware_hash[index % 20];
    }

    mix_state(&mut state, true);
    adjust_hardware_seed(&mut state, &mut output, parameters);

    let size = output.len();

    for index in 0..STATE_SIZE {
        output[index % size] ^= state[index];
    }

    for index in 0..256 {
        let first = output[(index + size - (7 % size)) % size];
        let second = output[(index + size - (37 % size)) % size];
        let third = output[(index + size - (177 % size)) % size];

        output[index % size] ^= rotl8(first, 1) ^ rotl8(second, 6) ^ rotl8(third, 5);
    }

    for value in &mut output {
        *value = value.wrapping_sub(0x92);
    }
    Ok(output)
}

pub(crate) fn mix_provisioning_hardware_seed(
    data: &[u8],
    parameters: &[u8],
) -> Result<Vec<u8>, AuthError> {
    if !(80..=256).contains(&data.len()) || parameters.len() != 128 {
        return Err(err("expected 80..256 input bytes and 128 parameters"));
    }

    let size_input = data.len();
    let mut length_sum = 11usize;

    for index in 0..size_input + 172 {
        let decoded = data[index % size_input].wrapping_add(0x92);

        length_sum = (length_sum + 34 * (usize::from(decoded) % 41)) % 41;
    }

    let mut output = vec![0x87u8; 20 + length_sum];
    let mut state = vec![0u8; STATE_SIZE];

    for index in 0..STATE_SIZE {
        state[index] = data[index % size_input].wrapping_add(0x92);
    }

    mix_state(&mut state, false);
    adjust_hardware_mixer(&mut state, &mut output, parameters);

    let size = output.len();

    for index in 0..STATE_SIZE {
        output[index % size] ^= state[index];
    }

    for index in 0..256 {
        let first = output[wrap_sub_index(index, 7, size)];
        let second = output[wrap_sub_index(index, 37, size)];
        let third = output[wrap_sub_index(index, 177, size)];

        output[index % size] ^= rotl8(first, 1) ^ rotl8(second, 6) ^ rotl8(third, 5);
    }
    Ok(output)
}

pub(crate) fn make_provisioning_hardware_digest(
    hardware_hash: &[u8; 20],
    parameters: &[u8],
) -> Result<[u8; 20], AuthError> {
    if parameters.len() != 256 {
        return Err(err("expected 256 hardware parameters"));
    }

    let seed = make_provisioning_hardware_seed(hardware_hash, &parameters[..128])?;
    let mixed = mix_provisioning_hardware_seed(&seed, &parameters[128..])?;
    Ok(sha1_digest20(&mixed))
}

fn hardware_tag(hardware_hash: &[u8; 20], parameters: &[u8]) -> Result<[u8; 20], AuthError> {
    if parameters.len() != 272 {
        return Err(err("hardware parameters must be 272 bytes"));
    }

    let digest = make_provisioning_hardware_digest(hardware_hash, &parameters[..256])?;
    let mut key = [0u8; 16];

    key.copy_from_slice(&parameters[256..272]);

    let mut block = [0u8; 16];

    block.copy_from_slice(&digest[..16]);

    let encrypted = aes_encrypt_block(&key, &block);
    let mut out = [0u8; 20];

    out[..16].copy_from_slice(&encrypted);
    out[16..].copy_from_slice(&digest[16..]);
    Ok(out)
}

fn make_start_body(
    selector_input: &[u8; 32],
    hardware_hash: &[u8; 20],
    entropy: &BodyEntropy,
    dsid: i64,
    seconds: u64,
    parameters: &StartParameters,
    platform: u32,
) -> Result<[u8; 160], AuthError> {
    let encrypted = encrypt_input(
        selector_input,
        &parameters.selector.key,
        &parameters.selector.iv,
        &parameters.selector.input_mask,
    );
    let tag = hardware_tag(hardware_hash, &parameters.hardware)?;
    Ok(make_body(
        &encrypted, &tag, entropy, dsid, seconds, platform,
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StateBody {
    pub(crate) profile: u64,
    pub(crate) profile_data: Vec<u8>,
    pub(crate) secondary: Vec<u8>,
    pub(crate) encrypted_seed: Vec<u8>,
    pub(crate) extra_data: Vec<u8>,
    pub(crate) option: Option<u64>,
}

pub(crate) struct StoreProvisioningSession {
    challenge: Vec<u8>,
    start_body: [u8; 160],
    packet: Vec<u8>,
}

impl StoreProvisioningSession {
    pub(crate) fn new(
        challenge: &[u8],
        selector_random: &[u8],
        hardware_hash: &[u8; 20],
        entropy: &BodyEntropy,
        nonce: &[u8; 16],
        seconds: u64,
    ) -> Result<Self, AuthError> {
        let start = parse_start_parameters()?;
        let (source_key, source_iv) = parse_selector_source()?;
        let selected = take_selector_entropy(selector_random)?;

        let selector_input = make_selector_input(
            &selected,
            &source_key,
            &source_iv,
            &start.selector.input_mask,
        );
        let start_body = make_start_body(
            &selector_input,
            hardware_hash,
            entropy,
            -1,
            seconds,
            &start,
            2,
        )?;
        let fields = read_challenge_fields(challenge)?;
        let material = decode_spim_material(&fields.encrypted_material, &start.spim)?;
        let response_key = decode_response_key(&material, &start.response_key)?;
        let mut hasher = Sha256::new();
        let mut previous = *nonce;
        let mut cipher = vec![0u8; 144];

        for offset in (0..144).step_by(16) {
            let mut block = [0u8; 16];

            for index in 0..16 {
                block[index] = previous[index] ^ start_body[offset + index];
            }

            previous = aes_encrypt_block(&response_key, &block);
            cipher[offset..offset + 16].copy_from_slice(&previous);
        }

        let parameter =
            decrypt_digest_parameter(&fields.encrypted_digest_parameter, &start.digest_key);

        hasher.update(&cipher);
        hasher.update(parameter);
        hasher.update(start.hash_suffix);

        let tag: [u8; 32] = hasher.finalize().into();
        let mut packet = vec![0u8; 260];

        packet[3] = 4;
        packet[4..20].copy_from_slice(nonce);
        packet[23] = 144;
        packet[24..168].copy_from_slice(&cipher);
        packet[168..200].copy_from_slice(&tag);
        packet[200..260].copy_from_slice(&fields.echoed_server_field);
        Ok(Self {
            challenge: challenge.to_vec(),
            start_body,
            packet,
        })
    }

    pub(crate) fn request(&self) -> &[u8] {
        &self.packet
    }

    pub(crate) fn finish(&self, ptm: &[u8], trust_key: &[u8; 16]) -> Result<StateBody, AuthError> {
        let end = parse_end_parameters()?;

        if !verify_end_packet(ptm, &end.authentication_key) {
            return Err(err("PTM packet framing or authentication is invalid"));
        }

        let payload =
            decrypt_authenticated_end_packet(&self.challenge[8..248], ptm, trust_key, &end)?;

        if payload.len() != 320 {
            return Err(err("unsupported store provisioning payload length"));
        }

        if word_at(&payload, 0) != Some(272) || word_at(&payload, 276) != Some(32) {
            return Err(err("unsupported store provisioning payload fields"));
        }

        let mut difference = 0u8;

        for index in 0..32 {
            difference |= self.start_body[40 + index] ^ payload[280 + index];
        }

        if difference != 0 {
            return Err(err("store response belongs to a different start session"));
        }
        Ok(StateBody {
            profile: PROFILE_STORE,
            profile_data: self.start_body[72..132].to_vec(),
            secondary: payload[4..276].to_vec(),
            encrypted_seed: self.start_body[4..36].to_vec(),
            extra_data: vec![0u8; 8],
            option: None,
        })
    }
}

pub(crate) struct GrandSlamProvisioningSession {
    challenge: Vec<u8>,
    start_body: [u8; 160],
    packet: Vec<u8>,
}

impl GrandSlamProvisioningSession {
    pub(crate) fn new(
        challenge: &[u8],
        selector_random: &[u8],
        hardware_hash: &[u8; 20],
        entropy: &BodyEntropy,
        nonce: &[u8; 16],
        seconds: u64,
        platform: u32,
    ) -> Result<Self, AuthError> {
        if ![1u32, 2, 4].contains(&platform) {
            return Err(err("unsupported GrandSlam provisioning platform"));
        }

        let end = parse_end_parameters()?;

        if !verify_challenge(challenge, &end.authentication_key) {
            return Err(err("SPIM challenge framing or authentication is invalid"));
        }

        let start = parse_start_parameters()?;
        let (source_key, source_iv) = parse_selector_source()?;
        let selected = take_selector_entropy(selector_random)?;

        let selector_input = make_selector_input(
            &selected,
            &source_key,
            &source_iv,
            &start.selector.input_mask,
        );
        let start_body = make_start_body(
            &selector_input,
            hardware_hash,
            entropy,
            -2,
            seconds,
            &start,
            platform,
        )?;
        let fields = read_challenge_fields(challenge)?;
        let material = decode_spim_material(&fields.encrypted_material, &start.spim)?;
        let response_key = decode_response_key(&material, &start.response_key)?;
        let mut hasher = Sha256::new();
        let mut previous = *nonce;
        let mut cipher = vec![0u8; 160];

        for offset in (0..160).step_by(16) {
            let mut block = [0u8; 16];

            for index in 0..16 {
                block[index] = previous[index] ^ start_body[offset + index];
            }

            previous = aes_encrypt_block(&response_key, &block);
            cipher[offset..offset + 16].copy_from_slice(&previous);
        }

        let parameter =
            decrypt_digest_parameter(&fields.encrypted_digest_parameter, &start.digest_key);

        hasher.update(&cipher);
        hasher.update(parameter);
        hasher.update(start.hash_suffix);

        let tag: [u8; 32] = hasher.finalize().into();
        let mut packet = vec![0u8; 276];

        packet[3] = 5;
        packet[4..20].copy_from_slice(nonce);
        packet[23] = 160;
        packet[24..184].copy_from_slice(&cipher);
        packet[184..216].copy_from_slice(&tag);
        packet[216..276].copy_from_slice(&fields.echoed_server_field);
        Ok(Self {
            challenge: challenge.to_vec(),
            start_body,
            packet,
        })
    }

    pub(crate) fn request(&self) -> &[u8] {
        &self.packet
    }

    pub(crate) fn finish(&self, ptm: &[u8], trust_key: &[u8; 16]) -> Result<StateBody, AuthError> {
        let end = parse_end_parameters()?;

        if !verify_end_packet(ptm, &end.authentication_key) {
            return Err(err("PTM packet framing or authentication is invalid"));
        }

        let payload =
            decrypt_authenticated_end_packet(&self.challenge[8..248], ptm, trust_key, &end)?;
        let platform = word_at(&self.start_body, 144).ok_or_else(|| err("missing platform"))?;
        let secondary_size = match platform {
            1 => 400usize,
            2 => 208,
            4 => 384,
            _ => return Err(err("unsupported GrandSlam provisioning payload platform")),
        };

        if payload.len() != secondary_size + 48 {
            return Err(err("unsupported GrandSlam provisioning payload length"));
        }

        if word_at(&payload, 0) != Some(secondary_size as u32)
            || word_at(&payload, secondary_size + 4) != Some(32)
        {
            return Err(err("unsupported GrandSlam provisioning payload fields"));
        }

        let mut difference = 0u8;

        for index in 0..32 {
            difference |= self.start_body[40 + index] ^ payload[secondary_size + 8 + index];
        }

        if difference != 0 {
            return Err(err(
                "GrandSlam response belongs to a different start session",
            ));
        }
        Ok(StateBody {
            profile: PROFILE_GRANDSLAM,
            profile_data: self.start_body[72..132].to_vec(),
            secondary: payload[4..4 + secondary_size].to_vec(),
            encrypted_seed: self.start_body[4..36].to_vec(),
            extra_data: vec![0u8; 8],
            option: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use serde_json::Value;

    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
            .collect()
    }

    fn array<const N: usize>(value: &Value, key: &str) -> [u8; N] {
        let bytes = unhex(value[key].as_str().unwrap());
        bytes.try_into().expect("vector length")
    }

    fn vector() -> Value {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/adi_provisioning_vector.json"
        );
        let text = std::fs::read_to_string(path).expect("provisioning vector");
        serde_json::from_str(&text).expect("vector JSON")
    }

    fn entropy(value: &Value) -> BodyEntropy {
        let bytes = unhex(value["entropy"].as_str().unwrap());
        let mut session_random = [0u8; 32];
        let mut first_nonce = [0u8; 20];
        let mut second_nonce = [0u8; 20];
        let mut padding = [0u8; 12];

        session_random.copy_from_slice(&bytes[..32]);
        first_nonce.copy_from_slice(&bytes[32..52]);
        second_nonce.copy_from_slice(&bytes[52..72]);
        padding.copy_from_slice(&bytes[72..84]);
        BodyEntropy {
            session_random,
            first_nonce,
            second_nonce,
            padding,
        }
    }

    #[test]
    fn hardware_transform_matches_reference() {
        let value = vector();
        let hash = array::<20>(&value, "hw_hash");
        let parameters = unhex(value["hw_parameters"].as_str().unwrap());

        let seed = make_provisioning_hardware_seed(&hash, &parameters[..128]).unwrap();

        assert_eq!(seed, unhex(value["hw_seed"].as_str().unwrap()));

        let mixed = mix_provisioning_hardware_seed(&seed, &parameters[128..]).unwrap();

        assert_eq!(mixed, unhex(value["hw_mixed"].as_str().unwrap()));

        let digest = make_provisioning_hardware_digest(&hash, &parameters).unwrap();

        assert_eq!(
            digest.as_slice(),
            &unhex(value["hw_digest"].as_str().unwrap())[..]
        );
    }

    #[test]
    fn store_session_matches_reference() {
        let value = vector();
        let challenge = unhex(value["challenge"].as_str().unwrap());
        let selector = unhex(value["selector_random"].as_str().unwrap());
        let hash = array::<20>(&value, "hardware_hash");
        let nonce = array::<16>(&value, "nonce");

        let session = StoreProvisioningSession::new(
            &challenge,
            &selector,
            &hash,
            &entropy(&value),
            &nonce,
            value["seconds"].as_u64().unwrap(),
        )
        .unwrap();

        assert_eq!(
            session.request(),
            &unhex(value["store_packet"].as_str().unwrap())[..]
        );

        let trust_key = array::<16>(&value, "trust_key");
        let ptm = unhex(value["store_ptm"].as_str().unwrap());

        assert!(verify_end_packet(
            &ptm,
            &parse_end_parameters().unwrap().authentication_key
        ));

        let state = session.finish(&ptm, &trust_key).unwrap();

        assert_eq!(state.profile, PROFILE_STORE);
        assert_eq!(
            state.profile_data,
            unhex(value["store_profile_data"].as_str().unwrap())
        );
        assert_eq!(
            state.secondary,
            unhex(value["store_secondary"].as_str().unwrap())
        );
        assert_eq!(
            state.encrypted_seed,
            unhex(value["store_seed"].as_str().unwrap())
        );
        assert_eq!(state.extra_data, vec![0u8; 8]);
    }

    #[test]
    fn grandslam_session_matches_reference() {
        let value = vector();
        let challenge = unhex(value["challenge"].as_str().unwrap());
        let selector = unhex(value["selector_random"].as_str().unwrap());
        let hash = array::<20>(&value, "hardware_hash");
        let nonce = array::<16>(&value, "nonce");
        let end = parse_end_parameters().unwrap();

        assert!(verify_challenge(&challenge, &end.authentication_key));
        assert!(!verify_challenge(&challenge, &[0u8; 16]));

        let session = GrandSlamProvisioningSession::new(
            &challenge,
            &selector,
            &hash,
            &entropy(&value),
            &nonce,
            value["seconds"].as_u64().unwrap(),
            2,
        )
        .unwrap();

        assert_eq!(
            session.request(),
            &unhex(value["grand_packet"].as_str().unwrap())[..]
        );

        let trust_key = array::<16>(&value, "trust_key");
        let ptm = unhex(value["grand_ptm"].as_str().unwrap());

        let state = session.finish(&ptm, &trust_key).unwrap();

        assert_eq!(state.profile, PROFILE_GRANDSLAM);
        assert_eq!(
            state.profile_data,
            unhex(value["grand_profile_data"].as_str().unwrap())
        );
        assert_eq!(
            state.secondary,
            unhex(value["grand_secondary"].as_str().unwrap())
        );
        assert_eq!(
            state.encrypted_seed,
            unhex(value["grand_seed"].as_str().unwrap())
        );
    }

    #[test]
    fn provisioned_states_feed_the_otp_layer() {
        let value = vector();
        let state =
            |profile_key: &str, secondary_key: &str, seed_key: &str| crate::auth::adi::State {
                profile_data: unhex(value[profile_key].as_str().unwrap()),
                secondary: unhex(value[secondary_key].as_str().unwrap()),
                encrypted_seed: unhex(value[seed_key].as_str().unwrap()),
                routing_info: None,
                local_user_hash: None,
                device_id: None,
                guid: None,
                user_agent: None,
            };
        let windows = state("grand_profile_data", "grand_secondary", "grand_seed");
        let windows_otp = crate::auth::adi::otp_header(&windows, 1_700_000_000).unwrap();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(windows_otp)
            .unwrap();

        assert_eq!(decoded[3], 5);
        assert_eq!(&decoded[decoded.len() - 4..], &[0, 0, 0, 2]);

        let machine = crate::auth::adi::machine_header(&windows);

        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(machine)
                .unwrap(),
            windows.profile_data
        );

        let store = state("store_profile_data", "store_secondary", "store_seed");
        let store_otp = crate::auth::adi::otp_header(&store, 1_700_000_000).unwrap();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(store_otp)
            .unwrap();

        assert_eq!(decoded[3], 4);
    }

    #[test]
    fn tampered_messages_are_rejected() {
        let value = vector();
        let challenge = unhex(value["challenge"].as_str().unwrap());
        let mut tampered_challenge = challenge.clone();

        tampered_challenge[330] ^= 1;

        let end = parse_end_parameters().unwrap();

        assert!(!verify_challenge(
            &tampered_challenge,
            &end.authentication_key
        ));

        let ptm = unhex(value["store_ptm"].as_str().unwrap());
        let mut tampered_ptm = ptm.clone();

        tampered_ptm[30] ^= 1;

        assert!(!verify_end_packet(&tampered_ptm, &end.authentication_key));

        let selector = unhex(value["selector_random"].as_str().unwrap());
        let hash = array::<20>(&value, "hardware_hash");
        let nonce = array::<16>(&value, "nonce");

        let session = StoreProvisioningSession::new(
            &challenge,
            &selector,
            &hash,
            &entropy(&value),
            &nonce,
            value["seconds"].as_u64().unwrap(),
        )
        .unwrap();
        let trust_key = array::<16>(&value, "trust_key");

        assert!(session.finish(&tampered_ptm, &trust_key).is_err());
    }
}
