use crate::{Error, Result, WindowsOp};

pub(crate) fn enter_the_apartment() -> Result<()> {
    wasapi::initialize_mta()
        .ok()
        .map_err(|source| Error::windows(WindowsOp::Enter, source))
}
