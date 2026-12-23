//! Consent belongs to the local profile, never to a signed or preinstalled package.
use crate::component_file;
use std::{fs, io, path::Path};

const RECEIPT: &str = "agent-runtime-terms-v1.accepted";

fn has_receipt(root: &Path) -> bool {
    root.join(RECEIPT)
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && component_file::plain(&m) && m.len() == 0)
}

fn record(root: &Path) -> io::Result<()> {
    fs::create_dir_all(root)?;
    match fs::File::create_new(root.join(RECEIPT)) {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists && has_receipt(root) => Ok(()),
        Err(err) => Err(err),
    }
}

pub(super) fn accepted() -> bool {
    component_file::root().is_some_and(|p| has_receipt(&p))
}

pub(super) fn accept() -> io::Result<()> {
    let root = component_file::root().ok_or(io::ErrorKind::NotFound)?;
    record(&root)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_is_not_consent_and_receipts_do_not_overwrite_files() {
        let root = std::env::temp_dir().join(format!("voxnip-terms-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        assert!(!has_receipt(&root));
        record(&root).unwrap();
        record(&root).unwrap();
        assert!(has_receipt(&root));
        fs::write(root.join(RECEIPT), b"other data").unwrap();
        assert!(!has_receipt(&root));
        assert!(record(&root).is_err());
        assert_eq!(fs::read(root.join(RECEIPT)).unwrap(), b"other data");
        fs::remove_file(root.join(RECEIPT)).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
