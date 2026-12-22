//! Password-protected, explicitly initialized portable identity storage.
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, ChaCha20Poly1305, Nonce};
use k256::ecdsa::SigningKey;
use rand_core::{OsRng, RngCore};
use std::{fs, io::{self, Read, Write}, path::{Path, PathBuf}};
use zeroize::Zeroizing;

mod replacement;
pub use replacement::replace_with_backup;

#[derive(Debug)]
pub struct UnlockFailed;
impl std::fmt::Display for UnlockFailed {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("wrong passphrase or damaged identity")}
}
impl std::error::Error for UnlockFailed {}

const MAGIC: &[u8; 8] = b"SCIDv001";
const HEADER: usize = 36;
const LENGTH: usize = HEADER + 32 + 16;

fn err(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s) }
fn derive(password: &[u8], salt: &[u8]) -> io::Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| err("identity KDF configuration"))?;
    let mut key = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, &mut *key).map_err(|_| err("identity KDF failed"))?;
    Ok(key)
}
pub fn seal(key: &SigningKey, password: &[u8]) -> io::Result<Vec<u8>> {
    if password.len() < 12 { return Err(err("use a passphrase of at least 12 bytes")); }
    let mut out = Vec::with_capacity(LENGTH);
    out.extend_from_slice(MAGIC);
    let mut random = [0; 28];
    OsRng.fill_bytes(&mut random);
    out.extend_from_slice(&random);
    let derived = derive(password, &out[8..24])?;
    let cipher = ChaCha20Poly1305::new_from_slice(&*derived).map_err(|_| err("identity cipher"))?;
    let raw = Zeroizing::new(<[u8;32]>::from(key.to_bytes()));
    let encrypted = cipher.encrypt(Nonce::from_slice(&out[24..36]), Payload { msg: &*raw, aad: &out })
        .map_err(|_| err("identity encryption failed"))?;
    out.extend_from_slice(&encrypted);
    Ok(out)
}
pub fn open(data: &[u8], password: &[u8]) -> io::Result<SigningKey> {
    if data.len() != LENGTH || &data[..8] != MAGIC { return Err(err("unknown or damaged identity format")); }
    let derived = derive(password, &data[8..24])?;
    let cipher = ChaCha20Poly1305::new_from_slice(&*derived).map_err(|_| err("identity cipher"))?;
    let raw = Zeroizing::new(cipher.decrypt(Nonce::from_slice(&data[24..36]), Payload { msg: &data[HEADER..], aad: &data[..HEADER] })
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData,UnlockFailed))?);
    SigningKey::from_slice(raw.as_slice()).map_err(|_| err("invalid decrypted identity"))
}
pub fn default_path() -> io::Result<PathBuf> {
    if let Some(p) = std::env::var_os("SHARECRAFT_IDENTITY") {
        if !p.is_empty() { return Ok(PathBuf::from(p)); }
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| err("HOME unavailable; set SHARECRAFT_IDENTITY"));
    let root = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).ok_or_else(|| err("APPDATA unavailable; set SHARECRAFT_IDENTITY"))?.join("ShareCraft")
    } else if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support/ShareCraft")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").filter(|p| !p.is_empty()).map(PathBuf::from)
            .map(Ok).unwrap_or_else(|| home().map(|p| p.join(".config")))?.join("sharecraft")
    };
    Ok(root.join("identity.scid"))
}
pub fn save_new(path: &Path, key: &SigningKey, password: &[u8]) -> io::Result<()> {
    save_new_with_slot(path,key,password).map(|_|())
}
/// Return the slot derived from the exact newly published encrypted snapshot.
pub fn save_new_with_slot(path:&Path,key:&SigningKey,password:&[u8])->io::Result<String>{
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let encrypted=seal(key,password)?;
    file.write_all(&encrypted)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(slot_for(&encrypted))
}
fn read_identity(path: &Path) -> io::Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() != LENGTH as u64 {
        return Err(err("identity must be a regular encrypted file"));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take((LENGTH + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len()!=LENGTH || &bytes[..8]!=MAGIC { return Err(err("unknown or damaged identity format")); }
    Ok(bytes)
}
/// Copy only the encrypted snapshot that was unlocked by the current session.
pub fn export_encrypted(path:&Path,expected_slot:&str,directory:&Path)->io::Result<()>{
    let encrypted=read_identity(path)?;
    if slot_for(&encrypted)!=expected_slot{return Err(err("identity changed since unlock"));}
    let mut file=tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(&encrypted)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(directory.join("ShareCraft-identity.scid")).map_err(|e|e.error)?;
    Ok(())
}
/// Restore to a vacant slot only. Authenticate the backup before creating anything.
pub fn restore_new(source:&Path,destination:&Path,password:&[u8])->io::Result<(SigningKey,String)>{
    let key=load(source,password)?;
    let slot=save_new_with_slot(destination,&key,password)?;
    Ok((key,slot))
}
pub fn load(path: &Path, password: &[u8]) -> io::Result<SigningKey> {
    load_with_slot(path,password).map(|(key,_)|key)
}
/// Read once so the key and credential slot cannot refer to different files.
pub fn load_with_slot(path:&Path,password:&[u8])->io::Result<(SigningKey,String)>{
    let bytes=read_identity(path)?;
    Ok((open(&bytes,password)?,slot_for(&bytes)))
}
/// Nonsecret, unique keychain slot based on the random salt in this encrypted file.
/// A different identity file cannot accidentally reuse an earlier credential.
pub fn credential_slot(path:&Path)->io::Result<String>{
    let bytes=read_identity(path)?;
    Ok(slot_for(&bytes))
}
fn slot_for(bytes:&[u8])->String{
    let salt=bytes[8..24].iter().map(|b|format!("{b:02x}")).collect::<String>();
    format!("https://sharecraft.local/identity/{salt}")
}
/// Validate the exact encrypted snapshot and running identity before storing an unlock secret.
pub fn verify_unlock_credential(path:&Path,slot:&str,expected_peer:&str,password:&[u8])->io::Result<()>{
    if !(12..=1024).contains(&password.len()){return Err(err("invalid unlock credential length"));}
    let bytes=read_identity(path)?;
    if slot_for(&bytes)!=slot{return Err(err("identity credential slot changed"));}
    if crate::public_id(&open(&bytes,password)?)!=expected_peer{return Err(err("identity changed"));}
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_identity_roundtrip_and_tamper() {
        let key = crate::identity();
        let password = b"correct horse battery staple";
        let mut bytes = seal(&key, password).unwrap();
        assert_eq!(bytes.len(), LENGTH);
        assert_eq!(crate::public_id(&open(&bytes, password).unwrap()), crate::public_id(&key));
        assert!(open(&bytes, b"incorrect password").is_err());
        bytes[HEADER] ^= 1;
        assert!(open(&bytes, password).is_err());
    }
    #[test]
    fn credential_slots_are_stable_and_distinct() {
        let dir=tempfile::tempdir().unwrap();
        let a=dir.path().join("a");let b=dir.path().join("b");
        let key=crate::identity();let pass=b"test passphrase long enough";
        save_new(&a,&key,pass).unwrap();save_new(&b,&key,pass).unwrap();
        assert_eq!(credential_slot(&a).unwrap(),credential_slot(&a).unwrap());
        assert_ne!(credential_slot(&a).unwrap(),credential_slot(&b).unwrap());
        assert!(credential_slot(&dir.path().join("absent")).is_err());
    }
    #[test]
    fn unlock_enrollment_is_bound_to_identity_and_passphrase(){
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("identity");
        let key=crate::identity();let pass=b"test passphrase long enough";
        save_new(&path,&key,pass).unwrap();
        let slot=credential_slot(&path).unwrap();let peer=crate::public_id(&key);
        assert!(verify_unlock_credential(&path,&slot,&peer,pass).is_ok());
        assert!(verify_unlock_credential(&path,&slot,&peer,b"wrong passphrase").is_err());
        assert!(verify_unlock_credential(&path,&slot,"other",pass).is_err());
        assert!(verify_unlock_credential(&path,"different slot",&peer,pass).is_err());
    }
    #[test]
    fn backup_checks_session_and_never_replaces(){
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("identity.scid");
        let backup=dir.path().join("ShareCraft-identity.scid");
        let pass=b"test passphrase long enough";
        let key=crate::identity();
        let slot=save_new_with_slot(&path,&key,pass).unwrap();
        assert!(export_encrypted(&path,"wrong",dir.path()).is_err());
        assert!(!backup.exists());
        export_encrypted(&path,&slot,dir.path()).unwrap();
        assert_eq!(fs::read(&path).unwrap(),fs::read(&backup).unwrap());
        let restored=dir.path().join("restored.scid");
        assert!(restore_new(&backup,&restored,b"incorrect password").is_err());
        assert!(!restored.exists());
        let (restored_key,new_slot)=restore_new(&backup,&restored,pass).unwrap();
        assert_ne!(new_slot,slot);
        assert_eq!(credential_slot(&restored).unwrap(),new_slot);
        assert_eq!(restored_key.verifying_key(),key.verifying_key());
        assert!(restore_new(&backup,&path,pass).is_err());
        assert_eq!(credential_slot(&path).unwrap(),slot);
        fs::write(&backup,b"keep").unwrap();
        assert!(export_encrypted(&path,&slot,dir.path()).is_err());
        assert_eq!(fs::read(backup).unwrap(),b"keep");
    }
    #[test]
    fn save_does_not_replace_existing_identity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity");
        fs::write(&path, b"existing").unwrap();
        assert!(save_new(&path, &crate::identity(), b"test passphrase long enough").is_err());
        assert_eq!(fs::read(path).unwrap(), b"existing");
    }
}
