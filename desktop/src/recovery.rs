//! Bounded receive inventory and explicit non-destructive quarantine.
use sharecraft::transfer::{batch_inventory,BatchInventory};
use std::{io,path::PathBuf,sync::mpsc,thread};
const PAGE_SIZE:usize=12;
#[derive(Default)]
pub struct Recovery{
    worker:Option<mpsc::Receiver<io::Result<BatchInventory>>>,
    pub result:Option<Result<BatchInventory,io::ErrorKind>>,
    page:usize,
    pub confirm:Option<PathBuf>,
    pub quarantining:bool,
    pub message:Option<String>,
}
impl Recovery{
    pub fn busy(&self)->bool{self.worker.is_some()}
    pub fn refresh(&mut self,root:PathBuf)->io::Result<()>{
        if self.busy(){return Err(io::Error::other("inventory already running"));}
        let (tx,rx)=mpsc::sync_channel(1);
        thread::Builder::new().name("sharecraft-receive-inventory".into()).spawn(move||{let _=tx.send(batch_inventory(&root));})?;
        self.result=None;self.page=0;self.confirm=None;self.quarantining=false;self.message=None;self.worker=Some(rx);Ok(())
    }
    pub fn quarantine(&mut self,root:PathBuf)->io::Result<()>{
        if self.busy(){return Err(io::Error::other("inventory already running"));}
        let directory=self.confirm.take().ok_or_else(||io::Error::other("no batch confirmed"))?;
        let (tx,rx)=mpsc::sync_channel(1);
        thread::Builder::new().name("sharecraft-receive-quarantine".into()).spawn(move||{
            let result=sharecraft::transfer::quarantine_batch(&root,&directory).and_then(|_|batch_inventory(&root));
            let _=tx.send(result);
        })?;
        self.result=None;self.page=0;self.quarantining=true;self.message=None;self.worker=Some(rx);Ok(())
    }
    pub fn poll(&mut self){
        let Some(rx)=self.worker.as_ref()else{return;};
        let result=match rx.try_recv(){
            Ok(r)=>r.map_err(|e|e.kind()),
            Err(mpsc::TryRecvError::Disconnected)=>Err(io::ErrorKind::Other),
            Err(mpsc::TryRecvError::Empty)=>return,
        };
        if self.quarantining{
            self.message=Some(match &result{
                Ok(_)=>"Batch quarantined; incomplete bytes retained.".into(),
                Err(kind)=>format!("Quarantine or refresh failed ({kind}). Active or unleased batches are not moved; refresh to check state."),
            });
        }
        self.result=Some(result);self.worker=None;self.page=0;self.quarantining=false;
    }
    pub fn page_count(&self)->usize{
        self.result.as_ref().and_then(|r|r.as_ref().ok()).map_or(1,|r|r.batches.len().div_ceil(PAGE_SIZE).max(1))
    }
    pub fn page(&self)->usize{self.page}
    pub fn previous(&mut self){self.page=self.page.saturating_sub(1);}
    pub fn next(&mut self){self.page=(self.page+1).min(self.page_count()-1);}
    pub fn visible(&self)->&[sharecraft::transfer::Batch]{
        let Some(Ok(result))=self.result.as_ref()else{return &[];};
        let start=self.page*PAGE_SIZE;
        &result.batches[start..(start+PAGE_SIZE).min(result.batches.len())]
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use sharecraft::transfer::{Batch,BatchStatus};
    #[test]fn pagination_clamps(){
        let mut r=Recovery::default();
        r.result=Some(Ok(BatchInventory{batches:(0..25).map(|i|Batch{directory:PathBuf::from(format!("batch-{i}")),status:BatchStatus::Published}).collect(),scanned:25,limited:false}));
        assert_eq!(r.visible().len(),12);r.next();r.next();r.next();
        assert_eq!(r.page(),2);assert_eq!(r.visible().len(),1);
        r.previous();assert_eq!(r.visible().len(),12);
    }
}
