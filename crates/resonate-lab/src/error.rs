use std::result;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("no lab scene is named {asked}")]
    NoSuchScene { asked: String },

    #[error("a cover of {side} pixels a side could not be written as a PNG")]
    Cover {
        side: u32,
        #[source]
        source: Box<png::EncodingError>,
    },
}

pub type Result<T> = result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
