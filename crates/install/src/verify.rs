//! Checks a download against the size and hash its source lists (ADR-0013).

use std::io::Read;
use std::path::Path;

use addonium_sources::{FileHash, HashAlgorithm};
use sha1::Digest;

use crate::InstallError;

/// Checks the file's size and hash, where the source gave them.
pub(crate) fn check(
    file: &Path,
    size: Option<u64>,
    hash: Option<&FileHash>,
) -> Result<(), InstallError> {
    let actual = std::fs::metadata(file)
        .map_err(|e| InstallError::io("reading the download", &e))?
        .len();
    if let Some(expected) = size
        && expected != actual
    {
        return Err(InstallError::Corrupt(format!(
            "its size is {actual} bytes, but the source lists {expected}"
        )));
    }
    if let Some(expected) = hash {
        let found = match expected.algorithm {
            HashAlgorithm::Sha1 => hex_of::<sha1::Sha1>(file)?,
            HashAlgorithm::Sha256 => hex_of::<sha2::Sha256>(file)?,
        };
        if found != expected.hex {
            return Err(InstallError::Corrupt(
                "its checksum doesn't match the one the source lists".to_owned(),
            ));
        }
    }
    Ok(())
}

fn hex_of<D: Digest>(file: &Path) -> Result<String, InstallError> {
    let mut f =
        std::fs::File::open(file).map_err(|e| InstallError::io("reading the download", &e))?;
    let mut digest = D::new();
    let mut buf = vec![0_u8; 64 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| InstallError::io("reading the download", &e))?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_size_and_hashes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("f.zip");
        std::fs::write(&file, b"abc").expect("write");
        let sha1 = FileHash::new(
            HashAlgorithm::Sha1,
            "a9993e364706816aba3e25717850c26c9cd0d89d",
        );
        let sha256 = FileHash::new(
            HashAlgorithm::Sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        );
        assert!(check(&file, Some(3), sha1.as_ref()).is_ok());
        assert!(check(&file, None, sha256.as_ref()).is_ok());
        assert!(check(&file, None, None).is_ok(), "nothing to check");
        assert!(matches!(
            check(&file, Some(4), None),
            Err(InstallError::Corrupt(_))
        ));
        let wrong = FileHash::new(HashAlgorithm::Sha1, &"0".repeat(40));
        assert!(matches!(
            check(&file, Some(3), wrong.as_ref()),
            Err(InstallError::Corrupt(_))
        ));
    }
}
