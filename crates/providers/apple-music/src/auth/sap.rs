#![allow(clippy::needless_range_loop)]

use hmac::{Hmac, KeyInit as _, Mac as _};
use num_bigint::BigUint;
use rand::RngCore as _;
use sha1::Sha1;

use crate::auth::{AuthError, sap_tables as t};

pub const PACKET_LEN: usize = 354;
const REPLY_LEN: usize = 1428;
const MATERIAL_LEN: usize = 1248;
const TICKET_OFFSET: usize = 1269;
const PROFILE_CERT_LEN: usize = 256;

fn bad(what: &str) -> AuthError {
    AuthError::Unexpected(200, format!("SAP: {what}"))
}

fn slice_array<const N: usize>(
    data: &[u8],
    offset: usize,
    what: &str,
) -> Result<[u8; N], AuthError> {
    let end = offset.checked_add(N).ok_or_else(|| bad(what))?;
    let slice = data.get(offset..end).ok_or_else(|| bad(what))?;
    slice.try_into().map_err(|_| bad(what))
}

fn read_u32_be(data: &[u8], offset: usize, what: &str) -> Result<u32, AuthError> {
    Ok(u32::from_be_bytes(slice_array::<4>(data, offset, what)?))
}

fn xtime(value: u8) -> u8 {
    (value << 1) ^ (0x1b & (0u8.wrapping_sub(value >> 7)))
}

fn multiply(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0u8;

    while b != 0 {
        if b & 1 != 0 {
            product ^= a;
        }

        a = xtime(a);
        b >>= 1;
    }
    product
}

#[allow(dead_code)]
fn expand_key(key: &[u8]) -> [[u8; 4]; 44] {
    let mut schedule = [[0u8; 4]; 44];

    for index in 0..4 {
        schedule[index].copy_from_slice(&key[index * 4..index * 4 + 4]);
    }

    let mut rcon = 1u8;

    for index in 4..44 {
        let mut word = schedule[index - 1];

        if index % 4 == 0 {
            word = [
                t::AES_SBOX[word[1] as usize] ^ rcon,
                t::AES_SBOX[word[2] as usize],
                t::AES_SBOX[word[3] as usize],
                t::AES_SBOX[word[0] as usize],
            ];
            rcon = xtime(rcon);
        }

        for byte in 0..4 {
            schedule[index][byte] = schedule[index - 4][byte] ^ word[byte];
        }
    }
    schedule
}

#[allow(dead_code)]
fn add_round_key(state: &mut [u8; 16], key: &[u8; 4]) {
    for byte in 0..4 {
        state[byte] ^= key[byte];
    }
}

#[allow(dead_code)]
fn sub_shift(state: &mut [u8; 16], inverse: bool) {
    let mut copy = [0u8; 16];

    for column in 0..4 {
        for row in 0..4 {
            let source = if inverse {
                (column + 4 - row) % 4
            } else {
                (column + row) % 4
            };
            let value = state[4 * source + row];

            copy[4 * column + row] = if inverse {
                t::AES_INV_SBOX[value as usize]
            } else {
                t::AES_SBOX[value as usize]
            };
        }
    }

    *state = copy;
}

fn mix_columns(state: &mut [u8; 16], inverse: bool) {
    for base in (0..16).step_by(4) {
        let column = [
            state[base],
            state[base + 1],
            state[base + 2],
            state[base + 3],
        ];

        for row in 0..4 {
            state[base + row] = if inverse {
                multiply(column[row], 14)
                    ^ multiply(column[(row + 1) % 4], 11)
                    ^ multiply(column[(row + 2) % 4], 13)
                    ^ multiply(column[(row + 3) % 4], 9)
            } else {
                multiply(column[row], 2)
                    ^ multiply(column[(row + 1) % 4], 3)
                    ^ column[(row + 2) % 4]
                    ^ column[(row + 3) % 4]
            };
        }
    }
}

fn block_encrypt(key: &[u8], block: &[u8]) -> [u8; 16] {
    use aes::cipher::{BlockEncrypt, KeyInit};

    let cipher = aes::Aes128::new_from_slice(key).expect("aes key");
    let mut buffer = [0u8; 16];

    buffer.copy_from_slice(&block[..16]);
    cipher.encrypt_block((&mut buffer).into());
    buffer
}

fn block_decrypt(key: &[u8], block: &[u8]) -> [u8; 16] {
    use aes::cipher::{BlockDecrypt, KeyInit};

    let cipher = aes::Aes128::new_from_slice(key).expect("aes key");
    let mut buffer = [0u8; 16];

    buffer.copy_from_slice(&block[..16]);
    cipher.decrypt_block((&mut buffer).into());
    buffer
}

fn mgf1_sha1(seed: &[u8], length: usize) -> Vec<u8> {
    use sha1::Digest as _;

    let mut output = Vec::with_capacity(length + 20);
    let mut counter = 0u32;

    while output.len() < length {
        let mut digest = Sha1::new();

        digest.update(seed);
        digest.update(counter.to_be_bytes());
        output.extend_from_slice(&digest.finalize());
        counter += 1;
    }

    output.truncate(length);
    output
}

fn oaep_encode(message: &[u8], seed: &[u8]) -> Result<[u8; 256], AuthError> {
    use sha1::Digest as _;

    if message.len() > 214 || seed.len() != 20 {
        return Err(bad("OAEP input"));
    }

    let label = Sha1::digest(b"");
    let mut database = vec![0u8; 235];

    database[..20].copy_from_slice(&label);
    database[234 - message.len()] = 1;

    let start = 235 - message.len();

    database[start..].copy_from_slice(message);

    let mask = mgf1_sha1(seed, database.len());

    for index in 0..database.len() {
        database[index] ^= mask[index];
    }

    let seed_mask = mgf1_sha1(&database, 20);
    let mut encoded = [0u8; 256];

    for index in 0..20 {
        encoded[1 + index] = seed[index] ^ seed_mask[index];
    }

    encoded[21..].copy_from_slice(&database);
    Ok(encoded)
}

fn rsa_public(block: &[u8], modulus: &[u8]) -> [u8; 256] {
    let value = BigUint::from_bytes_be(block);
    let power = BigUint::from_bytes_be(modulus);

    let result = value.modpow(&BigUint::from(65537u32), &power).to_bytes_be();
    let mut out = [0u8; 256];
    let start = 256usize.saturating_sub(result.len());

    out[start..].copy_from_slice(&result);
    out
}

fn encrypt_initial_payload(
    loader: &[u8],
    nonce: &[u8],
    padding: &[u8],
    transport: &[u8],
    iv: &[u8],
    device_type: u32,
) -> [u8; 48] {
    let mut plaintext = [0u8; 48];

    plaintext[0] = 2;
    plaintext[1..5].copy_from_slice(&device_type.to_be_bytes());
    plaintext[5..21].copy_from_slice(loader);
    plaintext[21..37].copy_from_slice(nonce);
    plaintext[37..48].copy_from_slice(padding);

    let mut previous = [0u8; 16];

    previous.copy_from_slice(iv);

    let mut ciphertext = [0u8; 48];

    for offset in (0..48).step_by(16) {
        let mut block = [0u8; 16];

        for byte in 0..16 {
            block[byte] = plaintext[offset + byte] ^ previous[byte];
        }

        previous = block_encrypt(transport, &block);
        ciphertext[offset..offset + 16].copy_from_slice(&previous);
    }
    ciphertext
}

fn assemble_initial_request(
    identifier: &[u8],
    rsa: &[u8; 256],
    iv: &[u8],
    ciphertext: &[u8; 48],
    authentication: &[u8],
) -> Vec<u8> {
    let mut packet = vec![0u8; PACKET_LEN];

    packet[0] = 1;
    packet[1] = 8;
    packet[2..10].copy_from_slice(identifier);
    packet[10..266].copy_from_slice(rsa);
    packet[266..282].copy_from_slice(iv);
    packet[285] = 48;
    packet[286..334].copy_from_slice(ciphertext);

    let mut mac = Hmac::<Sha1>::new_from_slice(authentication).expect("hmac");

    mac.update(ciphertext);
    packet[334..354].copy_from_slice(&mac.finalize().into_bytes());
    packet
}

pub fn split_chain(data: &[u8]) -> Result<(Vec<&[u8]>, usize), AuthError> {
    if data.len() < 6 || data.first() != Some(&1) {
        return Err(bad("certificate container"));
    }

    let count = *data.get(1).ok_or_else(|| bad("certificate container"))? as usize;

    if count == 0 || count > 8 {
        return Err(bad("certificate count"));
    }

    let mut offset = 2usize;
    let mut chain = Vec::with_capacity(count);

    for _ in 0..count {
        let length = read_u32_be(data, offset, "truncated certificate length")? as usize;

        offset = offset
            .checked_add(4)
            .ok_or_else(|| bad("certificate offset overflow"))?;

        let end = offset
            .checked_add(length)
            .ok_or_else(|| bad("truncated certificate"))?;

        if length == 0 {
            return Err(bad("truncated certificate"));
        }

        let cert = data
            .get(offset..end)
            .ok_or_else(|| bad("truncated certificate"))?;

        chain.push(cert);
        offset = end;
    }
    Ok((chain, offset))
}

pub fn certificate_parameters(container: &[u8]) -> Result<(Vec<u8>, [u8; 8]), AuthError> {
    let (chain, _) = split_chain(container)?;
    let leaf = chain.last().ok_or_else(|| bad("empty chain"))?;
    let modulus = rsa_modulus(leaf).ok_or_else(|| bad("no RSA key"))?;
    let serial = certificate_serial(leaf).ok_or_else(|| bad("no serial"))?;
    Ok((modulus, serial))
}

fn rsa_modulus(der: &[u8]) -> Option<Vec<u8>> {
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
    Some(value.iter().copied().skip_while(|b| *b == 0).collect())
}

fn certificate_serial(der: &[u8]) -> Option<[u8; 8]> {
    let mut rest = der.get(1..)?;

    let (_, header) = read_length(rest)?;

    rest = rest.get(header..)?;

    if rest.first() != Some(&0x30) {
        return None;
    }

    let (_, inner) = read_length(rest.get(1..)?)?;

    rest = rest.get(1 + inner..)?;

    if rest.first() == Some(&0xa0) {
        let (length, skip) = read_length(rest.get(1..)?)?;

        rest = rest.get(1 + skip + length..)?;
    }

    if rest.first() != Some(&0x02) {
        return None;
    }

    let (length, header) = read_length(rest.get(1..)?)?;

    let value = rest.get(1 + header..1 + header + length)?;
    let trimmed: Vec<u8> = value.iter().copied().skip_while(|b| *b == 0).collect();
    let mut out = [0u8; 8];
    let start = 8usize.saturating_sub(trimmed.len());

    out[start..].copy_from_slice(&trimmed[trimmed.len().saturating_sub(8)..]);
    Some(out)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn read_length(data: &[u8]) -> Option<(usize, usize)> {
    let first = *data.first()?;

    if first < 0x80 {
        return Some((first as usize, 1));
    }

    let count = (first & 0x7f) as usize;

    if count == 0 || count > std::mem::size_of::<usize>() {
        return None;
    }

    let mut value = 0usize;

    for index in 0..count {
        value = (value << 8) | *data.get(1 + index)? as usize;
    }
    Some((value, 1 + count))
}

#[derive(Clone, Copy)]
struct KeyStream {
    first: u32,
    second: u32,
    third: u32,
    fourth: u32,
}

impl KeyStream {
    fn new() -> Self {
        Self {
            first: t::INITIAL_KEY_STREAM[0],
            second: t::INITIAL_KEY_STREAM[1],
            third: t::INITIAL_KEY_STREAM[2],
            fourth: t::INITIAL_KEY_STREAM[3],
        }
    }

    fn step(&mut self, value: u8) -> u8 {
        let coefficients = t::KEY_STREAM_COEFFICIENTS;
        let mixed = self
            .first
            .wrapping_add(u32::from(value).wrapping_mul(coefficients[0]))
            .wrapping_add(coefficients[1]);
        let reduced = mixed ^ (mixed % 257);
        let combined = reduced.wrapping_add(self.second).wrapping_sub(self.third);

        let feedback = (combined ^ self.fourth).wrapping_add(coefficients[2]);
        let first = self
            .second
            .wrapping_add(feedback)
            .wrapping_add(self.third)
            .wrapping_sub(self.fourth ^ feedback)
            ^ coefficients[3];
        let output = value ^ (self.first as u8);

        self.second = (self.second.wrapping_add(feedback)) ^ first;
        self.third = (self.third ^ feedback).wrapping_sub(first);
        self.fourth = (self.fourth ^ feedback).wrapping_sub(first);
        self.first = first;
        output
    }
}

struct Material {
    key: [u8; 16],
    iv: [u8; 16],
    input_mask: [u8; 16],
    output_mask: [u8; 16],
}

fn decode_material(data: &[u8], parameters: &Material) -> Result<Vec<u8>, AuthError> {
    if data.len() != MATERIAL_LEN {
        return Err(bad("material length"));
    }

    let mask = t::KEY_MATERIAL_MASK;
    let mut stream = KeyStream::new();
    let mut staged = vec![0u8; MATERIAL_LEN];

    for index in 0..MATERIAL_LEN {
        staged[index] = stream.step(data[index] ^ mask[index % mask.len()]);
    }

    stream = KeyStream::new();

    let mut out = vec![0u8; MATERIAL_LEN];
    let mut previous = parameters.iv;

    for offset in (0..MATERIAL_LEN).step_by(16) {
        let mut ciphertext = [0u8; 16];

        for byte in 0..16 {
            let tap = staged[offset + byte] ^ (stream.first as u8);

            stream.step(tap);
            ciphertext[byte] = tap ^ parameters.input_mask[byte];
        }

        let plaintext = block_decrypt(&parameters.key, &ciphertext);

        for byte in 0..16 {
            out[offset + byte] = plaintext[byte] ^ previous[byte] ^ parameters.output_mask[byte];
        }

        previous = ciphertext;
    }
    Ok(out)
}

struct Fields {
    small: [[u8; 16]; 3],
    large: [Vec<u8>; 2],
    last: [u8; 16],
}

fn parse_fields(material: &[u8], position_mask: &[u8]) -> Result<Fields, AuthError> {
    if position_mask.len() < 16 {
        return Err(bad("position mask"));
    }

    let mut offset = 0usize;

    let mut read = |size: usize| -> Result<Vec<u8>, AuthError> {
        let mut length = 0usize;

        for _ in 0..4 {
            let byte = *material.get(offset).ok_or_else(|| bad("field length"))?;

            length = (length << 8) | (byte ^ position_mask[offset % 16]) as usize;
            offset += 1;
        }

        if length != size {
            return Err(bad("field size"));
        }

        let end = offset.checked_add(size).ok_or_else(|| bad("field size"))?;

        if end > material.len() {
            return Err(bad("truncated field"));
        }

        let mut value = vec![0u8; size];

        for byte in 0..size {
            value[byte] = material[offset] ^ position_mask[offset % 16];
            offset += 1;
        }
        Ok(value)
    };
    let mut small = [[0u8; 16]; 3];

    for slot in small.iter_mut() {
        *slot = read(16)?.try_into().map_err(|_| bad("field size"))?;
    }

    let large = [read(576)?, read(576)?];
    let last: [u8; 16] = read(16)?.try_into().map_err(|_| bad("field size"))?;
    Ok(Fields { small, large, last })
}

struct MacRound {
    word_columns: [[u8; 8]; 4],
    pair_columns: [[u8; 8]; 4],
    constant: [u8; 4],
}

struct MacParameters {
    word_bias: [u8; 4],
    rounds: Vec<MacRound>,
}

fn mac_parameters() -> MacParameters {
    let constants = t::DECODER_CONSTANTS;
    let mut cursor = 48;
    let mut word_bias = [0u8; 4];

    word_bias.copy_from_slice(&constants[cursor..cursor + 4]);
    cursor += 4;

    let mut rounds = Vec::with_capacity(8);

    for _ in 0..8 {
        let mut word_columns = [[0u8; 8]; 4];

        for column in word_columns.iter_mut() {
            column.copy_from_slice(&constants[cursor..cursor + 8]);
            cursor += 8;
        }

        let mut pair_columns = [[0u8; 8]; 4];

        for column in pair_columns.iter_mut() {
            column.copy_from_slice(&constants[cursor..cursor + 8]);
            cursor += 8;
        }

        let mut constant = [0u8; 4];

        constant.copy_from_slice(&constants[cursor..cursor + 4]);
        cursor += 4;
        rounds.push(MacRound {
            word_columns,
            pair_columns,
            constant,
        });
    }
    MacParameters { word_bias, rounds }
}

fn linear_map(columns: &[u8; 8], value: u8) -> u8 {
    let mut result = 0u8;

    for bit in 0..8 {
        if value >> bit & 1 == 1 {
            result ^= columns[bit];
        }
    }
    result
}

fn mix4(word: [u8; 4]) -> [u8; 4] {
    let mut block = [0u8; 16];

    block[..4].copy_from_slice(&word);
    mix_columns(&mut block, false);
    [block[0], block[1], block[2], block[3]]
}

fn raw_round_words(field: &[u8], bias: &[u8; 4]) -> Result<Vec<u8>, AuthError> {
    if field.len() != 576 {
        return Err(bad("mac field"));
    }

    let mut result = vec![0u8; 144];

    for round in 0..9 {
        let sources = &t::MAC_RAW_SOURCES[round * 4..round * 4 + 4];

        for word in 0..4 {
            for byte in 0..4 {
                result[16 * round + 4 * word + byte] = field[sources[word] as usize + byte]
                    ^ field[208 + 4 * ((round + word) % 4) + byte]
                    ^ bias[byte];
            }
        }
    }
    Ok(result)
}

fn recover_mac_key(observed: &[[u8; 4]]) -> Result<[u8; 16], AuthError> {
    let mut second = [[0u8; 4]; 10];

    for (index, word) in observed.iter().enumerate() {
        second[9 - index] = *word;
    }

    let mut first = [[0u8; 4]; 16];

    for round in 3..10 {
        for byte in 0..4 {
            first[round][byte] = second[round][byte] ^ second[round - 1][byte];
        }
    }

    let last = |round: usize| -> [u8; 4] {
        let mut difference = [0u8; 4];

        for byte in 0..4 {
            difference[byte] = first[round + 1][byte] ^ first[round][byte];
        }
        [
            t::AES_INV_SBOX[difference[3] as usize],
            t::AES_INV_SBOX[(difference[0] ^ t::MAC_RCON[round + 1]) as usize],
            t::AES_INV_SBOX[difference[1] as usize],
            t::AES_INV_SBOX[difference[2] as usize],
        ]
    };
    let last3 = last(3);
    let last4 = last(4);
    let mut initial = [0u8; 16];

    for byte in 0..4 {
        initial[byte] = first[4][byte];
        initial[4 + byte] = second[4][byte];
        initial[8 + byte] = last4[byte] ^ last3[byte];
        initial[12 + byte] = last4[byte];
    }

    let mut current = initial;

    for round in (1..5).rev() {
        let mut previous = [0u8; 16];

        for byte in 4..16 {
            previous[byte] = current[byte] ^ current[byte - 4];
        }

        let transformed = [
            t::AES_SBOX[previous[13] as usize] ^ t::MAC_RCON[round],
            t::AES_SBOX[previous[14] as usize],
            t::AES_SBOX[previous[15] as usize],
            t::AES_SBOX[previous[12] as usize],
        ];

        for byte in 0..4 {
            previous[byte] = current[byte] ^ transformed[byte];
        }

        current = previous;
    }
    Ok(current)
}

fn control_program(field: &[u8]) -> Result<[[u8; 11]; 16], AuthError> {
    if field.len() != 576 {
        return Err(bad("mac field"));
    }

    let mut program = [[0u8; 11]; 16];

    for index in 0..44 {
        let source = if index < 32 {
            224 + index
        } else {
            192 + index - 32
        };
        let value = field[source] ^ field[48 + index % 16];

        let group = index / 16;

        for digit in 0..4 {
            let divisor = t::MAC_DIVISORS[group * 4 + digit] as usize;
            let width = t::MAC_WIDTHS[(value as usize % divisor.max(1)) & 3];

            program[(4 * (index % 4) + digit) % 16][index / 4] = width;
        }
    }

    let seed = ((field[193] ^ field[49]) & 15) as usize;

    for column in 0..11 {
        let mut cost: usize = (0..16).map(|row| program[row][column] as usize).sum();
        let mut row = seed;

        while cost > 32 {
            cost -= program[row][column] as usize - 1;
            program[row][column] = 1;
            row = (row + 5) & 15;
        }
    }
    Ok(program)
}

fn pair_sums(field: &[u8], masks: &[u8]) -> Result<Vec<u8>, AuthError> {
    if masks.len() != 2304 {
        return Err(bad("pair masks"));
    }

    let program = control_program(field)?;
    let mut pool = vec![0u8; 576];

    for stage in 0..9 {
        let mut cursor = 0usize;

        for row in 0..16 {
            let width = program[row][stage + 1] as usize;
            let mut value = 0x66u8;

            for byte in 0..width {
                value ^= field[t::PAIR_SOURCES[stage] as usize + cursor + byte];
                value ^= masks[256 * stage + 16 * row + ((cursor + byte) & 15)];
            }

            pool[t::PAIR_OUTPUTS[stage] as usize + 2 * t::PAIR_PERMUTATION[row] as usize + 1] =
                value;
            cursor += width;
        }
    }
    Ok(pool)
}

fn recover_mac(
    field: &[u8],
    pool: &[u8],
    parameters: &MacParameters,
) -> Result<[u8; 16], AuthError> {
    let words = raw_round_words(field, &parameters.word_bias)?;
    let mut observed = [[0u8; 4]; 8];

    for round in 0..8 {
        let item = &parameters.rounds[round];
        let mut transformed = [0u8; 4];

        for byte in 0..4 {
            transformed[byte] =
                linear_map(&item.word_columns[byte], words[16 * (8 - round) + 4 + byte]);
        }

        let mixed = mix4(transformed);

        for byte in 0..4 {
            observed[round][byte] = mixed[byte] ^ item.constant[byte];
        }

        for pair in 0..4 {
            let address = t::MAC_OFFSETS[round] as usize + 2 * t::MAC_PAIRS[pair] as usize;
            let total = pool[address].wrapping_add(pool[address + 1]);

            observed[round][t::MAC_ROWS[pair] as usize] ^=
                linear_map(&item.pair_columns[pair], total);
        }
    }
    recover_mac_key(&observed)
}

fn session_blob(
    certificate: &[u8],
    profile: &[u8],
    profile_key: &[u8],
    ticket: &[u8],
    device_type: u32,
) -> Result<Vec<u8>, AuthError> {
    if certificate.len() != PROFILE_CERT_LEN
        || profile.len() < 16
        || profile.len() > 32
        || profile_key.len() != 16
        || ticket.len() != 159
    {
        return Err(bad("session blob inputs"));
    }

    let size = (432 + profile.len() + 15) & !15;
    let mut out = vec![0u8; size];
    let mut cursor = 0usize;

    out[cursor] = 3;
    cursor += 1;

    let put_length = |value: usize, out: &mut Vec<u8>, cursor: &mut usize| {
        out[*cursor..*cursor + 4].copy_from_slice(&(value as u32).to_be_bytes());
        *cursor += 4;
    };

    put_length(device_type as usize, &mut out, &mut cursor);
    put_length(certificate.len(), &mut out, &mut cursor);
    out[cursor..cursor + certificate.len()].copy_from_slice(certificate);
    cursor += certificate.len();
    put_length(profile.len(), &mut out, &mut cursor);

    let mut encrypted = [0u8; 16];

    encrypted.copy_from_slice(&block_encrypt(profile_key, &profile[..16]));
    out[cursor..cursor + 16].copy_from_slice(&encrypted);
    cursor += 16;
    out[cursor..cursor + profile.len() - 16].copy_from_slice(&profile[16..]);
    cursor += profile.len() - 16;
    put_length(ticket.len(), &mut out, &mut cursor);
    out[cursor..cursor + ticket.len()].copy_from_slice(ticket);
    Ok(out)
}

pub fn sign(session_key: &[u8], blob: &[u8], body: &[u8]) -> Result<Vec<u8>, AuthError> {
    let mut nonce = [0u8; 16];

    rand::thread_rng().fill_bytes(&mut nonce);
    sign_with_nonce(session_key, blob, body, nonce)
}

pub fn sign_with_nonce(
    session_key: &[u8],
    blob: &[u8],
    body: &[u8],
    nonce: [u8; 16],
) -> Result<Vec<u8>, AuthError> {
    use sha1::Digest as _;

    let mut digest = Sha1::new();

    digest.update(blob);
    digest.update(body);

    let mut message = digest.finalize().to_vec();

    message.extend_from_slice(&[0u8; 12]);

    let mut previous = nonce;

    for offset in (0..message.len()).step_by(16) {
        let mut block = [0u8; 16];

        for byte in 0..16 {
            block[byte] = previous[byte] ^ message[offset + byte];
        }

        previous = block_decrypt(session_key, &block);
    }

    let mut out = Vec::with_capacity(21 + blob.len());

    out.push(2);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&previous);
    out.extend_from_slice(&(blob.len() as u32).to_be_bytes());
    out.extend_from_slice(blob);
    Ok(out)
}

pub struct Session {
    mac: [u8; 16],
    blob: Vec<u8>,
}

pub fn request_packet(
    modulus: &[u8],
    identifier: &[u8],
    entropy: &[u8; 104],
) -> Result<Vec<u8>, AuthError> {
    request_packet_with_device_type(modulus, identifier, entropy, 1)
}

pub fn request_packet_with_device_type(
    modulus: &[u8],
    identifier: &[u8],
    entropy: &[u8; 104],
    device_type: u32,
) -> Result<Vec<u8>, AuthError> {
    let loader = slice_array::<16>(entropy, 56, "entropy loader")?;
    let nonce = slice_array::<16>(entropy, 72, "entropy nonce")?;
    let iv = &entropy[88..104];
    let oaep = oaep_encode(&entropy[..36], &entropy[36..56])?;
    let rsa = rsa_public(&oaep, modulus);

    let ciphertext = encrypt_initial_payload(
        &loader,
        &nonce,
        &t::PAYLOAD_PADDING[..11],
        &entropy[..16],
        iv,
        device_type,
    );
    Ok(assemble_initial_request(
        identifier,
        &rsa,
        iv,
        &ciphertext,
        &entropy[16..36],
    ))
}

pub fn decode_reply(reply: &[u8], entropy: &[u8; 104]) -> Result<([u8; 16], [u8; 16]), AuthError> {
    if reply.len() != REPLY_LEN {
        return Err(bad("reply length"));
    }

    let loader = slice_array::<16>(entropy, 56, "entropy loader")?;
    let parameters = Material {
        key: loader,
        iv: slice_array::<16>(reply, 1, "reply iv")?,
        input_mask: slice_array::<16>(t::DECODER_CONSTANTS, 0, "input mask")?,
        output_mask: slice_array::<16>(t::DECODER_CONSTANTS, 16, "output mask")?,
    };
    let material_slice = reply
        .get(21..21 + MATERIAL_LEN)
        .ok_or_else(|| bad("reply material"))?;

    let material = decode_material(material_slice, &parameters)?;
    let position_mask = t::DECODER_CONSTANTS
        .get(32..48)
        .ok_or_else(|| bad("position mask"))?;

    let fields = parse_fields(&material, position_mask)?;
    let pair_masks = t::DECODER_CONSTANTS
        .get(596..596 + 2304)
        .ok_or_else(|| bad("pair masks"))?;

    let pool = pair_sums(&fields.large[1], pair_masks)?;
    let mac = recover_mac(&fields.large[1], &pool, &mac_parameters())?;
    Ok((mac, fields.small[2]))
}

pub fn open(
    http: &crate::shim::Client,
    certificate_url: &str,
    setup_url: &str,
) -> Result<Session, AuthError> {
    open_platform(http, certificate_url, setup_url, Platform::Windows, &[])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Android,
}

impl Platform {
    fn device_type(self) -> u32 {
        match self {
            Platform::Windows => 2,
            Platform::Android => 66,
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Platform::Windows => "application/x-plist",
            Platform::Android => "application/x-apple-plist",
        }
    }
}

pub fn open_platform(
    http: &crate::shim::Client,
    certificate_url: &str,
    setup_url: &str,
    platform: Platform,
    headers: &[(String, String)],
) -> Result<Session, AuthError> {
    let mut certificate_request = http.get(certificate_url);

    for (name, value) in headers {
        certificate_request = certificate_request.header(name, value);
    }

    let certificate_response = certificate_request.send()?;
    let status = certificate_response.status().as_u16();

    if status != 200 {
        return Err(bad(&format!("certificate HTTP {status}")));
    }

    let body = certificate_response.text()?;
    let certificate =
        plist_bytes(&body, "sign-sap-setup-cert").ok_or_else(|| bad("certificate payload"))?;
    let (modulus, identifier) = certificate_parameters(&certificate)?;

    let mut entropy = [0u8; 104];

    rand::thread_rng().fill_bytes(&mut entropy);

    let mut profile_entropy = [0u8; 33];

    rand::thread_rng().fill_bytes(&mut profile_entropy);

    let profile_len = 16 + profile_entropy[32] as usize % 17;
    let profile = profile_entropy[..profile_len].to_vec();
    let packet =
        request_packet_with_device_type(&modulus, &identifier, &entropy, platform.device_type())?;
    let loader = slice_array::<16>(&entropy, 56, "entropy loader")?;
    let nonce = slice_array::<16>(&entropy, 72, "entropy nonce")?;

    let mut encoded = Vec::new();

    base64_encode(&packet, &mut encoded);

    let request = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict><key>sign-sap-setup-buffer</key><data>{}</data></dict></plist>",
        String::from_utf8_lossy(&encoded)
    );
    let mut setup_request = http
        .post(setup_url)
        .header("Content-Type", platform.content_type())
        .body(request);

    for (name, value) in headers {
        setup_request = setup_request.header(name, value);
    }

    if platform == Platform::Windows {
        setup_request =
            setup_request.header("X-Apple-Client-Application", "com.apple.AMPLibraryAgent");
    }

    let response = setup_request.send()?;
    let status = response.status().as_u16();
    let body = response.text()?;

    if status != 200 {
        return Err(bad(&format!(
            "setup HTTP {status}: {}",
            body.chars().take(200).collect::<String>()
        )));
    }

    let reply = plist_bytes(&body, "sign-sap-setup-buffer").ok_or_else(|| bad("setup reply"))?;

    if reply.len() != REPLY_LEN || reply.first() != Some(&2) {
        return Err(bad("setup reply framing"));
    }

    let parameters = Material {
        key: loader,
        iv: slice_array::<16>(&reply, 1, "reply iv")?,
        input_mask: slice_array::<16>(t::DECODER_CONSTANTS, 0, "input mask")?,
        output_mask: slice_array::<16>(t::DECODER_CONSTANTS, 16, "output mask")?,
    };
    let position_mask = t::DECODER_CONSTANTS
        .get(32..48)
        .ok_or_else(|| bad("position mask"))?;
    let material_slice = reply
        .get(21..21 + MATERIAL_LEN)
        .ok_or_else(|| bad("reply material"))?;

    let material = decode_material(material_slice, &parameters)?;
    let fields = parse_fields(&material, position_mask)?;

    if fields.last != nonce {
        return Err(bad("reply nonce mismatch"));
    }

    let pair_masks = t::DECODER_CONSTANTS
        .get(596..596 + 2304)
        .ok_or_else(|| bad("pair masks"))?;
    let pool = pair_sums(&fields.large[1], pair_masks)?;
    let mac = recover_mac(&fields.large[1], &pool, &mac_parameters())?;

    let certificate_blob: Vec<u8> = (0..PROFILE_CERT_LEN)
        .map(|index| t::PROFILE_PATTERN[index % t::PROFILE_PATTERN.len()])
        .collect();
    let ticket = reply
        .get(TICKET_OFFSET..)
        .ok_or_else(|| bad("reply ticket"))?;

    let blob = session_blob(
        &certificate_blob,
        &profile,
        &fields.small[2],
        ticket,
        platform.device_type(),
    )?;
    Ok(Session { mac, blob })
}

impl Session {
    pub fn sign(&self, body: &[u8]) -> Result<Vec<u8>, AuthError> {
        sign(&self.mac, &self.blob, body)
    }
}

fn base64_encode(input: &[u8], out: &mut Vec<u8>) {
    use base64::Engine as _;

    out.extend_from_slice(
        &base64::engine::general_purpose::STANDARD
            .encode(input)
            .into_bytes(),
    );
}

fn plist_bytes(body: &str, key: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;

    let marker = format!("<key>{key}</key>");
    let rest = body.split(&marker).nth(1)?;
    let start = rest.find("<data>")? + 6;

    let end = rest[start..].find("</data>")? + start;
    base64::engine::general_purpose::STANDARD
        .decode(rest[start..end].trim())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_matches_the_fips_vector() {
        let key: Vec<u8> = (0..16).collect();
        let block: Vec<u8> = (0..16).map(|b| b * 0x11).collect();

        let ciphertext = block_encrypt(&key, &block);

        assert_eq!(
            ciphertext,
            [
                0x69, 0xc4, 0xe0, 0xd8, 0x6a, 0x7b, 0x04, 0x30, 0xd8, 0xcd, 0xb7, 0x80, 0x70, 0xb4,
                0xc5, 0x5a
            ]
        );
        assert_eq!(block_decrypt(&key, &ciphertext), block.as_slice());
    }

    #[test]
    fn truncated_and_malformed_sap_inputs_return_errors() {
        assert!(split_chain(&[]).is_err());
        assert!(split_chain(&[1, 1, 0, 0, 0, 200]).is_err());
        assert!(split_chain(&[1, 1, 0xff, 0xff, 0xff, 0xff, 0, 0]).is_err());
        assert!(decode_reply(&[2u8; 100], &[0u8; 104]).is_err());

        let mask = [0u8; 16];
        let truncated_material = [0u8, 0, 0, 16, 1, 2, 3];

        assert!(parse_fields(&truncated_material, &mask).is_err());

        assert_eq!(read_length(&[0x9f, 0, 0, 0, 0]), None);
    }
}

#[cfg(test)]
mod sign_vector {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).expect("hex"))
            .collect()
    }

    #[test]
    fn signature_matches_the_reference() {
        let key: Vec<u8> = (0..16).collect();
        let nonce: [u8; 16] = core::array::from_fn(|index| (index + 16) as u8);
        let blob: Vec<u8> = (0..448)
            .map(|index| ((index * 7 + 3) % 256) as u8)
            .collect();
        let body = b"<plist><dict>prova</dict></plist>";

        let signature = sign_with_nonce(&key, &blob, body, nonce).expect("sign");
        let expected = hex(concat!(
            "02101112131415161718191a1b1c1d1e1fc5d85e7a240bbbb662389436d2d469",
            "76000001c0030a11181f262d343b424950575e656c737a81888f969da4abb2b9",
            "c0c7ced5dce3eaf1f8ff060d141b222930373e454c535a61686f767d848b9299",
            "a0a7aeb5bcc3cad1d8dfe6edf4fb020910171e252c333a41484f565d646b7279",
            "80878e959ca3aab1b8bfc6cdd4dbe2e9f0f7fe050c131a21282f363d444b5259",
            "60676e757c838a91989fa6adb4bbc2c9d0d7dee5ecf3fa01080f161d242b3239",
            "40474e555c636a71787f868d949ba2a9b0b7bec5ccd3dae1e8eff6fd040b1219",
            "20272e353c434a51585f666d747b828990979ea5acb3bac1c8cfd6dde4ebf2f9",
            "00070e151c232a31383f464d545b626970777e858c939aa1a8afb6bdc4cbd2d9",
            "e0e7eef5fc030a11181f262d343b424950575e656c737a81888f969da4abb2b9",
            "c0c7ced5dce3eaf1f8ff060d141b222930373e454c535a61686f767d848b9299",
            "a0a7aeb5bcc3cad1d8dfe6edf4fb020910171e252c333a41484f565d646b7279",
            "80878e959ca3aab1b8bfc6cdd4dbe2e9f0f7fe050c131a21282f363d444b5259",
            "60676e757c838a91989fa6adb4bbc2c9d0d7dee5ecf3fa01080f161d242b3239",
            "40474e555c636a71787f868d949ba2a9b0b7bec5ccd3dae1e8eff6fd040b1219",
            "20272e353c",
        ));

        assert_eq!(signature, expected);
    }
}
