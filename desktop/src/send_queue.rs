//! Explicit session-only outgoing queue. No persistent payloads, retries of
//! completed jobs, or consent bypass. A destination is pinned at enqueue time.
use std::{collections::VecDeque,io,net::SocketAddr,path::PathBuf};
const MAX_QUEUED:usize=8;
const MAX_PATHS:usize=1024;
const MAX_PATH_BYTES:usize=1024*1024;
const MAX_TEXT:usize=64*1024;

#[derive(Clone,Debug)]
pub struct Recipient{pub address:SocketAddr,pub key:String,pub label:String}
pub enum Payload{Files(Vec<PathBuf>),Text(String)}
impl Payload{
    pub fn summary(&self)->String{
        match self{Self::Files(paths)=>format!("{} selected file/folder path(s)",paths.len()),Self::Text(text)=>format!("Text message · {} bytes",text.len())}
    }
    fn valid(&self)->bool{
        match self{
            Self::Text(text)=>!text.is_empty()&&text.len()<=MAX_TEXT,
            Self::Files(paths)=>!paths.is_empty()&&paths.len()<=MAX_PATHS&&paths.iter().all(|p|p.is_absolute())
                &&paths.iter().try_fold(0usize,|sum,p|sum.checked_add(p.as_os_str().as_encoded_bytes().len())).is_some_and(|n|n<=MAX_PATH_BYTES),
        }
    }
}
pub struct Entry{pub id:u64,pub held:bool,pub recipient:Recipient,pub payload:Payload}
#[derive(Debug,PartialEq,Eq)]
pub enum Dispatch{Idle,Started(u64),Waiting,Paused(io::ErrorKind)}
pub struct Queue{entries:VecDeque<Entry>,paused:bool,next:u64}
impl Default for Queue{
    fn default()->Self{Self{entries:VecDeque::new(),paused:false,next:1}}
}
impl Queue{
    pub fn len(&self)->usize{self.entries.len()}
    pub fn is_empty(&self)->bool{self.entries.is_empty()}
    pub fn entries(&self)->impl Iterator<Item=&Entry>{self.entries.iter()}
    pub fn paused(&self)->bool{self.paused}
    pub fn set_paused(&mut self,value:bool){self.paused=value;}
    pub fn held_count(&self)->usize{self.entries.iter().filter(|e|e.held).count()}
    pub fn hold(&mut self,id:u64,value:bool){
        if let Some(entry)=self.entries.iter_mut().find(|e|e.id==id){entry.held=value;}
    }
    pub fn prioritize(&mut self,id:u64){
        if let Some(at)=self.entries.iter().position(|e|e.id==id){
            if let Some(entry)=self.entries.remove(at){self.entries.push_front(entry);}
        }
    }
    pub fn cancel(&mut self,id:u64)->bool{
        let before=self.len();self.entries.retain(|e|e.id!=id);self.len()!=before
    }
    pub fn cancel_all(&mut self){self.paused=true;self.entries.clear();}
    pub fn enqueue(&mut self,mut recipient:Recipient,payload:Payload)->io::Result<u64>{
        if self.len()>=MAX_QUEUED{return Err(io::Error::other("Outgoing queue is full (8 jobs)."));}
        if recipient.address.port()==0||recipient.key.len()!=44||!recipient.key.is_ascii(){
            return Err(io::Error::new(io::ErrorKind::InvalidInput,"Invalid recipient."));
        }
        if !payload.valid(){return Err(io::Error::new(io::ErrorKind::InvalidInput,"Invalid or oversized queued payload."));}
        recipient.label=recipient.label.chars().filter(|c|!c.is_control()).take(80).collect();
        let id=self.next;
        self.next=self.next.checked_add(1).ok_or_else(||io::Error::other("Queue identifier exhausted."))?;
        self.entries.push_back(Entry{id,held:false,recipient,payload});Ok(id)
    }
    // Only a successfully spawned job leaves the queue. A capacity race with
    // an incoming transfer is harmless. Other launch failures require resume.
    pub fn dispatch(&mut self,slot_available:bool,mut start:impl FnMut(&Entry)->io::Result<u64>)->Dispatch{
        if self.paused||self.entries.is_empty()||!slot_available{return Dispatch::Idle;}
        let Some(index)=self.entries.iter().position(|entry|!entry.held)else{return Dispatch::Idle;};
        let result=start(&self.entries[index]);
        match result{
            Ok(id)=>{self.entries.remove(index);Dispatch::Started(id)}
            Err(e) if e.kind()==io::ErrorKind::WouldBlock=>Dispatch::Waiting,
            Err(e)=>{self.paused=true;Dispatch::Paused(e.kind())}
        }
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn recipient()->Recipient{Recipient{address:"127.0.0.1:52638".parse().unwrap(),key:"A".repeat(44),label:"Peer".into()}}
    fn text()->Payload{Payload::Text("hello".into())}
    #[test]fn capacity_fifo_and_pinned_destination(){
        let mut q=Queue::default();let mut peer=recipient();
        let first=q.enqueue(peer.clone(),text()).unwrap();
        peer.address="127.0.0.1:52639".parse().unwrap();let second=q.enqueue(peer,text()).unwrap();
        for _ in 2..MAX_QUEUED{q.enqueue(recipient(),text()).unwrap();}
        assert!(q.enqueue(recipient(),text()).is_err());
        assert_eq!(q.dispatch(false,|_|panic!("no capacity")),Dispatch::Idle);
        assert_eq!(q.dispatch(true,|e|{assert_eq!(e.id,first);assert_eq!(e.recipient.address.port(),52638);Ok(42)}),Dispatch::Started(42));
        assert_eq!(q.entries().next().unwrap().id,second);
        assert_eq!(q.len(),MAX_QUEUED-1);
    }
    #[test]fn capacity_race_and_failure_never_drop_payload(){
        let mut q=Queue::default();let id=q.enqueue(recipient(),text()).unwrap();
        assert_eq!(q.dispatch(true,|_|Err(io::ErrorKind::WouldBlock.into())),Dispatch::Waiting);
        assert_eq!(q.len(),1);
        assert_eq!(q.dispatch(true,|_|Err(io::ErrorKind::Other.into())),Dispatch::Paused(io::ErrorKind::Other));
        assert_eq!(q.dispatch(true,|_|panic!("paused")),Dispatch::Idle);
        q.set_paused(false);assert!(q.cancel(id));assert!(q.is_empty());
    }
    #[test]fn individual_holds_and_priority_survive_global_pause_and_contention(){
        let mut q=Queue::default();
        let first=q.enqueue(recipient(),text()).unwrap();
        let second=q.enqueue(recipient(),text()).unwrap();
        let third=q.enqueue(recipient(),text()).unwrap();
        q.hold(first,true);q.prioritize(third);q.set_paused(true);
        assert_eq!(q.dispatch(true,|_|panic!()),Dispatch::Idle);
        q.set_paused(false);
        assert_eq!(q.dispatch(true,|e|Ok(e.id)),Dispatch::Started(third));
        assert_eq!(q.dispatch(true,|_|Err(io::ErrorKind::WouldBlock.into())),Dispatch::Waiting);
        assert_eq!(q.dispatch(true,|e|Ok(e.id)),Dispatch::Started(second));
        assert_eq!(q.held_count(),1);
        assert_eq!(q.dispatch(true,|_|panic!()),Dispatch::Idle);
        q.hold(first,false);
        assert_eq!(q.dispatch(true,|e|Ok(e.id)),Dispatch::Started(first));
    }
    #[test]fn invalid_payload_and_cancel_all(){
        let mut q=Queue::default();
        assert!(q.enqueue(recipient(),Payload::Text("x".repeat(MAX_TEXT+1))).is_err());
        assert!(q.enqueue(recipient(),Payload::Files(vec![PathBuf::from("relative")])).is_err());
        let path=std::env::current_dir().unwrap().join("local.txt");
        q.enqueue(recipient(),Payload::Files(vec![path])).unwrap();
        q.cancel_all();assert!(q.is_empty());assert!(q.paused());
    }
}
