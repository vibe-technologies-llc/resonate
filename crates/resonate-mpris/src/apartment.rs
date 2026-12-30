use crate::{Error, Result, WindowsOp};

pub(crate) fn enter_the_apartment() -> Result<()> {
    windows::core::init_mta().map_err(|source| Error::windows(WindowsOp::Enter, source))
}
