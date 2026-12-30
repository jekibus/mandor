//! Only one Mandor per data folder. Two would overwrite each other's list of leaders and workers.

use std::fs::{self, File, TryLockError};
use std::path::Path;

use anyhow::{Context, Result, bail};

/// Keep the file until Mandor ends. The system releases it, also after a crash.
pub fn only(base: &Path) -> Result<File> {
    fs::create_dir_all(base)?;
    let file = File::create(base.join("mandor.lock")).context("cannot open mandor.lock")?;
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => bail!(
            "Mandor is already open in another terminal.\n\
             For another project, click [F5 NEW] there to add a leader."
        ),
        // A disk without locks is no reason to refuse.
        Ok(()) | Err(TryLockError::Error(_)) => Ok(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_second_one_until_the_first_ends() {
        let base = crate::tests::temp_dir().join("data");
        let first = only(&base).unwrap();
        let error = only(&base).unwrap_err().to_string();
        assert!(error.contains("already open"), "{error}");
        drop(first);
        // A program that another test starts right now holds a copy for a moment.
        crate::tests::wait("the lock is free", || only(&base).is_ok());
    }
}
