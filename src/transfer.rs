//! Bounded v2 file requests and private receive directories. No peer-controlled overwrite.
pub(crate) mod resume;
use crate::{envelope, Session, MAX_MESSAGE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::{HashMap, HashSet}, fs::{self, File, OpenOptions}, io::{self, Read, Write}, path::{Path, PathBuf}, time::UNIX_EPOCH};

pub const MAX_FILES: usize = 1024;
pub const MAX_TOTAL: u64 = 10 * 1024 * 1024 * 1024;
const MAX_DEPTH: usize = 32;
const MAX_NODES: usize = 4096;
const CHUNK: usize = 256 * 1024;
fn invalid(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData,s) }
#[derive(Clone, Debug, Serialize, Deserialize,PartialEq,Eq)]
pub struct FileInfo {
    pub filename: String, pub size: u64,
    pub last_modified: u64, pub permissions: String,
}
#[derive(Clone,Debug, Serialize, Deserialize)]
pub struct Request {
    pub files: Vec<FileInfo>,
    pub supported_compressions: Vec<String>,
    #[serde(default)] pub ios_live_photos: Vec<Value>,
}
fn validate_component(s: &str) -> io::Result<()> {
    if s.is_empty() || s == "." || s == ".." || s.len() > 255 || s.encode_utf16().count() > 255 ||
        s.ends_with('.') || s.ends_with(' ') || s.chars().any(|c| c.is_control() || "\\/:*?\"<>|".contains(c)) {
        return Err(invalid("unsafe filename component"));
    }
    let stem = s.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    if matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$") ||
        ["COM","LPT"].iter().any(|p| stem.strip_prefix(*p).is_some_and(|n| matches!(n,"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"))) {
        return Err(invalid("reserved Windows filename"));
    }
    Ok(())
}
pub fn validate_path(s: &str) -> io::Result<Vec<&str>> {
    if s.len() > 1024 { return Err(invalid("filename too long")); }
    let parts: Vec<_> = s.split('/').collect();
    if parts.len() > MAX_DEPTH { return Err(invalid("directory nesting limit")); }
    for p in &parts { validate_component(p)?; }
    Ok(parts)
}
impl Request {
    pub fn validate(&self) -> io::Result<u64> {
        if self.files.is_empty() || self.files.len() > MAX_FILES { return Err(invalid("invalid file count")); }
        if !self.supported_compressions.iter().any(|v| v == "none") { return Err(invalid("uncompressed transfer unavailable")); }
        let mut total = 0u64;
        let mut files = HashSet::new();
        let mut dirs = HashMap::<String,String>::new();
        for info in &self.files {
            let parts = validate_path(&info.filename)?;
            total = total.checked_add(info.size).filter(|n| *n <= MAX_TOTAL).ok_or_else(||invalid("transfer size limit"))?;
            let folded = info.filename.to_lowercase();
            if !files.insert(folded.clone()) || dirs.contains_key(&folded) { return Err(invalid("duplicate or conflicting file path")); }
            for i in 1..parts.len() {
                let dir = parts[..i].join("/");
                let k = dir.to_lowercase();
                if files.contains(&k) { return Err(invalid("file conflicts with directory")); }
                if let Some(previous) = dirs.insert(k,dir.clone()) {
                    if previous != dir { return Err(invalid("case-colliding directory names")); }
                }
            }
        }
        Ok(total)
    }
    pub fn parse(value: Value) -> io::Result<Self> {
        let request: Self = serde_json::from_value(value).map_err(|_|invalid("invalid file request"))?;
        request.validate()?; Ok(request)
    }
}
pub struct SendPlan { pub request: Request, paths: Vec<PathBuf>, stamps: Vec<SourceStamp> }
#[derive(Debug)]
pub(crate) struct SourceChanged;
impl std::fmt::Display for SourceChanged {
    fn fmt(&self, f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        f.write_str("source changed after selection")
    }
}
impl std::error::Error for SourceChanged {}
#[derive(PartialEq, Eq)]
struct SourceStamp {
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
}
impl SourceStamp {
    fn read(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            modified: meta.modified().ok(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
        }
    }
    fn verify(&self, meta: &fs::Metadata, size: u64) -> io::Result<()> {
        if !safe_local(meta) || !meta.is_file() || meta.len()!=size || *self!=Self::read(meta) {
            return Err(io::Error::new(io::ErrorKind::InvalidData,SourceChanged));
        }
        Ok(())
    }
}
fn safe_local(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() { return false; }
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return false; }
    }
    meta.is_file() || meta.is_dir()
}
impl SendPlan {
    pub fn build(paths: &[PathBuf]) -> io::Result<Self> {
        Self::build_checked(paths, || Ok(()))
    }
    /// Cooperative cancellation between filesystem calls, before any connection.
    pub fn build_checked(paths: &[PathBuf], check: impl Fn() -> io::Result<()>) -> io::Result<Self> {
        let mut plan = Self { request: Request { files: Vec::new(), supported_compressions: vec!["none".into()], ios_live_photos: Vec::new() }, paths: Vec::new(), stamps: Vec::new() };
        let mut nodes = 0;
        for path in paths {
            let name = path.file_name().and_then(|p| p.to_str()).ok_or_else(||invalid("provide a named UTF-8 file or directory"))?;
            validate_component(name)?;
            plan.walk(path,name.to_owned(),1,&mut nodes,&check)?;
        }
        check()?;
        plan.request.validate()?;
        Ok(plan)
    }
    fn walk(&mut self,path: &Path,name: String,depth: usize,nodes: &mut usize,check:&dyn Fn()->io::Result<()>) -> io::Result<()> {
        check()?;
        *nodes += 1;
        if depth > MAX_DEPTH || *nodes > MAX_NODES { return Err(invalid("source tree exceeds traversal limit")); }
        validate_path(&name)?;
        let meta = fs::symlink_metadata(path)?;
        if !safe_local(&meta) { return Err(invalid("symlinks, reparse points and special files are unsupported")); }
        if meta.is_dir() {
            let mut entries = Vec::new();
            for entry in fs::read_dir(path)? {
                check()?;
                if entries.len() >= MAX_NODES { return Err(invalid("directory entry limit")); }
                entries.push(entry?);
            }
            entries.sort_by_key(|e|e.file_name());
            for entry in entries {
                let child = entry.file_name().into_string().map_err(|_|invalid("non-UTF-8 filename"))?;
                validate_component(&child)?;
                self.walk(&entry.path(),format!("{name}/{child}"),depth+1,nodes,check)?;
            }
        } else {
            if self.paths.len() >= MAX_FILES { return Err(invalid("source file count exceeds limit")); }
            let modified = meta.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map_or(0,|d|d.as_secs());
            self.request.files.push(FileInfo { filename:name,size:meta.len(),last_modified:modified,permissions:"644".into() });
            self.stamps.push(SourceStamp::read(&meta));
            self.paths.push(path.to_owned());
        }
        Ok(())
    }
    pub fn offer(&self) -> Value { envelope("file_send_request",serde_json::to_value(&self.request).expect("serializable metadata")) }
    pub fn stream<S:Read+Write>(&self, session: &mut Session<S>, progress: impl FnMut(u64,u64)) -> io::Result<()> {
        self.stream_from(session,0,progress)
    }
    pub(crate) fn stream_from<S:Read+Write>(&self,session:&mut Session<S>,offset:u64,mut progress:impl FnMut(u64,u64))->io::Result<()>{
        use std::io::{Seek,SeekFrom};
        let total = self.request.validate()?;
        if offset>total || self.paths.len()!=self.request.files.len(){return Err(invalid("invalid stream plan"));}
        let mut done=offset;let mut skip=offset;
        let mut buffer = vec![0;CHUNK];
        progress(done,total);
        for ((info,path),stamp) in self.request.files.iter().zip(&self.paths).zip(&self.stamps) {
            stamp.verify(&fs::symlink_metadata(path)?,info.size)?;
            let mut file = File::open(path)?;
            stamp.verify(&file.metadata()?,info.size)?;
            let prefix=skip.min(info.size);skip-=prefix;
            if prefix>0{file.seek(SeekFrom::Start(prefix))?;}
            let mut remaining = info.size-prefix;
            while remaining > 0 {
                let n = remaining.min(CHUNK as u64) as usize;
                file.read_exact(&mut buffer[..n])?;
                // Withhold the final chunk if the open file changed while reading.
                if remaining==n as u64 { stamp.verify(&file.metadata()?,info.size)?; }
                session.send(&buffer[..n])?;
                remaining -= n as u64; done += n as u64; progress(done,total);
            }
            if file.read(&mut buffer[..1])? != 0 { return Err(invalid("source grew during transfer")); }
        }
        Ok(())
    }
}
pub struct Staged { directory: tempfile::TempDir, _lease:Option<File>, request: Request }
impl Staged {
    /// Root must be a user-controlled local directory; do not choose a shared writable root.
    pub fn prepare(root: &Path, request: Request) -> io::Result<Self> {
        request.validate()?;
        let meta = fs::symlink_metadata(root)?;
        if !meta.is_dir() || !safe_local(&meta) { return Err(invalid("destination must be an existing trusted directory")); }
        let directory = tempfile::Builder::new().prefix("ShareCraft-transfer-").tempdir_in(root)?;
        #[cfg(unix)] {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(directory.path(),fs::Permissions::from_mode(0o700))?;
        }
        // Hold an exclusive batch lease before exposing .partial. TempDir
        // cleanup runs before the lease closes so recovery cannot race it.
        let mut options=OpenOptions::new();options.read(true).write(true).create_new(true);
        #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
        let lock_path=directory.path().join(".receive.lock");
        let lease=options.open(&lock_path)?;
        let lease=match lease.try_lock(){
            Ok(())=>Some(lease),
            Err(std::fs::TryLockError::Error(e)) if e.kind()==io::ErrorKind::Unsupported=>{
                // Preserve transfers on filesystems without a lock primitive,
                // but never mark those batches as eligible for quarantine.
                drop(lease);fs::remove_file(&lock_path)?;None
            }
            Err(e)=>return Err(lock_error(e)),
        };
        let stage=Self{directory,_lease:lease,request};
        // Reserve every path before accepting. Exclusive file creation catches filesystem aliases.
        let partial = stage.directory.path().join(".partial");
        fs::create_dir(&partial)?;
        let mut created_dirs = HashSet::new();
        for info in &stage.request.files {
            let parts = validate_path(&info.filename)?;
            let mut dest = partial.clone();
            for part in &parts[..parts.len()-1] {
                dest.push(part);
                if created_dirs.insert(dest.clone()) { fs::create_dir(&dest)?; }
            }
            dest.push(parts[parts.len()-1]);
            let mut options = OpenOptions::new(); options.write(true).create_new(true);
            #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
            options.open(dest)?;
        }
        Ok(stage)
    }
    /// On any error the staging tree is deleted by TempDir. A successful batch keeps
    /// its unique directory; v2 has no final delivery acknowledgement.
    pub fn receive<S:Read+Write>(self, session: &mut Session<S>, progress: impl FnMut(u64,u64)) -> io::Result<PathBuf> {
        self.read_from(session,0,progress)?;
        self.publish()
    }
    fn read_from<S:Read+Write>(&self,session:&mut Session<S>,offset:u64,mut progress:impl FnMut(u64,u64))->io::Result<()> {
        let total = self.request.validate()?;
        let mut done=offset;let mut skip=offset;
        progress(done,total);
        for info in &self.request.files {
            let mut dest = self.directory.path().join(".partial");
            for component in validate_path(&info.filename)? { dest.push(component); }
            let meta = fs::symlink_metadata(&dest)?;
            let prefix=skip.min(info.size);skip-=prefix;
            if !meta.is_file() || !safe_local(&meta) || meta.len() != prefix { return Err(invalid("staging path changed")); }
            let mut file = OpenOptions::new().append(true).open(dest)?;
            let mut remaining = info.size-prefix;
            while remaining > 0 {
                let bytes = session.receive()?;
                if bytes.is_empty() || bytes.len() > MAX_MESSAGE || bytes.len() as u64 > remaining {
                    return Err(invalid("empty or oversized file chunk"));
                }
                file.write_all(&bytes)?;
                remaining -= bytes.len() as u64; done += bytes.len() as u64; progress(done,total);
            }
            file.sync_all()?;
        }
        Ok(())
    }
    fn publish(self)->io::Result<PathBuf>{
        // Publish the entire payload with one same-directory rename inside the
        // exclusively created batch wrapper. A crash before rename leaves .partial.
        fs::rename(self.directory.path().join(".partial"), self.directory.path().join("files"))?;
        #[allow(deprecated)]
        let path = self.directory.into_path();
        Ok(path.join("files"))
    }
}
pub fn reply(accept: bool) -> Value {
    envelope("file_send_request_reply",json!({"accept":accept,"compression":"none"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::{TcpListener,TcpStream},time::Duration};
    fn request(names: &[(&str,u64)]) -> Request {
        Request { files:names.iter().map(|(n,s)|FileInfo{filename:n.to_string(),size:*s,last_modified:0,permissions:"777".into()}).collect(),supported_compressions:vec!["none".into()],ios_live_photos:vec![] }
    }
    #[test] fn unsafe_paths_and_collisions() {
        for bad in ["../a","/etc/passwd","a//b","a/./b","C:/file","a\\b","NUL.txt","LPT².txt","a:stream","x. ","a/\u{0000}"] {
            assert!(validate_path(bad).is_err(),"{bad:?}");
        }
        for names in [vec![("A",1),("a",1)],vec![("a",1),("a/b",1)],vec![("a/b",1),("a",1)],vec![("A/b",1),("a/c",1)]] {
            assert!(request(&names).validate().is_err());
        }
        assert!(request(&[("a",MAX_TOTAL+1)]).validate().is_err());
        assert!(validate_path("پوشه/فایل.txt").is_ok());
    }
    #[test] fn staging_is_unique_and_cleans_on_drop() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("same"),b"original").unwrap();
        let staged = Staged::prepare(root.path(),request(&[("same",3),("dir/empty",0)])).unwrap();
        let path = staged.directory.path().to_owned();
        assert!(path.join(".partial/dir/empty").is_file());
        assert!(!path.join("files").exists());
        drop(staged);
        assert!(!path.exists());
        assert_eq!(fs::read(root.path().join("same")).unwrap(),b"original");
    }
    #[test] fn planner_stops_enumeration_and_detects_same_size_edits() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("item");
        fs::write(&path,b"one").unwrap();
        let calls=std::cell::Cell::new(0);
        let result=SendPlan::build_checked(&[dir.path().to_owned()],||{
            calls.set(calls.get()+1);
            if calls.get()==2 {return Err(io::ErrorKind::Interrupted.into());}
            Ok(())
        });
        assert_eq!(result.err().unwrap().kind(),io::ErrorKind::Interrupted);
        let plan=SendPlan::build(std::slice::from_ref(&path)).unwrap();
        fs::write(&path,b"two").unwrap();
        File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH+std::time::Duration::from_secs(1000000000)).unwrap();
        assert!(plan.stamps[0].verify(&fs::metadata(path).unwrap(),3).is_err());
    }
    #[test] fn encrypted_directory_roundtrip() {
        let source = tempfile::tempdir().unwrap();
        let folder = source.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let content = vec![42;CHUNK+123];
        fs::write(folder.join("data"),&content).unwrap();
        fs::write(folder.join("empty"),[]).unwrap();
        let plan = SendPlan::build(&[folder]).unwrap();
        let dest = tempfile::tempdir().unwrap();
        let root = dest.path().to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let key = crate::identity(); let id = crate::public_id(&key);
        let worker = std::thread::spawn(move || {
            let (s,_) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
            let mut session = Session::handshake(s,&key,false,None).unwrap();
            let offer = session.receive_json().unwrap();
            let req = Request::parse(offer["data"].clone()).unwrap();
            let stage = Staged::prepare(&root,req).unwrap();
            session.send_json(&reply(true)).unwrap();
            stage.receive(&mut session,|_,_|{}).unwrap()
        });
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        let mut session = Session::handshake(s,&crate::identity(),true,Some(&id)).unwrap();
        session.send_json(&plan.offer()).unwrap();
        assert_eq!(session.receive_json().unwrap()["data"]["accept"],true);
        plan.stream(&mut session,|_,_|{}).unwrap();
        let out = worker.join().unwrap();
        assert_eq!(fs::read(out.join("folder/data")).unwrap(),content);
        assert_eq!(fs::metadata(out.join("folder/empty")).unwrap().len(),0);
        assert!(!out.parent().unwrap().join(".partial").exists());
    }
    #[test] fn oversized_chunk_discards_batch() {
        let root = tempfile::tempdir().unwrap();
        let stage = Staged::prepare(root.path(),request(&[("x",1)])).unwrap();
        let path = stage.directory.path().to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let (s,_) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut session = Session::handshake(s,&crate::identity(),false,None).unwrap();
            assert!(stage.receive(&mut session,|_,_|{}).is_err());
        });
        let s = TcpStream::connect(addr).unwrap();
        let mut session = Session::handshake(s,&crate::identity(),true,None).unwrap();
        session.send(&[1,2]).unwrap();
        worker.join().unwrap();
        assert!(!path.exists());
    }
}

/// Non-destructive inventory: never delete a potentially active or completed batch.
pub fn incomplete_batches(root: &Path) -> io::Result<Vec<PathBuf>> {
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() || !safe_local(&meta) { return Err(invalid("invalid recovery root")); }
    let mut out = Vec::new();
    for item in fs::read_dir(root)? {
        let item = item?;
        if !item.file_name().to_string_lossy().starts_with("ShareCraft-transfer-") { continue; }
        let m = fs::symlink_metadata(item.path())?;
        if !m.is_dir() || !safe_local(&m) { continue; }
        let path = item.path();
        let partial = fs::symlink_metadata(path.join(".partial"));
        let complete = fs::symlink_metadata(path.join("files"));
        if partial.is_ok_and(|m| m.is_dir() && safe_local(&m)) &&
            complete.is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// Read-only filesystem inventory. A partial batch can be active or abandoned;
/// a published directory indicates the staging rename happened, not integrity
/// verification of files currently on disk.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum BatchStatus { Published, IncompleteOrActive, Quarantined }
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Batch { pub directory:PathBuf, pub status:BatchStatus }
#[derive(Debug)]
pub struct BatchInventory { pub batches:Vec<Batch>, pub scanned:usize, pub limited:bool }
const INVENTORY_SCAN_LIMIT:usize=8192;
const INVENTORY_BATCH_LIMIT:usize=256;
fn real_directory(path:&Path)->io::Result<bool>{
    match fs::symlink_metadata(path){
        Ok(m)=>Ok(m.is_dir()&&safe_local(&m)),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(e),
    }
}
fn absent(path:&Path)->io::Result<bool>{
    match fs::symlink_metadata(path){
        Ok(_)=>Ok(false),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(true),
        Err(e)=>Err(e),
    }
}
fn batch_status(root:&Path,directory:&Path)->io::Result<Option<BatchStatus>>{
    if directory.parent()!=Some(root)||!directory.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("ShareCraft-transfer-")&&n.len()>"ShareCraft-transfer-".len()){
        return Ok(None);
    }
    if !real_directory(directory)?{return Ok(None);}
    let files=directory.join("files");let partial=directory.join(".partial");let quarantine=directory.join(".quarantined");
    if real_directory(&files)?&&absent(&partial)?&&absent(&quarantine)?{Ok(Some(BatchStatus::Published))}
    else if real_directory(&partial)?&&absent(&files)?&&absent(&quarantine)?{Ok(Some(BatchStatus::IncompleteOrActive))}
    else if real_directory(&quarantine)?&&absent(&files)?&&absent(&partial)?{Ok(Some(BatchStatus::Quarantined))}
    else{Ok(None)}
}
pub fn batch_inventory(root:&Path)->io::Result<BatchInventory>{
    if !real_directory(root)?{return Err(invalid("invalid inventory root"));}
    let root=fs::canonicalize(root)?;
    let mut result=BatchInventory{batches:Vec::new(),scanned:0,limited:false};
    for entry in fs::read_dir(&root)?{
        if result.scanned>=INVENTORY_SCAN_LIMIT{result.limited=true;break;}
        result.scanned+=1;
        let directory=entry?.path();
        if let Some(status)=batch_status(&root,&directory)?{
            if result.batches.len()>=INVENTORY_BATCH_LIMIT{result.limited=true;break;}
            result.batches.push(Batch{directory,status});
        }
    }
    result.batches.sort_by(|a,b|a.directory.cmp(&b.directory));Ok(result)
}
/// Recheck a previously reported native directory before a user requests
/// file-manager reveal. Never derive the target from a peer's display text.
/// Assumes the receive root is user-controlled; not a filesystem race sandbox.
pub fn checked_batch_directory(root:&Path,directory:&Path,expected:BatchStatus)->io::Result<PathBuf>{
    if !root.is_absolute()||!real_directory(root)?{return Err(invalid("invalid receive root"));}
    if batch_status(root,directory)?!=Some(expected){return Err(invalid("batch is no longer available in the expected state"));}
    Ok(match expected{BatchStatus::Published=>directory.join("files"),BatchStatus::IncompleteOrActive|BatchStatus::Quarantined=>directory.to_path_buf()})
}
fn lock_error(error:std::fs::TryLockError)->io::Error{
    match error{
        std::fs::TryLockError::WouldBlock=>io::Error::new(io::ErrorKind::WouldBlock,"receive batch is active"),
        std::fs::TryLockError::Error(e)=>e,
    }
}
/// Move an abandoned, leased partial tree to a private quarantine without
/// traversing or deleting its contents. Old unleased batches are deliberately
/// refused: their writer may be an older running ShareCraft process.
/// The root must be private and user-controlled, as for ordinary receives.
pub fn quarantine_batch(root:&Path,directory:&Path)->io::Result<PathBuf>{
    let _=checked_batch_directory(root,directory,BatchStatus::IncompleteOrActive)?;
    let lock_path=directory.join(".receive.lock");
    let meta=fs::symlink_metadata(&lock_path)?;
    if !meta.is_file()||!safe_local(&meta)||meta.len()!=0{return Err(invalid("invalid receive lease"));}
    let lock=OpenOptions::new().read(true).write(true).open(&lock_path)?;
    lock.try_lock().map_err(lock_error)?;
    // Revalidate after locking: another receiver or quarantine operation may
    // have completed before our lock was acquired.
    checked_batch_directory(root,directory,BatchStatus::IncompleteOrActive)?;
    let destination=directory.join(".quarantined");
    fs::rename(directory.join(".partial"),&destination)?;
    Ok(destination)
}
#[cfg(test)]
mod inventory_tests{
    use super::*;
    #[test]fn quarantine_requires_abandoned_lease_and_preserves_bytes(){
        let tmp=tempfile::tempdir().unwrap();let root=fs::canonicalize(tmp.path()).unwrap();
        let batch=root.join("ShareCraft-transfer-leased");
        fs::create_dir_all(batch.join(".partial")).unwrap();
        fs::write(batch.join(".partial/payload"),b"incomplete bytes").unwrap();
        assert!(quarantine_batch(&root,&batch).is_err());
        let lease=OpenOptions::new().read(true).write(true).create_new(true).open(batch.join(".receive.lock")).unwrap();
        lease.try_lock().unwrap();
        assert_eq!(quarantine_batch(&root,&batch).unwrap_err().kind(),io::ErrorKind::WouldBlock);
        drop(lease);
        let out=quarantine_batch(&root,&batch).unwrap();
        assert_eq!(fs::read(out.join("payload")).unwrap(),b"incomplete bytes");
        assert!(!batch.join(".partial").exists());assert!(!batch.join("files").exists());
        assert_eq!(batch_inventory(&root).unwrap().batches[0].status,BatchStatus::Quarantined);
        assert!(quarantine_batch(&root,&batch).is_err());
    }
    #[test]fn inventory_distinguishes_published_and_partial(){
        let tmp=tempfile::tempdir().unwrap();let root=fs::canonicalize(tmp.path()).unwrap();
        let done=root.join("ShareCraft-transfer-done");let pending=root.join("ShareCraft-transfer-pending");
        fs::create_dir_all(done.join("files")).unwrap();fs::create_dir_all(pending.join(".partial")).unwrap();
        let ambiguous=root.join("ShareCraft-transfer-ambiguous");
        fs::create_dir_all(ambiguous.join("files")).unwrap();fs::create_dir_all(ambiguous.join(".partial")).unwrap();
        fs::create_dir_all(root.join("other/files")).unwrap();
        let inventory=batch_inventory(&root).unwrap();
        assert_eq!(inventory.batches,vec![Batch{directory:done.clone(),status:BatchStatus::Published},Batch{directory:pending.clone(),status:BatchStatus::IncompleteOrActive}]);
        assert!(!inventory.limited);
        assert_eq!(checked_batch_directory(&root,&done,BatchStatus::Published).unwrap(),done.join("files"));
        assert!(checked_batch_directory(&root,&pending,BatchStatus::Published).is_err());
        assert!(checked_batch_directory(&root,&root.join("other"),BatchStatus::Published).is_err());
        assert!(pending.join(".partial").exists());
    }
    #[cfg(unix)]
    #[test]fn refuses_symlink_targets(){
        let tmp=tempfile::tempdir().unwrap();let root=fs::canonicalize(tmp.path()).unwrap();
        let outside=tempfile::tempdir().unwrap();
        let batch=root.join("ShareCraft-transfer-link");fs::create_dir(&batch).unwrap();
        std::os::unix::fs::symlink(outside.path(),batch.join("files")).unwrap();
        assert!(batch_inventory(&root).unwrap().batches.is_empty());
        assert!(checked_batch_directory(&root,&batch,BatchStatus::Published).is_err());
    }
    #[test]fn inventory_cap_is_explicit(){
        let tmp=tempfile::tempdir().unwrap();
        for i in 0..=INVENTORY_BATCH_LIMIT{fs::create_dir_all(tmp.path().join(format!("ShareCraft-transfer-{i}")).join("files")).unwrap();}
        let result=batch_inventory(tmp.path()).unwrap();
        assert_eq!(result.batches.len(),INVENTORY_BATCH_LIMIT);assert!(result.limited);
    }
}
