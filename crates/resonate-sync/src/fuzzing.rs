use crate::{party::read_a_range, stun::binding_answer};

pub fn read_a_stun_answer(datagram: &[u8]) {
    let _ = binding_answer(datagram);
}

pub fn read_a_partys_range(bytes: &[u8]) {
    read_a_range(bytes);
}
