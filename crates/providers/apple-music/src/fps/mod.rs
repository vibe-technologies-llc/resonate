pub mod cbcs;
pub mod ckc;
pub mod container;
pub mod crypto;
pub mod fields;
pub mod generator;
pub mod movieid;
pub mod rng;
pub mod session_key;
pub mod tables;
pub mod tllv;

pub use crate::Error as FpsError;

pub type Result<T> = std::result::Result<T, FpsError>;

pub(crate) fn bad(what: &'static str) -> FpsError {
    crate::Error::FpsBad(what)
}

pub(crate) fn read_array<const N: usize>(
    data: &[u8],
    offset: usize,
    what: &'static str,
) -> Result<[u8; N]> {
    let end = offset.checked_add(N).ok_or(bad(what))?;
    let slice = data.get(offset..end).ok_or(bad(what))?;
    slice.try_into().map_err(|_| bad(what))
}

pub(crate) fn read_u32_be(data: &[u8], offset: usize, what: &'static str) -> Result<u32> {
    Ok(u32::from_be_bytes(read_array::<4>(data, offset, what)?))
}

pub(crate) fn read_u64_be(data: &[u8], offset: usize, what: &'static str) -> Result<u64> {
    Ok(u64::from_be_bytes(read_array::<8>(data, offset, what)?))
}
