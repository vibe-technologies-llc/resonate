pub trait ByteRng {
    fn bytes(&mut self, n: usize) -> Vec<u8>;
}

pub struct OsRng;

impl ByteRng for OsRng {
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        use rand::RngCore as _;

        let mut buffer = vec![0u8; n];

        rand::thread_rng().fill_bytes(&mut buffer);
        buffer
    }
}

pub struct FixedRng {
    pub fill: u8,
}

impl ByteRng for FixedRng {
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        vec![self.fill; n]
    }
}

pub fn rand_int(rng: &mut dyn ByteRng, lo: usize, hi: usize) -> usize {
    let span = hi - lo + 1;

    if span <= 1 {
        return lo;
    }

    let raw = rng.bytes(4);
    let value = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]);
    lo + (value as usize % span)
}
