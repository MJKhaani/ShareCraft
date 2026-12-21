//! A generic result may outlive the GUI. The helper never opens a vault or a
//! listener. A new result, primary launch or opt-out revokes the old token.
use super::*;
use std::{cell::Cell,fs,io::{self,Read,Write},os::unix::fs::PermissionsExt,
    path::{Path,PathBuf},process::{Command,Stdio}};
use rand_core::{OsRng,RngCore};

type Token=[u8;32];
fn marker()->io::Result<PathBuf>{
    Ok(crate::instance::private_dir(&sharecraft::state::config_root()?)?.join("result-alert-v1"))
}
fn read(path:&Path)->io::Result<Token>{
    let meta=fs::symlink_metadata(path)?;
    if !meta.is_file()||meta.len()!=32||meta.permissions().mode()&0o077!=0{
        return Err(io::Error::other("invalid result notification marker"));
    }
    let mut token=[0;32];
    fs::File::open(path)?.read_exact(&mut token)?;
    Ok(token)
}
fn issue(path:&Path)->io::Result<Token>{
    match read(path){Ok(_)=>{},Err(e) if e.kind()==io::ErrorKind::NotFound=>{},Err(e)=>return Err(e)}
    let mut token=[0;32];
    OsRng.try_fill_bytes(&mut token).map_err(|_|io::Error::other("randomness unavailable"))?;
    let dir=path.parent().ok_or_else(||io::Error::other("missing marker directory"))?;
    let mut temp=tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&token)?;
    temp.persist(path).map_err(|e|e.error)?;
    Ok(token)
}
fn current(path:&Path,token:&Token)->bool{read(path).is_ok_and(|t|t==*token)}
pub fn invalidate(){
    if let Ok(path)=marker(){if read(&path).is_ok(){let _=fs::remove_file(path);}}
}
pub(super) fn submit(valid:impl Fn()->bool)->io::Result<()>{
    let path=marker()?;
    let token=issue(&path)?;
    if !valid(){invalidate();return Err(io::Error::other("withdrawn"));}
    let mut child=Command::new(std::env::current_exe()?).arg("--result-alert")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut input=child.stdin.take().expect("piped helper input");
    let mut output=child.stdout.take().expect("piped helper output");
    let (tx,rx)=mpsc::sync_channel(1);
    thread::spawn(move||{
        let mut ack=[0];
        let _=tx.try_send(output.read_exact(&mut ack).is_ok()&&ack==[1]);
        drop(output);
        let _=child.wait();
    });
    input.write_all(&token)?;
    drop(input);
    if rx.recv_timeout(Duration::from_secs(13))!=Ok(true)||!valid(){
        if current(&path,&token){invalidate();}
        return Err(io::Error::other("result alert unavailable"));
    }
    Ok(())
}
pub fn run()->io::Result<()>{
    let (tx,rx)=mpsc::sync_channel(1);
    thread::spawn(move||{
        let mut token=[0;32];
        let _=tx.try_send(io::stdin().read_exact(&mut token).map(|_|token));
    });
    let token=rx.recv_timeout(Duration::from_secs(2)).map_err(|_|io::Error::other("missing alert token"))??;
    let path=marker()?;
    let valid=||current(&path,&token);
    if !valid(){return Err(io::Error::other("expired alert"));}
    let n=notification(Notice::Finished,true);
    let handle=wait_bounded(n.show_async(),Instant::now()+Duration::from_secs(10),&valid)
        .and_then(Result::ok).ok_or_else(||io::Error::other("notification service unavailable"))?;
    let _=io::stdout().write_all(&[1]).and_then(|_|io::stdout().flush());
    let deadline=Instant::now()+toast_ttl(Notice::Finished);
    let open=Cell::new(false);
    let wait=handle.wait_for_action_async(|response|match response{
        notify_rust::NotificationResponse::Default=>open.set(true),
        notify_rust::NotificationResponse::Action(action)=>open.set(action=="open"),
        _=>{}
    });
    if wait_bounded(wait,deadline,&valid).is_none(){
        let _=wait_bounded(handle.close_async(),Instant::now()+Duration::from_secs(2),||true);
    }else if open.get()&&Instant::now()<deadline&&valid(){
        Command::new(std::env::current_exe()?).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn old_alert_is_revoked_by_replacement_or_removal(){
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("token");
        let a=issue(&path).unwrap();assert!(current(&path,&a));
        let b=issue(&path).unwrap();assert!(!current(&path,&a));assert!(current(&path,&b));
        fs::remove_file(&path).unwrap();assert!(!current(&path,&b));
        std::os::unix::fs::symlink(dir.path(),&path).unwrap();assert!(issue(&path).is_err());
    }
}
