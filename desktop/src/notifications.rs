//! Opt-in, bounded notification delivery. Never pass peer data to the OS.
use sharecraft::{diagnostics::{self,Event},manager::Phase};
use std::{sync::{Arc,atomic::{AtomicU8,AtomicU64,Ordering},mpsc::{self,SyncSender}},thread,time::{Duration,Instant}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Notice{Review,Invitation,Finished,Test}
impl Notice{
    fn text(self)->(&'static str,&'static str){
        match self{
            Self::Review=>("ShareCraft — review required","Open ShareCraft to review a pending transfer."),
            Self::Invitation=>("ShareCraft — remote invitation","Open Devices to review an incoming remote invitation."),
            Self::Finished=>("ShareCraft — transfer update","Open Transfers to review the result."),
            Self::Test=>("ShareCraft — test notification","Native notifications are enabled."),
        }
    }
}
fn notice_for(phase:Phase)->Option<Notice>{
    match phase{
        Phase::Verify|Phase::AwaitingApproval=>Some(Notice::Review),
        Phase::Completed|Phase::Failed|Phase::Cancelled|Phase::Declined=>Some(Notice::Finished),
        _=>None,
    }
}
// The generation is odd only while enabled. Disabling invalidates queued work,
// including work queued before a later re-enable. An OS call already in progress
// cannot be recalled.
struct Request{notice:Notice,generation:u64,epoch:u64}
fn current_notice(request:&Request,review:&AtomicU64,invitation:&AtomicU64)->bool{
    match request.notice{
        Notice::Review=>request.epoch==review.load(Ordering::Acquire),
        Notice::Invitation=>request.epoch==invitation.load(Ordering::Acquire),
        _=>true,
    }
}
pub struct Notifier{
    tx:Option<SyncSender<Request>>,generation:Arc<AtomicU64>,status:Arc<AtomicU8>,
    review:bool,invitation:bool,finished:bool,next:Instant,
    review_epoch:Arc<AtomicU64>,invitation_epoch:Arc<AtomicU64>,review_live:bool,invitation_live:bool,
}
impl Notifier{
    pub fn new(enabled:bool)->Self{
        let (tx,rx)=mpsc::sync_channel::<Request>(1);
        let generation=Arc::new(AtomicU64::new(u64::from(enabled)));
        let status=Arc::new(AtomicU8::new(0));
        let worker_generation=generation.clone();let worker_status=status.clone();
        let review_epoch=Arc::new(AtomicU64::new(0));let invitation_epoch=Arc::new(AtomicU64::new(0));
        let worker_review=review_epoch.clone();let worker_invitation=invitation_epoch.clone();
        let worker=thread::Builder::new().name("desktop-notifications".into()).spawn(move||{
            while let Ok(request)=rx.recv(){
                if request.generation%2!=1||worker_generation.load(Ordering::Acquire)!=request.generation{continue;}
                if !current_notice(&request,&worker_review,&worker_invitation){continue;}
                let success=show(request.notice).is_ok();
                worker_status.store(if success{1}else{2},Ordering::Release);
                diagnostics::record(if success{Event::NotificationSubmitted}else{Event::NotificationFailed});
            }
        });
        let tx=if worker.is_ok(){Some(tx)}else{status.store(3,Ordering::Release);None};
        Self{tx,generation,status,review:false,invitation:false,finished:false,next:Instant::now(),review_epoch,invitation_epoch,review_live:false,invitation_live:false}
    }
    pub fn set_enabled(&mut self,enabled:bool){
        let current=self.generation.load(Ordering::Acquire);
        if (current%2==1)!=enabled{self.generation.fetch_add(1,Ordering::AcqRel);}
        if !enabled{self.review=false;self.invitation=false;self.finished=false;self.review_live=false;self.invitation_live=false;self.review_epoch.fetch_add(1,Ordering::AcqRel);self.invitation_epoch.fetch_add(1,Ordering::AcqRel);}
    }
    pub fn observe(&mut self,phase:Phase){
        if self.generation.load(Ordering::Acquire)%2==0{return;}
        match notice_for(phase){Some(Notice::Review)=>{self.review=true;self.review_live=true;},Some(Notice::Finished)=>self.finished=true,_=>{}}
    }
    #[cfg(feature="remote-connectivity")]
    pub fn observe_invitation(&mut self){if self.generation.load(Ordering::Acquire)%2==1{self.invitation=true;self.invitation_live=true;}}
    #[cfg(feature="remote-connectivity")]
    pub fn clear_invitation(&mut self){self.invitation=false;if self.invitation_live{self.invitation_live=false;self.invitation_epoch.fetch_add(1,Ordering::AcqRel);}}
    fn enqueue(&mut self,notice:Notice)->bool{
        let now=Instant::now();
        let generation=self.generation.load(Ordering::Acquire);
        if generation%2==0||now<self.next{return false;}
        let epoch=match notice{Notice::Review=>self.review_epoch.load(Ordering::Acquire),Notice::Invitation=>self.invitation_epoch.load(Ordering::Acquire),_=>0};
        if self.tx.as_ref().is_some_and(|tx|tx.try_send(Request{notice,generation,epoch}).is_ok()){
            self.next=now+Duration::from_secs(5);true
        }else{false}
    }
    pub fn flush(&mut self,has_pending:bool){
        if !has_pending{self.review=false;if self.review_live{self.review_live=false;self.review_epoch.fetch_add(1,Ordering::AcqRel);}}
        if self.review{
            if self.enqueue(Notice::Review){self.review=false;}
        }else if self.invitation{
            if self.enqueue(Notice::Invitation){self.invitation=false;}
        }else if self.finished&&self.enqueue(Notice::Finished){self.finished=false;}
    }
    pub fn test(&mut self)->bool{self.enqueue(Notice::Test)}
    pub fn label(&self)->&'static str{
        if self.generation.load(Ordering::Acquire)%2==0{return "Notifications disabled";}
        match self.status.load(Ordering::Acquire){
            0=>"Notifications enabled; not yet submitted",
            1=>"Last notification submitted to OS (display not guaranteed)",
            2=>"Last notification failed; check OS permissions or package identity",
            _=>"Notification worker unavailable",
        }
    }
}
impl Drop for Notifier{
    fn drop(&mut self){self.set_enabled(false);}
}

// Windows packaged identity: explicitly use this process's AUMID.
// Never fall back to PowerShell or another application's notification identity.
#[cfg(windows)]
fn packaged_app_id()->std::io::Result<String>{
    #[link(name="kernel32")]
    unsafe extern "system" {fn GetCurrentApplicationUserModelId(length:*mut u32,id:*mut u16)->i32;}
    let mut len=0u32;
    let result=unsafe{GetCurrentApplicationUserModelId(&mut len,std::ptr::null_mut())};
    if result!=122||len==0||len>1024{return Err(std::io::Error::other("packaged Windows identity required"));}
    let mut buffer=vec![0u16;len as usize];
    let result=unsafe{GetCurrentApplicationUserModelId(&mut len,buffer.as_mut_ptr())};
    if result!=0||len==0||len as usize>buffer.len()||buffer[len as usize-1]!=0{return Err(std::io::Error::other("Windows app identity unavailable"));}
    String::from_utf16(&buffer[..len as usize-1]).map_err(std::io::Error::other)
}
fn show(notice:Notice)->std::io::Result<()>{
    let (summary,body)=notice.text();
    let mut notification=notify_rust::Notification::new();
    notification.summary(summary).body(body);
    #[cfg(windows)]{notification.app_id(&packaged_app_id()?);}
    #[cfg(target_os="macos")]{
        // The bundled application owns this identifier; no Terminal/Finder fallback.
        let exe=std::env::current_exe()?;
        if !exe.ancestors().any(|p|p.extension().is_some_and(|v|v=="app")){
            return Err(std::io::Error::other("macOS application bundle required"));
        }
        notify_rust::set_application("com.sharecraft.desktop").map_err(|_|std::io::Error::other("macOS notification identity unavailable"))?;
    }
    #[cfg(all(unix,not(target_os="macos")))]{notification.appname("ShareCraft");}
    notification.show().map(|_|()).map_err(|_|std::io::Error::other("native notification submission failed"))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn only_review_and_terminal_events(){
        assert_eq!(notice_for(Phase::Verify),Some(Notice::Review));
        assert_eq!(notice_for(Phase::AwaitingApproval),Some(Notice::Review));
        for phase in [Phase::Completed,Phase::Failed,Phase::Cancelled,Phase::Declined]{assert_eq!(notice_for(phase),Some(Notice::Finished));}
        for phase in [Phase::Connecting,Phase::Handshake,Phase::AwaitingPeer,Phase::Transferring]{assert_eq!(notice_for(phase),None);}
    }
    #[test]fn opt_out_does_not_queue(){
        let mut n=Notifier::new(false);
        n.observe(Phase::Verify);n.flush(true);
        assert!(!n.review);assert!(!n.test());assert_eq!(n.label(),"Notifications disabled");
    }
    #[test]fn stale_pending_notices_are_invalidated(){
        let mut n=Notifier::new(true);
        n.observe(Phase::Verify);
        let request=Request{notice:Notice::Review,generation:1,epoch:n.review_epoch.load(Ordering::Acquire)};
        assert!(current_notice(&request,&n.review_epoch,&n.invitation_epoch));
        n.flush(false);
        assert!(!current_notice(&request,&n.review_epoch,&n.invitation_epoch));
        n.observe(Phase::Verify);
        assert!(!current_notice(&request,&n.review_epoch,&n.invitation_epoch));
        n.set_enabled(false);
    }
    #[cfg(feature="remote-connectivity")]
    #[test]fn withdrawn_invitation_invalidates_queued_notice(){
        let mut n=Notifier::new(true);n.observe_invitation();
        let request=Request{notice:Notice::Invitation,generation:1,epoch:n.invitation_epoch.load(Ordering::Acquire)};
        n.clear_invitation();n.observe_invitation();
        assert!(!current_notice(&request,&n.review_epoch,&n.invitation_epoch));
    }
    #[test]fn messages_are_fixed_and_generic(){
        assert_eq!(Notice::Review.text().1,"Open ShareCraft to review a pending transfer.");
        assert_eq!(Notice::Invitation.text().1,"Open Devices to review an incoming remote invitation.");
        assert_eq!(Notice::Finished.text().1,"Open Transfers to review the result.");
    }
}
