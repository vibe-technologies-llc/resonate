use std::io;

use resonate_audio::{Error, Operation};
use wasapi::WasapiError;

pub(crate) fn enter_the_apartment() {
    let _ = wasapi::initialize_mta();
}

pub(crate) fn backend_error(op: Operation, source: WasapiError) -> Error {
    Error::Backend {
        op,
        source: io::Error::other(source),
    }
}

pub(crate) fn initialize_error(op: Operation, error: WasapiError) -> Error {
    match error {
        WasapiError::UnsupportedFormat => Error::FormatRefused,
        other => backend_error(op, other),
    }
}
