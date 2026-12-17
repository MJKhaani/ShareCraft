//! Bounded redacted event-file diagnostics shared by desktop frontends.
use crate::manager::Phase;
use std::{fs,io::{self,Read,Write},path::{Path,PathBuf},sync::Mutex,time::{SystemTime,UNIX_EPOCH}};
const MAX_BYTES:u64=1024*1024;
static LOCK:Mutex<()>=Mutex::new(());
#[derive(Clone,Copy,Debug)]
pub enum Event{DesktopStarting,DesktopStarted,DesktopStartFailed,DesktopStopped,DiscoveryStarted,DiscoveryFinished,DiscoveryFailed,ReceiverFailed,SettingsSaved,SettingsFailed,NotificationSubmitted,NotificationFailed,JobPhase(Phase)}
pub fn directory()->io::Result<PathBuf>{
    if let Some(p)=std::env::var_os("SHARECRAFT_LOG_DIR").filter(|v|!v.is_empty()){return Ok(p.into());}
    let home=||std::env::var_os("HOME").map(PathBuf::from).ok_or_else(||io::Error::other("HOME unavailable; set SHARECRAFT_LOG_DIR"));
    if cfg!(windows){Ok(std::env::var_os("LOCALAPPDATA").map(PathBuf::from).ok_or_else(||io::Error::other("LOCALAPPDATA unavailable"))?.join("ShareCraft/Logs"))}
    else if cfg!(target_os="macos"){Ok(home()?.join("Library/Logs/ShareCraft"))}
    else{Ok(std::env::var_os("XDG_STATE_HOME").filter(|v|!v.is_empty()).map(PathBuf::from).map(Ok).unwrap_or_else(||home().map(|p|p.join(".local/state")))?.join("sharecraft/logs"))}
}
fn check_file(p:&Path)->io::Result<Option<u64>>{
    match fs::symlink_metadata(p){
        Ok(m) if m.is_file()&&!m.file_type().is_symlink()=>Ok(Some(m.len())),
        Ok(_)=>Err(io::Error::other("diagnostic path is not a regular file")),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(None),
        Err(e)=>Err(e),
    }
}
fn record_at(dir:&Path,event:Event)->io::Result<()>{
    let _guard=LOCK.lock().map_err(|_|io::Error::other("diagnostic lock poisoned"))?;
    fs::create_dir_all(dir)?;
    let path=dir.join("desktop.log");
    if check_file(&path)?.is_some_and(|n|n>=MAX_BYTES){
        let old=dir.join("desktop.log.1");
        if check_file(&old)?.is_some(){fs::remove_file(&old)?;}
        fs::rename(&path,&old)?;
    }
    let mut opts=fs::OpenOptions::new();opts.create(true).append(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
    let mut file=opts.open(path)?;
    let timestamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    // Event is a closed enum: no arbitrary message, key, path, code, text or peer ID.
    writeln!(file,"{timestamp} {event:?}")
}
pub fn record(event:Event){if directory().and_then(|p|record_at(&p,event)).is_err(){eprintln!("Warning: desktop diagnostic event could not be recorded");}}
fn tail_at(dir:&Path)->io::Result<String>{
    let _guard=LOCK.lock().map_err(|_|io::Error::other("diagnostic lock poisoned"))?;
    let path=dir.join("desktop.log");
    let Some(len)=check_file(&path)?else{return Ok(String::new());};
    if len>MAX_BYTES+256{return Err(io::Error::other("diagnostic file exceeds read limit"));}
    let mut data=Vec::new();fs::File::open(path)?.take(MAX_BYTES+257).read_to_end(&mut data)?;
    if data.len() as u64>MAX_BYTES+256{return Err(io::Error::other("diagnostic file grew beyond limit"));}
    let text=String::from_utf8_lossy(&data);
    // Only export recognized records, even if a local file was edited.
    let allowed=["DesktopStarting","DesktopStarted","DesktopStartFailed","DesktopStopped","DiscoveryStarted","DiscoveryFinished","DiscoveryFailed","ReceiverFailed","SettingsSaved","SettingsFailed","NotificationSubmitted","NotificationFailed","JobPhase(Connecting)","JobPhase(Handshake)","JobPhase(Verify)","JobPhase(AwaitingApproval)","JobPhase(AwaitingPeer)","JobPhase(Transferring)","JobPhase(Completed)","JobPhase(Failed)","JobPhase(Cancelled)","JobPhase(Declined)"];
    let mut lines:Vec<_>=text.lines().rev().filter(|line|line.split_once(' ').is_some_and(|(ts,event)|ts.parse::<u64>().is_ok()&&allowed.contains(&event))).take(100).collect();
    lines.reverse();Ok(lines.join("\n"))
}
pub fn tail()->io::Result<String>{tail_at(&directory()?)}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn diagnostic_filter_and_rotation(){
        let dir=tempfile::tempdir().unwrap();
        record_at(dir.path(),Event::DesktopStarted).unwrap();
        let path=dir.path().join("desktop.log");
        let mut file=fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file,"123 private-path-secret").unwrap();drop(file);
        let t=tail_at(dir.path()).unwrap();assert!(t.contains("DesktopStarted"));assert!(!t.contains("private-path-secret"));
        fs::write(&path,vec![b'x';MAX_BYTES as usize]).unwrap();
        record_at(dir.path(),Event::DesktopStopped).unwrap();
        assert!(dir.path().join("desktop.log.1").exists());
        assert!(tail_at(dir.path()).unwrap().contains("DesktopStopped"));
    }
}
