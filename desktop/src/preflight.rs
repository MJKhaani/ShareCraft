//! Optional local preflight uses the same bounded file planner as sending.
//! No network, no content reads, no retained file list in the report.
use sharecraft::transfer::SendPlan;
use std::{io,path::PathBuf,sync::{mpsc,Arc,atomic::{AtomicBool,Ordering}},thread};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Summary{pub files:usize,pub bytes:u64}
#[cfg(test)]
fn summarize(paths:&[PathBuf])->io::Result<Summary>{checked(paths,&AtomicBool::new(false))}
fn checked(paths:&[PathBuf],cancel:&AtomicBool)->io::Result<Summary>{
    let plan=SendPlan::build_checked(paths,||if cancel.load(Ordering::Relaxed){Err(io::ErrorKind::Interrupted.into())}else{Ok(())})?;
    Ok(Summary{files:plan.request.files.len(),bytes:plan.request.validate()?})
}
#[derive(Default)]
pub struct Preflight{
    revision:u64,cancel:Arc<AtomicBool>,
    worker:Option<(u64,mpsc::Receiver<io::Result<Summary>>)>,
    result:Option<Result<Summary,io::ErrorKind>>,
}
impl Preflight{
    pub fn stop(&mut self){
        self.invalidate();
        self.result=Some(Err(io::ErrorKind::Interrupted));
    }
    pub fn invalidate(&mut self){self.cancel.store(true,Ordering::Relaxed);self.revision=self.revision.wrapping_add(1);self.result=None;}
    pub fn busy(&self)->bool{self.worker.is_some()}
    pub fn result(&self)->Option<Result<Summary,io::ErrorKind>>{self.result}
    pub fn start(&mut self,paths:Vec<PathBuf>)->io::Result<()>{
        if self.busy(){return Err(io::Error::other("selection check already running"));}
        if paths.is_empty(){return Err(io::Error::other("select files first"));}
        self.result=None;
        let (tx,rx)=mpsc::sync_channel(1);
        self.cancel=Arc::default();let cancel=self.cancel.clone();
        thread::Builder::new().name("sharecraft-selection-check".into()).spawn(move||{let _=tx.send(checked(&paths,&cancel));})?;
        self.worker=Some((self.revision,rx));Ok(())
    }
    pub fn poll(&mut self){
        let Some((revision,rx))=self.worker.as_ref()else{return;};
        let result=match rx.try_recv(){
            Ok(r)=>r.map_err(|e|{
                if *revision==self.revision{sharecraft::diagnostics::failure(sharecraft::diagnostics::Operation::FileCheck,&e);}
                e.kind()
            }),
            Err(mpsc::TryRecvError::Disconnected)=>Err(io::ErrorKind::Other),
            Err(mpsc::TryRecvError::Empty)=>return,
        };
        if *revision==self.revision{self.result=Some(result);}
        self.worker=None;
    }
}
impl Drop for Preflight{fn drop(&mut self){self.cancel.store(true,Ordering::Relaxed);}}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn validates_actual_files_and_counts(){
        let tmp=tempfile::tempdir().unwrap();
        let folder=tmp.path().join("folder");std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a"),b"123").unwrap();std::fs::write(folder.join("b"),[]).unwrap();
        assert_eq!(summarize(&[folder.clone()]).unwrap(),Summary{files:2,bytes:3});
        assert!(summarize(&[folder.join("missing")]).is_err());
        assert!(summarize(&[]).is_err());
    }
    #[test]fn stale_worker_result_discarded(){
        let (tx,rx)=mpsc::sync_channel(1);
        let mut check=Preflight::default();check.worker=Some((check.revision,rx));
        check.invalidate();tx.send(Ok(Summary{files:1,bytes:3})).unwrap();check.poll();
        assert!(!check.busy());assert!(check.result().is_none());
    }
    #[test]fn stopped_check_does_not_restart_or_accept_late_success(){
        let (tx,rx)=mpsc::sync_channel(1);
        let mut check=Preflight::default();check.worker=Some((check.revision,rx));
        check.stop();assert!(check.cancel.load(Ordering::Relaxed));
        tx.send(Ok(Summary{files:2,bytes:4})).unwrap();check.poll();
        assert_eq!(check.result(),Some(Err(io::ErrorKind::Interrupted)));
    }
    #[test]fn matching_worker_result_visible(){
        let (tx,rx)=mpsc::sync_channel(1);
        let mut check=Preflight::default();check.worker=Some((check.revision,rx));
        tx.send(Ok(Summary{files:2,bytes:4})).unwrap();check.poll();
        assert_eq!(check.result(),Some(Ok(Summary{files:2,bytes:4})));
        check.invalidate();assert!(check.result().is_none());
    }
}
