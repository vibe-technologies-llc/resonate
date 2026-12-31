const MT_N: usize = 624;
const MT_M: usize = 397;
const MT_MATRIX_A: u32 = 0x9908_B0DF;
const MT_UPPER_MASK: u32 = 0x8000_0000;
const MT_LOWER_MASK: u32 = 0x7FFF_FFFF;
const MT_INIT_MULT: u32 = 0x6C07_8965;
const MOVIE_ID_XOR: u8 = 0x47;

pub struct MovieIdGenerator {
    state: [u32; MT_N],
    index: usize,
}

impl MovieIdGenerator {
    pub fn seeded(seed: u32) -> Self {
        let mut state = [0u32; MT_N];

        state[0] = seed;

        for i in 1..MT_N {
            let previous = state[i - 1];

            state[i] = MT_INIT_MULT
                .wrapping_mul(previous ^ (previous >> 30))
                .wrapping_add(i as u32);
        }
        Self { state, index: 0 }
    }

    fn twist(&mut self) {
        for kk in 0..(MT_N - MT_M) {
            let y = (self.state[kk] & MT_UPPER_MASK) | (self.state[kk + 1] & MT_LOWER_MASK);

            self.state[kk] =
                self.state[kk + MT_M] ^ (y >> 1) ^ if y & 1 != 0 { MT_MATRIX_A } else { 0 };
        }

        for kk in (MT_N - MT_M)..(MT_N - 1) {
            let y = (self.state[kk] & MT_UPPER_MASK) | (self.state[kk + 1] & MT_LOWER_MASK);

            self.state[kk] = self.state[kk - (MT_N - MT_M)]
                ^ (y >> 1)
                ^ if y & 1 != 0 { MT_MATRIX_A } else { 0 };
        }

        let y = (self.state[MT_N - 1] & MT_UPPER_MASK) | (self.state[0] & MT_LOWER_MASK);

        self.state[MT_N - 1] =
            self.state[MT_M - 1] ^ (y >> 1) ^ if y & 1 != 0 { MT_MATRIX_A } else { 0 };
    }

    fn temper(mut y: u32) -> u32 {
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^= y >> 18;
        y
    }

    pub fn next_movie_id(&mut self) -> u64 {
        let mut out = [0u8; 8];
        let mut pos: isize = 7;

        while pos >= 0 {
            self.twist();

            if self.index >= MT_N {
                self.index = 0;
            }

            let word = Self::temper(self.state[self.index]);

            self.index += 1;

            for shift in [0u32, 8, 16, 24] {
                let byte = ((word >> shift) & 0xFF) as u8 ^ MOVIE_ID_XOR;

                if byte == 0 {
                    continue;
                }

                out[pos as usize] = byte;
                pos -= 1;

                if pos < 0 {
                    break;
                }
            }
        }
        u64::from_be_bytes(out)
    }
}

pub fn is_valid_movie_id(movie_id: u64) -> bool {
    movie_id.to_be_bytes().iter().all(|b| *b != 0)
}

pub fn generate_movie_id() -> u64 {
    use rand::Rng as _;
    loop {
        let seed: u32 = rand::thread_rng().r#gen();
        let value = MovieIdGenerator::seeded(seed).next_movie_id();

        if is_valid_movie_id(value) {
            return value;
        }
    }
}

pub fn movie_id_from_seed(seed: u32) -> u64 {
    MovieIdGenerator::seeded(seed).next_movie_id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_movie_id_matches_reference() {
        assert_eq!(movie_id_from_seed(12345), 0x9630_E345_AABC_16A5);
        assert_eq!(movie_id_from_seed(1), 0x70BC_DD09_2D86_B362);
    }

    #[test]
    fn generated_ids_have_no_zero_byte() {
        for value in [movie_id_from_seed(1), movie_id_from_seed(0xFFFF_FFFF)] {
            assert!(is_valid_movie_id(value));
        }
    }
}
