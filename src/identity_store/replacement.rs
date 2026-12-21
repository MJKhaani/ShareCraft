//! Explicit device-key replacement. Ordinary creation remains no-clobber.
use super::*;

/// Publish a freshly encrypted key only after keeping an independent, private
/// copy of the previous encrypted file. Never modify a keychain entry here.
pub fn replace_with_backup(
    path: &Path,
    expected_slot: &str,
    key: &SigningKey,
    passphrase: &[u8],
) -> io::Result<String> {
    let original = read_identity(path)?;
    if slot_for(&original) != expected_slot {
        return Err(err(
            "Identity changed. Restart ShareCraft before creating a new identity.",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| err("Missing identity directory"))?;
    let encrypted = seal(key, passphrase)?;
    let mut next = tempfile::NamedTempFile::new_in(parent)?;
    next.write_all(&encrypted)?;
    next.as_file().sync_all()?;
    let mut backup = tempfile::Builder::new()
        .prefix("identity-backup-")
        .suffix(".scid")
        .tempfile_in(parent)?;
    backup.write_all(&original)?;
    backup.as_file().sync_all()?;
    if read_identity(backup.path())? != original || read_identity(path)? != original {
        return Err(err(
            "Identity changed while preparing the backup. Restart ShareCraft.",
        ));
    }
    backup.keep().map_err(|e| e.error)?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    next.persist(path).map_err(|e| e.error)?;
    Ok(slot_for(&encrypted))
}

#[test]
fn backup_and_new_identity_are_independently_unlockable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("identity.scid");
    let first = crate::identity();
    let second = crate::identity();
    let slot = save_new_with_slot(&path, &first, b"original passphrase").unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(replace_with_backup(&path, "stale", &second, b"new passphrase").is_err());
    assert!(replace_with_backup(&path, &slot, &second, b"short").is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    let new_slot = replace_with_backup(&path, &slot, &second, b"new passphrase").unwrap();
    assert_ne!(new_slot, slot);
    assert_eq!(credential_slot(&path).unwrap(), new_slot);
    let backup = dir
        .path()
        .read_dir()
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p != &path)
        .unwrap();
    assert_eq!(fs::read(&backup).unwrap(), bytes);
    assert_eq!(
        crate::public_id(&load(&backup, b"original passphrase").unwrap()),
        crate::public_id(&first)
    );
    assert_eq!(
        crate::public_id(&load(&path, b"new passphrase").unwrap()),
        crate::public_id(&second)
    );
}
