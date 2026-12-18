#[cfg(any(target_os = "linux", target_os = "android"))]
mod error;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod heap;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod lease;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub use crate::heap::{BLOCKS_MAPPED_FROM, map_large_blocks_alone};
#[cfg(any(target_os = "linux", target_os = "android"))]
pub use crate::{
    error::{Error, LeaseOp, Result},
    lease::Lease,
};
