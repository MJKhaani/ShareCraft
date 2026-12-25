//! UI-independent bounded job orchestration. No network or approval waits on the UI thread.
use crate::{device, envelope, public_id, supported, transfer, Session};
use k256::ecdsa::SigningKey;
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, atomic::{AtomicBool, Ordering}},
    thread,
    time::{Duration, Instant},
};

const MAX_ACTIVE: usize = 4;
const MAX_RECORDS: usize = 32;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(90);
const SESSION_LIMIT: Duration = Duration::from_secs(3600);
const MAX_TEXT: usize = 64 * 1024;
fn error(s: &str) -> io::Error { io::Error::other(s) }
#[derive(Debug)]
struct Declined;
impl std::fmt::Display for Declined{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("approval declined")}}
impl std::error::Error for Declined{}
pub(crate) fn denied() -> io::Error { io::Error::new(io::ErrorKind::PermissionDenied,Declined) }
fn interrupted() -> io::Error { io::Error::new(io::ErrorKind::ConnectionAborted,"job cancelled") }

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Phase { Connecting, Handshake, Verify, AwaitingApproval, AwaitingPeer, Transferring, Completed, Failed, Cancelled, Declined }
impl Phase {
    pub fn terminal(self) -> bool { matches!(self,Self::Completed|Self::Failed|Self::Cancelled|Self::Declined) }
}
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub id: u64, pub outgoing: bool, pub phase: Phase,
    pub verified: bool,
    pub verification_code: Option<String>,
    pub peer_id: Option<String>,
    pub description: String,
    pub done: u64, pub total: u64,
    pub result: Option<String>,
}
/// Metadata visible only during a live, undecided approval prompt.
#[derive(Clone, Debug)]
pub struct ApprovalPrompt {
    pub remaining: Duration,
    pub files: Option<Arc<[transfer::FileInfo]>>,
}
struct Prompt { deadline: Instant, files: Option<Arc<[transfer::FileInfo]>> }
struct State { snapshot: Snapshot, decision: Option<bool>, prompt: Option<Prompt>, received_directory: Option<PathBuf> }
struct Job {
    lan_approval_only:bool,
    state: Mutex<State>, changed: Condvar,
    cancelled: AtomicBool, socket: Mutex<Option<TcpStream>>,
    #[cfg(feature="webrtc-engine")]
    remote_cancel:crate::remote_session::Cancellation,
}
fn log_phase(snapshot:&Snapshot){
    crate::diagnostics::record(crate::diagnostics::Event::Transfer{
        id:snapshot.id,outgoing:snapshot.outgoing,phase:snapshot.phase,
    });
}
impl Job {
    fn check(&self) -> io::Result<()> {
        if self.cancelled.load(Ordering::Acquire) { Err(interrupted()) } else { Ok(()) }
    }
    fn phase(&self,p:Phase) {
        let mut s=self.state.lock().unwrap();
        s.snapshot.phase=p;log_phase(&s.snapshot);s.snapshot.verification_code=None; s.prompt=None;
    }
    fn finish(&self,result:io::Result<String>,history:Option<&crate::state::History>) {
        let mut s=self.state.lock().unwrap();
        s.prompt=None;s.snapshot.verification_code=None;
        let (phase,message)=match result {
            Ok(message)=>(Phase::Completed,message),
            Err(_e) if self.cancelled.load(Ordering::Acquire)=>(Phase::Cancelled,"Cancelled".into()),
            Err(e) if e.get_ref().is_some_and(|e|e.is::<Declined>())=>(Phase::Declined,"Approval declined".into()),
            Err(e)=>{
                crate::diagnostics::record(crate::diagnostics::Event::TransferError{id:s.snapshot.id,stage:s.snapshot.phase,reason:e.kind().into(),os_code:e.raw_os_error()});
                let message=if e.get_ref().is_some_and(|err|err.is::<transfer::SourceChanged>()){
                    "Source changed after the offer. Review the files and send again.".into()
                }else if s.snapshot.outgoing&&s.snapshot.total>0&&s.snapshot.done==s.snapshot.total{
                    "Delivery unconfirmed. Check the receiving device before retrying.".into()
                }else{format!("Failed during {:?} ({})",s.snapshot.phase,e.kind())};
                (Phase::Failed,message)
            },
        };
        let mut completed=s.snapshot.clone();
        completed.phase=phase;completed.result=Some(message);
        if phase!=Phase::Failed{log_phase(&completed);}
        completed.verification_code=None;
        drop(s);
        if let Some(history)=history {
            if let Err(e)=history.record(&completed) {crate::diagnostics::failure(crate::diagnostics::Operation::History,&e); eprintln!("Warning: could not persist transfer history"); }
        }
        let mut s=self.state.lock().unwrap();
        if completed.phase!=Phase::Completed{s.received_directory=None;}
        s.snapshot=completed;s.decision=None;s.prompt=None;
        drop(s);
        self.socket.lock().unwrap().take();
        self.changed.notify_all();
    }
    fn progress(&self,done:u64,total:u64) {
        let mut s=self.state.lock().unwrap();
        s.snapshot.done=done; s.snapshot.total=total;
    }
    fn cancel(&self) {
        self.cancelled.store(true,Ordering::Release);
        #[cfg(feature="webrtc-engine")]
        self.remote_cancel.cancel();
        if let Some(s)=self.socket.lock().unwrap().as_ref() { let _=s.shutdown(Shutdown::Both); }
        // Lock before notifying so an approval waiter cannot miss the wakeup.
        let _guard=self.state.lock().unwrap();
        self.changed.notify_all();
    }
    fn wait(&self,phase:Phase,code:Option<String>,description:String)->io::Result<()> {
        self.wait_with_files(phase,code,description,None)
    }
    fn wait_with_files(&self,phase:Phase,code:Option<String>,description:String,files:Option<Arc<[transfer::FileInfo]>>)->io::Result<()> {
        let mut s=self.state.lock().unwrap();
        self.check()?;
        let deadline=Instant::now()+APPROVAL_TIMEOUT;
        s.snapshot.phase=phase;log_phase(&s.snapshot);s.snapshot.verification_code=code;
        s.snapshot.description=description;s.decision=None;s.prompt=Some(Prompt{deadline,files});
        let result=loop {
            if let Err(e)=self.check(){break Err(e);}
            // Enforce deadline before consuming even a previously queued decision.
            let left=deadline.saturating_duration_since(Instant::now());
            if left.is_zero(){break Err(io::Error::new(io::ErrorKind::TimedOut,"approval expired"));}
            if let Some(value)=s.decision.take(){
                break if value{Ok(())}else{Err(denied())};
            }
            s=self.changed.wait_timeout(s,left).unwrap().0;
        };
        // Do not leave a stale actionable prompt visible while finishing.
        s.prompt=None;s.decision=None;s.snapshot.verification_code=None;
        if result.is_ok(){s.snapshot.phase=Phase::Handshake;}
        result
    }

}
/// A bounded I/O wrapper: cancellation shuts down the cloned socket, and each
/// read/write checks an absolute session deadline as well as idle timeout.
struct Wire { stream:TcpStream, job:Arc<Job>, until:Instant }
impl Wire {
    fn new(stream:TcpStream,job:Arc<Job>)->io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        *job.socket.lock().unwrap()=Some(stream.try_clone()?);
        job.check()?;
        Ok(Self{stream,job,until:Instant::now()+SESSION_LIMIT})
    }
    fn timeout(&self)->io::Result<Duration> {
        self.job.check()?;
        let left=self.until.saturating_duration_since(Instant::now());
        if left.is_zero(){return Err(io::Error::new(io::ErrorKind::TimedOut,"session deadline"));}
        Ok(left.min(Duration::from_secs(120)))
    }
}
impl Read for Wire {
    fn read(&mut self,b:&mut [u8])->io::Result<usize> {
        let idle=Instant::now()+Duration::from_secs(120);
        loop {
            self.timeout()?;
            if Instant::now()>=idle{return Err(io::Error::new(io::ErrorKind::TimedOut,"read idle timeout"));}
            match self.stream.read(b){
                Err(e) if e.kind()==io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(10)),
                Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                result=>{self.job.check()?;return result;}
            }
        }
    }
}
impl Write for Wire {
    fn write(&mut self,b:&[u8])->io::Result<usize> {
        let idle=Instant::now()+Duration::from_secs(30);
        loop {
            self.timeout()?;
            if Instant::now()>=idle{return Err(io::Error::new(io::ErrorKind::TimedOut,"write idle timeout"));}
            match self.stream.write(b){
                Err(e) if e.kind()==io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(10)),
                Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                result=>return result,
            }
        }
    }
    fn flush(&mut self)->io::Result<()> {self.job.check()?;self.stream.flush()}
}

struct Inner { name:Arc<String>, history:Option<crate::state::History>, next:u64, jobs:BTreeMap<u64,Arc<Job>> }
#[derive(Clone)]
pub struct Manager { checkpoints:transfer::resume::Cache, lan_approval_only:bool, inner:Arc<Mutex<Inner>>, key:Arc<SigningKey>, #[cfg(feature="webrtc-engine")] relay_only:bool }
impl Manager {
    pub fn new(key:SigningKey,name:String)->io::Result<Self> {
        if name.is_empty()||name.len()>256||name.chars().any(char::is_control){return Err(error("invalid device name"));}
        Ok(Self{checkpoints:Default::default(),lan_approval_only:false,inner:Arc::new(Mutex::new(Inner{name:Arc::new(name),history:None,next:1,jobs:BTreeMap::new()})),key:Arc::new(key),#[cfg(feature="webrtc-engine")]relay_only:false})
    }
    /// Explicitly restrict remote ICE to relay candidates. LAN jobs are unchanged.
    #[cfg(feature="webrtc-engine")]
    pub fn with_relay_only(mut self,enabled:bool)->Self{self.relay_only=enabled;self}
    /// Direct TCP only. Keep first-use contacts separate from SAS-verified identities.
    pub fn with_lan_approval_only(mut self)->Self{self.lan_approval_only=true;self}
    pub fn with_history(self,history:crate::state::History)->Self {self.set_history(Some(history));self}
    pub fn set_history(&self,history:Option<crate::state::History>){self.inner.lock().unwrap().history=history;}
    pub fn set_device_name(&self,name:&str)->io::Result<()>{
        if name.trim().is_empty()||name.len()>256||name.chars().any(char::is_control){return Err(error("invalid device name"));}
        self.inner.lock().unwrap().name=Arc::new(name.to_owned());Ok(())
    }
    pub fn verified_peer(&self,id:u64)->io::Result<String> {
        let j=self.get(id)?;let s=j.state.lock().unwrap();
        if !s.snapshot.verified{return Err(error("job identity has not been verified"));}
        s.snapshot.peer_id.clone().ok_or_else(||error("missing verified peer identity"))
    }
    pub fn public_id(&self)->String {public_id(&self.key)}
    pub fn snapshots(&self)->Vec<Snapshot> {
        self.inner.lock().unwrap().jobs.values().map(|j|j.state.lock().unwrap().snapshot.clone()).collect()
    }
    /// Advisory capacity; spawn enforces the same limit atomically.
    pub fn available_slots(&self)->usize {
        let inner=self.inner.lock().unwrap();
        MAX_ACTIVE.saturating_sub(inner.jobs.values().filter(|j|!j.state.lock().unwrap().snapshot.phase.terminal()).count())
    }
    fn get(&self,id:u64)->io::Result<Arc<Job>> {
        self.inner.lock().unwrap().jobs.get(&id).cloned().ok_or_else(||error("unknown job"))
    }
    fn spawn(&self,outgoing:bool,work:impl FnOnce(Arc<Job>,Arc<SigningKey>,Arc<String>)->io::Result<String>+Send+'static)->io::Result<u64> {
        let mut inner=self.inner.lock().unwrap();
        if inner.jobs.values().filter(|j|!j.state.lock().unwrap().snapshot.phase.terminal()).count()>=MAX_ACTIVE {
            return Err(io::Error::new(io::ErrorKind::WouldBlock,"all four transfer slots are occupied"));
        }
        while inner.jobs.len()>=MAX_RECORDS {
            let old=inner.jobs.iter().find(|(_,j)|j.state.lock().unwrap().snapshot.phase.terminal()).map(|(id,_)|*id);
            if let Some(id)=old{inner.jobs.remove(&id);}else{return Err(error("job history full"));}
        }
        let id=inner.next;
        inner.next=inner.next.checked_add(1).ok_or_else(||error("job identifier exhausted"))?;
        let job=Arc::new(Job{lan_approval_only:self.lan_approval_only,state:Mutex::new(State{snapshot:Snapshot{id,outgoing,phase:Phase::Connecting,verified:false,verification_code:None,peer_id:None,description:String::new(),done:0,total:0,result:None},decision:None,prompt:None,received_directory:None}),changed:Condvar::new(),cancelled:AtomicBool::new(false),socket:Mutex::new(None),#[cfg(feature="webrtc-engine")]remote_cancel:Default::default()});
        inner.jobs.insert(id,job.clone());
        let k=self.key.clone();let name=inner.name.clone();let j=job.clone();let shared=self.inner.clone();let record=inner.history.is_some();
        if let Err(e)=thread::Builder::new().name(format!("sharecraft-{id}")).spawn(move||{
            log_phase(&j.state.lock().unwrap().snapshot);
            let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||work(j.clone(),k,name)))
                .unwrap_or_else(|_|Err(error("worker panicked")));
            let history=if record{shared.lock().unwrap().history.clone()}else{None};
            j.finish(result,history.as_ref());
        }) {inner.jobs.remove(&id);return Err(if e.kind()==io::ErrorKind::WouldBlock{io::Error::other("transfer worker could not start")}else{e});}
        Ok(id)
    }
    /// Native directory returned by successful local publication, not parsed
    /// from a result string. Session only; never stored in redacted history.
    pub fn received_directory(&self,id:u64)->Option<PathBuf>{
        let j=self.get(id).ok()?;let s=j.state.lock().unwrap();
        if s.snapshot.phase!=Phase::Completed||s.snapshot.outgoing||(!s.snapshot.verified&&!j.lan_approval_only){return None;}
        s.received_directory.clone()
    }
    /// Read-only, process-local review data. Never added to snapshots or history.
    pub fn approval_prompt(&self,id:u64)->Option<ApprovalPrompt> {
        let j=self.get(id).ok()?;let s=j.state.lock().unwrap();
        if j.cancelled.load(Ordering::Acquire)||s.decision.is_some()||!matches!(s.snapshot.phase,Phase::Verify|Phase::AwaitingApproval){return None;}
        let prompt=s.prompt.as_ref()?;
        let remaining=prompt.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero(){return None;}
        Some(ApprovalPrompt{remaining,files:prompt.files.clone()})
    }
    pub fn verify(&self,id:u64,code:&str)->io::Result<()> {
        let j=self.get(id)?; let mut s=j.state.lock().unwrap();
        if s.snapshot.phase!=Phase::Verify || s.decision.is_some() || j.cancelled.load(Ordering::Acquire) || s.prompt.as_ref().is_none_or(|p|Instant::now()>=p.deadline){return Err(error("job is not awaiting verification"));}
        // A mismatch fails closed rather than allowing repeated guesses.
        let matched=s.snapshot.verification_code.as_deref()==Some(code);
        s.decision=Some(matched);j.changed.notify_all();
        if matched {Ok(())} else {Err(denied())}
    }
    pub fn approve(&self,id:u64,accept:bool)->io::Result<()> {
        let j=self.get(id)?; let mut s=j.state.lock().unwrap();
        if !matches!(s.snapshot.phase,Phase::AwaitingApproval|Phase::Verify)||s.decision.is_some()||j.cancelled.load(Ordering::Acquire)||s.prompt.as_ref().is_none_or(|p|Instant::now()>=p.deadline)|| (accept&&s.snapshot.phase==Phase::Verify) {
            return Err(error("job is not awaiting this decision"));
        }
        s.decision=Some(accept);j.changed.notify_all();Ok(())
    }
    pub fn cancel(&self,id:u64)->io::Result<()> {
        let j=self.get(id)?;
        if j.state.lock().unwrap().snapshot.phase.terminal(){return Err(error("job already ended"));}
        j.cancel();Ok(())
    }
    pub fn cancel_all(&self) {
        for s in self.snapshots(){if !s.phase.terminal(){let _=self.cancel(s.id);}}
    }
    pub fn receive(&self,stream:TcpStream,root:PathBuf)->io::Result<u64> {
        let checkpoints=self.checkpoints.clone();
        self.spawn(false,move|j,k,name|incoming(stream,&root,j,&k,&name,&checkpoints))
    }
    pub fn send_text(&self,address:SocketAddr,peer:String,text:String)->io::Result<u64>{
        if text.len()>MAX_TEXT{return Err(error("managed text limit is 64 KiB"));}
        self.spawn(true,move|j,k,name|{
            let (mut s,_)=outbound(address,&peer,"text_send",j.clone(),&k,&name)?;
            send_text_session(&mut s,&text,&j)
        })
    }
    pub fn send_files(&self,address:SocketAddr,peer:String,paths:Vec<PathBuf>)->io::Result<u64>{
        self.spawn(true,move|j,k,name|{
            j.check()?;
            let plan=transfer::SendPlan::build_checked(&paths,||j.check())?;
            j.progress(0,plan.request.validate()?);
            let (mut s,resume)=outbound(address,&peer,"file_send_request",j.clone(),&k,&name)?;
            send_files_session(&mut s,plan,&j,false,resume&&j.lan_approval_only)
        })
    }
    /// Dedicated authenticated signaling client, explicitly selected recipient.
    /// The same job slots, verification and approval policy apply to remote jobs.
    #[cfg(feature="webrtc-engine")]
    pub fn send_remote_text(&self,mut client:crate::signaling_client::Client,peer:String,text:String,servers:Vec<webrtc::ice_transport::ice_server::RTCIceServer>)->io::Result<u64>{
        if text.len()>MAX_TEXT{return Err(error("managed text limit is 64 KiB"));}
        let relay_only=self.relay_only;
        self.spawn(true,move|j,k,name|{
            let mut remote=crate::remote_session::initiate(&mut client,&k,&peer,servers,&j.remote_cancel.clone().with_relay_only(relay_only))?;
            let s=remote.session();
            verify_session(s,&j)?;
            negotiate_outbound(s,"text_send",&name)?;
            send_text_session(s,&text,&j)
        })
    }
    #[cfg(feature="webrtc-engine")]
    pub fn send_remote_files(&self,mut client:crate::signaling_client::Client,peer:String,paths:Vec<PathBuf>,servers:Vec<webrtc::ice_transport::ice_server::RTCIceServer>)->io::Result<u64>{
        let relay_only=self.relay_only;
        self.spawn(true,move|j,k,name|{
            j.check()?;
            let plan=transfer::SendPlan::build_checked(&paths,||j.check())?;
            j.progress(0,plan.request.validate()?);
            let mut remote=crate::remote_session::initiate(&mut client,&k,&peer,servers,&j.remote_cancel.clone().with_relay_only(relay_only))?;
            let s=remote.session();
            verify_session(s,&j)?;
            negotiate_outbound(s,"file_send_request",&name)?;
            send_files_session(s,plan,&j,true,false)
        })
    }
    /// Caller explicitly authorizes the listed signaling invitation. The actual
    /// transfer still requires SAS comparison and a separate content approval.
    #[cfg(feature="webrtc-engine")]
    pub fn receive_remote(&self,mut client:crate::signaling_client::Client,invitation:crate::signaling::relay::Invitation,root:PathBuf,servers:Vec<webrtc::ice_transport::ice_server::RTCIceServer>)->io::Result<u64>{
        let relay_only=self.relay_only;
        self.spawn(false,move|j,k,name|{
            let mut remote=crate::remote_session::accept(&mut client,&k,&invitation,servers,&j.remote_cancel.clone().with_relay_only(relay_only))?;
            let s=remote.session();
            verify_session(s,&j)?;
            incoming_session(s,&root,&j,&name,true,None)
        })
    }
}
fn authenticate(stream:TcpStream,j:Arc<Job>,key:&SigningKey,peer:Option<&str>,client:bool)->io::Result<Session<Wire>> {
    j.phase(Phase::Handshake);
    let mut session=Session::handshake(Wire::new(stream,j.clone())?,key,client,peer)?;
    if j.lan_approval_only {
        j.check()?;
        j.state.lock().unwrap().snapshot.peer_id=Some(session.peer_id.clone());
        session.code.clear();
    } else {verify_session(&mut session,&j)?;}
    Ok(session)
}
fn verify_session<S:Read+Write>(session:&mut Session<S>,j:&Job)->io::Result<()>{
    j.state.lock().unwrap().snapshot.peer_id=Some(session.peer_id.clone());
    j.wait(Phase::Verify,Some(session.code.clone()),"Compare verification code out of band".into())?;
    // Do not retain a verification code in a job once the prompt is complete.
    session.code.clear();
    j.check()?;
    j.state.lock().unwrap().snapshot.verified=true;
    Ok(())
}
fn outbound(address:SocketAddr,peer:&str,cap:&str,j:Arc<Job>,key:&SigningKey,name:&str)->io::Result<(Session<Wire>,bool)> {
    j.check()?;
    let stream=TcpStream::connect_timeout(&address,Duration::from_secs(10))?;
    let mut s=authenticate(stream,j,key,Some(peer),true)?;
    let resume=negotiate_outbound(&mut s,cap,name)?;
    Ok((s,resume))
}
fn negotiate_outbound<S:Read+Write>(s:&mut Session<S>,cap:&str,name:&str)->io::Result<bool>{
    s.send_json(&supported())?;
    let r=s.receive_json()?;
    if r["type"]!="supported_message_types"||!r["data"]["types"].as_array().is_some_and(|a|a.iter().any(|v|v==cap)){return Err(error("unsupported peer capability"));}
    s.send_json(&device(name))?;
    if s.receive_json()?["type"]!="device_info"{return Err(error("invalid device response"));}
    Ok(r["data"]["types"].as_array().is_some_and(|a|a.iter().any(|v|v=="sharecraft_resume_v1")))
}
fn send_text_session<S:Read+Write>(s:&mut Session<S>,text:&str,j:&Job)->io::Result<String>{
    j.check()?;j.phase(Phase::Transferring);
    s.send_json(&envelope("text_send",json!({"text":text})))?;
    let r=s.receive_json()?;
    if r["type"]!="ack"||r["data"]["ack"]!=true{return Err(denied());}
    j.progress(text.len() as u64,text.len() as u64);Ok("Text acknowledged".into())
}
fn send_files_session<S:Read+Write>(s:&mut Session<S>,plan:transfer::SendPlan,j:&Job,remote:bool,resume:bool)->io::Result<String>{
    j.check()?;j.phase(Phase::AwaitingPeer);let mut offer=plan.offer();
    if resume{offer["data"]["sharecraft_resume_v1"]=json!(true);}
    s.send_json(&offer)?;
    let r=s.receive_json()?;
    if r["type"]!="file_send_request_reply"{return Err(error("invalid file reply"));}
    if r["data"]["accept"]==false{return Err(denied());}
    if r["data"]["accept"]!=true||r["data"]["compression"]!="none"{return Err(error("unsupported file reply"));}
    j.check()?;j.phase(Phase::Transferring);
    let offset=if resume{plan.confirm_offset(s,r["data"]["checkpoint"].as_u64().ok_or_else(||error("missing checkpoint"))?,||j.check())?}else{0};
    plan.stream_from(s,offset,|a,b|j.progress(a,b))?;
    if resume{
        let receipt=s.receive_json()?;
        if receipt["type"]!="sharecraft_published"||receipt["data"]["bytes"].as_u64()!=Some(plan.request.validate()?){return Err(error("invalid publication receipt"));}
        return Ok(if offset>0{format!("Resumed at byte {offset}. Delivery confirmed.")}else{"Delivery confirmed.".into()});
    }
    if remote{
        let receipt=s.receive_json()?;
        if receipt["type"]!="sharecraft_remote_published"||receipt["data"]["bytes"].as_u64()!=Some(plan.request.validate()?){
            return Err(error("invalid remote publication receipt"));
        }
        // Publication is already proven by the authenticated receipt. A peer
        // closing during the courtesy acknowledgment must not undo that fact.
        if s.send_json(&envelope("sharecraft_remote_receipt_ack",json!({}))).is_ok(){
            let _=s.flush_transport();
        }
        return Ok("Remote publication acknowledged".into());
    }
    Ok("Bytes sent; v2 has no final delivery receipt".into())
}
fn incoming(stream:TcpStream,root:&Path,j:Arc<Job>,key:&SigningKey,name:&str,cache:&transfer::resume::Cache)->io::Result<String>{
    let mut s=authenticate(stream,j.clone(),key,None,false)?;
    incoming_session(&mut s,root,&j,name,false,j.lan_approval_only.then_some(cache))
}
fn incoming_session<S:Read+Write>(s:&mut Session<S>,root:&Path,j:&Job,name:&str,remote:bool,cache:Option<&transfer::resume::Cache>)->io::Result<String>{
    let mut advertised=false;
    for _ in 0..16{
        j.check()?;
        let r=s.receive_json()?;
        match r["type"].as_str(){
            Some("supported_message_types")=>{
                let mut caps=supported();
                if cache.is_some(){caps["data"]["types"].as_array_mut().unwrap().push(json!("sharecraft_resume_v1"));advertised=true;}
                s.send_json(&caps)?;
            },
            Some("device_info")=>s.send_json(&device(name))?,
            Some("text_send")=>{
                let text=r["data"]["text"].as_str().ok_or_else(||error("invalid text"))?;
                if text.len()>MAX_TEXT {s.send_json(&envelope("ack",json!({"ack":false})))?;return Err(error("managed text limit exceeded"));}
                if let Err(e)=j.wait(Phase::AwaitingApproval,None,format!("Receive {} bytes of text",text.len())){
                    if s.send_json(&envelope("ack",json!({"ack":false}))).is_ok()&&remote{
                        let _=s.flush_transport();
                    }
                    return Err(e);
                }
                s.send_json(&envelope("ack",json!({"ack":true})))?;
                // The approved text is already available locally and the
                // acknowledgement has been queued. The sender can read it
                // and close before the adapter finishes draining the channel.
                // A late flush error must not hide that received text.
                if remote{let _=s.flush_transport();}
                j.progress(text.len() as u64,text.len() as u64);
                return Ok(format!("Received text: {}",serde_json::to_string(text).unwrap()));
            }
            Some("file_send_request")=>{
                let req=match transfer::Request::parse(r["data"].clone()){Ok(req)=>req,Err(e)=>{s.send_json(&transfer::reply(false))?;return Err(e);}};
                let total=req.validate()?;j.progress(0,total);
                let files:Arc<[transfer::FileInfo]>=req.files.clone().into();
                if let Err(e)=j.wait_with_files(Phase::AwaitingApproval,None,format!("Receive {} files, {total} bytes",req.files.len()),Some(files)){
                    // Drain the remote denial before dropping the WebRTC channel,
                    // so the initiating peer can distinguish rejection from a lost connection.
                    if s.send_json(&transfer::reply(false)).is_ok()&&remote{
                        let _=s.flush_transport();
                    }
                    return Err(e);
                }
                if let Some(cache)=cache.filter(|_|advertised&&r["data"]["sharecraft_resume_v1"]==true){
                    j.check()?;j.phase(Phase::Transferring);
                    let path=cache.receive(root,req,s,||j.check(),|a,b|j.progress(a,b))?;
                    j.state.lock().unwrap().received_directory=Some(path.clone());
                    let _=s.send_json(&envelope("sharecraft_published",json!({"bytes":total})));
                    return Ok(format!("Saved to {}",crate::display_path(&path)));
                }
                let stage=match transfer::Staged::prepare(root,req){Ok(x)=>x,Err(e)=>{s.send_json(&transfer::reply(false))?;return Err(e);}};
                j.check()?;
                s.send_json(&transfer::reply(true))?;j.phase(Phase::Transferring);
                let path=stage.receive(s,|a,b|j.progress(a,b))?;
                // Publication is irreversible here. Keep the local result
                // even if the remote peer closes before confirming the receipt.
                j.state.lock().unwrap().received_directory=Some(path.clone());
                if remote{
                    let confirmed=(||->io::Result<()>{
                        s.send_json(&envelope("sharecraft_remote_published",json!({"bytes":total})))?;
                        let ack=s.receive_json()?;
                        if ack["type"]!="sharecraft_remote_receipt_ack"{return Err(error("invalid remote receipt acknowledgment"));}
                        Ok(())
                    })().is_ok();
                    if !confirmed{return Ok("Files published locally; remote receipt unconfirmed".into());}
                }
                return Ok(format!("Saved to {}",crate::display_path(&path)));
            }
            _=>s.send_json(&envelope("ack",json!({"ack":false})))?,
        }
    }
    Err(error("control message limit"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    fn wait_for(m:&Manager,id:u64,phase:Phase)->Snapshot{
        let until=Instant::now()+Duration::from_secs(10);
        loop{
            let s=m.snapshots().into_iter().find(|s|s.id==id).unwrap();
            if s.phase==phase{return s;}
            assert!(!s.phase.terminal()&&Instant::now()<until,"unexpected job state: {:?}",s.phase);
            thread::sleep(Duration::from_millis(10));
        }
    }
    #[test] fn lan_approval_does_not_grant_verified_trust(){
        let a=Manager::new(crate::identity(),"a".into()).unwrap().with_lan_approval_only();
        let b=Manager::new(crate::identity(),"b".into()).unwrap().with_lan_approval_only();
        let root=tempfile::tempdir().unwrap();
        let l=TcpListener::bind("127.0.0.1:0").unwrap();
        let aid=a.send_text(l.local_addr().unwrap(),b.public_id(),"hello".into()).unwrap();
        let bid=b.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap();
        let prompt=wait_for(&b,bid,Phase::AwaitingApproval);
        assert!(prompt.verification_code.is_none()&&!prompt.verified);
        assert!(b.verified_peer(bid).is_err());
        b.approve(bid,true).unwrap();
        wait_for(&b,bid,Phase::Completed);wait_for(&a,aid,Phase::Completed);
    }
    #[test] fn file_permissions_are_not_peer_refusals(){
        let m=Manager::new(crate::identity(),"sender".into()).unwrap();
        let id=m.spawn(true,|_,_,_|Err(io::ErrorKind::PermissionDenied.into())).unwrap();
        wait_for(&m,id,Phase::Failed);
        let id=m.spawn(true,|_,_,_|Err(denied())).unwrap();
        wait_for(&m,id,Phase::Declined);
    }
    #[test] fn desktop_file_offer_requires_approval_and_confirms_publication(){
        let a=Manager::new(crate::identity(),"a".into()).unwrap().with_lan_approval_only();
        let b=Manager::new(crate::identity(),"b".into()).unwrap().with_lan_approval_only();
        let src=tempfile::tempdir().unwrap();let dest=tempfile::tempdir().unwrap();
        let file=src.path().join("example");std::fs::write(&file,b"hello").unwrap();
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        for approve in [false,true]{
            let aid=a.send_files(listener.local_addr().unwrap(),b.public_id(),vec![file.clone()]).unwrap();
            let bid=b.receive(listener.accept().unwrap().0,dest.path().into()).unwrap();
            wait_for(&b,bid,Phase::AwaitingApproval);
            assert_eq!(std::fs::read_dir(dest.path()).unwrap().count(),0);
            b.approve(bid,approve).unwrap();
            if approve{
                let outcome=wait_for(&a,aid,Phase::Completed);
                assert_eq!(outcome.result.as_deref(),Some("Delivery confirmed."));
                wait_for(&b,bid,Phase::Completed);
                assert_eq!(std::fs::read(b.received_directory(bid).unwrap().join("example")).unwrap(),b"hello");
            }else{wait_for(&a,aid,Phase::Declined);wait_for(&b,bid,Phase::Declined);}
        }
    }
    #[test] fn edit_between_offer_and_approval_is_not_published(){
        let a=Manager::new(crate::identity(),"sender".into()).unwrap().with_lan_approval_only();
        let b=Manager::new(crate::identity(),"receiver".into()).unwrap().with_lan_approval_only();
        let src=tempfile::tempdir().unwrap();let dest=tempfile::tempdir().unwrap();
        let file=src.path().join("example");std::fs::write(&file,b"first").unwrap();
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let aid=a.send_files(listener.local_addr().unwrap(),b.public_id(),vec![file.clone()]).unwrap();
        let bid=b.receive(listener.accept().unwrap().0,dest.path().into()).unwrap();
        wait_for(&b,bid,Phase::AwaitingApproval);
        std::fs::write(&file,b"other").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap()
            .set_modified(std::time::UNIX_EPOCH+Duration::from_secs(1000000000)).unwrap();
        b.approve(bid,true).unwrap();
        let result=wait_for(&a,aid,Phase::Failed);
        assert!(result.result.unwrap().contains("Source changed"));
        wait_for(&b,bid,Phase::Failed);
        assert!(b.received_directory(bid).is_none());
        assert!(std::fs::read_dir(dest.path()).unwrap().all(|entry|!entry.unwrap().path().join("files").exists()));
    }
    #[test] fn managed_text_approval_and_completion(){
        let a=Manager::new(crate::identity(),"a".into()).unwrap();
        let b=Manager::new(crate::identity(),"b".into()).unwrap();
        let root=tempfile::tempdir().unwrap();let l=TcpListener::bind("127.0.0.1:0").unwrap();
        let aid=a.send_text(l.local_addr().unwrap(),b.public_id(),"hello".into()).unwrap();
        let bid=b.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap();
        let ac=wait_for(&a,aid,Phase::Verify).verification_code.unwrap();
        let bc=wait_for(&b,bid,Phase::Verify).verification_code.unwrap();assert_eq!(ac,bc);
        assert!(b.approve(bid,true).is_err());
        assert!(b.approval_prompt(bid).is_some_and(|p|p.files.is_none()&&p.remaining<=APPROVAL_TIMEOUT));
        a.verify(aid,&ac).unwrap();b.verify(bid,&bc).unwrap();
        wait_for(&b,bid,Phase::AwaitingApproval);
        b.approve(bid,true).unwrap();
        assert!(b.approval_prompt(bid).is_none());
        assert!(wait_for(&b,bid,Phase::Completed).result.unwrap().contains("hello"));
        wait_for(&a,aid,Phase::Completed);
    }
    #[test] fn successful_receive_exposes_native_directory_only_after_completion(){
        let a=Manager::new(crate::identity(),"a".into()).unwrap();
        let b=Manager::new(crate::identity(),"b".into()).unwrap();
        let source=tempfile::tempdir().unwrap();let root=tempfile::tempdir().unwrap();
        let file=source.path().join("hello.txt");std::fs::write(&file,b"hello").unwrap();
        let l=TcpListener::bind("127.0.0.1:0").unwrap();
        let aid=a.send_files(l.local_addr().unwrap(),b.public_id(),vec![file]).unwrap();
        let bid=b.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap();
        let ac=wait_for(&a,aid,Phase::Verify).verification_code.unwrap();
        let bc=wait_for(&b,bid,Phase::Verify).verification_code.unwrap();assert_eq!(ac,bc);
        a.verify(aid,&ac).unwrap();b.verify(bid,&bc).unwrap();
        wait_for(&b,bid,Phase::AwaitingApproval);assert!(b.received_directory(bid).is_none());
        b.approve(bid,true).unwrap();wait_for(&b,bid,Phase::Completed);wait_for(&a,aid,Phase::Completed);
        let directory=b.received_directory(bid).unwrap();
        assert_eq!(std::fs::read(directory.join("hello.txt")).unwrap(),b"hello");
        assert!(a.received_directory(aid).is_none());
    }
    #[test] fn full_file_review_is_available_only_until_decision(){
        let a=Manager::new(crate::identity(),"a".into()).unwrap();
        let b=Manager::new(crate::identity(),"b".into()).unwrap();
        let source=tempfile::tempdir().unwrap();let root=tempfile::tempdir().unwrap();
        let folder=source.path().join("offer");std::fs::create_dir(&folder).unwrap();
        for i in 0..15{std::fs::write(folder.join(format!("file-{i:02}")),vec![0u8;i+1]).unwrap();}
        let l=TcpListener::bind("127.0.0.1:0").unwrap();
        let aid=a.send_files(l.local_addr().unwrap(),b.public_id(),vec![folder]).unwrap();
        let bid=b.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap();
        let ac=wait_for(&a,aid,Phase::Verify).verification_code.unwrap();
        let bc=wait_for(&b,bid,Phase::Verify).verification_code.unwrap();assert_eq!(ac,bc);
        assert!(b.approval_prompt(bid).unwrap().files.is_none());
        a.verify(aid,&ac).unwrap();b.verify(bid,&bc).unwrap();
        wait_for(&b,bid,Phase::AwaitingApproval);
        let prompt=b.approval_prompt(bid).unwrap();
        let files=prompt.files.unwrap();assert_eq!(files.len(),15);
        assert_eq!(files[14].filename,"offer/file-14");assert_eq!(files.iter().map(|f|f.size).sum::<u64>(),120);
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
        b.approve(bid,false).unwrap();assert!(b.approval_prompt(bid).is_none());
        wait_for(&b,bid,Phase::Declined);wait_for(&a,aid,Phase::Declined);
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
    }
    #[test] fn expired_prompt_cannot_be_approved(){
        let m=Manager::new(crate::identity(),"test".into()).unwrap();
        let root=tempfile::tempdir().unwrap();let l=TcpListener::bind("127.0.0.1:0").unwrap();
        let _client=TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let id=m.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap();
        wait_for(&m,id,Phase::Handshake);
        let j=m.get(id).unwrap();
        {
            let mut state=j.state.lock().unwrap();
            state.snapshot.phase=Phase::AwaitingApproval;
            state.prompt=Some(Prompt{deadline:Instant::now(),files:None});
        }
        assert!(m.approval_prompt(id).is_none());assert!(m.approve(id,true).is_err());
        m.cancel(id).unwrap();wait_for(&m,id,Phase::Cancelled);
    }
    #[test] fn cancellation_interrupts_blocking_handshake(){
        let m=Manager::new(crate::identity(),"b".into()).unwrap();
        let root=tempfile::tempdir().unwrap();let l=TcpListener::bind("127.0.0.1:0").unwrap();
        let _client=TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let id=m.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap();
        wait_for(&m,id,Phase::Handshake);
        m.cancel(id).unwrap();wait_for(&m,id,Phase::Cancelled);
    }
    #[test] fn four_job_limit_and_cancel_all(){
        let m=Manager::new(crate::identity(),"b".into()).unwrap();
        let root=tempfile::tempdir().unwrap();let l=TcpListener::bind("127.0.0.1:0").unwrap();
        let mut clients=Vec::new();let mut ids=Vec::new();
        for _ in 0..4{
            clients.push(TcpStream::connect(l.local_addr().unwrap()).unwrap());
            ids.push(m.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap());
        }
        clients.push(TcpStream::connect(l.local_addr().unwrap()).unwrap());
        assert_eq!(m.available_slots(),0);
        assert_eq!(m.receive(l.accept().unwrap().0,root.path().to_owned()).unwrap_err().kind(),io::ErrorKind::WouldBlock);
        m.cancel_all();for id in ids{wait_for(&m,id,Phase::Cancelled);}
        assert_eq!(m.available_slots(),MAX_ACTIVE);
    }
}
