#![allow(dead_code)]
#![allow(clippy::all)]
#![allow(unused_mut, unused_parens, unused_variables)]

use crate::auth::adi_provisioning_tables::{WORKING_BASE_MIXER, WORKING_BASE_SEED};

fn p_byte(value: i128) -> i128 {
    value & 0xff
}
fn p_word(value: i128) -> i128 {
    value & 0xffff_ffff
}
fn p_cube(value: i128) -> i128 {
    let value = value & 0xff;
    (value * value * value) & 0xff
}
fn p_xor_shifts(value: i128, left: i128, right: i128) -> i128 {
    ((value << left) ^ (value >> right)) & 0xff
}
fn p_rotl(value: i128, count: i128) -> i128 {
    let value = value & 0xff;
    let count = count & 7;
    ((value << count) | (value >> (8 - count))) & 0xff
}
fn p_div(value: i128, divisor: i128) -> i128 {
    value.div_euclid(divisor)
}
fn p_mod(value: i128, divisor: i128) -> i128 {
    value.rem_euclid(divisor)
}

#[allow(unused_mut, unused_variables)]
pub fn adjust_hardware_seed(state: &mut [u8], output: &mut [u8], parameters: &[u8]) {
    let initial = state.to_vec();
    let mut working = WORKING_BASE_SEED.to_vec();
    let mut local = vec![0u8; 64];
    let mut fixed = vec![0u8; 64];

    for index in 0..64 {
        local[index] = parameters[64 + index] ^ 0x78;
        fixed[index] = parameters[index].wrapping_add(0xe9);
    }

    let mut table_26_lookup = (fixed[((initial[(90) as usize] as i128) & (63)) as usize] as i128);

    working[(26) as usize] = ((p_byte(p_byte(
        ((((p_byte((((p_word((initial[(75) as usize] as i128))) * (table_26_lookup)) >> (1))))
            - (((p_word((initial[(75) as usize] as i128))) * (table_26_lookup)) & (242)))
            + (121))
            ^ (121)),
    ))) & 0xff) as u8;
    state[(197) as usize] = ((p_byte(p_byte(
        ((initial[(69) as usize] as i128) + (initial[(197) as usize] as i128)),
    ))) & 0xff) as u8;
    working[(40) as usize] =
        ((p_byte(p_byte(((initial[(231) as usize] as i128) ^ (243))))) & 0xff) as u8;
    state[(239) as usize] =
        ((p_byte(p_byte(((initial[(239) as usize] as i128) + (225))))) & 0xff) as u8;

    let mut state_bits = p_byte(
        (((initial[(153) as usize] as i128) & (26)) | ((initial[(194) as usize] as i128) & (228))),
    );

    local[(23) as usize] = ((p_byte(p_byte(
        (((((p_word(state_bits)) >> (1)) - ((state_bits) & (240))) + (120)) ^ (120)),
    ))) & 0xff) as u8;
    local[(6) as usize] = ((p_byte(40)) & 0xff) as u8;

    let mut table_5_lookup = (working[((initial[(153) as usize] as i128) & (63)) as usize] as i128);

    working[(5) as usize] = ((p_byte(p_byte(
        (((((119) + (((table_5_lookup) & (24)) ^ (222)))
            - ((((2) * (119)) + ((254) * (((table_5_lookup) & (24)) ^ (34)))) & (242)))
            + (121))
            ^ (121)),
    ))) & 0xff) as u8;
    local[(5) as usize] = ((p_byte(p_byte(
        ((2) * (p_div(
            (fixed[((initial[(17) as usize] as i128) & (63)) as usize] as i128),
            5,
        ))),
    ))) & 0xff) as u8;

    let mut shifted_constant = p_byte(p_xor_shifts(
        119,
        ((initial[(230) as usize] as i128) & (7)),
        (((0) - (initial[(230) as usize] as i128)) & (7)),
    ));

    let mut output_mask = p_byte(((shifted_constant) & (146)));

    working[(11) as usize] = ((p_byte(p_byte(((shifted_constant) & (16))))) & 0xff) as u8;

    let mut table_22_lookup = (local[((initial[(51) as usize] as i128) & (63)) as usize] as i128);
    let mut table_22_shift = (working[((initial[(112) as usize] as i128) & (63)) as usize] as i128);

    state[(64) as usize] = ((p_byte(p_byte(
        ((working[((initial[(103) as usize] as i128) & (63)) as usize] as i128)
            + (initial[(64) as usize] as i128)),
    ))) & 0xff) as u8;
    state[(11) as usize] =
        ((p_byte(p_byte(((p_word((initial[(121) as usize] as i128))) >> (1))))) & 0xff) as u8;
    working[(32) as usize] = ((p_byte(p_byte((((26) + (75)) ^ (128))))) & 0xff) as u8;
    working[(52) as usize] = ((p_byte(p_byte(
        ((220) ^ (p_div(p_byte((((57) & (173)) ^ (131))), 5))),
    ))) & 0xff) as u8;

    let mut table_45_lookup = (working[((initial[(59) as usize] as i128) & (63)) as usize] as i128);
    let mut shifted_lookup = p_byte(p_xor_shifts(
        (((table_22_lookup) & (144)) ^ (42)),
        (((table_22_shift) & (2)) ^ (7)),
        (((table_22_shift) & (2)) ^ (1)),
    ));

    local[(22) as usize] = ((p_byte(p_byte(((shifted_lookup) + (98))))) & 0xff) as u8;
    working[(45) as usize] = ((p_byte(p_byte(
        (((((253) + ((((p_word(p_byte(((table_45_lookup) ^ (121))))) >> (1)) & (28)) ^ (130)))
            - ((((2) * (253)) + (((table_45_lookup) & (56)) ^ (60))) & (242)))
            + (121))
            ^ (121)),
    ))) & 0xff) as u8;
    working[(53) as usize] = ((p_byte(94)) & 0xff) as u8;
    local[(12) as usize] = ((p_byte(132)) & 0xff) as u8;

    let mut output_8_lookup = (local[((initial[(75) as usize] as i128) & (63)) as usize] as i128);
    let mut table_2_left = (fixed[((initial[(198) as usize] as i128) & (63)) as usize] as i128);
    let mut table_2_right = (fixed[((initial[(163) as usize] as i128) & (63)) as usize] as i128);

    working[(2) as usize] = ((p_byte(p_byte(
        ((124)
            + ((((initial[(65) as usize] as i128) & (51))
                | (((table_2_right) & (table_2_left)) & (204)))
                | (((table_2_right) | (table_2_left)) & (200)))),
    ))) & 0xff) as u8;
    state[(81) as usize] =
        ((p_byte(p_byte((((2) * (state[(239) as usize] as i128)) + (164))))) & 0xff) as u8;

    let mut difference_left = (local[((initial[(130) as usize] as i128) & (63)) as usize] as i128);
    let mut difference_right =
        (working[((initial[(83) as usize] as i128) & (63)) as usize] as i128);

    working[(41) as usize] = ((p_byte(p_byte(
        ((161)
            ^ ((p_word(p_byte(((state[(64) as usize] as i128) ^ (255)))))
                * ((initial[(151) as usize] as i128) ^ (45)))),
    ))) & 0xff) as u8;

    let mut state_192_shift =
        (working[((initial[(158) as usize] as i128) & (63)) as usize] as i128);

    state[(192) as usize] = ((p_byte(p_byte(
        (((initial[(192) as usize] as i128) ^ (p_byte(((80) << ((state_192_shift) & (7))))))
            ^ (p_byte(((80) >> (((0) - (state_192_shift)) & (7)))))),
    ))) & 0xff) as u8;

    let mut combined_left = (working[((initial[(191) as usize] as i128) & (63)) as usize] as i128);
    let mut combined_right = (fixed[((initial[(175) as usize] as i128) & (63)) as usize] as i128);

    state[(76) as usize] = ((p_byte(p_byte((((198) & (221)) ^ (134))))) & 0xff) as u8;
    working[(49) as usize] = ((p_byte(p_byte(((128) + (67))))) & 0xff) as u8;
    state[(131) as usize] = ((p_byte(p_byte(
        ((initial[(131) as usize] as i128)
            - ((p_div(
                (fixed[((initial[(160) as usize] as i128) & (63)) as usize] as i128),
                3,
            )) & (118))),
    ))) & 0xff) as u8;

    let mut state_10_lookup = (local[((initial[(210) as usize] as i128) & (63)) as usize] as i128);

    state[(10) as usize] = ((p_byte(p_byte(
        ((initial[(10) as usize] as i128)
            - (!(((state_10_lookup) & (15)) | ((197) & (((state_10_lookup) & (240)) ^ (15)))))),
    ))) & 0xff) as u8;
    working[(22) as usize] = ((p_byte(p_byte(
        ((230)
            - ((((working[((initial[(72) as usize] as i128) & (63)) as usize] as i128) ^ (221))
                & (initial[(139) as usize] as i128))
                & (167))),
    ))) & 0xff) as u8;

    let mut lookup_difference = p_byte((((difference_right) - (difference_left)) | (8)));

    let mut lookup_bias = p_byte((((0) - (lookup_difference)) - (13)));

    local[(14) as usize] = ((p_byte(p_byte(
        (((local[((initial[(48) as usize] as i128) & (63)) as usize] as i128)
            - (((fixed[((lookup_bias) & (63)) as usize] as i128)
                & ((working[(11) as usize] as i128) ^ (255)))
                | ((working[(11) as usize] as i128) & (148))))
            + (218)),
    ))) & 0xff) as u8;

    let mut combined_lookups = p_byte(
        (((combined_left) & (combined_right)) | (((combined_left) | (combined_right)) & (125))),
    );

    let mut folded_bits = p_rotl(combined_lookups, 1);

    working[(51) as usize] = ((p_byte(p_byte(((folded_bits) ^ (193))))) & 0xff) as u8;

    let mut output_9_shift = (local[((initial[(146) as usize] as i128) & (63)) as usize] as i128);
    let mut square_lookup = (working[((initial[(247) as usize] as i128) & (63)) as usize] as i128);

    working[(32) as usize] = ((p_byte(p_byte(
        ((working[(32) as usize] as i128)
            ^ (((((225) & (226)) ^ (226)) | ((initial[(203) as usize] as i128) & (225))) + (216))),
    ))) & 0xff) as u8;

    let mut output_21_lookup = (local[((initial[(211) as usize] as i128) & (63)) as usize] as i128);
    let mut state_77_left = (fixed[((initial[(180) as usize] as i128) & (63)) as usize] as i128);
    let mut state_77_right = (fixed[((initial[(194) as usize] as i128) & (63)) as usize] as i128);
    let mut state_77_bits =
        p_byte(((((initial[(23) as usize] as i128) ^ (64)) | (state_77_left)) & (185)));

    state[(77) as usize] = ((p_byte(p_byte(
        (((((initial[(23) as usize] as i128) & (state_77_left)) | (state_77_bits))
            & ((p_word(state_77_right)) * (3)))
            | ((((((3) * (state_77_right)) + (128))
                | ((initial[(23) as usize] as i128) & (state_77_left)))
                | (state_77_bits))
                & (117))),
    ))) & 0xff) as u8;
    working[(57) as usize] =
        ((p_byte(p_byte((((lookup_difference) + (109)) + (77))))) & 0xff) as u8;
    local[(53) as usize] = ((p_byte((initial[(238) as usize] as i128))) & 0xff) as u8;
    local[(41) as usize] = ((p_byte(p_byte(p_cube(
        (((fixed[((lookup_bias) & (63)) as usize] as i128) + (128)) & (99)),
    )))) & 0xff) as u8;
    working[(29) as usize] =
        ((p_byte(p_byte(((156) - (initial[(207) as usize] as i128))))) & 0xff) as u8;
    local[(49) as usize] = ((p_byte(p_byte(
        ((!((((initial[(115) as usize] as i128) & (117))
            | ((fixed[((initial[(113) as usize] as i128) & (63)) as usize] as i128) & (138)))
            ^ (27)))
            ^ (120)),
    ))) & 0xff) as u8;

    let mut table_36_lookup =
        (working[((initial[(185) as usize] as i128) & (63)) as usize] as i128);
    let mut table_36_mask = (local[((initial[(242) as usize] as i128) & (63)) as usize] as i128);

    working[(36) as usize] = ((p_byte(p_byte(
        (((fixed[((table_36_lookup) & (63)) as usize] as i128) ^ (196))
            ^ (((table_36_mask) & (67)) | ((57) & ((table_36_mask) | (67))))),
    ))) & 0xff) as u8;
    local[(46) as usize] = ((p_byte(p_byte(
        (((((28) & (193)) ^ (193))
            | ((p_xor_shifts(
                246,
                (((0) - (initial[(128) as usize] as i128)) & (7)),
                ((initial[(128) as usize] as i128) & (7)),
            )) & (28)))
            ^ (138)),
    ))) & 0xff) as u8;
    local[(48) as usize] = ((p_byte(212)) & 0xff) as u8;

    let mut table_10_lookup =
        (working[((initial[(166) as usize] as i128) & (63)) as usize] as i128);

    working[(10) as usize] = ((p_byte(p_byte(
        ((89)
            ^ (((167) & ((table_10_lookup) ^ (136)))
                | (((!((167) ^ (121))) | (!((table_10_lookup) ^ (121)))) & (81)))),
    ))) & 0xff) as u8;

    let mut square_input = p_byte(
        (((square_lookup) & ((local[(6) as usize] as i128) ^ (255)))
            | ((local[(6) as usize] as i128) & (105))),
    );

    let mut squared_lookup = p_byte(((p_word(square_input)) * (square_input)));

    let mut table_34_lookup = (working[(((squared_lookup) & (63)) ^ (11)) as usize] as i128);
    let mut table_34_mask = (working[((initial[(147) as usize] as i128) & (63)) as usize] as i128);

    working[(34) as usize] = ((p_byte(p_byte(
        (((213) + (table_34_lookup))
            + (((initial[(53) as usize] as i128) & (table_34_mask))
                | (((initial[(53) as usize] as i128) | (table_34_mask)) & (51)))),
    ))) & 0xff) as u8;

    let mut state_163_left = (local[((initial[(116) as usize] as i128) & (63)) as usize] as i128);
    let mut state_163_right = (local[((initial[(56) as usize] as i128) & (63)) as usize] as i128);
    let mut state_163_lookup =
        (working[((initial[(143) as usize] as i128) & (63)) as usize] as i128);
    let mut square_adjustment = p_byte(((squared_lookup) ^ (203)));

    state[(163) as usize] = ((p_byte(p_byte(
        ((initial[(163) as usize] as i128)
            - ((((p_word(state_163_lookup)) * (3)) & ((217) ^ (255)))
                | ((217)
                    & (((state_163_right) & ((square_adjustment) ^ (255)))
                        | ((square_adjustment) & (state_163_left)))))),
    ))) & 0xff) as u8;
    local[(8) as usize] = ((p_byte(p_byte((((140) & (203)) ^ (167))))) & 0xff) as u8;

    let mut table_7_lookup = (fixed[((state[(76) as usize] as i128) & (63)) as usize] as i128);

    working[(7) as usize] = ((p_byte(p_byte(
        ((168)
            - (((table_7_lookup) & (24))
                | ((working[(51) as usize] as i128) & ((table_7_lookup) | (24))))),
    ))) & 0xff) as u8;
    working[(2) as usize] = ((p_byte(p_byte(
        ((((p_byte(((((p_word(p_byte(((lookup_bias) | (195))))) * (205)) & (64512)) >> (10))))
            ^ (57))
            + (64))
            ^ (121)),
    ))) & 0xff) as u8;
    working[(23) as usize] = ((p_byte(p_byte(((21) + (5))))) & 0xff) as u8;

    let mut output_0_lookup = (fixed[((initial[(130) as usize] as i128) & (63)) as usize] as i128);
    let mut table_11_left = (local[((initial[(32) as usize] as i128) & (63)) as usize] as i128);
    let mut table_11_right = (fixed[((state[(10) as usize] as i128) & (63)) as usize] as i128);

    working[(11) as usize] = ((p_byte(p_byte(
        ((initial[(237) as usize] as i128)
            & (((table_11_left) & (table_11_right))
                | ((((table_11_left) ^ (32)) | (table_11_right)) & (222)))),
    ))) & 0xff) as u8;
    state[(32) as usize] = ((p_byte(p_byte(
        ((initial[(32) as usize] as i128)
            - (((p_div((initial[(111) as usize] as i128), 5)) & ((folded_bits) ^ (62)))
                | ((working[(51) as usize] as i128) & (25)))),
    ))) & 0xff) as u8;

    let mut output_delta = p_byte((((initial[(180) as usize] as i128) & (195)) | (16)));

    let adjustments: Vec<i128> = vec![
        p_byte(
            (((0)
                - ((p_word(p_byte((((output_0_lookup) & (136)) | (23)))))
                    * (((output_0_lookup) & (136)) | (23))))
                + (231)),
        ),
        120,
        221,
        111,
        121,
        178,
        p_byte((((0) - (lookup_difference)) + (179))),
        136,
        p_byte(
            (((output_mask)
                - (((((output_8_lookup) + (207)) & (output_delta))
                    | ((((output_8_lookup) ^ (64)) + (15)) & (45)))
                    | ((output_delta) & (45))))
                + (29)),
        ),
        p_xor_shifts(
            (fixed[((initial[(127) as usize] as i128) & (63)) as usize] as i128),
            (((output_9_shift) + (182)) & (7)),
            ((((output_9_shift) ^ (255)) + (83)) & (7)),
        ),
        167,
        square_adjustment,
        63,
        65,
        185,
        6,
        224,
        187,
        (working[(51) as usize] as i128),
        177,
        99,
        p_byte(
            (((((output_21_lookup) ^ (24)) | (158))
                + (fixed[((initial[(187) as usize] as i128) & (63)) as usize] as i128))
                + (42)),
        ),
        195,
        59,
        125,
        p_byte(((shifted_lookup) + (98))),
        195,
        211,
        165,
        147,
        148,
        222,
    ];

    for (index, value) in adjustments.iter().enumerate() {
        let slot = index % output.len();

        output[slot] = ((output[slot] as i128 + *value) & 0xff) as u8;
    }

    for index in 0..64 {
        let slot = index % output.len();

        output[slot] ^= working[index] ^ local[index];
    }
}

#[allow(unused_mut, unused_variables)]
pub fn adjust_hardware_mixer(state: &mut [u8], output: &mut [u8], parameters: &[u8]) {
    let initial = state.to_vec();
    let mut working = WORKING_BASE_MIXER.to_vec();
    let mut local = vec![0u8; 64];
    let mut fixed = vec![0u8; 64];

    for index in 0..64 {
        local[index] = parameters[64 + index] ^ 0x7d;
        fixed[index] = parameters[index].wrapping_add(0xba);
    }

    working[(26) as usize] =
        ((p_byte(p_byte(((initial[(54) as usize] as i128) ^ (115))))) & 0xff) as u8;
    working[(40) as usize] = ((p_byte(250)) & 0xff) as u8;
    local[(25) as usize] = ((p_byte(75)) & 0xff) as u8;
    local[(47) as usize] = ((p_byte(p_byte(
        (((((local[((initial[(144) as usize] as i128) & (63)) as usize] as i128) & (238))
            ^ (254))
            + (21))
            ^ (202)),
    ))) & 0xff) as u8;
    local[(58) as usize] =
        ((p_byte(p_byte((((0) - (initial[(97) as usize] as i128)) + (232))))) & 0xff) as u8;
    state[(227) as usize] = ((p_byte((initial[(63) as usize] as i128))) & 0xff) as u8;
    local[(26) as usize] = ((p_byte(p_byte(
        ((((((0)
            - ((((237) ^ (255)) & (201))
                | ((237) & ((initial[(148) as usize] as i128) + (107)))))
            + (49))
            ^ (125))
            + (128))
            ^ (125)),
    ))) & 0xff) as u8;
    state[(34) as usize] = ((p_byte(p_byte(
        (((working[((initial[(28) as usize] as i128) & (63)) as usize] as i128)
            + (initial[(34) as usize] as i128))
            + (75)),
    ))) & 0xff) as u8;
    local[(8) as usize] = ((p_byte(p_byte(
        ((!((fixed[((initial[(41) as usize] as i128) & (63)) as usize] as i128) | (237)))
            | ((((142) * (253)) + (186)) & (236))),
    ))) & 0xff) as u8;

    let mut rotation_source = (fixed[((initial[(191) as usize] as i128) & (63)) as usize] as i128);
    let mut table_2_left = (working[((initial[(103) as usize] as i128) & (63)) as usize] as i128);
    let mut table_2_right = (working[((initial[(24) as usize] as i128) & (63)) as usize] as i128);

    working[(2) as usize] = ((p_byte(p_byte(
        (((((p_word((initial[(80) as usize] as i128))) * (table_2_left))
            & ((p_word(table_2_right)) * (154)))
            | (((p_word(table_2_right)) * (154)) & (118)))
            | (((p_word((initial[(80) as usize] as i128))) * (table_2_left)) & (118))),
    ))) & 0xff) as u8;
    state[(199) as usize] = ((p_byte(p_byte(
        ((initial[(199) as usize] as i128)
            - (((initial[(178) as usize] as i128) & (165))
                | (((p_word((initial[(114) as usize] as i128))) * (3)) & (90)))),
    ))) & 0xff) as u8;
    working[(38) as usize] = ((p_byte(p_byte(
        ((65) + (fixed[((initial[(29) as usize] as i128) & (63)) as usize] as i128)),
    ))) & 0xff) as u8;
    state[(95) as usize] = ((p_byte(p_byte(
        ((initial[(95) as usize] as i128)
            - (local[((initial[(5) as usize] as i128) & (63)) as usize] as i128)),
    ))) & 0xff) as u8;
    working[(15) as usize] = ((p_byte(p_byte(
        (((235) + ((2) * (working[((initial[(52) as usize] as i128) & (63)) as usize] as i128)))
            - (p_cube((initial[(54) as usize] as i128)))),
    ))) & 0xff) as u8;
    working[(10) as usize] =
        ((p_byte(p_byte((((initial[(148) as usize] as i128) + (77)) ^ (128))))) & 0xff) as u8;
    working[(50) as usize] = ((p_byte(66)) & 0xff) as u8;

    let mut table_11_lookup =
        (working[((initial[(184) as usize] as i128) & (63)) as usize] as i128);
    let mut table_11_shift = (working[((initial[(65) as usize] as i128) & (63)) as usize] as i128);

    local[(14) as usize] = ((p_byte(p_byte(
        (((p_word(p_byte((((local[(58) as usize] as i128) & (109)) ^ (146)))))
            * (((local[(58) as usize] as i128) & (109)) ^ (146)))
            + (38)),
    ))) & 0xff) as u8;
    local[(28) as usize] = ((p_byte(p_byte(
        ((((initial[(158) as usize] as i128)
            & (local[((initial[(37) as usize] as i128) & (63)) as usize] as i128))
            - (initial[(51) as usize] as i128))
            ^ (173)),
    ))) & 0xff) as u8;
    local[(11) as usize] = ((p_byte(p_xor_shifts(
        ((table_11_lookup) & (129)),
        (((table_11_shift) & (4)) ^ (5)),
        (((table_11_shift) & (4)) ^ (3)),
    ))) & 0xff) as u8;

    let mut output_2_shift = (working[((initial[(109) as usize] as i128) & (63)) as usize] as i128);
    let mut majority_left = (fixed[((initial[(245) as usize] as i128) & (63)) as usize] as i128);
    let mut majority_right = (fixed[((initial[(45) as usize] as i128) & (63)) as usize] as i128);

    local[(62) as usize] = ((p_byte(p_byte(
        (((((initial[(69) as usize] as i128) + (128)) & (16))
            | (((p_word((initial[(112) as usize] as i128))) * (2)) & (108)))
            ^ (107)),
    ))) & 0xff) as u8;

    let mut state_24_mask = (local[((initial[(24) as usize] as i128) & (63)) as usize] as i128);
    let mut lookup_bias =
        p_byte(((((0) - ((p_word(rotation_source)) >> (1))) + ((rotation_source) & (54))) + (100)));

    let mut rotated_bits = p_byte(
        ((((initial[(162) as usize] as i128) & (p_rotl(rotation_source, 7)))
            | (((initial[(162) as usize] as i128) | (lookup_bias)) & (24)))
            ^ (99)),
    );

    let mut state_24_lookup = (fixed[((rotated_bits) & (63)) as usize] as i128);

    working[(42) as usize] = ((p_byte(150)) & 0xff) as u8;
    state[(24) as usize] = ((p_byte(p_byte(
        ((((state_24_lookup) | (205)) ^ (((state_24_mask) ^ (125)) & (71))) ^ (229)),
    ))) & 0xff) as u8;

    let mut state_95_bits = p_byte(((((initial[(95) as usize] as i128) & (22)) ^ (49)) + (99)));

    working[(3) as usize] = ((p_byte(p_byte((((state_95_bits) & (138)) ^ (100))))) & 0xff) as u8;

    let mut combined_left = (local[((initial[(74) as usize] as i128) & (63)) as usize] as i128);
    let mut cubed_bits = p_cube(p_byte(
        ((state_95_bits) | ((initial[(200) as usize] as i128) + (128))),
    ));

    let mut combined_right = (local[((((0) - (cubed_bits)) + (22)) & (63)) as usize] as i128);

    local[(40) as usize] = ((p_byte(p_byte(
        ((p_cube(p_byte((((initial[(245) as usize] as i128) & (24)) ^ (99))))) + (174)),
    ))) & 0xff) as u8;
    state[(174) as usize] = ((p_byte(p_byte(
        ((((0)
            - (fixed[((working[((initial[(92) as usize] as i128) & (63)) as usize] as i128) & (63))
                as usize] as i128))
            - (fixed[((initial[(6) as usize] as i128) & (63)) as usize] as i128))
            + (initial[(174) as usize] as i128)),
    ))) & 0xff) as u8;

    let mut state_103_lookup =
        (working[((initial[(59) as usize] as i128) & (63)) as usize] as i128);
    let mut majority_bits = p_byte(
        (((majority_right) & (majority_left))
            | (((majority_right) | (majority_left)) & (state_95_bits))),
    );

    let mut table_bits = p_byte(
        ((((majority_bits) & (153))
            | ((local[(26) as usize] as i128) & (((majority_bits) ^ (25)) | (153))))
            ^ (190)),
    );

    let mut selected_bits = p_byte(
        (((state_103_lookup) & (44)) | ((table_bits) & (((state_103_lookup) & (211)) ^ (44)))),
    );
    let mut shift_source = p_byte(
        ((initial[(21) as usize] as i128)
            | (fixed[((state[(34) as usize] as i128) & (63)) as usize] as i128)),
    );

    state[(103) as usize] = ((p_byte(p_byte(
        ((initial[(103) as usize] as i128)
            ^ (p_xor_shifts(
                selected_bits,
                ((shift_source) & (7)),
                (((0) - (shift_source)) & (7)),
            ))),
    ))) & 0xff) as u8;
    working[(60) as usize] = ((p_byte(p_byte(((151) + (4))))) & 0xff) as u8;

    let mut state_23_bits = p_byte(
        (((initial[(45) as usize] as i128) & (244))
            | ((p_div(
                (fixed[((initial[(173) as usize] as i128) & (63)) as usize] as i128),
                3,
            )) & (9))),
    );

    state[(23) as usize] = ((p_byte(p_byte(((state_23_bits) ^ (2))))) & 0xff) as u8;

    let mut shifted_lookup = p_byte(p_xor_shifts(
        (fixed[((((253) ^ (127)) + (198)) & (63)) as usize] as i128),
        (((0) - (initial[(120) as usize] as i128)) & (7)),
        ((initial[(120) as usize] as i128) & (7)),
    ));
    let mut scaled_bits = p_byte(((((3) * (rotated_bits)) & (61)) + (rotated_bits)));

    state[(235) as usize] = ((p_byte(p_byte(
        ((initial[(235) as usize] as i128)
            ^ (((shifted_lookup) & (scaled_bits)) | (((shifted_lookup) | (scaled_bits)) & (222)))),
    ))) & 0xff) as u8;
    working[(15) as usize] =
        ((p_byte(p_byte(((working[(15) as usize] as i128) + (50))))) & 0xff) as u8;
    working[(53) as usize] = ((p_byte(p_byte(
        ((19)
            ^ (((((225) & (188)) ^ (188)) & ((working[(38) as usize] as i128) ^ (255)))
                | ((((0) - (cubed_bits)) + (150)) & (working[(38) as usize] as i128)))),
    ))) & 0xff) as u8;
    state[(126) as usize] = ((p_byte(p_byte(
        ((initial[(126) as usize] as i128)
            ^ ((p_word(p_byte(
                ((local[((initial[(74) as usize] as i128) & (63)) as usize] as i128) + (59)),
            ))) * (3))),
    ))) & 0xff) as u8;
    state[(224) as usize] = ((p_byte(238)) & 0xff) as u8;
    state[(253) as usize] = ((p_byte((initial[(146) as usize] as i128))) & 0xff) as u8;

    let mut table_36_left = (local[((state[(235) as usize] as i128) & (63)) as usize] as i128);
    let mut table_36_right = (working[((initial[(111) as usize] as i128) & (63)) as usize] as i128);

    state[(10) as usize] =
        ((p_byte(p_byte(((initial[(10) as usize] as i128) + (125))))) & 0xff) as u8;
    working[(36) as usize] = ((p_byte(p_byte(
        (((((p_word((initial[(99) as usize] as i128))) * (2))
            ^ ((((table_36_right) ^ (90)) & (240)) | (((table_36_left) ^ (125)) & (15))))
            ^ (225))
            ^ (93)),
    ))) & 0xff) as u8;

    let mut output_30_left = (working[((initial[(9) as usize] as i128) & (63)) as usize] as i128);
    let mut output_30_right = (local[((initial[(168) as usize] as i128) & (63)) as usize] as i128);
    let mut combined_lookups = p_byte(
        ((((combined_right) ^ (1)) & ((combined_left) ^ (1)))
            | ((44) & (((combined_right) ^ (1)) | ((combined_left) ^ (1))))),
    );

    let mut lookup_index =
        p_byte(((((p_word(combined_lookups)) >> (1)) - ((combined_lookups) & (12))) + (6)));

    working[(13) as usize] = ((p_byte(10)) & 0xff) as u8;

    let mut table_2_mask = (local[((initial[(53) as usize] as i128) & (63)) as usize] as i128);
    let mut table_2_bits =
        p_byte(((fixed[((initial[(105) as usize] as i128) & (63)) as usize] as i128) | (72)));

    working[(2) as usize] = ((p_byte(p_byte(
        (((table_2_bits) & ((table_2_mask) ^ (255)))
            | (((table_2_bits) | ((table_2_mask) ^ (255))) & (232))),
    ))) & 0xff) as u8;

    let mut product = p_byte(
        ((p_word((local[((initial[(22) as usize] as i128) & (63)) as usize] as i128)))
            * (fixed[((initial[(165) as usize] as i128) & (63)) as usize] as i128)),
    );

    working[(55) as usize] = ((p_byte(p_byte(((p_word(product)) * (product))))) & 0xff) as u8;

    let mut output_7_lookup = (fixed
        [((working[((initial[(62) as usize] as i128) & (63)) as usize] as i128) & (63)) as usize]
        as i128);

    state[(252) as usize] =
        ((p_byte(p_byte(((initial[(252) as usize] as i128) ^ (92))))) & 0xff) as u8;
    working[(51) as usize] = ((p_byte(p_byte(
        ((250)
            + ((initial[(210) as usize] as i128)
                | ((local[(58) as usize] as i128)
                    + (local[((p_div(output_7_lookup, 5)) ^ (52)) as usize] as i128)))),
    ))) & 0xff) as u8;
    state[(33) as usize] = ((p_byte(p_byte(
        ((initial[(33) as usize] as i128)
            - (p_byte(
                (((p_word(
                    (working[((initial[(249) as usize] as i128) & (63)) as usize] as i128),
                )) * (161))
                    >> (1)),
            ))),
    ))) & 0xff) as u8;
    local[(27) as usize] = ((p_byte(p_byte(
        (((p_word((initial[(217) as usize] as i128))) * (initial[(217) as usize] as i128)) + (220)),
    ))) & 0xff) as u8;
    state[(172) as usize] = ((p_byte(p_byte(
        (((initial[(172) as usize] as i128) ^ ((initial[(40) as usize] as i128) & (81))) ^ (213)),
    ))) & 0xff) as u8;
    working[(56) as usize] = ((p_byte(p_byte(
        (((initial[(106) as usize] as i128) & ((lookup_index) ^ (24)))
            | (((lookup_index) ^ (167)) & (((initial[(22) as usize] as i128) & (36)) ^ (139)))),
    ))) & 0xff) as u8;

    let mut table_32_lookup = (fixed[((initial[(181) as usize] as i128) & (63)) as usize] as i128);

    working[(32) as usize] = ((p_byte(p_byte(
        ((232)
            + ((((((local[((initial[(130) as usize] as i128) & (63)) as usize] as i128)
                ^ (125))
                & (50))
                | ((fixed[((initial[(213) as usize] as i128) & (63)) as usize] as i128)
                    & (205)))
                ^ (48))
                & (((table_32_lookup) & (local[(8) as usize] as i128))
                    | ((186) & ((table_32_lookup) | (local[(8) as usize] as i128)))))),
    ))) & 0xff) as u8;

    let mut output_18_left = (working[((initial[(165) as usize] as i128) & (63)) as usize] as i128);

    local[(1) as usize] = ((p_byte(p_byte(
        ((local[((initial[(35) as usize] as i128) & (63)) as usize] as i128) ^ (60)),
    ))) & 0xff) as u8;

    let mut output_18_right = (local[((initial[(85) as usize] as i128) & (63)) as usize] as i128);

    let adjustments: Vec<i128> = vec![
        p_byte(((lookup_index) ^ (231))),
        70,
        p_xor_shifts(
            p_byte(
                ((p_word((fixed[((initial[(254) as usize] as i128) & (63)) as usize] as i128)))
                    * (3)),
            ),
            ((output_2_shift) & (7)),
            (((0) - (output_2_shift)) & (7)),
        ),
        250,
        15,
        44,
        12,
        p_byte(((p_div(output_7_lookup, 5)) ^ (116))),
        38,
        p_byte(((fixed[((initial[(136) as usize] as i128) & (63)) as usize] as i128) + (37))),
        188,
        107,
        72,
        state_95_bits,
        72,
        161,
        208,
        scaled_bits,
        p_byte(
            (((((output_18_right) ^ (125)) & (94))
                | (((p_word(p_byte(((output_18_left) ^ (90))))) * (2)) & (160)))
                ^ (252)),
        ),
        58,
        table_bits,
        123,
        107,
        p_byte((((0) - (cubed_bits)) + (150))),
        238,
        66,
        119,
        (initial[(105) as usize] as i128),
        250,
        2,
        p_byte(
            ((((output_30_left) & (output_30_right))
                | ((((output_30_left) ^ (8)) | ((output_30_right) ^ (9))) & (118)))
                & (214)),
        ),
        103,
    ];

    for (index, value) in adjustments.iter().enumerate() {
        let slot = index % output.len();

        output[slot] = ((output[slot] as i128 + *value) & 0xff) as u8;
    }

    for index in 0..64 {
        let slot = index % output.len();

        output[slot] ^= working[index] ^ local[index];
    }
}
